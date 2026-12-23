//! Хранилище identity keypair участника (этап 17, MLS).
//!
//! `IdentityStore` — SQLite-таблица `identity_keys` (отдельный файл
//! `roy_identity.db`). Хранит **один** keypair на устройство (модель Signal).
//!
//! ## Безопасность (secret_key at rest)
//!
//! Приватные ключи (`secret_key`, `secret_signing_key`) хранятся в БД
//! **только в зашифрованном виде**: Kotlin-клиент шифрует их AES-256-GCM
//! ключом из Android Keystore (Non-extractable, TEE/StrongBox) до записи
//! и расшифровывает только в памяти процесса. Rust-ядро operates с
//! непрозрачным blob'ом: при чтении из БД plaintext секретов не существует.
//! Доступ к БД-файлу без ключа Keystore не даёт ни одного секрета
//! (spec §7: «доступ к чужим DM технически невозможен»).
//!
//! Публичные ключи (`public_key`, `public_signing_key`) хранятся открыто —
//! они и предназначены для передачи другим участникам.
//!
//! ## Экспорт
//!
//! uniffi-объект (паттерн `Arc` + `Mutex`, как [`crate::storage::Storage`]).

use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

/// Ошибка хранилища identity keys. Реализует `std::error::Error` и
/// `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum IdentityStoreError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
}

impl std::fmt::Display for IdentityStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(msg) => write!(f, "identity store database error: {msg}"),
        }
    }
}

impl std::error::Error for IdentityStoreError {}

impl From<rusqlite::Error> for IdentityStoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Database(e.to_string())
    }
}

/// Зашифрованные приватные ключи + открытые публичные ключи участника.
///
/// `secret_blob` / `secret_signing_blob` — ciphertext (nonce || ciphertext
/// || tag), зашифрованный ключом Android Keystore на стороне клиента.
/// Rust-ядро не расшифровывает их — только хранит и отдаёт обратно.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IdentityBlobs {
    /// Зашифрованный X25519 secret_key (nonce || ciphertext || tag).
    pub secret_blob: Vec<u8>,
    /// Публичный ключ X25519 (открыто).
    pub public_key: Vec<u8>,
    /// Зашифрованный Ed25519 secret_signing_key.
    pub secret_signing_blob: Vec<u8>,
    /// Публичный ключ Ed25519 (открыто).
    pub public_signing_key: Vec<u8>,
}

