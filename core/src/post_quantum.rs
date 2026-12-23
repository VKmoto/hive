//! Постквантовая криптография (этап B: гибрид ML-KEM + ML-DSA).
//!
//! Этот модуль добавляет к существующей классической криптографии (X25519 +
//! Ed25519) **постквантовый гибрид** — полное совмещение, при котором общий
//! секрет DM и подпись обмена ключами строятся из **обоих** наборов алгоритмов.
//! Гибрид выбран, чтобы стойкость сохранялась, пока цел хотя бы один алгоритм:
//! если один из них скомпрометирован (квантовый или классический взлом),
//! атакующему всё равно нужен второй.
//!
//! ## Алгоритмы (FIPS 203 / FIPS 204)
//!
//! - **ML-KEM-768** (CRYSTALS-Kyber, FIPS 203) — инкапсуляция ключа (KEM):
//!   общий секрет 32 байта. [`crate::identity`] использует его как PQ-компоненту
//!   общего секрета DM.
//! - **ML-DSA-65** (CRYSTALS-Dilithium, FIPS 204) — цифровая подпись:
//!   публичный ключ и подпись аутентифицируют обмен ключами (защита от MITM,
//!   аналог [`crate::identity`] Ed25519, но постквантовый).
//!
//! ## Сериализация ключей
//!
//! - ML-KEM приватный ключ — **seed 64 байта** ([`ml_kem::DecapsulationKey::from_seed`]).
//! - ML-KEM публичный ключ — **encapsulation key** ([`ml_kem::EncapsulationKey`]).
//! - ML-DSA приватный ключ — **seed 32 байта** ([`ml_dsa::SigningKey::from_seed`]).
//! - ML-DSA публичный ключ — **verifying key** ([`ml_dsa::VerifyingKey`]).
//!
//! Приватные ключи (seed'ы) **никогда не передаются по сети** — только
//! публичные. Как и в [`crate::identity`], они шифруются Android Keystore на
//! стороне клиента (см. [`crate::identity_store`]).
//!
//! ## Гибридный общий секрет DM
//!
//! Общий секрет DM строится из **классического** и **постквантового**
//! ECDH/KEM-секретов (см. [`crate::identity::derive_dm_key_hybrid`]):
//!
//! ```text
//! classical = X25519(my_x25519_secret, peer_x25519_public)   // 32 байта
//! pq        = ML-KEM-768 decapsulate(ciphertext)              // 32 байта
//! dm_key    = KDF(classical || pq)                           // 32 байта
//! ```
//!
//! Ciphertext ML-KEM передаётся в [`crate::identity`] обмене ключей вместе
//! с публичными ключами; получатель дешифрует его своим ML-KEM приватным ключом.

use getrandom::fill;
use ml_dsa::{KeyExport, MlDsa65, Signer, SigningKey, Verifier, VerifyingKey};
use ml_kem::{
    kem::{Decapsulate, Encapsulate, KeyExport},
    DecapsulationKey, EncapsulationKey, MlKem768,
};

/// Seed ML-KEM: приватный ключ (64 байта, FIPS 203).
pub const ML_KEM_SEED_LEN: usize = 64;

/// Публичный ключ ML-KEM-768 (encapsulation key, FIPS 203): 1184 байта.
pub const ML_KEM_PUBLIC_KEY_LEN: usize = 1184;

/// Ciphertext ML-KEM-768 (FIPS 203): 1088 байт. Передаётся получателю.
pub const ML_KEM_CIPHERTEXT_LEN: usize = 1088;

/// Seed ML-DSA: приватный ключ (32 байта, FIPS 204).
pub const ML_DSA_SEED_LEN: usize = 32;

/// Длина общего секрета ML-KEM (32 байта, FIPS 203).
pub const ML_KEM_SHARED_SECRET_LEN: usize = 32;

/// Длина публичного ключа ML-DSA-65 (verifying key, FIPS 204).
pub const ML_DSA_PUBLIC_KEY_LEN: usize = 1952;

/// Длина подписи ML-DSA-65 (FIPS 204).
pub const ML_DSA_SIGNATURE_LEN: usize = 3309;

/// Ключевая пара ML-KEM-768: приватный seed (64 байта) и публичный
/// encapsulation key. Приватный ключ никогда не передаётся по сети.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MlKemKeyPair {
    /// Приватный seed (64 байта). Хранится локально, зашифрованным.
    pub secret_seed: Vec<u8>,
    /// Публичный encapsulation key. Передаётся другим участникам.
    pub public_key: Vec<u8>,
}

/// Ключевая пара ML-DSA-65: приватный seed (32 байта) и публичный
/// verifying key. Приватный ключ никогда не передаётся по сети.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MlDsaKeyPair {
    /// Приватный seed (32 байта). Хранится локально, зашифрованным.
    pub secret_seed: Vec<u8>,
    /// Публичный verifying key. Передаётся другим участникам.
    pub public_key: Vec<u8>,
}

