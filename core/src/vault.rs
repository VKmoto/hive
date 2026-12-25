//! Хранилище учётных данных групп (спецификация v2.1, раздел 7).
//!
//! Для шифрования mesh-пакетов клиенту нужен ключ группы, который
//! выводится из `(group_id, epoch, password)` ([`crate::crypto::derive_group_key`]).
//! [`GroupVault`] хранит эти параметры в SQLite (приватная директория
//! приложения, как [`crate::storage::Storage`]), чтобы ключ мог быть
//! выведен при каждом запуске и пережил ротацию пароля/эпохи.
//!
//! ## Модель угроз
//!
//! Пароль группы хранится в открытом виде в приватной директории
//! приложения (там же уже лежат сообщения и DM). Это базовый уровень
//! достаточности (раздел 7): приватная директория приложения недоступна
//! другим приложениям без root-доступа. Шифрование хранилища отложено —
//! ключ шифрования хранилища сам требует ключа (проблема курицы и яйца).
//!
//! Экспортируется в Kotlin как uniffi-объект [`GroupVault`] (паттерн
//! `Arc` + `Mutex`, как [`crate::storage::Storage`]).

use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

/// Ошибка хранилища учётных данных групп. Реализует `std::error::Error`
/// и `uniffi::Error` (требование uniffi 0.33: ручной Display + Error).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum GroupVaultError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
}

impl std::fmt::Display for GroupVaultError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(msg) => write!(f, "group vault database error: {msg}"),
        }
    }
}

impl std::error::Error for GroupVaultError {}

impl From<rusqlite::Error> for GroupVaultError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Database(e.to_string())
    }
}

/// Учётные данные одной группы: идентификатор, пароль и эпоха ключа.
///
/// [`GroupVault`] хранит несколько групп (ключ — `group_id`); эпоха
/// обновляется при ротации ключа ([`crate::groups::Group::rotate`]).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GroupCredentials {
    /// Идентификатор группы.
    pub group_id: String,
    /// Пароль группы.
    pub password: String,
    /// Эпоха ключа (0 — начальная; растёт при ротации).
    pub epoch: u32,
    /// PQ-секрет эпохи группы (32 байта; этап B, звезда). Пустой, если
    /// группа создана до этапа B (тогда PQ-ключ группы не выводится —
    /// клиент регенерирует секрет при ротации).
    pub pq_secret: Vec<u8>,
}

/// Хранилище учётных данных групп (раздел 7).
///
/// Под `Mutex<Connection>`: uniffi-объекты передаются через `Arc`.
#[derive(Debug, uniffi::Object)]
pub struct GroupVault {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl GroupVault {
    /// Открывает (или создаёт) хранилище учётных данных по пути к файлу
    /// SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, GroupVaultError> {
        let conn = Connection::open(path)?;
        let vault = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        vault.init_schema()?;
        Ok(vault)
    }

    /// Сохраняет (или обновляет) учётные данные группы. Повторный вызов
    /// для той же `group_id` заменяет пароль и эпоху (смена пароля при
    /// входе в уже известную группу).
    pub fn save(&self, group_id: &str, password: &str, epoch: u32) -> Result<(), GroupVaultError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO group_credentials (
                group_id, password, epoch, pq_secret
             ) VALUES (?1, ?2, ?3, x'')",
            params![group_id, password, epoch as i64],
        )?;
        Ok(())
    }

    /// Возвращает учётные данные группы или `None`, если группа не
    /// сохранена.
    pub fn get(&self, group_id: &str) -> Result<Option<GroupCredentials>, GroupVaultError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT group_id, password, epoch, pq_secret FROM group_credentials WHERE group_id = ?1",
        )?;
        let mut rows = stmt.query(params![group_id])?;
        match rows.next()? {
            Some(row) => Ok(Some(GroupCredentials {
                group_id: row.get(0)?,
                password: row.get(1)?,
                epoch: row.get::<_, i64>(2)? as u32,
                pq_secret: row.get(3)?,
            })),
            None => Ok(None),
        }
    }

    /// Возвращает идентификаторы всех сохранённых групп в стабильном порядке.
    /// Пароли и секреты наружу через этот список не выходят: UI нужен только
    /// выбор группы, а пароль остаётся внутри vault.
    pub fn list_group_ids(&self) -> Result<Vec<String>, GroupVaultError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT group_id FROM group_credentials ORDER BY group_id COLLATE NOCASE, group_id",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut group_ids = Vec::new();
        for row in rows {
            group_ids.push(row?);
        }
        Ok(group_ids)
    }

    /// Обновляет эпоху ключа группы (ротация пароля/состава, раздел 3).
    /// При смене эпохи PQ-секрет сбрасывается в пустой: новый секрет
    /// эпохи клиент должен получить (welcome DM или QR) и сохранить через
    /// [`set_pq_secret`](Self::set_pq_secret).
    pub fn set_epoch(&self, group_id: &str, epoch: u32) -> Result<(), GroupVaultError> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE group_credentials SET epoch = ?1, pq_secret = x'' WHERE group_id = ?2",
            params![epoch as i64, group_id],
        )?;
        Ok(())
    }

    /// Сохраняет PQ-секрет эпохи группы (этап B). Вызывается клиентом при
    /// получении секрета (welcome DM / QR) и при ротации.
    pub fn set_pq_secret(&self, group_id: &str, pq_secret: &[u8]) -> Result<(), GroupVaultError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE group_credentials SET pq_secret = ?1 WHERE group_id = ?2",
            params![pq_secret, group_id],
        )?;
        if changed == 0 {
            return Err(GroupVaultError::Database(format!(
                "group not found: {group_id}"
            )));
        }
        Ok(())
    }

    /// Обновляет пароль группы (смена пароля, раздел 3). Возвращает
    /// [`GroupVaultError::Database`], если группа не найдена — обновить
    /// нечего.
    pub fn set_password(&self, group_id: &str, password: &str) -> Result<(), GroupVaultError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE group_credentials SET password = ?1 WHERE group_id = ?2",
            params![password, group_id],
        )?;
        if changed == 0 {
            return Err(GroupVaultError::Database(format!(
                "group not found: {group_id}"
            )));
        }
        Ok(())
    }

    /// Удаляет учётные данные группы.
    pub fn remove(&self, group_id: &str) -> Result<(), GroupVaultError> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM group_credentials WHERE group_id = ?1",
            params![group_id],
        )?;
        Ok(())
    }
}

