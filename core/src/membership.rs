//! Membership-лог группы (этап 17, spec §23.10): join/leave/remove события
//! поверх DAG (этап 16).
//!
//! ## Политика применения (решение пользователя)
//!
//! - **Join и добровольный leave применяются автоматически**, без голосования. Join защищён HMAC-SHA256 invite-proof группы (см. [`crate::groups::create_invite`]), паролем группы и TTL приглашения 10 минут (см. [`crate::groups::verify_invite`]). Leave разрешён только автору-себе.
//! - **Genesis** защищён тем же HMAC-proof (`payload.genesis`): посторонний не может подсунуть joiner'у фейковый genesis.
//! - **Remove требует кворума majority** действующих участников, кроме
//!   объекта, и авторства действующего участника. Голоса — явные
//!   подписанные события [`DagEventKind::Vote`]: автор события —
//!   голосующий, payload — [`MembershipVotePayload`] (`proposal_event_id` +
//!   `approve`). Первый по топологическому порядку голос автора по данному
//!   предложению считается окончательным (повторные игнорируются); голоса
//!   посторонних, объекта голосования и невалидные payload не учитываются.
//!
//! ## Модель
//!
//! Membership-события — это [`DagEvent`] с `kind ∈ {Join, Leave, Remove}` и
//! JSON-payload [`MembershipPayload`] (какого участника добавляет/убирает
//! событие). События хранятся в [`DagStore`] (подписаны, идемпотентны,
//! топосортируемы).
//!
//! Первым закладывает состав genesis self-Join-событием с invite-proof
//! (`payload.genesis` = true, proof-поля из [`crate::groups::GroupInvite`]).
//! Join-события с proof применяются только после genesis и только при
//! валидном proof. Genesis **без** proof не применяется: посторонний не
//! может подсунуть joiner'у фейковый genesis.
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

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::dag::{DagError, DagEventKind, DagStore};
use crate::groups::{verify_invite, verify_invite_proof, GroupInvite};
use crate::types::PeerId;

/// Payload membership-события: peer_id участника, которого добавляет/убирает
/// событие, и invite-proof группы. Сериализуется в JSON внутри
/// `DagEvent.payload`.
///
/// `genesis` и `invite_expires_at`/`invite_token` присутствуют только у
/// genesis- и Join-событий с invite-proof (вход по QR + паролю): proof —
/// HMAC-SHA256 invite_token группы (см. [`crate::groups::create_invite`]).
/// Поля опциональны: старые payload (leave, remove, legacy join) не
/// содержат их и декодируются через `#[serde(default)]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct MembershipPayload {
    pub peer_id: PeerId,
    #[serde(default)]
    pub genesis: bool,
    #[serde(default)]
    pub invite_expires_at: Option<u64>,
    #[serde(default)]
    pub invite_token: Option<String>,
}

/// Payload Vote-события: event_id предложения, за/против которого голосует
/// автор события (автор [`DagEvent`] и есть голосующий). Сериализуется в
/// JSON внутри `DagEvent.payload` события `kind = Vote`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct MembershipVotePayload {
    pub proposal_event_id: String,
    pub approve: bool,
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
/// Возвращает payload без invite-proof (`genesis` = false, proof-поля =
/// None): используется leave и remove. Для genesis —
/// [`membership_genesis_payload_for`], для join с proof —
/// [`membership_join_payload_for`].
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn membership_payload_for(peer_id: &str) -> Result<Vec<u8>, MembershipError> {
    encode_membership_payload(&MembershipPayload {
        peer_id: peer_id.to_owned(),
        genesis: false,
        invite_expires_at: None,
        invite_token: None,
    })
}

/// Строит payload Join-события с invite-proof (вход по QR + паролю):
/// `genesis` = false, `invite_expires_at` и `invite_token` из
/// [`crate::groups::GroupInvite`]. Proof проверяется при применении события
/// через [`crate::groups::verify_invite`] (пароль передаётся в
/// [`MembershipLog::apply_pending_with_password`]).
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn membership_join_payload_for(
    peer_id: &str,
    invite_expires_at: u64,
    invite_token: &str,
) -> Result<Vec<u8>, MembershipError> {
    encode_membership_payload(&MembershipPayload {
        peer_id: peer_id.to_owned(),
        genesis: false,
        invite_expires_at: Some(invite_expires_at),
        invite_token: Some(invite_token.to_owned()),
    })
}

/// Строит payload genesis-события (первый участник, закладывает состав) с
/// invite-proof: `genesis` = true, `invite_expires_at` и `invite_token` из
/// [`crate::groups::GroupInvite`]. Proof проверяется при применении события
/// через [`crate::groups::verify_invite`] (пароль передаётся в
/// [`MembershipLog::apply_pending_with_password`]): genesis без валидного
/// proof не применяется — посторонний не может подсунуть joiner'у фейковый
/// genesis.
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn membership_genesis_payload_for(
    peer_id: &str,
    invite_expires_at: u64,
    invite_token: &str,
) -> Result<Vec<u8>, MembershipError> {
    encode_membership_payload(&MembershipPayload {
        peer_id: peer_id.to_owned(),
        genesis: true,
        invite_expires_at: Some(invite_expires_at),
        invite_token: Some(invite_token.to_owned()),
    })
}

/// Кодирует payload Vote-события в байты для `DagEvent.payload`.
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn encode_membership_vote_payload(
    payload: &MembershipVotePayload,
) -> Result<Vec<u8>, MembershipError> {
    serde_json::to_vec(payload).map_err(|e| MembershipError::Serialize(e.to_string()))
}

