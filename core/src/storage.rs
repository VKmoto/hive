//! Локальное хранилище сообщений (спецификация v2.2, раздел 2.2).
//!
//! SQLite-хранилище истории чатов: входящие/исходящие сообщения с
//! привязкой к чату (group_id для групп, peer_id для DM). Хранит
//! payload как BLOB, метаданные пересылки — как JSON.
//!
//! Экспортируется в Kotlin как uniffi-объект [`Storage`] (паттерн
//! `Arc` + `Mutex`, как [`crate::queue::Outbox`] и [`crate::message::Dedup`]).

use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::types::{DeliveryStatus, ForwardedFrom, MessageType, Priority};

/// Направление сообщения относительно текущего пользователя.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum Direction {
    /// Входящее (принято из mesh/релея).
    In,
    /// Исходящее (отправлено пользователем).
    Out,
}

/// Сообщение в хранилище: [`crate::message::Message`] плюс метаданные
/// доставки (направление, чат, время создания, статус доставки).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct StoredMessage {
    pub id: String,
    pub sender: String,
    pub recipient: String,
    pub message_type: MessageType,
    pub priority: Priority,
    pub payload: Vec<u8>,
    pub size_bytes: u64,
    pub forwarded_from: Option<ForwardedFrom>,
    /// Направление относительно текущего пользователя.
    pub direction: Direction,
    /// Идентификатор чата: group_id для группового чата, peer_id для DM.
    pub chat_id: String,
    /// Время создания в миллисекундах Unix epoch.
    pub created_at: u64,
    /// Статус доставки (раздел 5.5: отправлено/доставлено/прочитано).
    /// Для UI — индикаторы ✓/✓✓ в пузырях сообщений.
    pub delivery_status: DeliveryStatus,
}

/// Краткая сводка по чату для списка чатов: идентификатор, количество
/// сообщений и время последнего (самого свежего) сообщения.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ChatSummary {
    /// Идентификатор чата: group_id для группового чата, peer_id для DM.
    pub chat_id: String,
    /// Количество сообщений в чате.
    pub message_count: u64,
    /// Время создания последнего сообщения (Unix epoch, секунды).
    pub last_message_at: u64,
}

/// Ошибка хранилища. Реализует `std::error::Error` и `uniffi::Error`
/// (требование uniffi 0.33: ручной Display + std::error::Error).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum StorageError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
    /// Ошибка сериализации/десериализации JSON.
    Serialize(String),
}

impl std::fmt::Display for StorageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StorageError::Database(msg) => write!(f, "database error: {msg}"),
            StorageError::Serialize(msg) => write!(f, "serialize error: {msg}"),
        }
    }
}

impl std::error::Error for StorageError {}

impl From<rusqlite::Error> for StorageError {
    fn from(e: rusqlite::Error) -> Self {
        StorageError::Database(e.to_string())
    }
}

impl From<serde_json::Error> for StorageError {
    fn from(e: serde_json::Error) -> Self {
        StorageError::Serialize(e.to_string())
    }
}

/// Локальное хранилище сообщений (раздел 2.2: SQLite/Rust-хранилище).
///
/// Под `Mutex<Connection>`: uniffi-объекты передаются через `Arc`.
#[derive(Debug, uniffi::Object)]
pub struct Storage {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl Storage {
    /// Открывает (или создаёт) хранилище по пути к файлу SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, StorageError> {
        let conn = Connection::open(path)?;
        let storage = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        storage.init_schema()?;
        Ok(storage)
    }

