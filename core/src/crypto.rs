//! Криптография mesh-пакетов (спецификация v2.1, раздел 7).
//!
//! Базовый уровень достаточен (раздел 7): AES-256-GCM для mesh-пакетов,
//! ключ группы выводится из пароля группы и эпохи ключа (разделы 3, 7).
//!
//! ## Вывод ключа
//!
//! [`derive_group_key`] — PBKDF2-HMAC-SHA256 с 100 000 итераций:
//!
//! - пароль — пароль группы (раздел 3);
//! - соль — `roy-group-key-v1:<group_id>:<epoch>` (привязка к группе и эпохе:
//!   ротация пароля/состава меняет эпоху, следовательно и ключ);
//! - результат — 32 байта (AES-256).
//!
//! ## Шифрование пакета
//!
//! [`encrypt_message_payload`] шифрует payload [`Message`] через AES-256-GCM:
//!
//! - nonce — 12 случайных байт (getrandom);
//! - AAD — байты `message_id`: шифрпривязан к идентификатору сообщения,
//!   подмена id без ключа делает пакет нечитаемым;
//! - формат: `[nonce (12) || ciphertext || tag (16)]`.
//!
//! [`decrypt_message_payload`] обратен: проверяет тег и AAD, возвращает
//! payload. Ошибки ([`CryptoError`]) — как Plain-enum, чтобы uniffi
//! экспортировал варианты в Kotlin как `enum class` (урок этапа 1:
//! `#[derive(uniffi::Error)]` enum в Kotlin не экспортирует варианты).
//!
//! ## Границы этапа 2
//!
//! DM-шифрование (раздел 7: «DM не читаются ботом; доступ к чужим DM
//! технически невозможен») и синхронизация состояния группы между
//! устройствами — следующий шаг этапа 2. Здесь — базовый AES-GCM для
//! общего чата и вывод ключа.

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use getrandom::fill;
use pbkdf2::{pbkdf2_hmac_array, sha2::Sha256};

use crate::message::Message;

/// Число итераций PBKDF2 (базовый уровень достаточен, раздел 7;
/// 100 000 — OWASP-рекомендация для PBKDF2-HMAC-SHA256).
const PBKDF2_ROUNDS: u32 = 100_000;

/// Длина секрета эпохи группы (32 байта, этап B).
const GROUP_EPOCH_SECRET_LEN: usize = 32;

/// Префикс соли вывода ключа: версионирует схему, чтобы будущая смена
/// алгоритма не смешивалась со старыми ключами.
const KEY_SALT_PREFIX: &str = "roy-group-key-v1";

/// Префикс соли вывода PQ-ключа группы (этап B).
const GROUP_KEY_PQ_SALT_PREFIX: &str = "roy-group-key-pq-v1";

/// Длина nonce AES-GCM (12 байт, стандарт GCM).
const NONCE_LEN: usize = 12;

/// Длина тега аутентификации AES-GCM (16 байт).
const TAG_LEN: usize = 16;

/// Причина отказа криптооперации. Plain-enum: uniffi экспортирует варианты
/// в Kotlin как `enum class` (см. урок `JoinResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CryptoError {
    /// Вывод ключа не удался (внутренняя ошибка PBKDF2).
    KeyDerivation,
    /// Пакет слишком короткий: нет места ни для nonce, ни для тега.
    PacketTooShort,
    /// Невозможно создать AES-GCM из выведенного ключа.
    CipherInit,
    /// Дешифрование не удалось: тег не прошёл проверку (ключ/эпоха не те,
    /// пакет повреждён или подменён).
    DecryptionFailed,
    /// Payload не удалось сериализовать/де.serialизовать.
    Serialization,
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::KeyDerivation => write!(f, "key derivation failed"),
            Self::PacketTooShort => write!(f, "packet too short"),
            Self::CipherInit => write!(f, "cipher init failed"),
            Self::DecryptionFailed => write!(f, "decryption failed: bad tag or key"),
            Self::Serialization => write!(f, "serialization failed"),
        }
    }
}

impl std::error::Error for CryptoError {}

