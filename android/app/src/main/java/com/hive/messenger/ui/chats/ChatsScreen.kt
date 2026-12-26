package com.hive.messenger.ui.chats

import androidx.compose.foundation.background
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.GroupAdd
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.hive.messenger.R
import com.hive.messenger.directByteBuffer
import com.hive.messenger.ProfileStore
import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.deriveGroupPeerId
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.MembershipLog
import com.hive.messenger.core.Storage
import com.hive.messenger.transport.TransportMode
import com.hive.messenger.transport.TransportStatus
import com.hive.messenger.ui.components.TransportModeSelector
import com.hive.messenger.ui.theme.RoySignalCyan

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
        val leftBySelf: Boolean = false,
    ) : ChatItem

    /** DM-партнёр. */
    data class DmPeer(
        val peerId: String,
        val messageCount: Long,
        val lastMessageAt: Long,
        val label: String = peerId.take(12),
    ) : ChatItem
}

private enum class ChatContextAction { CLEAR_HISTORY, DELETE_LEFT_GROUP }

/**
 * Состояние списка чатов: сводки групповых чатов из [Storage.list_chats]
 * и DM-партнёров из [DirectMessageStore.list_peers], объединённые в
 * единый список (DESIGN.md §5).
 */
class ChatsState(
    private val storage: Storage,
    private val dmStore: DirectMessageStore,
    private val selfPeerId: String,
    private val groupVault: GroupVault? = null,
    private val membershipLog: MembershipLog? = null,
    private val identityPublicKey: ByteArray? = null,
    private val profileStore: ProfileStore? = null,
) {
    val items = mutableStateOf<List<ChatItem>>(emptyList())

    /** Обновляет список чатов (вызывается после отправки/приёма). */
    fun refresh() {
        val summaries = storage.listChats().associateBy { it.chatId }
        val savedIds = try {
            groupVault?.listGroupIds().orEmpty()
        } catch (_: Exception) {
            emptyList()
        }
        val groupIds = LinkedHashSet<String>().apply {
            addAll(savedIds)
            addAll(summaries.keys)
        }
        val groupChats = groupIds.map { id ->
            val summary = summaries[id]
            ChatItem.GroupChat(
                id,
                summary?.messageCount?.toLong() ?: 0L,
                summary?.lastMessageAt?.toLong() ?: 0L,
                leftBySelf(id),
            )
        }.sortedWith(compareByDescending<ChatItem.GroupChat> { it.lastMessageAt }.thenBy { it.chatId })
        val dmPeers = dmStore.listPeers(selfPeerId).map { peer ->
            ChatItem.DmPeer(
                peer.peerId,
                peer.messageCount.toLong(),
                peer.lastMessageAt.toLong(),
                profileStore?.dmPeerName(peer.peerId) ?: peer.peerId.take(12),
            )
        }
        // Групповые чаты первыми, затем DM-партнёры (по времени последнего
        // сообщения — сортировка внутри каждого источника уже есть).
        items.value = groupChats + dmPeers
    }

    private fun leftBySelf(chatId: String): Boolean {
        return try {
            val publicKey = identityPublicKey ?: return false
            val self = deriveGroupPeerId(chatId, directByteBuffer(publicKey))
            val members = membershipLog?.state(chatId)?.members.orEmpty()
            members.isNotEmpty() && self.isNotEmpty() && self !in members
        } catch (_: Exception) {
            false
        }
    }

    fun clearGroupHistory(chatId: String): Boolean = try {
        // После добровольного выхода очистка истории завершает удаление
        // локальной записи группы: иначе пустое имя навсегда осталось бы
        // в списке из-за credentials в GroupVault.
        if (leftBySelf(chatId)) groupVault?.remove(chatId)
        storage.clearChat(chatId)
        refresh()
        true
    } catch (_: Exception) {
        false
    }

    fun clearDmHistory(peerId: String): Boolean = try {
        dmStore.clearConversation(peerId)
        refresh()
        true
    } catch (_: Exception) {
        false
    }

    /** Удаляет локальные credentials и историю только вышедшей группы. */
    fun removeLeftGroup(chatId: String): Boolean {
        return try {
            if (!leftBySelf(chatId)) return false
            groupVault?.remove(chatId)
            storage.clearChat(chatId)
            refresh()
            true
        } catch (_: Exception) {
            false
        }
    }
}

