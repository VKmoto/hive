package com.hive.plugins.dnd

import android.content.Context
import com.hive.plugins.dnd.domain.CharacterSheet
import org.json.JSONObject
import java.io.File

/** Приватное локальное хранение минимальной карточки персонажа. */
object CharacterLocalStore {
    private const val FILE = "dnd_character_sheet.json"

    fun save(context: Context, sheet: CharacterSheet): Boolean = try {
        val root = JSONObject()
            .put("version", 1)
            .put("name", sheet.name)
            .put("className", sheet.className)
            .put("level", sheet.level)
            .put("strength", sheet.strength)
            .put("dexterity", sheet.dexterity)
            .put("constitution", sheet.constitution)
            .put("intelligence", sheet.intelligence)
            .put("wisdom", sheet.wisdom)
            .put("charisma", sheet.charisma)
            .put("hp", sheet.hp)
            .put("maxHp", sheet.maxHp)
            .put("tempHp", sheet.tempHp)
        File(context.filesDir, FILE).writeText(root.toString())
        true
    } catch (_: Exception) {
        false
    }

    fun load(context: Context): CharacterSheet? {
        return try {
            val file = File(context.filesDir, FILE)
            if (!file.exists()) return null
            val root = JSONObject(file.readText())
            if (root.getInt("version") != 1) return null
            CharacterSheet(
                name = root.getString("name").take(80),
                className = root.getString("className").take(80),
                level = root.getInt("level").coerceIn(1, 20),
                strength = root.getInt("strength").coerceIn(1, 30),
                dexterity = root.getInt("dexterity").coerceIn(1, 30),
                constitution = root.getInt("constitution").coerceIn(1, 30),
                intelligence = root.getInt("intelligence").coerceIn(1, 30),
                wisdom = root.getInt("wisdom").coerceIn(1, 30),
                charisma = root.getInt("charisma").coerceIn(1, 30),
                hp = root.getInt("hp").coerceAtLeast(0),
                maxHp = root.getInt("maxHp").coerceIn(0, 9999),
                tempHp = root.getInt("tempHp").coerceIn(0, 999),
            ).let { it.copy(hp = it.hp.coerceAtMost(it.maxHp)) }
        } catch (_: Exception) {
            null
        }
    }
}
