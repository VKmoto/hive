//! Sender Keys (этап 17, spec §23.10 п.3): групповое E2EE через
//! per-sender симметричные ключи с ML-KEM-звездой для дистрибуции.
//!
//! ## Модель (минимальный путь, без TreeKEM)
//!
//! Каждый участник группы генерирует свой **sender key** — 32-байтный
//! симметричный ключ (getrandom). Sender key distributes остальным
//! участникам через **ML-KEM звезда**: отправитель инкапсулирует общий
//! секрет под ML-KEM public key получателя и шифрует sender key под этот
//! общий секрет (AES-256-GCM, как [`crate::crypto::wrap_group_secret_for_member`]).
//! Получатель дешифрует sender key своим ML-KEM secret seed.
//!
//! ## Шифрование сообщений
//!
//! Отправитель шифрует payload своим sender key (AES-256-GCM, AAD =
//! `message_id`). Получатель берёт sender key отправителя из хранилища
//! ([`SenderKeysStore`]) и расшифровывает.
//!
//! ## Rekey (при смене состава)
//!
//! При membership-событии (join/leave/remove с кворумом majority) каждый
//! участник генерирует новый sender key и ре-дистрибутирует его звезда-
//! дистрибуцией новым/существующим участникам. Старый sender key
//! уничтожается (forward secrecy: бывший участник не знает новый ключ).
//!
//! ## Отличие от group key (этап 2)
//!
//! Раньше все сообщения шифровались **одним** групповым ключом
//! (`derive_group_key` из пароля). Sender Keys — per-sender: ключ
//! отправителя, скомпрометированный sender key одного участника не
//! раскрывает сообщения других. Групповой ключ уходит из чата (полный
//! переход, решение пользователя).

use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use getrandom::fill;

use crate::crypto::CryptoError;

/// Длина sender key / ML-KEM shared secret: 32 байта (AES-256 ключ).
const SENDER_KEY_LEN: usize = 32;
/// Длина nonce AES-GCM: 12 байт.
const NONCE_LEN: usize = 12;
/// Длина тега AES-GCM: 16 байт.
const TAG_LEN: usize = 16;
/// Префикс домена для AAD упаковки sender key (аналог epoch-wrap).
const SENDER_KEY_WRAP_PREFIX: &[u8] = b"roy-sender-key-wrap-v1";

/// Ошибка Sender Keys. Реализует `std::error::Error` и `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum SenderKeysError {
    /// Ошибка криптографии (AES-GCM, ML-KEM).
    Crypto(String),
    /// Пакет слишком короткий (nonce+tag).
    PacketTooShort,
    /// Sender key невалидной длины.
    InvalidKeyLength,
}

impl std::fmt::Display for SenderKeysError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SenderKeysError::Crypto(msg) => write!(f, "sender keys crypto error: {msg}"),
            SenderKeysError::PacketTooShort => write!(f, "sender key packet too short"),
            SenderKeysError::InvalidKeyLength => write!(f, "invalid sender key length"),
        }
    }
}

impl std::error::Error for SenderKeysError {}

impl From<CryptoError> for SenderKeysError {
    fn from(e: CryptoError) -> Self {
        SenderKeysError::Crypto(e.to_string())
    }
}

/// Генерирует sender key участника: 32 случайных байта (getrandom).
///
/// # Errors
///
/// [`SenderKeysError::Crypto`] — если getrandom недоступен.
#[uniffi::export]
pub fn generate_sender_key() -> Result<Vec<u8>, SenderKeysError> {
    let mut key = vec![0u8; SENDER_KEY_LEN];
    fill(&mut key).map_err(|_| SenderKeysError::Crypto("getrandom failed".into()))?;
    Ok(key)
}

