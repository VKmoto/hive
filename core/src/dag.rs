//! Append-only DAG membership-событий группы (этап 16, spec §23.7/§23.9).
//!
//! DAG — направленный ациклический граф событий группы: каждое событие
//! (membership, ротация, модерация — в дальнейшем) ссылается на множество
//! известных ему событий-предков (`parents`), подписано двойной подписью
//! автора (Ed25519 + ML-DSA) и хешируется в `event_id`. Это фундамент для
//! конкурентных ротаций (churn-rotation, SECURITY_DEBT SD-3) и модерации
//! (этап 26): два конкурентных события упорядочиваются детерминированно,
//! split-brain невозможен.
//!
//! ## Модель данных
//!
//! - [`DagEvent`] — неизменяемое событие: `(group_id, kind, author,
//!   lamport, parents, payload, sig_ed25519, sig_mldsa)`.
//! - `event_id` = SHA-256(`префикс-домен || canonical-JSON-хеша-тела`).
//!   Идемпотентность: повторная вставка того же события — no-op.
//! - [`DagStore`] — SQLite-хранилище: события + рёбра (`dag_events`,
//!   `dag_edges`), переживает рестарт.
//!
//! ## Слияние и анти-entropy (этап 16)
//!
//! - [`DagStore::merge_events`] — вставка набора чужих событий с проверкой
//!   подписей и предков; детерминированное слияние по `(lamport, event_id)`.
//! - [`DagManifest`] — манифест «чем я владею» (список event_id) для
//!   анти-entropy: получатель сравнивает манифесты и досылает пропуски
//!   ([`DagStore::events_by_ids`]).
//!
//! ## Ограничение этапа 16
//!
//! Membership-лог (join/leave/remove + Sender Keys, spec §23.10) — этап 17,
//! он строится поверх этого DAG. Этап 16 даёт инфраструктуру: подписанные
//! события, детерминированное слияние, анти-entropy-сходимость.

use std::sync::{Arc, Mutex};

use ed25519_dalek::{Signer, SigningKey};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::post_quantum::{ml_dsa_sign, ml_dsa_verify};
use crate::types::{GroupId, PeerId};

/// Префикс-домен хеширования события (domain separation): отделяет
/// material хеширования event_id от других подписываемых/хешируемых структур.
const EVENT_ID_PREFIX: &[u8] = b"roy-dag-event-v1";

/// Kind события DAG. Расширяется в этапах 17/25/26 (membership-лог,
/// модерация) — wire-стабильность через явный `as u8`-маппинг.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum DagEventKind {
    /// Вход участника в группу (этап 17 — membership-лог).
    Join,
    /// Выход участника (этап 17).
    Leave,
    /// Удаление участника (этап 17/26 — модерация).
    Remove,
    /// Ротация ключа группы (churn-rotation, SD-3).
    Rotate,
    /// Ротация по расписанию (GRM, этап 25).
    Schedule,
    /// Голос за/против membership-предложения (этап 17): автор события —
    /// голосующий; payload — [`crate::membership::MembershipVotePayload`].
    Vote,
    /// Запрос модерационной меры (§25): payload ModerationRequestPayload.
    ModerationRequest,
    /// Голос за/против модерационной меры: ModerationVotePayload.
    ModerationVote,
    /// Применённый мьют до абсолютного времени: ModerationMutePayload.
    Mute,
    /// Снятие мьюта: ModerationUnmutePayload.
    Unmute,
    /// Временный бан (удаление) до until: ModerationBanPayload.
    Ban,
}

impl DagEventKind {
    /// Стабильный числовой код (wire-стабильность: не зависит от порядка
    /// объявления enum).
    pub fn as_u8(&self) -> u8 {
        match self {
            Self::Join => 0,
            Self::Leave => 1,
            Self::Remove => 2,
            Self::Rotate => 3,
            Self::Schedule => 4,
            Self::Vote => 5,
            Self::ModerationRequest => 6,
            Self::ModerationVote => 7,
            Self::Mute => 8,
            Self::Unmute => 9,
            Self::Ban => 10,
        }
    }