@Composable
fun rememberChatsState(
    storage: Storage,
    dmStore: DirectMessageStore,
    selfPeerId: String,
    groupVault: GroupVault? = null,
    membershipLog: MembershipLog? = null,
    identityPublicKey: ByteArray? = null,
    profileStore: ProfileStore? = null,
): ChatsState {
    return remember(storage, dmStore, selfPeerId, groupVault, membershipLog, identityPublicKey, profileStore) {
        ChatsState(storage, dmStore, selfPeerId, groupVault, membershipLog, identityPublicKey, profileStore)
            .also { it.refresh() }
    }
}

/**
 * Экран списка чатов в духе Telegram (docs/DESIGN_RESEARCH.md): компактная
 * шапка, поиск, плоские строки с круглым аватаром, FAB «новое действие» и
 * содержательное пустое состояние. Клик по групповому чату открывает
 * [com.hive.messenger.ui.chat.ChatScreen]; клик по DM-партнёру открывает
 * [com.hive.messenger.ui.dm.DmScreen].
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatsScreen(
    state: ChatsState,
    showWelcome: Boolean = true,
    onOpenChats: () -> Unit = {},
    onOpenChat: (String) -> Unit,
    onOpenDm: (String) -> Unit,
    onCreateGroup: () -> Unit,
    onJoinGroup: () -> Unit,
    onOpenSettings: () -> Unit,
    selectedTransport: TransportMode = TransportMode.AUTO,
    transportStatus: TransportStatus = TransportStatus(false, false),
    onSelectTransportMode: (TransportMode) -> Unit = {},
) {
    val items = state.items.value
    var searchOpen by remember { mutableStateOf(false) }
    var query by remember { mutableStateOf("") }
    var showActions by remember { mutableStateOf(false) }
    var contextItem by remember { mutableStateOf<ChatItem?>(null) }
    var confirmAction by remember {
        mutableStateOf<Pair<ChatItem, ChatContextAction>?>(null)
    }
    val normalizedQuery = query.trim()
    val filteredItems = remember(items, normalizedQuery) {
        if (normalizedQuery.isEmpty()) {
            items
        } else {
            items.filter { item ->
                itemTitle(item).contains(normalizedQuery, ignoreCase = true)
            }
        }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        if (showWelcome) {
            WelcomeBackdrop(modifier = Modifier.fillMaxSize())
        }
        Column(modifier = Modifier.fillMaxSize()) {
            ChatsTopBar(
                searchOpen = searchOpen,
                query = query,
                onQueryChange = { query = it },
                onToggleSearch = {
                    searchOpen = !searchOpen
                    if (!searchOpen) query = ""
                },
                onOpenSettings = onOpenSettings,
                overPhoto = showWelcome,
                showSearch = !showWelcome && items.isNotEmpty(),
            )
            TransportModeSelector(
                selected = selectedTransport,
                status = transportStatus,
                onSelect = onSelectTransportMode,
                onDarkBackdrop = showWelcome,
            )

            when {
                showWelcome -> EmptyChats(
                    modifier = Modifier.weight(1f),
                    onOpenChats = onOpenChats,
                    onJoinGroup = onJoinGroup,
                )

                items.isEmpty() -> EmptyChats(
                    modifier = Modifier.weight(1f),
                    onOpenChats = onOpenChats,
                    onCreateGroup = onCreateGroup,
                    onJoinGroup = onJoinGroup,
                    groupsEmpty = true,
                )

                filteredItems.isEmpty() -> EmptySearch(
                    modifier = Modifier.weight(1f),
                    onClear = { query = "" },
                )

                else -> LazyColumn(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxWidth(),
                    contentPadding = PaddingValues(bottom = 88.dp),
                ) {
                    items(
                        items = filteredItems,
                        key = { item ->
                            when (item) {
                                is ChatItem.GroupChat -> "group:${item.chatId}"
                                is ChatItem.DmPeer -> "dm:${item.peerId}"
                            }
                        },
                    ) { item ->
                        when (item) {
                            is ChatItem.GroupChat -> ChatRow(
                                title = item.chatId,
                                messageCount = item.messageCount,
                                lastMessageAt = item.lastMessageAt,
                                onClick = { onOpenChat(item.chatId) },
                                onLongClick = { contextItem = item },
                            )
                            is ChatItem.DmPeer -> ChatRow(
                                title = item.label,
                                messageCount = item.messageCount,
                                lastMessageAt = item.lastMessageAt,
                                onClick = { onOpenDm(item.peerId) },
                                onLongClick = { contextItem = item },
                            )
                        }
                    }
                }
            }
        }

        if (!showWelcome && items.isNotEmpty()) {
            FloatingActionButton(
                onClick = { showActions = true },
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .navigationBarsPadding()
                    .padding(16.dp),
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
                shape = CircleShape,
            ) {
                Icon(
                    imageVector = Icons.Filled.Add,
                    contentDescription = stringResource(R.string.chats_new_action),
                )
            }
        }

        if (showActions) {
            ModalBottomSheet(onDismissRequest = { showActions = false }) {
                NewChatActions(
                    onCreateGroup = {
                        showActions = false
                        onCreateGroup()
                    },
                    onJoinGroup = {
                        showActions = false
                        onJoinGroup()
                    },
                    onDismiss = { showActions = false },
                )
            }
        }
        contextItem?.let { item ->
            ModalBottomSheet(onDismissRequest = { contextItem = null }) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 20.dp, vertical = 8.dp),
                ) {
                    Text(
                        text = when (item) {
                            is ChatItem.GroupChat -> item.chatId
                            is ChatItem.DmPeer -> item.label
                        },
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(modifier = Modifier.height(12.dp))
                    TextButton(
                        onClick = {
                            confirmAction = item to ChatContextAction.CLEAR_HISTORY
                            contextItem = null
                        },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(stringResource(R.string.chats_clear_history))
                    }
                    if (item is ChatItem.GroupChat && item.leftBySelf) {
                        TextButton(
                            onClick = {
                                confirmAction = item to ChatContextAction.DELETE_LEFT_GROUP
                                contextItem = null
                            },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(stringResource(R.string.chats_delete_left_group))
                        }
                    }
                    Spacer(modifier = Modifier.height(16.dp))
                }
            }
        }
        confirmAction?.let { (item, action) ->
            AlertDialog(
                onDismissRequest = { confirmAction = null },
                title = {
                    Text(
                        stringResource(
                            when (action) {
                                ChatContextAction.CLEAR_HISTORY ->
                                    R.string.chats_clear_history_confirm_title
                                ChatContextAction.DELETE_LEFT_GROUP ->
                                    R.string.chats_delete_left_group_confirm_title
                            }
                        )
                    )
                },
                text = {
                    Text(
                        stringResource(
                            when (action) {
                                ChatContextAction.CLEAR_HISTORY ->
                                    R.string.chats_clear_history_confirm_message
                                ChatContextAction.DELETE_LEFT_GROUP ->
                                    R.string.chats_delete_left_group_confirm_message
                            }
                        )
                    )
                },
                confirmButton = {
                    TextButton(
                        onClick = {
                            when (action) {
                                ChatContextAction.CLEAR_HISTORY -> when (item) {
                                    is ChatItem.GroupChat -> state.clearGroupHistory(item.chatId)
                                    is ChatItem.DmPeer -> state.clearDmHistory(item.peerId)
                                }
                                ChatContextAction.DELETE_LEFT_GROUP ->
                                    if (item is ChatItem.GroupChat) {
                                        state.removeLeftGroup(item.chatId)
                                    }
                            }
                            confirmAction = null
                        },
                    ) {
                        Text(
                            stringResource(
                                when (action) {
                                    ChatContextAction.CLEAR_HISTORY -> R.string.action_clear
                                    ChatContextAction.DELETE_LEFT_GROUP -> R.string.action_delete
                                }
                            )
                        )
                    }
                },
                dismissButton = {
                    TextButton(onClick = { confirmAction = null }) {
                        Text(stringResource(R.string.action_cancel))
                    }
                },
            )
        }
    }
}

@Composable
private fun ChatsTopBar(
    searchOpen: Boolean,
    query: String,
    onQueryChange: (String) -> Unit,
    onToggleSearch: () -> Unit,
    onOpenSettings: () -> Unit,
    overPhoto: Boolean,
    showSearch: Boolean,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(Color.Transparent)
            .padding(horizontal = 8.dp),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 64.dp)
                .padding(start = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = stringResource(R.string.chats_signal_overline),
                    style = MaterialTheme.typography.labelSmall.copy(letterSpacing = 1.1.sp),
                    color = if (overPhoto) RoySignalCyan else MaterialTheme.colorScheme.tertiary,
                )
                Text(
                    text = stringResource(R.string.chats_title),
                    style = MaterialTheme.typography.headlineSmall,
                    color = if (overPhoto) Color.White else MaterialTheme.colorScheme.onSurface,
                )
            }
            if (showSearch) {
                IconButton(onClick = onToggleSearch) {
                    Icon(
                        imageVector = if (searchOpen) Icons.Filled.Close else Icons.Filled.Search,
                        contentDescription = stringResource(
                            if (searchOpen) R.string.chats_close_search else R.string.chats_search,
                        ),
                        tint = if (overPhoto) Color.White else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            IconButton(onClick = onOpenSettings) {
                Icon(
                    imageVector = Icons.Filled.Settings,
                    contentDescription = stringResource(R.string.settings_title),
                    tint = if (overPhoto) Color.White else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (searchOpen) {
            OutlinedTextField(
                value = query,
                onValueChange = onQueryChange,
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(start = 8.dp, end = 8.dp, bottom = 8.dp),
                singleLine = true,
                shape = RoundedCornerShape(24.dp),
                placeholder = { Text(stringResource(R.string.chats_search_placeholder)) },
                leadingIcon = {
                    Icon(
                        imageVector = Icons.Filled.Search,
                        contentDescription = null,
                    )
                },
                trailingIcon = if (query.isNotEmpty()) {
                    {
                        IconButton(onClick = { onQueryChange("") }) {
                            Icon(
                                imageVector = Icons.Filled.Close,
                                contentDescription = stringResource(R.string.chats_clear_search),
                            )
                        }
                    }
                } else {
                    null
                },
            )
        }
    }
}

/**
 * Фотография и технические слои под всем приветственным экраном, включая
 * прозрачную шапку и моноширинный переключатель транспорта.
 */
