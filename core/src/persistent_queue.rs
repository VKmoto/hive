//! Персистентная очередь store-and-forward (спецификация v2.1, раздел 5.1).
//!
//! В отличие от [`crate::queue::Outbox`] (очередь в памяти процесса),
//! [`PersistentOutbox`] хранит очередь в SQLite и **переживает рестарт
//! приложения**: после перезапуска клиента накопленные сообщения
//! отправляются заново (store-and-forward).
//!
//! Хранит те же ограничения и события [`DropEvent`], что и очередь в памяти
//! (раздел 5.1): лимиты по числу сообщений, байтам и сообщениям на
//! получателя; `drop_oldest` с явными событиями — молчаливое удаление
//! запрещено.
//!
//! Экспортируется в Kotlin как uniffi-объект (паттерн `Arc` +
//! `Mutex<Connection>`, как [`crate::storage::Storage`]).

use std::sync::{Arc, Mutex};

use getrandom::fill;
use rusqlite::{params, Connection, OptionalExtension};

use crate::message::Message;
use crate::queue::{DropEvent, DropReason, QueueLimits};
use crate::routing::{route, Route, TransportAvailability};
use crate::types::{limits, MessageType, PeerId};

/// Человеческий контент, который нельзя вытеснять служебными/
/// автоматическими сообщениями при переполнении очереди. Реакции и ACK
/// сюда не входят: это пользовательские действия, но не гарантируемые
/// сообщения переписки.
fn is_user_content(message_type: &MessageType) -> bool {
    matches!(
        message_type,
        MessageType::Text
            | MessageType::Voice
            | MessageType::Photo
            | MessageType::File
            | MessageType::ShortVideo
            | MessageType::Direct
    )
}

/// Ошибка персистентной очереди. Реализует `std::error::Error` и
/// `uniffi::Error` (требование uniffi 0.33: ручной Display + Error).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum QueueStoreError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
    /// Ошибка сериализации/десериализации JSON.
    Serialize(String),
    /// Не удалось получить случайные байты для jitter.
    Random(String),
}

impl std::fmt::Display for QueueStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueueStoreError::Database(msg) => write!(f, "queue store error: {msg}"),
            QueueStoreError::Serialize(msg) => write!(f, "queue serialize error: {msg}"),
            QueueStoreError::Random(msg) => write!(f, "queue random source error: {msg}"),
        }
    }
}

impl std::error::Error for QueueStoreError {}

impl From<rusqlite::Error> for QueueStoreError {
    fn from(e: rusqlite::Error) -> Self {
        QueueStoreError::Database(e.to_string())
    }
}

impl From<serde_json::Error> for QueueStoreError {
    fn from(e: serde_json::Error) -> Self {
        QueueStoreError::Serialize(e.to_string())
    }
}

/// Персистентная очередь отправителя в SQLite (раздел 5.1).
///
/// Переживает рестарт приложения: сообщения не теряются при закрытии
/// клиента. Под `Mutex<Connection>`: uniffi-объекты передаются через
/// `Arc` (внутренняя изменяемость).
#[derive(Debug, uniffi::Object)]
pub struct PersistentOutbox {
    conn: Mutex<Connection>,
    limits: Mutex<QueueLimits>,
}

#[uniffi::export]
impl PersistentOutbox {
    /// Открывает (или создаёт) персистентную очередь по пути к файлу SQLite.
    /// Лимиты — по умолчанию (раздел 5.1); пользователь может уменьшить их
    /// в настройках (этап 2).
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, QueueStoreError> {
        let conn = Connection::open(path)?;
        let outbox = Arc::new(Self {
            conn: Mutex::new(conn),
            limits: Mutex::new(QueueLimits::default()),
        });
        outbox.init_schema()?;
        Ok(outbox)
    }

