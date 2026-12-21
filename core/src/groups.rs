//! Группы, вход и ротация ключей (спецификация v2.1, раздел 3).
//!
//! Вход без аккаунта: обнаружение группы + QR-код + пароль группы.
//! QR содержит: group_id, invite_token, epoch. Пароль группы — общий на
//! группу; используется эпоха ключа. При смене пароля/состава —
//! служебное сообщение group_key_rotate с новой эпохой и ключом
//! (разделы 3, 4.1). Группы до 50 участников.
//!
//! Сам ключевый материал (производные ключи/шифрование) — этап 2 (раздел 7,
//! AES-GCM / ChaCha20-Poly1305); здесь — модель группы и эпохи.
//!
//! Группа экспортируется в Kotlin как uniffi-объект: изменяемое состояние
//! находится под `Mutex` (uniffi-объекты передаются через `Arc`, а `Arc`
//! не даёт изменяемую ссылку) — тот же паттерн, что у [`crate::queue::Outbox`].

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::types::{limits, GroupId, PeerId};

/// Эпоха ключа группы (раздел 3): увеличивается при каждой ротации.
pub type Epoch = u32;

/// Содержимое QR-кода для входа в группу (раздел 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct GroupInvite {
    pub group_id: GroupId,
    pub invite_token: String,
    pub epoch: Epoch,
}

/// Служебное сообщение group_key_rotate (разделы 3, 4.1): новая эпоха.
/// Ключевые материалы добавляются на этапе 2 (раздел 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct KeyRotation {
    pub group_id: GroupId,
    pub epoch: Epoch,
}

/// Причина отказа генерации QR-кода приглашения (раздел 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error)]
pub enum QrError {
    /// Содержимое приглашения не удалось сериализовать.
    Serialize,
    /// Содержимое приглашения не помещается в QR-код.
    TooLong,
}

impl std::fmt::Display for QrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Serialize => write!(f, "failed to serialize invite"),
            Self::TooLong => write!(f, "invite content exceeds QR capacity"),
        }
    }
}

impl std::error::Error for QrError {}

/// Матрица модулей QR-кода: `width × width` булевых значений
/// (true — тёмный модуль), по строкам слева направо.
/// Клиент отрисовывает матрицу на Canvas; PNG-кодирование не требуется.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QrMatrix {
    pub width: u32,
    pub modules: Vec<bool>,
}

/// Причина отказа во входе в группу.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error)]
pub enum JoinError {
    /// Неверный пароль группы.
    WrongPassword,
    /// Группа заполнена: лимит 50 участников (разделы 1.1, 3).
    GroupFull,
}

impl std::fmt::Display for JoinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongPassword => write!(f, "wrong group password"),
            Self::GroupFull => write!(f, "group is full"),
        }
    }
}

impl std::error::Error for JoinError {}

/// Изменяемое состояние группы (внутреннее, под `Mutex`).
#[derive(Debug)]
struct GroupState {
    password: String,
    epoch: Epoch,
    members: HashSet<PeerId>,
}

/// Группа с участниками и текущей эпохой ключа.
#[derive(Debug, uniffi::Object)]
pub struct Group {
    pub id: GroupId,
    state: Mutex<GroupState>,
}

#[uniffi::export]
impl Group {
    /// Создаёт группу с начальным паролем; эпоха начинается с 0.
    #[uniffi::constructor]
    pub fn new(id: GroupId, password: String) -> Arc<Self> {
        Arc::new(Self {
            id,
            state: Mutex::new(GroupState {
                password,
                epoch: 0,
                members: HashSet::new(),
            }),
        })
    }

    /// Идентификатор группы (разделы 2.3, 3). Публичные поля Rust не
    /// переходят через границу FFI — отдельный геттер.
    pub fn group_id(&self) -> GroupId {
        self.id.clone()
    }

    /// Вход по паролю (раздел 3). Возвращает [`JoinError`], если пароль
    /// неверен или группа заполнена.
    pub fn join(&self, peer: PeerId, password: &str) -> Result<(), JoinError> {
        let mut state = self.lock();
        if password != state.password {
            return Err(JoinError::WrongPassword);
        }
        if state.members.len() >= limits::MAX_GROUP_MEMBERS {
            return Err(JoinError::GroupFull);
        }
        state.members.insert(peer);
        Ok(())
    }

    /// Ротация ключа: новая эпоха; отправляется как group_key_rotate
    /// (разделы 3, 4.1).
    pub fn rotate(&self) -> KeyRotation {
        let mut state = self.lock();
        state.epoch += 1;
        KeyRotation {
            group_id: self.id.clone(),
            epoch: state.epoch,
        }
    }

