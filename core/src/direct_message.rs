//! Личные сообщения (DM) — отдельная сущность (спецификация v2.1, разделы 3, 7).
//!
//! DM — приватные сообщения между двумя участниками группы. Отличаются от
//! группового чата ([`crate::storage::Storage`]): доступ к чужим DM
//! технически невозможен (раздел 7), поэтому DM хранятся в отдельной
//! таблице с шифрованием payload ключом пары отправителей.
//!
//! ## Шифрование DM (раздел 7)
//!
//! Ключ DM выводится из пароля группы, эпохи и пары участников
//! ([`crate::crypto::derive_dm_key`]): одна и та же пара участников даёт
//! один ключ; другая пара — другой ключ. Payload шифруется AES-GCM
//! ([`crate::crypto::encrypt_dm_payload`]) с AAD = идентификатор пары:
//! Decryption без правильного ключа пары невозможен.
//!
//! ## Хранилище
//!
//! [`DirectMessageStore`] — SQLite-таблица `direct_messages` (отдельный
//! файл `roy_dm.db`). Payload хранится в зашифрованном виде (BLOB).
//! Экспортируется в Kotlin как uniffi-объект (паттерн `Arc` + `Mutex`).

use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

use crate::crypto::{decrypt_dm_payload, derive_dm_key, encrypt_dm_payload, CryptoError};
use crate::types::{DeliveryStatus, GroupId, PeerId};

/// Личное сообщение между двумя участниками (раздел 3).
///
/// Payload хранится в зашифрованном виде; [`DirectMessageStore`] шифрует
/// его при записи и расшифровывает при чтении.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DirectMessage {
    /// Идентификатор сообщения (уникален).
    pub id: String,
    /// Отправитель.
    pub sender: PeerId,
    /// Получатель.
    pub recipient: PeerId,
    /// Расшифрованный payload.
    pub payload: Vec<u8>,
    /// Время создания в секундах Unix epoch.
    pub created_at: u64,
    /// Статус доставки (раздел 5.5: ✓/✓✓). Для исходящих DM — SENT до
    /// подтверждения DeliveryAck от получателя, затем DELIVERED. Для
    /// входящих — всегда DELIVERED (доставлено до хранения).
    pub delivery_status: DeliveryStatus,
}

/// Ошибка хранилища DM. Реализует `std::error::Error` и `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum DirectMessageStoreError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
    /// Ошибка шифрования/дешифрования DM.
    Crypto(String),
}

impl std::fmt::Display for DirectMessageStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(msg) => write!(f, "dm database error: {msg}"),
            Self::Crypto(msg) => write!(f, "dm crypto error: {msg}"),
        }
    }
}

impl std::error::Error for DirectMessageStoreError {}

impl From<rusqlite::Error> for DirectMessageStoreError {
    fn from(e: rusqlite::Error) -> Self {
        DirectMessageStoreError::Database(e.to_string())
    }
}

impl From<CryptoError> for DirectMessageStoreError {
    fn from(e: CryptoError) -> Self {
        DirectMessageStoreError::Crypto(e.to_string())
    }
}

/// Краткая сводка по DM-партнёру: peer_id, количество сообщений и время
/// последнего (самого свежего) сообщения.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PeerSummary {
    /// Peer-идентификатор партнёра по DM.
    pub peer_id: PeerId,
    /// Количество сообщений с этим партнёром.
    pub message_count: u64,
    /// Время создания последнего сообщения (Unix epoch, секунды).
    pub last_message_at: u64,
}

/// Хранилище личных сообщений (разделы 3, 7).
///
/// Под `Mutex<Connection>`: uniffi-объекты передаются через `Arc`
/// (паттерн [`crate::storage::Storage`]).
#[derive(Debug, uniffi::Object)]
pub struct DirectMessageStore {
    conn: Mutex<Connection>,
    /// Ключ шифрования DM: выводится из пароля группы и эпохи.
    group_id: GroupId,
    epoch: u32,
    password: String,
}

#[uniffi::export]
impl DirectMessageStore {
    /// Открывает (или создаёт) хранилище DM по пути к файлу SQLite.
    ///
    /// `group_id`, `epoch`, `password` — параметры группы для вывода ключа
    /// DM (раздел 7): одна и та же пара участников даёт один ключ.
    #[uniffi::constructor]
    pub fn open(
        path: &str,
        group_id: &str,
        epoch: u32,
        password: &str,
    ) -> Result<Arc<Self>, DirectMessageStoreError> {
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
            group_id: group_id.to_owned(),
            epoch,
            password: password.to_owned(),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Сохраняет личное сообщение: payload шифруется ключом пары и
    /// сохраняется в зашифрованном виде. Статус доставки задаётся
    /// вызывающим кодом (SENT для исходящих, DELIVERED для входящих).
    pub fn insert(
        &self,
        id: &str,
        sender: &str,
        recipient: &str,
        payload: Vec<u8>,
        created_at: u64,
        delivery_status: DeliveryStatus,
    ) -> Result<(), DirectMessageStoreError> {
        let key = self.pair_key(sender, recipient);
        let pair_id = pair_id(sender, recipient);
        let encrypted = encrypt_dm_payload(&payload, &pair_id, &key)?;
        let status_code = delivery_status_code(delivery_status);
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO direct_messages (
                id, sender, recipient, payload, created_at, delivery_status
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                sender,
                recipient,
                encrypted,
                created_at as i64,
                status_code
            ],
        )?;
        Ok(())
    }