    /// Обратное преобразование; `None` при неизвестном коде.
    pub fn from_u8(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Join),
            1 => Some(Self::Leave),
            2 => Some(Self::Remove),
            3 => Some(Self::Rotate),
            4 => Some(Self::Schedule),
            5 => Some(Self::Vote),
            6 => Some(Self::ModerationRequest),
            7 => Some(Self::ModerationVote),
            8 => Some(Self::Mute),
            9 => Some(Self::Unmute),
            10 => Some(Self::Ban),
            _ => None,
        }
    }
}

/// Событие DAG: неизменяемая запись, подписанная автором.
///
/// `parents` — event_id событий-предков (казуальность). `lamport` — логичес
/// часы Лампорта для детерминированного упорядочивания конкурентных
/// событий. `payload` — произвольные байты события (для membership:
/// peer_id и т.п.; формат определяет этап 17).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct DagEvent {
    pub event_id: String,
    pub group_id: GroupId,
    pub kind: DagEventKind,
    pub author: PeerId,
    pub lamport: u64,
    pub parents: Vec<String>,
    pub payload: Vec<u8>,
    pub sig_ed25519: Vec<u8>,
    pub sig_mldsa: Vec<u8>,
}

/// Входные данные для построения [`DagEvent`] (Record вместо длинного
/// списка аргументов — clippy `too_many_arguments`).
#[derive(Debug, Clone, uniffi::Record)]
pub struct DagEventInput {
    pub group_id: GroupId,
    pub kind: DagEventKind,
    pub author: PeerId,
    pub lamport: u64,
    pub parents: Vec<String>,
    pub payload: Vec<u8>,
    /// Приватный ключ Ed25519 автора (32 байта).
    pub signing_key: Vec<u8>,
    /// Приватный seed ML-DSA автора (32 байта).
    pub signing_key_pq: Vec<u8>,
}

/// Манифест владения для анти-entropy (spec §23.7): список event_id,
/// которыми владеет отправитель. Получатель сравнивает манифесты и
/// досылает пропуски ([`DagStore::events_by_ids`]).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DagManifest {
    pub group_id: GroupId,
    pub event_ids: Vec<String>,
}

/// Ошибка DAG. Реализует `std::error::Error` и `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum DagError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
    /// Ошибка сериализации/десериализации JSON.
    Serialize(String),
    /// Событие не прошло проверку подписи (fail-closed).
    InvalidSignature(String),
    /// Предок события неизвестен (не удалось проверить казуальность).
    MissingParent(String),
    /// Событие не соответствует формату (невалидный JSON/payload).
    InvalidEvent(String),
    /// Ошибка криптографии (подпись/хеширование).
    Crypto(String),
}

impl std::fmt::Display for DagError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DagError::Database(msg) => write!(f, "dag store error: {msg}"),
            DagError::Serialize(msg) => write!(f, "dag serialize error: {msg}"),
            DagError::InvalidSignature(msg) => write!(f, "invalid event signature: {msg}"),
            DagError::MissingParent(id) => write!(f, "missing parent event: {id}"),
            DagError::InvalidEvent(msg) => write!(f, "invalid event: {msg}"),
            DagError::Crypto(msg) => write!(f, "crypto error: {msg}"),
        }
    }
}

impl std::error::Error for DagError {}

impl From<rusqlite::Error> for DagError {
    fn from(e: rusqlite::Error) -> Self {
        DagError::Database(e.to_string())
    }
}

impl From<serde_json::Error> for DagError {
    fn from(e: serde_json::Error) -> Self {
        DagError::Serialize(e.to_string())
    }
}

/// Хеш-тело события для хеширования event_id: canonical-JSON без подписей.
/// Подписи не входят в хеш (они покрывают это тело отдельно).
fn canonical_body_json(event: &DagEvent) -> Result<Vec<u8>, DagError> {
    serde_json::to_vec(&serde_json::json!({
        "group_id": event.group_id,
        "kind": event.kind.as_u8(),
        "author": event.author,
        "lamport": event.lamport,
        "parents": event.parents,
        "payload": event.payload,
    }))
    .map_err(|e| DagError::Serialize(e.to_string()))
}

/// material для подписи: префикс домена + canonical-JSON тела.
/// Подписи покрывают все поля события (кроме самих подписей).
fn signing_material(event: &DagEvent) -> Result<Vec<u8>, DagError> {
    let body = canonical_body_json(event)?;
    let mut material = Vec::with_capacity(EVENT_ID_PREFIX.len() + body.len());
    material.extend_from_slice(EVENT_ID_PREFIX);
    material.extend_from_slice(&body);
    Ok(material)
}

