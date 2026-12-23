//! Реестр подтверждений доставки и прочтения (спецификация v2.8, раздел 5.5).
//!
//! `DeliveryRegistry` — персистентный SQLite-реестр того, какие участники
//! подтвердили **получение** (`delivered`) и **прочтение** (`read`) каждого
//! сообщения. Используется для индикаторов ✓/✓✓ и меню «Посмотрели»
//! (список прочитавших) в UI исходящих сообщений.
//!
//! Модель (раздел 5.5): каждое устройство-получатель отправляет
//! подтверждение (`DeliveryAck`) исходному отправителю; получивший ACK
//! отправитель регистрирует подтверждение в реестре. Статус сообщения —
//! производный от реестра:
//! - `Sent` — нет ни одного подтверждения;
//! - `Delivered` — есть хотя бы одно подтверждение доставки;
//! - `Read` — есть хотя бы одно подтверждение прочтения.
//!
//! Экспортируется в Kotlin как uniffi-объект (паттерн `Arc` +
//! `Mutex<Connection>`, как [`crate::dedup::Dedup`]).

use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};

/// Тип подтверждения доставки/прочтения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AckKind {
    /// Сообщение получено устройством-получателем.
    Delivered,
    /// Сообщение прочитано получателем.
    Read,
}

/// Ошибка реестра подтверждений. Реализует `std::error::Error` и
/// `uniffi::Error` (требование uniffi 0.33: ручной Display + Error).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum DeliveryRegistryError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
}

impl std::fmt::Display for DeliveryRegistryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(msg) => write!(f, "delivery registry error: {msg}"),
        }
    }
}

impl std::error::Error for DeliveryRegistryError {}

impl From<rusqlite::Error> for DeliveryRegistryError {
    fn from(e: rusqlite::Error) -> Self {
        DeliveryRegistryError::Database(e.to_string())
    }
}

/// Реестр подтверждений доставки/прочтения (раздел 5.5).
///
/// Хранит пары (message_id, peer_id, kind). Под `Mutex<Connection>`:
/// uniffi-объекты передаются через `Arc`.
#[derive(Debug, uniffi::Object)]
pub struct DeliveryRegistry {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl DeliveryRegistry {
    /// Открывает (или создаёт) реестр подтверждений по пути к файлу SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, DeliveryRegistryError> {
        let conn = Connection::open(path)?;
        let registry = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        registry.init_schema()?;
        Ok(registry)
    }

    /// Регистрирует подтверждение `kind` от `peer` для сообщения `message_id`.
    /// Повторное подтверждение той же пары (message, peer, kind) игнорируется
    /// (идемпотентно). Возвращает `true`, если подтверждение новое.
    pub fn record_ack(
        &self,
        message_id: &str,
        peer: &str,
        kind: AckKind,
    ) -> Result<bool, DeliveryRegistryError> {
        let kind_code = ack_kind_code(kind);
        let conn = self.lock()?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO acks (message_id, peer_id, kind) VALUES (?1, ?2, ?3)",
            params![message_id, peer, kind_code],
        )?;
        Ok(changed > 0)
    }

    /// Список участников, подтвердивших `kind` для сообщения `message_id`.
    pub fn acked_peers(
        &self,
        message_id: &str,
        kind: AckKind,
    ) -> Result<Vec<String>, DeliveryRegistryError> {
        let kind_code = ack_kind_code(kind);
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT peer_id FROM acks WHERE message_id = ?1 AND kind = ?2 ORDER BY peer_id",
        )?;
        let rows = stmt.query_map(params![message_id, kind_code], |row| {
            row.get::<_, String>(0)
        })?;
        let mut peers = Vec::new();
        for row in rows {
            peers.push(row?);
        }
        Ok(peers)
    }

    /// Производный статус сообщения (раздел 5.5): `Read`, если есть хотя бы
    /// одно подтверждение прочтения; иначе `Delivered`, если есть хотя бы одно
    /// подтверждение доставки; иначе `Sent` (подтверждений нет).
    pub fn status(&self, message_id: &str) -> Result<RegistryStatus, DeliveryRegistryError> {
        let conn = self.lock()?;
        let read_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM acks WHERE message_id = ?1 AND kind = ?2",
            params![message_id, ack_kind_code(AckKind::Read)],
            |row| row.get(0),
        )?;
        if read_count > 0 {
            return Ok(RegistryStatus::Read);
        }
        let delivered_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM acks WHERE message_id = ?1 AND kind = ?2",
            params![message_id, ack_kind_code(AckKind::Delivered)],
            |row| row.get(0),
        )?;
        if delivered_count > 0 {
            return Ok(RegistryStatus::Delivered);
        }
        Ok(RegistryStatus::Sent)
    }
}