@Composable
private fun WelcomeBackdrop(modifier: Modifier) {
    Box(modifier = modifier) {
        Image(
            painter = painterResource(R.drawable.welcome_city),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.fillMaxSize(),
        )
        // Нижний scrim: белый текст и кнопки читаются в обеих темах.
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        listOf(
                            Color(0x4D051721),
                            Color(0xBF061522),
                            Color(0xF506121A),
                        ),
                    ),
                ),
        )
        // Верхний scrim под прозрачной шапкой и селектором: сохраняет
        // читаемость белого заголовка/иконок на светлых окнах фотографии.
        Box(
            modifier = Modifier
                .align(Alignment.TopStart)
                .fillMaxWidth()
                .height(188.dp)
                .background(
                    Brush.verticalGradient(
                        listOf(
                            Color(0xE6051721),
                            Color(0xA6051721),
                            Color.Transparent,
                        ),
                    ),
                ),
        )
        // Едва заметная техническая сетка поверх фотографии.
        Canvas(modifier = Modifier.fillMaxSize()) {
            val step = 34.dp.toPx()
            val lineColor = RoySignalCyan.copy(alpha = 0.055f)
            var x = step / 2f
            while (x < size.width) {
                drawLine(lineColor, Offset(x, 0f), Offset(x, size.height), strokeWidth = 1f)
                x += step
            }
            var y = step / 2f
            while (y < size.height) {
                drawLine(lineColor, Offset(0f, y), Offset(size.width, y), strokeWidth = 1f)
                y += step
            }
        }
    }
}