/// Выводит ключ группы из пароля и эпохи (разделы 3, 7).
///
/// Соль привязывает ключ к группе и эпохе: другой group_id или epoch —
/// другой ключ. Ротация пароля/состава меняет эпоху, следовательно и ключ.
///
/// Возвращает ключ как `Vec<u8>` (32 байта) — uniffi 0.33 не экспортирует
/// `[u8; 32]` (массивы фиксированной длины не маппятся в Kotlin).
#[uniffi::export]
pub fn derive_group_key(group_id: &str, epoch: u32, password: &str) -> Vec<u8> {
    let salt = format!("{KEY_SALT_PREFIX}:{group_id}:{epoch}");
    pbkdf2_hmac_array::<Sha256, 32>(password.as_bytes(), salt.as_bytes(), PBKDF2_ROUNDS).to_vec()
}

/// Шифрует payload сообщения ключом группы (раздел 7: AES-GCM).
///
/// Формат результата: `[nonce (12) || ciphertext || tag (16)]`.
/// AAD — байты `message_id`: пакет привязан к идентификатору сообщения.
#[uniffi::export]
pub fn encrypt_message_payload(message: &Message, key: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::CipherInit)?;

    let mut nonce = [0u8; NONCE_LEN];
    fill(&mut nonce).map_err(|_| CryptoError::CipherInit)?;

    let aad = message.id.as_bytes();
    let payload = Payload {
        msg: &message.payload,
        aad,
    };
    let nonce = Nonce::try_from(&nonce[..]).map_err(|_| CryptoError::CipherInit)?;
    let ciphertext = cipher
        .encrypt(&nonce, payload)
        .map_err(|_| CryptoError::CipherInit)?;

    let mut packet = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&ciphertext);
    Ok(packet)
}

/// Дешифрует payload сообщения (обратна [`encrypt_message_payload`]).
///
/// Проверяет тег и AAD (`message_id`). [`CryptoError::DecryptionFailed`] —
/// пакет не аутентичен (ключ/эпоха не те, повреждение или подмена).
#[uniffi::export]
pub fn decrypt_message_payload(
    packet: &[u8],
    message_id: &str,
    key: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if packet.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::PacketTooShort);
    }
    let (nonce_bytes, ciphertext) = packet.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::CipherInit)?;
    let aad = message_id.as_bytes();
    let payload = Payload {
        msg: ciphertext,
        aad,
    };
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| CryptoError::CipherInit)?;
    cipher
        .decrypt(&nonce, payload)
        .map_err(|_| CryptoError::DecryptionFailed)
}

/// Выводит ключ DM для пары участников (раздел 7: «доступ к чужим DM
/// технически невозможен»).
///
/// Соль привязывает ключ к группе, эпохе и паре участников: другая пара —
/// другой ключ. Ключ одинаков для (A→B) и (B→A) (пары симметричны).
///
/// Возвращает ключ как `Vec<u8>` (32 байта) — см. [`derive_group_key`].
#[uniffi::export]
pub fn derive_dm_key(
    group_id: &str,
    epoch: u32,
    password: &str,
    peer_a: &str,
    peer_b: &str,
) -> Vec<u8> {
    let (first, second) = if peer_a <= peer_b {
        (peer_a, peer_b)
    } else {
        (peer_b, peer_a)
    };
    let salt = format!("roy-dm-key-v1:{group_id}:{epoch}:{first}\u{1}{second}");
    pbkdf2_hmac_array::<Sha256, 32>(password.as_bytes(), salt.as_bytes(), PBKDF2_ROUNDS).to_vec()
}

/// Генерирует секрет эпохи группы (этап B, PQ-схема, звезда): 32
/// случайных байта (getrandom).
///
/// Секрет эпохи — общий PQ-материал группы: он доставляется каждому
/// участнику зашифрованным под его ML-KEM публичный ключ
/// ([`wrap_group_secret_for_member`]), а групповой ключ выводится из
/// `(password, secret)` ([`derive_group_key_pq`]).
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если getrandom недоступен.
#[uniffi::export]
pub fn generate_group_epoch_secret() -> Result<Vec<u8>, CryptoError> {
    let mut secret = vec![0u8; GROUP_EPOCH_SECRET_LEN];
    fill(&mut secret).map_err(|_| CryptoError::KeyDerivation)?;
    Ok(secret)
}

