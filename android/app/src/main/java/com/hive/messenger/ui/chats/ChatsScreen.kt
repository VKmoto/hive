package com.hive.messenger.ui.chats

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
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
    data class GroupChat(
        val chatId: String,
        val messageCount: Long,
        val lastMessageAt: Long,
    ) : ChatItem

    /** DM-партнёр. */
    data class DmPeer(
        val peerId: String,
        val messageCount: Long,
        val lastMessageAt: Long,
    ) : ChatItem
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
            ChatItem.GroupChat(
                chat.chatId,
                chat.messageCount.toLong(),
                chat.lastMessageAt.toLong(),
            )
        }
        val dmPeers = dmStore.listPeers(selfPeerId).map { peer ->
            ChatItem.DmPeer(
                peer.peerId,
                peer.messageCount.toLong(),
                peer.lastMessageAt.toLong(),
            )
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
 * Экран списка чатов в стиле Telegram (DESIGN.md §5): круглые аватары
 * 56dp с цветом по id, название, время последнего сообщения, счётчик
 * сообщений. Клик по групповому чату открывает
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
    onOpenSettings: () -> Unit,
) {
    val items = state.items.value

    Column(modifier = Modifier.fillMaxSize()) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.chats_title),
                    style = MaterialTheme.typography.headlineSmall,
                )
                IconButton(onClick = onOpenSettings) {
                    Icon(
                        Icons.Filled.Settings,
                        contentDescription = stringResource(R.string.settings_title),
                    )
                }
            }
            Spacer(modifier = Modifier.height(8.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = onJoinGroup,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = stringResource(R.string.join_group_button),
                        maxLines = 2,
                        textAlign = TextAlign.Center,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Button(
                    onClick = onCreateGroup,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = stringResource(R.string.create_group_button),
                        maxLines = 2,
                        textAlign = TextAlign.Center,
                        overflow = TextOverflow.Ellipsis,
                    )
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
            LazyColumn(modifier = Modifier.fillMaxWidth()) {
                items(items, key = { item ->
                    when (item) {
                        is ChatItem.GroupChat -> "group:${item.chatId}"
                        is ChatItem.DmPeer -> "dm:${item.peerId}"
                    }
                }) { item ->
                    when (item) {
                        is ChatItem.GroupChat -> ChatRow(
                            title = item.chatId,
                            messageCount = item.messageCount,
                            lastMessageAt = item.lastMessageAt,
                            onClick = { onOpenChat(item.chatId) },
                        )
                        is ChatItem.DmPeer -> ChatRow(
                            title = item.peerId,
                            messageCount = item.messageCount,
                            lastMessageAt = item.lastMessageAt,
                            onClick = { onOpenDm(item.peerId) },
                        )
                    }
                }
            }
        }
    }
}

/**
 * Строка чата в стиле Telegram: круглый аватар 56dp (цвет по id) +
 * название + время последнего сообщения + счётчик сообщений. Разделитель
 * между строками вместо карточек.
 */
@Composable
private fun ChatRow(
    title: String,
    messageCount: Long,
    lastMessageAt: Long,
    onClick: () -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(onClick = onClick)
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Круглый аватар 56dp с цветом по id (детерминированный цвет).
            Box(
                modifier = Modifier
                    .size(56.dp)
                    .clip(CircleShape)
                    .background(avatarColor(title)),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = title.take(1).uppercase(),
                    style = MaterialTheme.typography.titleMedium,
                    color = Color.White,
                    fontWeight = FontWeight.Medium,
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
                Spacer(modifier = Modifier.height(2.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = stringResource(R.string.chat_message_count, messageCount.toInt()),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(
                        text = formatTime(lastMessageAt),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        HorizontalDivider(
            modifier = Modifier.padding(start = 84.dp),
            thickness = 1.dp,
            color = MaterialTheme.colorScheme.outlineVariant,
        )
    }
}

/**
 * Детерминированный цвет аватара по идентификатору (Telegram-стиль):
 * один и тот же чат всегда один и тот же цвет. Палитра из 8 Telegram-цветов.
 */
private fun avatarColor(id: String): Color {
    val palette = listOf(
        Color(0xFFE17076), // красный
        Color(0xFFEE7AA2), // розовый
        Color(0xFFF5A65B), // оранжевый
        Color(0xFF7BC862), // зелёный
        Color(0xFF6CC5D6), // голубой
        Color(0xFF768ED6), // синий
        Color(0xFFA695E7), // фиолетовый
        Color(0xFFEFC75D), // жёлтый
    )
    val index = (id.hashCode().toLong() and 0x7FFF) % palette.size
    return palette[index.toInt()]
}

/**
 * Форматирует Unix-время (секунды) в ЧЧ:ММ для списка чатов.
 */
private fun formatTime(epochSeconds: Long): String {
    val hours = (epochSeconds / 3600) % 24
    val minutes = (epochSeconds / 60) % 60
    return "%02d:%02d".format(hours, minutes)
}
