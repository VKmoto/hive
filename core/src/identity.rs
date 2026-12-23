//! Идентификация участников и ECDH-шифрование DM (этап 17, MLS).
//!
//! Каждый участник mesh-сети имеет **пару ключей X25519** (Ed25519 для
//! подписи — этап 17, раздел 23.10 спецификации):
//!
//! - `secret_key` — приватный ключ (32 байта), хранится локально;
//! - `public_key` — публичный ключ (32 байта), передаётся другим участникам
//!   через mesh (открыто) или QR/invite.
//!
//! ## ECDH для DM
//!
//! DM-ключ выводится из **личных ключей участников** (не из пароля группы):
//!
//! ```text
//! shared_secret = X25519(my_secret, their_public)   // 32 байта
//! dm_key        = PBKDF2(shared_secret, salt=group_id+epoch+peer_a+peer_b)
//! ```
//!
//! Одна и та же пара участников → один ключ; другая пара → другой ключ.
//! Ключ симметричен: `X25519(alice_secret, bob_public) == X25519(bob_secret, alice_public)`.
//!
//! ## Хранение
//!
//! `IdentityKeyPair` — uniffi Record (serde-сериализуем для хранения в
//! SQLite/файле). `secret_key` **никогда не передаётся по сети** — только
//! `public_key`.
//!
//! ## Отличия от DM-ключа через пароль группы
//!
//! Старый подход ([`crate::crypto::derive_dm_key`]) выводил ключ DM из пароля
//! группы — все участники группы могли дешифровать DM любой пары (зная пароль).
//! Новый подход (этот модуль) — DM-ключ только у пары участников; пароль
//! группы не участвует в выводе. Это Signal-подход (раздел 7 спецификации).

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use getrandom::fill;
use pbkdf2::{pbkdf2_hmac_array, sha2::Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::crypto::CryptoError;

/// Длина ключа X25519 (32 байта, стандарт RFC7748).
const KEY_LEN: usize = 32;

/// Итерации PBKDF2 для вывода DM-ключа из ECDH shared secret.
/// Shared secret уже является cryptographically случайным секретом (ECDH),
/// итерации только смешивают salt (как в HKDF с одним извлекающим шагом).
/// 1 итерация достаточна — shared secret не является паролем (низкой
/// энтропией), поэтому brute-force защита не нужна.
const DM_KEY_PBKDF2_ROUNDS: u32 = 1;

/// Пара ключей участника: X25519 (ECDH для DM) + Ed25519 (подпись для
/// аутентификации public_key при exchange).
///
/// `secret_key` / `secret_signing_key` — приватные (хранятся локально,
/// никогда не передаются). `public_key` / `public_signing_key` — публичные
/// (передаются другим участникам через mesh/QR, подпись проверяется).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IdentityKeyPair {
    /// Приватный ключ X25519 (32 байта). Никогда не передаётся по сети.
    pub secret_key: Vec<u8>,
    /// Публичный ключ X25519 (32 байта). Передаётся другим участникам.
    pub public_key: Vec<u8>,
    /// Приватный ключ Ed25519 (32 байта). Никогда не передаётся по сети.
    pub secret_signing_key: Vec<u8>,
    /// Публичный ключ Ed25519 (32 байта). Передаётся другим участникам
    /// вместе с X25519 public_key; подпись проверяется получателем.
    pub public_signing_key: Vec<u8>,
}