    /// Смена пароля с ротацией эпохи (раздел 3).
    pub fn change_password(&self, new_password: String) -> KeyRotation {
        let mut state = self.lock();
        state.password = new_password;
        state.epoch += 1;
        KeyRotation {
            group_id: self.id.clone(),
            epoch: state.epoch,
        }
    }

    /// Текущая эпоха ключа (раздел 3).
    pub fn epoch(&self) -> Epoch {
        self.lock().epoch
    }

    /// Количество участников. `u64` вместо `usize`: uniffi не экспортирует
    /// `usize` через границу FFI.
    pub fn len(&self) -> u64 {
        self.lock().members.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.lock().members.is_empty()
    }

    pub fn contains(&self, peer: &str) -> bool {
        self.lock().members.contains(peer)
    }

    /// Участники (копия — для границы FFI: итераторы uniffi не экспортируются).
    pub fn members(&self) -> Vec<PeerId> {
        self.lock().members.iter().cloned().collect()
    }
}

impl Group {
    /// Берёт блокировку состояния; паника только если другой поток уже
    /// паниковал внутри критической секции (отравление мьютекса).
    fn lock(&self) -> std::sync::MutexGuard<'_, GroupState> {
        self.state.lock().expect("mutex не отравлен")
    }
}

/// Создаёт [`GroupInvite`] с уникальным invite_token (раздел 3).
/// QR-код для входа в группу содержит: group_id, invite_token, epoch.
/// invite_token уникален: nanos + счётчик вызовов.
/// TODO(этап 2): заменить на криптостойкий токен при подключении
/// криптографии (spec §7).
pub fn create_invite(group_id: &str, epoch: u32) -> GroupInvite {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    static INVITE_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = INVITE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let invite_token = format!("invite-{}-{}-{seq}", group_id, nanos);
    GroupInvite {
        group_id: group_id.to_owned(),
        invite_token,
        epoch,
    }
}

/// Генерирует QR-код для [`GroupInvite`] (раздел 3): матрица модулей.
/// Содержимое: JSON с полями group_id, invite_token, epoch.
pub fn generate_invite_qr(invite: &GroupInvite) -> Result<QrMatrix, QrError> {
    let payload = serde_json::to_string(invite).map_err(|_| QrError::Serialize)?;
    let code = qrcode::QrCode::new(payload.as_bytes()).map_err(|_| QrError::TooLong)?;
    let width = code.width() as u32;
    let mut modules = Vec::with_capacity((width as usize) * (width as usize));
    for y in 0..code.height() {
        for x in 0..code.width() {
            modules.push(code.get(x, y));
        }
    }
    Ok(QrMatrix { width, modules })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> Arc<Group> {
        Group::new("group-1".into(), "secret".into())
    }

    #[test]
    fn join_with_correct_password() {
        let group = group();
        assert!(group.is_empty());
        group.join("alice".into(), "secret").expect("join");
        assert_eq!(group.len(), 1);
        assert!(group.contains("alice"));
    }

    #[test]
    fn join_with_wrong_password() {
        let group = group();
        let err = group.join("alice".into(), "wrong").expect_err("must fail");
        assert_eq!(err, JoinError::WrongPassword);
        assert!(group.is_empty());
    }

    #[test]
    fn group_fills_up_to_limit() {
        let group = group();
        for i in 0..limits::MAX_GROUP_MEMBERS {
            group
                .join(format!("peer-{i}"), "secret")
                .expect("join within limit");
        }
        assert_eq!(group.len(), limits::MAX_GROUP_MEMBERS as u64);
        let err = group
            .join("peer-extra".into(), "secret")
            .expect_err("must be full");
        assert_eq!(err, JoinError::GroupFull);
    }

    #[test]
    fn rotate_increments_epoch() {
        let group = group();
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

    #[test]
    fn create_invite_has_unique_token() {
        let invite1 = create_invite("group-1", 0);
        let invite2 = create_invite("group-1", 0);
        assert_eq!(invite1.group_id, "group-1");
        assert_eq!(invite1.epoch, 0);
        // Разные вызовы — разные токены (nanos timestamp).
        assert_ne!(invite1.invite_token, invite2.invite_token);
    }

    #[test]
    fn generate_invite_qr_matrix_matches_width() {
        let invite = create_invite("group-1", 5);
        let qr = generate_invite_qr(&invite).expect("QR generation");
        assert!(qr.width > 0);
        assert_eq!(qr.modules.len(), (qr.width as usize) * (qr.width as usize));
        // Угловой finder-паттерн: модуль (0, 0) тёмный.
        assert!(qr.modules[0]);
    }
}