/// Упаковывает sender key для участника группы (ML-KEM звезда): AES-256-GCM
/// под **ML-KEM общим секретом** получателя (32 байта — готовый AES-256 ключ;
/// получатель знает его только после дешифровки ML-KEM ciphertext своим
/// приватным seed).
///
/// `sender_key` — 32-байтный sender key отправителя; `member_shared_secret`
/// — ML-KEM общий секрет получателя (результат [`crate::post_quantum::ml_kem_encapsulate`]);
/// `group_id` — идентификатор группы (привязка AAD). Возвращает
/// `[nonce (12) || ciphertext || tag (16)]`.
///
/// AAD = `roy-sender-key-wrap-v1:{group_id}` — пакет другой группы не
/// пройдёт проверку.
///
/// # Errors
///
/// [`SenderKeysError::InvalidKeyLength`] — sender key или shared secret не
/// 32 байта; [`SenderKeysError::Crypto`] — ошибка AES-GCM.
#[uniffi::export]
pub fn wrap_sender_key_for_member(
    sender_key: &[u8],
    member_shared_secret: &[u8],
    group_id: &str,
) -> Result<Vec<u8>, SenderKeysError> {
    if sender_key.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    if member_shared_secret.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }

    let cipher = Aes256Gcm::new_from_slice(member_shared_secret)
        .map_err(|_| SenderKeysError::Crypto("cipher init".into()))?;
    let mut nonce = [0u8; NONCE_LEN];
    fill(&mut nonce).map_err(|_| SenderKeysError::Crypto("getrandom failed".into()))?;
    let aad = format!("{}:{}", String::from_utf8_lossy(SENDER_KEY_WRAP_PREFIX), group_id);
    let payload = Payload {
        msg: sender_key,
        aad: aad.as_bytes(),
    };
    let nonce = Nonce::try_from(&nonce[..]).map_err(|_| SenderKeysError::Crypto("nonce".into()))?;
    let ciphertext = cipher
        .encrypt(&nonce, payload)
        .map_err(|_| SenderKeysError::Crypto("encrypt failed".into()))?;

    let mut packet = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&ciphertext);
    Ok(packet)
}

/// Распаковывает sender key участника (обратна [`wrap_sender_key_for_member`]).
///
/// `wrapped` — пакет из [`wrap_sender_key_for_member`]; `member_shared_secret`
/// — ML-KEM общий секрет получателя (результат дешифровки ML-KEM ciphertext
/// своим приватным seed через [`crate::post_quantum::ml_kem_decapsulate`]);
/// `group_id` — группа. Возвращает sender key (32 байта).
///
/// # Errors
///
/// [`SenderKeysError::PacketTooShort`] — пакет короче nonce+tag;
/// [`SenderKeysError::InvalidKeyLength`] — shared secret не 32 байта;
/// [`SenderKeysError::Crypto`] — тег не прошёл проверку (чужой ключ/группа).
#[uniffi::export]
pub fn unwrap_sender_key_for_member(
    wrapped: &[u8],
    member_shared_secret: &[u8],
    group_id: &str,
) -> Result<Vec<u8>, SenderKeysError> {
    if wrapped.len() < NONCE_LEN + TAG_LEN {
        return Err(SenderKeysError::PacketTooShort);
    }
    if member_shared_secret.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }

    let (nonce_bytes, ciphertext) = wrapped.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(member_shared_secret)
        .map_err(|_| SenderKeysError::Crypto("cipher init".into()))?;
    let aad = format!("{}:{}", String::from_utf8_lossy(SENDER_KEY_WRAP_PREFIX), group_id);
    let payload = Payload {
        msg: ciphertext,
        aad: aad.as_bytes(),
    };
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| SenderKeysError::Crypto("nonce".into()))?;
    cipher
        .decrypt(&nonce, payload)
        .map_err(|_| SenderKeysError::Crypto("decrypt failed".into()))
}

/// Шифрует payload сообщения sender key'ом отправителя (AES-256-GCM).
///
/// Формат: `[nonce (12) || ciphertext || tag (16)]`. AAD = `message_id`
/// (пакет привязан к идентификатору сообщения).
///
/// # Errors
///
/// [`SenderKeysError::InvalidKeyLength`] — sender key не 32 байта;
/// [`SenderKeysError::Crypto`] — ошибка AES-GCM.
#[uniffi::export]
pub fn encrypt_with_sender_key(
    payload: &[u8],
    message_id: &str,
    sender_key: &[u8],
) -> Result<Vec<u8>, SenderKeysError> {
    if sender_key.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    let cipher = Aes256Gcm::new_from_slice(sender_key)
        .map_err(|_| SenderKeysError::Crypto("cipher init".into()))?;
    let mut nonce = [0u8; NONCE_LEN];
    fill(&mut nonce).map_err(|_| SenderKeysError::Crypto("getrandom failed".into()))?;
    let aad = message_id.as_bytes();
    let payload_obj = Payload { msg: payload, aad };
    let nonce = Nonce::try_from(&nonce[..]).map_err(|_| SenderKeysError::Crypto("nonce".into()))?;
    let ciphertext = cipher
        .encrypt(&nonce, payload_obj)
        .map_err(|_| SenderKeysError::Crypto("encrypt failed".into()))?;

    let mut packet = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    packet.extend_from_slice(&nonce);
    packet.extend_from_slice(&ciphertext);
    Ok(packet)
}

