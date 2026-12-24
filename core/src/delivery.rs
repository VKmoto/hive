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

use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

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

    /// Запоминает целевой набор получателей сообщения. Пока не пришёл ACK от
    /// каждого, `all_required_delivered` возвращает false и outbox продолжает
    /// повторы. Набор хранится в SQLite и переживает рестарт.
    pub fn set_required_peers(
        &self,
        message_id: &str,
        peers: Vec<String>,
    ) -> Result<(), DeliveryRegistryError> {
        let mut unique: Vec<String> = peers
            .into_iter()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        unique.sort();
        let encoded = serde_json::to_string(&unique)
            .map_err(|e| DeliveryRegistryError::Database(e.to_string()))?;
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO delivery_requirements
             (message_id, required_peers) VALUES (?1, ?2)",
            params![message_id, encoded],
        )?;
        Ok(())
    }

    /// Все ли получатели из `required_peers` подтвердили получение.
    /// Read-ACK также считается подтверждением получения. Неизвестные
    /// посторонние ACK не помогают закрыть требование.
    pub fn all_required_delivered(&self, message_id: &str) -> Result<bool, DeliveryRegistryError> {
        let conn = self.lock()?;
        let encoded: Option<String> = conn
            .query_row(
                "SELECT required_peers FROM delivery_requirements WHERE message_id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(encoded) = encoded else {
            return Ok(false);
        };
        let required: Vec<String> = serde_json::from_str(&encoded)
            .map_err(|e| DeliveryRegistryError::Database(e.to_string()))?;
        if required.is_empty() {
            return Ok(true);
        }
        let mut stmt = conn.prepare(
            "SELECT DISTINCT peer_id FROM acks
             WHERE message_id = ?1 AND kind IN (0, 1)",
        )?;
        let acked: HashSet<String> = stmt
            .query_map(params![message_id], |row| row.get::<_, String>(0))?
            .collect::<Result<HashSet<_>, _>>()?;
        Ok(required.iter().all(|peer| acked.contains(peer)))
    }

    /// Удаляет требование после успешной доставки/удаления из очереди.
    pub fn has_required_peers(&self, message_id: &str) -> Result<bool, DeliveryRegistryError> {
        let conn = self.lock()?;
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM delivery_requirements WHERE message_id = ?1)",
            params![message_id],
            |row| row.get(0),
        )?;
        Ok(exists != 0)
    }

    /// Удаляет требование после успешной доставки/удаления из очереди.
    pub fn clear_required_peers(&self, message_id: &str) -> Result<(), DeliveryRegistryError> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM delivery_requirements WHERE message_id = ?1",
            params![message_id],
        )?;
        Ok(())
    }

    /// Сужает снимок требуемых получателей до `allowed_peers` (например,
    /// после выхода/удаления участника). Возвращает true, если требование
    /// существовало и стало пустым — сообщение больше не нужно ждать.
    /// Отсутствующее требование возвращает false; посторонние сообщения
    /// (например, DM) не затрагиваются, пока клиент не вызовет метод для них.
    pub fn prune_required_peers(
        &self,
        message_id: &str,
        allowed_peers: Vec<String>,
    ) -> Result<bool, DeliveryRegistryError> {
        let conn = self.lock()?;
        let encoded: Option<String> = conn
            .query_row(
                "SELECT required_peers FROM delivery_requirements WHERE message_id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(encoded) = encoded else {
            return Ok(false);
        };
        let required: Vec<String> = serde_json::from_str(&encoded)
            .map_err(|e| DeliveryRegistryError::Database(e.to_string()))?;
        let allowed: HashSet<String> = allowed_peers.into_iter().collect();
        let remaining: Vec<String> = required
            .into_iter()
            .filter(|peer| allowed.contains(peer))
            .collect();
        if remaining.is_empty() {
            conn.execute(
                "DELETE FROM delivery_requirements WHERE message_id = ?1",
                params![message_id],
            )?;
            return Ok(true);
        }
        let next = serde_json::to_string(&remaining)
            .map_err(|e| DeliveryRegistryError::Database(e.to_string()))?;
        if next != encoded {
            conn.execute(
                "UPDATE delivery_requirements SET required_peers = ?1 WHERE message_id = ?2",
                params![next, message_id],
            )?;
        }
        Ok(false)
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
        conn.execute(
            "CREATE TABLE IF NOT EXISTS delivery_requirements (
                 message_id TEXT PRIMARY KEY,
                 required_peers TEXT NOT NULL
             )",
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

    #[test]
    fn all_required_peers_must_confirm_and_read_counts_as_delivered() {
        let reg = registry();
        reg.set_required_peers("m1", vec!["bob".into(), "carol".into(), "bob".into()])
            .expect("requirements");
        assert!(!reg.all_required_delivered("m1").expect("initial"));
        reg.record_ack("m1", "bob", AckKind::Delivered)
            .expect("bob delivered");
        assert!(!reg.all_required_delivered("m1").expect("one of two"));
        // Посторонний ACK не закрывает требование.
        reg.record_ack("m1", "mallory", AckKind::Delivered)
            .expect("mallory");
        assert!(!reg.all_required_delivered("m1").expect("stranger ignored"));
        // Read-ACK подразумевает доставку от carol.
        reg.record_ack("m1", "carol", AckKind::Read)
            .expect("carol read");
        assert!(reg.all_required_delivered("m1").expect("all confirmed"));
        reg.clear_required_peers("m1").expect("clear");
        assert!(!reg.all_required_delivered("m1").expect("cleared"));
    }

    #[test]
    fn prune_required_peers_forgets_departed_but_waits_for_remaining() {
        let reg = registry();
        reg.set_required_peers("m1", vec!["bob".into(), "carol".into()])
            .expect("requirements");
        // bob вышел: остаётся ждать carol.
        assert!(!reg
            .prune_required_peers("m1", vec!["alice".into(), "carol".into()])
            .expect("prune bob"));
        assert!(reg.has_required_peers("m1").expect("still required"));
        // carol прочитала — оставшееся требование закрывается.
        reg.record_ack("m1", "carol", AckKind::Read)
            .expect("ack carol");
        assert!(reg.all_required_delivered("m1").expect("delivered"));
        // Для следующего сообщения все получатели ушли — снимаем требование.
        reg.set_required_peers("m2", vec!["bob".into(), "carol".into()])
            .expect("requirements m2");
        assert!(reg
            .prune_required_peers("m2", vec!["alice".into()])
            .expect("prune all"));
        assert!(!reg.has_required_peers("m2").expect("removed"));
        assert!(!reg
            .prune_required_peers("missing", vec!["alice".into()])
            .expect("missing no-op"));
    }
}
