//! Хранилище identity keypair участника (этап 17, MLS; этап B: PQ).
//!
//! `IdentityStore` — SQLite-таблица `identity_keys` (отдельный файл
//! `roy_identity.db`). Хранит **один** keypair на устройство (модель Signal)
//! и полный набор публичных ключей участников (peer store).
//!
//! ## Безопасность (secret_key at rest)
//!
//! Приватные ключи (`secret_blob`, `secret_signing_blob`, `secret_kem_blob`,
//! `secret_signing_pq_blob`) и KEM-секреты пар хранятся в БД **только в
//! зашифрованном виде**: Kotlin-клиент шифрует их AES-256-GCM ключом из
//! Android Keystore (Non-extractable, TEE/StrongBox) до записи и
//! расшифровывает только в памяти процесса. Rust-ядро operates с
//! непрозрачным blob'ом: при чтении из БД plaintext секретов не существует.
//! Доступ к БД-файлу без ключа Keystore не даёт ни одного секрета
//! (spec §7: «доступ к чужим DM технически невозможен»).
//!
//! Публичные ключи (`public_key`, `public_signing_key`, `public_kem_key`,
//! `public_signing_key_pq` и полный набор публичных ключей участников)
//! хранятся открыто — они и предназначены для передачи другим участникам.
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
/// Все `secret_*` — ciphertext (nonce || ciphertext || tag), зашифрованный
/// ключом Android Keystore на стороне клиента. Rust-ядро не расшифровывает
/// их — только хранит и отдаёт обратно.
///
/// PQ-поля добавлены на этапе B (ML-KEM-768 + ML-DSA-65). Для старого
/// keypair (до этапа B) PQ-поля пусты: клиент регенерирует PQ-пары и
/// перезаписывает запись (см. migration в Kotlin-клиенте).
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
    /// Зашифрованный приватный seed ML-KEM (64 байта; этап B).
    pub secret_kem_blob: Vec<u8>,
    /// Публичный encapsulation key ML-KEM (открыто; этап B).
    pub public_kem_key: Vec<u8>,
    /// Зашифрованный приватный seed ML-DSA (32 байта; этап B).
    pub secret_signing_pq_blob: Vec<u8>,
    /// Публичный verifying key ML-DSA (открыто; этап B).
    pub public_signing_key_pq: Vec<u8>,
}