/// Результат инкапсуляции ML-KEM-768: ciphertext (передаётся партнёру) и
/// общий секрет (32 байта, только у инкапсулятора и дешифратора).
/// Отдельный Record, а не tuple: uniffi не экспортирует tuple-возвраты.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MlKemEncapsulation {
    /// Ciphertext: передаётся получателю в [`crate::identity`] обмене ключей.
    pub ciphertext: Vec<u8>,
    /// Общий секрет (32 байта). Передаётся по сети никогда.
    pub shared_secret: Vec<u8>,
}

/// Причина отказа постквантовой криптооперации. Plain-enum: uniffi экспортирует
/// варианты в Kotlin как `enum class` (тот же приём, что у
/// [`crate::crypto::CryptoError`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PostQuantumError {
    /// Не удалось получить случайные байты (getrandom недоступен).
    Random,
    /// Невалидная длина ключа/seed'а.
    InvalidKeyLength,
    /// Ключ не прошёл проверку (битый ML-KEM/ML-DSA материал).
    InvalidKey,
}

impl std::fmt::Display for PostQuantumError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random => write!(f, "random generation failed"),
            Self::InvalidKeyLength => write!(f, "invalid key length"),
            Self::InvalidKey => write!(f, "invalid key material"),
        }
    }
}

impl std::error::Error for PostQuantumError {}

/// Генерирует пару ключей ML-KEM-768. Приватный seed — 64 случайных байта
/// (getrandom), публичный ключ — сериализованный encapsulation key.
///
/// # Errors
///
/// [`PostQuantumError::Random`] — если getrandom недоступен.
#[uniffi::export]
pub fn generate_ml_kem_keypair() -> Result<MlKemKeyPair, PostQuantumError> {
    let mut seed = [0u8; ML_KEM_SEED_LEN];
    fill(&mut seed).map_err(|_| PostQuantumError::Random)?;
    let secret_seed = seed.to_vec();
    let dk = DecapsulationKey::<MlKem768>::from_seed(seed.into());
    let ek = dk.encapsulation_key();
    Ok(MlKemKeyPair {
        secret_seed,
        public_key: ek.to_bytes().to_vec(),
    })
}

/// Генерирует пару ключей ML-DSA-65. Приватный seed — 32 случайных байта
/// (getrandom), публичный ключ — сериализованный verifying key.
///
/// # Errors
///
/// [`PostQuantumError::Random`] — если getrandom недоступен.
#[uniffi::export]
pub fn generate_ml_dsa_keypair() -> Result<MlDsaKeyPair, PostQuantumError> {
    let mut seed = [0u8; ML_DSA_SEED_LEN];
    fill(&mut seed).map_err(|_| PostQuantumError::Random)?;
    let secret_seed = seed.to_vec();
    let sk = SigningKey::<MlDsa65>::from_seed(&seed.into());
    let vk = sk.verifying_key();
    Ok(MlDsaKeyPair {
        secret_seed,
        public_key: vk.to_bytes().to_vec(),
    })
}

/// Инкапсулирует общий секрет ML-KEM-768 под публичный ключ партнёра.
///
/// Возвращает [`MlKemEncapsulation`]:
/// - `ciphertext` — передаётся партнёру (в [`crate::identity`] обмене ключей);
/// - `shared_secret` — 32-байтовый общий секрет (только у нас и партнёра).
///
/// # Errors
///
/// [`PostQuantumError::InvalidKeyLength`] — если `peer_public_key` невалидной длины;
/// [`PostQuantumError::InvalidKey`] — если публичный ключ не прошёл валидацию.
#[uniffi::export]
pub fn ml_kem_encapsulate(
    peer_public_key: &[u8],
) -> Result<MlKemEncapsulation, PostQuantumError> {
    let ek = EncapsulationKey::<MlKem768>::new(
        &peer_public_key
            .try_into()
            .map_err(|_| PostQuantumError::InvalidKeyLength)?,
    )
    .map_err(|_| PostQuantumError::InvalidKey)?;
    let (ct, shared) = ek.encapsulate();
    Ok(MlKemEncapsulation {
        ciphertext: ct.to_vec(),
        shared_secret: shared.to_vec(),
    })
}

