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

use hmac::digest::KeyInit;
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::types::{limits, GroupId, PeerId};

type HmacSha256 = Hmac<Sha256>;

/// Эпоха ключа группы (раздел 3): увеличивается при каждой ротации.
pub type Epoch = u32;

/// Срок действия приглашения: 10 минут (секунды).
pub const INVITE_TTL_SECONDS: u64 = 600;

/// Домен HMAC для invite_token (разделение доменов, чтобы токен приглашения
/// не пересекался с другими производными ключей).
const INVITE_HMAC_DOMAIN: &[u8] = b"roy-invite-v1";

/// Содержимое QR-кода для входа в группу (раздел 3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct GroupInvite {
    pub group_id: GroupId,
    pub invite_token: String,
    pub epoch: Epoch,
    /// Момент истечения приглашения (unix-время, секунды):
    /// `now_unix + INVITE_TTL_SECONDS` на момент создания.
    pub expires_at: u64,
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

/// Результат входа в группу (раздел 3). Возвращается из [`Group::join`]:
/// plain-enum (не error), чтобы uniffi экспортировал варианты в Kotlin как
/// sealed class с объектами — клиент сопоставляет их напрямую, без
/// разбора сообщений исключений.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum JoinResult {
    /// Вход выполнен.
    Ok,
    /// Неверный пароль группы.
    WrongPassword,
    /// Группа заполнена: лимит 50 участников (разделы 1.1, 3).
    GroupFull,
}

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

    /// Вход по паролю (раздел 3). Возвращает [`JoinResult`]:
    /// [`JoinResult::Ok`] при успехе, иначе причина отказа.
    pub fn join(&self, peer: PeerId, password: &str) -> JoinResult {
        let mut state = self.lock();
        if password != state.password {
            return JoinResult::WrongPassword;
        }
        if state.members.len() >= limits::MAX_GROUP_MEMBERS {
            return JoinResult::GroupFull;
        }
        state.members.insert(peer);
        JoinResult::Ok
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

/// Создаёт [`GroupInvite`] с HMAC-SHA256 invite_token (раздел 3).
/// QR-код для входа в группу содержит: group_id, invite_token, epoch,
/// expires_at. invite_token — hex HMAC-SHA256 (32 байта, 64 hex-символа)
/// под ключом-паролем группы по каноническому сообщению:
/// `b"roy-invite-v1"`, затем length-prefixed (u32 LE + bytes) group_id,
/// затем expires_at (u64 LE). Epoch в proof не входит: приглашение
/// остаётся валидным всю TTL, даже если после первого join случилась
/// ротация эпохи; epoch остаётся в QR как метаданные.
#[uniffi::export]
pub fn create_invite(group_id: &str, epoch: u32, password: &str, now_unix: u64) -> GroupInvite {
    let expires_at = now_unix.saturating_add(INVITE_TTL_SECONDS);
    let invite_token = hmac_invite_token(group_id, expires_at, password);
    GroupInvite {
        group_id: group_id.to_owned(),
        invite_token,
        epoch,
        expires_at,
    }
}

/// Проверяет [`GroupInvite`] по паролю и текущему времени (раздел 3).
///
/// Возвращает `false`, если `now_unix >= expires_at` (приглашение истекло)
/// или invite_token не проходит constant-time проверку HMAC-SHA256
/// (битый hex, длина не 32 байта, неверный пароль, подмена group_id /
/// expires_at / токена). Пустой password технически допустим (UI запрещает).
#[uniffi::export]
pub fn verify_invite(invite: &GroupInvite, password: &str, now_unix: u64) -> bool {
    if now_unix >= invite.expires_at {
        return false;
    }
    verify_invite_proof(invite, password)
}

/// Проверяет HMAC-подлинность приглашения без проверки срока действия.
/// Используется для genesis-события: его proof создан вместе с группой и
/// должен оставаться проверяемым для новых участников и после истечения
/// исходного QR-приглашения. Обычные join всегда проверяются через
/// [`verify_invite`] с TTL 10 минут.
pub(crate) fn verify_invite_proof(invite: &GroupInvite, password: &str) -> bool {
    let Ok(token_bytes) = hex_decode(&invite.invite_token) else {
        return false;
    };
    if token_bytes.len() != 32 {
        return false;
    }
    let Ok(mut mac) = HmacSha256::new_from_slice(password.as_bytes()) else {
        return false;
    };
    invite_message(&invite.group_id, invite.expires_at, &mut mac);
    mac.verify_slice(&token_bytes).is_ok()
}

/// Каноническое сообщение invite-proof: домен-тег, length-prefixed
/// (u32 LE + bytes) group_id и expires_at (u64 LE).
fn invite_message(group_id: &str, expires_at: u64, mac: &mut HmacSha256) {
    mac.update(INVITE_HMAC_DOMAIN);
    mac.update(&(group_id.len() as u32).to_le_bytes());
    mac.update(group_id.as_bytes());
    mac.update(&expires_at.to_le_bytes());
}

/// HMAC-SHA256 invite_token в нижнем регистре hex (64 символа).
fn hmac_invite_token(group_id: &str, expires_at: u64, password: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(password.as_bytes()).expect("HMAC принимает любую длину ключа");
    invite_message(group_id, expires_at, &mut mac);
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Декодирует hex-строку в байты; Err при некорректной длине или
/// не-hex символах.
fn hex_decode(s: &str) -> Result<Vec<u8>, ()> {
    if s.len() % 2 != 0 {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(s.len() / 2);
    let mut iter = s.bytes();
    while let (Some(hi), Some(lo)) = (iter.next(), iter.next()) {
        let hi = (hi as char).to_digit(16).ok_or(())?;
        let lo = (lo as char).to_digit(16).ok_or(())?;
        bytes.push((hi * 16 + lo) as u8);
    }
    Ok(bytes)
}

/// Генерирует QR-код для [`GroupInvite`] (раздел 3): матрица модулей.
/// Содержимое: JSON с полями group_id, invite_token, epoch.
#[uniffi::export]
pub fn generate_invite_qr(invite: &GroupInvite) -> Result<QrMatrix, QrError> {
    let payload = serde_json::to_string(invite).map_err(|_| QrError::Serialize)?;
    let code = qrcode::QrCode::new(payload.as_bytes()).map_err(|_| QrError::TooLong)?;
    let width = code.width() as u32;
    let modules = code
        .to_colors()
        .iter()
        .map(|c| *c == qrcode::types::Color::Dark)
        .collect();
    Ok(QrMatrix { width, modules })
}

/// Строит payload служебного сообщения `group_key_rotate` (разделы 3, 4.1):
/// JSON `{"epoch": N}`. Синхронизация состояния группы между устройствами
/// (этап 2, раздел 7): при ротации ключа отправитель реплицирует новую эпоху;
/// получатель применяет её к [GroupVault] (set_epoch) и выводит новый ключ.
///
/// Возвращает `None`, если эпоху не удалось сериализовать (практически
/// невозможно для u32 — остаётся для единообразия Result API).
#[uniffi::export]
pub fn build_group_key_rotate_payload(epoch: u32) -> Option<Vec<u8>> {
    #[derive(Serialize)]
    struct RotatePayload {
        epoch: u32,
    }
    serde_json::to_vec(&RotatePayload { epoch }).ok()
}

/// Извлекает эпоху из payload служебного сообщения `group_key_rotate`.
/// Возвращает `None`, если payload не является валидным JSON с полем `epoch`.
#[uniffi::export]
pub fn parse_group_key_rotate_payload(payload: &[u8]) -> Option<u32> {
    #[derive(Deserialize)]
    struct RotatePayload {
        epoch: u32,
    }
    serde_json::from_slice::<RotatePayload>(payload)
        .ok()
        .map(|p| p.epoch)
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
        assert_eq!(group.join("alice".into(), "secret"), JoinResult::Ok);
        assert_eq!(group.len(), 1);
        assert!(group.contains("alice"));
    }

    #[test]
    fn join_with_wrong_password() {
        let group = group();
        assert_eq!(
            group.join("alice".into(), "wrong"),
            JoinResult::WrongPassword
        );
        assert!(group.is_empty());
    }

    #[test]
    fn group_fills_up_to_limit() {
        let group = group();
        for i in 0..limits::MAX_GROUP_MEMBERS {
            assert_eq!(
                group.join(format!("peer-{i}"), "secret"),
                JoinResult::Ok,
                "join within limit"
            );
        }
        assert_eq!(group.len(), limits::MAX_GROUP_MEMBERS as u64);
        assert_eq!(
            group.join("peer-extra".into(), "secret"),
            JoinResult::GroupFull
        );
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
        assert_eq!(group.join("bob".into(), "new-secret"), JoinResult::Ok);
    }

    #[test]
    fn invite_serializes_with_all_fields() {
        let invite = GroupInvite {
            group_id: "group-1".into(),
            invite_token: "token".into(),
            epoch: 3,
            expires_at: 1234,
        };
        let json = serde_json::to_string(&invite).expect("serialize");
        assert!(json.contains("\"group_id\":\"group-1\""));
        assert!(json.contains("\"invite_token\":\"token\""));
        assert!(json.contains("\"epoch\":3"));
        assert!(json.contains("\"expires_at\":1234"));
    }

    #[test]
    fn create_invite_token_is_hex64_and_deterministic() {
        let invite1 = create_invite("group-1", 0, "secret", 1_000);
        let invite2 = create_invite("group-1", 0, "secret", 1_000);
        assert_eq!(invite1.group_id, "group-1");
        assert_eq!(invite1.epoch, 0);
        // Детерминированный HMAC: одинаковые входные данные — одинаковый токен.
        assert_eq!(invite1.invite_token, invite2.invite_token);
        // Формат: 64 hex-символа (32 байта HMAC-SHA256).
        assert_eq!(invite1.invite_token.len(), 64);
        assert!(invite1.invite_token.chars().all(|c| c.is_ascii_hexdigit()));
        // expires_at = now_unix + TTL.
        assert_eq!(invite1.expires_at, 1_000 + INVITE_TTL_SECONDS);
        assert_eq!(INVITE_TTL_SECONDS, 600);
    }

    #[test]
    fn create_invite_different_expires_gives_different_token() {
        let a = create_invite("group-1", 0, "secret", 1_000);
        let b = create_invite("group-1", 0, "secret", 1_001);
        assert_eq!(a.expires_at, 1_000 + INVITE_TTL_SECONDS);
        assert_eq!(b.expires_at, 1_001 + INVITE_TTL_SECONDS);
        assert_ne!(a.invite_token, b.invite_token);
        // Другая группа при том же expires_at — другой токен.
        let c = create_invite("group-2", 0, "secret", 1_000);
        assert_eq!(a.expires_at, c.expires_at);
        assert_ne!(a.invite_token, c.invite_token);
    }

    #[test]
    fn verify_invite_valid_until_expiry() {
        let invite = create_invite("group-1", 0, "secret", 1_000);
        // До истечения — валидно.
        assert!(verify_invite(&invite, "secret", 1_000));
        assert!(verify_invite(&invite, "secret", 1_599));
        // Ровно в expires_at — уже невалидно.
        assert!(!verify_invite(&invite, "secret", invite.expires_at));
        // После истечения — невалидно.
        assert!(!verify_invite(&invite, "secret", invite.expires_at + 1));
    }

    #[test]
    fn verify_invite_wrong_password_fails() {
        let invite = create_invite("group-1", 0, "secret", 1_000);
        assert!(!verify_invite(&invite, "wrong", 1_001));
        assert!(!verify_invite(&invite, "", 1_001));
        // Пустой password технически допустим: токен, созданный с пустым
        // паролем, верифицируется пустым паролем.
        let empty = create_invite("group-1", 0, "", 1_000);
        assert!(verify_invite(&empty, "", 1_001));
        assert!(!verify_invite(&empty, "secret", 1_001));
    }

    #[test]
    fn verify_invite_tampered_fields_fail() {
        let invite = create_invite("group-1", 0, "secret", 1_000);
        // Подменённый group_id.
        let mut tampered = invite.clone();
        tampered.group_id = "group-evil".into();
        assert!(!verify_invite(&tampered, "secret", 1_001));
        // Подменённый expires_at (proof привязан к expires_at).
        tampered = invite.clone();
        tampered.expires_at = invite.expires_at + 1;
        assert!(!verify_invite(&tampered, "secret", 1_001));
        // Подменённый invite_token.
        tampered = invite.clone();
        tampered.invite_token = "00".repeat(32);
        assert!(!verify_invite(&tampered, "secret", 1_001));
        // Битый hex / неверная длина — false, без паники.
        tampered = invite.clone();
        tampered.invite_token = "zz".to_owned();
        assert!(!verify_invite(&tampered, "secret", 1_001));
        tampered.invite_token = "ab".to_owned();
        assert!(!verify_invite(&tampered, "secret", 1_001));
        tampered.invite_token = "00".repeat(31);
        assert!(!verify_invite(&tampered, "secret", 1_001));
        tampered.invite_token = String::new();
        assert!(!verify_invite(&tampered, "secret", 1_001));
    }

    #[test]
    fn invite_stays_valid_across_epoch_rotation() {
        // Epoch не входит в proof: приглашение валидно, даже если после
        // первого join случилась ротация эпохи.
        let invite = create_invite("group-1", 0, "secret", 1_000);
        let rotated = GroupInvite {
            epoch: invite.epoch + 1,
            ..invite.clone()
        };
        assert!(verify_invite(&rotated, "secret", 1_001));
    }

    #[test]
    fn generate_invite_qr_matrix_matches_width() {
        let invite = create_invite("group-1", 5, "secret", 1_000);
        let qr = generate_invite_qr(&invite).expect("QR generation");
        assert!(qr.width > 0);
        assert_eq!(qr.modules.len(), (qr.width as usize) * (qr.width as usize));
        // Угловой finder-паттерн: модуль (0, 0) тёмный.
        assert!(qr.modules[0]);
    }

    #[test]
    fn group_key_rotate_payload_roundtrip() {
        let payload = build_group_key_rotate_payload(7).expect("build");
        assert_eq!(parse_group_key_rotate_payload(&payload), Some(7));
    }

    #[test]
    fn group_key_rotate_payload_invalid_is_none() {
        assert_eq!(parse_group_key_rotate_payload(b"not json"), None);
        assert_eq!(parse_group_key_rotate_payload(b"{}"), None);
        assert_eq!(parse_group_key_rotate_payload(b"{\"epoch\":-1}"), None);
    }
}