/// Вычисляет `event_id` события: SHA-256(`префикс || canonical-JSON-тела`).
/// Детерминирован: одинаковое тело → одинаковый id (идемпотентность).
#[uniffi::export]
pub fn event_id(event: &DagEvent) -> Result<String, DagError> {
    let body = canonical_body_json(event)?;
    let mut hasher = Sha256::new();
    hasher.update(EVENT_ID_PREFIX);
    hasher.update(&body);
    Ok(hex_encode(&hasher.finalize()))
}

/// Создаёт [`DagEvent`] из входных данных: вычисляет `event_id`, ставит
/// двойную подпись (Ed25519 + ML-DSA) автора по материалу подписи.
///
/// # Errors
///
/// [`DagError::Crypto`] — подписные ключи невалидной длины или ошибка
/// ML-DSA подписи. [`DagError::Serialize`] — ошибка сериализации тела.
#[uniffi::export]
pub fn build_dag_event(input: DagEventInput) -> Result<DagEvent, DagError> {
    let mut event = DagEvent {
        event_id: String::new(),
        group_id: input.group_id,
        kind: input.kind,
        author: input.author,
        lamport: input.lamport,
        parents: input.parents,
        payload: input.payload,
        sig_ed25519: Vec::new(),
        sig_mldsa: Vec::new(),
    };
    event.event_id = event_id(&event)?;
    let material = signing_material(&event)?;
    let sk = SigningKey::from_bytes(
        input
            .signing_key
            .as_slice()
            .try_into()
            .map_err(|_| DagError::Crypto("ed25519 signing key must be 32 bytes".into()))?,
    );
    event.sig_ed25519 = sk.sign(&material).to_bytes().to_vec();
    event.sig_mldsa = ml_dsa_sign(&input.signing_key_pq, &material)
        .map_err(|e| DagError::Crypto(e.to_string()))?;
    Ok(event)
}

/// Проверяет подписи события по публичным ключам автора. Возвращает `true`,
/// если обе подписи (Ed25519 + ML-DSA) корректны.
///
/// material = префикс домена + canonical-JSON тела (без подписей).
#[uniffi::export]
pub fn verify_dag_event(
    event: &DagEvent,
    author_ed25519_public: &[u8],
    author_mldsa_public: &[u8],
) -> bool {
    let Ok(material) = signing_material(event) else {
        return false;
    };
    // event_id должен совпадать с вычисленным из тела (иначе подмена).
    let Ok(id) = event_id(event) else {
        return false;
    };
    if id != event.event_id {
        return false;
    }
    let Ok(vk) = ed25519_dalek::VerifyingKey::try_from(author_ed25519_public) else {
        return false;
    };
    let Ok(sig) = ed25519_dalek::Signature::try_from(event.sig_ed25519.as_slice()) else {
        return false;
    };
    if vk.verify_strict(&material, &sig).is_err() {
        return false;
    }
    ml_dsa_verify(author_mldsa_public, &material, &event.sig_mldsa).unwrap_or(false)
}

/// Кодирует байты в нижний hex (без внешней зависимости).
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Возвращает event_id, которых есть в `remote`-манифесте, но нет в
/// `local`-манифесте (анти-entropy, spec §23.7: «дослать пропуски»).
///
/// Чистая функция: если group_id манифестов не совпадают — пустой результат
/// (сравнивать разные группы бессмысленно).
#[uniffi::export]
pub fn missing_events(local: &DagManifest, remote: &DagManifest) -> Vec<String> {
    use std::collections::HashSet;
    if local.group_id != remote.group_id {
        return Vec::new();
    }
    let local_set: HashSet<&str> = local.event_ids.iter().map(String::as_str).collect();
    remote
        .event_ids
        .iter()
        .filter(|id| !local_set.contains(id.as_str()))
        .cloned()
        .collect()
}