/// Выводит **PQ-ключ группы** из пароля и секрета эпохи (этап B).
///
/// `group_key` = PBKDF2(password || pq_secret,
/// salt="roy-group-key-pq-v1:{group_id}:{epoch}"). Секрет эпохи делает
/// ключ группы независимым от классического [`derive_group_key`]: у старой
/// и новой схемы разные соли и разный вход, ключи не пересекаются.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если pq_secret невалидной длины
/// (не 32 байта).
#[uniffi::export]
pub fn derive_group_key_pq(
    password: &str,
    group_id: &str,
    epoch: u32,
    pq_secret: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if pq_secret.len() != GROUP_EPOCH_SECRET_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let salt = format!("{GROUP_KEY_PQ_SALT_PREFIX}:{group_id}:{epoch}");
    let mut material = Vec::with_capacity(password.len() + GROUP_EPOCH_SECRET_LEN);
    material.extend_from_slice(password.as_bytes());
    material.extend_from_slice(pq_secret);
    Ok(pbkdf2_hmac_array::<Sha256, 32>(&material, salt.as_bytes(), PBKDF2_ROUNDS).to_vec())
}

/// Упаковывает секрет эпохи для участника группы (этап B, звезда):
/// AES-256-GCM под **ML-KEM общим секретом** участника (32 байта — готовый
/// AES-256 ключ; участник знает его только после дешифровки ciphertext
/// своим приватным ML-KEM ключом).
///
/// Формат: `[nonce (12) || ciphertext || tag (16)]`. AAD привязывает
/// пакет к группе и эпохе: пакет другой группы/эпохи не пройдёт проверку.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если секрет или ключ участника
/// невалидной длины; [`CryptoError::CipherInit`] — если AES-GCM не
/// инициализируется.
#[uniffi::export]
pub fn wrap_group_secret_for_member(
    secret: &[u8],
    member_shared_secret: &[u8],
    group_id: &str,
    epoch: u32,
) -> Result<Vec<u8>, CryptoError> {
    if secret.len() != GROUP_EPOCH_SECRET_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if member_shared_secret.len() != GROUP_EPOCH_SECRET_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let cipher =
        Aes256Gcm::new_from_slice(member_shared_secret).map_err(|_| CryptoError::CipherInit)?;
    let mut nonce = [0u8; NONCE_LEN];
    fill(&mut nonce).map_err(|_| CryptoError::CipherInit)?;
    let aad = format!("roy-group-epoch-wrap-v1:{group_id}:{epoch}");
    let payload = Payload {
        msg: secret,
        aad: aad.as_bytes(),
    };
    let nonce = Nonce::try_from(&nonce[..]).map_err(|_| CryptoError::CipherInit)?;
    let ciphertext = cipher
        .encrypt(&nonce, payload)
        .map_err(|_| CryptoError::CipherInit)?;
    let mut packet = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&ciphertext);
    Ok(packet)
}

/// Распаковывает секрет эпохи участника (обратна
/// [`wrap_group_secret_for_member`]). [`CryptoError::DecryptionFailed`] —
/// пакет не аутентичен (чужой ключ/группа/эпоха, повреждение или подмена).
///
/// # Errors
///
/// [`CryptoError::PacketTooShort`] — пакет короче nonce+tag;
/// [`CryptoError::KeyDerivation`] — ключ участника невалидной длины;
/// [`CryptoError::DecryptionFailed`] — тег не прошёл проверку.
#[uniffi::export]
pub fn unwrap_group_secret_for_member(
    wrapped: &[u8],
    member_shared_secret: &[u8],
    group_id: &str,
    epoch: u32,
) -> Result<Vec<u8>, CryptoError> {
    if wrapped.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::PacketTooShort);
    }
    if member_shared_secret.len() != GROUP_EPOCH_SECRET_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let (nonce_bytes, ciphertext) = wrapped.split_at(NONCE_LEN);
    let cipher =
        Aes256Gcm::new_from_slice(member_shared_secret).map_err(|_| CryptoError::CipherInit)?;
    let aad = format!("roy-group-epoch-wrap-v1:{group_id}:{epoch}");
    let payload = Payload {
        msg: ciphertext,
        aad: aad.as_bytes(),
    };
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| CryptoError::CipherInit)?;
    cipher
        .decrypt(&nonce, payload)
        .map_err(|_| CryptoError::DecryptionFailed)
}