    /// Сохраняет сообщение в хранилище. `chat_id` — group_id или peer_id.
    /// `delivery_status` — статус доставки (раздел 5.5) для UI-индикаторов.
    pub fn insert(
        &self,
        message: &crate::message::Message,
        direction: Direction,
        chat_id: &str,
        created_at: u64,
        delivery_status: DeliveryStatus,
    ) -> Result<(), StorageError> {
        let conn = self.lock()?;
        let forwarded = message
            .forwarded_from
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let message_type = serde_json::to_string(&message.message_type)?;
        let direction_code = match direction {
            Direction::In => 0_u8,
            Direction::Out => 1_u8,
        };
        let status_code = match delivery_status {
            DeliveryStatus::Sent => 0_u8,
            DeliveryStatus::Delivered => 1_u8,
            DeliveryStatus::Read => 2_u8,
            DeliveryStatus::Failed => 3_u8,
            DeliveryStatus::Queued => 4_u8,
            DeliveryStatus::Sending => 5_u8,
        };
        conn.execute(
            "INSERT OR REPLACE INTO messages (
                id, sender, recipient, message_type, priority, payload,
                size_bytes, forwarded_from, direction, chat_id, created_at,
                delivery_status
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                message.id,
                message.sender,
                message.recipient,
                message_type,
                serde_json::to_string(&message.priority)?,
                message.payload,
                message.size_bytes as i64,
                forwarded,
                direction_code,
                chat_id,
                created_at as i64,
                status_code,
            ],
        )?;
        Ok(())
    }

    /// Возвращает сообщения чата в порядке создания (старые раньше).
    pub fn list(&self, chat_id: &str, limit: u32) -> Result<Vec<StoredMessage>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, sender, recipient, message_type, priority, payload,
                    size_bytes, forwarded_from, direction, chat_id, created_at,
                    delivery_status
             FROM messages
             WHERE chat_id = ?1
             ORDER BY created_at ASC, rowid ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![chat_id, limit as i64], |row| {
            let message_type_str: String = row.get(3)?;
            let priority_str: String = row.get(4)?;
            let forwarded_json: Option<String> = row.get(7)?;
            let direction_u8: u8 = row.get(8)?;
            let status_u8: u8 = row.get(11)?;
            Ok(StoredMessage {
                id: row.get(0)?,
                sender: row.get(1)?,
                recipient: row.get(2)?,
                message_type: serde_json::from_str(&message_type_str).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        3,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?,
                priority: serde_json::from_str(&priority_str).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        4,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?,
                payload: row.get(5)?,
                size_bytes: row.get::<_, i64>(6)? as u64,
                forwarded_from: forwarded_json
                    .map(|s| serde_json::from_str(&s))
                    .transpose()
                    .map_err(|e| {
                        rusqlite::Error::FromSqlConversionFailure(
                            7,
                            rusqlite::types::Type::Text,
                            Box::new(e),
                        )
                    })?,
                direction: if direction_u8 == 0 {
                    Direction::In
                } else {
                    Direction::Out
                },
                chat_id: row.get(9)?,
                created_at: row.get::<_, i64>(10)? as u64,
                delivery_status: match status_u8 {
                    0 => DeliveryStatus::Sent,
                    1 => DeliveryStatus::Delivered,
                    2 => DeliveryStatus::Read,
                    3 => DeliveryStatus::Failed,
                    4 => DeliveryStatus::Queued,
                    _ => DeliveryStatus::Sending,
                },
            })
        })?;

        let mut messages = Vec::new();
        for row in rows {
            messages.push(row?);
        }
        Ok(messages)
    }

    /// Есть ли уже сохранённое входящее сообщение с таким id в чате.
    /// Нужно для повторной выдачи DeliveryAck, даже если ключ старой эпохи
    /// уже удалён и расшифровать дубликат заново невозможно.
    pub fn has_incoming(&self, message_id: &str, chat_id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM messages
             WHERE id = ?1 AND chat_id = ?2 AND direction = 0)",
            params![message_id, chat_id],
            |row| row.get(0),
        )?;
        Ok(exists != 0)
    }

    /// Количество сообщений в хранилище.
    pub fn count(&self) -> Result<u64, StorageError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM messages", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    /// Удаляет локальную историю одного чата, не трогая другие чаты.
    pub fn clear_chat(&self, chat_id: &str) -> Result<u64, StorageError> {
        let conn = self.lock()?;
        let deleted = conn.execute(
            "DELETE FROM messages WHERE chat_id = ?1",
            params![chat_id],
        )?;
        Ok(deleted as u64)
    }

    /// Обновляет статус доставки сообщения по идентификатору (раздел 5.5:
    /// ✓ → ✓✓ после получения DeliveryAck от получателя). Возвращает false,
    /// если сообщение с таким id не найдено.
    pub fn set_delivery_status(
        &self,
        id: &str,
        status: DeliveryStatus,
    ) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        let status_code = match status {
            DeliveryStatus::Sent => 0_u8,
            DeliveryStatus::Delivered => 1_u8,
            DeliveryStatus::Read => 2_u8,
            DeliveryStatus::Failed => 3_u8,
            DeliveryStatus::Queued => 4_u8,
            DeliveryStatus::Sending => 5_u8,
        };
        let changed = conn.execute(
            "UPDATE messages SET delivery_status = ?1 WHERE id = ?2",
            params![status_code, id],
        )?;
        Ok(changed > 0)
    }

    /// Список чатов, отсортированный по времени последнего сообщения
    /// (сначала свежие). Пустые чаты (без сообщений) не включаются.
    pub fn list_chats(&self) -> Result<Vec<ChatSummary>, StorageError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT chat_id, COUNT(*), MAX(created_at)
             FROM messages
             GROUP BY chat_id
             ORDER BY MAX(created_at) DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ChatSummary {
                chat_id: row.get(0)?,
                message_count: row.get::<_, i64>(1)? as u64,
                last_message_at: row.get::<_, i64>(2)? as u64,
            })
        })?;

        let mut chats = Vec::new();
        for row in rows {
            chats.push(row?);
        }
        Ok(chats)
    }
}