/// Топологическая сортировка событий (Кан-алгоритм) с детерминированным
/// разрешением: на каждом шаге выбирается событие с минимальным
/// `(lamport, event_id)` среди событий с нулевой входящей степенью.
///
/// Возвращает `None`, если граф содержит цикл (остаток — события, которые
/// не удалось уложить; повреждённые данные → fail-closed).
fn topo_sort(events: &[DagEvent]) -> Option<Vec<DagEvent>> {
    use std::collections::{HashMap, HashSet, VecDeque};

    let by_id: HashMap<&str, &DagEvent> = events.iter().map(|e| (e.event_id.as_str(), e)).collect();

    // Счётчик входящих рёбер (сколько предков ещё не уложено).
    let mut indegree: HashMap<&str, usize> = HashMap::new();
    // Дочерние рёбра: parent → list of children.
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();

    for e in events {
        let id = e.event_id.as_str();
        let mut deg = 0usize;
        for p in &e.parents {
            // Предок, которого нет в наборе (например, ещё не синхронизирован),
            // не учитывается в степени — он придёт позже (анти-entropy).
            if by_id.contains_key(p.as_str()) {
                indegree.entry(id).or_insert(0);
                *indegree.get_mut(id).unwrap() += 1;
                children.entry(p.as_str()).or_default().push(id);
                deg += 1;
            }
        }
        indegree.insert(id, deg);
    }

    // Очередь кандидатов: (lamport, event_id) — детерминированный порядок.
    let mut queue: VecDeque<(&str, u64)> = VecDeque::new();
    for e in events {
        if indegree.get(e.event_id.as_str()).copied().unwrap_or(0) == 0 {
            queue.push_back((e.event_id.as_str(), e.lamport));
        }
    }
    // Сортировка очереди по (lamport, event_id) — детерминизм.
    queue
        .make_contiguous()
        .sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));

    let mut out: Vec<DagEvent> = Vec::with_capacity(events.len());
    let mut placed: HashSet<&str> = HashSet::new();

    while let Some((id, _)) = queue.pop_front() {
        if placed.contains(id) {
            continue;
        }
        let event = by_id.get(id).copied()?;
        out.push(event.clone());
        placed.insert(id);
        // Уменьшаем степень детей; добавляем в очередь при достижении 0.
        if let Some(kids) = children.get(id) {
            for &kid in kids {
                if let Some(deg) = indegree.get_mut(kid) {
                    if *deg > 0 {
                        *deg -= 1;
                    }
                    if *deg == 0 {
                        let kl = by_id.get(kid).map(|e| e.lamport).unwrap_or(0);
                        // Вставляем с сохранением порядка (lamport, event_id).
                        let pos = queue
                            .iter()
                            .position(|&(queued_id, l2)| (kl, kid) < (l2, queued_id))
                            .unwrap_or(queue.len());
                        queue.insert(pos, (kid, kl));
                    }
                }
            }
        }
    }

    if out.len() == events.len() {
        Some(out)
    } else {
        // Цикл или недостижимые события — повреждённые данные.
        None
    }
}

