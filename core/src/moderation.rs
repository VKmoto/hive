//! Авторитетные правила модерации §25: чистые функции без состояния.

use crate::dag::{DagEvent, DagEventKind};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

pub const MUTE_DURATION_MS: u64 = 60 * 60 * 1000;
pub const MUTE_STACK_CAP_MS: u64 = 24 * 60 * 60 * 1000;
pub const VOTE_MUTE_TIMEOUT_MS: u64 = 30 * 60 * 1000;
pub const VOTE_REMOVE_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;
pub const JUDGE_MUTE_TIMEOUT_MS: u64 = 30 * 60 * 1000;
pub const JUDGE_REMOVE_TIMEOUT_MS: u64 = 60 * 60 * 1000;
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;
pub const MUTE_REQUEST_COOLDOWN_MS: u64 = 30 * 60 * 1000;
pub const FAILED_REQUEST_COOLDOWN_MS: u64 = 60 * 60 * 1000;
pub const REMOVE_TARGET_COOLDOWN_MS: u64 = 7 * DAY_MS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum ModerationAction {
    Mute,
    Remove,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum ModerationMechanism {
    /// Группы 2–4: только добровольный выход.
    None,
    Majority,
    ThreeJudges,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ModerationDecisionRule {
    pub eligible_voters: u32,
    pub approvals_needed: u32,
    pub quorum: u32,
    pub timeout_ms: u64,
    pub fallback_timeout_ms: Option<u64>,
}

#[uniffi::export]
pub fn moderation_mechanism(member_count: u32) -> ModerationMechanism {
    match member_count {
        0..=4 => ModerationMechanism::None,
        5..=7 => ModerationMechanism::Majority,
        _ => ModerationMechanism::ThreeJudges,
    }
}

#[uniffi::export]
pub fn moderation_timeout_ms(
    mechanism: ModerationMechanism,
    action: ModerationAction,
) -> Option<u64> {
    match (mechanism, action) {
        (ModerationMechanism::None, _) => None,
        (ModerationMechanism::Majority, ModerationAction::Mute) => Some(VOTE_MUTE_TIMEOUT_MS),
        (ModerationMechanism::Majority, ModerationAction::Remove) => Some(VOTE_REMOVE_TIMEOUT_MS),
        (ModerationMechanism::ThreeJudges, ModerationAction::Mute) => Some(JUDGE_MUTE_TIMEOUT_MS),
        (ModerationMechanism::ThreeJudges, ModerationAction::Remove) => {
            Some(JUDGE_REMOVE_TIMEOUT_MS)
        }
    }
}

#[uniffi::export]
pub fn moderation_decision_rule(
    member_count: u32,
    action: ModerationAction,
) -> Option<ModerationDecisionRule> {
    let mechanism = moderation_mechanism(member_count);
    let timeout_ms = moderation_timeout_ms(mechanism, action)?;
    if mechanism == ModerationMechanism::ThreeJudges {
        // 5+ участников, двое исключены; три судьи голосуют 2 из 3.
        // Порог определяется голосами судей, а не размером состава.
        return Some(ModerationDecisionRule {
            eligible_voters: 3,
            approvals_needed: 2,
            quorum: 3,
            timeout_ms,
            fallback_timeout_ms: Some(if action == ModerationAction::Mute {
                VOTE_MUTE_TIMEOUT_MS
            } else {
                VOTE_REMOVE_TIMEOUT_MS
            }),
        });
    }
    if member_count < 2 {
        return None;
    }
    let eligible_voters = member_count - 1;
    let approvals_needed = eligible_voters / 2 + 1;
    let quorum = if member_count <= 7 {
        eligible_voters
    } else {
        member_count.div_ceil(2)
    };
    Some(ModerationDecisionRule {
        eligible_voters,
        approvals_needed,
        quorum,
        timeout_ms,
        fallback_timeout_ms: None,
    })
}

/// Один час от максимума(текущий срок, now), но не дальше 24 часов от now.
#[uniffi::export]
pub fn stacked_mute_until(now_ms: u64, current_until_ms: u64) -> u64 {
    let base = now_ms.max(current_until_ms);
    base.saturating_add(MUTE_DURATION_MS)
        .min(now_ms.saturating_add(MUTE_STACK_CAP_MS))
}

/// 7 / 30 / 180 дней; последующие удаления остаются на потолке 180 дней.
#[uniffi::export]
pub fn removal_ban_duration_ms(prior_removals: u32) -> u64 {
    match prior_removals {
        0 => 7 * DAY_MS,
        1 => 30 * DAY_MS,
        _ => 180 * DAY_MS,
    }
}

/// Детерминированно выбирает судей: сортировка кандидатов по SHA-256(salt,
/// case_id, peer_id). Порядок не зависит от порядка входного Vec.
#[uniffi::export]
pub fn select_three_judges(
    active_members: Vec<String>,
    plaintiff: String,
    target: String,
    case_id: String,
    salt: Vec<u8>,
    excluded: Vec<String>,
) -> Vec<String> {
    let excluded: Vec<String> = excluded.into_iter().chain([plaintiff, target]).collect();
    let mut candidates: Vec<String> = active_members
        .into_iter()
        .filter(|peer| !excluded.contains(peer))
        .collect();
    candidates.sort();
    candidates.dedup();
    candidates.sort_by_key(|peer| {
        let mut hash = Sha256::new();
        hash.update(&salt);
        hash.update(case_id.as_bytes());
        hash.update(peer.as_bytes());
        hash.finalize()
    });
    candidates.truncate(3);
    candidates
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ModerationRequestPayload {
    pub case_id: String,
    pub target: String,
    pub action: ModerationAction,
    pub reason: String,
    pub salt: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ModerationVotePayload {
    pub case_id: String,
    pub approve: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ModerationMutePayload {
    pub case_id: String,
    pub target: String,
    pub until_ms: u64,
    pub decided_by: ModerationMechanism,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ModerationUnmutePayload {
    pub target: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ModerationBanPayload {
    pub case_id: String,
    pub target: String,
    pub until_ms: u64,
    pub decided_by: ModerationMechanism,
    pub reason: String,
}

macro_rules! moderation_payload_codec {
    ($encode:ident, $decode:ident, $payload:ty) => {
        #[uniffi::export]
        pub fn $encode(payload: &$payload) -> Vec<u8> {
            serde_json::to_vec(payload).unwrap_or_default()
        }

        #[uniffi::export]
        pub fn $decode(bytes: &[u8]) -> Option<$payload> {
            serde_json::from_slice(bytes).ok()
        }
    };
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ModerationDenial {
    GroupTooSmall,
    NotActiveMember,
    SelfTarget,
    DailyLimit,
    TargetCooldown { until_ms: u64 },
    InitiatorCooldown { until_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum ModerationError {
    Database(String),
    InvalidState(String),
}

impl std::fmt::Display for ModerationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(message) => write!(f, "moderation database error: {message}"),
            Self::InvalidState(message) => write!(f, "invalid moderation state: {message}"),
        }
    }
}

impl std::error::Error for ModerationError {}

impl From<rusqlite::Error> for ModerationError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error.to_string())
    }
}

#[derive(Debug, uniffi::Object)]
pub struct ModerationLedger {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ModerationVoteOutcome {
    Pending,
    Passed,
    Rejected,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ModerationRestriction {
    None,
    Muted { until_ms: u64 },
    Banned { until_ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ModerationCapability {
    Read,
    SendMessage,
    SendMedia,
    React,
    DirectMessage,
    PluginAction,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModerationPassedDecision {
    pub case_id: String,
    pub target: String,
    pub action: ModerationAction,
    pub mechanism: ModerationMechanism,
    pub until_ms: u64,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ModerationTally {
    pub approvals: u32,
    pub rejections: u32,
    pub outcome: ModerationVoteOutcome,
}

#[uniffi::export]
impl ModerationLedger {
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, ModerationError> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS moderation_cases (
                case_id TEXT PRIMARY KEY,
                group_id TEXT NOT NULL,
                initiator TEXT NOT NULL,
                target TEXT NOT NULL,
                action TEXT NOT NULL,
                mechanism TEXT NOT NULL,
                member_count INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                status TEXT NOT NULL DEFAULT 'open',
                decided_at INTEGER,
                judges TEXT NOT NULL DEFAULT '',
                extended INTEGER NOT NULL DEFAULT 0,
                request_salt BLOB NOT NULL DEFAULT X''
            );
            CREATE INDEX IF NOT EXISTS idx_moderation_group_created
                ON moderation_cases (group_id, created_at);
            CREATE INDEX IF NOT EXISTS idx_moderation_target
                ON moderation_cases (group_id, target);
            CREATE TABLE IF NOT EXISTS moderation_votes (
                case_id TEXT NOT NULL,
                voter TEXT NOT NULL,
                approve INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                PRIMARY KEY (case_id, voter)
            );
            CREATE TABLE IF NOT EXISTS moderation_sanctions (
                group_id TEXT NOT NULL,
                target TEXT NOT NULL,
                action TEXT NOT NULL,
                until_ms INTEGER NOT NULL,
                reason TEXT NOT NULL,
                PRIMARY KEY (group_id, target, action)
            );
            CREATE TABLE IF NOT EXISTS moderation_applied_events (
                event_id TEXT PRIMARY KEY,
                applied_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS moderation_decision_emitted (
                case_id TEXT PRIMARY KEY,
                emitted_at INTEGER NOT NULL
            );",
        )?;
        let has_judges: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('moderation_cases') WHERE name = 'judges'",
            [],
            |row| row.get(0),
        )?;
        if has_judges == 0 {
            conn.execute(
                "ALTER TABLE moderation_cases ADD COLUMN judges TEXT NOT NULL DEFAULT ''",
                [],
            )?;
        }
        let has_member_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('moderation_cases') WHERE name = 'member_count'",
            [],
            |row| row.get(0),
        )?;
        if has_member_count == 0 {
            conn.execute(
                "ALTER TABLE moderation_cases ADD COLUMN member_count INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        let has_extended: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('moderation_cases') WHERE name = 'extended'",
            [],
            |row| row.get(0),
        )?;
        if has_extended == 0 {
            conn.execute(
                "ALTER TABLE moderation_cases ADD COLUMN extended INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        let has_request_salt: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('moderation_cases') WHERE name = 'request_salt'",
            [],
            |row| row.get(0),
        )?;
        if has_request_salt == 0 {
            conn.execute(
                "ALTER TABLE moderation_cases ADD COLUMN request_salt BLOB NOT NULL DEFAULT X''",
                [],
            )?;
        }
        Ok(Arc::new(Self {
            conn: Mutex::new(conn),
        }))
    }

    /// Проверяет лимиты §25 и атомарно создаёт открытое дело.
    #[allow(clippy::too_many_arguments)]
    pub fn begin_request(
        &self,
        group_id: &str,
        case_id: &str,
        initiator: &str,
        target: &str,
        action: ModerationAction,
        active_members: Vec<String>,
        now_ms: u64,
    ) -> Result<Option<ModerationDenial>, ModerationError> {
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| ModerationError::InvalidState("ledger mutex poisoned".into()))?;
        let transaction = conn.transaction()?;
        let mechanism = moderation_mechanism(active_members.len() as u32);
        let denial = if mechanism == ModerationMechanism::None {
            Some(ModerationDenial::GroupTooSmall)
        } else if !active_members.iter().any(|p| p == initiator)
            || !active_members.iter().any(|p| p == target)
        {
            Some(ModerationDenial::NotActiveMember)
        } else if initiator == target {
            Some(ModerationDenial::SelfTarget)
        } else {
            self.check_limits(&transaction, group_id, initiator, target, action, now_ms)?
        };
        if let Some(denial) = denial {
            transaction.commit()?;
            return Ok(Some(denial));
        }
        let action_key = if action == ModerationAction::Mute {
            "mute"
        } else {
            "remove"
        };
        let mechanism_key = if mechanism == ModerationMechanism::Majority {
            "majority"
        } else {
            "three_judges"
        };
        transaction.execute(
            "INSERT INTO moderation_cases (
                case_id, group_id, initiator, target, action, mechanism, member_count, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                case_id,
                group_id,
                initiator,
                target,
                action_key,
                mechanism_key,
                active_members.len() as i64,
                now_ms as i64
            ],
        )?;
        transaction.commit()?;
        Ok(None)
    }

    pub fn finish_case(
        &self,
        case_id: &str,
        outcome: &str,
        decided_at_ms: u64,
    ) -> Result<(), ModerationError> {
        if !["passed", "rejected", "expired"].contains(&outcome) {
            return Err(ModerationError::InvalidState("unknown outcome".into()));
        }
        let conn = self.lock()?;
        conn.execute(
            "UPDATE moderation_cases SET status = ?1, decided_at = ?2 WHERE case_id = ?3",
            params![outcome, decided_at_ms as i64, case_id],
        )?;
        Ok(())
    }

    pub fn assign_judges(&self, case_id: &str, judges: Vec<String>) -> Result<(), ModerationError> {
        if judges.len() != 3
            || judges.iter().any(|j| j.is_empty())
            || judges[0] == judges[1]
            || judges[0] == judges[2]
            || judges[1] == judges[2]
        {
            return Err(ModerationError::InvalidState(
                "exactly three distinct judges required".into(),
            ));
        }
        let conn = self.lock()?;
        let mechanism: String = conn.query_row(
            "SELECT mechanism FROM moderation_cases WHERE case_id = ?1",
            params![case_id],
            |row| row.get(0),
        )?;
        if mechanism != "three_judges" {
            return Err(ModerationError::InvalidState(
                "case does not use three judges".into(),
            ));
        }
        conn.execute(
            "UPDATE moderation_cases SET judges = ?1 WHERE case_id = ?2 AND status = 'open'",
            params![judges.join(","), case_id],
        )?;
        Ok(())
    }

    /// Записывает голос и автоматически применяет исход по §25.
    pub fn record_vote(
        &self,
        case_id: &str,
        voter: &str,
        approve: bool,
        now_ms: u64,
    ) -> Result<ModerationTally, ModerationError> {
        if voter.is_empty() {
            return Err(ModerationError::InvalidState("empty voter".into()));
        }
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT target, action, mechanism, member_count, created_at, status, judges
                 FROM moderation_cases WHERE case_id = ?1",
                params![case_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| ModerationError::InvalidState("case not found".into()))?;
        if row.5 != "open" {
            return Err(ModerationError::InvalidState("case already closed".into()));
        }
        let action = if row.1 == "mute" {
            ModerationAction::Mute
        } else {
            ModerationAction::Remove
        };
        let mechanism = if row.2 == "majority" {
            ModerationMechanism::Majority
        } else {
            ModerationMechanism::ThreeJudges
        };
        let rule = moderation_decision_rule(row.3.max(0) as u32, action)
            .ok_or_else(|| ModerationError::InvalidState("no decision rule".into()))?;
        if now_ms as i64 > row.4.saturating_add(rule.timeout_ms as i64) {
            conn.execute(
                "UPDATE moderation_cases SET status = 'expired', decided_at = ?1
                 WHERE case_id = ?2",
                params![now_ms as i64, case_id],
            )?;
            let (approvals, rejections) = tally_counts(&conn, case_id)?;
            return Ok(ModerationTally {
                approvals,
                rejections,
                outcome: ModerationVoteOutcome::Expired,
            });
        }
        let allowed = if mechanism == ModerationMechanism::ThreeJudges {
            row.6.split(',').any(|judge| judge == voter)
        } else {
            voter != row.0
        };
        if !allowed {
            return Err(ModerationError::InvalidState(
                "voter is not eligible for this case".into(),
            ));
        }
        conn.execute(
            "INSERT OR REPLACE INTO moderation_votes (case_id, voter, approve, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![case_id, voter, approve as i64, now_ms as i64],
        )?;
        let (approvals, rejections) = tally_counts(&conn, case_id)?;
        let votes = approvals + rejections;
        let outcome = if approvals >= rule.approvals_needed && votes >= rule.quorum {
            ModerationVoteOutcome::Passed
        } else if rejections > rule.eligible_voters.saturating_sub(rule.approvals_needed) {
            ModerationVoteOutcome::Rejected
        } else {
            ModerationVoteOutcome::Pending
        };
        if outcome != ModerationVoteOutcome::Pending {
            let status = if outcome == ModerationVoteOutcome::Passed {
                "passed"
            } else {
                "rejected"
            };
            conn.execute(
                "UPDATE moderation_cases SET status = ?1, decided_at = ?2 WHERE case_id = ?3",
                params![status, now_ms as i64, case_id],
            )?;
        }
        Ok(ModerationTally {
            approvals,
            rejections,
            outcome,
        })
    }

    pub fn prior_removals(&self, group_id: &str, target: &str) -> Result<u64, ModerationError> {
        let conn = self.lock()?;
        let count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM moderation_cases
             WHERE group_id = ?1 AND target = ?2 AND action = 'remove' AND status = 'passed'",
            params![group_id, target],
            |row| row.get(0),
        )?;
        Ok(count.max(0) as u64)
    }

    pub fn apply_mute(
        &self,
        group_id: &str,
        target: &str,
        until_ms: u64,
        reason: &str,
    ) -> Result<(), ModerationError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO moderation_sanctions (group_id, target, action, until_ms, reason)
             VALUES (?1, ?2, 'mute', ?3, ?4)
             ON CONFLICT(group_id, target, action) DO UPDATE SET
                 until_ms = MAX(until_ms, excluded.until_ms),
                 reason = excluded.reason",
            params![group_id, target, until_ms as i64, reason],
        )?;
        Ok(())
    }

    pub fn apply_ban(
        &self,
        group_id: &str,
        target: &str,
        until_ms: u64,
        reason: &str,
    ) -> Result<(), ModerationError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO moderation_sanctions (group_id, target, action, until_ms, reason)
             VALUES (?1, ?2, 'ban', ?3, ?4)
             ON CONFLICT(group_id, target, action) DO UPDATE SET
                 until_ms = MAX(until_ms, excluded.until_ms),
                 reason = excluded.reason",
            params![group_id, target, until_ms as i64, reason],
        )?;
        Ok(())
    }

    pub fn lift_mute(&self, group_id: &str, target: &str) -> Result<(), ModerationError> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM moderation_sanctions
             WHERE group_id = ?1 AND target = ?2 AND action = 'mute'",
            params![group_id, target],
        )?;
        Ok(())
    }

    pub fn restriction(
        &self,
        group_id: &str,
        target: &str,
        now_ms: u64,
    ) -> Result<ModerationRestriction, ModerationError> {
        let conn = self.lock()?;
        let ban: Option<i64> = conn
            .query_row(
                "SELECT until_ms FROM moderation_sanctions
                 WHERE group_id = ?1 AND target = ?2 AND action = 'ban' AND until_ms > ?3",
                params![group_id, target, now_ms as i64],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(until) = ban {
            return Ok(ModerationRestriction::Banned {
                until_ms: until as u64,
            });
        }
        let mute: Option<i64> = conn
            .query_row(
                "SELECT until_ms FROM moderation_sanctions
                 WHERE group_id = ?1 AND target = ?2 AND action = 'mute' AND until_ms > ?3",
                params![group_id, target, now_ms as i64],
                |row| row.get(0),
            )
            .optional()?;
        Ok(match mute {
            Some(until) => ModerationRestriction::Muted {
                until_ms: until as u64,
            },
            None => ModerationRestriction::None,
        })
    }

    pub fn can_send(
        &self,
        group_id: &str,
        target: &str,
        now_ms: u64,
    ) -> Result<bool, ModerationError> {
        Ok(self.restriction(group_id, target, now_ms)? == ModerationRestriction::None)
    }

    /// Единый gate для Android/плагинов: чтение и личные сообщения всегда;
    /// групповые действия — только при отсутствии мьюта/бана в этой группе.
    pub fn allows_capability(
        &self,
        group_id: &str,
        target: &str,
        capability: ModerationCapability,
        now_ms: u64,
    ) -> Result<bool, ModerationError> {
        if matches!(
            capability,
            ModerationCapability::Read | ModerationCapability::DirectMessage
        ) {
            return Ok(true);
        }
        self.can_send(group_id, target, now_ms)
    }

    pub fn muted_until(
        &self,
        group_id: &str,
        target: &str,
        now_ms: u64,
    ) -> Result<Option<u64>, ModerationError> {
        Ok(match self.restriction(group_id, target, now_ms)? {
            ModerationRestriction::Muted { until_ms } => Some(until_ms),
            _ => None,
        })
    }

    pub fn banned_until(
        &self,
        group_id: &str,
        target: &str,
        now_ms: u64,
    ) -> Result<Option<u64>, ModerationError> {
        Ok(match self.restriction(group_id, target, now_ms)? {
            ModerationRestriction::Banned { until_ms } => Some(until_ms),
            _ => None,
        })
    }

    pub fn open_case_ids(
        &self,
        group_id: &str,
        now_ms: u64,
    ) -> Result<Vec<String>, ModerationError> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT case_id, action, mechanism, created_at, extended
             FROM moderation_cases
             WHERE group_id = ?1 AND status = 'open'
             ORDER BY created_at",
        )?;
        let rows = statement.query_map(params![group_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (case_id, action, mechanism, created_at, extended) = row?;
            let action = if action == "mute" {
                ModerationAction::Mute
            } else {
                ModerationAction::Remove
            };
            let mechanism = if mechanism == "majority" {
                ModerationMechanism::Majority
            } else {
                ModerationMechanism::ThreeJudges
            };
            let Some(timeout) = moderation_timeout_ms(mechanism, action) else {
                continue;
            };
            let deadline =
                (created_at as u64).saturating_add(timeout.saturating_mul(1 + extended as u64));
            if now_ms <= deadline {
                result.push(case_id);
            }
        }
        Ok(result)
    }

    /// Одно продление таймаута суда трёх после истечения первого срока.
    pub fn extend_judge_timeout(
        &self,
        case_id: &str,
        now_ms: u64,
    ) -> Result<Option<u64>, ModerationError> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT mechanism, status, created_at, action, extended
                 FROM moderation_cases WHERE case_id = ?1",
                params![case_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| ModerationError::InvalidState("case not found".into()))?;
        if row.0 != "three_judges" || row.1 != "open" || row.4 != 0 {
            return Ok(None);
        }
        let action = if row.3 == "mute" {
            ModerationAction::Mute
        } else {
            ModerationAction::Remove
        };
        let timeout = moderation_timeout_ms(ModerationMechanism::ThreeJudges, action)
            .ok_or_else(|| ModerationError::InvalidState("no judge timeout".into()))?;
        let first_deadline = (row.2.max(0) as u64).saturating_add(timeout);
        if now_ms < first_deadline {
            return Ok(None);
        }
        conn.execute(
            "UPDATE moderation_cases SET extended = 1 WHERE case_id = ?1",
            params![case_id],
        )?;
        Ok(Some(first_deadline.saturating_add(timeout)))
    }

    /// Помечает истёкшими просроченные открытые дела большинства.
    pub fn expire_overdue(&self, now_ms: u64) -> Result<u32, ModerationError> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT case_id, action, mechanism, created_at, extended
             FROM moderation_cases WHERE status = 'open'",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?;
        let mut expired = 0u32;
        for row in rows {
            let (case_id, action, mechanism, created_at, extended) = row?;
            if mechanism != "majority" {
                continue;
            }
            let action = if action == "mute" {
                ModerationAction::Mute
            } else {
                ModerationAction::Remove
            };
            let timeout =
                moderation_timeout_ms(ModerationMechanism::Majority, action).unwrap_or_default();
            let deadline = (created_at.max(0) as u64)
                .saturating_add(timeout.saturating_mul(1 + extended as u64));
            if now_ms > deadline {
                conn.execute(
                    "UPDATE moderation_cases SET status = 'expired', decided_at = ?1
                     WHERE case_id = ?2",
                    params![now_ms as i64, case_id],
                )?;
                expired += 1;
            }
        }
        Ok(expired)
    }

    pub fn case_judges(&self, case_id: &str) -> Result<Vec<String>, ModerationError> {
        let conn = self.lock()?;
        let judges: String = conn.query_row(
            "SELECT judges FROM moderation_cases WHERE case_id = ?1",
            params![case_id],
            |row| row.get(0),
        )?;
        Ok(judges
            .split(',')
            .filter(|judge| !judge.is_empty())
            .map(str::to_string)
            .collect())
    }

    /// Заменяет выбывшего судью следующим детерминированным кандидатом.
    pub fn replace_judge(
        &self,
        case_id: &str,
        absent_judge: &str,
        active_members: Vec<String>,
        salt: Vec<u8>,
        now_ms: u64,
    ) -> Result<Option<String>, ModerationError> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT mechanism, status, initiator, target, created_at, action,
                        extended, judges
                 FROM moderation_cases WHERE case_id = ?1",
                params![case_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| ModerationError::InvalidState("case not found".into()))?;
        if row.0 != "three_judges" || row.1 != "open" {
            return Ok(None);
        }
        let action = if row.5 == "mute" {
            ModerationAction::Mute
        } else {
            ModerationAction::Remove
        };
        let timeout = moderation_timeout_ms(ModerationMechanism::ThreeJudges, action)
            .ok_or_else(|| ModerationError::InvalidState("no judge timeout".into()))?;
        let deadline =
            (row.4.max(0) as u64).saturating_add(timeout.saturating_mul(1 + row.6 as u64));
        if now_ms < deadline {
            return Ok(None);
        }
        let mut judges: Vec<String> = row
            .7
            .split(',')
            .filter(|judge| !judge.is_empty())
            .map(str::to_string)
            .collect();
        let Some(index) = judges.iter().position(|judge| judge == absent_judge) else {
            return Ok(None);
        };
        let replacement = select_three_judges(
            active_members,
            row.2,
            row.3,
            case_id.to_string(),
            salt,
            judges.clone(),
        )
        .into_iter()
        .next();
        let Some(replacement) = replacement else {
            return Ok(None);
        };
        judges[index] = replacement.clone();
        conn.execute(
            "UPDATE moderation_cases SET judges = ?1, extended = 1 WHERE case_id = ?2",
            params![judges.join(","), case_id],
        )?;
        Ok(Some(replacement))
    }

    /// После второго истечения срока суд трёх переходит к обычному голосованию.
    pub fn record_request_salt(&self, case_id: &str, salt: Vec<u8>) -> Result<(), ModerationError> {
        let conn = self.lock()?;
        conn.execute(
            "UPDATE moderation_cases SET request_salt = ?1 WHERE case_id = ?2",
            params![salt, case_id],
        )?;
        Ok(())
    }

    /// При неявке судьи на первом deadline заменяет первого не голосовавшего
    /// судью следующим детерминированным кандидатом и продлевает срок один раз.
    pub fn replace_absent_judge(
        &self,
        case_id: &str,
        active_members: Vec<String>,
        now_ms: u64,
    ) -> Result<Option<String>, ModerationError> {
        let conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT mechanism, status, initiator, target, created_at, action,
                        extended, judges, request_salt
                 FROM moderation_cases WHERE case_id = ?1",
                params![case_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, Vec<u8>>(8)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| ModerationError::InvalidState("case not found".into()))?;
        if row.0 != "three_judges" || row.1 != "open" || row.6 != 0 || row.8.is_empty() {
            return Ok(None);
        }
        let action = if row.5 == "mute" {
            ModerationAction::Mute
        } else {
            ModerationAction::Remove
        };
        let timeout = moderation_timeout_ms(ModerationMechanism::ThreeJudges, action)
            .ok_or_else(|| ModerationError::InvalidState("no judge timeout".into()))?;
        if now_ms < (row.4.max(0) as u64).saturating_add(timeout) {
            return Ok(None);
        }
        let mut judges: Vec<String> = row
            .7
            .split(',')
            .filter(|judge| !judge.is_empty())
            .map(str::to_string)
            .collect();
        let voters: Vec<String> = {
            let mut statement =
                conn.prepare("SELECT voter FROM moderation_votes WHERE case_id = ?1")?;
            let rows = statement.query_map(params![case_id], |row| row.get::<_, String>(0))?;
            let mut voters = Vec::new();
            for voter in rows {
                voters.push(voter?);
            }
            voters
        };
        let Some(index) = judges.iter().position(|judge| !voters.contains(judge)) else {
            return Ok(None);
        };
        let replacement = select_three_judges(
            active_members,
            row.2,
            row.3,
            case_id.to_string(),
            row.8,
            judges.clone(),
        )
        .into_iter()
        .next();
        let Some(replacement) = replacement else {
            return Ok(None);
        };
        judges[index] = replacement.clone();
        conn.execute(
            "UPDATE moderation_cases SET judges = ?1, extended = 1 WHERE case_id = ?2",
            params![judges.join(","), case_id],
        )?;
        Ok(Some(replacement))
    }

    /// После второго истечения срока суд трёх переходит к обычному голосованию.
    pub fn fallback_to_majority(
        &self,
        case_id: &str,
        now_ms: u64,
    ) -> Result<bool, ModerationError> {
        let mut conn = self.lock()?;
        let row = conn
            .query_row(
                "SELECT mechanism, status, created_at, action, extended
                 FROM moderation_cases WHERE case_id = ?1",
                params![case_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, i64>(4)?,
                    ))
                },
            )
            .optional()?
            .ok_or_else(|| ModerationError::InvalidState("case not found".into()))?;
        if row.0 != "three_judges" || row.1 != "open" || row.4 != 1 {
            return Ok(false);
        }
        let action = if row.3 == "mute" {
            ModerationAction::Mute
        } else {
            ModerationAction::Remove
        };
        let timeout = moderation_timeout_ms(ModerationMechanism::ThreeJudges, action)
            .ok_or_else(|| ModerationError::InvalidState("no judge timeout".into()))?;
        if now_ms < (row.2.max(0) as u64).saturating_add(timeout.saturating_mul(2)) {
            return Ok(false);
        }
        let transaction = conn.transaction()?;
        transaction.execute(
            "DELETE FROM moderation_votes WHERE case_id = ?1",
            params![case_id],
        )?;
        transaction.execute(
            "UPDATE moderation_cases SET mechanism = 'majority', extended = 0, created_at = ?1
             WHERE case_id = ?2",
            params![now_ms as i64, case_id],
        )?;
        transaction.commit()?;
        Ok(true)
    }

    /// Параметры подписанных Mute/Ban для passed-дел, ещё не превращённых
    /// Android-слоем в DAG-события.
    pub fn pending_passed_decisions(
        &self,
        group_id: &str,
        now_ms: u64,
    ) -> Result<Vec<ModerationPassedDecision>, ModerationError> {
        let conn = self.lock()?;
        let mut statement = conn.prepare(
            "SELECT c.case_id, c.target, c.action, c.mechanism
             FROM moderation_cases c
             LEFT JOIN moderation_decision_emitted e ON e.case_id = c.case_id
             WHERE c.group_id = ?1 AND c.status = 'passed' AND e.case_id IS NULL
             ORDER BY c.decided_at",
        )?;
        let rows = statement.query_map(params![group_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (case_id, target, action, mechanism) = row?;
            let (action, mechanism) = if action == "mute" {
                (
                    ModerationAction::Mute,
                    if mechanism == "majority" {
                        ModerationMechanism::Majority
                    } else {
                        ModerationMechanism::ThreeJudges
                    },
                )
            } else {
                (
                    ModerationAction::Remove,
                    if mechanism == "majority" {
                        ModerationMechanism::Majority
                    } else {
                        ModerationMechanism::ThreeJudges
                    },
                )
            };
            let until_ms = match action {
                ModerationAction::Mute => {
                    let current = conn
                        .query_row(
                            "SELECT until_ms FROM moderation_sanctions
                             WHERE group_id = ?1 AND target = ?2 AND action = 'mute'
                               AND until_ms > ?3",
                            params![group_id, target, now_ms as i64],
                            |row| row.get::<_, i64>(0),
                        )
                        .optional()?
                        .map(|until| until.max(0) as u64)
                        .unwrap_or(now_ms);
                    stacked_mute_until(now_ms, current)
                }
                ModerationAction::Remove => {
                    let passed: i64 = conn.query_row(
                        "SELECT COUNT(*) FROM moderation_cases
                         WHERE group_id = ?1 AND target = ?2 AND action = 'remove'
                           AND status = 'passed'",
                        params![group_id, target],
                        |row| row.get(0),
                    )?;
                    let prior = (passed.max(0) as u64).saturating_sub(1);
                    now_ms.saturating_add(removal_ban_duration_ms(prior as u32))
                }
            };
            result.push(ModerationPassedDecision {
                case_id,
                target,
                action,
                mechanism,
                until_ms,
                reason: "moderation decision".into(),
            });
        }
        Ok(result)
    }

    pub fn mark_decision_emitted(&self, case_id: &str, now_ms: u64) -> Result<(), ModerationError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO moderation_decision_emitted (case_id, emitted_at)
             VALUES (?1, ?2)",
            params![case_id, now_ms as i64],
        )?;
        Ok(())
    }

    /// Применяет подписанное событие DAG (подпись проверяет вызывающий слой).
    /// Возвращает false для не-модерационных и уже применённых событий.
    pub fn apply_event(
        &self,
        event: &DagEvent,
        active_members: Vec<String>,
        now_ms: u64,
    ) -> Result<bool, ModerationError> {
        let is_moderation = matches!(
            event.kind,
            DagEventKind::ModerationRequest
                | DagEventKind::ModerationVote
                | DagEventKind::Mute
                | DagEventKind::Unmute
                | DagEventKind::Ban
        );
        if !is_moderation {
            return Ok(false);
        }
        {
            let conn = self.lock()?;
            let seen: i64 = conn.query_row(
                "SELECT COUNT(*) FROM moderation_applied_events WHERE event_id = ?1",
                params![event.event_id],
                |row| row.get(0),
            )?;
            if seen > 0 {
                return Ok(false);
            }
        }
        if !active_members.iter().any(|member| member == &event.author) {
            return Err(ModerationError::InvalidState(
                "moderation author is not active".into(),
            ));
        }
        if matches!(
            event.kind,
            DagEventKind::ModerationRequest | DagEventKind::ModerationVote
        ) && self.restriction(&event.group_id, &event.author, now_ms)?
            != ModerationRestriction::None
        {
            return Err(ModerationError::InvalidState(
                "restricted member cannot initiate or vote".into(),
            ));
        }
        match event.kind {
            DagEventKind::ModerationRequest => {
                let payload = decode_moderation_request_payload(&event.payload)
                    .ok_or_else(|| ModerationError::InvalidState("bad request payload".into()))?;
                let case_id = payload.case_id.clone();
                if let Some(denial) = self.begin_request(
                    &event.group_id,
                    &case_id,
                    &event.author,
                    &payload.target,
                    payload.action,
                    active_members.clone(),
                    now_ms,
                )? {
                    return Err(ModerationError::InvalidState(format!(
                        "request denied: {denial:?}"
                    )));
                }
                self.record_request_salt(&case_id, payload.salt.clone())?;
                if moderation_mechanism(active_members.len() as u32)
                    == ModerationMechanism::ThreeJudges
                {
                    let judges = select_three_judges(
                        active_members,
                        event.author.clone(),
                        payload.target.clone(),
                        case_id.clone(),
                        payload.salt,
                        vec![],
                    );
                    self.assign_judges(&case_id, judges)?;
                }
            }
            DagEventKind::ModerationVote => {
                let payload = decode_moderation_vote_payload(&event.payload)
                    .ok_or_else(|| ModerationError::InvalidState("bad vote payload".into()))?;
                self.record_vote(&payload.case_id, &event.author, payload.approve, now_ms)?;
            }
            DagEventKind::Mute => {
                let payload = decode_moderation_mute_payload(&event.payload)
                    .ok_or_else(|| ModerationError::InvalidState("bad mute payload".into()))?;
                self.require_passed_decision(
                    &payload.case_id,
                    &payload.target,
                    "mute",
                    payload.decided_by,
                )?;
                self.apply_mute(
                    &event.group_id,
                    &payload.target,
                    payload.until_ms,
                    &payload.reason,
                )?;
            }
            DagEventKind::Unmute => {
                let payload = decode_moderation_unmute_payload(&event.payload)
                    .ok_or_else(|| ModerationError::InvalidState("bad unmute payload".into()))?;
                if matches!(
                    self.restriction(&event.group_id, &payload.target, now_ms)?,
                    ModerationRestriction::Muted { .. }
                ) {
                    return Err(ModerationError::InvalidState(
                        "active mute can only expire by its until deadline".into(),
                    ));
                }
                self.lift_mute(&event.group_id, &payload.target)?;
            }
            DagEventKind::Ban => {
                let payload = decode_moderation_ban_payload(&event.payload)
                    .ok_or_else(|| ModerationError::InvalidState("bad ban payload".into()))?;
                self.require_passed_decision(
                    &payload.case_id,
                    &payload.target,
                    "remove",
                    payload.decided_by,
                )?;
                self.apply_ban(
                    &event.group_id,
                    &payload.target,
                    payload.until_ms,
                    &payload.reason,
                )?;
            }
            _ => unreachable!(),
        }
        let conn = self.lock()?;
        conn.execute(
            "INSERT INTO moderation_applied_events (event_id, applied_at) VALUES (?1, ?2)",
            params![event.event_id, now_ms as i64],
        )?;
        Ok(true)
    }
}

