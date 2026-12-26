//! Авторитетные правила модерации §25: чистые функции без состояния.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const MUTE_DURATION_MS: u64 = 60 * 60 * 1000;
pub const MUTE_STACK_CAP_MS: u64 = 24 * 60 * 60 * 1000;
pub const VOTE_MUTE_TIMEOUT_MS: u64 = 30 * 60 * 1000;
pub const VOTE_REMOVE_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;
pub const JUDGE_MUTE_TIMEOUT_MS: u64 = 30 * 60 * 1000;
pub const JUDGE_REMOVE_TIMEOUT_MS: u64 = 60 * 60 * 1000;
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;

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
}