/// Хранилище DAG в SQLite (спецификация §23.7/§23.9, этап 16).
///
/// Хранит события (`dag_events`) и рёбра (`dag_edges`); переживает
/// рестарт. Под `Mutex<Connection>` (паттерн [`crate::storage::Storage`]).
///
/// Вставка идемпотентна (`INSERT OR IGNORE` по `event_id`); дедупликация
/// и детерминированное слияние по `(lamport, event_id)` обеспечивают
/// сходимость при конкурентной вставке и анти-entropy-синхронизации.
#[derive(Debug, uniffi::Object)]
pub struct DagStore {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl DagStore {
    /// Открывает (или создаёт) хранилище DAG по пути к файлу SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, DagError> {
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Вставляет событие (идемпотентно: повторная вставка того же event_id
    /// — no-op). Возвращает `true`, если событие новое, `false` — дубликат.
    /// Проверка подписей и предков — ответственность вызывающего
    /// (клиент передаёт проверенные события; [`DagStore::merge_events`]
    /// для чужих событий принимает ключи автора и проверяет сам).
    pub fn insert(&self, event: &DagEvent) -> Result<bool, DagError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "INSERT OR IGNORE INTO dag_events (
                event_id, group_id, kind, author, lamport, payload,
                sig_ed25519, sig_mldsa
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                event.event_id,
                event.group_id,
                event.kind.as_u8() as i64,
                event.author,
                event.lamport as i64,
                event.payload,
                event.sig_ed25519,
                event.sig_mldsa,
            ],
        )?;
        if changed > 0 {
            for (position, parent) in event.parents.iter().enumerate() {
                conn.execute(
                    "INSERT OR IGNORE INTO dag_edges (child_id, parent_id, position)
                     VALUES (?1, ?2, ?3)",
                    params![event.event_id, parent, position as i64],
                )?;
            }
        }
        Ok(changed > 0)
    }

    /// Возвращает событие по event_id.
    pub fn get(&self, event_id: &str) -> Result<Option<DagEvent>, DagError> {
        let conn = self.lock()?;
        get_event(&conn, event_id)
    }

    /// Возвращает все события группы (для манифеста и слияния).
    pub fn events_for_group(&self, group_id: &str) -> Result<Vec<DagEvent>, DagError> {
        let conn = self.lock()?;
        list_events(&conn, Some(group_id))
    }

    /// Возвращает манифест владения (список event_id группы) для
    /// анти-entropy-синхронизации (spec §23.7).
    pub fn manifest(&self, group_id: &str) -> Result<DagManifest, DagError> {
        let events = self.events_for_group(group_id)?;
        Ok(DagManifest {
            group_id: group_id.to_owned(),
            event_ids: events.iter().map(|e| e.event_id.clone()).collect(),
        })
    }

    /// Возвращает события по списку event_id (досылка пропусков при
    /// анти-entropy). Пропущенные (неизвестные локально) id игнорируются.
    pub fn events_by_ids(&self, event_ids: &[String]) -> Result<Vec<DagEvent>, DagError> {
        let conn = self.lock()?;
        let mut out = Vec::new();
        for id in event_ids {
            if let Some(ev) = get_event(&conn, id)? {
                out.push(ev);
            }
        }
        Ok(out)
    }

    /// Количество событий группы.
    pub fn count(&self, group_id: &str) -> Result<u64, DagError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM dag_events WHERE group_id = ?1",
            params![group_id],
            |row| row.get(0),
        )?;
        Ok(count as u64)
    }

    /// Топологический порядок событий группы (spec §23.9): события
    /// выводятся так, что каждый предок стоит раньше потомка. Разрешение
    /// конфликтов — детерминированное: по `(lamport, event_id)`.
    ///
    /// Возвращает `None`, если в графе есть цикл (повреждённые данные —
    /// fail-closed, событие не применяется).
    pub fn topological_order(&self, group_id: &str) -> Result<Option<Vec<DagEvent>>, DagError> {
        let events = self.events_for_group(group_id)?;
        Ok(topo_sort(&events))
    }

    /// Слияние чужих событий (анти-entropy, spec §23.7): проверяет подписи
    /// по ключам автора, вставляет только валидные события (идемпотентно).
    /// Возвращает число добавленных событий.
    pub fn merge_events(
        &self,
        events: &[DagEvent],
        author_ed25519_public: &[u8],
        author_mldsa_public: &[u8],
    ) -> Result<u64, DagError> {
        let mut added = 0_u64;
        for event in events {
            if !verify_dag_event(event, author_ed25519_public, author_mldsa_public) {
                continue;
            }
            if self.insert(event)? {
                added += 1;
            }
        }
        Ok(added)
    }
}

