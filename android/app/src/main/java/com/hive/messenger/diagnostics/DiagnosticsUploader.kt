package com.hive.messenger.diagnostics

import android.os.Handler
import android.os.Looper
import android.util.Base64
import com.hive.messenger.directByteBuffer
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.relayDeviceId
import com.hive.messenger.core.signDiagnosticsUpload
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/** Подписанная HTTPS-отправка ограниченного диагностического журнала. */
object DiagnosticsUploader {
    private const val UPLOAD_URL = "https://relay.aikeybot.ru/api/diagnostics"
    private const val MAX_LOG_BYTES = 65_536
    private val client = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .retryOnConnectionFailure(false)
        .build()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val random = SecureRandom()

    fun upload(
        keyPair: IdentityKeyPair,
        log: String,
        onResult: (Result<String>) -> Unit,
    ) {
        if (log.isBlank() || log.toByteArray(Charsets.UTF_8).size > MAX_LOG_BYTES) {
            onResult(Result.failure(IllegalArgumentException("Diagnostics log size is invalid")))
            return
        }
        val nonce = ByteArray(16)
        random.nextBytes(nonce)
        val timestamp = System.currentTimeMillis() / 1000
        val deviceId = try {
            relayDeviceId(directByteBuffer(keyPair.publicKey))
        } catch (e: Exception) {
            onResult(Result.failure(e))
            return
        }
        val proof = try {
            signDiagnosticsUpload(
                keyPair,
                deviceId,
                timestamp.toULong(),
                directByteBuffer(nonce),
                log,
            )
        } catch (e: Exception) {
            onResult(Result.failure(e))
            return
        }
        val body = JSONObject()
            .put("version", 1)
            .put("device_id", deviceId)
            .put("x25519_public", Base64.encodeToString(keyPair.publicKey, Base64.NO_WRAP))
            .put("ed25519_public", Base64.encodeToString(keyPair.publicSigningKey, Base64.NO_WRAP))
            .put("mldsa_public", Base64.encodeToString(keyPair.publicSigningKeyPq, Base64.NO_WRAP))
            .put("timestamp", timestamp)
            .put("nonce", Base64.encodeToString(nonce, Base64.NO_WRAP))
            .put("log", log)
            .put("proof", JSONObject()
                .put("ed25519_signature", Base64.encodeToString(proof.ed25519Signature, Base64.NO_WRAP))
                .put("mldsa_signature", Base64.encodeToString(proof.mldsaSignature, Base64.NO_WRAP)))
            .toString()
        val request = Request.Builder()
            .url(UPLOAD_URL)
            .post(body.toRequestBody("application/json".toMediaType()))
            .build()
        DiagLog.i("RoyDiag", "diagnostics upload requested")
        client.newCall(request).enqueue(object : okhttp3.Callback {
            override fun onFailure(call: okhttp3.Call, e: java.io.IOException) {
                DiagLog.w("RoyDiag", "upload failed ${e.javaClass.simpleName}")
                mainHandler.post { onResult(Result.failure(e)) }
            }

            override fun onResponse(call: okhttp3.Call, response: okhttp3.Response) {
                val result = response.use {
                    val text = it.body?.string().orEmpty()
                    val json = try {
                        JSONObject(text)
                    } catch (_: Exception) {
                        null
                    }
                    if (it.isSuccessful && json?.optBoolean("ok") == true) {
                        val id = json.optString("id")
                        DiagLog.i("RoyDiag", "upload accepted id=${id.take(8)}")
                        Result.success(id)
                    } else {
                        DiagLog.w("RoyDiag", "upload rejected status=${it.code} body=${text.take(80)}")
                        Result.failure(Exception("HTTP ${it.code}: ${json?.optString("error").orEmpty()}"))
                    }
                }
                mainHandler.post { onResult(result) }
            }
        })
    }
}
