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

use crate::crypto::{decrypt_dm_payload, derive_dm_at_rest_key, encrypt_dm_payload, CryptoError};
use crate::types::{DeliveryStatus, PeerId};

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
    /// Публичный ключ устройства (X25519) — для вывода at-rest ключа.
    device_public_key: Vec<u8>,
}

#[uniffi::export]
impl DirectMessageStore {
    /// Открывает (или создаёт) хранилище DM по пути к файлу SQLite.
    ///
    /// `device_public_key` — публичный ключ устройства (X25519, 32 байта).
    /// Используется для вывода **устройство-специфичного** at-rest ключа DM
    /// ([`crate::crypto::derive_dm_at_rest_key`]): каждый участник шифрует
    /// свои DM только своим ключом; другой участник, получивший БД, не может
    /// её расшифровать (у него нет device_secret).
    #[uniffi::constructor]
    pub fn open(
        path: &str,
        device_public_key: &[u8],
    ) -> Result<Arc<Self>, DirectMessageStoreError> {
        if device_public_key.len() != 32 {
            return Err(DirectMessageStoreError::Crypto(
                "device_public_key must be 32 bytes".to_owned(),
            ));
        }
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
            device_public_key: device_public_key.to_vec(),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Сохраняет личное сообщение: payload шифруется **устройство-специфичным**
    /// at-rest ключом ([`crate::crypto::derive_dm_at_rest_key`]) и сохраняется
    /// в зашифрованном виде. Статус доставки задаётся вызывающим кодом
    /// (SENT для исходящих, DELIVERED для входящих).
    ///
    /// Ключ at-rest выводится из device_secret (приватный ключ устройства,
    /// расшифрованный в RAM из Android Keystore). Другой участник, получивший
    /// БД, не может её расшифровать (у него нет device_secret).
    #[allow(clippy::too_many_arguments)]
    pub fn insert(
        &self,
        id: &str,
        sender: &str,
        recipient: &str,
        payload: Vec<u8>,
        created_at: u64,
        delivery_status: DeliveryStatus,
        device_secret: &[u8],
    ) -> Result<(), DirectMessageStoreError> {
        let key = self.at_rest_key(device_secret)?;
        let encrypted = encrypt_dm_payload(&payload, id, &key)?;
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

    /// Есть ли сохранённое DM с такими id, отправителем и получателем.
    /// Для повторного ACK без повторного извлечения/расшифровки payload.
    pub fn has_message(
        &self,
        message_id: &str,
        sender: &str,
        recipient: &str,
    ) -> Result<bool, DirectMessageStoreError> {
        let conn = self.lock()?;
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM direct_messages
             WHERE id = ?1 AND sender = ?2 AND recipient = ?3)",
            params![message_id, sender, recipient],
            |row| row.get(0),
        )?;
        Ok(exists != 0)
    }

