package com.hive.messenger

import android.content.Context
import android.database.sqlite.SQLiteDatabase
import android.util.Log
import com.hive.messenger.core.deriveGroupPeerId
import java.nio.ByteBuffer
import java.security.MessageDigest

private const val MIGRATION_PREFS = "roy_db_schema"
private const val MIGRATION_KEY = "identity_v2"
private const val MIGRATION_VERSION = 2

/** Однократная миграция локальных БД на group-scoped peer_id и
 *  X25519-адресацию DM. Старые DAG/membership/sender_keys/outbox подписаны
 *  глобальным peer_id и несовместимы с новой схемой — их нужно пересоздать.
 *  История групповых сообщений (`roy.db`) и device identity сохраняются.
 *  Адреса отправителя/получателя старых DM переводятся из глобального
 *  peer_id в hex X25519 pk (открытый ключ), если есть старая карта peer_keys. */
fun migrateLocalStateIfNeeded(context: Context) {
    val prefs = context.getSharedPreferences(MIGRATION_PREFS, Context.MODE_PRIVATE)
    if (prefs.getInt(MIGRATION_KEY, 0) >= MIGRATION_VERSION) return
    try {
        val identityFile = context.getDatabasePath("roy_identity.db")
        val publicKey = readIdentityPublicKey(identityFile)
        if (publicKey != null && !hasGroupScopedDag(context, publicKey)) {
            migrateDmAddresses(context, identityFile, publicKey)
            listOf(
                "roy_dag.db",
                "roy_members.db",
                "roy_sender_keys.db",
                "roy_outbox.db",
            ).forEach { context.deleteDatabase(it) }
            clearLegacyIdentityTables(identityFile)
        }
        prefs.edit().putInt(MIGRATION_KEY, MIGRATION_VERSION).apply()
    } catch (e: Exception) {
        // Маркер не ставим: миграция идемпотентна и повторится при запуске.
        Log.e("RoyMigration", "local state migration failed", e)
    }
}

private fun readIdentityPublicKey(file: java.io.File): ByteArray? {
    if (!file.exists()) return null
    return try {
        SQLiteDatabase.openDatabase(file.absolutePath, null, SQLiteDatabase.OPEN_READONLY).use { db ->
            db.rawQuery("SELECT public_key FROM identity_keys WHERE id = 1", null).use { cursor ->
                if (cursor.moveToFirst()) cursor.getBlob(0) else null
            }
        }
    } catch (_: Exception) {
        null
    }
}

/** Если в DAG уже есть события с self peer_id новой схемы, это не старая БД:
 *  не уничтожаем новые данные. */
private fun hasGroupScopedDag(context: Context, publicKey: ByteArray): Boolean {
    val file = context.getDatabasePath("roy_dag.db")
    if (!file.exists()) return false
    return try {
        SQLiteDatabase.openDatabase(file.absolutePath, null, SQLiteDatabase.OPEN_READONLY).use { db ->
            db.rawQuery("SELECT group_id, author FROM dag_events", null).use { cursor ->
                while (cursor.moveToNext()) {
                    val groupId = cursor.getString(0)
                    val author = cursor.getString(1)
                    val expected = try {
                        deriveGroupPeerId(
                            groupId,
                            ByteBuffer.wrap(publicKey),
                        )
                    } catch (_: Exception) {
                        null
                    }
                    if (expected != null && author == expected) return true
                }
                false
            }
        }
    } catch (_: Exception) {
        false
    }
}

private fun migrateDmAddresses(
    context: Context,
    identityFile: java.io.File,
    publicKey: ByteArray,
) {
    val map = mutableMapOf<String, String>()
    val oldSelf = hex(MessageDigest.getInstance("SHA-256").digest(
        "roy-peer-id-v1".toByteArray(Charsets.UTF_8) + publicKey,
    ))
    map[oldSelf] = hex(publicKey)
    if (identityFile.exists()) {
        try {
            SQLiteDatabase.openDatabase(identityFile.absolutePath, null, SQLiteDatabase.OPEN_READONLY).use { db ->
                db.rawQuery("SELECT peer_id, public_key FROM peer_keys", null).use { cursor ->
                    while (cursor.moveToNext()) {
                        val old = cursor.getString(0)
                        val pk = cursor.getBlob(1)
                        if (pk != null && pk.size == 32) map[old] = hex(pk)
                    }
                }
            }
        } catch (_: Exception) {
            // Старой таблицы нет — новый формат; нечего преобразовывать.
        }
    }
    if (map.isEmpty()) return
    val dmFile = context.getDatabasePath("roy_dm.db")
    if (!dmFile.exists()) return
    SQLiteDatabase.openDatabase(dmFile.absolutePath, null, SQLiteDatabase.OPEN_READWRITE).use { db ->
        val rows = mutableListOf<Triple<String, String, String>>()
        db.rawQuery("SELECT id, sender, recipient FROM direct_messages", null).use { cursor ->
            while (cursor.moveToNext()) {
                rows += Triple(cursor.getString(0), cursor.getString(1), cursor.getString(2))
            }
        }
        db.beginTransaction()
        try {
            for ((id, sender, recipient) in rows) {
                val newSender = map[sender] ?: sender
                val newRecipient = map[recipient] ?: recipient
                if (newSender != sender || newRecipient != recipient) {
                    db.execSQL(
                        "UPDATE direct_messages SET sender = ?, recipient = ? WHERE id = ?",
                        arrayOf(newSender, newRecipient, id),
                    )
                }
            }
            db.setTransactionSuccessful()
        } finally {
            db.endTransaction()
        }
    }
}

private fun clearLegacyIdentityTables(identityFile: java.io.File) {
    if (!identityFile.exists()) return
    SQLiteDatabase.openDatabase(identityFile.absolutePath, null, SQLiteDatabase.OPEN_READWRITE).use { db ->
        db.execSQL("DROP TABLE IF EXISTS peer_keys")
        db.execSQL("DROP TABLE IF EXISTS dm_peer_keys")
        db.execSQL("DROP TABLE IF EXISTS group_peer_keys")
        db.execSQL("DROP TABLE IF EXISTS dm_shared_secrets")
    }
}

private fun hex(bytes: ByteArray): String {
    val digits = "0123456789abcdef"
    val out = StringBuilder(bytes.size * 2)
    for (b in bytes) {
        val v = b.toInt() and 0xFF
        out.append(digits[v ushr 4])
        out.append(digits[v and 0x0F])
    }
    return out.toString()
}
