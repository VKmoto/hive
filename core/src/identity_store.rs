//! Хранилище identity keypair участника (этап 17, MLS).
//!
//! `IdentityStore` — SQLite-таблица `identity_keys` (отдельный файл
//! `roy_identity.db`). Хранит **один** keypair на устройство (один
//! participant на устройство — модель Signal).
//!
//! ## Безопасность
//!
//! `secret_key` хранится в открытом виде в SQLite (прототип этапа 17).
//! В продакшене нужно:
//! - шифровать secret_key at rest (Android Keystore / EncryptedFile);
//! - или хранить в приватной директории с ограничениями ОС.
//!
//! Для этапа 17 (минимальная версия) — открытый SQLite, TODO добавлен.
//!
//! ## Экспорт
//!
//! uniffi-объект (паттерн `Arc` + `Mutex`, как [`crate::storage::Storage`]).

use std::sync::{Arc, Mutex};

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use getrandom::fill;
use rusqlite::{params, Connection};

use crate::identity::{generate_identity_keypair, IdentityKeyPair};

/// Ошибка хранилища identity keys. Реализует `std::error::Error` и
/// `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum IdentityStoreError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
    /// Критическая ошибка: keypair не найден и не может быть создан.
    KeyPairMissing,
    /// Ключ шифрования невалидной длины (не 32 байта).
    InvalidEncryptionKey,
}

impl std::fmt::Display for IdentityStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(msg) => write!(f, "identity store database error: {msg}"),
            Self::KeyPairMissing => write!(f, "identity keypair missing"),
            Self::InvalidEncryptionKey => write!(f, "invalid encryption key length"),
        }
    }
}

impl std::error::Error for IdentityStoreError {}

impl From<rusqlite::Error> for IdentityStoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Database(e.to_string())
    }
}

/// Хранилище identity keypair участника.
///
/// Под `Mutex<Connection>`: uniffi-объекты передаются через `Arc`
/// (паттерн [`crate::storage::Storage`]).
///
/// `encryption_key` — ключ AES-256-GCM из Android Keystore (Non-extractable).
/// Используется для шифрования secret_key at rest (этап 17, MLS).
#[derive(Debug, uniffi::Object)]
pub struct IdentityStore {
    conn: Mutex<Connection>,
    encryption_key: Vec<u8>,
}

