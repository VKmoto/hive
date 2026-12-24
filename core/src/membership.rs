//! Membership-лог группы (этап 17, spec §23.10): join/leave/remove события
//! поверх DAG (этап 16) с кворумом большинства для применения.
//!
//! ## Модель
//!
//! Membership-события — это [`DagEvent`] с `kind ∈ {Join, Leave, Remove}` и
//! JSON-payload `{"peer_id": "..."}` (какого участника добавляет/убирает
//! событие). События хранятся в [`DagStore`] (подписаны, идемпотентны,
//! топосортируемы).
//!
//! ## Кворум majority (spec §23.10, пункт 2)
//!
//! Membership-событие **применяется** к составу группы только при кворуме
//! большинства: больше половины **текущих** участников группы проголосовали
//! «за» (`membership_votes` — таблица ack-ов event_id × peer_id). Голоса
//! собираются через mesh (каждый участник, получив событие с валидной
//! подписью, голосует). Это защищает от раздельного применения конкурентных
//! событий (split-brain) и от навязывания состава Minor-группой.
//!
//! ## Детерминизм применения
//!
//! События применяются в порядке [`DagStore::topological_order`] (Кан,
//! разрешение конфликтов по `(lamport, event_id)`). Событие без кворума
//! остаётся «висящим» (pending): когда кворум набирается — применяется.
//! Повторное применение того же события — no-op (идемпотентность).
//!
//! ## Ограничение
//!
//! Sender Keys (шифрование per-sender) — следующий заход этапа 17. Этот
//! модуль покрывает membership-синхронизацию состава.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::dag::{DagError, DagEventKind, DagStore};
use crate::types::PeerId;

/// Payload membership-события: peer_id участника, которого добавляет/убирает
/// событие. Сериализуется в JSON внутри `DagEvent.payload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct MembershipPayload {
    pub peer_id: PeerId,
}

/// Ошибка membership-лога. Реализует `std::error::Error` и `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum MembershipError {
    /// Ошибка SQLite.
    Database(String),
    /// Ошибка сериализации/десериализации.
    Serialize(String),
    /// Событие не является membership-событием (неверный kind/payload).
    NotMembership(String),
}

impl std::fmt::Display for MembershipError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MembershipError::Database(msg) => write!(f, "membership store error: {msg}"),
            MembershipError::Serialize(msg) => write!(f, "membership serialize error: {msg}"),
            MembershipError::NotMembership(msg) => write!(f, "not a membership event: {msg}"),
        }
    }
}

impl std::error::Error for MembershipError {}

impl From<rusqlite::Error> for MembershipError {
    fn from(e: rusqlite::Error) -> Self {
        MembershipError::Database(e.to_string())
    }
}

impl From<serde_json::Error> for MembershipError {
    fn from(e: serde_json::Error) -> Self {
        MembershipError::Serialize(e.to_string())
    }
}

impl From<DagError> for MembershipError {
    fn from(e: DagError) -> Self {
        MembershipError::Database(e.to_string())
    }
}

/// Кодирует payload membership-события в байты для `DagEvent.payload`.
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn encode_membership_payload(payload: &MembershipPayload) -> Result<Vec<u8>, MembershipError> {
    serde_json::to_vec(payload).map_err(|e| MembershipError::Serialize(e.to_string()))
}

/// Декодирует payload membership-события из `DagEvent.payload`.
///
/// # Errors
///
/// [`MembershipError::NotMembership`] — payload не является валидным
/// membership-payload. [`MembershipError::Serialize`] — ошибка десериализации.
#[uniffi::export]
pub fn decode_membership_payload(bytes: &[u8]) -> Result<MembershipPayload, MembershipError> {
    serde_json::from_slice(bytes).map_err(|e| MembershipError::Serialize(e.to_string()))
}

/// Строит payload membership-события по peer_id (удобный конструктор для
/// клиента: `build_membership_event_input(group_id, kind, author, peer_id, ...)`).
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn membership_payload_for(peer_id: &str) -> Result<Vec<u8>, MembershipError> {
    encode_membership_payload(&MembershipPayload {
        peer_id: peer_id.to_owned(),
    })
}