    /// Возвращает сообщения DM с партнёром `peer_id` в порядке создания
    /// (старые сначала), расшифровывая payload.
    pub fn list(
        &self,
        peer_id: &str,
        limit: u32,
    ) -> Result<Vec<DirectMessage>, DirectMessageStoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT id, sender, recipient, payload, created_at, delivery_status
             FROM direct_messages
             WHERE sender = ?1 OR recipient = ?1
             ORDER BY created_at ASC, rowid ASC
             LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![peer_id, limit as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Vec<u8>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })?;

        let mut messages = Vec::new();
        for row in rows {
            let (id, sender, recipient, encrypted, created_at, status_code) = row?;
            // Ключ пары: для DM sender/recipient фиксируют пару; при чтении
            // используем ту же пару, что и при записи.
            let key = self.pair_key(&sender, &recipient);
            let pair_id = pair_id(&sender, &recipient);
            let payload = decrypt_dm_payload(&encrypted, &pair_id, &key)?;
            messages.push(DirectMessage {
                id,
                sender,
                recipient,
                payload,
                created_at: created_at as u64,
                delivery_status: delivery_status_from_code(status_code),
            });
        }
        Ok(messages)
    }

    /// Список DM-партнёров: уникальные peer_id, с кем есть переписка,
    /// кроме `self_peer_id` (текущий пользователь). С количеством
    /// сообщений и временем последнего (сначала свежие). Партнёры без
    /// сообщений не включаются.
    pub fn list_peers(
        &self,
        self_peer_id: &str,
    ) -> Result<Vec<PeerSummary>, DirectMessageStoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT peer, COUNT(*), MAX(created_at) FROM (
                SELECT sender AS peer, created_at FROM direct_messages
                UNION ALL
                SELECT recipient AS peer, created_at FROM direct_messages
             )
             WHERE peer != ?1
             GROUP BY peer
             ORDER BY MAX(created_at) DESC",
        )?;
        let rows = stmt.query_map(params![self_peer_id], |row| {
            Ok(PeerSummary {
                peer_id: row.get(0)?,
                message_count: row.get::<_, i64>(1)? as u64,
                last_message_at: row.get::<_, i64>(2)? as u64,
            })
        })?;

        let mut peers = Vec::new();
        for row in rows {
            peers.push(row?);
        }
        Ok(peers)
    }

    /// Количество DM в хранилище.
    pub fn count(&self) -> Result<u64, DirectMessageStoreError> {
        let conn = self.lock()?;
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM direct_messages", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    /// Обновляет статус доставки DM по идентификатору (раздел 5.5: ✓ → ✓✓
    /// после получения DeliveryAck от получателя). Возвращает false, если
    /// сообщение с таким id не найдено.
    pub fn set_delivery_status(
        &self,
        id: &str,
        status: DeliveryStatus,
    ) -> Result<bool, DirectMessageStoreError> {
        let status_code = delivery_status_code(status);
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE direct_messages SET delivery_status = ?1 WHERE id = ?2",
            params![status_code, id],
        )?;
        Ok(changed > 0)
    }
}

impl DirectMessageStore {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DirectMessageStoreError> {
        self.conn
            .lock()
            .map_err(|_| DirectMessageStoreError::Database("mutex poisoned".to_owned()))
    }

    /// Ключ DM для пары участников: вывод из пароля группы, эпохи и пары
    /// ([`crate::crypto::derive_dm_key`]).
    fn pair_key(&self, a: &str, b: &str) -> Vec<u8> {
        derive_dm_key(&self.group_id, self.epoch, &self.password, a, b)
    }

    /// Создаёт схему хранилища DM (таблица + индексы). Для существующих БД
    /// с прошлой схемой добавляет колонку `delivery_status` (миграция).
    fn init_schema(&self) -> Result<(), DirectMessageStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS direct_messages (
                id TEXT PRIMARY KEY,
                sender TEXT NOT NULL,
                recipient TEXT NOT NULL,
                payload BLOB NOT NULL,
                created_at INTEGER NOT NULL,
                delivery_status INTEGER NOT NULL DEFAULT 1
             )",
            [],
        )?;
        // Миграция: старые БД без колонки delivery_status.
        if !has_dm_delivery_status_column(&conn) {
            conn.execute(
                "ALTER TABLE direct_messages ADD COLUMN delivery_status INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_dm_sender_created
             ON direct_messages (sender, created_at)",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_dm_recipient_created
             ON direct_messages (recipient, created_at)",
            [],
        )?;
        Ok(())
    }
}