impl DagStore {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, DagError> {
        self.conn
            .lock()
            .map_err(|_| DagError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища (события + рёбра).
    fn init_schema(&self) -> Result<(), DagError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS dag_events (
                event_id TEXT PRIMARY KEY,
                group_id TEXT NOT NULL,
                kind INTEGER NOT NULL,
                author TEXT NOT NULL,
                lamport INTEGER NOT NULL,
                payload BLOB NOT NULL,
                sig_ed25519 BLOB NOT NULL,
                sig_mldsa BLOB NOT NULL
             )",
            [],
        )?;
        conn.execute(
            "CREATE INDEX IF NOT EXISTS idx_dag_events_group
             ON dag_events (group_id)",
            [],
        )?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS dag_edges (
                child_id TEXT NOT NULL,
                parent_id TEXT NOT NULL,
                position INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (child_id, parent_id)
             )",
            [],
        )?;
        // Миграция БД этапа 16: в старых таблицах не было порядка родителей.
        // Без него подпись события (она покрывает порядок parents) может не
        // сойтись после чтения из БД. Старые строки получают position=0.
        let mut has_position = false;
        {
            let mut stmt = conn.prepare("PRAGMA table_info(dag_edges)")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for row in rows {
                if row? == "position" {
                    has_position = true;
                    break;
                }
            }
        }
        if !has_position {
            conn.execute(
                "ALTER TABLE dag_edges
                 ADD COLUMN position INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        Ok(())
    }
}

/// Читает событие из БД по event_id.
fn get_event(conn: &Connection, event_id: &str) -> Result<Option<DagEvent>, DagError> {
    let mut stmt = conn.prepare(
        "SELECT event_id, group_id, kind, author, lamport, payload,
                sig_ed25519, sig_mldsa
         FROM dag_events WHERE event_id = ?1",
    )?;
    let mut rows = stmt.query(params![event_id])?;
    let Some(event) = rows.next()? else {
        return Ok(None);
    };
    let mut ev = read_event(event)?;
    ev.parents = read_parents(conn, &ev.event_id)?;
    Ok(Some(ev))
}

/// Читает родителей события в исходном порядке (он входит в event_id и
/// подпись, поэтому сортировать parents при чтении нельзя).
fn read_parents(conn: &Connection, event_id: &str) -> Result<Vec<String>, DagError> {
    let mut stmt = conn.prepare(
        "SELECT parent_id FROM dag_edges WHERE child_id = ?1
         ORDER BY position ASC, rowid ASC",
    )?;
    let rows = stmt.query_map(params![event_id], |row| row.get::<_, String>(0))?;
    let mut parents = Vec::new();
    for row in rows {
        parents.push(row?);
    }
    Ok(parents)
}

/// Читает событие из строки запроса (без рёбер).
fn read_event(row: &rusqlite::Row<'_>) -> Result<DagEvent, rusqlite::Error> {
    // rusqlite: нет FromSql для u8 — читаем i64 и конвертируем.
    let kind_code: i64 = row.get(2)?;
    let kind = u8::try_from(kind_code)
        .ok()
        .and_then(DagEventKind::from_u8)
        .ok_or(rusqlite::Error::FromSqlConversionFailure(
            2,
            rusqlite::types::Type::Integer,
            Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "unknown event kind",
            )),
        ))?;
    Ok(DagEvent {
        event_id: row.get(0)?,
        group_id: row.get(1)?,
        kind,
        author: row.get(3)?,
        lamport: row.get::<_, i64>(4)? as u64,
        payload: row.get(5)?,
        sig_ed25519: row.get(6)?,
        sig_mldsa: row.get(7)?,
        parents: Vec::new(),
    })
}