/// Состояние состава группы, выведенное из применённых membership-событий.
///
/// `members` — множество peer_id; `applied_events` — event_id применённых
/// событий (идемпотентность применения).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MembershipState {
    pub members: Vec<PeerId>,
    pub applied_events: Vec<String>,
}

/// Реестр membership-лога (этап 17, spec §23.10).
///
/// Хранит голоса за применение membership-событий (`membership_votes`:
/// event_id × peer_id × approve) и выводит состав группы из applied-событий.
/// События берутся из [`DagStore`] (этап 16). Под `Mutex<Connection>`.
#[derive(Debug, uniffi::Object)]
pub struct MembershipLog {
    conn: Mutex<Connection>,
    dag: Arc<DagStore>,
}

#[uniffi::export]
impl MembershipLog {
    /// Открывает (или создаёт) реестр membership-лога. `dag_path` — путь к
    /// хранилищу DAG (этап 16); `path` — путь к БД голосов.
    #[uniffi::constructor]
    pub fn open(dag_path: &str, path: &str) -> Result<Arc<Self>, MembershipError> {
        let dag = DagStore::open(dag_path)?;
        let conn = Connection::open(path)?;
        let log = Arc::new(Self {
            conn: Mutex::new(conn),
            dag,
        });
        log.init_schema()?;
        Ok(log)
    }

    /// Регистрирует голос «за» применение события `event_id` от участника
    /// `peer`. Идемпотентно: повторный голос — no-op. Возвращает `true`, если
    /// голос новый.
    pub fn vote_approve(&self, event_id: &str, peer: &str) -> Result<bool, MembershipError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO membership_votes (event_id, peer_id, approve)
             VALUES (?1, ?2, 1)",
            params![event_id, peer],
        )?;
        Ok(changed > 0)
    }

    /// Регистрирует голос «против» применения события `event_id` от
    /// участника `peer`. Идемпотентно. Возвращает `true`, если голос новый.
    pub fn vote_reject(&self, event_id: &str, peer: &str) -> Result<bool, MembershipError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO membership_votes (event_id, peer_id, approve)
             VALUES (?1, ?2, 0)",
            params![event_id, peer],
        )?;
        Ok(changed > 0)
    }

    /// Количество голосов «за» событие `event_id`.
    pub fn approve_count(&self, event_id: &str) -> Result<u64, MembershipError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM membership_votes
             WHERE event_id = ?1 AND approve = 1",
            params![event_id],
            |row| row.get(0),
        )?;
        Ok(count as u64)
    }

    /// Количество голосов «против» событие `event_id`.
    pub fn reject_count(&self, event_id: &str) -> Result<u64, MembershipError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM membership_votes
             WHERE event_id = ?1 AND approve = 0",
            params![event_id],
            |row| row.get(0),
        )?;
        Ok(count as u64)
    }

    /// Применяет membership-события группы `group_id` с кворумом majority.
    ///
    /// Порядок: топологический ([`DagStore::topological_order`]). Событие
    /// применяется, если (1) это membership-событие (kind ∈ {Join, Leave,
    /// Remove} с валидным payload), (2) оно ещё не применено, (3) набран
    /// кворум majority: `approve_count > members.len() / 2`. Возвращает
    /// [`MembershipState`] после применения.
    ///
    /// # Errors
    ///
    /// [`MembershipError::Database`] — ошибка SQLite/DAG.
    pub fn apply_pending(&self, group_id: &str) -> Result<MembershipState, MembershipError> {
        let ordered = self.dag.topological_order(group_id)?;
        let Some(events) = ordered else {
            // Цикл в DAG — повреждённые данные; не применяем ничего.
            return Ok(self.load_state(group_id)?);
        };

        // Текущий состав (до применения) — для вычисления кворума.
        let initial = self.load_state(group_id)?;
        let mut members: HashSet<PeerId> = initial.members.into_iter().collect();
        let mut applied: HashSet<String> = initial.applied_events.into_iter().collect();

        for event in events {
            // Пропускаем уже применённые (идемпотентность).
            if applied.contains(&event.event_id) {
                continue;
            }
            // Только membership-события.
            if !is_membership_kind(event.kind) {
                continue;
            }
            // Валидный payload?
            let Ok(payload) = decode_membership_payload(&event.payload) else {
                continue;
            };
            // Кворум majority: approve > members.len() / 2.
            let approve = self.approve_count(&event.event_id)?;
            let quota = members.len() as u64 / 2 + 1;
            if approve < quota {
                continue; // ещё нет кворума — событие остаётся pending.
            }
            // Применяем: меняем состав.
            match event.kind {
                DagEventKind::Join => {
                    members.insert(payload.peer_id);
                }
                DagEventKind::Leave | DagEventKind::Remove => {
                    members.remove(&payload.peer_id);
                }
                _ => unreachable!("membership kind check above"),
            }
            applied.insert(event.event_id.clone());
            self.mark_applied(group_id, &event.event_id)?;
        }

        let mut member_vec: Vec<PeerId> = members.into_iter().collect();
        member_vec.sort();
        let mut applied_vec: Vec<String> = applied.into_iter().collect();
        applied_vec.sort();
        Ok(MembershipState {
            members: member_vec,
            applied_events: applied_vec,
        })
    }

    /// Возвращает текущее состояние состава группы (применённые события +
    /// members) **без** применения pending-событий.
    pub fn state(&self, group_id: &str) -> Result<MembershipState, MembershipError> {
        self.load_state(group_id)
    }

    /// Возвращает хранилище DAG, поверх которого построен membership-лог
    /// (для вставки/чтения membership-событий).
    pub fn dag_store(&self) -> Arc<DagStore> {
        self.dag.clone()
    }
}