impl Storage {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StorageError> {
        self.conn
            .lock()
            .map_err(|_| StorageError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища (таблица + индексы).
    fn init_schema(&self) -> Result<(), StorageError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                sender TEXT NOT NULL,
                recipient TEXT NOT NULL,
                message_type TEXT NOT NULL,
                priority TEXT NOT NULL,
                payload BLOB NOT NULL,
                size_bytes INTEGER NOT NULL,
                forwarded_from TEXT,
                direction INTEGER NOT NULL,
                chat_id TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                delivery_status INTEGER NOT NULL DEFAULT 0
            )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_messages_chat_created
             ON messages (chat_id, created_at)",
            [],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Message;
    use crate::types::MessageType;

    /// Создаёт временное хранилище в памяти (path = ":memory:").
    fn storage() -> Arc<Storage> {
        Storage::open(":memory:").expect("open in-memory storage")
    }

    fn message(id: &str, sender: &str, recipient: &str) -> Message {
        Message::new(
            id.into(),
            sender.into(),
            recipient.into(),
            MessageType::Text,
            vec![1, 2, 3],
        )
    }

    #[test]
    fn open_creates_empty_storage() {
        let storage = storage();
        assert_eq!(storage.count().expect("count"), 0);
    }

    #[test]
    fn set_delivery_status_updates_status() {
        let storage = storage();
        let msg = message("m1", "me", "bob");
        storage
            .insert(&msg, Direction::Out, "chat-1", 1000, DeliveryStatus::Sent)
            .expect("insert");
        // ACK доставки: SENT → DELIVERED.
        assert!(storage
            .set_delivery_status("m1", DeliveryStatus::Delivered)
            .expect("set status"));
        let list = storage.list("chat-1", 10).expect("list");
        assert_eq!(list[0].delivery_status, DeliveryStatus::Delivered);
        // Неизвестный id: false, ничего не меняем.
        assert!(!storage
            .set_delivery_status("no-such-id", DeliveryStatus::Delivered)
            .expect("set status"));
    }

    #[test]
    fn has_incoming_recognizes_only_saved_incoming_in_this_chat() {
        let storage = storage();
        let msg = message("m1", "alice", "bob");
        storage
            .insert(
                &msg,
                Direction::In,
                "chat-1",
                1000,
                DeliveryStatus::Delivered,
            )
            .expect("insert incoming");
        assert!(storage.has_incoming("m1", "chat-1").expect("exists"));
        assert!(!storage.has_incoming("m1", "chat-2").expect("other chat"));
        assert!(!storage.has_incoming("missing", "chat-1").expect("missing"));
        storage
            .insert(&msg, Direction::Out, "chat-1", 1000, DeliveryStatus::Sent)
            .expect("overwrite outgoing");
        assert!(!storage.has_incoming("m1", "chat-1").expect("outgoing"));
    }

    #[test]
    fn local_delivery_stages_roundtrip_without_becoming_delivered() {
        let storage = storage();
        for (index, status) in [
            DeliveryStatus::Queued,
            DeliveryStatus::Sending,
            DeliveryStatus::Failed,
        ]
        .into_iter()
        .enumerate()
        {
            let id = format!("m{index}");
            let msg = message(&id, "me", "bob");
            storage
                .insert(&msg, Direction::Out, "chat-1", 1000, status)
                .expect("insert local state");
        }
        let list = storage.list("chat-1", 10).expect("list");
        assert_eq!(list[0].delivery_status, DeliveryStatus::Queued);
        assert_eq!(list[1].delivery_status, DeliveryStatus::Sending);
        assert_eq!(list[2].delivery_status, DeliveryStatus::Failed);
    }

    #[test]
    fn insert_and_list_roundtrip() {
        let storage = storage();
        let msg = message("m1", "alice", "bob");
        storage
            .insert(&msg, Direction::Out, "chat-1", 1000, DeliveryStatus::Sent)
            .expect("insert");
        storage
            .insert(
                &message("m2", "bob", "alice"),
                Direction::In,
                "chat-1",
                1001,
                DeliveryStatus::Delivered,
            )
            .expect("insert");

        let list = storage.list("chat-1", 10).expect("list");
        assert_eq!(list.len(), 2);
        // Порядок по created_at: старые раньше.
        assert_eq!(list[0].id, "m1");
        assert_eq!(list[0].direction, Direction::Out);
        assert_eq!(list[0].delivery_status, DeliveryStatus::Sent);
        assert_eq!(list[1].id, "m2");
        assert_eq!(list[1].direction, Direction::In);
        assert_eq!(list[1].delivery_status, DeliveryStatus::Delivered);
        assert_eq!(list[0].payload, vec![1, 2, 3]);
    }