@Composable
private fun EmptyChats(
    modifier: Modifier,
    onOpenChats: () -> Unit,
    onJoinGroup: () -> Unit,
    onCreateGroup: (() -> Unit)? = null,
    groupsEmpty: Boolean = false,
) {
    val accent = RoySignalCyan
    val mainText = Color.White
    val secondaryText = Color.White.copy(alpha = 0.88f)
    Box(
        modifier = modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .navigationBarsPadding()
                .padding(horizontal = 32.dp, vertical = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Bottom,
        ) {
            Box(
                modifier = Modifier
                    .width(36.dp)
                    .height(2.dp)
                    .background(accent),
            )
            Spacer(modifier = Modifier.height(10.dp))
            Text(
                text = stringResource(R.string.welcome_kicker),
                style = MaterialTheme.typography.labelSmall.copy(letterSpacing = 1.25.sp),
                color = accent,
                textAlign = TextAlign.Center,
            )
            Spacer(modifier = Modifier.height(10.dp))
            Text(
                text = stringResource(
                    if (groupsEmpty) R.string.open_groups_empty_title else R.string.chats_empty_title
                ),
                style = MaterialTheme.typography.titleLarge,
                color = mainText,
                textAlign = TextAlign.Center,
            )
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = stringResource(
                    if (groupsEmpty) R.string.open_groups_empty_description else R.string.chats_empty_description
                ),
                style = MaterialTheme.typography.bodyMedium,
                color = secondaryText,
                textAlign = TextAlign.Center,
            )
            Spacer(modifier = Modifier.height(24.dp))
            Button(
                onClick = if (groupsEmpty && onCreateGroup != null) onCreateGroup else onOpenChats,
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 52.dp),
                shape = RoundedCornerShape(16.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary,
                ),
            ) {
                Icon(Icons.Filled.GroupAdd, contentDescription = null)
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(
                        if (groupsEmpty) R.string.create_group_button else R.string.open_groups_button
                    ),
                    textAlign = TextAlign.Center,
                )
            }
            Spacer(modifier = Modifier.height(8.dp))
            OutlinedButton(
                onClick = onJoinGroup,
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 52.dp),
                shape = RoundedCornerShape(16.dp),
                colors = ButtonDefaults.outlinedButtonColors(
                    contentColor = Color.White,
                ),
                border = BorderStroke(
                    1.dp,
                    RoySignalCyan.copy(alpha = 0.64f),
                ),
            ) {
                Icon(Icons.Filled.QrCodeScanner, contentDescription = null)
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = stringResource(R.string.join_group_button),
                    textAlign = TextAlign.Center,
                )
            }
            if (!groupsEmpty) {
                Spacer(modifier = Modifier.height(14.dp))
                Text(
                    text = stringResource(R.string.chats_welcome_photo_credit),
                    style = MaterialTheme.typography.labelSmall.copy(
                        fontFamily = FontFamily.SansSerif,
                        letterSpacing = 0.sp,
                    ),
                    color = Color.White.copy(alpha = 0.80f),
                    textAlign = TextAlign.Center,
                )
            }
        }
    }
}