/// Проверяет наличие колонки `delivery_status` в таблице `direct_messages`
/// (для миграции старых БД).
fn has_dm_delivery_status_column(conn: &Connection) -> bool {
    let sql =
        "SELECT COUNT(*) FROM pragma_table_info('direct_messages') WHERE name = 'delivery_status'";
    let count: i64 = conn.query_row(sql, [], |row| row.get(0)).unwrap_or(0);
    count > 0
}

/// Код [`DeliveryStatus`] в INTEGER (соответствует [`crate::storage`]).
fn delivery_status_code(status: DeliveryStatus) -> i64 {
    match status {
        DeliveryStatus::Sent => 0,
        DeliveryStatus::Delivered => 1,
        DeliveryStatus::Read => 2,
    }
}

/// Обратное преобразование кода [`DeliveryStatus`].
fn delivery_status_from_code(code: i64) -> DeliveryStatus {
    match code {
        0 => DeliveryStatus::Sent,
        1 => DeliveryStatus::Delivered,
        _ => DeliveryStatus::Read,
    }
}

/// Идентификатор пары участников (для AAD шифрования DM): упорядоченная
/// пара peer_id, чтобы ключ/AAD были одинаковы для (A→B) и (B→A).
fn pair_id(a: &str, b: &str) -> String {
    let (first, second) = if a <= b { (a, b) } else { (b, a) };
    format!("{first}\u{1}{second}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Arc<DirectMessageStore> {
        DirectMessageStore::open(":memory:", "group-1", 0, "secret").expect("open dm store")
    }

    #[test]
    fn open_creates_empty_store() {
        let store = store();
        assert_eq!(store.count().expect("count"), 0);
    }

    #[test]
    fn insert_and_list_roundtrip() {
        let store = store();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"hello dm".to_vec(),
                1000,
                DeliveryStatus::Delivered,
            )
            .expect("insert");
        store
            .insert(
                "dm2",
                "bob",
                "alice",
                b"hi back".to_vec(),
                1001,
                DeliveryStatus::Delivered,
            )
            .expect("insert");

        let list = store.list("bob", 10).expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "dm1");
        assert_eq!(list[0].payload, b"hello dm");
        assert_eq!(list[1].id, "dm2");
        assert_eq!(list[1].payload, b"hi back");
    }

    #[test]
    fn set_delivery_status_roundtrip() {
        let store = store();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"hi".to_vec(),
                1000,
                DeliveryStatus::Sent,
            )
            .expect("insert");
        // ACK доставки: SENT → DELIVERED.
        assert!(store
            .set_delivery_status("dm1", DeliveryStatus::Delivered)
            .expect("set status"));
        let list = store.list("bob", 10).expect("list");
        assert_eq!(list[0].delivery_status, DeliveryStatus::Delivered);
        // Несуществующий id: false.
        assert!(!store
            .set_delivery_status("no-such-id", DeliveryStatus::Delivered)
            .expect("set status"));
    }

    #[test]
    fn list_is_per_peer() {
        let store = store();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"to bob".to_vec(),
                1000,
                DeliveryStatus::Delivered,
            )
            .expect("insert");
        store
            .insert(
                "dm2",
                "alice",
                "carol",
                b"to carol".to_vec(),
                1001,
                DeliveryStatus::Delivered,
            )
            .expect("insert");

        assert_eq!(store.list("bob", 10).expect("list").len(), 1);
        assert_eq!(store.list("carol", 10).expect("list").len(), 1);
        assert_eq!(store.list("dave", 10).expect("list").len(), 0);
    }

    #[test]
    fn list_peers_summarises() {
        let store = store();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"x".to_vec(),
                1000,
                DeliveryStatus::Delivered,
            )
            .expect("insert");
        store
            .insert(
                "dm2",
                "alice",
                "carol",
                b"y".to_vec(),
                2000,
                DeliveryStatus::Delivered,
            )
            .expect("insert");

        // Партнёры alice: bob и carol (alice исключена как self).
        let peers = store.list_peers("alice").expect("list_peers");
        assert_eq!(peers.len(), 2);
        // Сортировка по времени последнего сообщения (сначала свежие).
        assert_eq!(peers[0].peer_id, "carol");
        assert_eq!(peers[0].last_message_at, 2000);
        assert_eq!(peers[1].peer_id, "bob");
        assert_eq!(peers[1].last_message_at, 1000);
    }

    #[test]
    fn pair_id_is_order_independent() {
        assert_eq!(pair_id("alice", "bob"), pair_id("bob", "alice"));
        assert_ne!(pair_id("alice", "bob"), pair_id("alice", "carol"));
    }
}