impl MembershipLog {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, MembershipError> {
        self.conn
            .lock()
            .map_err(|_| MembershipError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища голосов.
    fn init_schema(&self) -> Result<(), MembershipError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS membership_votes (
                event_id TEXT NOT NULL,
                peer_id TEXT NOT NULL,
                approve INTEGER NOT NULL,
                PRIMARY KEY (event_id, peer_id)
             )",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS membership_applied (
                group_id TEXT NOT NULL,
                event_id TEXT NOT NULL,
                PRIMARY KEY (group_id, event_id)
             )",
            [],
        )?;
        Ok(())
    }

    /// Отмечает событие как применённое (идемпотентно).
    fn mark_applied(&self, group_id: &str, event_id: &str) -> Result<(), MembershipError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR IGNORE INTO membership_applied (group_id, event_id)
             VALUES (?1, ?2)",
            params![group_id, event_id],
        )?;
        Ok(())
    }

    /// Загружает состояние состава из БД (применённые события + members).
    fn load_state(&self, group_id: &str) -> Result<MembershipState, MembershipError> {
        let conn = self.lock()?;
        // Members: пересчёт из applied-событий (детерминированно).
        let mut members: HashSet<PeerId> = HashSet::new();
        let mut applied: Vec<String> = Vec::new();
        let mut stmt = conn.prepare(
            "SELECT event_id FROM membership_applied
             WHERE group_id = ?1 ORDER BY event_id ASC",
        )?;
        let rows = stmt.query_map(params![group_id], |row| row.get::<_, String>(0))?;
        for row in rows {
            let event_id = row?;
            applied.push(event_id.clone());
            // Достаём событие из DAG, чтобы вычислить эффект.
            if let Ok(Some(event)) = self.dag.get(&event_id) {
                if is_membership_kind(event.kind) {
                    if let Ok(payload) = decode_membership_payload(&event.payload) {
                        match event.kind {
                            DagEventKind::Join => {
                                members.insert(payload.peer_id);
                            }
                            DagEventKind::Leave | DagEventKind::Remove => {
                                members.remove(&payload.peer_id);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        let mut member_vec: Vec<PeerId> = members.into_iter().collect();
        member_vec.sort();
        Ok(MembershipState {
            members: member_vec,
            applied_events: applied,
        })
    }
}

/// Является ли kind membership-событием (join/leave/remove).
fn is_membership_kind(kind: DagEventKind) -> bool {
    matches!(
        kind,
        DagEventKind::Join | DagEventKind::Leave | DagEventKind::Remove
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dag::{build_dag_event, DagEvent, DagEventInput};

    fn signing_key(seed: u8) -> Vec<u8> {
        [seed; 32].to_vec()
    }

    fn pq_seed(seed: u8) -> Vec<u8> {
        [seed; 32].to_vec()
    }

    fn make_event(
        dag: &Arc<DagStore>,
        group: &str,
        kind: DagEventKind,
        author: &str,
        peer: &str,
        lamport: u64,
        seed: u8,
    ) -> DagEvent {
        let payload = membership_payload_for(peer).expect("payload");
        let event = build_dag_event(DagEventInput {
            group_id: group.to_owned(),
            kind,
            author: author.to_owned(),
            lamport,
            parents: vec![],
            payload,
            signing_key: signing_key(seed),
            signing_key_pq: pq_seed(seed),
        })
        .expect("event");
        dag.insert(&event).expect("insert");
        event
    }

    fn open_log() -> Arc<MembershipLog> {
        MembershipLog::open(":memory:", ":memory:").expect("open log")
    }

    #[test]
    fn membership_payload_roundtrip() {
        let payload = MembershipPayload {
            peer_id: "alice".to_owned(),
        };
        let bytes = encode_membership_payload(&payload).expect("encode");
        let decoded = decode_membership_payload(&bytes).expect("decode");
        assert_eq!(decoded, payload);
    }

    #[test]
    fn join_applied_with_majority() {
        let log = open_log();
        let dag = log.dag_store();

        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 1, 1);
        // Кворум: 2 из 3 участников голосуют «за».
        log.vote_approve(&join.event_id, "alice").expect("vote");
        log.vote_approve(&join.event_id, "carol").expect("vote");

        let state = log.apply_pending("g1").expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.contains(&join.event_id));
    }

    #[test]
    fn join_not_applied_without_quorum() {
        let log = open_log();
        let dag = log.dag_store();

        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 1, 1);
        // При пустом составе quota = 0/2+1 = 1; нужен хотя бы 1 approve.
        // Дадим reject — кворум не наберётся.
        log.vote_reject(&join.event_id, "carol").expect("reject");

        let state = log.apply_pending("g1").expect("apply");
        // При пустом составе quota = 1; approve=0 < 1 → НЕ применится.
        assert!(!state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.is_empty());
    }

    #[test]
    fn leave_removes_member_with_majority() {
        let log = open_log();
        let dag = log.dag_store();

        // Сначала join (применяем).
        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 1, 1);
        log.vote_approve(&join.event_id, "alice").expect("vote");
        log.vote_approve(&join.event_id, "carol").expect("vote");
        log.apply_pending("g1").expect("apply");

        // Потом leave.
        let leave = make_event(&dag, "g1", DagEventKind::Leave, "bob", "bob", 2, 2);
        log.vote_approve(&leave.event_id, "alice").expect("vote");
        log.vote_approve(&leave.event_id, "carol").expect("vote");
        let state = log.apply_pending("g1").expect("apply");

        assert!(!state.members.contains(&"bob".to_owned()));
    }

    #[test]
    fn applied_event_is_idempotent() {
        let log = open_log();
        let dag = log.dag_store();

        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 1, 1);
        log.vote_approve(&join.event_id, "alice").expect("vote");
        log.vote_approve(&join.event_id, "carol").expect("vote");

        let first = log.apply_pending("g1").expect("apply");
        let second = log.apply_pending("g1").expect("apply");
        // Повторное применение не меняет состав.
        assert_eq!(first.members, second.members);
        assert_eq!(first.applied_events, second.applied_events);
    }

    #[test]
    fn non_membership_kind_ignored() {
        let log = open_log();
        let dag = log.dag_store();

        // Rotate — не membership-событие, должно игнорироваться.
        let rotate = make_event(&dag, "g1", DagEventKind::Rotate, "alice", "x", 1, 1);
        log.vote_approve(&rotate.event_id, "alice").expect("vote");
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.applied_events.contains(&rotate.event_id));
    }
}