@Composable
private fun EmptySearch(modifier: Modifier, onClear: () -> Unit) {
    Column(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 32.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(
            imageVector = Icons.Filled.Search,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(40.dp),
        )
        Spacer(modifier = Modifier.height(12.dp))
        Text(
            text = stringResource(R.string.chats_no_results_title),
            style = MaterialTheme.typography.titleMedium,
            textAlign = TextAlign.Center,
        )
        Spacer(modifier = Modifier.height(4.dp))
        Text(
            text = stringResource(R.string.chats_no_results_description),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
        Spacer(modifier = Modifier.height(8.dp))
        TextButton(onClick = onClear) {
            Text(stringResource(R.string.chats_clear_search))
        }
    }
}

@Composable
private fun NewChatActions(
    onCreateGroup: () -> Unit,
    onJoinGroup: () -> Unit,
    onDismiss: () -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .navigationBarsPadding()
            .padding(bottom = 12.dp),
    ) {
        Text(
            text = stringResource(R.string.chats_new_sheet_title),
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
        )
        NewChatAction(
            icon = Icons.Filled.GroupAdd,
            label = stringResource(R.string.create_group_button),
            onClick = onCreateGroup,
        )
        NewChatAction(
            icon = Icons.Filled.QrCodeScanner,
            label = stringResource(R.string.join_group_button),
            onClick = onJoinGroup,
        )
        TextButton(
            onClick = onDismiss,
            modifier = Modifier
                .align(Alignment.End)
                .padding(end = 16.dp),
        ) {
            Text(stringResource(R.string.chats_cancel))
        }
    }
}

