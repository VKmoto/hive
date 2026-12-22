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

/// Пара ключей X25519 участника (identity key).
///
/// `secret_key` — приватный (хранится локально, никогда не передаётся).
/// `public_key` — публичный (передаётся другим участникам через mesh/QR).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IdentityKeyPair {
    /// Приватный ключ (32 байта). Никогда не передаётся по сети.
    pub secret_key: Vec<u8>,
    /// Публичный ключ (32 байта). Передаётся другим участникам.
    pub public_key: Vec<u8>,
}

/// Генерирует новую пару ключей X25519 для участника.
///
/// `secret_key` — случайные 32 байта (getrandom).
/// `public_key` = X25519(secret_key, basepoint) (RFC7748).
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
    Ok(IdentityKeyPair {
        secret_key: secret_bytes.to_vec(),
        public_key: public.as_bytes().to_vec(),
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
    Ok(pbkdf2_hmac_array::<Sha256, 32>(
        shared_secret,
        salt.as_bytes(),
        DM_KEY_PBKDF2_ROUNDS,
    )
    .to_vec())
}

/// Строит payload служебного сообщения `public_key_exchange` (этап 17):
/// 32 байта публичного ключа X25519 отправителя. Получатель сохраняет ключ
/// и использует его для вывода DM-секрета через ECDH.
///
/// Payload — сырые байты public_key (без заголовков/JSON): минимальный
/// overhead, ключ уже имеет фиксированную длину 32 байта.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если public_key невалидной длины
/// (не 32 байта).
#[uniffi::export]
pub fn build_public_key_exchange_payload(public_key: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if public_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    Ok(public_key.to_vec())
}

/// Извлекает публичный ключ X25519 из payload `public_key_exchange`.
///
/// Возвращает `None`, если payload невалидной длины (не 32 байта) —
/// повреждённое или чужое сообщение отбрасывается.
#[uniffi::export]
pub fn parse_public_key_exchange_payload(payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() != KEY_LEN {
        return None;
    }
    Some(payload.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_keypair_is_valid() {
        let kp = generate_identity_keypair().expect("generate");
        assert_eq!(kp.secret_key.len(), KEY_LEN);
        assert_eq!(kp.public_key.len(), KEY_LEN);
        // Разные генерации → разные ключи.
        let kp2 = generate_identity_keypair().expect("generate");
        assert_ne!(kp.secret_key, kp2.secret_key);
    }

    #[test]
    fn derive_shared_secret_is_symmetric() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let shared_ab =
            derive_shared_secret(&alice.secret_key, &bob.public_key).expect("ab");
        let shared_ba =
            derive_shared_secret(&bob.secret_key, &alice.public_key).expect("ba");
        assert_eq!(shared_ab, shared_ba);
        assert_eq!(shared_ab.len(), KEY_LEN);
    }

    #[test]
    fn derive_dm_key_ecdh_is_symmetric() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let shared = derive_shared_secret(&alice.secret_key, &bob.public_key).expect("shared");
        let key_ab =
            derive_dm_key_ecdh(&shared, "group-1", 0, "alice", "bob").expect("key ab");
        let key_ba =
            derive_dm_key_ecdh(&shared, "group-1", 0, "bob", "alice").expect("key ba");
        assert_eq!(key_ab, key_ba);
        assert_eq!(key_ab.len(), 32);
    }

    #[test]
    fn derive_dm_key_ecdh_depends_on_group_and_epoch() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let shared = derive_shared_secret(&alice.secret_key, &bob.public_key).expect("shared");
        let key1 =
            derive_dm_key_ecdh(&shared, "group-1", 0, "alice", "bob").expect("key1");
        let key2 =
            derive_dm_key_ecdh(&shared, "group-2", 0, "alice", "bob").expect("key2");
        let key3 =
            derive_dm_key_ecdh(&shared, "group-1", 1, "alice", "bob").expect("key3");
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
        let payload = build_public_key_exchange_payload(&kp.public_key).expect("build");
        let parsed = parse_public_key_exchange_payload(&payload).expect("parse");
        assert_eq!(parsed, kp.public_key);
    }

    #[test]
    fn public_key_exchange_payload_invalid_is_none() {
        let short = vec![0u8; 16];
        assert!(build_public_key_exchange_payload(&short).is_err());
        assert!(parse_public_key_exchange_payload(&short).is_none());
        assert!(parse_public_key_exchange_payload(b"").is_none());
    }
}