/// Хранилище identity keypair участника.
///
/// Под `Mutex<Connection>`: uniffi-объекты передаются через `Arc`
/// (паттерн [`crate::storage::Storage`]).
#[derive(Debug, uniffi::Object)]
pub struct IdentityStore {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl IdentityStore {
    /// Открывает (или создаёт) хранилище identity keys по пути к файлу SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, IdentityStoreError> {
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Сохраняет keypair участника (один на устройство, id=1).
    /// Приватные ключи должны приходить уже зашифрованными (Keystore);
    /// ядро не проверяет содержимое blob'ов.
    pub fn save_identities(&self, identities: IdentityBlobs) -> Result<(), IdentityStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO identity_keys
             (id, secret_blob, public_key, secret_signing_blob, public_signing_key)
             VALUES (1, ?1, ?2, ?3, ?4)",
            params![
                identities.secret_blob,
                identities.public_key,
                identities.secret_signing_blob,
                identities.public_signing_key
            ],
        )?;
        Ok(())
    }

    /// Загружает сохранённый keypair или `None`, если keypair ещё не
    /// сохранялся. Приватные ключи — зашифрованные blob'ы (расшифровка
    /// на стороне клиента, Android Keystore).
    pub fn load_identities(&self) -> Result<Option<IdentityBlobs>, IdentityStoreError> {
        let conn = self.lock()?;
        let result: Result<IdentityBlobs, rusqlite::Error> = conn.query_row(
            "SELECT secret_blob, public_key, secret_signing_blob, public_signing_key
             FROM identity_keys WHERE id = 1",
            [],
            |row| {
                Ok(IdentityBlobs {
                    secret_blob: row.get(0)?,
                    public_key: row.get(1)?,
                    secret_signing_blob: row.get(2)?,
                    public_signing_key: row.get(3)?,
                })
            },
        );
        match result {
            Ok(blobs) => Ok(Some(blobs)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Проверяет, есть ли уже keypair в хранилище.
    pub fn has_identities(&self) -> Result<bool, IdentityStoreError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM identity_keys WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// Сохраняет публичный ключ участника (этап 17, MLS): peer_id →
    /// public_key (X25519, 32 байта). Используется для ECDH при шифровании DM.
    /// Перезаписывает существующий ключ (обновление при повторном exchange).
    pub fn save_peer_key(
        &self,
        peer_id: &str,
        public_key: &[u8],
    ) -> Result<(), IdentityStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO peer_keys (peer_id, public_key) VALUES (?1, ?2)",
            params![peer_id, public_key],
        )?;
        Ok(())
    }

    /// Возвращает публичный ключ участника или `None`, если ключ не найден.
    pub fn get_peer_key(&self, peer_id: &str) -> Result<Option<Vec<u8>>, IdentityStoreError> {
        let conn = self.lock()?;
        let result: Result<Vec<u8>, rusqlite::Error> = conn.query_row(
            "SELECT public_key FROM peer_keys WHERE peer_id = ?1",
            params![peer_id],
            |row| row.get(0),
        );
        match result {
            Ok(key) => Ok(Some(key)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Список всех сохранённых peer_id (для UI: показывать, у кого есть ключ).
    pub fn list_peers(&self) -> Result<Vec<String>, IdentityStoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT peer_id FROM peer_keys ORDER BY peer_id")?;
        let peers = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(peers)
    }
}

impl IdentityStore {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, IdentityStoreError> {
        self.conn
            .lock()
            .map_err(|_| IdentityStoreError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища identity keys.
    fn init_schema(&self) -> Result<(), IdentityStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS identity_keys (
                id INTEGER PRIMARY KEY,
                secret_blob BLOB NOT NULL,
                public_key BLOB NOT NULL,
                secret_signing_blob BLOB NOT NULL,
                public_signing_key BLOB NOT NULL
             )",
            [],
        )?;
        // Таблица публичных ключей других участников (этап 17, MLS):
        // peer_id → public_key (X25519, 32 байта). Используется для ECDH
        // при шифровании DM.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS peer_keys (
                peer_id TEXT PRIMARY KEY,
                public_key BLOB NOT NULL
             )",
            [],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blobs() -> IdentityBlobs {
        IdentityBlobs {
            secret_blob: vec![1, 2, 3],
            public_key: vec![4; 32],
            secret_signing_blob: vec![5, 6, 7],
            public_signing_key: vec![8; 32],
        }
    }

    #[test]
    fn save_load_roundtrip() {
        let store = IdentityStore::open(":memory:").expect("open");
        assert!(!store.has_identities().expect("has"));
        assert!(store.load_identities().expect("load").is_none());
        store.save_identities(blobs()).expect("save");
        assert!(store.has_identities().expect("has"));
        assert_eq!(store.load_identities().expect("load"), Some(blobs()));
    }

    #[test]
    fn save_identities_overwrites() {
        let store = IdentityStore::open(":memory:").expect("open");
        store.save_identities(blobs()).expect("save1");
        let other = IdentityBlobs {
            secret_blob: vec![9],
            ..blobs()
        };
        store.save_identities(other.clone()).expect("save2");
        assert_eq!(store.load_identities().expect("load"), Some(other));
    }

    #[test]
    fn peer_keys_roundtrip() {
        let store = IdentityStore::open(":memory:").expect("open");
        let key = vec![1u8; 32];
        store.save_peer_key("alice", &key).expect("save");
        let loaded = store.get_peer_key("alice").expect("get");
        assert_eq!(loaded, Some(key));
        assert!(store.get_peer_key("bob").expect("get missing").is_none());
    }

    #[test]
    fn list_peers_returns_sorted() {
        let store = IdentityStore::open(":memory:").expect("open");
        let key = vec![1u8; 32];
        store.save_peer_key("bob", &key).expect("save bob");
        store.save_peer_key("alice", &key).expect("save alice");
        let peers = store.list_peers().expect("list");
        assert_eq!(peers, vec!["alice".to_string(), "bob".to_string()]);
    }
}