@Composable
private fun NewChatAction(
    icon: ImageVector,
    label: String,
    onClick: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(min = 56.dp)
            .clickable(onClick = onClick)
            .padding(horizontal = 24.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.primary,
        )
        Spacer(modifier = Modifier.width(16.dp))
        Text(
            text = label,
            style = MaterialTheme.typography.bodyLarge,
        )
    }
}

/**
 * Строка чата в духе Telegram: круглый аватар 52dp (цвет по id), название и
 * время в первой строке, краткая сводка во второй. Разделитель начинается
 * после аватара, а не от края экрана.
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun ChatRow(
    title: String,
    messageCount: Long,
    lastMessageAt: Long,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
) {
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .heightIn(min = 72.dp)
            .combinedClickable(onClick = onClick, onLongClick = onLongClick)
                .padding(horizontal = 16.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                modifier = Modifier
                    .size(52.dp)
                    .clip(CircleShape)
                    .background(avatarColor(title)),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = title.take(1).uppercase(),
                    style = MaterialTheme.typography.titleLarge,
                    color = Color.White,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            Spacer(modifier = Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    if (lastMessageAt > 0L) {
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(
                            text = formatTime(lastMessageAt),
                            style = MaterialTheme.typography.labelSmall.copy(
                                fontFeatureSettings = "tnum",
                            ),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Spacer(modifier = Modifier.height(2.dp))
                Text(
                    text = if (messageCount == 0L) {
                        stringResource(R.string.open_group_tap_hint)
                    } else {
                        stringResource(R.string.chat_message_count, messageCount.toInt())
                    },
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        HorizontalDivider(
            modifier = Modifier.padding(start = 80.dp),
            thickness = 1.dp,
            color = MaterialTheme.colorScheme.outlineVariant,
        )
    }
}

private fun itemTitle(item: ChatItem): String = when (item) {
    is ChatItem.GroupChat -> item.chatId
    is ChatItem.DmPeer -> item.peerId
}

/**
 * Детерминированный цвет аватара по идентификатору: один и тот же чат всегда
 * один и тот же цвет. Палитра затемнена, чтобы белая буква имела достаточный
 * контраст; это не копия фирменных ассетов Telegram.
 */
private fun avatarColor(id: String): Color {
    val palette = listOf(
        Color(0xFFB64C57),
        Color(0xFFAE4B7A),
        Color(0xFFB36A24),
        Color(0xFF3F7C45),
        Color(0xFF2D7488),
        Color(0xFF4764A8),
        Color(0xFF6A58AA),
        Color(0xFF8B6B1B),
    )
    val index = (id.hashCode().toLong() and 0x7FFF) % palette.size
    return palette[index.toInt()]
}

/**
 * Форматирует Unix-время (секунды) в ЧЧ:ММ для списка чатов.
 */
private fun formatTime(epochSeconds: Long): String {
    return java.time.Instant.ofEpochSecond(epochSeconds)
        .atZone(java.time.ZoneId.systemDefault())
        .format(java.time.format.DateTimeFormatter.ofPattern("HH:mm"))
}