/// Производный статус доставки сообщения по реестру подтверждений (раздел 5.5).
///
/// Отличается от [`crate::types::DeliveryStatus`] (тот хранится в
/// сообщениях): здесь статус **выводится** из реестра подтверждений.
/// uniffi не экспортирует один и тот же тип в двух модулях, поэтому
/// собственный enum. Клиент переводит его в [`crate::types::DeliveryStatus`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RegistryStatus {
    /// Подтверждений нет — сообщение только поставлено в очередь.
    Sent,
    /// Есть хотя бы одно подтверждение доставки.
    Delivered,
    /// Есть хотя бы одно подтверждение прочтения.
    Read,
}

impl DeliveryRegistry {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DeliveryRegistryError> {
        self.conn
            .lock()
            .map_err(|_| DeliveryRegistryError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему реестра (таблица подтверждений + индекс).
    fn init_schema(&self) -> Result<(), DeliveryRegistryError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS acks (
                 message_id TEXT NOT NULL,
                 peer_id TEXT NOT NULL,
                 kind INTEGER NOT NULL,
                 PRIMARY KEY (message_id, peer_id, kind)
             )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_acks_message ON acks (message_id)",
            [],
        )?;
        Ok(())
    }
}

/// Код подтверждения для хранения (0 = delivered, 1 = read).
fn ack_kind_code(kind: AckKind) -> i64 {
    match kind {
        AckKind::Delivered => 0,
        AckKind::Read => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registry() -> Arc<DeliveryRegistry> {
        DeliveryRegistry::open(":memory:").expect("open in-memory registry")
    }

    #[test]
    fn no_acks_is_sent() {
        let reg = registry();
        assert_eq!(reg.status("m1").expect("status"), RegistryStatus::Sent);
    }

    #[test]
    fn delivered_ack_gives_delivered() {
        let reg = registry();
        assert!(reg
            .record_ack("m1", "alice", AckKind::Delivered)
            .expect("record"));
        assert_eq!(reg.status("m1").expect("status"), RegistryStatus::Delivered);
        assert_eq!(
            reg.acked_peers("m1", AckKind::Delivered).expect("peers"),
            vec!["alice".to_string()]
        );
    }

    #[test]
    fn read_ack_takes_priority_over_delivered() {
        let reg = registry();
        reg.record_ack("m1", "alice", AckKind::Delivered)
            .expect("record");
        reg.record_ack("m1", "bob", AckKind::Read).expect("record");
        assert_eq!(reg.status("m1").expect("status"), RegistryStatus::Read);
        assert_eq!(
            reg.acked_peers("m1", AckKind::Read).expect("peers"),
            vec!["bob".to_string()]
        );
        assert_eq!(
            reg.acked_peers("m1", AckKind::Delivered).expect("peers"),
            vec!["alice".to_string()]
        );
    }

    #[test]
    fn record_ack_is_idempotent() {
        let reg = registry();
        assert!(reg
            .record_ack("m1", "alice", AckKind::Read)
            .expect("record"));
        assert!(!reg
            .record_ack("m1", "alice", AckKind::Read)
            .expect("record"));
        assert_eq!(
            reg.acked_peers("m1", AckKind::Read).expect("peers"),
            vec!["alice".to_string()]
        );
    }
}
