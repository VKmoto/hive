//! Реестр дедупликации по [`MessageId`] (спецификация v2.1, разделы 2.3, 5.2).
//!
//! Персистентный: идентификаторы хранятся в SQLite и **переживают рестарт
//! приложения** — после перезапуска клиента уже виденные сообщения не
//! обрабатываются заново (дубликаты из mesh отбрасываются).
//!
//! Экспортируется в Kotlin как uniffi-объект (паттерн `Arc` +
//! `Mutex<Connection>`, как [`crate::storage::Storage`]).

use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

use crate::types::MessageId;

/// Ошибка реестра дедупликации. Реализует `std::error::Error` и
/// `uniffi::Error` (требование uniffi 0.33: ручной Display + Error).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum DedupError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
}

impl std::fmt::Display for DedupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(msg) => write!(f, "dedup store error: {msg}"),
        }
    }
}

impl std::error::Error for DedupError {}

impl From<rusqlite::Error> for DedupError {
    fn from(e: rusqlite::Error) -> Self {
        DedupError::Database(e.to_string())
    }
}

/// Реестр дедупликации в SQLite (разделы 2.3, 5.2).
///
/// Хранит уже известные идентификаторы; [`Dedup::insert`] возвращает `false`,
/// если идентификатор уже встречался (дубликат). Под `Mutex<Connection>`:
/// uniffi-объекты передаются через `Arc` (паттерн [`crate::storage::Storage`]).
#[derive(Debug, uniffi::Object)]
pub struct Dedup {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl Dedup {
    /// Открывает (или создаёт) реестр дедупликации по пути к файлу SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, DedupError> {
        let conn = Connection::open(path)?;
        let dedup = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        dedup.init_schema()?;
        Ok(dedup)
    }

    /// Регистрирует идентификатор. Возвращает `true`, если сообщение новое,
    /// и `false`, если это дубликат (идентификатор уже встречался).
    pub fn insert(&self, id: &str) -> Result<bool, DedupError> {
        let conn = self.lock()?;
        // INSERT OR IGNORE: при существующем id изменения нет (changes = 0),
        // при новом — строка добавлена (changes = 1).
        let changed = conn.execute(
            "INSERT OR IGNORE INTO seen_ids (id) VALUES (?1)",
            params![id],
        )?;
        Ok(changed > 0)
    }

    /// Проверяет, встречался ли идентификатор, без регистрации.
    pub fn contains(&self, id: &str) -> Result<bool, DedupError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare("SELECT 1 FROM seen_ids WHERE id = ?1 LIMIT 1")?;
        let mut rows = stmt.query(params![id])?;
        Ok(rows.next()?.is_some())
    }
}

impl Dedup {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DedupError> {
        self.conn
            .lock()
            .map_err(|_| DedupError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему реестра (таблица идентификаторов).
    fn init_schema(&self) -> Result<(), DedupError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS seen_ids (
                id TEXT PRIMARY KEY
             )",
            [],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dedup() -> Arc<Dedup> {
        Dedup::open(":memory:").expect("open in-memory dedup")
    }

    #[test]
    fn insert_is_idempotent() {
        let dedup = dedup();
        assert!(dedup.insert("m1").expect("insert"));
        assert!(!dedup.insert("m1").expect("insert"));
        assert!(dedup.contains("m1").expect("contains"));
        assert!(!dedup.contains("m2").expect("contains"));
    }

    #[test]
    fn distinct_ids_are_independent() {
        let dedup = dedup();
        assert!(dedup.insert("a").expect("insert a"));
        assert!(dedup.insert("b").expect("insert b"));
        assert!(!dedup.insert("a").expect("insert a"));
        assert!(dedup.contains("a").expect("contains a"));
        assert!(dedup.contains("b").expect("contains b"));
    }
}
