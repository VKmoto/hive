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
//! большинства действующих участников, кроме объекта голосования. Голоса
//! хранятся в `membership_votes` (event_id × peer_id); голоса посторонних
//! и объекта не учитываются. Автоматическое одобрение каждого полученного
//! события недопустимо: клиент должен собрать явные голоса участников.
//!
//! Первый участник закладывает состав self-Join-событием (payload.peer_id
//! совпадает с подписантом). Дальнейшие изменения состава требуют кворума.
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
            return self.load_state(group_id);
        };

        // Текущий состав (до применения) — для вычисления кворума.
        let initial = self.load_state(group_id)?;
        let mut members: HashSet<PeerId> = initial.members.into_iter().collect();
        let mut applied: HashSet<String> = initial.applied_events.into_iter().collect();
        let known_ids: HashSet<String> = events.iter().map(|e| e.event_id.clone()).collect();
        let membership_ids: HashSet<String> = events
            .iter()
            .filter(|e| is_membership_kind(e.kind))
            .map(|e| e.event_id.clone())
            .collect();

        for event in &events {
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
            // Причинность: membership-событие нельзя применять, пока не
            // применён его membership-предок, и нельзя трактовать событие с
            // ещё не полученными родителями. Иначе leave потомка мог бы
            // примениться раньше join родителя и state() разошёлся бы с DAG.
            let blocked_by_parent = event.parents.iter().any(|parent| {
                !known_ids.contains(parent)
                    || (membership_ids.contains(parent) && !applied.contains(parent))
            });
            if blocked_by_parent {
                continue;
            }
            // Голос первого участника (self-Join) закладывает состав с нуля:
            // без этого кворум при пустом составе был бы недостижим. Подпись
            // события уже проверена до вставки в DagStore.
            if members.is_empty()
                && event.kind == DagEventKind::Join
                && event.author == payload.peer_id
            {
                members.insert(payload.peer_id);
                applied.insert(event.event_id.clone());
                self.mark_applied(group_id, &event.event_id)?;
                continue;
            }
            // Кворум majority: голоса только действующих участников, кроме
            // объекта голосования. Голоса посторонних не учитываются.
            let eligible = members
                .iter()
                .filter(|member| **member != payload.peer_id)
                .count() as u64;
            let approvers = self.approver_ids(&event.event_id)?;
            let approve = members
                .iter()
                .filter(|member| **member != payload.peer_id && approvers.contains(*member))
                .count() as u64;
            let quota = eligible / 2 + 1;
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
        let mut applied: Vec<String> = {
            let conn = self.lock()?;
            let mut stmt = conn.prepare(
                "SELECT event_id FROM membership_applied
                 WHERE group_id = ?1 ORDER BY event_id ASC",
            )?;
            let rows = stmt.query_map(params![group_id], |row| row.get::<_, String>(0))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row?);
            }
            ids
        };
        applied.sort();
        let applied_set: HashSet<&str> = applied.iter().map(String::as_str).collect();
        // Members пересчитываются в порядке причинности DAG, а не по
        // алфавиту event_id: join и последующий leave не коммутируют.
        let ordered = self.dag.topological_order(group_id)?;
        let Some(events) = ordered else {
            return Err(MembershipError::Database("DAG contains a cycle".to_owned()));
        };
        let mut members: HashSet<PeerId> = HashSet::new();
        for event in events {
            if !applied_set.contains(event.event_id.as_str()) || !is_membership_kind(event.kind) {
                continue;
            }
            let Ok(payload) = decode_membership_payload(&event.payload) else {
                continue;
            };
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
        let mut member_vec: Vec<PeerId> = members.into_iter().collect();
        member_vec.sort();
        Ok(MembershipState {
            members: member_vec,
            applied_events: applied,
        })
    }

    /// Множество участников, проголосовавших «за» событие.
    fn approver_ids(&self, event_id: &str) -> Result<HashSet<PeerId>, MembershipError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT peer_id FROM membership_votes
             WHERE event_id = ?1 AND approve = 1",
        )?;
        let rows = stmt.query_map(params![event_id], |row| row.get::<_, String>(0))?;
        let mut approvers = HashSet::new();
        for row in rows {
            approvers.insert(row?);
        }
        Ok(approvers)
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

    fn bootstrap_alice(log: &Arc<MembershipLog>, group: &str) -> DagEvent {
        let dag = log.dag_store();
        let genesis = make_event(&dag, group, DagEventKind::Join, "alice", "alice", 1, 1);
        let state = log.apply_pending(group).expect("bootstrap");
        assert_eq!(state.members, vec!["alice".to_owned()]);
        genesis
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
        bootstrap_alice(&log, "g1");

        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        // Голос alice (действующий участник) — кворум; голос carol
        // (посторонняя) не учитывается.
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
        bootstrap_alice(&log, "g1");

        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        log.vote_reject(&join.event_id, "alice").expect("reject");

        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.members.contains(&"bob".to_owned()));
        assert_eq!(state.members, vec!["alice".to_owned()]);
    }

    #[test]
    fn leave_removes_member_with_majority() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");

        // Сначала join (применяем).
        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        log.vote_approve(&join.event_id, "alice").expect("vote");
        log.apply_pending("g1").expect("apply");

        // Потом leave.
        let leave = make_event(&dag, "g1", DagEventKind::Leave, "bob", "bob", 3, 2);
        log.vote_approve(&leave.event_id, "alice").expect("vote");
        let state = log.apply_pending("g1").expect("apply");

        assert!(!state.members.contains(&"bob".to_owned()));
    }

    #[test]
    fn applied_event_is_idempotent() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");

        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        log.vote_approve(&join.event_id, "alice").expect("vote");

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

    #[test]
    fn non_member_and_subject_votes_are_ignored() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        // bob — объект голосования и ещё не участник; mallory — посторонняя.
        log.vote_approve(&join.event_id, "bob").expect("vote");
        log.vote_approve(&join.event_id, "mallory").expect("vote");
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.members.contains(&"bob".to_owned()));

        log.vote_approve(&join.event_id, "alice").expect("vote");
        let state = log.apply_pending("g1").expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));

        // Объект удаления не может сам себе засчитать решающий голос.
        let leave = make_event(&dag, "g1", DagEventKind::Leave, "bob", "bob", 3, 2);
        log.vote_approve(&leave.event_id, "bob").expect("vote");
        let state = log.apply_pending("g1").expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
        log.vote_approve(&leave.event_id, "alice").expect("vote");
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.members.contains(&"bob".to_owned()));
    }

    #[test]
    fn state_after_reload_uses_causal_order() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        log.vote_approve(&join.event_id, "alice").expect("vote");
        log.apply_pending("g1").expect("apply");
        // Подбираем leave с event_id лексикографически раньше join: без
        // причинного порядка state() применил бы leave раньше join.
        let payload = membership_payload_for("bob").expect("payload");
        let mut leave = None;
        for lamport in 3..1000 {
            let candidate = build_dag_event(DagEventInput {
                group_id: "g1".to_owned(),
                kind: DagEventKind::Leave,
                author: "bob".to_owned(),
                lamport,
                parents: vec![join.event_id.clone()],
                payload: payload.clone(),
                signing_key: signing_key(2),
                signing_key_pq: pq_seed(2),
            })
            .expect("candidate");
            if candidate.event_id < join.event_id {
                leave = Some(candidate);
                break;
            }
        }
        let leave = leave.expect("leave id before join id");
        dag.insert(&leave).expect("insert leave");
        log.vote_approve(&leave.event_id, "alice").expect("vote");
        let after_apply = log.apply_pending("g1").expect("apply leave");
        assert!(!after_apply.members.contains(&"bob".to_owned()));
        let after_reload = log.state("g1").expect("reload");
        assert_eq!(after_reload.members, after_apply.members);
        assert!(!after_reload.members.contains(&"bob".to_owned()));
    }

    #[test]
    fn child_of_pending_membership_event_waits_for_parent() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let join = make_event(&dag, "g1", DagEventKind::Join, "alice", "bob", 2, 1);
        // Bob ещё не принят, но его Leave уже набрал голос alice и ссылается
        // на pending Join. Применять Leave до Join нельзя: state() позже
        // воспроизведёт J→L и получит другой состав.
        let leave = build_dag_event(DagEventInput {
            group_id: "g1".to_owned(),
            kind: DagEventKind::Leave,
            author: "bob".to_owned(),
            lamport: 3,
            parents: vec![join.event_id.clone()],
            payload: membership_payload_for("bob").expect("payload"),
            signing_key: signing_key(2),
            signing_key_pq: pq_seed(2),
        })
        .expect("leave");
        dag.insert(&leave).expect("insert leave");
        log.vote_approve(&leave.event_id, "alice").expect("vote");
        let blocked = log.apply_pending("g1").expect("apply blocked");
        assert_eq!(blocked.members, vec!["alice".to_owned()]);
        assert!(!blocked.applied_events.contains(&leave.event_id));
        assert_eq!(log.state("g1").expect("state"), blocked);

        log.vote_approve(&join.event_id, "alice").expect("vote");
        let applied = log.apply_pending("g1").expect("apply both");
        // J применяется, затем L (оба в причинном порядке) удаляет bob.
        assert_eq!(applied.members, vec!["alice".to_owned()]);
        assert!(applied.applied_events.contains(&join.event_id));
        assert!(applied.applied_events.contains(&leave.event_id));
        assert_eq!(log.state("g1").expect("state"), applied);
    }
}
