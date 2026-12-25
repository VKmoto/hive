package com.hive.messenger

import org.junit.Assert.assertEquals
import org.junit.Test

class RoyNavigationTest {
    private fun back(
        showWelcome: Boolean = false,
        chat: String? = null,
        dm: String? = null,
        create: Boolean = false,
        join: Boolean = false,
        settings: Boolean = false,
    ) = royBackTarget(showWelcome, chat, dm, create, join, settings)

    @Test fun welcome_back_exits_only_from_welcome() {
        assertEquals(RoyBackTarget.EXIT_TO_SYSTEM, back(showWelcome = true))
        assertEquals(RoyBackTarget.WELCOME, back(showWelcome = false))
    }

    @Test fun chat_always_returns_to_single_chats_list_not_welcome() {
        assertEquals(RoyBackTarget.CHATS, back(chat = "group", showWelcome = false))
        assertEquals(RoyBackTarget.CHATS, back(chat = "group", showWelcome = true))
    }

    @Test fun forms_return_to_previous_stack_level() {
        assertEquals(RoyBackTarget.CLOSE_JOIN, back(showWelcome = true, join = true))
        assertEquals(RoyBackTarget.CLOSE_CREATE, back(create = true))
        assertEquals(RoyBackTarget.CLOSE_SETTINGS, back(settings = true))
        assertEquals(RoyBackTarget.CLOSE_DM, back(dm = "peer"))
    }
}