/// Выводит **устройство-специфичный** at-rest ключ DM (этап 17, MLS).
///
/// Ключ выводится из секретного ключа устройства (X25519 secret_key,
/// расшифрованный в RAM из Android Keystore) и публичного ключа
/// устройства (для соли). Ключ **персональный**, не парный: каждый
/// участник шифрует свои DM только своим ключом. Другой участник,
/// получивший БД, **не может** её расшифровать (у него нет device_secret).
///
/// Формула: `PBKDF2(device_secret, salt="roy-dm-at-rest-v1:{device_public_hex}")`.
/// Итерации=100 000 (OWASP), как [`derive_group_key`].
///
/// Отличается от [`derive_dm_key`]: тот выводил ключ из пароля группы
/// (вся группа могла дешифровать чужие DM). Этот — только из личных
/// ключей устройства (Signal-подход для at-rest).
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если device_secret или device_public_key
/// невалидной длины (не 32 байта).
#[uniffi::export]
pub fn derive_dm_at_rest_key(
    device_secret: &[u8],
    device_public_key: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if device_secret.len() != 32 {
        return Err(CryptoError::KeyDerivation);
    }
    if device_public_key.len() != 32 {
        return Err(CryptoError::KeyDerivation);
    }
    // Сооль = публичные байты устройства (hex для читаемости в логах,
    // но бинарно не важно — просто стабильная строка).
    let public_hex: String = device_public_key
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let salt = format!("roy-dm-at-rest-v1:{public_hex}");
    // PBKDF2 с итерациями=100k (OWASP), как derive_group_key.
    Ok(pbkdf2_hmac_array::<Sha256, 32>(device_secret, salt.as_bytes(), PBKDF2_ROUNDS).to_vec())
}

/// Шифрует payload DM ключом пары (AAD — идентификатор пары).
///
/// Формат: `[nonce (12) || ciphertext || tag (16)]`. Decryption без
/// правильного ключа пары невозможен (раздел 7).
#[uniffi::export]
pub fn encrypt_dm_payload(
    payload: &[u8],
    pair_id: &str,
    key: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::CipherInit)?;
    let mut nonce = [0u8; NONCE_LEN];
    fill(&mut nonce).map_err(|_| CryptoError::CipherInit)?;
    let aad = pair_id.as_bytes();
    let payload = Payload { msg: payload, aad };
    let nonce = Nonce::try_from(&nonce[..]).map_err(|_| CryptoError::CipherInit)?;
    let ciphertext = cipher
        .encrypt(&nonce, payload)
        .map_err(|_| CryptoError::CipherInit)?;
    let mut packet = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&ciphertext);
    Ok(packet)
}

/// Дешифрует payload DM (обратна [`encrypt_dm_payload`]).
#[uniffi::export]
pub fn decrypt_dm_payload(
    packet: &[u8],
    pair_id: &str,
    key: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if packet.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::PacketTooShort);
    }
    let (nonce_bytes, ciphertext) = packet.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| CryptoError::CipherInit)?;
    let aad = pair_id.as_bytes();
    let payload = Payload {
        msg: ciphertext,
        aad,
    };
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| CryptoError::CipherInit)?;
    cipher
        .decrypt(&nonce, payload)
        .map_err(|_| CryptoError::DecryptionFailed)
}

/// Шифрует [`Message`] целиком: payload заменяется зашифрованным пакетом,
/// остальные поля (id, sender, recipient, …) остаются открытыми — они нужны
/// mesh-маршрутизации и дедупликации (разделы 2.3, 5.2).
#[uniffi::export]
pub fn encrypt_message(message: &Message, key: &[u8]) -> Result<Message, CryptoError> {
    let packet = encrypt_message_payload(message, key)?;
    let size_bytes = u64::try_from(packet.len()).unwrap_or(u64::MAX);
    Ok(Message {
        payload: packet,
        size_bytes,
        ..message.clone()
    })
}