    /// Добавляет сообщение в конец очереди. Возвращает события `drop_oldest`,
    /// произошедшие при добавлении (пустой список, если переполнения не было).
    pub fn push(&self, message: &Message) -> Result<Vec<DropEvent>, QueueStoreError> {
        let conn = self.lock()?;
        let message_type = serde_json::to_string(&message.message_type)?;
        let priority = serde_json::to_string(&message.priority)?;
        let forwarded = message
            .forwarded_from
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        conn.execute(
            "INSERT INTO outbox (
                id, sender, recipient, message_type, priority, payload,
                size_bytes, forwarded_from, queued_at, is_user_content
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                message.id,
                message.sender,
                message.recipient,
                message_type,
                priority,
                message.payload,
                message.size_bytes as i64,
                forwarded,
                now_secs() as i64,
                if is_user_content(&message.message_type) {
                    1_i64
                } else {
                    0_i64
                },
            ],
        )?;
        self.enforce(&conn)
    }

    /// Следующее сообщение для передачи (peek): сначала high, затем bulk;
    /// внутри приоритета — в порядке добавления (раздел 4.2).
    pub fn next_to_send(&self) -> Result<Option<Message>, QueueStoreError> {
        self.next_to_send_at(now_secs())
    }

    /// Как [`PersistentOutbox::next_to_send`], но с явным временем: выбирает
    /// только сообщения, у которых наступил срок следующей попытки.
    pub fn next_to_send_at(&self, now_unix: u64) -> Result<Option<Message>, QueueStoreError> {
        let conn = self.lock()?;
        self.query_first(&conn, now_unix)
    }

    /// Выбирает следующее сообщение с учётом доступных маршрутов и их
    /// независимых сроков. Сообщение, для которого сейчас есть только
    /// отложенный WSS-маршрут, пропускается без сброса/расхода попытки; если
    /// доступен mesh-маршрут, его глобальный срок проверяется отдельно.
    pub fn next_to_send_for_availability(
        &self,
        now_unix: u64,
        availability: &TransportAvailability,
    ) -> Result<Option<Message>, QueueStoreError> {
        let conn = self.lock()?;
        for (message, next_attempt_at) in self.all_messages_with_due(&conn)? {
            if next_attempt_at > now_unix as i64 {
                continue;
            }
            let Some(selected) = available_route(&message, availability) else {
                continue;
            };
            if selected == AttemptRoute::Wss
                && wss_next_attempt(&conn, &message.id)?.unwrap_or(0) > now_unix as i64
            {
                continue;
            }
            return Ok(Some(message));
        }
        Ok(None)
    }

    /// Минимальный будущий срок пробуждения среди сообщений, у которых сейчас
    /// есть доступный маршрут. Учитывает и глобальный, и WSS-срок; сообщения
    /// без маршрута паркуются и не создают таймеров.
    pub fn next_retry_at_for_availability(
        &self,
        now_unix: u64,
        availability: &TransportAvailability,
    ) -> Result<Option<u64>, QueueStoreError> {
        let conn = self.lock()?;
        let mut earliest: Option<u64> = None;
        for (message, next_attempt_at) in self.all_messages_with_due(&conn)? {
            let Some(selected) = available_route(&message, availability) else {
                continue;
            };
            let mut due = next_attempt_at.max(0) as u64;
            if selected == AttemptRoute::Wss {
                if let Some(wss_next) = wss_next_attempt(&conn, &message.id)? {
                    due = due.max(wss_next.max(0) as u64);
                }
            }
            let wake = due.max(now_unix);
            if wake > now_unix {
                earliest = Some(earliest.map_or(wake, |current| current.min(wake)));
            }
        }
        Ok(earliest)
    }

    /// Забирает следующее сообщение для передачи и удаляет его из очереди.
    /// Порядок тот же, что у [`PersistentOutbox::next_to_send`].
    pub fn pop_next(&self) -> Result<Option<Message>, QueueStoreError> {
        let conn = self.lock()?;
        let Some(message) = self.query_first(&conn, now_secs())? else {
            return Ok(None);
        };
        conn.execute("DELETE FROM outbox WHERE id = ?1", params![message.id])?;
        Ok(Some(message))
    }

    /// Удаляет сообщение после успешного завершения передачи транспортом.
    /// В отличие от [`PersistentOutbox::pop_next`] не удаляет запись до
    /// подтверждения: ошибка/обрыв оставляет сообщение в персистентной
    /// очереди для повторной попытки. Возвращает true, если запись была.
    pub fn remove_sent(&self, message_id: &str) -> Result<bool, QueueStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM route_attempts WHERE message_id = ?1",
            params![message_id],
        )?;
        let removed = conn.execute("DELETE FROM outbox WHERE id = ?1", params![message_id])?;
        Ok(removed > 0)
    }

    /// Записывает неудачную попытку прямого WSS по расписанию §5.5 (15…3600 с
    /// с jitter) отдельно от глобального attempt_count mesh-транспортов.
    /// Возвращает задержку в секундах; 0 означает, что сообщения уже нет.
    pub fn record_wss_failure(
        &self,
        message_id: &str,
        now_unix: u64,
    ) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let exists: bool = conn
            .prepare("SELECT EXISTS(SELECT 1 FROM outbox WHERE id = ?1)")?
            .query_row(params![message_id], |row| row.get::<_, i64>(0))
            .map(|n| n > 0)?;
        if !exists {
            return Ok(0);
        }
        let previous: Option<i64> = conn
            .query_row(
                "SELECT attempt_count FROM route_attempts
                 WHERE message_id = ?1 AND route = 'wss'",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        let attempt = previous.unwrap_or(0).saturating_add(1).max(1);
        let attempt_u32 = u32::try_from(attempt).unwrap_or(u32::MAX);
        let mut jitter_bytes = [0_u8; 2];
        fill(&mut jitter_bytes)
            .map_err(|_| QueueStoreError::Random("unable to generate WSS jitter".into()))?;
        let delay_ms = crate::internet::wss_retry_delay_ms(
            attempt_u32,
            u16::from_le_bytes(jitter_bytes),
            true,
        )
        .unwrap_or(15_000);
        let delay_seconds = delay_ms.saturating_add(999) / 1_000;
        let next_attempt_at = now_unix.saturating_add(delay_seconds);
        conn.execute(
            "INSERT INTO route_attempts
                (message_id, route, attempt_count, next_attempt_at)
             VALUES (?1, 'wss', ?2, ?3)
             ON CONFLICT(message_id, route) DO UPDATE SET
                attempt_count = excluded.attempt_count,
                next_attempt_at = excluded.next_attempt_at",
            params![message_id, attempt, next_attempt_at as i64],
        )?;
        Ok(delay_seconds)
    }

    /// Число зафиксированных неудач указанного маршрута для сообщения.
    pub fn route_attempt_count(
        &self,
        message_id: &str,
        route: &str,
    ) -> Result<u32, QueueStoreError> {
        let conn = self.lock()?;
        let count: Option<i64> = conn
            .query_row(
                "SELECT attempt_count FROM route_attempts
                 WHERE message_id = ?1 AND route = ?2",
                params![message_id, route],
                |row| row.get(0),
            )
            .optional()?;
        Ok(u32::try_from(count.unwrap_or(0).max(0)).unwrap_or(0))
    }

    /// Сбрасывает расписание только указанного маршрута (например, после
    /// успешной передачи/HandedToMailbox) и возвращает число удалённых строк.
    pub fn clear_route_attempts(
        &self,
        message_id: &str,
        route: &str,
    ) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let removed = conn.execute(
            "DELETE FROM route_attempts WHERE message_id = ?1 AND route = ?2",
            params![message_id, route],
        )?;
        Ok(removed as u64)
    }

    /// Фиксирует неудачную попытку передачи и сохраняет экспоненциальную
    /// задержку до следующей: 2, 4, 8, 16, 32, 64, 128, затем 300 секунд.
    /// Возвращает задержку в секундах; 0 — запись уже удалена/отсутствует.
    /// Состояние хранится в SQLite и переживает перезапуск процесса.
    pub fn record_send_failure(
        &self,
        message_id: &str,
        now_unix: u64,
    ) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let previous: Option<i64> = conn
            .query_row(
                "SELECT attempt_count FROM outbox WHERE id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(previous) = previous else {
            return Ok(0);
        };
        let attempt = previous.saturating_add(1).max(1);
        let exponent = u32::try_from(attempt.min(8)).unwrap_or(8);
        let delay = 1_u64.checked_shl(exponent).unwrap_or(256).min(300);
        let next_attempt_at = now_unix.saturating_add(delay) as i64;
        conn.execute(
            "UPDATE outbox SET attempt_count = ?1, next_attempt_at = ?2 WHERE id = ?3",
            params![attempt, next_attempt_at, message_id],
        )?;
        Ok(delay)
    }

    /// Relay подтвердил durable-принятие: больше не отправлять сообщение,
    /// а ждать end-to-end ACK либо истечения срока mailbox.
    pub fn mark_handed_to_mailbox(
        &self,
        message_id: &str,
        expires_at_unix: u64,
    ) -> Result<(), QueueStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE outbox SET mailbox_expires_at = ?1, next_attempt_at = ?1 WHERE id = ?2",
            params![expires_at_unix as i64, message_id],
        )?;
        Ok(())
    }

    /// 0 — сообщение не передавалось в mailbox; иначе Unix-время истечения.
    pub fn mailbox_expires_at(&self, message_id: &str) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let value: Option<i64> = conn
            .query_row(
                "SELECT mailbox_expires_at FROM outbox WHERE id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.unwrap_or(0).max(0) as u64)
    }

    /// Транспорт принял сообщение, но DeliveryAck ещё не получен: сохраняет
    /// отдельный, более мягкий экспоненциальный таймаут ожидания ACK —
    /// 5, 10, 20, 40, 80, 160, затем 300 секунд. Счётчик ожидания ACK
    /// (`ack_attempts`) не связан с глобальным счётчиком mesh-отправки
    /// (`attempt_count`) и журналом WSS-попыток (`route_attempts`):
    /// предыдущие неудачи отправки не раздувают это расписание.
    /// Возвращает задержку; 0 — сообщение уже подтверждено/удалено.
    pub fn record_ack_timeout(
        &self,
        message_id: &str,
        now_unix: u64,
    ) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let previous: Option<i64> = conn
            .query_row(
                "SELECT ack_attempts FROM outbox WHERE id = ?1",
                params![message_id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(previous) = previous else {
            return Ok(0);
        };
        let attempt = previous.saturating_add(1).max(1);
        let exponent = u32::try_from(attempt.saturating_sub(1).min(7)).unwrap_or(7);
        let delay = 5_u64.checked_shl(exponent).unwrap_or(300).min(300);
        let next_attempt_at = now_unix.saturating_add(delay) as i64;
        conn.execute(
            "UPDATE outbox SET ack_attempts = ?1, next_attempt_at = ?2 WHERE id = ?3",
            params![attempt, next_attempt_at, message_id],
        )?;
        Ok(delay)
    }

    /// Ближайший момент, когда ожидающее сообщение снова можно пытаться
    /// отправить. None — нет отложенных до будущего попыток.
    pub fn next_retry_at(&self, now_unix: u64) -> Result<Option<u64>, QueueStoreError> {
        let conn = self.lock()?;
        let next: Option<i64> = conn.query_row(
            "SELECT MIN(next_attempt_at) FROM outbox WHERE next_attempt_at > ?1",
            params![now_unix as i64],
            |row| row.get(0),
        )?;
        Ok(next.map(|v| v as u64))
    }

    /// Количество сообщений в очереди.
    pub fn len(&self) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM outbox", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    pub fn is_empty(&self) -> Result<bool, QueueStoreError> {
        Ok(self.len()? == 0)
    }

    /// Суммарный размер очереди в байтах.
    pub fn total_bytes(&self) -> Result<u64, QueueStoreError> {
        let conn = self.lock()?;
        let bytes: i64 = conn.query_row(
            "SELECT COALESCE(SUM(size_bytes), 0) FROM outbox",
            [],
            |row| row.get(0),
        )?;
        Ok(bytes as u64)
    }

    /// Удаляет сообщения, возраст которых больше TTL очереди отправителя
    /// (раздел 5.1: 7 дней). Каждое удаление — событие `DropEvent`
    /// (молчаливое удаление запрещено).
    pub fn drop_expired(&self) -> Result<Vec<DropEvent>, QueueStoreError> {
        let conn = self.lock()?;
        let cutoff = now_secs().saturating_sub(limits::SENDER_QUEUE_TTL.as_secs()) as i64;
        let mut stmt = conn.prepare("SELECT id, recipient FROM outbox WHERE queued_at < ?1")?;
        let expired: Vec<(String, String)> = stmt
            .query_map(params![cutoff], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut events = Vec::new();
        for (id, recipient) in &expired {
            conn.execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
            events.push(DropEvent {
                message_id: id.clone(),
                recipient: recipient.clone(),
                reason: DropReason::Expired,
            });
        }
        Ok(events)
    }

    /// Устанавливает лимиты очереди (настройки пользователя, раздел 5.1).
    /// Значения не должны превышать лимиты спецификации (увеличение сверх
    /// не предусмотрено); вызывающий код обязан это проверить. После смены
    /// лимитов очередь приводится к новому состоянию (drop_oldest с
    /// событиями). Возвращает события удаления.
    pub fn set_limits(&self, limits: QueueLimits) -> Result<Vec<DropEvent>, QueueStoreError> {
        let mut guard = self
            .limits
            .lock()
            .map_err(|_| QueueStoreError::Database("mutex poisoned".to_owned()))?;
        *guard = limits;
        drop(guard);
        let conn = self.lock()?;
        self.enforce(&conn)
    }

    /// Текущие лимиты очереди (для UI настроек).
    pub fn limits(&self) -> Result<QueueLimits, QueueStoreError> {
        self.limits
            .lock()
            .map(|g| g.clone())
            .map_err(|_| QueueStoreError::Database("mutex poisoned".to_owned()))
    }
}