fn tally_counts(conn: &Connection, case_id: &str) -> Result<(u32, u32), ModerationError> {
    let (approved, total): (i64, i64) = conn.query_row(
        "SELECT COALESCE(SUM(approve), 0), COUNT(*) FROM moderation_votes WHERE case_id = ?1",
        params![case_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let approvals = approved.max(0) as u32;
    let rejections = (total - approved).max(0) as u32;
    Ok((approvals, rejections))
}

impl ModerationLedger {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, ModerationError> {
        self.conn
            .lock()
            .map_err(|_| ModerationError::InvalidState("ledger mutex poisoned".into()))
    }

    fn require_passed_decision(
        &self,
        case_id: &str,
        target: &str,
        action: &str,
        decided_by: ModerationMechanism,
    ) -> Result<(), ModerationError> {
        let conn = self.lock()?;
        let (status, stored_target, stored_action, mechanism): (String, String, String, String) =
            conn.query_row(
                "SELECT status, target, action, mechanism FROM moderation_cases WHERE case_id = ?1",
                params![case_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| ModerationError::InvalidState("case not found".into()))?;
        let expected_mechanism = if decided_by == ModerationMechanism::Majority {
            "majority"
        } else {
            "three_judges"
        };
        if status != "passed"
            || stored_target != target
            || stored_action != action
            || mechanism != expected_mechanism
        {
            return Err(ModerationError::InvalidState(
                "decision does not match a passed case".into(),
            ));
        }
        Ok(())
    }

    fn check_limits(
        &self,
        conn: &Connection,
        group_id: &str,
        initiator: &str,
        target: &str,
        action: ModerationAction,
        now_ms: u64,
    ) -> Result<Option<ModerationDenial>, ModerationError> {
        let failed_since = now_ms.saturating_sub(FAILED_REQUEST_COOLDOWN_MS) as i64;
        let failed_until: Option<i64> = conn
            .query_row(
                "SELECT MAX(decided_at) + ?1 FROM moderation_cases
                 WHERE group_id = ?2 AND initiator = ?3
                   AND status IN ('rejected', 'expired') AND decided_at > ?4",
                params![
                    FAILED_REQUEST_COOLDOWN_MS as i64,
                    group_id,
                    initiator,
                    failed_since
                ],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if let Some(until) = failed_until {
            if until as u64 > now_ms {
                return Ok(Some(ModerationDenial::InitiatorCooldown {
                    until_ms: until as u64,
                }));
            }
        }
        let (action_key, daily_limit, target_window) = match action {
            ModerationAction::Mute => ("mute", 3_i64, MUTE_REQUEST_COOLDOWN_MS),
            ModerationAction::Remove => ("remove", 1_i64, REMOVE_TARGET_COOLDOWN_MS),
        };
        let mut statement = conn.prepare(
            "SELECT COUNT(*), MAX(created_at) FROM moderation_cases
             WHERE group_id = ?1 AND initiator = ?2 AND action = ?3 AND created_at > ?4",
        )?;
        let (daily_count, _): (i64, Option<i64>) = statement.query_row(
            params![
                group_id,
                initiator,
                action_key,
                now_ms.saturating_sub(DAY_MS) as i64
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if daily_count >= daily_limit {
            return Ok(Some(ModerationDenial::DailyLimit));
        }
        let target_since = now_ms.saturating_sub(target_window) as i64;
        let last_target: Option<i64> = conn
            .query_row(
                "SELECT MAX(created_at) FROM moderation_cases
                 WHERE group_id = ?1 AND target = ?2 AND action = ?3 AND created_at > ?4",
                params![group_id, target, action_key, target_since],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        if let Some(created) = last_target {
            let until_ms = (created as u64).saturating_add(target_window);
            if until_ms > now_ms {
                return Ok(Some(ModerationDenial::TargetCooldown { until_ms }));
            }
        }
        Ok(None)
    }
}

moderation_payload_codec!(
    encode_moderation_request_payload,
    decode_moderation_request_payload,
    ModerationRequestPayload
);
moderation_payload_codec!(
    encode_moderation_vote_payload,
    decode_moderation_vote_payload,
    ModerationVotePayload
);
moderation_payload_codec!(
    encode_moderation_mute_payload,
    decode_moderation_mute_payload,
    ModerationMutePayload
);
moderation_payload_codec!(
    encode_moderation_unmute_payload,
    decode_moderation_unmute_payload,
    ModerationUnmutePayload
);
moderation_payload_codec!(
    encode_moderation_ban_payload,
    decode_moderation_ban_payload,
    ModerationBanPayload
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_boundaries_select_authoritative_mechanism() {
        assert_eq!(moderation_mechanism(2), ModerationMechanism::None);
        assert_eq!(moderation_mechanism(4), ModerationMechanism::None);
        assert_eq!(moderation_mechanism(5), ModerationMechanism::Majority);
        assert_eq!(moderation_mechanism(7), ModerationMechanism::Majority);
        assert_eq!(moderation_mechanism(8), ModerationMechanism::ThreeJudges);
    }

    #[test]
    fn majority_quorum_and_timeouts_match_spec() {
        let mute = moderation_decision_rule(5, ModerationAction::Mute).expect("mute rule");
        assert_eq!(mute.eligible_voters, 4);
        assert_eq!(mute.approvals_needed, 3);
        assert_eq!(mute.quorum, 4);
        assert_eq!(mute.timeout_ms, VOTE_MUTE_TIMEOUT_MS);
        assert_eq!(mute.fallback_timeout_ms, None);
        let remove = moderation_decision_rule(8, ModerationAction::Remove).expect("judge rule");
        assert_eq!(remove.approvals_needed, 2);
        assert_eq!(remove.timeout_ms, JUDGE_REMOVE_TIMEOUT_MS);
        assert_eq!(remove.fallback_timeout_ms, Some(VOTE_REMOVE_TIMEOUT_MS));
        assert!(moderation_decision_rule(2, ModerationAction::Remove).is_none());
    }

    #[test]
    fn mute_stacking_is_capped_at_24_hours() {
        let now = 10_000_000;
        assert_eq!(stacked_mute_until(now, 0), now + MUTE_DURATION_MS);
        let active = now + 30 * 60 * 1000;
        assert_eq!(stacked_mute_until(now, active), active + MUTE_DURATION_MS);
        let near_cap = now + MUTE_STACK_CAP_MS - 1;
        assert_eq!(stacked_mute_until(now, near_cap), now + MUTE_STACK_CAP_MS);
    }

    #[test]
    fn removal_ban_escalates_7_30_180_days() {
        assert_eq!(removal_ban_duration_ms(0), 7 * DAY_MS);
        assert_eq!(removal_ban_duration_ms(1), 30 * DAY_MS);
        assert_eq!(removal_ban_duration_ms(2), 180 * DAY_MS);
        assert_eq!(removal_ban_duration_ms(99), 180 * DAY_MS);
    }

    #[test]
    fn judges_are_deterministic_distinct_and_exclude_parties() {
        let members = ["alice", "bob", "carol", "dave", "erin", "frank", "grace"]
            .map(str::to_string)
            .to_vec();
        let judges = select_three_judges(
            members.clone(),
            "alice".into(),
            "bob".into(),
            "case-1".into(),
            b"salt".to_vec(),
            vec![],
        );
        assert_eq!(judges.len(), 3);
        assert!(!judges.contains(&"alice".to_string()));
        assert!(!judges.contains(&"bob".to_string()));
        let mut reversed = members;
        reversed.reverse();
        assert_eq!(
            judges,
            select_three_judges(
                reversed,
                "alice".into(),
                "bob".into(),
                "case-1".into(),
                b"salt".to_vec(),
                vec![]
            )
        );
    }

    #[test]
    fn moderation_payloads_roundtrip() {
        let request = ModerationRequestPayload {
            case_id: "case-1".into(),
            target: "bob".into(),
            action: ModerationAction::Mute,
            reason: "spam".into(),
            salt: vec![1, 2, 3],
        };
        assert_eq!(
            decode_moderation_request_payload(&encode_moderation_request_payload(&request)),
            Some(request)
        );
        let vote = ModerationVotePayload {
            case_id: "case-1".into(),
            approve: true,
        };
        assert_eq!(
            decode_moderation_vote_payload(&encode_moderation_vote_payload(&vote)),
            Some(vote)
        );
        let mute = ModerationMutePayload {
            case_id: "case-1".into(),
            target: "bob".into(),
            until_ms: 123_456,
            decided_by: ModerationMechanism::Majority,
            reason: "spam".into(),
        };
        assert_eq!(
            decode_moderation_mute_payload(&encode_moderation_mute_payload(&mute)),
            Some(mute)
        );
        let unmute = ModerationUnmutePayload {
            target: "bob".into(),
            reason: "appeal".into(),
        };
        assert_eq!(
            decode_moderation_unmute_payload(&encode_moderation_unmute_payload(&unmute)),
            Some(unmute)
        );
        let ban = ModerationBanPayload {
            case_id: "case-1".into(),
            target: "bob".into(),
            until_ms: 999_999,
            decided_by: ModerationMechanism::ThreeJudges,
            reason: "repeat".into(),
        };
        assert_eq!(
            decode_moderation_ban_payload(&encode_moderation_ban_payload(&ban)),
            Some(ban)
        );
    }

    fn members5() -> Vec<String> {
        ["alice", "bob", "carol", "dave", "erin"]
            .map(str::to_string)
            .to_vec()
    }

    #[test]
    fn ledger_limits_and_target_cooldowns_are_persistent() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members = members5();
        let now = 10 * DAY_MS;
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "c0",
                    "alice",
                    "bob",
                    ModerationAction::Mute,
                    members.clone(),
                    now
                )
                .expect("begin"),
            None
        );
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "c1",
                    "alice",
                    "bob",
                    ModerationAction::Mute,
                    members.clone(),
                    now + 1
                )
                .expect("begin"),
            Some(ModerationDenial::TargetCooldown {
                until_ms: now + MUTE_REQUEST_COOLDOWN_MS
            })
        );
        ledger
            .begin_request(
                "g",
                "c2",
                "alice",
                "carol",
                ModerationAction::Mute,
                members.clone(),
                now + 100,
            )
            .expect("begin");
        ledger
            .begin_request(
                "g",
                "c3",
                "alice",
                "dave",
                ModerationAction::Mute,
                members.clone(),
                now + 200,
            )
            .expect("begin");
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "c4",
                    "alice",
                    "erin",
                    ModerationAction::Mute,
                    members.clone(),
                    now + 300
                )
                .expect("begin"),
            Some(ModerationDenial::DailyLimit)
        );
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "c5",
                    "alice",
                    "erin",
                    ModerationAction::Mute,
                    vec!["alice".into(), "bob".into()],
                    now + 400
                )
                .expect("begin"),
            Some(ModerationDenial::GroupTooSmall)
        );
    }

    #[test]
    fn rejected_case_creates_hour_long_initiator_cooldown() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members = members5();
        let now = 10 * DAY_MS;
        ledger
            .begin_request(
                "g",
                "c1",
                "alice",
                "bob",
                ModerationAction::Mute,
                members.clone(),
                now,
            )
            .expect("begin");
        ledger
            .finish_case("c1", "rejected", now + 100)
            .expect("finish");
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "c2",
                    "alice",
                    "carol",
                    ModerationAction::Mute,
                    members.clone(),
                    now + 200
                )
                .expect("begin"),
            Some(ModerationDenial::InitiatorCooldown {
                until_ms: now + 100 + FAILED_REQUEST_COOLDOWN_MS
            })
        );
        assert!(ledger
            .begin_request(
                "g",
                "c3",
                "alice",
                "carol",
                ModerationAction::Mute,
                members,
                now + 100 + FAILED_REQUEST_COOLDOWN_MS + 1
            )
            .expect("begin")
            .is_none());
    }

    #[test]
    fn removal_limits_and_escalation_count_are_enforced() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members = members5();
        let now = 10 * DAY_MS;
        assert!(ledger
            .begin_request(
                "g",
                "r1",
                "alice",
                "bob",
                ModerationAction::Remove,
                members.clone(),
                now
            )
            .expect("begin")
            .is_none());
        ledger.finish_case("r1", "passed", now).expect("finish");
        assert_eq!(ledger.prior_removals("g", "bob").expect("count"), 1);
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "r2",
                    "alice",
                    "carol",
                    ModerationAction::Remove,
                    members.clone(),
                    now + 100
                )
                .expect("begin"),
            Some(ModerationDenial::DailyLimit)
        );
        assert_eq!(
            ledger
                .begin_request(
                    "g",
                    "r3",
                    "carol",
                    "bob",
                    ModerationAction::Remove,
                    members.clone(),
                    now + 100
                )
                .expect("begin"),
            Some(ModerationDenial::TargetCooldown {
                until_ms: now + REMOVE_TARGET_COOLDOWN_MS
            })
        );
        assert!(ledger
            .begin_request(
                "g",
                "r4",
                "alice",
                "carol",
                ModerationAction::Remove,
                members,
                now + DAY_MS + 1
            )
            .expect("begin")
            .is_none());
    }

    #[test]
    fn majority_votes_require_threshold_and_full_conviction_quorum() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members = members5();
        let now = 10 * DAY_MS;
        assert!(ledger
            .begin_request(
                "g",
                "c1",
                "alice",
                "bob",
                ModerationAction::Mute,
                members.clone(),
                now
            )
            .expect("begin")
            .is_none());
        for (voter, at) in [("alice", 1), ("carol", 2), ("dave", 3)] {
            let tally = ledger
                .record_vote("c1", voter, true, now + at)
                .expect("vote");
            assert_eq!(tally.outcome, ModerationVoteOutcome::Pending);
        }
        assert!(ledger.record_vote("c1", "bob", true, now + 4).is_err());
        let passed = ledger
            .record_vote("c1", "erin", true, now + 5)
            .expect("fourth vote");
        assert_eq!(
            passed,
            ModerationTally {
                approvals: 4,
                rejections: 0,
                outcome: ModerationVoteOutcome::Passed,
            }
        );
        assert_eq!(
            ledger
                .record_vote("c1", "carol", false, now + 6)
                .expect_err("closed")
                .to_string(),
            "invalid moderation state: case already closed"
        );
    }

    #[test]
    fn three_judges_need_two_of_three_and_rejection_is_final() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members: Vec<String> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let now = 10 * DAY_MS;
        ledger
            .begin_request("g", "j1", "a", "b", ModerationAction::Remove, members, now)
            .expect("begin");
        ledger
            .assign_judges("j1", vec!["c".into(), "d".into(), "e".into()])
            .expect("judges");
        assert!(ledger.record_vote("j1", "f", true, now + 1).is_err());
        assert_eq!(
            ledger
                .record_vote("j1", "c", true, now + 2)
                .expect("vote")
                .outcome,
            ModerationVoteOutcome::Pending
        );
        assert_eq!(
            ledger
                .record_vote("j1", "d", true, now + 3)
                .expect("vote")
                .outcome,
            ModerationVoteOutcome::Pending
        );
        assert_eq!(
            ledger
                .record_vote("j1", "e", true, now + 4)
                .expect("vote")
                .outcome,
            ModerationVoteOutcome::Passed
        );
    }

    #[test]
    fn late_vote_marks_case_expired() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let now = 10 * DAY_MS;
        ledger
            .begin_request(
                "g",
                "exp1",
                "alice",
                "bob",
                ModerationAction::Mute,
                members5(),
                now,
            )
            .expect("begin");
        let tally = ledger
            .record_vote("exp1", "alice", true, now + VOTE_MUTE_TIMEOUT_MS + 1)
            .expect("expired");
        assert_eq!(tally.outcome, ModerationVoteOutcome::Expired);
        let replay = ledger.record_vote("exp1", "alice", true, now + VOTE_MUTE_TIMEOUT_MS + 2);
        assert!(replay.is_err());
    }

    #[test]
    fn mute_and_ban_restrictions_expire_and_ban_has_priority() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let now = 1_000_000;
        ledger
            .apply_mute("g", "bob", now + 60_000, "spam")
            .expect("mute");
        assert_eq!(
            ledger
                .restriction("g", "bob", now + 1)
                .expect("restriction"),
            ModerationRestriction::Muted {
                until_ms: now + 60_000
            }
        );
        assert!(!ledger.can_send("g", "bob", now + 1).expect("can send"));
        assert!(ledger
            .allows_capability("g", "bob", ModerationCapability::Read, now + 1)
            .expect("read allowed"));
        for capability in [
            ModerationCapability::SendMessage,
            ModerationCapability::SendMedia,
            ModerationCapability::React,
            ModerationCapability::PluginAction,
        ] {
            assert!(!ledger
                .allows_capability("g", "bob", capability, now + 1)
                .expect("action denied during mute"));
        }
        assert!(ledger
            .allows_capability("g", "bob", ModerationCapability::DirectMessage, now + 1)
            .expect("DM remains available despite group mute"));
        ledger
            .apply_ban("g", "bob", now + 100_000, "repeat")
            .expect("ban");
        assert_eq!(
            ledger
                .restriction("g", "bob", now + 2)
                .expect("restriction"),
            ModerationRestriction::Banned {
                until_ms: now + 100_000
            }
        );
        assert!(ledger
            .can_send("g", "bob", now + 100_001)
            .expect("expired ban"));
        // Mute also expired by then; after lifting an active mute access returns.
        ledger
            .apply_mute("g", "carol", now + 90_000, "spam")
            .expect("mute2");
        ledger.lift_mute("g", "carol").expect("unmute");
        assert_eq!(
            ledger
                .restriction("g", "carol", now + 3)
                .expect("restriction"),
            ModerationRestriction::None
        );
    }

    #[test]
    fn stacking_mute_does_not_shorten_existing_until() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let now = 1_000_000;
        ledger
            .apply_mute("g", "bob", now + 60_000, "first")
            .expect("first");
        ledger
            .apply_mute("g", "bob", now + 30_000, "shorter")
            .expect("shorter");
        assert_eq!(
            ledger
                .restriction("g", "bob", now + 1)
                .expect("restriction"),
            ModerationRestriction::Muted {
                until_ms: now + 60_000
            }
        );
    }

    fn moderation_event(id: &str, kind: DagEventKind, author: &str, payload: Vec<u8>) -> DagEvent {
        DagEvent {
            event_id: id.into(),
            group_id: "g".into(),
            kind,
            author: author.into(),
            lamport: 1,
            parents: vec![],
            payload,
            sig_ed25519: vec![],
            sig_mldsa: vec![],
        }
    }

    #[test]
    fn dag_request_votes_mute_unmute_are_applied_idempotently() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members = members5();
        let now = 1_000_000;
        let request = moderation_event(
            "req1",
            DagEventKind::ModerationRequest,
            "alice",
            encode_moderation_request_payload(&ModerationRequestPayload {
                case_id: "case1".into(),
                target: "bob".into(),
                action: ModerationAction::Mute,
                reason: "spam".into(),
                salt: vec![1, 2, 3],
            }),
        );
        assert!(ledger
            .apply_event(&request, members.clone(), now)
            .expect("request"));
        assert!(!ledger
            .apply_event(&request, members.clone(), now + 1)
            .expect("duplicate request ignored"));
        for (i, voter) in ["alice", "carol", "dave", "erin"].iter().enumerate() {
            let event = moderation_event(
                &format!("vote{i}"),
                DagEventKind::ModerationVote,
                voter,
                encode_moderation_vote_payload(&ModerationVotePayload {
                    case_id: "case1".into(),
                    approve: true,
                }),
            );
            assert!(ledger
                .apply_event(&event, members.clone(), now + i as u64 + 10)
                .expect("vote event"));
        }
        let mute = moderation_event(
            "mute1",
            DagEventKind::Mute,
            "alice",
            encode_moderation_mute_payload(&ModerationMutePayload {
                case_id: "case1".into(),
                target: "bob".into(),
                until_ms: now + 2 * MUTE_DURATION_MS,
                decided_by: ModerationMechanism::Majority,
                reason: "spam".into(),
            }),
        );
        assert!(ledger
            .apply_event(&mute, members.clone(), now + 50)
            .expect("mute event"));
        assert_eq!(
            ledger
                .restriction("g", "bob", now + 51)
                .expect("restriction"),
            ModerationRestriction::Muted {
                until_ms: now + 2 * MUTE_DURATION_MS
            }
        );
        let unmute = moderation_event(
            "unmute1",
            DagEventKind::Unmute,
            "alice",
            encode_moderation_unmute_payload(&ModerationUnmutePayload {
                target: "bob".into(),
                reason: "appeal".into(),
            }),
        );
        assert!(ledger
            .apply_event(&unmute, members.clone(), now + 60)
            .is_err());
        assert!(ledger
            .apply_event(&unmute, members, now + 2 * MUTE_DURATION_MS + 1)
            .expect("expired unmute event"));
        assert_eq!(
            ledger
                .restriction("g", "bob", now + 2 * MUTE_DURATION_MS + 2)
                .expect("restriction"),
            ModerationRestriction::None
        );
    }

    #[test]
    fn majority_expires_and_judge_timeout_extends_once() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let now = 10 * DAY_MS;
        ledger
            .begin_request(
                "g",
                "m-exp",
                "alice",
                "bob",
                ModerationAction::Mute,
                members5(),
                now,
            )
            .expect("majority begin");
        assert_eq!(
            ledger
                .expire_overdue(now + VOTE_MUTE_TIMEOUT_MS + 1)
                .expect("expire"),
            1
        );
        let members8: Vec<String> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .into_iter()
            .map(str::to_string)
            .collect();
        ledger
            .begin_request(
                "g",
                "j-exp",
                "a",
                "b",
                ModerationAction::Mute,
                members8,
                now,
            )
            .expect("judge begin");
        assert_eq!(
            ledger
                .extend_judge_timeout("j-exp", now + JUDGE_MUTE_TIMEOUT_MS)
                .expect("extend"),
            Some(now + 2 * JUDGE_MUTE_TIMEOUT_MS)
        );
        assert_eq!(
            ledger
                .extend_judge_timeout("j-exp", now + 2 * JUDGE_MUTE_TIMEOUT_MS + 1)
                .expect("second extend"),
            None
        );
        assert_eq!(
            ledger
                .expire_overdue(now + 10 * DAY_MS)
                .expect("judges not expired"),
            0
        );
    }

    #[test]
    fn judge_replacement_and_fallback_to_majority() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members: Vec<String> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let now = 10 * DAY_MS;
        ledger
            .begin_request(
                "g",
                "j-case",
                "a",
                "b",
                ModerationAction::Mute,
                members.clone(),
                now,
            )
            .expect("begin");
        let chosen = select_three_judges(
            members.clone(),
            "a".into(),
            "b".into(),
            "j-case".into(),
            vec![1, 2, 3],
            vec![],
        );
        ledger.assign_judges("j-case", chosen).expect("assign");
        let judges = ledger.case_judges("j-case").expect("judges");
        assert_eq!(judges.len(), 3);
        let absent = judges[0].clone();
        let replacement = ledger
            .replace_judge(
                "j-case",
                &absent,
                members.clone(),
                vec![1, 2, 3],
                now + JUDGE_MUTE_TIMEOUT_MS + 1,
            )
            .expect("replace")
            .expect("replacement exists");
        let new_judges = ledger.case_judges("j-case").expect("new judges");
        assert!(!new_judges.contains(&absent));
        assert!(new_judges.contains(&replacement));
        assert!(!ledger
            .fallback_to_majority("j-case", now + JUDGE_MUTE_TIMEOUT_MS + 1)
            .expect("too early"));
        assert!(ledger
            .fallback_to_majority("j-case", now + 2 * JUDGE_MUTE_TIMEOUT_MS + 1)
            .expect("fallback"));
        assert!(!ledger
            .fallback_to_majority("j-case", now + 3 * JUDGE_MUTE_TIMEOUT_MS)
            .expect("already majority"));
    }

    #[test]
    fn passed_decision_is_emitted_once_with_stacked_mute_duration() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let now = 10 * DAY_MS;
        ledger
            .begin_request(
                "g",
                "emit-case",
                "alice",
                "bob",
                ModerationAction::Mute,
                members5(),
                now,
            )
            .expect("begin");
        for (voter, at) in [("alice", 1), ("carol", 2), ("dave", 3), ("erin", 4)] {
            ledger
                .record_vote("emit-case", voter, true, now + at)
                .expect("vote");
        }
        let pending = ledger
            .pending_passed_decisions("g", now + 10)
            .expect("pending");
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].action, ModerationAction::Mute);
        assert_eq!(pending[0].target, "bob");
        assert_eq!(pending[0].until_ms, now + 10 + MUTE_DURATION_MS);
        ledger
            .mark_decision_emitted("emit-case", now + 11)
            .expect("mark");
        assert!(ledger
            .pending_passed_decisions("g", now + 12)
            .expect("second pending")
            .is_empty());
    }

    #[test]
    fn absent_judge_is_replaced_from_stored_request_salt() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let members: Vec<String> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .into_iter()
            .map(str::to_string)
            .collect();
        let now = 10 * DAY_MS;
        ledger
            .begin_request(
                "g",
                "auto-judge",
                "a",
                "b",
                ModerationAction::Mute,
                members.clone(),
                now,
            )
            .expect("begin");
        let salt = vec![9, 8, 7];
        let chosen = select_three_judges(
            members.clone(),
            "a".into(),
            "b".into(),
            "auto-judge".into(),
            salt.clone(),
            vec![],
        );
        ledger
            .assign_judges("auto-judge", chosen.clone())
            .expect("assign");
        ledger
            .record_request_salt("auto-judge", salt)
            .expect("salt");
        ledger
            .record_vote("auto-judge", &chosen[0], true, now + 1)
            .expect("one judge votes");
        assert!(ledger
            .replace_absent_judge(
                "auto-judge",
                members.clone(),
                now + JUDGE_MUTE_TIMEOUT_MS - 1
            )
            .expect("too early")
            .is_none());
        let replacement = ledger
            .replace_absent_judge("auto-judge", members, now + JUDGE_MUTE_TIMEOUT_MS)
            .expect("replace absent")
            .expect("replacement exists");
        let after = ledger.case_judges("auto-judge").expect("judges");
        assert!(after.contains(&chosen[0]));
        assert!(!after.contains(&chosen[1]));
        assert!(after.contains(&replacement));
    }

    #[test]
    fn muted_member_cannot_request_or_vote() {
        let ledger = ModerationLedger::open(":memory:").expect("ledger");
        let now = 10 * DAY_MS;
        let members = members5();
        ledger
            .begin_request(
                "g",
                "vote-case",
                "alice",
                "bob",
                ModerationAction::Mute,
                members.clone(),
                now,
            )
            .expect("begin");
        ledger
            .apply_mute("g", "alice", now + 60_000, "spam")
            .expect("mute");
        let vote = moderation_event(
            "muted-vote",
            DagEventKind::ModerationVote,
            "alice",
            encode_moderation_vote_payload(&ModerationVotePayload {
                case_id: "vote-case".into(),
                approve: true,
            }),
        );
        assert!(ledger
            .apply_event(&vote, members.clone(), now + 10)
            .is_err());
        let request = moderation_event(
            "muted-request",
            DagEventKind::ModerationRequest,
            "alice",
            encode_moderation_request_payload(&ModerationRequestPayload {
                case_id: "new-case".into(),
                target: "carol".into(),
                action: ModerationAction::Mute,
                reason: "spam".into(),
                salt: vec![1, 2],
            }),
        );
        assert!(ledger.apply_event(&request, members, now + 11).is_err());
    }
}
