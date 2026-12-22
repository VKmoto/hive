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
import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.Storage

/**
 * Элемент единого списка чатов (DESIGN.md §5: «группы + личные диалоги»).
 *
 * Групповой чат и DM-партнёр отображаются в одном списке; тип определяет
 * действие при клике (открыть групповой чат или DM-диалог).
 */
sealed interface ChatItem {
    /** Групповой чат. */
    data class GroupChat(val chatId: String, val messageCount: Long) : ChatItem

    /** DM-партнёр. */
    data class DmPeer(val peerId: String, val messageCount: Long) : ChatItem
}

/**
 * Состояние списка чатов: сводки групповых чатов из [Storage.list_chats]
 * и DM-партнёров из [DirectMessageStore.list_peers], объединённые в
 * единый список (DESIGN.md §5).
 */
class ChatsState(
    private val storage: Storage,
    private val dmStore: DirectMessageStore,
    private val selfPeerId: String,
) {
    val items = mutableStateOf<List<ChatItem>>(emptyList())

    /** Обновляет список чатов (вызывается после отправки/приёма). */
    fun refresh() {
        val groupChats = storage.listChats().map { chat ->
            ChatItem.GroupChat(chat.chatId, chat.messageCount.toLong())
        }
        val dmPeers = dmStore.listPeers(selfPeerId).map { peer ->
            ChatItem.DmPeer(peer.peerId, peer.messageCount.toLong())
        }
        // Групповые чаты первыми, затем DM-партнёры (по времени последнего
        // сообщения — сортировка внутри каждого источника уже есть).
        items.value = groupChats + dmPeers
    }
}

@Composable
fun rememberChatsState(
    storage: Storage,
    dmStore: DirectMessageStore,
    selfPeerId: String,
): ChatsState {
    return remember(storage, dmStore, selfPeerId) {
        ChatsState(storage, dmStore, selfPeerId).also { it.refresh() }
    }
}

/**
 * Экран списка чатов: карточки групповых чатов и DM-партнёров в едином
 * списке (DESIGN.md §5). Клик по групповому чату открывает
 * [com.hive.messenger.ui.chat.ChatScreen]; клик по DM-партнёру открывает
 * [com.hive.messenger.ui.dm.DmScreen].
 */
@Composable
fun ChatsScreen(
    state: ChatsState,
    onOpenChat: (String) -> Unit,
    onOpenDm: (String) -> Unit,
    onCreateGroup: () -> Unit,
    onJoinGroup: () -> Unit,
) {
    val items = state.items.value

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
                Button(onClick = onJoinGroup) {
                    Text(stringResource(R.string.join_group_button))
                }
                Button(onClick = onCreateGroup) {
                    Text(stringResource(R.string.create_group_button))
                }
            }
        }

        if (items.isEmpty()) {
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
                items(items, key = { item ->
                    when (item) {
                        is ChatItem.GroupChat -> "group:${item.chatId}"
                        is ChatItem.DmPeer -> "dm:${item.peerId}"
                    }
                }) { item ->
                    when (item) {
                        is ChatItem.GroupChat -> ChatCard(
                            title = item.chatId,
                            messageCount = item.messageCount,
                            onClick = { onOpenChat(item.chatId) },
                        )
                        is ChatItem.DmPeer -> ChatCard(
                            title = item.peerId,
                            messageCount = item.messageCount,
                            onClick = { onOpenDm(item.peerId) },
                        )
                    }
                }
            }
        }
    }
}

/**
 * Карточка чата: аватар-заглушка (круг с первой буквой) + название +
 * количество сообщений. Используется для групповых чатов и DM-партнёров.
 */
@Composable
private fun ChatCard(
    title: String,
    messageCount: Long,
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
            // Аватар-заглушка: круг с первой буквой идентификатора.
            Column(
                modifier = Modifier.size(40.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    text = title.take(1).uppercase(),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            Spacer(modifier = Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(R.string.chat_message_count, messageCount.toInt()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}