/// Дешифрует общий секрет ML-KEM-768 своим приватным seed'ом.
///
/// `secret_seed` — 64-байтовый приватный ключ (из [`generate_ml_kem_keypair`]);
/// `ciphertext` — из [`ml_kem_encapsulate`]. Возвращает общий секрет (32 байта).
///
/// # Errors
///
/// [`PostQuantumError::InvalidKeyLength`] — если seed'ы невалидной длины;
/// [`PostQuantumError::InvalidKey`] — если ciphertext невалиден.
#[uniffi::export]
pub fn ml_kem_decapsulate(
    secret_seed: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, PostQuantumError> {
    let seed = ml_kem::Seed::try_from(secret_seed)
        .map_err(|_| PostQuantumError::InvalidKeyLength)?;
    let dk = DecapsulationKey::<MlKem768>::from_seed(seed);
    let ct = ml_kem::Ciphertext::<MlKem768>::try_from(ciphertext)
        .map_err(|_| PostQuantumError::InvalidKeyLength)?;
    Ok(dk.decapsulate(&ct).to_vec())
}

/// Подписывает `message` приватным ML-DSA-65 ключом. Возвращает подпись
/// (сериализованная, для передачи в [`crate::identity`] обмене ключей).
///
/// # Errors
///
/// [`PostQuantumError::InvalidKeyLength`] — если `secret_seed` не 32 байта.
#[uniffi::export]
pub fn ml_dsa_sign(secret_seed: &[u8], message: &[u8]) -> Result<Vec<u8>, PostQuantumError> {
    let seed = ml_dsa::Seed::try_from(secret_seed)
        .map_err(|_| PostQuantumError::InvalidKeyLength)?;
    let sk = SigningKey::<MlDsa65>::from_seed(&seed);
    Ok(sk.sign(message).encode().to_vec())
}

/// Проверяет подпись ML-DSA-65 публичным ключом. Возвращает `true`, если
/// подпись корректна.
///
/// # Errors
///
/// [`PostQuantumError::InvalidKeyLength`] — если `public_key` или `signature`
/// невалидной длины; [`PostQuantumError::InvalidKey`] — если подпись невалидна.
#[uniffi::export]
pub fn ml_dsa_verify(
    public_key: &[u8],
    message: &[u8],
    signature: &[u8],
) -> Result<bool, PostQuantumError> {
    let vk = VerifyingKey::<MlDsa65>::decode(
        &public_key
            .try_into()
            .map_err(|_| PostQuantumError::InvalidKeyLength)?,
    );
    let sig = ml_dsa::Signature::<MlDsa65>::decode(
        &signature
            .try_into()
            .map_err(|_| PostQuantumError::InvalidKeyLength)?,
    )
    .ok_or(PostQuantumError::InvalidKey)?;
    Ok(vk.verify(message, &sig).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ml_kem_roundtrip() {
        let kp = generate_ml_kem_keypair().expect("kem keygen");
        assert_eq!(kp.secret_seed.len(), ML_KEM_SEED_LEN);
        assert!(!kp.public_key.is_empty());

        // Инкапсуляция под публичный ключ.
        let enc = ml_kem_encapsulate(&kp.public_key).expect("encapsulate");
        // Дешифровка приватным seed'ом.
        let shared_recv =
            ml_kem_decapsulate(&kp.secret_seed, &enc.ciphertext).expect("decapsulate");
        let shared_send = enc.shared_secret;
        assert_eq!(shared_send, shared_recv);
        assert_eq!(shared_send.len(), ML_KEM_SHARED_SECRET_LEN);
    }

    #[test]
    fn ml_dsa_roundtrip() {
        let kp = generate_ml_dsa_keypair().expect("dsa keygen");
        assert_eq!(kp.secret_seed.len(), ML_DSA_SEED_LEN);
        assert_eq!(kp.public_key.len(), ML_DSA_PUBLIC_KEY_LEN);

        let message = b"hello pq";
        let signature = ml_dsa_sign(&kp.secret_seed, message).expect("sign");
        assert_eq!(signature.len(), ML_DSA_SIGNATURE_LEN);
        assert!(ml_dsa_verify(&kp.public_key, message, &signature).expect("verify"));

        // Подделка: другой ключ не проверяет подпись.
        let other = generate_ml_dsa_keypair().expect("dsa keygen 2");
        assert!(!ml_dsa_verify(&other.public_key, message, &signature).expect("verify wrong key"));

        // Подделка: изменённое сообщение не проверяется.
        assert!(
            !ml_dsa_verify(&kp.public_key, b"hello pq!", &signature).expect("verify tampered")
        );
    }

    #[test]
    fn invalid_lengths_are_errors() {
        // Короткий seed ML-KEM.
        assert!(ml_kem_decapsulate(&[0u8; 16], &[0u8; 32]).is_err());
        // Короткий seed ML-DSA.
        assert!(ml_dsa_sign(&[0u8; 16], b"msg").is_err());
        // Невалидный публичный ключ ML-KEM.
        assert!(ml_kem_encapsulate(&[0u8; 8]).is_err());
        // Невалидный публичный ключ ML-DSA.
        assert!(ml_dsa_verify(&[0u8; 8], b"msg", &[0u8; 8]).is_err());
    }
}
