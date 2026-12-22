package com.hive.messenger.ui.chats

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.ChatSummary
import com.hive.messenger.core.Storage

/**
 * Состояние списка чатов: сводки из [Storage.list_chats].
 */
class ChatsState(
    private val storage: Storage,
) {
    val chats = mutableStateOf(storage.listChats())

    /** Обновляет список чатов (вызывается после отправки/приёма). */
    fun refresh() {
        chats.value = storage.listChats()
    }
}

@Composable
fun rememberChatsState(storage: Storage): ChatsState {
    return remember(storage) {
        ChatsState(storage)
    }
}

/**
 * Экран списка чатов: карточки чатов с количеством сообщений и
 * последним временем. Клик по чату открывает [com.hive.messenger.ui.chat.ChatScreen].
 */
@Composable
fun ChatsScreen(
    state: ChatsState,
    onOpenChat: (String) -> Unit,
    onCreateGroup: () -> Unit,
    onJoinGroup: () -> Unit,
    onOpenDm: () -> Unit,
) {
    val chats = state.chats.value

    Column(modifier = Modifier.fillMaxSize()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.chats_title),
                style = MaterialTheme.typography.headlineSmall,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Button(onClick = onOpenDm) {
                    Text(stringResource(R.string.dm_button))
                }
                Button(onClick = onJoinGroup) {
                    Text(stringResource(R.string.join_group_button))
                }
                Button(onClick = onCreateGroup) {
                    Text(stringResource(R.string.create_group_button))
                }
            }
        }

        if (chats.isEmpty()) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    text = stringResource(R.string.chats_empty_hint),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(chats, key = { it.chatId }) { chat ->
                    ChatCard(chat = chat, onClick = { onOpenChat(chat.chatId) })
                }
            }
        }
    }
}

@Composable
private fun ChatCard(
    chat: ChatSummary,
    onClick: () -> Unit,
) {
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Аватар-заглушка: круг с первой буквой chat_id.
            Column(
                modifier = Modifier.size(40.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                text = chat.chatId.take(1).uppercase(),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            Spacer(modifier = Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = chat.chatId,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(R.string.chat_message_count, chat.messageCount.toInt()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