/// Читает список событий (опционально по группе) из БД.
fn list_events(conn: &Connection, group_id: Option<&str>) -> Result<Vec<DagEvent>, DagError> {
    // Детерминированный порядок слияния: (lamport, event_id).
    // Каждый stmt живёт в своём блоке; результаты собираются сразу.
    let mut out = Vec::new();
    match group_id {
        Some(g) => {
            let mut stmt = conn.prepare(
                "SELECT event_id, group_id, kind, author, lamport, payload,
                        sig_ed25519, sig_mldsa
                 FROM dag_events WHERE group_id = ?1
                 ORDER BY lamport ASC, event_id ASC",
            )?;
            let rows = stmt.query_map(params![g], read_event)?;
            for row in rows {
                out.push(row?);
            }
        }
        None => {
            let mut stmt = conn.prepare(
                "SELECT event_id, group_id, kind, author, lamport, payload,
                        sig_ed25519, sig_mldsa
                 FROM dag_events ORDER BY lamport ASC, event_id ASC",
            )?;
            let rows = stmt.query_map([], read_event)?;
            for row in rows {
                out.push(row?);
            }
        }
    }
    // list_events читает только строки dag_events; родителей нужно добрать
    // из dag_edges, иначе topological_order теряет все причинные связи.
    for event in &mut out {
        event.parents = read_parents(conn, &event.event_id)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::generate_identity_keypair;

    fn store() -> Arc<DagStore> {
        DagStore::open(":memory:").expect("open in-memory dag store")
    }

    fn input(
        kp: &crate::identity::IdentityKeyPair,
        group: &str,
        kind: DagEventKind,
        lamport: u64,
        parents: Vec<String>,
    ) -> DagEventInput {
        DagEventInput {
            group_id: group.into(),
            kind,
            author: "alice".into(),
            lamport,
            parents,
            payload: vec![1, 2, 3],
            signing_key: kp.secret_signing_key.clone(),
            signing_key_pq: kp.secret_signing_key_pq.clone(),
        }
    }

    #[test]
    fn build_and_verify_roundtrip() {
        let kp = generate_identity_keypair().expect("keypair");
        let event =
            build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        assert!(!event.event_id.is_empty());
        assert!(verify_dag_event(
            &event,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        ));
    }

    #[test]
    fn wrong_key_fails_verification() {
        let kp = generate_identity_keypair().expect("keypair");
        let other = generate_identity_keypair().expect("other");
        let event =
            build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        assert!(!verify_dag_event(
            &event,
            &other.public_signing_key,
            &kp.public_signing_key_pq
        ));
        assert!(!verify_dag_event(
            &event,
            &kp.public_signing_key,
            &other.public_signing_key_pq
        ));
    }

    #[test]
    fn vote_kind_has_stable_appended_code() {
        assert_eq!(DagEventKind::Vote.as_u8(), 5);
        assert_eq!(DagEventKind::from_u8(5), Some(DagEventKind::Vote));
        // Старые коды не сдвинулись при добавлении варианта в конец.
        assert_eq!(DagEventKind::Join.as_u8(), 0);
        assert_eq!(DagEventKind::Schedule.as_u8(), 4);
    }

    #[test]
    fn insert_is_idempotent() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let event =
            build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        assert!(store.insert(&event).expect("insert"));
        assert!(!store.insert(&event).expect("insert dup"));
        assert_eq!(store.count("g1").expect("count"), 1);
    }

    #[test]
    fn get_and_list_roundtrip() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let e1 = build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        let e2 = build_dag_event(input(&kp, "g1", DagEventKind::Leave, 2, vec![])).expect("build");
        store.insert(&e1).expect("insert e1");
        store.insert(&e2).expect("insert e2");

        let got = store.get(&e1.event_id).expect("get").expect("found");
        assert_eq!(got.event_id, e1.event_id);
        assert_eq!(got.kind, DagEventKind::Join);

        let list = store.events_for_group("g1").expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].lamport, 1);
        assert_eq!(list[1].lamport, 2);
    }

    #[test]
    fn manifest_returns_event_ids() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let e1 = build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        let e2 = build_dag_event(input(&kp, "g1", DagEventKind::Rotate, 2, vec![])).expect("build");
        store.insert(&e1).expect("insert e1");
        store.insert(&e2).expect("insert e2");

        let manifest = store.manifest("g1").expect("manifest");
        assert_eq!(manifest.group_id, "g1");
        assert_eq!(manifest.event_ids.len(), 2);
    }

    #[test]
    fn merge_events_validates_signatures() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let other = generate_identity_keypair().expect("other");
        let e1 = build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        let e2 =
            build_dag_event(input(&other, "g1", DagEventKind::Leave, 2, vec![])).expect("build");

        // Вставляем с правильными ключами автора — оба валидны.
        let added = store
            .merge_events(
                &[e1.clone(), e2.clone()],
                &kp.public_signing_key,
                &kp.public_signing_key_pq,
            )
            .expect("merge");
        // e1 валиден (ключ alice), e2 нет (подписан other, но проверяем
        // по ключу alice).
        assert_eq!(added, 1);

        // Вставляем e2 с правильными ключами other — добавляется.
        let added2 = store
            .merge_events(
                &[e2],
                &other.public_signing_key,
                &other.public_signing_key_pq,
            )
            .expect("merge2");
        assert_eq!(added2, 1);
        assert_eq!(store.count("g1").expect("count"), 2);
    }

    #[test]
    fn parents_are_stored_and_retrieved() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let parent =
            build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build parent");
        let child = build_dag_event(input(
            &kp,
            "g1",
            DagEventKind::Leave,
            2,
            vec![parent.event_id.clone()],
        ))
        .expect("build child");
        store.insert(&parent).expect("insert parent");
        store.insert(&child).expect("insert child");

        let got = store.get(&child.event_id).expect("get").expect("found");
        assert_eq!(got.parents.len(), 1);
        assert_eq!(got.parents[0], parent.event_id);
    }

    #[test]
    fn events_by_ids_returns_known_events() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let e1 = build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("build");
        let e2 = build_dag_event(input(&kp, "g1", DagEventKind::Leave, 2, vec![])).expect("build");
        store.insert(&e1).expect("insert e1");
        store.insert(&e2).expect("insert e2");

        let ids = vec![
            e1.event_id.clone(),
            "unknown-id".into(),
            e2.event_id.clone(),
        ];
        let got = store.events_by_ids(&ids).expect("events_by_ids");
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn topological_order_respects_parents() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let parent = build_dag_event(input(&kp, "g1", DagEventKind::Join, 10, vec![]))
            .expect("build parent");
        let child = build_dag_event(input(
            &kp,
            "g1",
            DagEventKind::Leave,
            1,
            vec![parent.event_id.clone()],
        ))
        .expect("build child");
        store.insert(&parent).expect("insert parent");
        store.insert(&child).expect("insert child");

        let order = store
            .topological_order("g1")
            .expect("topo")
            .expect("acyclic");
        assert_eq!(order.len(), 2);
        // Родитель раньше потомка.
        assert_eq!(order[0].event_id, parent.event_id);
        assert_eq!(order[1].event_id, child.event_id);
    }

    #[test]
    fn listed_events_restore_ordered_parents() {
        let store = store();
        let kp = generate_identity_keypair().expect("keypair");
        let first =
            build_dag_event(input(&kp, "g1", DagEventKind::Join, 1, vec![])).expect("first");
        let second =
            build_dag_event(input(&kp, "g1", DagEventKind::Join, 2, vec![])).expect("second");
        // Намеренно нелексикографический порядок родителей.
        let parents = vec![second.event_id.clone(), first.event_id.clone()];
        let child = build_dag_event(input(&kp, "g1", DagEventKind::Leave, 3, parents.clone()))
            .expect("child");
        store.insert(&first).expect("insert first");
        store.insert(&second).expect("insert second");
        store.insert(&child).expect("insert child");

        let listed = store.events_for_group("g1").expect("list");
        let listed_child = listed
            .iter()
            .find(|event| event.event_id == child.event_id)
            .expect("child in list");
        assert_eq!(listed_child.parents, parents);
        assert!(verify_dag_event(
            listed_child,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        ));
    }

    #[test]
    fn topo_order_uses_event_id_tiebreak_after_unlocking_child() {
        let event = |id: &str, lamport: u64, parents: Vec<String>| DagEvent {
            event_id: id.to_owned(),
            group_id: "g1".to_owned(),
            kind: DagEventKind::Join,
            author: "alice".to_owned(),
            lamport,
            parents,
            payload: Vec::new(),
            sig_ed25519: Vec::new(),
            sig_mldsa: Vec::new(),
        };
        // a и c готовы сразу; после a освобождается b с тем же lamport.
        let events = vec![
            event("b", 1, vec!["a".to_owned()]),
            event("c", 1, Vec::new()),
            event("a", 1, Vec::new()),
        ];
        let order = topo_sort(&events).expect("acyclic");
        let ids: Vec<&str> = order.iter().map(|item| item.event_id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c"]);
    }

    #[test]
    fn missing_events_finds_gaps() {
        let local = DagManifest {
            group_id: "g1".into(),
            event_ids: vec!["a".into(), "c".into()],
        };
        let remote = DagManifest {
            group_id: "g1".into(),
            event_ids: vec!["a".into(), "b".into(), "c".into()],
        };
        let missing = missing_events(&local, &remote);
        assert_eq!(missing, vec!["b".to_string()]);
    }

    #[test]
    fn missing_events_different_group_empty() {
        let local = DagManifest {
            group_id: "g1".into(),
            event_ids: vec!["a".into()],
        };
        let remote = DagManifest {
            group_id: "g2".into(),
            event_ids: vec!["b".into()],
        };
        assert!(missing_events(&local, &remote).is_empty());
    }
}