impl GroupVault {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, GroupVaultError> {
        self.conn
            .lock()
            .map_err(|_| GroupVaultError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища (таблица + индекс).
    fn init_schema(&self) -> Result<(), GroupVaultError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS group_credentials (
                group_id TEXT PRIMARY KEY,
                password TEXT NOT NULL,
                epoch INTEGER NOT NULL,
                pq_secret BLOB NOT NULL
             )",
            [],
        )?;
        // Миграция БД до этапа B: добавляем pq_secret, если его ещё нет.
        let exists: bool = conn
            .prepare(
                "SELECT COUNT(*) FROM pragma_table_info('group_credentials') WHERE name = 'pq_secret'",
            )?
            .query_row([], |row| row.get::<_, i64>(0))
            .map(|n| n > 0)?;
        if !exists {
            conn.execute(
                "ALTER TABLE group_credentials ADD COLUMN pq_secret BLOB NOT NULL DEFAULT x''",
                [],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> GroupVault {
        let conn = Connection::open_in_memory().expect("in-memory db");
        let vault = GroupVault {
            conn: Mutex::new(conn),
        };
        vault.init_schema().expect("schema");
        vault
    }

    #[test]
    fn save_and_get_roundtrip() {
        let vault = vault();
        vault.save("group-1", "secret", 0).expect("save");
        let creds = vault.get("group-1").expect("get").expect("present");
        assert_eq!(creds.group_id, "group-1");
        assert_eq!(creds.password, "secret");
        assert_eq!(creds.epoch, 0);
        // PQ-секрет по умолчанию пуст (этап B секреты приходят отдельно).
        assert!(creds.pq_secret.is_empty());
    }

    #[test]
    fn save_replaces_existing() {
        let vault = vault();
        vault.save("group-1", "old", 0).expect("save");
        vault.save("group-1", "new", 3).expect("save again");
        let creds = vault.get("group-1").expect("get").expect("present");
        assert_eq!(creds.password, "new");
        assert_eq!(creds.epoch, 3);
    }

    #[test]
    fn missing_group_returns_none() {
        let vault = vault();
        assert!(vault.get("nope").expect("get").is_none());
    }

    #[test]
    fn list_group_ids_returns_only_saved_ids_in_stable_order() {
        let vault = vault();
        assert!(vault.list_group_ids().expect("empty list").is_empty());
        vault.save("group-b", "secret-b", 0).expect("save b");
        vault.save("group-a", "secret-a", 0).expect("save a");
        assert_eq!(
            vault.list_group_ids().expect("list"),
            vec!["group-a".to_owned(), "group-b".to_owned()]
        );
    }

    #[test]
    fn set_epoch_updates_epoch_and_resets_pq_secret() {
        let vault = vault();
        vault.save("group-1", "secret", 0).expect("save");
        vault
            .set_pq_secret("group-1", &[0x11u8; 32])
            .expect("set pq secret");
        let creds = vault.get("group-1").expect("get").expect("present");
        assert_eq!(creds.pq_secret, vec![0x11u8; 32]);
        // Ротация эпохи сбрасывает PQ-секрет: секрет новой эпохи клиент
        // должен получить заново.
        vault.set_epoch("group-1", 5).expect("set epoch");
        let creds = vault.get("group-1").expect("get").expect("present");
        assert_eq!(creds.epoch, 5);
        assert!(creds.pq_secret.is_empty());
    }

    #[test]
    fn set_pq_secret_missing_group_errors() {
        let vault = vault();
        assert!(vault.set_pq_secret("nope", &[0u8; 32]).is_err());
    }

    #[test]
    fn set_password_updates_password() {
        let vault = vault();
        vault.save("group-1", "old", 0).expect("save");
        vault.set_password("group-1", "new").expect("set password");
        let creds = vault.get("group-1").expect("get").expect("present");
        assert_eq!(creds.password, "new");
    }

    #[test]
    fn set_password_missing_group_errors() {
        let vault = vault();
        assert!(vault.set_password("nope", "x").is_err());
    }

    #[test]
    fn remove_deletes_credentials() {
        let vault = vault();
        vault.save("group-1", "secret", 0).expect("save");
        vault.remove("group-1").expect("remove");
        assert!(vault.get("group-1").expect("get").is_none());
    }
}