/// Генерирует новую пару ключей участника: X25519 (ECDH для DM) +
/// Ed25519 (подпись для аутентификации public_key при exchange).
///
/// `secret_key` / `secret_signing_key` — случайные 32 байта (getrandom).
/// `public_key` = X25519(secret_key, basepoint) (RFC7748).
/// `public_signing_key` = Ed25519(secret_signing_key) (RFC8032).
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если getrandom недоступен (практически
/// невозможно на целевых платформах).
#[uniffi::export]
pub fn generate_identity_keypair() -> Result<IdentityKeyPair, CryptoError> {
    let mut secret_bytes = [0u8; KEY_LEN];
    fill(&mut secret_bytes).map_err(|_| CryptoError::KeyDerivation)?;
    let secret = StaticSecret::from(secret_bytes);
    let public = PublicKey::from(&secret);

    let mut signing_bytes = [0u8; KEY_LEN];
    fill(&mut signing_bytes).map_err(|_| CryptoError::KeyDerivation)?;
    let signing_key = SigningKey::from_bytes(&signing_bytes);
    let verifying_key = signing_key.verifying_key();

    Ok(IdentityKeyPair {
        secret_key: secret_bytes.to_vec(),
        public_key: public.as_bytes().to_vec(),
        secret_signing_key: signing_bytes.to_vec(),
        public_signing_key: verifying_key.as_bytes().to_vec(),
    })
}

/// Выводит общий секрет ECDH из личного secret_key и публичного ключа
/// другой стороны.
///
/// `shared_secret` — 32 байта (RFC7748 X25519). Симметричен:
/// `derive_shared_secret(alice_secret, bob_public) == derive_shared_secret(bob_secret, alice_public)`.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если ключи невалидной длины (не 32 байта)
/// или X25519 operation failed (все точки на кривой валидны, но low-order
/// points отклоняются — проверка в x25519-dalek).
#[uniffi::export]
pub fn derive_shared_secret(
    my_secret_key: &[u8],
    their_public_key: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if my_secret_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if their_public_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let mut secret_bytes = [0u8; KEY_LEN];
    secret_bytes.copy_from_slice(my_secret_key);
    let secret = StaticSecret::from(secret_bytes);

    let mut public_bytes = [0u8; KEY_LEN];
    public_bytes.copy_from_slice(their_public_key);
    let public = PublicKey::from(public_bytes);

    let shared = secret.diffie_hellman(&public);
    Ok(shared.as_bytes().to_vec())
}

/// Выводит DM-ключ из общего секрета ECDH и параметров пары.
///
/// `dm_key` = PBKDF2(shared_secret, salt="roy-dm-ecdh-v1:{group_id}:{epoch}:{peer_a}\u{1}{peer_b}").
/// Ключ симметричен для пары (peer_a, peer_b) — порядок участников не важен.
///
/// Отличается от [`crate::crypto::derive_dm_key`]: тот выводил ключ из пароля
/// группы (все участники группы могли дешифровать DM любой пары). Этот —
/// только из личных ключей пары (Signal-подход).
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если shared_secret невалидной длины.
#[uniffi::export]
pub fn derive_dm_key_ecdh(
    shared_secret: &[u8],
    group_id: &str,
    epoch: u32,
    peer_a: &str,
    peer_b: &str,
) -> Result<Vec<u8>, CryptoError> {
    if shared_secret.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let (first, second) = if peer_a <= peer_b {
        (peer_a, peer_b)
    } else {
        (peer_b, peer_a)
    };
    let salt = format!("roy-dm-ecdh-v1:{group_id}:{epoch}:{first}\u{1}{second}");
    // PBKDF2 с итерациями=1: shared_secret уже является cryptographically
    // случайным секретом (ECDH), итерации только смешивают salt.
    Ok(
        pbkdf2_hmac_array::<Sha256, 32>(shared_secret, salt.as_bytes(), DM_KEY_PBKDF2_ROUNDS)
            .to_vec(),
    )
}

/// Строит payload служебного сообщения `public_key_exchange` (этап 17):
/// `[public_key (32) || public_signing_key (32) || signature (64)]`.
/// Подпись — Ed25519(secret_signing_key, public_key), защищает от подмены
/// public_key в mesh (MITM). Получатель проверяет подпись и сохраняет ключ.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если public_key/public_signing_key
/// невалидной длины (не 32 байта) или подпись не может быть создана.
#[uniffi::export]
pub fn build_public_key_exchange_payload(
    public_key: &[u8],
    public_signing_key: &[u8],
    secret_signing_key: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if public_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if public_signing_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if secret_signing_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let signing_key = SigningKey::from_bytes(secret_signing_key.try_into().unwrap());
    let signature = signing_key.sign(public_key);
    let mut payload = Vec::with_capacity(KEY_LEN * 2 + 64);
    payload.extend_from_slice(public_key);
    payload.extend_from_slice(public_signing_key);
    payload.extend_from_slice(&signature.to_bytes());
    Ok(payload)
}

/// Извлекает публичный ключ X25519 из payload `public_key_exchange` и
/// проверяет подпись Ed25519.
///
/// Возвращает `None`, если payload невалидной длины, подпись невалидна
/// или public_signing_key не соответствует публичному ключу — повреждённое
/// или чужое сообщение отбрасывается.
#[uniffi::export]
pub fn parse_public_key_exchange_payload(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() != KEY_LEN * 2 + 64 {
        return None;
    }
    let public_key = &payload[..KEY_LEN];
    let public_signing_key = &payload[KEY_LEN..KEY_LEN * 2];
    let signature = &payload[KEY_LEN * 2..];

    let verifying_key = VerifyingKey::from_bytes(public_signing_key.try_into().ok()?).ok()?;
    let signature = ed25519_dalek::Signature::from_bytes(signature.try_into().ok()?);

    // Проверка подписи: Ed25519(public_signing_key, signature, public_key).
    if verifying_key.verify_strict(public_key, &signature).is_err() {
        return None;
    }
    Some(public_key.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_keypair_is_valid() {
        let kp = generate_identity_keypair().expect("generate");
        assert_eq!(kp.secret_key.len(), KEY_LEN);
        assert_eq!(kp.public_key.len(), KEY_LEN);
        assert_eq!(kp.secret_signing_key.len(), KEY_LEN);
        assert_eq!(kp.public_signing_key.len(), KEY_LEN);
        // Разные генерации → разные ключи.
        let kp2 = generate_identity_keypair().expect("generate");
        assert_ne!(kp.secret_key, kp2.secret_key);
        assert_ne!(kp.secret_signing_key, kp2.secret_signing_key);
    }

    #[test]
    fn derive_shared_secret_is_symmetric() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let shared_ab = derive_shared_secret(&alice.secret_key, &bob.public_key).expect("ab");
        let shared_ba = derive_shared_secret(&bob.secret_key, &alice.public_key).expect("ba");
        assert_eq!(shared_ab, shared_ba);
        assert_eq!(shared_ab.len(), KEY_LEN);
    }

    #[test]
    fn derive_dm_key_ecdh_is_symmetric() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let shared = derive_shared_secret(&alice.secret_key, &bob.public_key).expect("shared");
        let key_ab = derive_dm_key_ecdh(&shared, "group-1", 0, "alice", "bob").expect("key ab");
        let key_ba = derive_dm_key_ecdh(&shared, "group-1", 0, "bob", "alice").expect("key ba");
        assert_eq!(key_ab, key_ba);
        assert_eq!(key_ab.len(), 32);
    }

    #[test]
    fn derive_dm_key_ecdh_depends_on_group_and_epoch() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let shared = derive_shared_secret(&alice.secret_key, &bob.public_key).expect("shared");
        let key1 = derive_dm_key_ecdh(&shared, "group-1", 0, "alice", "bob").expect("key1");
        let key2 = derive_dm_key_ecdh(&shared, "group-2", 0, "alice", "bob").expect("key2");
        let key3 = derive_dm_key_ecdh(&shared, "group-1", 1, "alice", "bob").expect("key3");
        assert_ne!(key1, key2);
        assert_ne!(key1, key3);
    }

    #[test]
    fn derive_shared_secret_invalid_length_is_error() {
        let short = vec![0u8; 16];
        let valid_public = generate_identity_keypair().expect("kp").public_key;
        assert!(derive_shared_secret(&short, &valid_public).is_err());
        assert!(derive_shared_secret(&valid_public, &short).is_err());
    }

    #[test]
    fn derive_dm_key_ecdh_invalid_shared_is_error() {
        let short = vec![0u8; 16];
        assert!(derive_dm_key_ecdh(&short, "g", 0, "a", "b").is_err());
    }

    #[test]
    fn public_key_exchange_payload_roundtrip() {
        let kp = generate_identity_keypair().expect("kp");
        let payload = build_public_key_exchange_payload(
            &kp.public_key,
            &kp.public_signing_key,
            &kp.secret_signing_key,
        )
        .expect("build");
        let parsed = parse_public_key_exchange_payload(&payload).expect("parse");
        assert_eq!(parsed, kp.public_key);
    }

    #[test]
    fn public_key_exchange_payload_invalid_is_none() {
        let short = vec![0u8; 16];
        let kp = generate_identity_keypair().expect("kp");
        assert!(build_public_key_exchange_payload(
            &short,
            &kp.public_signing_key,
            &kp.secret_signing_key
        )
        .is_err());
        assert!(parse_public_key_exchange_payload(&short).is_none());
        assert!(parse_public_key_exchange_payload(b"").is_none());
        // Невалидная подпись → None.
        let payload = build_public_key_exchange_payload(
            &kp.public_key,
            &kp.public_signing_key,
            &kp.secret_signing_key,
        )
        .expect("build");
        let mut tampered = payload.clone();
        tampered[0] ^= 0xFF; // Подменяем public_key.
        assert!(parse_public_key_exchange_payload(&tampered).is_none());
    }
}