/// Дешифрует payload сообщения sender key'ом отправителя (обратна
/// [`encrypt_with_sender_key`]). Проверяет тег и AAD (`message_id`).
///
/// # Errors
///
/// [`SenderKeysError::PacketTooShort`] — пакет короче nonce+tag;
/// [`SenderKeysError::InvalidKeyLength`] — sender key не 32 байта;
/// [`SenderKeysError::Crypto`] — тег не прошёл проверку (ключ не тот).
#[uniffi::export]
pub fn decrypt_with_sender_key(
    packet: &[u8],
    message_id: &str,
    sender_key: &[u8],
) -> Result<Vec<u8>, SenderKeysError> {
    if packet.len() < NONCE_LEN + TAG_LEN {
        return Err(SenderKeysError::PacketTooShort);
    }
    if sender_key.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    let (nonce_bytes, ciphertext) = packet.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new_from_slice(sender_key)
        .map_err(|_| SenderKeysError::Crypto("cipher init".into()))?;
    let aad = message_id.as_bytes();
    let payload = Payload {
        msg: ciphertext,
        aad,
    };
    let nonce = Nonce::try_from(nonce_bytes).map_err(|_| SenderKeysError::Crypto("nonce".into()))?;
    cipher
        .decrypt(&nonce, payload)
        .map_err(|_| SenderKeysError::Crypto("decrypt failed".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post_quantum::{generate_ml_kem_keypair, ml_kem_encapsulate};

    #[test]
    fn generate_sender_key_length() {
        let key = generate_sender_key().expect("key");
        assert_eq!(key.len(), SENDER_KEY_LEN);
    }

    #[test]
    fn sender_key_roundtrip() {
        let sender_key = generate_sender_key().expect("sender key");
        let kp = generate_ml_kem_keypair().expect("kem keypair");
        // Клиент инкапсулирует общий секрет под public key получателя.
        let encaps = ml_kem_encapsulate(&kp.public_key).expect("encaps");
        let wrapped = wrap_sender_key_for_member(
            &sender_key,
            &encaps.shared_secret,
            "group-1",
        )
        .expect("wrap");
        // Получатель дешифрует общий секрет своим secret seed.
        let shared =
            crate::post_quantum::ml_kem_decapsulate(&kp.secret_seed, &encaps.ciphertext)
                .expect("decaps");
        let unwrapped =
            unwrap_sender_key_for_member(&wrapped, &shared, "group-1").expect("unwrap");
        assert_eq!(sender_key, unwrapped);
    }

    #[test]
    fn sender_key_wrong_group_fails() {
        let sender_key = generate_sender_key().expect("sender key");
        let kp = generate_ml_kem_keypair().expect("kem keypair");
        let encaps = ml_kem_encapsulate(&kp.public_key).expect("encaps");
        let wrapped = wrap_sender_key_for_member(
            &sender_key,
            &encaps.shared_secret,
            "group-1",
        )
        .expect("wrap");
        // Дешифровка под другую группу —fail (AAD не совпадает).
        let result = unwrap_sender_key_for_member(&wrapped, &encaps.shared_secret, "group-2");
        assert!(result.is_err());
    }

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let key = generate_sender_key().expect("key");
        let plaintext = b"hello sender keys".to_vec();
        let packet = encrypt_with_sender_key(&plaintext, "m1", &key).expect("encrypt");
        let decrypted = decrypt_with_sender_key(&packet, "m1", &key).expect("decrypt");
        assert_eq!(plaintext, decrypted);
    }

    #[test]
    fn decrypt_wrong_key_fails() {
        let key1 = generate_sender_key().expect("key1");
        let key2 = generate_sender_key().expect("key2");
        let plaintext = b"secret".to_vec();
        let packet = encrypt_with_sender_key(&plaintext, "m1", &key1).expect("encrypt");
        let result = decrypt_with_sender_key(&packet, "m1", &key2);
        assert!(result.is_err());
    }

    #[test]
    fn decrypt_wrong_message_id_fails() {
        let key = generate_sender_key().expect("key");
        let plaintext = b"secret".to_vec();
        let packet = encrypt_with_sender_key(&plaintext, "m1", &key).expect("encrypt");
        // AAD = message_id: подмена id —fail.
        let result = decrypt_with_sender_key(&packet, "m2", &key);
        assert!(result.is_err());
    }
}