    /// Возвращает сообщения DM с партнёром `peer_id` в порядке создания
    /// (старые сначала), расшифровывая payload.
    ///
    /// Ключ at-rest выводится из device_secret (приватный ключ устройства).
    /// Другой участник, получивший БД, не может её расшифровать.
    pub fn list(
        &self,
        peer_id: &str,
        limit: u32,
        device_secret: &[u8],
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
            // Ключ at-rest: устройство-специфичный, выводится из device_secret.
            let key = self.at_rest_key(device_secret)?;
            let payload = decrypt_dm_payload(&encrypted, &id, &key)?;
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

    /// Удаляет локальную историю переписки с одним DM-собеседником.
    pub fn clear_conversation(&self, peer_id: &str) -> Result<u64, DirectMessageStoreError> {
        let conn = self.lock()?;
        let deleted = conn.execute(
            "DELETE FROM direct_messages WHERE sender = ?1 OR recipient = ?1",
            params![peer_id],
        )?;
        Ok(deleted as u64)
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

    /// **Устройство-специфичный** at-rest ключ DM: выводится из device_secret
    /// ([`crate::crypto::derive_dm_at_rest_key`]). Ключ **персональный**, не
    /// парный: каждый участник шифрует свои DM только своим ключом. Другой
    /// участник, получивший БД, не может её расшифровать (у него нет
    /// device_secret).
    fn at_rest_key(&self, device_secret: &[u8]) -> Result<Vec<u8>, DirectMessageStoreError> {
        derive_dm_at_rest_key(device_secret, &self.device_public_key)
            .map_err(DirectMessageStoreError::from)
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
        DeliveryStatus::Failed => 3,
        DeliveryStatus::Queued => 4,
        DeliveryStatus::Sending => 5,
    }
}

/// Обратное преобразование кода [`DeliveryStatus`].
fn delivery_status_from_code(code: i64) -> DeliveryStatus {
    match code {
        0 => DeliveryStatus::Sent,
        1 => DeliveryStatus::Delivered,
        2 => DeliveryStatus::Read,
        3 => DeliveryStatus::Failed,
        4 => DeliveryStatus::Queued,
        _ => DeliveryStatus::Sending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Фиктивный device keypair для тестов (32 байта каждый).
    fn test_device_keys() -> (Vec<u8>, Vec<u8>) {
        let secret = vec![0x42u8; 32];
        let public = vec![0x13u8; 32];
        (secret, public)
    }

    fn store() -> Arc<DirectMessageStore> {
        let (_, public) = test_device_keys();
        DirectMessageStore::open(":memory:", &public).expect("open dm store")
    }

    #[test]
    fn open_creates_empty_store() {
        let store = store();
        assert_eq!(store.count().expect("count"), 0);
    }

    #[test]
    fn insert_and_list_roundtrip() {
        let store = store();
        let (secret, _) = test_device_keys();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"hello dm".to_vec(),
                1000,
                DeliveryStatus::Delivered,
                &secret,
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
                &secret,
            )
            .expect("insert");
        assert!(store
            .has_message("dm1", "alice", "bob")
            .expect("has incoming"));
        assert!(!store
            .has_message("dm1", "bob", "alice")
            .expect("wrong direction"));
        assert!(!store
            .has_message("missing", "alice", "bob")
            .expect("missing"));

        let list = store.list("bob", 10, &secret).expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "dm1");
        assert_eq!(list[0].payload, b"hello dm");
        assert_eq!(list[1].id, "dm2");
        assert_eq!(list[1].payload, b"hi back");
    }

    #[test]
    fn set_delivery_status_roundtrip() {
        let store = store();
        let (secret, _) = test_device_keys();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"hi".to_vec(),
                1000,
                DeliveryStatus::Sent,
                &secret,
            )
            .expect("insert");
        // ACK доставки: SENT → DELIVERED.
        assert!(store
            .set_delivery_status("dm1", DeliveryStatus::Delivered)
            .expect("set status"));
        let list = store.list("bob", 10, &secret).expect("list");
        assert_eq!(list[0].delivery_status, DeliveryStatus::Delivered);
        // Несуществующий id: false.
        assert!(!store
            .set_delivery_status("no-such-id", DeliveryStatus::Delivered)
            .expect("set status"));
    }

    #[test]
    fn list_is_per_peer() {
        let store = store();
        let (secret, _) = test_device_keys();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"to bob".to_vec(),
                1000,
                DeliveryStatus::Delivered,
                &secret,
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
                &secret,
            )
            .expect("insert");

        assert_eq!(store.list("bob", 10, &secret).expect("list").len(), 1);
        assert_eq!(store.list("carol", 10, &secret).expect("list").len(), 1);
        assert_eq!(store.list("dave", 10, &secret).expect("list").len(), 0);
    }

    #[test]
    fn list_peers_summarises() {
        let store = store();
        let (secret, _) = test_device_keys();
        store
            .insert(
                "dm1",
                "alice",
                "bob",
                b"x".to_vec(),
                1000,
                DeliveryStatus::Delivered,
                &secret,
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
                &secret,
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
    fn clear_conversation_removes_only_selected_peer() {
        let store = store();
        let (secret, _) = test_device_keys();
        for (id, peer, at) in [("dm1", "bob", 1000), ("dm2", "carol", 2000)] {
            store
                .insert(
                    id,
                    "alice",
                    peer,
                    b"x".to_vec(),
                    at,
                    DeliveryStatus::Delivered,
                    &secret,
                )
                .expect("insert");
        }
        assert_eq!(store.clear_conversation("bob").expect("clear"), 1);
        let peers = store.list_peers("alice").expect("list peers");
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].peer_id, "carol");
        assert_eq!(store.count().expect("count"), 1);
    }
}
