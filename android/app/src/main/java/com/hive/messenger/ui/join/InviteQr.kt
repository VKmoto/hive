package com.hive.messenger.ui.join

import org.json.JSONObject

/**
 * Распарсенное содержимое QR-кода приглашения (spec §3).
 *
 * QR-код содержит JSON с полями [groupId], [inviteToken], [epoch] —
 * тот же формат, что сериализует ядро в `create_invite`/`generate_invite_qr`.
 */
data class InviteQrContent(
    val groupId: String,
    val inviteToken: String,
    val epoch: Long,
    val expiresAt: Long,
)

/**
 * Парсит строку QR-кода приглашения в [InviteQrContent].
 *
 * @throws IllegalArgumentException если строка не является корректным
 *   JSON-приглашением (spec §3: содержимое QR = JSON GroupInvite).
 */
fun parseInviteQr(text: String): InviteQrContent {
    val json = JSONObject(text)
    val groupId = json.optString("group_id", "")
    val inviteToken = json.optString("invite_token", "")
    val epoch = json.optLong("epoch", 0L)
    val expiresAt = json.optLong("expires_at", 0L)
    if (groupId.isEmpty() || inviteToken.isEmpty()) {
        throw IllegalArgumentException("invite QR missing group_id/invite_token")
    }
    return InviteQrContent(groupId, inviteToken, epoch, expiresAt)
}