    #[test]
    fn list_respects_chat_id() {
        let storage = storage();
        storage
            .insert(
                &message("m1", "alice", "bob"),
                Direction::Out,
                "chat-1",
                1000,
                DeliveryStatus::Sent,
            )
            .expect("insert");
        storage
            .insert(
                &message("m2", "alice", "bob"),
                Direction::Out,
                "chat-2",
                1001,
                DeliveryStatus::Sent,
            )
            .expect("insert");

        assert_eq!(storage.list("chat-1", 10).expect("list").len(), 1);
        assert_eq!(storage.list("chat-2", 10).expect("list").len(), 1);
        assert_eq!(storage.list("chat-3", 10).expect("list").len(), 0);
    }

    #[test]
    fn list_respects_limit() {
        let storage = storage();
        for i in 0..5 {
            storage
                .insert(
                    &message(&format!("m{i}"), "alice", "bob"),
                    Direction::Out,
                    "chat",
                    i,
                    DeliveryStatus::Sent,
                )
                .expect("insert");
        }
        assert_eq!(storage.list("chat", 3).expect("list").len(), 3);
        assert_eq!(storage.list("chat", 100).expect("list").len(), 5);
    }

    #[test]
    fn insert_is_idempotent_by_id() {
        let storage = storage();
        storage
            .insert(
                &message("m1", "alice", "bob"),
                Direction::Out,
                "chat",
                1000,
                DeliveryStatus::Sent,
            )
            .expect("insert");
        storage
            .insert(
                &message("m1", "alice", "bob"),
                Direction::Out,
                "chat",
                1000,
                DeliveryStatus::Sent,
            )
            .expect("insert");
        assert_eq!(storage.count().expect("count"), 1);
    }

    #[test]
    fn forwarded_from_roundtrips() {
        let storage = storage();
        let msg = message("m1", "alice", "bob").with_forwarded_from(ForwardedFrom {
            group_id: "group-1".into(),
            message_id: "orig-1".into(),
        });
        storage
            .insert(&msg, Direction::In, "chat", 1000, DeliveryStatus::Delivered)
            .expect("insert");
        let list = storage.list("chat", 10).expect("list");
        assert_eq!(list.len(), 1);
        assert!(list[0].forwarded_from.is_some());
        let ff = list[0].forwarded_from.as_ref().expect("forwarded");
        assert_eq!(ff.group_id, "group-1");
        assert_eq!(ff.message_id, "orig-1");
    }

    #[test]
    fn list_chats_returns_summaries_sorted() {
        let storage = storage();
        // Чат "chat-1": два сообщения, свежее — 2000.
        storage
            .insert(
                &message("m1", "alice", "bob"),
                Direction::Out,
                "chat-1",
                1000,
                DeliveryStatus::Sent,
            )
            .expect("insert");
        storage
            .insert(
                &message("m2", "alice", "bob"),
                Direction::In,
                "chat-1",
                2000,
                DeliveryStatus::Delivered,
            )
            .expect("insert");
        // Чат "chat-2": одно сообщение, свежее — 1500.
        storage
            .insert(
                &message("m3", "alice", "bob"),
                Direction::Out,
                "chat-2",
                1500,
                DeliveryStatus::Sent,
            )
            .expect("insert");

        let chats = storage.list_chats().expect("list_chats");
        assert_eq!(chats.len(), 2);
        // Сортировка по времени последнего сообщения (сначала свежие).
        assert_eq!(chats[0].chat_id, "chat-1");
        assert_eq!(chats[0].message_count, 2);
        assert_eq!(chats[0].last_message_at, 2000);
        assert_eq!(chats[1].chat_id, "chat-2");
        assert_eq!(chats[1].message_count, 1);
        assert_eq!(chats[1].last_message_at, 1500);
    }

    #[test]
    fn list_chats_empty_when_no_messages() {
        let storage = storage();
        assert!(storage.list_chats().expect("list_chats").is_empty());
    }

    #[test]
    fn clear_chat_removes_only_selected_history() {
        let storage = storage();
        storage
            .insert(
                &message("m1", "me", "g1"),
                Direction::Out,
                "chat-1",
                1000,
                DeliveryStatus::Sent,
            )
            .expect("insert chat1");
        storage
            .insert(
                &message("m2", "me", "g2"),
                Direction::Out,
                "chat-2",
                2000,
                DeliveryStatus::Sent,
            )
            .expect("insert chat2");
        assert_eq!(storage.clear_chat("chat-1").expect("clear"), 1);
        assert!(storage.list("chat-1", 10).expect("list cleared").is_empty());
        assert_eq!(storage.list("chat-2", 10).expect("list other").len(), 1);
        assert_eq!(storage.clear_chat("missing").expect("missing"), 0);
    }
}
