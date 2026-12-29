//! Политика допустимых связей для приглашений и plugin↔plugin сессий.
//!
//! Android-хост передаёт сюда фактические данные: общие активные группы,
//! группы с активной санкцией Алисы, наличие реальной DM-истории и личный
//! DM-бан. Плагин эти данные не видит и не может расширить список.

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PluginContactEligibility {
    pub peer_id: String,
    pub shared_groups: Vec<String>,
    pub restricted_shared_groups: Vec<String>,
    pub has_dm_history: bool,
    pub dm_personally_blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum PluginInviteBasis {
    SharedGroup { group_id: String },
    DirectMessage,
}

/// Возвращает основания, по которым конкретного человека можно пригласить.
/// Само приглашение всегда доставляется только в DM (хост создаёт DM-тред,
/// если его нет). Пустой список означает «приглашать нельзя».
///
/// - активная общая группа даёт основание, только если она не входит в
///   restricted_shared_groups;
/// - реальная история DM — отдельное основание, но личный DM-бан исключает
///   приглашение целиком;
/// - транзитивные контакты, все участники групп и глобальный каталог здесь
///   принципиально отсутствуют.
#[uniffi::export]
pub fn plugin_invite_bases(contact: PluginContactEligibility) -> Vec<PluginInviteBasis> {
    let PluginContactEligibility {
        peer_id,
        shared_groups,
        restricted_shared_groups,
        has_dm_history,
        dm_personally_blocked,
    } = contact;
    if peer_id.is_empty() {
        return Vec::new();
    }
    let mut groups: Vec<String> = shared_groups
        .into_iter()
        .filter(|group| !group.is_empty() && !restricted_shared_groups.contains(group))
        .collect();
    groups.sort();
    groups.dedup();
    let mut paths: Vec<PluginInviteBasis> = groups
        .into_iter()
        .map(|group_id| PluginInviteBasis::SharedGroup { group_id })
        .collect();
    if dm_personally_blocked {
        return Vec::new();
    }
    if has_dm_history {
        paths.push(PluginInviteBasis::DirectMessage);
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact() -> PluginContactEligibility {
        PluginContactEligibility {
            peer_id: "bob".into(),
            shared_groups: vec!["group-a".into()],
            restricted_shared_groups: Vec::new(),
            has_dm_history: false,
            dm_personally_blocked: false,
        }
    }

    #[test]
    fn active_shared_group_is_allowed_but_muted_group_is_not() {
        let allowed = plugin_invite_bases(contact());
        assert_eq!(
            allowed,
            vec![PluginInviteBasis::SharedGroup {
                group_id: "group-a".into()
            }]
        );
        let mut restricted = contact();
        restricted.restricted_shared_groups = vec!["group-a".into()];
        assert!(plugin_invite_bases(restricted).is_empty());
        let mut other = contact();
        other.shared_groups = vec!["group-a".into(), "group-b".into()];
        other.restricted_shared_groups = vec!["group-a".into()];
        assert_eq!(
            plugin_invite_bases(other),
            vec![PluginInviteBasis::SharedGroup {
                group_id: "group-b".into()
            }]
        );
    }

    #[test]
    fn only_real_unblocked_dm_history_is_allowed() {
        let mut direct = contact();
        direct.shared_groups.clear();
        assert!(plugin_invite_bases(direct.clone()).is_empty());
        direct.has_dm_history = true;
        assert_eq!(
            plugin_invite_bases(direct.clone()),
            vec![PluginInviteBasis::DirectMessage]
        );
        direct.dm_personally_blocked = true;
        assert!(plugin_invite_bases(direct.clone()).is_empty());
        direct.shared_groups = vec!["group-a".into()];
        assert!(plugin_invite_bases(direct).is_empty());
    }

    #[test]
    fn empty_peer_or_duplicate_groups_are_normalized() {
        let mut empty = contact();
        empty.peer_id.clear();
        assert!(plugin_invite_bases(empty).is_empty());
        let mut duplicate = contact();
        duplicate.shared_groups = vec!["group-a".into(), "group-a".into()];
        duplicate.has_dm_history = true;
        assert_eq!(
            plugin_invite_bases(duplicate),
            vec![
                PluginInviteBasis::SharedGroup {
                    group_id: "group-a".into()
                },
                PluginInviteBasis::DirectMessage
            ]
        );
    }
}