/// Полный публичный набор ключей участника (этап B) — для peer store.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PeerPublicKeys {
    /// Идентификатор участника.
    pub peer_id: String,
    /// Публичный ключ X25519 (32 байта).
    pub x25519_public: Vec<u8>,
    /// Публичный encapsulation key ML-KEM (1184 байта).
    pub mlkem_public: Vec<u8>,
    /// Публичный ключ Ed25519 (32 байта).
    pub ed25519_public: Vec<u8>,
    /// Публичный verifying key ML-DSA (1952 байта).
    pub mldsa_public: Vec<u8>,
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
             (id, secret_blob, public_key, secret_signing_blob, public_signing_key,
              secret_kem_blob, public_kem_key, secret_signing_pq_blob,
              public_signing_key_pq)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                identities.secret_blob,
                identities.public_key,
                identities.secret_signing_blob,
                identities.public_signing_key,
                identities.secret_kem_blob,
                identities.public_kem_key,
                identities.secret_signing_pq_blob,
                identities.public_signing_key_pq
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
            "SELECT secret_blob, public_key, secret_signing_blob, public_signing_key,
                    secret_kem_blob, public_kem_key, secret_signing_pq_blob,
                    public_signing_key_pq
             FROM identity_keys WHERE id = 1",
            [],
            |row| {
                Ok(IdentityBlobs {
                    secret_blob: row.get(0)?,
                    public_key: row.get(1)?,
                    secret_signing_blob: row.get(2)?,
                    public_signing_key: row.get(3)?,
                    secret_kem_blob: row.get(4)?,
                    public_kem_key: row.get(5)?,
                    secret_signing_pq_blob: row.get(6)?,
                    public_signing_key_pq: row.get(7)?,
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

    /// Сохраняет полный публичный набор ключей участника (этап B):
    /// peer_id → {x25519_pk, mlkem_ek, ed25519_pk, mldsa_vk}. Используется
    /// для ECDH при шифровании DM и для инкапсуляции ML-KEM.
    /// Перезаписывает существующий набор (обновление при повторном exchange).
    pub fn save_peer_public_keys(
        &self,
        peer_id: &str,
        keys: PeerPublicKeys,
    ) -> Result<(), IdentityStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO peer_keys
             (peer_id, public_key, mlkem_public, ed25519_public, mldsa_public)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                peer_id,
                keys.x25519_public,
                keys.mlkem_public,
                keys.ed25519_public,
                keys.mldsa_public
            ],
        )?;
        Ok(())
    }

    /// Возвращает полный публичный набор ключей участника или `None`, если
    /// ключи не найдены.
    pub fn get_peer_public_keys(
        &self,
        peer_id: &str,
    ) -> Result<Option<PeerPublicKeys>, IdentityStoreError> {
        let conn = self.lock()?;
        let result: Result<PeerPublicKeys, rusqlite::Error> = conn.query_row(
            "SELECT peer_id, public_key, mlkem_public, ed25519_public, mldsa_public
             FROM peer_keys WHERE peer_id = ?1",
            params![peer_id],
            |row| {
                Ok(PeerPublicKeys {
                    peer_id: row.get(0)?,
                    x25519_public: row.get(1)?,
                    mlkem_public: row.get(2)?,
                    ed25519_public: row.get(3)?,
                    mldsa_public: row.get(4)?,
                })
            },
        );
        match result {
            Ok(keys) => Ok(Some(keys)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Сохраняет только X25519-ключ участника (этап 17): peer_id →
    /// public_key (X25519, 32 байта). Используется старым клиентом до
    /// этапа B (ECDH без PQ). PQ-колонки заполняются пустыми.
    /// Перезаписывает существующий ключ (обновление при повторном exchange).
    pub fn save_peer_key(
        &self,
        peer_id: &str,
        public_key: &[u8],
    ) -> Result<(), IdentityStoreError> {
        self.save_peer_public_keys(
            peer_id,
            PeerPublicKeys {
                peer_id: peer_id.to_owned(),
                x25519_public: public_key.to_vec(),
                mlkem_public: vec![],
                ed25519_public: vec![],
                mldsa_public: vec![],
            },
        )
    }

    /// Возвращает X25519-ключ участника или `None`, если ключ не найден.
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

    /// Сохраняет публичные ключи участника в области группы (peer_id теперь
    /// group-scoped). Старая таблица `peer_keys` не используется новыми
    /// вызовами.
    pub fn save_group_peer_public_keys(
        &self,
        group_id: &str,
        peer_id: &str,
        keys: PeerPublicKeys,
    ) -> Result<(), IdentityStoreError> {
        if group_id.is_empty() || peer_id.is_empty() || keys.x25519_public.len() != 32 {
            return Err(IdentityStoreError::Database(
                "invalid group peer keys".to_owned(),
            ));
        }
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO group_peer_keys
             (group_id, peer_id, public_key, mlkem_public, ed25519_public, mldsa_public)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                group_id,
                peer_id,
                keys.x25519_public,
                keys.mlkem_public,
                keys.ed25519_public,
                keys.mldsa_public
            ],
        )?;
        Ok(())
    }

    /// Возвращает ключи участника `peer_id` в группе `group_id`.
    pub fn get_group_peer_public_keys(
        &self,
        group_id: &str,
        peer_id: &str,
    ) -> Result<Option<PeerPublicKeys>, IdentityStoreError> {
        let conn = self.lock()?;
        let result: Result<PeerPublicKeys, rusqlite::Error> = conn.query_row(
            "SELECT public_key, mlkem_public, ed25519_public, mldsa_public
             FROM group_peer_keys WHERE group_id = ?1 AND peer_id = ?2",
            params![group_id, peer_id],
            |row| {
                Ok(PeerPublicKeys {
                    peer_id: peer_id.to_owned(),
                    x25519_public: row.get(0)?,
                    mlkem_public: row.get(1)?,
                    ed25519_public: row.get(2)?,
                    mldsa_public: row.get(3)?,
                })
            },
        );
        match result {
            Ok(keys) => Ok(Some(keys)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Возвращает group-scoped peer_id участников этой группы.
    pub fn list_group_peers(&self, group_id: &str) -> Result<Vec<String>, IdentityStoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT peer_id FROM group_peer_keys WHERE group_id = ?1 ORDER BY peer_id")?;
        let rows = stmt.query_map(params![group_id], |row| row.get::<_, String>(0))?;
        let mut peers = Vec::new();
        for row in rows {
            peers.push(row?);
        }
        Ok(peers)
    }

    /// Сохраняет публичные ключи устройства для DM-адресации по X25519 pk.
    pub fn save_dm_peer_public_keys(&self, keys: PeerPublicKeys) -> Result<(), IdentityStoreError> {
        if keys.x25519_public.len() != 32 {
            return Err(IdentityStoreError::Database(
                "invalid DM public key length".to_owned(),
            ));
        }
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO dm_peer_keys
             (x25519_public, mlkem_public, ed25519_public, mldsa_public)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                keys.x25519_public,
                keys.mlkem_public,
                keys.ed25519_public,
                keys.mldsa_public
            ],
        )?;
        Ok(())
    }

    /// Находит публичные ключи устройства по X25519 pk для DM.
    pub fn get_dm_peer_public_keys(
        &self,
        x25519_public: &[u8],
    ) -> Result<Option<PeerPublicKeys>, IdentityStoreError> {
        if x25519_public.len() != 32 {
            return Ok(None);
        }
        let conn = self.lock()?;
        let result: Result<PeerPublicKeys, rusqlite::Error> = conn.query_row(
            "SELECT x25519_public, mlkem_public, ed25519_public, mldsa_public
             FROM dm_peer_keys WHERE x25519_public = ?1",
            params![x25519_public],
            |row| {
                let public_key: Vec<u8> = row.get(0)?;
                let peer_id = public_key.iter().map(|b| format!("{b:02x}")).collect();
                Ok(PeerPublicKeys {
                    peer_id,
                    x25519_public: public_key,
                    mlkem_public: row.get(1)?,
                    ed25519_public: row.get(2)?,
                    mldsa_public: row.get(3)?,
                })
            },
        );
        match result {
            Ok(keys) => Ok(Some(keys)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Сохраняет KEM-секрет пары (этап B): participant_a/participant_b →
    /// зашифрованный blob (ML-KEM общий секрет, nonce || ciphertext ||
    /// tag, шифруется Android Keystore на стороне клиента).
    ///
    /// Ключ пары симметричен: оба участника хранят один и тот же секрет под
    /// одним и тем же упорядоченным парным идентификатором (peer_a <=
    /// peer_b). При повторном сохранении (новый exchange/ротация) —
    /// перезапись.
    pub fn save_dm_shared_secret(
        &self,
        participant_a: &str,
        participant_b: &str,
        secret_blob: &[u8],
    ) -> Result<(), IdentityStoreError> {
        let (first, second) = if participant_a <= participant_b {
            (participant_a, participant_b)
        } else {
            (participant_b, participant_a)
        };
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO dm_shared_secrets
             (participant_a, participant_b, secret_blob) VALUES (?1, ?2, ?3)",
            params![first, second, secret_blob],
        )?;
        Ok(())
    }

    /// Возвращает зашифрованный KEM-секрет пары или `None`, если секрет не
    /// сохранялся.
    pub fn get_dm_shared_secret(
        &self,
        participant_a: &str,
        participant_b: &str,
    ) -> Result<Option<Vec<u8>>, IdentityStoreError> {
        let (first, second) = if participant_a <= participant_b {
            (participant_a, participant_b)
        } else {
            (participant_b, participant_a)
        };
        let conn = self.lock()?;
        let result: Result<Vec<u8>, rusqlite::Error> = conn.query_row(
            "SELECT secret_blob FROM dm_shared_secrets
             WHERE participant_a = ?1 AND participant_b = ?2",
            params![first, second],
            |row| row.get(0),
        );
        match result {
            Ok(blob) => Ok(Some(blob)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(IdentityStoreError::Database(e.to_string())),
        }
    }

    /// Удаляет KEM-секрет пары (этап B). Используется при ротации ключей
    /// пары: старый секрет становится невалидным и не должен пережить
    /// ротацию.
    pub fn delete_dm_shared_secret(
        &self,
        participant_a: &str,
        participant_b: &str,
    ) -> Result<(), IdentityStoreError> {
        let (first, second) = if participant_a <= participant_b {
            (participant_a, participant_b)
        } else {
            (participant_b, participant_a)
        };
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM dm_shared_secrets
             WHERE participant_a = ?1 AND participant_b = ?2",
            params![first, second],
        )?;
        Ok(())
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
                public_signing_key BLOB NOT NULL,
                secret_kem_blob BLOB NOT NULL,
                public_kem_key BLOB NOT NULL,
                secret_signing_pq_blob BLOB NOT NULL,
                public_signing_key_pq BLOB NOT NULL
             )",
            [],
        )?;
        // Миграция БД этапа 17 (старые установки): добавляем PQ-колонки,
        // если их ещё нет. Для новой БД все колонки уже есть в CREATE.
        for column in [
            "secret_kem_blob",
            "public_kem_key",
            "secret_signing_pq_blob",
            "public_signing_key_pq",
        ] {
            let exists: bool = conn
                .prepare(&format!(
                    "SELECT COUNT(*) FROM pragma_table_info('identity_keys') WHERE name = '{column}'"
                ))?
                .query_row([], |row| row.get::<_, i64>(0))
                .map(|n| n > 0)?;
            if !exists {
                conn.execute(
                    &format!(
                        "ALTER TABLE identity_keys ADD COLUMN {column} BLOB NOT NULL DEFAULT x''"
                    ),
                    [],
                )?;
            }
        }
        // Таблица публичных ключей других участников (этап 17, MLS; этап B):
        // peer_id → полный набор публичных ключей. PQ-колонки пустые, если
        // ключи получены в обмене v1.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS peer_keys (
                peer_id TEXT PRIMARY KEY,
                public_key BLOB NOT NULL,
                mlkem_public BLOB NOT NULL,
                ed25519_public BLOB NOT NULL,
                mldsa_public BLOB NOT NULL
             )",
            [],
        )?;
        for column in ["mlkem_public", "ed25519_public", "mldsa_public"] {
            let exists: bool = conn
                .prepare(&format!(
                    "SELECT COUNT(*) FROM pragma_table_info('peer_keys') WHERE name = '{column}'"
                ))?
                .query_row([], |row| row.get::<_, i64>(0))
                .map(|n| n > 0)?;
            if !exists {
                conn.execute(
                    &format!("ALTER TABLE peer_keys ADD COLUMN {column} BLOB NOT NULL DEFAULT x''"),
                    [],
                )?;
            }
        }
        // Группо-зависимые публичные ключи участников и глобальный (по
        // X25519 pk) справочник устройств для DM. Старая таблица peer_keys
        // выше сохранена только для переходной совместимости.
        conn.execute(
            "CREATE TABLE IF NOT EXISTS group_peer_keys (
                group_id TEXT NOT NULL,
                peer_id TEXT NOT NULL,
                public_key BLOB NOT NULL,
                mlkem_public BLOB NOT NULL,
                ed25519_public BLOB NOT NULL,
                mldsa_public BLOB NOT NULL,
                PRIMARY KEY (group_id, peer_id)
             )",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS dm_peer_keys (
                x25519_public BLOB PRIMARY KEY,
                mlkem_public BLOB NOT NULL,
                ed25519_public BLOB NOT NULL,
                mldsa_public BLOB NOT NULL
             )",
            [],
        )?;
        // KEM-секреты пар DM (этап B): упорядоченная пара участников →
        // зашифрованный ML-KEM общий секрет (Keystore на стороне клиента).
        conn.execute(
            "CREATE TABLE IF NOT EXISTS dm_shared_secrets (
                participant_a TEXT NOT NULL,
                participant_b TEXT NOT NULL,
                secret_blob BLOB NOT NULL,
                PRIMARY KEY (participant_a, participant_b)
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
            secret_kem_blob: vec![9, 10, 11],
            public_kem_key: vec![12; 1184],
            secret_signing_pq_blob: vec![13, 14, 15],
            public_signing_key_pq: vec![16; 1952],
        }
    }

    fn peer_keys() -> PeerPublicKeys {
        PeerPublicKeys {
            peer_id: "alice".to_owned(),
            x25519_public: vec![1u8; 32],
            mlkem_public: vec![2u8; 1184],
            ed25519_public: vec![3u8; 32],
            mldsa_public: vec![4u8; 1952],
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
    fn peer_public_keys_roundtrip() {
        let store = IdentityStore::open(":memory:").expect("open");
        store
            .save_peer_public_keys("alice", peer_keys())
            .expect("save");
        let loaded = store
            .get_peer_public_keys("alice")
            .expect("get")
            .expect("present");
        assert_eq!(loaded, peer_keys());
        assert!(store
            .get_peer_public_keys("bob")
            .expect("get missing")
            .is_none());
        // save_peer_key затирает PQ-колонки пустыми (старый клиент).
        store.save_peer_key("alice", &[7u8; 32]).expect("overwrite");
        let overwritten = store
            .get_peer_public_keys("alice")
            .expect("get")
            .expect("present");
        assert_eq!(overwritten.x25519_public, vec![7u8; 32]);
        assert!(overwritten.mlkem_public.is_empty());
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

    #[test]
    fn dm_shared_secret_roundtrip() {
        let store = IdentityStore::open(":memory:").expect("open");
        let secret = vec![0xAAu8; 48];
        assert!(store
            .get_dm_shared_secret("alice", "bob")
            .expect("get")
            .is_none());
        store
            .save_dm_shared_secret("alice", "bob", &secret)
            .expect("save");
        let loaded = store
            .get_dm_shared_secret("alice", "bob")
            .expect("get")
            .expect("present");
        assert_eq!(loaded, secret);
        // Порядок участников в паре не важен (симметричный ключ пары).
        let loaded_rev = store
            .get_dm_shared_secret("bob", "alice")
            .expect("get rev")
            .expect("present rev");
        assert_eq!(loaded_rev, secret);
        // Перезапись (новая ротация) обновляет секрет.
        let new_secret = vec![0xBBu8; 48];
        store
            .save_dm_shared_secret("alice", "bob", &new_secret)
            .expect("overwrite");
        let overwritten = store
            .get_dm_shared_secret("alice", "bob")
            .expect("get")
            .expect("present");
        assert_eq!(overwritten, new_secret);
    }

    #[test]
    fn delete_dm_shared_secret() {
        let store = IdentityStore::open(":memory:").expect("open");
        store
            .save_dm_shared_secret("alice", "bob", &[0xAAu8; 48])
            .expect("save");
        store
            .delete_dm_shared_secret("bob", "alice")
            .expect("delete");
        assert!(store
            .get_dm_shared_secret("alice", "bob")
            .expect("get")
            .is_none());
    }

    #[test]
    fn group_peer_keys_are_isolated_per_group() {
        let store = IdentityStore::open(":memory:").expect("open");
        let mut expected = peer_keys();
        expected.peer_id = "peer-1".to_owned();
        store
            .save_group_peer_public_keys("g1", "peer-1", peer_keys())
            .expect("save g1");
        let mut other = expected.clone();
        other.x25519_public = vec![9u8; 32];
        store
            .save_group_peer_public_keys("g2", "peer-1", other.clone())
            .expect("save g2");
        assert_eq!(
            store
                .get_group_peer_public_keys("g1", "peer-1")
                .expect("g1"),
            Some(expected)
        );
        assert_eq!(
            store
                .get_group_peer_public_keys("g2", "peer-1")
                .expect("g2"),
            Some(other)
        );
        assert!(store
            .get_group_peer_public_keys("g1", "unknown")
            .expect("missing")
            .is_none());
        assert_eq!(store.list_group_peers("g1").expect("list"), vec!["peer-1"]);
        assert!(store.list_group_peers("g3").expect("empty").is_empty());
        assert!(store
            .save_group_peer_public_keys("", "peer", peer_keys())
            .is_err());
        let mut short = peer_keys();
        short.x25519_public = vec![1u8; 16];
        assert!(store
            .save_group_peer_public_keys("g1", "peer", short)
            .is_err());
    }

    #[test]
    fn dm_peer_keys_are_found_by_x25519_public_key() {
        let store = IdentityStore::open(":memory:").expect("open");
        let keys = peer_keys();
        store.save_dm_peer_public_keys(keys.clone()).expect("save");
        let loaded = store
            .get_dm_peer_public_keys(&[1u8; 32])
            .expect("get")
            .expect("present");
        assert_eq!(loaded.x25519_public, keys.x25519_public);
        assert_eq!(loaded.mlkem_public, keys.mlkem_public);
        assert_eq!(loaded.peer_id, "01".repeat(32));
        assert!(store
            .get_dm_peer_public_keys(&[7u8; 32])
            .expect("missing")
            .is_none());
        assert!(store
            .get_dm_peer_public_keys(&[1u8; 16])
            .expect("short")
            .is_none());
        let mut short = keys;
        short.x25519_public = vec![1u8; 16];
        assert!(store.save_dm_peer_public_keys(short).is_err());
    }
}