/// Декодирует payload Vote-события из `DagEvent.payload`.
///
/// # Errors
///
/// [`MembershipError::Serialize`] — payload не является валидным
/// vote-payload (битый JSON или отсутствие полей).
#[uniffi::export]
pub fn decode_membership_vote_payload(
    bytes: &[u8],
) -> Result<MembershipVotePayload, MembershipError> {
    serde_json::from_slice(bytes).map_err(|e| MembershipError::Serialize(e.to_string()))
}

/// Строит payload Vote-события (удобный конструктор для клиента:
/// голос по предложению `proposal_event_id`).
///
/// # Errors
///
/// [`MembershipError::Serialize`] — ошибка сериализации.
#[uniffi::export]
pub fn membership_vote_payload_for(
    proposal_event_id: &str,
    approve: bool,
) -> Result<Vec<u8>, MembershipError> {
    encode_membership_vote_payload(&MembershipVotePayload {
        proposal_event_id: proposal_event_id.to_owned(),
        approve,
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
/// Хранит id применённых membership-событий (`membership_applied`) и выводит
/// состав группы из них; голоса — явные подписанные `Vote`-события в DAG
/// ([`DagStore`], этап 16). Под `Mutex<Connection>`.
#[derive(Debug, uniffi::Object)]
pub struct MembershipLog {
    conn: Mutex<Connection>,
    dag: Arc<DagStore>,
}

#[uniffi::export]
impl MembershipLog {
    /// Открывает (или создаёт) реестр membership-лога. `dag_path` — путь к
    /// хранилищу DAG (этап 16); `path` — путь к БД применённых событий.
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

    /// Применяет membership-события группы `group_id` с новой политикой:
    /// join и добровольный leave применяются автоматически (без голосов),
    /// remove — по-прежнему кворум majority.
    ///
    /// Правила применения (порядок — топологический,
    /// [`DagStore::topological_order`]):
    ///
    /// - **Genesis**: первый участник закладывает состав self-Join-событием
    ///   с invite-proof (`payload.genesis` == true, proof-поля из
    ///   [`crate::groups::GroupInvite`], proof валиден при `now_unix`) —
    ///   применяется всегда; genesis **без** валидного proof не
    ///   применяется (защита от фейкового genesis постороннего).
    /// - **Join с proof** (после genesis): применяется автоматически, если
    ///   author == payload.peer_id, payload содержит `invite_expires_at` и
    ///   `invite_token`, пароль передан, и [`crate::groups::verify_invite`]
    ///   подтверждает proof при `now_unix`. Голоса за Join больше не
    ///   учитываются: событие без proof/с неверным proof остаётся pending.
    /// - **Leave**: применяется сразу без голосов, если author ==
    ///   payload.peer_id и peer_id реально в `members` (чужой автор leave
    ///   не может исключить участника).
    /// - **Remove**: кворум majority действующих участников, кроме объекта;
    ///   голоса только действующих, кроме объекта; дополнительно автор
    ///   Remove должен быть действующим участником.
    ///
    /// Возвращает [`MembershipState`] после применения.
    ///
    /// # Errors
    ///
    /// [`MembershipError::Database`] — ошибка SQLite/DAG.
    pub fn apply_pending_with_password(
        &self,
        group_id: &str,
        password: &str,
        now_unix: u64,
    ) -> Result<MembershipState, MembershipError> {
        self.apply_pending_internal(group_id, Some(password), now_unix)
    }

    /// Совместимая обёртка [`MembershipLog::apply_pending_with_password`]
    /// без пароля: новые join с proof и genesis **не принимаются** (пароль
    /// не передан, proof не проверяется); применяются leave автора-себя
    /// и remove с кворумом. Оставлено для внутренних и старых вызовов; для
    /// входа по приглашению используйте
    /// [`MembershipLog::apply_pending_with_password`].
    ///
    /// # Errors
    ///
    /// [`MembershipError::Database`] — ошибка SQLite/DAG.
    pub fn apply_pending(&self, group_id: &str) -> Result<MembershipState, MembershipError> {
        self.apply_pending_internal(group_id, None, 0)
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

    /// §26: активный ban исключает device peer_id из состава и кворума до
    /// until_ms (миллисекунды). Вызывается после применения Ban в ledger;
    /// после истечения запись очищается clear_expired_exclusions.
    pub fn exclude_banned(
        &self,
        group_id: &str,
        peer_id: &str,
        until_ms: u64,
    ) -> Result<(), MembershipError> {
        let cutoff = self
            .dag
            .topological_order(group_id)?
            .map(|events| events.len() as i64)
            .unwrap_or(0);
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO membership_exclusions (group_id, peer_id, until_ms, cutoff_seq)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(group_id, peer_id) DO UPDATE SET
                 until_ms = MAX(until_ms, excluded.until_ms),
                 cutoff_seq = MAX(cutoff_seq, excluded.cutoff_seq)",
            params![group_id, peer_id, until_ms as i64, cutoff],
        )?;
        Ok(())
    }

    pub fn clear_expired_exclusions(&self, now_ms: u64) -> Result<(), MembershipError> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE membership_exclusions SET until_ms = 0
             WHERE until_ms > 0 AND until_ms <= ?1",
            params![now_ms as i64],
        )?;
        Ok(())
    }
}

impl MembershipLog {
    /// Ядро применения membership-событий (см. документацию
    /// [`MembershipLog::apply_pending_with_password`]): `password` — пароль
    /// группы для проверки invite-proof (`None` — proof не проверяется).
    fn apply_pending_internal(
        &self,
        group_id: &str,
        password: Option<&str>,
        now_unix: u64,
    ) -> Result<MembershipState, MembershipError> {
        let ordered = self.dag.topological_order(group_id)?;
        let Some(events) = ordered else {
            // Цикл в DAG — повреждённые данные; не применяем ничего.
            return self.load_state(group_id);
        };

        // Текущий состав (до применения) — для вычисления кворума.
        let initial = self.load_state(group_id)?;
        let mut members: HashSet<PeerId> = initial.members.into_iter().collect();
        let exclusions: HashMap<PeerId, (i64, i64)> = {
            let conn = self.lock()?;
            let mut statement = conn.prepare(
                "SELECT peer_id, until_ms, cutoff_seq FROM membership_exclusions
                 WHERE group_id = ?1",
            )?;
            let rows = statement.query_map(params![group_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            let mut peers = HashMap::new();
            for peer in rows {
                let (peer, until, cutoff) = peer?;
                peers.insert(peer, (until, cutoff));
            }
            peers
        };
        let mut applied: HashSet<String> = initial.applied_events.into_iter().collect();
        let known_ids: HashSet<String> = events.iter().map(|e| e.event_id.clone()).collect();
        let membership_ids: HashSet<String> = events
            .iter()
            .filter(|e| is_membership_kind(e.kind))
            .map(|e| e.event_id.clone())
            .collect();

        // Подписанные голоса: первый по топологическому порядку голос автора
        // по данному предложению окончательный; повторные голоса и Vote с
        // невалидным payload игнорируются. Голоса нужны только для Remove.
        let mut votes: HashMap<(PeerId, String), bool> = HashMap::new();
        for event in &events {
            if event.kind != DagEventKind::Vote {
                continue;
            }
            let Ok(vote_payload) = decode_membership_vote_payload(&event.payload) else {
                continue;
            };
            votes
                .entry((event.author.clone(), vote_payload.proposal_event_id))
                .or_insert(vote_payload.approve);
        }

        for (seq, event) in events.iter().enumerate() {
            // Пропускаем уже применённые (идемпотентность).
            if applied.contains(&event.event_id) {
                continue;
            }
            // Только membership-события (Vote-события — лишь голоса).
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
            match event.kind {
                DagEventKind::Join => {
                    // Genesis и proof-Join проверяются одним и тем же
                    // HMAC-invite-proof: genesis — только при пустом составе
                    // (applied.is_empty) и только с валидным proof; proof-Join
                    // — только после genesis. Без валидного proof событие
                    // остаётся pending (голоса за Join не учитываются).
                    if event.author != payload.peer_id {
                        continue;
                    }
                    if let Some((until, cutoff)) = exclusions.get(&payload.peer_id) {
                        if *until > 0 || (seq as i64) < *cutoff {
                            continue;
                        }
                    }
                    let is_genesis_branch = payload.genesis && applied.is_empty();
                    let requires_nonempty_members = !payload.genesis && members.is_empty();
                    if requires_nonempty_members {
                        // Proof-Join при пустом составе: genesis создателя
                        // должен примениться первым.
                        continue;
                    }
                    if !is_genesis_branch && payload.genesis {
                        // genesis-событие при непустом составе — не genesis
                        // (состав уже закладывает создатель).
                        continue;
                    }
                    let Some(invite_token) = &payload.invite_token else {
                        continue; // без proof — pending (голоса не считаются).
                    };
                    let Some(invite_expires_at) = payload.invite_expires_at else {
                        continue;
                    };
                    let Some(password) = password else {
                        continue; // пароль не передан — proof не проверяем.
                    };
                    let invite = GroupInvite {
                        group_id: group_id.to_owned(),
                        invite_token: invite_token.clone(),
                        epoch: 0,
                        expires_at: invite_expires_at,
                    };
                    let proof_valid = if is_genesis_branch {
                        // Genesis создан вместе с группой: его proof остаётся
                        // валидным для будущих участников и после TTL
                        // исходного QR. Обычный join проверяет TTL.
                        verify_invite_proof(&invite, password)
                    } else {
                        verify_invite(&invite, password, now_unix)
                    };
                    if !proof_valid {
                        continue; // неверный proof / истёк — остаётся pending.
                    }
                    members.insert(payload.peer_id.clone());
                    applied.insert(event.event_id.clone());
                    self.mark_applied(group_id, &event.event_id)?;
                }
                DagEventKind::Leave => {
                    // Добровольный leave: только автор-себя и только если
                    // участник реально в составе. Без голосов.
                    if event.author != payload.peer_id || !members.contains(&payload.peer_id) {
                        continue;
                    }
                    members.remove(&payload.peer_id);
                    applied.insert(event.event_id.clone());
                    self.mark_applied(group_id, &event.event_id)?;
                }
                DagEventKind::Remove => {
                    // Автор Remove должен быть действующим участником.
                    if !members.contains(&event.author) {
                        continue;
                    }
                    // Кворум majority: голоса только действующих участников,
                    // кроме объекта голосования. Голоса посторонних и
                    // объекта не учитываются.
                    let mut eligible = 0_u64;
                    let mut approve = 0_u64;
                    for member in &members {
                        if *member == payload.peer_id {
                            continue;
                        }
                        eligible += 1;
                        if votes
                            .get(&(member.clone(), event.event_id.clone()))
                            .copied()
                            .unwrap_or(false)
                        {
                            approve += 1;
                        }
                    }
                    let quota = eligible / 2 + 1;
                    if approve < quota {
                        continue; // ещё нет кворума — событие остаётся pending.
                    }
                    members.remove(&payload.peer_id);
                    applied.insert(event.event_id.clone());
                    self.mark_applied(group_id, &event.event_id)?;
                }
                _ => {}
            }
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
}

impl MembershipLog {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, MembershipError> {
        self.conn
            .lock()
            .map_err(|_| MembershipError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища применённых событий. Старая таблица
    /// `membership_votes` (локальные голоса до перевода на Vote-события) в
    /// существующих БД игнорируется и не создаётся.
    fn init_schema(&self) -> Result<(), MembershipError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS membership_applied (
                group_id TEXT NOT NULL,
                event_id TEXT NOT NULL,
                PRIMARY KEY (group_id, event_id)
             )",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS membership_exclusions (
                group_id TEXT NOT NULL,
                peer_id TEXT NOT NULL,
                until_ms INTEGER NOT NULL,
                cutoff_seq INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (group_id, peer_id)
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
        let excluded: HashMap<PeerId, (i64, i64)> = {
            let conn = self.lock()?;
            let mut statement = conn.prepare(
                "SELECT peer_id, until_ms, cutoff_seq FROM membership_exclusions
                 WHERE group_id = ?1",
            )?;
            let rows = statement.query_map(params![group_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            })?;
            let mut peers = HashMap::new();
            for peer in rows {
                let (peer, until, cutoff) = peer?;
                peers.insert(peer, (until, cutoff));
            }
            peers
        };
        // Members пересчитываются в порядке причинности DAG, а не по
        // алфавиту event_id: join и последующий leave не коммутируют.
        let ordered = self.dag.topological_order(group_id)?;
        let Some(events) = ordered else {
            return Err(MembershipError::Database("DAG contains a cycle".to_owned()));
        };
        let mut members: HashSet<PeerId> = HashSet::new();
        for (seq, event) in events.into_iter().enumerate() {
            if !applied_set.contains(event.event_id.as_str()) || !is_membership_kind(event.kind) {
                continue;
            }
            let Ok(payload) = decode_membership_payload(&event.payload) else {
                continue;
            };
            if let Some((until, cutoff)) = excluded.get(&payload.peer_id) {
                if *until > 0 || (seq as i64) < *cutoff {
                    continue;
                }
            }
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
    use crate::groups::{create_invite, INVITE_TTL_SECONDS};

    fn signing_key(seed: u8) -> Vec<u8> {
        [seed; 32].to_vec()
    }

    fn pq_seed(seed: u8) -> Vec<u8> {
        [seed; 32].to_vec()
    }

    /// Детерминированный seed подписного ключа участника (для тестов).
    fn seed_of(peer: &str) -> u8 {
        match peer {
            "alice" => 1,
            "bob" => 2,
            "carol" => 3,
            "mallory" => 4,
            _ => 9,
        }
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

    /// Genesis-событие создателя: self-Join с invite-proof
    /// ([`membership_genesis_payload_for`]), событие подписано ключом `peer`.
    fn make_genesis_event_with_proof(
        dag: &Arc<DagStore>,
        group: &str,
        peer: &str,
        password: &str,
        now_unix: u64,
        lamport: u64,
    ) -> DagEvent {
        let invite = create_invite(group, 0, password, now_unix);
        let payload = membership_genesis_payload_for(peer, invite.expires_at, &invite.invite_token)
            .expect("payload");
        let event = build_dag_event(DagEventInput {
            group_id: group.to_owned(),
            kind: DagEventKind::Join,
            author: peer.to_owned(),
            lamport,
            parents: vec![],
            payload,
            signing_key: signing_key(seed_of(peer)),
            signing_key_pq: pq_seed(seed_of(peer)),
        })
        .expect("event");
        dag.insert(&event).expect("insert");
        event
    }

    /// Self-Join-событие участника `peer` с invite-proof: токен и срок
    /// действия берутся из [`create_invite`] (TTL = 10 минут), событие
    /// подписано ключом `peer` (joinер сам подписывает своё событие).
    fn make_join_event_with_proof(
        dag: &Arc<DagStore>,
        group: &str,
        peer: &str,
        password: &str,
        now_unix: u64,
        lamport: u64,
    ) -> (DagEvent, u64, String) {
        let invite = create_invite(group, 0, password, now_unix);
        let payload = membership_join_payload_for(peer, invite.expires_at, &invite.invite_token)
            .expect("payload");
        let event = build_dag_event(DagEventInput {
            group_id: group.to_owned(),
            kind: DagEventKind::Join,
            author: peer.to_owned(),
            lamport,
            parents: vec![],
            payload,
            signing_key: signing_key(seed_of(peer)),
            signing_key_pq: pq_seed(seed_of(peer)),
        })
        .expect("event");
        dag.insert(&event).expect("insert");
        (event, invite.expires_at, invite.invite_token)
    }

    /// Явный подписанный голос `voter` за/против предложения `proposal_id`.
    fn cast_vote(
        dag: &Arc<DagStore>,
        group: &str,
        proposal_id: &str,
        voter: &str,
        approve: bool,
        lamport: u64,
    ) -> DagEvent {
        let payload = membership_vote_payload_for(proposal_id, approve).expect("vote payload");
        let event = build_dag_event(DagEventInput {
            group_id: group.to_owned(),
            kind: DagEventKind::Vote,
            author: voter.to_owned(),
            lamport,
            parents: vec![],
            payload,
            signing_key: signing_key(seed_of(voter)),
            signing_key_pq: pq_seed(seed_of(voter)),
        })
        .expect("vote event");
        dag.insert(&event).expect("insert vote");
        event
    }

    fn open_log() -> Arc<MembershipLog> {
        MembershipLog::open(":memory:", ":memory:").expect("open log")
    }

    fn bootstrap_alice(log: &Arc<MembershipLog>, group: &str) -> DagEvent {
        let dag = log.dag_store();
        let genesis = make_genesis_event_with_proof(&dag, group, "alice", "secret", 1_000, 1);
        let state = log
            .apply_pending_with_password(group, "secret", 1_001)
            .expect("bootstrap");
        assert_eq!(state.members, vec!["alice".to_owned()]);
        genesis
    }

    #[test]
    fn membership_payload_roundtrip() {
        let payload = MembershipPayload {
            peer_id: "alice".to_owned(),
            genesis: false,
            invite_expires_at: None,
            invite_token: None,
        };
        let bytes = encode_membership_payload(&payload).expect("encode");
        let decoded = decode_membership_payload(&bytes).expect("decode");
        assert_eq!(decoded, payload);
    }

    #[test]
    fn legacy_payload_decodes_without_invite_fields() {
        // Старый JSON (только peer_id) декодируется: genesis = false,
        // proof-поля = None.
        let decoded: MembershipPayload =
            serde_json::from_str(r#"{"peer_id":"alice"}"#).expect("legacy decode");
        assert_eq!(decoded.peer_id, "alice");
        assert!(!decoded.genesis);
        assert_eq!(decoded.invite_expires_at, None);
        assert_eq!(decoded.invite_token, None);
    }

    #[test]
    fn join_payload_with_proof_roundtrip() {
        let payload = MembershipPayload {
            peer_id: "bob".to_owned(),
            genesis: false,
            invite_expires_at: Some(1_600),
            invite_token: Some("aa".repeat(32)),
        };
        let bytes = encode_membership_payload(&payload).expect("encode");
        let decoded = decode_membership_payload(&bytes).expect("decode");
        assert_eq!(decoded, payload);
        // membership_join_payload_for кодирует тот же payload.
        let built = membership_join_payload_for("bob", 1_600, &"aa".repeat(32)).expect("built");
        assert_eq!(built, bytes);
    }

    #[test]
    fn genesis_payload_with_proof_roundtrip() {
        let payload = MembershipPayload {
            peer_id: "alice".to_owned(),
            genesis: true,
            invite_expires_at: Some(1_600),
            invite_token: Some("aa".repeat(32)),
        };
        let bytes = encode_membership_payload(&payload).expect("encode");
        let decoded = decode_membership_payload(&bytes).expect("decode");
        assert_eq!(decoded, payload);
        // membership_genesis_payload_for кодирует тот же payload.
        let built =
            membership_genesis_payload_for("alice", 1_600, &"aa".repeat(32)).expect("built");
        assert_eq!(built, bytes);
    }

    #[test]
    fn membership_vote_payload_roundtrip() {
        let payload = MembershipVotePayload {
            proposal_event_id: "proposal-1".to_owned(),
            approve: true,
        };
        let bytes = encode_membership_vote_payload(&payload).expect("encode");
        let decoded = decode_membership_vote_payload(&bytes).expect("decode");
        assert_eq!(decoded, payload);
    }

    #[test]
    fn join_with_valid_proof_applied_without_votes() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");

        // Join с валидным HMAC-proof применяется автоматически, без голосов.
        let (join, expires_at, token) =
            make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        let state = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.contains(&join.event_id));
        // Idempotent: повторное применение не меняет состояние.
        let again = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply again");
        assert_eq!(state, again);
        assert_eq!(expires_at, 1_000 + INVITE_TTL_SECONDS);
        assert_eq!(token.len(), 64);
    }

    #[test]
    fn join_without_proof_or_votes_is_not_applied() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");

        // Proofless join после genesis НЕ принимается (голоса за join больше
        // не работают): событие остаётся pending даже с голосами.
        let join = make_event(
            &dag,
            "g1",
            DagEventKind::Join,
            "alice",
            "bob",
            2,
            seed_of("alice"),
        );
        cast_vote(&dag, "g1", &join.event_id, "alice", true, 3);
        let state = log
            .apply_pending_internal("g1", Some("secret"), 1_000)
            .expect("apply");
        assert!(!state.members.contains(&"bob".to_owned()));
        assert!(!state.applied_events.contains(&join.event_id));
        assert_eq!(state.members, vec!["alice".to_owned()]);
    }

    #[test]
    fn join_with_invalid_proof_is_not_applied() {
        // Каждый вариант — отдельный лог: неверный пароль, истёкший proof,
        // подменённые поля, чужой автор.
        struct Case {
            name: &'static str,
            password: Option<&'static str>, // None — пароль не передаётся
            now: u64,
            mutate: fn(&mut MembershipPayload),
        }
        let cases = [
            Case {
                name: "wrong password",
                password: Some("wrong"),
                now: 1_000,
                mutate: |_| {},
            },
            Case {
                name: "expired",
                password: Some("secret"),
                now: 1_000 + INVITE_TTL_SECONDS,
                mutate: |_| {},
            },
            Case {
                name: "tampered token",
                password: Some("secret"),
                now: 1_000,
                mutate: |p| p.invite_token = Some("00".repeat(32)),
            },
            Case {
                name: "tampered expires_at",
                password: Some("secret"),
                now: 1_000,
                mutate: |p| p.invite_expires_at = Some(9_999),
            },
            Case {
                name: "other author",
                password: Some("secret"),
                now: 1_000,
                mutate: |_| {},
            },
        ];
        for case in cases {
            let log = open_log();
            let dag = log.dag_store();
            bootstrap_alice(&log, "g1");
            let invite = create_invite("g1", 0, "secret", 1_000);
            let mut payload = MembershipPayload {
                peer_id: "bob".to_owned(),
                genesis: false,
                invite_expires_at: Some(invite.expires_at),
                invite_token: Some(invite.invite_token.clone()),
            };
            (case.mutate)(&mut payload);
            // Чужой автор: событие подписывает alice, но proof — от bob'а.
            let author = if case.name == "other author" {
                "alice"
            } else {
                "bob"
            };
            let event = build_dag_event(DagEventInput {
                group_id: "g1".to_owned(),
                kind: DagEventKind::Join,
                author: author.to_owned(),
                lamport: 2,
                parents: vec![],
                payload: encode_membership_payload(&payload).expect("payload"),
                signing_key: signing_key(seed_of(author)),
                signing_key_pq: pq_seed(seed_of(author)),
            })
            .expect("event");
            dag.insert(&event).expect("insert");
            let state = log
                .apply_pending_internal("g1", case.password, case.now)
                .expect("apply");
            assert!(
                !state.members.contains(&"bob".to_owned()),
                "{}: join applied but must stay pending",
                case.name
            );
            assert!(
                !state.applied_events.contains(&event.event_id),
                "{}: event marked applied but must stay pending",
                case.name
            );
        }
    }

    #[test]
    fn join_without_password_argument_is_not_applied() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        // Без пароля (legacy apply_pending / None) proof не проверяется —
        // join не принимается.
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.members.contains(&"bob".to_owned()));
        // С паролем — принимается.
        let state = log
            .apply_pending_with_password("g1", "secret", 1_000)
            .expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
    }

    #[test]
    fn proof_join_before_genesis_waits_for_genesis() {
        // Join-клиент вставил свой proof-Join первым: при пустом members
        // он остаётся pending, пока не придёт genesis создателя.
        let log = open_log();
        let dag = log.dag_store();
        let (proof_join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 1);
        let pending = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply");
        assert_eq!(pending.members, Vec::<PeerId>::new());
        assert!(!pending.applied_events.contains(&proof_join.event_id));

        // Genesis создателя (membership_genesis_payload_for с proof)
        // применяется.
        let genesis = make_genesis_event_with_proof(&dag, "g1", "alice", "secret", 1_000, 2);
        let after_genesis = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply genesis");
        assert_eq!(after_genesis.members, vec!["alice".to_owned()]);
        assert!(after_genesis.applied_events.contains(&genesis.event_id));
        // Proof-Join ещё pending: в топологическом порядке он обрабатывается
        // до genesis и пропускается при пустом составе; genesis применяется
        // в этом же проходе, но pending-событие revisit'ится только
        // следующим apply.
        assert!(!after_genesis.applied_events.contains(&proof_join.event_id));

        // Следующий apply с паролем применяет proof-Join.
        let applied = log
            .apply_pending_with_password("g1", "secret", 1_002)
            .expect("apply");
        assert!(applied.members.contains(&"bob".to_owned()));
        assert!(applied.applied_events.contains(&proof_join.event_id));
    }

    #[test]
    fn genesis_applies_with_valid_proof() {
        let log = open_log();
        let dag = log.dag_store();
        // Genesis — self-Join с валидным invite-proof: применяется
        // автоматически, без голосов и кворума.
        let genesis = make_genesis_event_with_proof(&dag, "g1", "alice", "secret", 1_000, 1);
        let state = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply");
        assert_eq!(state.members, vec!["alice".to_owned()]);
        assert!(state.applied_events.contains(&genesis.event_id));
        // Идемпотентность.
        let again = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply again");
        assert_eq!(state, again);
    }

    #[test]
    fn genesis_proof_remains_valid_after_original_qr_ttl() {
        // Группа создана давно, исходный QR давно истёк. Новый участник
        // входит по свежему приглашению и должен принять genesis создателя:
        // HMAC genesis остаётся валидным, TTL ограничивает только новые Join.
        let log = open_log();
        let dag = log.dag_store();
        let genesis = make_genesis_event_with_proof(&dag, "g1", "alice", "secret", 1_000, 1);
        let late_now = 1_000 + INVITE_TTL_SECONDS + 100_000;
        let state = log
            .apply_pending_with_password("g1", "secret", late_now)
            .expect("apply old genesis");
        assert_eq!(state.members, vec!["alice".to_owned()]);
        assert!(state.applied_events.contains(&genesis.event_id));
    }

    #[test]
    fn genesis_without_valid_proof_is_not_applied() {
        // Фейковый genesis (посторонний подсунули joiner'у) не принимается:
        // без proof, с неверным паролем, просроченный, чужой автор.
        struct Case {
            name: &'static str,
            password: Option<&'static str>,
            now: u64,
            author: &'static str,
            build_payload: fn() -> MembershipPayload,
        }
        let good_payload = || {
            let invite = create_invite("g1", 0, "secret", 1_000);
            MembershipPayload {
                peer_id: "alice".to_owned(),
                genesis: true,
                invite_expires_at: Some(invite.expires_at),
                invite_token: Some(invite.invite_token.clone()),
            }
        };
        let cases = [
            Case {
                name: "genesis without proof",
                password: Some("secret"),
                now: 1_001,
                author: "alice",
                build_payload: || MembershipPayload {
                    peer_id: "alice".to_owned(),
                    genesis: true,
                    invite_expires_at: None,
                    invite_token: None,
                },
            },
            Case {
                name: "wrong password",
                password: Some("wrong"),
                now: 1_001,
                author: "alice",
                build_payload: good_payload,
            },
            Case {
                name: "tampered token",
                password: Some("secret"),
                now: 1_001,
                author: "alice",
                build_payload: || MembershipPayload {
                    peer_id: "alice".to_owned(),
                    genesis: true,
                    invite_expires_at: Some(1_000 + INVITE_TTL_SECONDS),
                    invite_token: Some("00".repeat(32)),
                },
            },
            Case {
                name: "other author",
                password: Some("secret"),
                now: 1_001,
                author: "bob",
                build_payload: good_payload,
            },
        ];
        for case in cases {
            let log = open_log();
            let dag = log.dag_store();
            let payload = (case.build_payload)();
            let event = build_dag_event(DagEventInput {
                group_id: "g1".to_owned(),
                kind: DagEventKind::Join,
                author: case.author.to_owned(),
                lamport: 1,
                parents: vec![],
                payload: encode_membership_payload(&payload).expect("payload"),
                signing_key: signing_key(seed_of(case.author)),
                signing_key_pq: pq_seed(seed_of(case.author)),
            })
            .expect("event");
            dag.insert(&event).expect("insert");
            let state = log
                .apply_pending_internal("g1", case.password, case.now)
                .expect("apply");
            assert!(
                state.members.is_empty(),
                "{}: fake genesis applied but must stay pending",
                case.name
            );
            assert!(
                !state.applied_events.contains(&event.event_id),
                "{}: event marked applied but must stay pending",
                case.name
            );
        }
    }

    #[test]
    fn leave_self_applied_without_votes() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        let joined = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply join");
        assert!(joined.members.contains(&"bob".to_owned()));

        // Leave автором-себя применяется сразу, без голосов.
        let leave = make_event(
            &dag,
            "g1",
            DagEventKind::Leave,
            "bob",
            "bob",
            3,
            seed_of("bob"),
        );
        let state = log.apply_pending("g1").expect("apply leave");
        assert!(!state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.contains(&leave.event_id));
        assert!(state.applied_events.contains(&join.event_id));
    }

    #[test]
    fn leave_by_other_author_or_non_member_is_ignored() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        log.apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply join");

        // Leave другим автором (alice про bob) — не применяется.
        let leave_other = make_event(
            &dag,
            "g1",
            DagEventKind::Leave,
            "alice",
            "bob",
            3,
            seed_of("alice"),
        );
        // Leave для не-участника (carol) — не применяется.
        let leave_absent = make_event(
            &dag,
            "g1",
            DagEventKind::Leave,
            "carol",
            "carol",
            4,
            seed_of("carol"),
        );
        let state = log.apply_pending("g1").expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
        assert!(!state.applied_events.contains(&leave_other.event_id));
        assert!(!state.applied_events.contains(&leave_absent.event_id));
        assert_eq!(state.members, vec!["alice".to_owned(), "bob".to_owned()]);
        // Валидный self-leave применяется (sanity: логика не сломана).
        let leave_self = make_event(
            &dag,
            "g1",
            DagEventKind::Leave,
            "bob",
            "bob",
            5,
            seed_of("bob"),
        );
        let state = log.apply_pending("g1").expect("apply self leave");
        assert!(!state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.contains(&leave_self.event_id));
        assert!(state.applied_events.contains(&join.event_id));
    }

    #[test]
    fn remove_requires_majority_of_active_members() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join_bob, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        let (join_carol, _, _) =
            make_join_event_with_proof(&dag, "g1", "carol", "secret", 1_000, 3);
        log.apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply joins");
        assert_eq!(log.state("g1").expect("state").members, {
            let mut v = vec!["alice".to_owned(), "bob".to_owned(), "carol".to_owned()];
            v.sort();
            v
        });

        // Remove bob автором alice: голоса только действующих, кроме объекта
        // (alice, bob, carol → eligible=2, quota=2). Один голос — pending.
        let remove = make_event(
            &dag,
            "g1",
            DagEventKind::Remove,
            "alice",
            "bob",
            4,
            seed_of("alice"),
        );
        cast_vote(&dag, "g1", &remove.event_id, "alice", true, 5);
        let pending = log.apply_pending("g1").expect("apply");
        assert!(pending.members.contains(&"bob".to_owned()));
        assert!(!pending.applied_events.contains(&remove.event_id));

        // Голос постороннего (mallory) и объекта (bob) не помогает.
        cast_vote(&dag, "g1", &remove.event_id, "mallory", true, 6);
        cast_vote(&dag, "g1", &remove.event_id, "bob", true, 7);
        let still_pending = log.apply_pending("g1").expect("apply");
        assert!(still_pending.members.contains(&"bob".to_owned()));

        // Второй голос действующего (carol) — кворум (2/2): remove применяется.
        cast_vote(&dag, "g1", &remove.event_id, "carol", true, 8);
        let applied = log.apply_pending("g1").expect("apply");
        assert!(!applied.members.contains(&"bob".to_owned()));
        assert!(applied.applied_events.contains(&remove.event_id));
        assert!(applied.applied_events.contains(&join_bob.event_id));
        assert!(applied.applied_events.contains(&join_carol.event_id));
    }

    #[test]
    fn remove_by_non_member_author_is_pending() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join_bob, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        log.apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply join");

        // Remove автором-посторонним (mallory — не участник): кворум не
        // собирается, даже с голосами alice и bob.
        let remove = make_event(
            &dag,
            "g1",
            DagEventKind::Remove,
            "mallory",
            "bob",
            3,
            seed_of("mallory"),
        );
        cast_vote(&dag, "g1", &remove.event_id, "alice", true, 4);
        cast_vote(&dag, "g1", &remove.event_id, "bob", true, 5);
        let state = log.apply_pending("g1").expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
        assert!(!state.applied_events.contains(&remove.event_id));
        assert!(state.applied_events.contains(&join_bob.event_id));
    }

    #[test]
    fn applied_event_is_idempotent() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);

        let first = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply");
        let second = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply");
        // Повторное применение не меняет состав.
        assert!(first.members.contains(&"bob".to_owned()));
        assert!(first.applied_events.contains(&join.event_id));
        assert_eq!(first.members, second.members);
        assert_eq!(first.applied_events, second.applied_events);
    }

    #[test]
    fn first_vote_of_voter_is_final() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join_bob, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        let (join_carol, _, _) =
            make_join_event_with_proof(&dag, "g1", "carol", "secret", 1_000, 3);
        log.apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply joins");

        // Remove alice: alice не может голосовать за себя (объект); голоса
        // bob и carol решают. alice сначала голосует «за» (её голос не
        // учитывается как объект), затем «против» — первый голос автора
        // по топологическому порядку всё равно окончательный, но для
        // объекта он не считается.
        let remove = make_event(
            &dag,
            "g1",
            DagEventKind::Remove,
            "bob",
            "alice",
            4,
            seed_of("bob"),
        );
        cast_vote(&dag, "g1", &remove.event_id, "alice", true, 5);
        cast_vote(&dag, "g1", &remove.event_id, "alice", false, 6);
        cast_vote(&dag, "g1", &remove.event_id, "bob", true, 7);
        cast_vote(&dag, "g1", &remove.event_id, "carol", true, 8);
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.members.contains(&"alice".to_owned()));
        assert!(state.applied_events.contains(&remove.event_id));
        assert!(state.applied_events.contains(&join_bob.event_id));
        assert!(state.applied_events.contains(&join_carol.event_id));
    }

    #[test]
    fn invalid_vote_payload_ignored() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join_bob, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        let (join_carol, _, _) =
            make_join_event_with_proof(&dag, "g1", "carol", "secret", 1_000, 3);
        log.apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply joins");

        // Vote с мусорным payload не считается голосом. alice — автор
        // Remove (действующий участник) и голосует «за» невалидным
        // payload; carol ещё не голосовал → approve=0 < quota=2 —
        // remove не применяется.
        let remove = make_event(
            &dag,
            "g1",
            DagEventKind::Remove,
            "alice",
            "bob",
            4,
            seed_of("alice"),
        );
        let bad_vote = build_dag_event(DagEventInput {
            group_id: "g1".to_owned(),
            kind: DagEventKind::Vote,
            author: "alice".to_owned(),
            lamport: 5,
            parents: vec![],
            payload: vec![1, 2, 3],
            signing_key: signing_key(seed_of("alice")),
            signing_key_pq: pq_seed(seed_of("alice")),
        })
        .expect("bad vote");
        dag.insert(&bad_vote).expect("insert bad vote");

        let state = log.apply_pending("g1").expect("apply");
        assert!(state.members.contains(&"bob".to_owned()));
        assert!(!state.applied_events.contains(&remove.event_id));

        // Мусорный payload не стал голосом alice. Теперь валидные голоса
        // alice и carol (два действующих, кроме объекта) дают кворум 2/2.
        cast_vote(&dag, "g1", &remove.event_id, "alice", true, 6);
        cast_vote(&dag, "g1", &remove.event_id, "carol", true, 7);
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.contains(&remove.event_id));
        assert!(state.applied_events.contains(&join_bob.event_id));
        assert!(state.applied_events.contains(&join_carol.event_id));
    }

    #[test]
    fn non_membership_kind_ignored() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");

        // Rotate — не membership-событие, должно игнорироваться даже с
        // явными голосами.
        let rotate = make_event(
            &dag,
            "g1",
            DagEventKind::Rotate,
            "alice",
            "x",
            2,
            seed_of("alice"),
        );
        cast_vote(&dag, "g1", &rotate.event_id, "alice", true, 3);
        let state = log.apply_pending("g1").expect("apply");
        assert!(!state.applied_events.contains(&rotate.event_id));
    }

    #[test]
    fn state_after_reload_uses_causal_order() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        log.apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply join");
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
                signing_key: signing_key(seed_of("bob")),
                signing_key_pq: pq_seed(seed_of("bob")),
            })
            .expect("candidate");
            if candidate.event_id < join.event_id {
                leave = Some(candidate);
                break;
            }
        }
        let leave = leave.expect("leave id before join id");
        dag.insert(&leave).expect("insert leave");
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
        let (join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        // Bob ещё не принят (join с proof ждёт применения), но его Leave
        // ссылается на pending Join. Применять Leave до Join нельзя:
        // state() позже воспроизведёт J→L и получит другой состав.
        let leave = build_dag_event(DagEventInput {
            group_id: "g1".to_owned(),
            kind: DagEventKind::Leave,
            author: "bob".to_owned(),
            lamport: 3,
            parents: vec![join.event_id.clone()],
            payload: membership_payload_for("bob").expect("payload"),
            signing_key: signing_key(seed_of("bob")),
            signing_key_pq: pq_seed(seed_of("bob")),
        })
        .expect("leave");
        dag.insert(&leave).expect("insert leave");
        let blocked = log.apply_pending("g1").expect("apply blocked");
        assert_eq!(blocked.members, vec!["alice".to_owned()]);
        assert!(!blocked.applied_events.contains(&leave.event_id));
        assert_eq!(log.state("g1").expect("state"), blocked);

        // Join с паролем — теперь применяются оба события в причинном
        // порядке: J добавляет bob, его self-L удаляет.
        let applied = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("apply both");
        assert_eq!(applied.members, vec!["alice".to_owned()]);
        assert!(applied.applied_events.contains(&join.event_id));
        assert!(applied.applied_events.contains(&leave.event_id));
        assert_eq!(log.state("g1").expect("state"), applied);
    }

    #[test]
    fn banned_device_needs_new_join_after_exclusion_expires() {
        let log = open_log();
        let dag = log.dag_store();
        bootstrap_alice(&log, "g1");
        let (_join, _, _) = make_join_event_with_proof(&dag, "g1", "bob", "secret", 1_000, 2);
        let with_bob = log
            .apply_pending_with_password("g1", "secret", 1_001)
            .expect("bob joins");
        assert!(with_bob.members.contains(&"bob".to_owned()));
        log.exclude_banned("g1", "bob", 5_000).expect("exclude");
        assert_eq!(
            log.state("g1").expect("banned state").members,
            vec!["alice".to_owned()]
        );
        log.clear_expired_exclusions(5_000).expect("expire");
        // Истёкший бан не восстанавливает старый JOIN.
        assert_eq!(
            log.state("g1").expect("expired state").members,
            vec!["alice".to_owned()]
        );
        let (rejoin, _, _) =
            make_join_event_with_proof(&dag, "g1", "bob", "secret", 5_000, 3);
        let state = log
            .apply_pending_with_password("g1", "secret", 5_001)
            .expect("rejoin after expiry");
        assert!(state.members.contains(&"bob".to_owned()));
        assert!(state.applied_events.contains(&rejoin.event_id));
    }
}