impl PersistentOutbox {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, QueueStoreError> {
        self.conn
            .lock()
            .map_err(|_| QueueStoreError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему очереди (таблица + индексы).
    fn init_schema(&self) -> Result<(), QueueStoreError> {
        let conn = self.lock()?;
        // Нужно для ON DELETE CASCADE журнала маршрутов при удалении записи
        // outbox (remove_sent/pop/drop_oldest/expired).
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS outbox (
                id TEXT PRIMARY KEY,
                sender TEXT NOT NULL,
                recipient TEXT NOT NULL,
                message_type TEXT NOT NULL,
                priority TEXT NOT NULL,
                payload BLOB NOT NULL,
                size_bytes INTEGER NOT NULL,
                forwarded_from TEXT,
                queued_at INTEGER NOT NULL,
                attempt_count INTEGER NOT NULL DEFAULT 0,
                ack_attempts INTEGER NOT NULL DEFAULT 0,
                mailbox_expires_at INTEGER NOT NULL DEFAULT 0,
                next_attempt_at INTEGER NOT NULL DEFAULT 0,
                is_user_content INTEGER NOT NULL DEFAULT 0
             )",
            [],
        )?;
        // Миграция схемы ранее созданной очереди: состояние retry-попыток.
        for column in [
            "attempt_count INTEGER NOT NULL DEFAULT 0",
            "ack_attempts INTEGER NOT NULL DEFAULT 0",
            "mailbox_expires_at INTEGER NOT NULL DEFAULT 0",
            "next_attempt_at INTEGER NOT NULL DEFAULT 0",
            "is_user_content INTEGER NOT NULL DEFAULT 0",
        ] {
            let name = column.split_whitespace().next().unwrap_or_default();
            let exists: bool = conn
                .prepare(&format!(
                    "SELECT COUNT(*) FROM pragma_table_info('outbox') WHERE name = '{name}'"
                ))?
                .query_row([], |row| row.get::<_, i64>(0))
                .map(|n| n > 0)?;
            if !exists {
                conn.execute(&format!("ALTER TABLE outbox ADD COLUMN {column}"), [])?;
            }
        }
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_outbox_priority_queued
             ON outbox (priority, queued_at)",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS route_attempts (
                message_id TEXT NOT NULL,
                route TEXT NOT NULL,
                attempt_count INTEGER NOT NULL DEFAULT 0,
                next_attempt_at INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (message_id, route),
                FOREIGN KEY (message_id) REFERENCES outbox(id) ON DELETE CASCADE
             )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_route_attempts_due
             ON route_attempts (route, next_attempt_at)",
            [],
        )?;
        Ok(())
    }

    /// Читает первое сообщение очереди (high сначала, затем bulk; внутри
    /// приоритета — по queued_at). Не удаляет (side-effect-free).
    fn query_first(
        &self,
        conn: &Connection,
        now_unix: u64,
    ) -> Result<Option<Message>, QueueStoreError> {
        let mut stmt = conn.prepare(
            "SELECT id, sender, recipient, message_type, priority, payload,
                    size_bytes, forwarded_from
             FROM outbox
             WHERE next_attempt_at <= ?1
             ORDER BY CASE WHEN priority = '\"High\"' THEN 0 ELSE 1 END, queued_at
             LIMIT 1",
        )?;
        let mut rows = stmt.query(params![now_unix as i64])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let message_type_str: String = row.get(3)?;
        let priority_str: String = row.get(4)?;
        let forwarded_json: Option<String> = row.get(7)?;
        Ok(Some(Message {
            id: row.get(0)?,
            sender: row.get(1)?,
            recipient: row.get(2)?,
            message_type: serde_json::from_str(&message_type_str)?,
            priority: serde_json::from_str(&priority_str)?,
            payload: row.get(5)?,
            size_bytes: row.get::<_, i64>(6)? as u64,
            forwarded_from: forwarded_json
                .map(|s| serde_json::from_str(&s))
                .transpose()?,
        }))
    }

    /// Все сообщения в порядке приоритета/постановки вместе с их общим
    /// next_attempt_at. Используется только route-aware планировщиком.
    fn all_messages_with_due(
        &self,
        conn: &Connection,
    ) -> Result<Vec<(Message, i64)>, QueueStoreError> {
        let mut stmt = conn.prepare(
            "SELECT id, sender, recipient, message_type, priority, payload,
                    size_bytes, forwarded_from, next_attempt_at
             FROM outbox
             ORDER BY CASE WHEN priority = '\"High\"' THEN 0 ELSE 1 END, queued_at",
        )?;
        let rows = stmt.query_map([], |row| {
            let message_type_str: String = row.get(3)?;
            let priority_str: String = row.get(4)?;
            let forwarded_json: Option<String> = row.get(7)?;
            Ok((
                message_type_str,
                priority_str,
                forwarded_json,
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Vec<u8>>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, i64>(8)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (
                message_type_str,
                priority_str,
                forwarded_json,
                id,
                sender,
                recipient,
                payload,
                size_bytes,
                next_attempt_at,
            ) = row?;
            result.push((
                Message {
                    id,
                    sender,
                    recipient,
                    message_type: serde_json::from_str(&message_type_str)?,
                    priority: serde_json::from_str(&priority_str)?,
                    payload,
                    size_bytes: size_bytes.max(0) as u64,
                    forwarded_from: forwarded_json
                        .map(|value| serde_json::from_str(&value))
                        .transpose()?,
                },
                next_attempt_at,
            ));
        }
        Ok(result)
    }

    /// Приводит очередь к допустимому состоянию (лимиты раздела 5.1):
    /// удаляет самые старые сообщения сверх лимитов, возвращая события.
    fn enforce(&self, conn: &Connection) -> Result<Vec<DropEvent>, QueueStoreError> {
        let mut events = Vec::new();
        let limits = self
            .limits
            .lock()
            .map_err(|_| QueueStoreError::Database("mutex poisoned".to_owned()))?;
        let max_messages = limits.max_messages as i64;
        let max_bytes = limits.max_bytes as i64;
        let max_per_recipient = limits.max_per_recipient as i64;
        drop(limits);

        // 1. Общий лимит сообщений: удаляем самые старые сверх лимита.
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))?;
        if count > max_messages {
            let excess = count - max_messages;
            self.delete_oldest(conn, excess, DropReason::MaxMessages, &mut events)?;
        }
        // 2. Общий лимит байт: удаляем самые старые, пока размер <= лимита.
        let bytes: i64 =
            conn.query_row("SELECT COALESCE(SUM(size_bytes), 0) FROM outbox", [], |r| {
                r.get(0)
            })?;
        if bytes > max_bytes {
            let mut total = bytes;
            let mut stmt = conn.prepare(
                "SELECT id, recipient, size_bytes FROM outbox
                     ORDER BY is_user_content ASC, queued_at ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })?;
            for row in rows {
                if total <= max_bytes {
                    break;
                }
                let (id, recipient, size) = row?;
                total -= size;
                conn.execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
                events.push(DropEvent {
                    message_id: id,
                    recipient,
                    reason: DropReason::MaxBytes,
                });
            }
        }
        // 3. Лимит на получателя: самые старые сверх лимита для каждого.
        let mut stmt = conn.prepare(
            "SELECT recipient, COUNT(*) FROM outbox
             GROUP BY recipient HAVING COUNT(*) > ?1",
        )?;
        let over: Vec<(String, i64)> = stmt
            .query_map(params![max_per_recipient], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (recipient, cnt) in over {
            let excess = cnt - max_per_recipient;
            self.delete_oldest_for(
                conn,
                &recipient,
                excess,
                DropReason::PerRecipient,
                &mut events,
            )?;
        }
        Ok(events)
    }

    /// Удаляет `n` самых старых сообщений (глобально), записывая события.
    fn delete_oldest(
        &self,
        conn: &Connection,
        n: i64,
        reason: DropReason,
        events: &mut Vec<DropEvent>,
    ) -> Result<(), QueueStoreError> {
        let mut stmt = conn.prepare(
            "SELECT id, recipient FROM outbox
                 ORDER BY is_user_content ASC, queued_at ASC LIMIT ?1",
        )?;
        let rows: Vec<(String, String)> = stmt
            .query_map(params![n], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, recipient) in rows {
            conn.execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
            events.push(DropEvent {
                message_id: id,
                recipient,
                reason,
            });
        }
        Ok(())
    }

    /// Удаляет `n` самых старых сообщений конкретного получателя.
    fn delete_oldest_for(
        &self,
        conn: &Connection,
        recipient: &PeerId,
        n: i64,
        reason: DropReason,
        events: &mut Vec<DropEvent>,
    ) -> Result<(), QueueStoreError> {
        let mut stmt = conn.prepare(
            "SELECT id, recipient FROM outbox
             WHERE recipient = ?1
             ORDER BY is_user_content ASC, queued_at ASC LIMIT ?2",
        )?;
        let rows: Vec<(String, String)> = stmt
            .query_map(params![recipient, n], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for (id, rec) in rows {
            conn.execute("DELETE FROM outbox WHERE id = ?1", params![id])?;
            events.push(DropEvent {
                message_id: id,
                recipient: rec,
                reason,
            });
        }
        Ok(())
    }
}

/// Текущее время в секундах Unix epoch.
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AttemptRoute {
    Ble,
    WifiDirect,
    Wss,
    Gateway,
}

fn wss_next_attempt(conn: &Connection, message_id: &str) -> Result<Option<i64>, QueueStoreError> {
    Ok(conn
        .query_row(
            "SELECT next_attempt_at FROM route_attempts
             WHERE message_id = ?1 AND route = 'wss'",
            params![message_id],
            |row| row.get(0),
        )
        .optional()?)
}

fn available_route(
    message: &Message,
    availability: &TransportAvailability,
) -> Option<AttemptRoute> {
    match route(message, availability) {
        Route::Ble if availability.ble => Some(AttemptRoute::Ble),
        Route::WifiDirect if availability.wifi_direct => Some(AttemptRoute::WifiDirect),
        Route::Wss if availability.internet_wss => Some(AttemptRoute::Wss),
        Route::Relay if availability.gateway => Some(AttemptRoute::Gateway),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MessageType, Priority};

    fn persistent() -> Arc<PersistentOutbox> {
        PersistentOutbox::open(":memory:").expect("open in-memory queue")
    }

    fn text(id: &str, recipient: &str, bytes: usize) -> Message {
        Message::new(
            id.into(),
            "alice".into(),
            recipient.into(),
            MessageType::Text,
            vec![0u8; bytes],
        )
    }

    #[test]
    fn push_and_pop_roundtrip() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        assert_eq!(outbox.len().expect("len"), 1);
        let msg = outbox.pop_next().expect("pop").expect("some");
        assert_eq!(msg.id, "m1");
        assert_eq!(outbox.len().expect("len"), 0);
    }

    #[test]
    fn remove_sent_keeps_unconfirmed_message_and_deletes_only_after_success() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        // peek не удаляет: при ошибке транспорта сообщение остаётся.
        let first = outbox.next_to_send().expect("peek").expect("some");
        let again = outbox.next_to_send().expect("peek again").expect("some");
        assert_eq!(first.id, "m1");
        assert_eq!(again.id, "m1");
        assert_eq!(outbox.len().expect("len"), 1);
        // Успешная передача удаляет именно подтверждённое сообщение.
        assert!(outbox.remove_sent("m1").expect("remove"));
        assert!(outbox.next_to_send().expect("peek empty").is_none());
        assert_eq!(outbox.len().expect("len"), 0);
        assert!(!outbox.remove_sent("m1").expect("remove missing"));
    }

    #[test]
    fn failed_send_gets_persistent_exponential_backoff() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        let now = 1_000_u64;
        assert!(outbox.next_to_send_at(now).expect("peek").is_some());
        assert_eq!(outbox.record_send_failure("m1", now).expect("retry"), 2);
        // До next_attempt_at сообщение не выбирается, даже если оно первое.
        assert!(outbox
            .next_to_send_at(now + 1)
            .expect("too early")
            .is_none());
        assert_eq!(outbox.next_retry_at(now + 1).expect("next"), Some(now + 2));
        assert!(outbox.next_to_send_at(now + 2).expect("due").is_some());
        assert_eq!(
            outbox.record_send_failure("m1", now + 2).expect("retry2"),
            4
        );
        assert!(outbox
            .next_to_send_at(now + 5)
            .expect("too early2")
            .is_none());
        assert!(outbox.next_to_send_at(now + 6).expect("due2").is_some());
        // Запись жива в SQLite после неудач; успех удаляет её.
        assert_eq!(outbox.len().expect("len"), 1);
        assert!(outbox.remove_sent("m1").expect("remove"));
        assert_eq!(outbox.record_send_failure("m1", now).expect("missing"), 0);
    }

    #[test]
    fn ack_wait_uses_separate_softer_backoff() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        let now = 1_000_u64;
        assert_eq!(outbox.record_ack_timeout("m1", now).expect("ack wait"), 5);
        assert!(outbox
            .next_to_send_at(now + 4)
            .expect("too early ack")
            .is_none());
        assert!(outbox
            .next_to_send_at(now + 5)
            .expect("ack retry due")
            .is_some());
        assert_eq!(
            outbox.record_ack_timeout("m1", now + 5).expect("ack wait2"),
            10
        );
        // Успешная доставка удаляет запись; таймаут после неё — no-op.
        assert!(outbox.remove_sent("m1").expect("remove"));
        assert_eq!(outbox.record_ack_timeout("m1", now).expect("gone"), 0);
    }

    #[test]
    fn mailbox_handoff_waits_until_expiry_without_resubmit() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        let expires = 1_000_u64 + 72 * 60 * 60;
        outbox
            .mark_handed_to_mailbox("m1", expires)
            .expect("handed to mailbox");
        assert_eq!(outbox.mailbox_expires_at("m1").expect("expiry"), expires);
        assert!(outbox
            .next_to_send_at(expires - 1)
            .expect("waiting")
            .is_none());
        assert!(outbox.next_to_send_at(expires).expect("expired").is_some());
        assert_eq!(outbox.mailbox_expires_at("missing").expect("missing"), 0);
    }

    #[test]
    fn mixed_mesh_failures_do_not_inflate_ack_timeout_backoff() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        let now = 1_000_u64;
        // Две mesh-неудачи отправки (2 с, 4 с) расходуют только глобальный
        // счётчик attempt_count.
        assert_eq!(outbox.record_send_failure("m1", now).expect("fail1"), 2);
        assert_eq!(outbox.record_send_failure("m1", now + 2).expect("fail2"), 4);
        // После принятия транспорта первый ACK-таймаут обязан следовать
        // документированному ACK-расписанию (5 с), а не наследовать
        // счётчик mesh-неудач.
        assert_eq!(outbox.record_ack_timeout("m1", now + 6).expect("ack1"), 5);
        {
            let conn = outbox.lock().expect("lock");
            let global: i64 = conn
                .query_row(
                    "SELECT attempt_count FROM outbox WHERE id = 'm1'",
                    [],
                    |row| row.get(0),
                )
                .expect("global counter");
            assert_eq!(global, 2);
            let acks: i64 = conn
                .query_row(
                    "SELECT ack_attempts FROM outbox WHERE id = 'm1'",
                    [],
                    |row| row.get(0),
                )
                .expect("ack counter");
            assert_eq!(acks, 1);
        }
        // Счётчик ACK продолжает свой собственный ряд: второй таймаут — 10 с.
        assert_eq!(outbox.record_ack_timeout("m1", now + 11).expect("ack2"), 10);
        // Последующая mesh-неудача по-прежнему идёт по своему расписанию
        // (третья попытка → 8 с), не сбиваясь на ACK-ряд.
        assert_eq!(
            outbox.record_send_failure("m1", now + 21).expect("fail3"),
            8
        );
        assert!(outbox.remove_sent("m1").expect("remove"));
    }

    #[test]
    fn migration_adds_ack_attempts_to_existing_database() {
        let path = std::env::temp_dir().join(format!(
            "roy-outbox-migration-{}-{}.db",
            std::process::id(),
            now_secs()
        ));
        // Старая БД до миграции: схема outbox без колонки ack_attempts
        // и без таблицы route_attempts, с одной сохранённой записью.
        {
            let conn = rusqlite::Connection::open(&path).expect("open legacy db");
            conn.execute(
                "CREATE TABLE outbox (
                    id TEXT PRIMARY KEY,
                    sender TEXT NOT NULL,
                    recipient TEXT NOT NULL,
                    message_type TEXT NOT NULL,
                    priority TEXT NOT NULL,
                    payload BLOB NOT NULL,
                    size_bytes INTEGER NOT NULL,
                    forwarded_from TEXT,
                    queued_at INTEGER NOT NULL,
                    attempt_count INTEGER NOT NULL DEFAULT 0,
                    next_attempt_at INTEGER NOT NULL DEFAULT 0,
                    is_user_content INTEGER NOT NULL DEFAULT 0
                 )",
                [],
            )
            .expect("create legacy schema");
            conn.execute(
                "INSERT INTO outbox (id, sender, recipient, message_type, priority,
                    payload, size_bytes, queued_at)
                 VALUES ('old1', 'alice', 'bob', '\"Text\"', '\"High\"', x'01', 1, 0)",
                [],
            )
            .expect("insert legacy row");
        }
        // Открытие через PersistentOutbox должно добавить колонку и создать
        // route_attempts, не трогая существующие данные.
        let outbox = PersistentOutbox::open(path.to_str().expect("utf8 path"))
            .expect("open migrated database");
        assert_eq!(outbox.len().expect("len"), 1);
        assert_eq!(outbox.record_ack_timeout("old1", 1_000).expect("ack"), 5);
        {
            let conn = outbox.lock().expect("lock");
            let acks: i64 = conn
                .query_row(
                    "SELECT ack_attempts FROM outbox WHERE id = 'old1'",
                    [],
                    |row| row.get(0),
                )
                .expect("ack counter");
            assert_eq!(acks, 1);
            let route_table: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('outbox') WHERE name = 'ack_attempts'",
                    [],
                    |row| row.get(0),
                )
                .expect("column check");
            assert_eq!(route_table, 1);
        }
        assert!(outbox.remove_sent("old1").expect("remove"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn high_priority_sent_before_bulk() {
        let outbox = persistent();
        // bulk первым в очереди, high вторым — high должен уйти первым.
        let mut bulk = text("b1", "bob", 10);
        bulk.priority = Priority::Bulk;
        let mut high = text("h1", "bob", 10);
        high.priority = Priority::High;
        outbox.push(&bulk).expect("push bulk");
        outbox.push(&high).expect("push high");
        let first = outbox.pop_next().expect("pop").expect("some");
        assert_eq!(first.id, "h1");
    }

    #[test]
    fn max_messages_limit_drops_oldest() {
        let outbox = persistent();
        // Лимит по умолчанию 500; вставим 501 → самое старое удалено.
        for i in 0..501 {
            outbox
                .push(&text(&format!("m{i}"), "bob", 1))
                .expect("push");
        }
        assert!(outbox.len().expect("len") <= 500);
    }

    fn service(id: &str, recipient: &str, bytes: usize) -> Message {
        let mut message = text(id, recipient, bytes);
        message.message_type = MessageType::DagSync;
        message
    }

    #[test]
    fn service_messages_are_dropped_before_human_messages_on_count_limit() {
        let outbox = persistent();
        let limits = QueueLimits {
            max_messages: 3,
            max_bytes: 10_000,
            max_per_recipient: 100,
        };
        outbox.set_limits(limits).expect("set limits");
        outbox
            .push(&service("s-old", "bob", 1))
            .expect("push service");
        outbox.push(&text("h1", "bob", 1)).expect("push h1");
        outbox.push(&text("h2", "bob", 1)).expect("push h2");
        // Служебное стоит первым и вытесняется ради нового человеческого.
        let dropped = outbox.push(&text("h3", "bob", 1)).expect("push h3");
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "s-old");
        assert_eq!(outbox.len().expect("len"), 3);
        // Новое служебное при полной очереди людей удаляется само, не людей.
        let dropped = outbox
            .push(&service("s-new", "bob", 1))
            .expect("push service");
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "s-new");
        assert!(outbox.remove_sent("h1").expect("h1 stays"));
        assert!(outbox.remove_sent("h2").expect("h2 stays"));
        assert!(outbox.remove_sent("h3").expect("h3 stays"));
    }

    #[test]
    fn service_messages_are_dropped_before_human_messages_on_byte_limit() {
        let outbox = persistent();
        let limits = QueueLimits {
            max_messages: 100,
            max_bytes: 20,
            max_per_recipient: 100,
        };
        outbox.set_limits(limits).expect("set limits");
        outbox.push(&text("h1", "bob", 10)).expect("push h1");
        outbox
            .push(&service("s-old", "bob", 10))
            .expect("push service");
        let dropped = outbox.push(&text("h2", "bob", 10)).expect("push h2");
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "s-old");
        assert_eq!(outbox.total_bytes().expect("bytes"), 20);
        assert_eq!(outbox.len().expect("len"), 2);
        assert!(outbox.remove_sent("h1").expect("h1 stays"));
        assert!(outbox.remove_sent("h2").expect("h2 stays"));
    }

    #[test]
    fn is_empty_and_total_bytes() {
        let outbox = persistent();
        assert!(outbox.is_empty().expect("is_empty"));
        outbox.push(&text("m1", "bob", 7)).expect("push");
        assert!(!outbox.is_empty().expect("is_empty"));
        assert_eq!(outbox.total_bytes().expect("bytes"), 7);
    }

    #[test]
    fn drop_expired_removes_old_messages() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 1)).expect("push");
        // Вручную установим queued_at в прошлое, чтобы истёк TTL.
        {
            let conn = outbox.lock().expect("lock");
            conn.execute(
                "UPDATE outbox SET queued_at = ?1",
                params![now_secs().saturating_sub(8 * 24 * 3600) as i64],
            )
            .expect("update");
        }
        let events = outbox.drop_expired().expect("drop_expired");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].message_id, "m1");
        assert_eq!(outbox.len().expect("len"), 0);
    }

    #[test]
    fn next_to_send_is_side_effect_free() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 1)).expect("push");
        let peeked = outbox.next_to_send().expect("peek").expect("some");
        assert_eq!(peeked.id, "m1");
        // peek не удаляет.
        assert_eq!(outbox.len().expect("len"), 1);
    }

    #[test]
    fn set_limits_updates_and_enforces() {
        let outbox = persistent();
        // Лимит по умолчанию 500; вставим 3 сообщения.
        for i in 0..3 {
            outbox
                .push(&text(&format!("m{i}"), "bob", 1))
                .expect("push");
        }
        // Снизим общий лимит до 2: самое старое (m0) должно быть удалено.
        let new_limits = QueueLimits {
            max_messages: 2,
            max_bytes: limits::MAX_BYTES_PER_DEVICE,
            max_per_recipient: limits::MAX_MESSAGES_PER_RECIPIENT as u64,
        };
        let events = outbox.set_limits(new_limits).expect("set_limits");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].message_id, "m0");
        assert_eq!(outbox.len().expect("len"), 2);
        // Текущие лимиты — новые.
        assert_eq!(outbox.limits().expect("limits").max_messages, 2);
    }

    #[test]
    fn wss_route_attempts_have_own_backoff_and_clear() {
        let outbox = persistent();
        outbox.push(&text("m1", "bob", 3)).expect("push");
        let first = outbox.record_wss_failure("m1", 10_000).expect("first");
        assert!((12..=18).contains(&first), "first delay {first}");
        assert_eq!(outbox.route_attempt_count("m1", "wss").expect("count"), 1);
        let second = outbox
            .record_wss_failure("m1", 10_000 + first)
            .expect("second");
        assert!((24..=36).contains(&second), "second delay {second}");
        assert_eq!(outbox.route_attempt_count("m1", "wss").expect("count"), 2);
        // Глобальный mesh-таймер не расходовался WSS-ошибкой.
        let conn = outbox.lock().expect("lock");
        let global_attempts: i64 = conn
            .query_row(
                "SELECT attempt_count FROM outbox WHERE id = 'm1'",
                [],
                |row| row.get(0),
            )
            .expect("global attempts");
        assert_eq!(global_attempts, 0);
        drop(conn);
        assert_eq!(
            outbox
                .record_wss_failure("missing", 10_000)
                .expect("missing"),
            0
        );
        assert_eq!(outbox.clear_route_attempts("m1", "wss").expect("clear"), 1);
        assert_eq!(outbox.route_attempt_count("m1", "wss").expect("count"), 0);
        assert!(outbox.remove_sent("m1").expect("remove"));
    }

    #[test]
    fn removing_outbox_message_cascades_route_attempts() {
        let outbox = persistent();
        outbox.push(&text("m2", "bob", 3)).expect("push");
        outbox.record_wss_failure("m2", 10_000).expect("record");
        assert_eq!(outbox.route_attempt_count("m2", "wss").expect("count"), 1);
        assert!(outbox.remove_sent("m2").expect("remove"));
        assert_eq!(outbox.route_attempt_count("m2", "wss").expect("count"), 0);
    }

    #[test]
    fn route_aware_scheduler_parks_wss_and_prefers_available_mesh() {
        let outbox = persistent();
        outbox.push(&text("m3", "bob", 3)).expect("push");
        let delay = outbox.record_wss_failure("m3", 10_000).expect("wss fail");
        let due = 10_000 + delay;
        let wss_only = TransportAvailability {
            internet_wss: true,
            ..Default::default()
        };
        assert!(outbox
            .next_to_send_for_availability(10_001, &wss_only)
            .expect("peek")
            .is_none());
        assert_eq!(
            outbox
                .next_retry_at_for_availability(10_001, &wss_only)
                .expect("wake"),
            Some(due)
        );
        assert!(outbox
            .next_to_send_for_availability(due, &wss_only)
            .expect("due")
            .is_some());
        // BLE появился раньше WSS-срока и обходит WSS-задержку.
        let ble_and_wss = TransportAvailability {
            ble: true,
            internet_wss: true,
            ..Default::default()
        };
        assert!(outbox
            .next_to_send_for_availability(10_001, &ble_and_wss)
            .expect("ble")
            .is_some());
        // Без маршрута сообщение parked и не создаёт таймеров.
        assert!(outbox
            .next_to_send_for_availability(10_001, &TransportAvailability::default())
            .expect("parked")
            .is_none());
        assert_eq!(
            outbox
                .next_retry_at_for_availability(10_001, &TransportAvailability::default())
                .expect("no wake"),
            None
        );
    }
}