/// Дешифрует [`Message`], восстановив исходный payload.
#[uniffi::export]
pub fn decrypt_message(message: &Message, key: &[u8]) -> Result<Message, CryptoError> {
    let payload = decrypt_message_payload(&message.payload, &message.id, key)?;
    let size_bytes = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    Ok(Message {
        payload,
        size_bytes,
        ..message.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{MessageType, Priority};

    fn key() -> Vec<u8> {
        derive_group_key("group-1", 0, "secret")
    }

    fn sample() -> Message {
        Message {
            id: "m1".into(),
            sender: "alice".into(),
            recipient: "bob".into(),
            message_type: MessageType::Text,
            priority: Priority::High,
            payload: b"hello mesh".to_vec(),
            size_bytes: 10,
            forwarded_from: None,
        }
    }

    #[test]
    fn derive_key_is_deterministic() {
        assert_eq!(
            derive_group_key("g", 1, "pw"),
            derive_group_key("g", 1, "pw")
        );
    }

    #[test]
    fn derive_key_depends_on_epoch_and_password() {
        assert_ne!(
            derive_group_key("g", 1, "pw"),
            derive_group_key("g", 2, "pw")
        );
        assert_ne!(
            derive_group_key("g", 1, "pw"),
            derive_group_key("g", 1, "other")
        );
        assert_ne!(
            derive_group_key("g", 1, "pw"),
            derive_group_key("h", 1, "pw")
        );
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let msg = sample();
        let packet = encrypt_message_payload(&msg, &key()).expect("encrypt");
        assert_eq!(packet.len(), NONCE_LEN + msg.payload.len() + TAG_LEN);
        let plain = decrypt_message_payload(&packet, &msg.id, &key()).expect("decrypt");
        assert_eq!(plain, msg.payload);
    }

    #[test]
    fn wrong_key_fails_decryption() {
        let msg = sample();
        let packet = encrypt_message_payload(&msg, &key()).expect("encrypt");
        let other = derive_group_key("group-1", 0, "wrong");
        assert_eq!(
            decrypt_message_payload(&packet, &msg.id, &other),
            Err(CryptoError::DecryptionFailed)
        );
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let msg = sample();
        let mut packet = encrypt_message_payload(&msg, &key()).expect("encrypt");
        // Ломаем байт ciphertext (после nonce).
        let idx = NONCE_LEN;
        packet[idx] ^= 0x01;
        assert_eq!(
            decrypt_message_payload(&packet, &msg.id, &key()),
            Err(CryptoError::DecryptionFailed)
        );
    }

    #[test]
    fn wrong_aad_message_id_fails() {
        let msg = sample();
        let packet = encrypt_message_payload(&msg, &key()).expect("encrypt");
        // Дешифруем с другим message_id (AAD не совпадает).
        assert_eq!(
            decrypt_message_payload(&packet, "other-id", &key()),
            Err(CryptoError::DecryptionFailed)
        );
    }

    #[test]
    fn packet_too_short_rejected() {
        assert_eq!(
            decrypt_message_payload(&[0u8; 10], "m1", &key()),
            Err(CryptoError::PacketTooShort)
        );
    }

    #[test]
    fn encrypt_message_keeps_metadata() {
        let msg = sample();
        let enc = encrypt_message(&msg, &key()).expect("encrypt");
        assert_eq!(enc.id, msg.id);
        assert_eq!(enc.sender, msg.sender);
        assert_eq!(enc.recipient, msg.recipient);
        assert_ne!(enc.payload, msg.payload);
        let dec = decrypt_message(&enc, &key()).expect("decrypt");
        assert_eq!(dec.payload, msg.payload);
    }

    #[test]
    fn dm_key_is_pair_symmetric() {
        // Ключ (alice→bob) == ключ (bob→alice).
        assert_eq!(
            derive_dm_key("g", 0, "pw", "alice", "bob"),
            derive_dm_key("g", 0, "pw", "bob", "alice")
        );
    }

    #[test]
    fn dm_key_depends_on_pair() {
        assert_ne!(
            derive_dm_key("g", 0, "pw", "alice", "bob"),
            derive_dm_key("g", 0, "pw", "alice", "carol")
        );
    }

    #[test]
    fn dm_encrypt_decrypt_roundtrip() {
        let key = derive_dm_key("g", 0, "pw", "alice", "bob");
        let pair = "alice\u{1}bob";
        let packet = encrypt_dm_payload(b"secret dm", pair, &key).expect("encrypt");
        let plain = decrypt_dm_payload(&packet, pair, &key).expect("decrypt");
        assert_eq!(plain, b"secret dm");
    }

    #[test]
    fn dm_wrong_pair_key_fails() {
        let key = derive_dm_key("g", 0, "pw", "alice", "bob");
        let other = derive_dm_key("g", 0, "pw", "alice", "carol");
        let pair = "alice\u{1}bob";
        let packet = encrypt_dm_payload(b"secret", pair, &key).expect("encrypt");
        assert_eq!(
            decrypt_dm_payload(&packet, pair, &other),
            Err(CryptoError::DecryptionFailed)
        );
    }

    #[test]
    fn group_epoch_secret_is_random_and_correct_length() {
        let a = generate_group_epoch_secret().expect("secret a");
        let b = generate_group_epoch_secret().expect("secret b");
        assert_eq!(a.len(), GROUP_EPOCH_SECRET_LEN);
        assert_eq!(b.len(), GROUP_EPOCH_SECRET_LEN);
        assert_ne!(a, b);
    }

    #[test]
    fn derive_group_key_pq_depends_on_password_and_secret() {
        let secret = vec![0x11u8; GROUP_EPOCH_SECRET_LEN];
        let base = derive_group_key_pq("pw", "g", 1, &secret).expect("key");
        assert_eq!(base.len(), 32);
        assert_ne!(
            base,
            derive_group_key_pq("other", "g", 1, &secret).expect("key")
        );
        assert_ne!(
            base,
            derive_group_key_pq("pw", "g", 2, &secret).expect("key")
        );
        assert_ne!(
            base,
            derive_group_key_pq("pw", "h", 1, &secret).expect("key")
        );
        let other_secret = vec![0x22u8; GROUP_EPOCH_SECRET_LEN];
        assert_ne!(
            base,
            derive_group_key_pq("pw", "g", 1, &other_secret).expect("key")
        );
        // PQ-ключ не совпадает с классическим ключом группы.
        assert_ne!(base, derive_group_key("g", 1, "pw"));
        // Невалидная длина секрета — ошибка.
        assert!(derive_group_key_pq("pw", "g", 1, &[0u8; 16]).is_err());
    }

    #[test]
    fn wrap_unwrap_group_secret_roundtrip() {
        let secret = generate_group_epoch_secret().expect("secret");
        let member_key = vec![0x77u8; GROUP_EPOCH_SECRET_LEN];
        let wrapped =
            wrap_group_secret_for_member(&secret, &member_key, "g", 3).expect("wrap");
        assert_eq!(wrapped.len(), NONCE_LEN + secret.len() + TAG_LEN);
        let unwrapped =
            unwrap_group_secret_for_member(&wrapped, &member_key, "g", 3).expect("unwrap");
        assert_eq!(unwrapped, secret);
    }

    #[test]
    fn wrap_group_secret_wrong_key_or_epoch_fails() {
        let secret = generate_group_epoch_secret().expect("secret");
        let member_key = vec![0x77u8; GROUP_EPOCH_SECRET_LEN];
        let wrapped =
            wrap_group_secret_for_member(&secret, &member_key, "g", 3).expect("wrap");
        // Другой ключ участника.
        let other_key = vec![0x88u8; GROUP_EPOCH_SECRET_LEN];
        assert_eq!(
            unwrap_group_secret_for_member(&wrapped, &other_key, "g", 3),
            Err(CryptoError::DecryptionFailed)
        );
        // Другая эпоха.
        assert_eq!(
            unwrap_group_secret_for_member(&wrapped, &member_key, "g", 4),
            Err(CryptoError::DecryptionFailed)
        );
        // Другая группа.
        assert_eq!(
            unwrap_group_secret_for_member(&wrapped, &member_key, "h", 3),
            Err(CryptoError::DecryptionFailed)
        );
        // Короткий пакет.
        assert_eq!(
            unwrap_group_secret_for_member(&[0u8; 10], &member_key, "g", 3),
            Err(CryptoError::PacketTooShort)
        );
    }
}
