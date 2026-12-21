//! Группы, вход и ротация ключей (спецификация v2.1, раздел 3).
//!
//! Вход без аккаунта: обнаружение группы + QR-код + пароль группы.
//! QR содержит: group_id, invite_token, epoch. Пароль группы — общий на
//! группу; используется эпоха ключа. При смене пароля/состава —
//! служебное сообщение group_key_rotate с новой эпохой и ключом
//! (разделы 3, 4.1). Группы до 50 участников.
//!
//! Сам ключевый материал ( derivaция/шифрование) — этап 2 (раздел 7,
//! AES-GCM / ChaCha20-Poly1305); здесь — модель группы и epochs.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::types::{GroupId, limits, PeerId};

/// Эпоха ключа группы (раздел 3): увеличивается при каждой ротации.
pub type Epoch = u32;

/// Содержимое QR-кода для входа в группу (раздел 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupInvite {
    pub group_id: GroupId,
    pub invite_token: String,
    pub epoch: Epoch,
}

/// Служебное сообщение group_key_rotate (разделы 3, 4.1): новая эпоха.
/// Ключевые материалы добавляются на этапе 2 (раздел 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRotation {
    pub group_id: GroupId,
    pub epoch: Epoch,
}

/// Причина отказа во входе в группу.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    /// Неверный пароль группы.
    WrongPassword,
    /// Группа заполнена: лимит 50 участников (разделы 1.1, 3).
    GroupFull,
}

/// Группа с участниками и текущей эпохой ключа.
#[derive(Debug)]
pub struct Group {
    pub id: GroupId,
    password: String,
    epoch: Epoch,
    members: HashSet<PeerId>,
}

impl Group {
    /// Создаёт группу с начальным паролем; эпоха начинается с 0.
    pub fn new(id: GroupId, password: String) -> Self {
        Self {
            id,
            password,
            epoch: 0,
            members: HashSet::new(),
        }
    }

    /// Вход по паролю (раздел 3). Возвращает [`JoinError`], если пароль
    /// неверен или группа заполнена.
    pub fn join(&mut self, peer: PeerId, password: &str) -> Result<(), JoinError> {
        if password != self.password {
            return Err(JoinError::WrongPassword);
        }
        if self.members.len() >= limits::MAX_GROUP_MEMBERS {
            return Err(JoinError::GroupFull);
        }
        self.members.insert(peer);
        Ok(())
    }

    /// Ротация ключа: новая эпоха; отправляется как group_key_rotate
    /// (разделы 3, 4.1).
    pub fn rotate(&mut self) -> KeyRotation {
        self.epoch += 1;
        KeyRotation {
            group_id: self.id.clone(),
            epoch: self.epoch,
        }
    }

    /// Смена пароля с ротацией эпохи (раздел 3).
    pub fn change_password(&mut self, new_password: String) -> KeyRotation {
        self.password = new_password;
        self.rotate()
    }

    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    pub fn len(&self) -> usize {
        self.members.len()
    }

    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    pub fn contains(&self, peer: &PeerId) -> bool {
        self.members.contains(peer)
    }

    pub fn members(&self) -> impl Iterator<Item = &PeerId> {
        self.members.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> Group {
        Group::new("group-1".into(), "secret".into())
    }

    #[test]
    fn join_with_correct_password() {
        let mut group = group();
        assert!(group.is_empty());
        group.join("alice".into(), "secret").expect("join");
        assert_eq!(group.len(), 1);
        assert!(group.contains(&"alice".into()));
    }

    #[test]
    fn join_with_wrong_password() {
        let mut group = group();
        let err = group.join("alice".into(), "wrong").expect_err("must fail");
        assert_eq!(err, JoinError::WrongPassword);
        assert!(group.is_empty());
    }

    #[test]
    fn group_fills_up_to_limit() {
        let mut group = group();
        for i in 0..limits::MAX_GROUP_MEMBERS {
            group
                .join(format!("peer-{i}"), "secret")
                .expect("join within limit");
        }
        assert_eq!(group.len(), limits::MAX_GROUP_MEMBERS);
        let err = group
            .join("peer-extra".into(), "secret")
            .expect_err("must be full");
        assert_eq!(err, JoinError::GroupFull);
    }

    #[test]
    fn rotate_increments_epoch() {
        let mut group = group();
        assert_eq!(group.epoch(), 0);
        let rotation = group.rotate();
        assert_eq!(rotation.epoch, 1);
        assert_eq!(rotation.group_id, "group-1");
        assert_eq!(group.epoch(), 1);
        group.change_password("new-secret".into());
        assert_eq!(group.epoch(), 2);
        // Новый пароль действует после смены.
        group.join("bob".into(), "new-secret").expect("join");
    }

    #[test]
    fn invite_serializes_with_all_fields() {
        let invite = GroupInvite {
            group_id: "group-1".into(),
            invite_token: "token".into(),
            epoch: 3,
        };
        let json = serde_json::to_string(&invite).expect("serialize");
        assert!(json.contains("\"group_id\":\"group-1\""));
        assert!(json.contains("\"invite_token\":\"token\""));
        assert!(json.contains("\"epoch\":3"));
    }
}