#[uniffi::export]
impl IdentityStore {
    /// Открывает (или создаёт) хранилище identity keys по пути к файлу SQLite.
    ///
    /// `encryption_key` — 32-байтный ключ AES-256-GCM из Android Keystore
    /// (Non-extractable). Используется для шифрования secret_key at rest
    /// (этап 17, MLS).
    #[uniffi::constructor]
    pub fn open(path: &str, encryption_key: &[u8]) -> Result<Arc<Self>, IdentityStoreError> {
        if encryption_key.len() != 32 {
            return Err(IdentityStoreError::InvalidEncryptionKey);
        }
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
            encryption_key: encryption_key.to_vec(),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Возвращает существующий keypair или генерирует новый (один на
    /// устройство). Keypair хранится в таблице `identity_keys` (одна строка
    /// с id=1). secret_key шифруется AES-256-GCM ключом из Android Keystore
    /// (этап 17, MLS).
    pub fn get_or_create(&self) -> Result<IdentityKeyPair, IdentityStoreError> {
        let conn = self.lock()?;
        // Пробуем прочитать существующий keypair.
        let existing: Result<(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>), rusqlite::Error> = conn.query_row(
            "SELECT secret_key, public_key, secret_signing_key, public_signing_key
             FROM identity_keys WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        );
        match existing {
            Ok((encrypted_secret, public, encrypted_signing, signing_public)) => {
                // Дешифруем secret_key и secret_signing_key.
                let secret = decrypt_bytes(&encrypted_secret, &self.encryption_key)
                    .map_err(|_| IdentityStoreError::KeyPairMissing)?;
                let signing = decrypt_bytes(&encrypted_signing, &self.encryption_key)
                    .map_err(|_| IdentityStoreError::KeyPairMissing)?;
                Ok(IdentityKeyPair {
                    secret_key: secret,
                    public_key: public,
                    secret_signing_key: signing,
                    public_signing_key: signing_public,
                })
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                // Генерируем новый keypair и сохраняем.
                let kp =
                    generate_identity_keypair().map_err(|_| IdentityStoreError::KeyPairMissing)?;
                // Шифруем secret_key и secret_signing_key перед записью.
                let encrypted_secret = encrypt_bytes(&kp.secret_key, &self.encryption_key)
                    .map_err(|_| IdentityStoreError::KeyPairMissing)?;
                let encrypted_signing = encrypt_bytes(&kp.secret_signing_key, &self.encryption_key)
                    .map_err(|_| IdentityStoreError::KeyPairMissing)?;
                conn.execute(
                    "INSERT OR REPLACE INTO identity_keys
                     (id, secret_key, public_key, secret_signing_key, public_signing_key)
                     VALUES (1, ?1, ?2, ?3, ?4)",
                    params![encrypted_secret, kp.public_key, encrypted_signing, kp.public_signing_key],
                )?;
                Ok(kp)
            }
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Проверяет, есть ли уже keypair в хранилище.
    pub fn has_keypair(&self) -> Result<bool, IdentityStoreError> {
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
                secret_key BLOB NOT NULL,
                public_key BLOB NOT NULL,
                secret_signing_key BLOB NOT NULL,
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

/// Шифрует байты AES-256-GCM ключом [encryption_key].
/// Формат: `[nonce (12) || ciphertext || tag (16)]`.
fn encrypt_bytes(data: &[u8], encryption_key: &[u8]) -> Result<Vec<u8>, IdentityStoreError> {
    let cipher = Aes256Gcm::new_from_slice(encryption_key)
        .map_err(|_| IdentityStoreError::KeyPairMissing)?;
    let mut nonce = [0u8; 12];
    fill(&mut nonce).map_err(|_| IdentityStoreError::KeyPairMissing)?;
    let nonce = Nonce::try_from(&nonce[..]).map_err(|_| IdentityStoreError::KeyPairMissing)?;
    let ciphertext = cipher
        .encrypt(&nonce, data)
        .map_err(|_| IdentityStoreError::KeyPairMissing)?;
    let mut result = Vec::with_capacity(12 + ciphertext.len());
    result.extend_from_slice(&nonce);
    result.extend_from_slice(&ciphertext);
    Ok(result)
}

/// Дешифрует байты AES-256-GCM ключом [encryption_key].
/// Формат: `[nonce (12) || ciphertext || tag (16)]`.
fn decrypt_bytes(encrypted: &[u8], encryption_key: &[u8]) -> Result<Vec<u8>, IdentityStoreError> {
    if encrypted.len() < 12 + 16 {
        return Err(IdentityStoreError::KeyPairMissing);
    }
    let cipher = Aes256Gcm::new_from_slice(encryption_key)
        .map_err(|_| IdentityStoreError::KeyPairMissing)?;
    let (nonce_bytes, ciphertext) = encrypted.split_at(12);
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| IdentityStoreError::KeyPairMissing)?;
    let plaintext = cipher
        .decrypt(&nonce, ciphertext)
        .map_err(|_| IdentityStoreError::KeyPairMissing)?;
    Ok(plaintext)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_encryption_key() -> Vec<u8> {
        vec![0u8; 32] // Тестовый ключ (все нули).
    }

    #[test]
    fn get_or_create_generates_new_keypair() {
        let store = IdentityStore::open(":memory:", &test_encryption_key()).expect("open");
        assert!(!store.has_keypair().expect("has"));
        let kp = store.get_or_create().expect("get_or_create");
        assert_eq!(kp.secret_key.len(), 32);
        assert_eq!(kp.public_key.len(), 32);
        assert_eq!(kp.secret_signing_key.len(), 32);
        assert_eq!(kp.public_signing_key.len(), 32);
        assert!(store.has_keypair().expect("has"));
    }

    #[test]
    fn get_or_create_returns_same_keypair() {
        let store = IdentityStore::open(":memory:", &test_encryption_key()).expect("open");
        let kp1 = store.get_or_create().expect("kp1");
        let kp2 = store.get_or_create().expect("kp2");
        assert_eq!(kp1, kp2);
    }

    #[test]
    fn peer_keys_roundtrip() {
        let store = IdentityStore::open(":memory:", &test_encryption_key()).expect("open");
        let key = vec![1u8; 32];
        store.save_peer_key("alice", &key).expect("save");
        let loaded = store.get_peer_key("alice").expect("get");
        assert_eq!(loaded, Some(key));
        assert!(store.get_peer_key("bob").expect("get missing").is_none());
    }

    #[test]
    fn list_peers_returns_sorted() {
        let store = IdentityStore::open(":memory:", &test_encryption_key()).expect("open");
        let key = vec![1u8; 32];
        store.save_peer_key("bob", &key).expect("save bob");
        store.save_peer_key("alice", &key).expect("save alice");
        let peers = store.list_peers().expect("list");
        assert_eq!(peers, vec!["alice".to_string(), "bob".to_string()]);
    }

    #[test]
    fn invalid_encryption_key_is_error() {
        let short_key = vec![0u8; 16];
        let result = IdentityStore::open(":memory:", &short_key);
        assert!(result.is_err());
    }
}
