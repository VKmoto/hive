package com.hive.messenger

/** Результат системной кнопки Back для экранов Roy. */
enum class RoyBackTarget {
    EXIT_TO_SYSTEM,
    WELCOME,
    CHATS,
    CLOSE_DM,
    CLOSE_JOIN,
    CLOSE_CREATE,
    CLOSE_SETTINGS,
}

/**
 * Единое соглашение навигации:
 * Welcome → Chats (единый список групп) → Chat;
 * Back из чата всегда возвращает в Chats, из Chats — в Welcome,
 * из Welcome — в систему.
 */
fun royBackTarget(
    showWelcome: Boolean,
    openChatId: String?,
    openDmPeerId: String?,
    showCreateGroup: Boolean,
    showJoinGroup: Boolean,
    showSettings: Boolean,
): RoyBackTarget = when {
    openDmPeerId != null -> RoyBackTarget.CLOSE_DM
    showJoinGroup -> RoyBackTarget.CLOSE_JOIN
    showCreateGroup -> RoyBackTarget.CLOSE_CREATE
    showSettings -> RoyBackTarget.CLOSE_SETTINGS
    openChatId != null -> RoyBackTarget.CHATS
    !showWelcome -> RoyBackTarget.WELCOME
    else -> RoyBackTarget.EXIT_TO_SYSTEM
}
