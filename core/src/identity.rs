//! Идентификация участников и гибридное шифрование DM (этап B: PQ).
//!
//! Каждый участник mesh-сети имеет **полный набор ключей**:
//! классические (X25519 + Ed25519, этап 17) и постквантовые (ML-KEM-768 +
//! ML-DSA-65, FIPS 203/204 — этап B):
//!
//! - `secret_key` — приватный ключ X25519 (32 байта), хранится локально;
//! - `public_key` — публичный ключ X25519 (32 байта);
//! - `secret_signing_key` — приватный ключ Ed25519 (32 байта);
//! - `public_signing_key` — публичный ключ Ed25519 (32 байта);
//! - `secret_kem_seed` — приватный seed ML-KEM (64 байта);
//! - `public_kem_key` — публичный encapsulation key ML-KEM (1184 байта);
//! - `secret_signing_key_pq` — приватный seed ML-DSA (32 байта);
//! - `public_signing_key_pq` — публичный verifying key ML-DSA (1952 байта).
//!
//! ## Гибридный общий секрет DM (этап B, решение пользователя)
//!
//! Общий секрет DM строится из **классического** и **постквантового**
//! секретов пары участников (полный гибрид — стойкость сохраняется, пока
//! цел хотя бы один алгоритм):
//!
//! ```text
//! classical = X25519(my_secret, their_public)          // 32 байта
//! pq        = ML-KEM-768 decapsulate(ciphertext)       // 32 байта
//! dm_key    = KDF(classical || pq)                     // 32 байта
//! ```
//!
//! Ключ зависит **только от ключей пары** (не от `group_id`/`epoch`):
//! одинаковые секреты и публичные ключи пары в разных группах дают один и
//! тот же DM-ключ (решение пользователя: DM-ключ только из пары ключей).
//!
//! ML-KEM-секрет получателя рождается **случайно** при инкапсуляции (в
//! отличие от ECDH, который симметричен). Поэтому он должен быть сохранён:
//!
//! - отправитель инкапсулирует под публичный ML-KEM-ключ получателя;
//! - первый DM пары содержит ciphertext ML-KEM (сигнальный механизм —
//!   решение пользователя): получатель дешифрует его и сохраняет PQ-секрет
//!   пары; в последующих сообщениях ciphertext уже не передаётся;
//! - если PQ-секрет пары уже сохранён (или ciphertext отсутствует, а секрет
//!   есть) — используется сохранённый секрет.
//!
//! ## Формат payload public_key_exchange (v2)
//!
//! ```text
//! [x25519_pk (32) || mlkem_ek (1184) || ed25519_pk (32) || mldsa_vk (1952)
//!  || sig_ed25519 (64) || sig_mldsa (3309)]
//! ```
//!
//! Key-материал — 3200 байт; обе подписи (Ed25519 и ML-DSA) ставятся по
//! нему: защита от MITM на уровне обоих наборов алгоритмов. Формат v1
//! (128 байт: `[x25519_pk || ed25519_pk || sig]`) по-прежнему парсится —
//! старые клиенты и обмен между устройствами разных версий не ломаются.
//!
//! ## Хранение
//!
//! [`IdentityKeyPair`] и [`PublicKeys`] — uniffi Records (serde-сериализуемы
//! для хранения в SQLite/файле). Приватные ключи (secret_*) **никогда не
//! передаются по сети** — только публичные.

use ed25519_dalek::{Signer, SigningKey};
use getrandom::fill;
use pbkdf2::pbkdf2_hmac_array;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::crypto::CryptoError;
use crate::post_quantum::{
    generate_ml_dsa_keypair, generate_ml_kem_keypair, ml_dsa_sign, ml_dsa_verify, MlDsaKeyPair,
    MlKemKeyPair, PostQuantumError,
};

/// Длина ключа X25519 / Ed25519 (32 байта, стандарт RFC7748/RFC8032).
const KEY_LEN: usize = 32;

/// Итерации PBKDF2 для вывода DM-ключа из ECDH shared secret.
/// Shared secret уже является cryptographically случайным секретом (ECDH),
/// итерации только смешивают salt (как в HKDF с одним извлекающим шагом).
/// 1 итерация достаточна — shared secret не является паролем (низкой
/// энтропией), поэтому brute-force защита не нужна.
const DM_KEY_PBKDF2_ROUNDS: u32 = 1;

/// Длина key-материала в payload v2:
/// x25519_pk (32) + mlkem_ek (1184) + ed25519_pk (32) + mldsa_vk (1952)
/// = 3200 байт. Обе подписи ставятся по этим байтам.
const EXCHANGE_V2_KEY_MATERIAL_LEN: usize = 3200;

/// Пара ключей участника: X25519 + Ed25519 (классика) и ML-KEM + ML-DSA
/// (постквантовый гибрид).
///
/// Все `secret_*` — приватные (хранятся локально, никогда не передаются).
/// Все `public_*` — публичные (передаются другим участникам через mesh/QR;
/// подписи проверяются получателем).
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
    /// Приватный seed ML-KEM (64 байта). Никогда не передаётся по сети.
    pub secret_kem_seed: Vec<u8>,
    /// Публичный encapsulation key ML-KEM (1184 байта). Передаётся другим
    /// участникам: под него инкапсулируется PQ-секрет DM.
    pub public_kem_key: Vec<u8>,
    /// Приватный seed ML-DSA (32 байта). Никогда не передаётся по сети.
    pub secret_signing_key_pq: Vec<u8>,
    /// Публичный verifying key ML-DSA (1952 байта). Передаётся другим
    /// участникам; подпись проверяется получателем.
    pub public_signing_key_pq: Vec<u8>,
}

/// Публичные ключи участника (без приватных) — для сохранения в peer store
/// и вывода гибридного DM-ключа.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PublicKeys {
    /// Публичный ключ X25519 (32 байта).
    pub x25519_public: Vec<u8>,
    /// Публичный encapsulation key ML-KEM (1184 байта). Пусто, если ключи
    /// получены в обмене v1 (старый формат без PQ-материала).
    pub mlkem_public: Vec<u8>,
    /// Публичный ключ Ed25519 (32 байта).
    pub ed25519_public: Vec<u8>,
    /// Публичный verifying key ML-DSA (1952 байта). Пусто, если ключи
    /// получены в обмене v1 (старый формат без PQ-материала).
    pub mldsa_public: Vec<u8>,
}

/// Результат разбора payload public_key_exchange: публичные ключи (для
/// сохранения) и подписи, которыми participant аутентифицировал ключи.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ParsedPublicKeyExchange {
    /// Публичные ключи отправителя.
    pub public_keys: PublicKeys,
    /// Подпись Ed25519 (64 байта): по key-материалу (v2) или по public_key (v1).
    pub signature_classical: Vec<u8>,
    /// Подпись ML-DSA (3309 байта). Пусто в формате v1 (подпись отсутствует).
    pub signature_post_quantum: Vec<u8>,
    /// Подписанное отображаемое имя из формата v3. Не уникальный идентификатор.
    pub display_name: Option<String>,
}

/// Генерирует новый полный набор ключей участника: X25519 + Ed25519 +
/// ML-KEM-768 + ML-DSA-65.
///
/// Приватные ключи — случайные байты (getrandom): X25519/Ed25519 — по 32
/// байта; ML-KEM/ML-DSA — случайные seed'ы, из которых выводятся пары.
/// Публичные ключи выведены из приватных соответствующими алгоритмами.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если getrandom недоступен (практически
/// невозможно на целевых платформах) или генерация PQ-пары не удалась.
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

    let kem: MlKemKeyPair = generate_ml_kem_keypair().map_err(pq_error)?;
    let dsa: MlDsaKeyPair = generate_ml_dsa_keypair().map_err(pq_error)?;

    Ok(IdentityKeyPair {
        secret_key: secret_bytes.to_vec(),
        public_key: public.as_bytes().to_vec(),
        secret_signing_key: signing_bytes.to_vec(),
        public_signing_key: verifying_key.as_bytes().to_vec(),
        secret_kem_seed: kem.secret_seed,
        public_kem_key: kem.public_key,
        secret_signing_key_pq: dsa.secret_seed,
        public_signing_key_pq: dsa.public_key,
    })
}

/// Строит полный публичный набор ключей из [`IdentityKeyPair`].
#[uniffi::export]
pub fn public_keys_from_identity(keypair: &IdentityKeyPair) -> PublicKeys {
    PublicKeys {
        x25519_public: keypair.public_key.clone(),
        mlkem_public: keypair.public_kem_key.clone(),
        ed25519_public: keypair.public_signing_key.clone(),
        mldsa_public: keypair.public_signing_key_pq.clone(),
    }
}

/// Префикс домена для вывода peer_id (domain separation: peer_id не
/// пересекается с другими хеш-материалами проекта).
const PEER_ID_PREFIX: &[u8] = b"roy-peer-id-v2";

/// Выводит стабильный `peer_id` устройства **внутри группы** из его
/// device-ключей и идентификатора группы (spec §26.2: peer_id scoped к
/// группе).
///
/// `peer_id` = hex(SHA-256(`PEER_ID_PREFIX` ‖ u32_le(group_id.len()) ‖
/// group_id ‖ x25519_public)) — детерминирован (одно устройство в одной
/// группе → один peer_id), не раскрывает приватный ключ (односторонняя
/// функция) и не привязан к аппаратным идентификаторам (IMEI/Android ID).
/// X25519 public_key уже передаётся участникам в обмене ключей, поэтому
/// peer_id совпадает у всех участников для одного устройства в одной группе.
///
/// Peer_id стабилен в пределах группы и **некоррелируем между группами**:
/// одно устройство в разных группах получает разные peer_id (group_id
/// входит в солевой материал), поэтому наблюдатель не может связать
/// активность одного устройства между группами. Длина group_id записывается
/// как u32 little-endian перед байтами группы — материал однозначен.
///
/// Используется как `sender`/`author` в сообщениях и DAG-событиях (замена
/// placeholder `"me"`).
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если `group_id` пустой или
/// `x25519_public` не 32 байта.
#[uniffi::export]
pub fn derive_group_peer_id(group_id: &str, x25519_public: &[u8]) -> Result<String, CryptoError> {
    if group_id.is_empty() || x25519_public.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let group_len = (group_id.len() as u32).to_le_bytes();
    let mut material = Vec::with_capacity(PEER_ID_PREFIX.len() + 4 + group_id.len() + KEY_LEN);
    material.extend_from_slice(PEER_ID_PREFIX);
    material.extend_from_slice(&group_len);
    material.extend_from_slice(group_id.as_bytes());
    material.extend_from_slice(x25519_public);
    let digest = Sha256::digest(&material);
    Ok(digest.iter().fold(String::new(), |mut acc, b| {
        use std::fmt::Write;
        let _ = write!(acc, "{b:02x}");
        acc
    }))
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

/// Канонический порядок двух публичных ключей пары: лексикографическая
/// сортировка (меньший ключ — first). Гарантирует симметрию DM-ключа:
/// порядок передачи участников не важен, оба участника строят одинаковый
/// солевой материал.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если любой из ключей не 32 байта.
fn canonical_pubkeys<'a>(
    peer_a_public: &'a [u8],
    peer_b_public: &'a [u8],
) -> Result<(&'a [u8], &'a [u8]), CryptoError> {
    if peer_a_public.len() != KEY_LEN || peer_b_public.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    Ok(if peer_a_public <= peer_b_public {
        (peer_a_public, peer_b_public)
    } else {
        (peer_b_public, peer_a_public)
    })
}

/// Собирает соль DM-ключа: доменный префикс ‖ first ‖ second (raw bytes).
fn dm_salt(prefix: &[u8], first: &[u8], second: &[u8]) -> Vec<u8> {
    let mut salt = Vec::with_capacity(prefix.len() + 2 * KEY_LEN);
    salt.extend_from_slice(prefix);
    salt.extend_from_slice(first);
    salt.extend_from_slice(second);
    salt
}

/// Доменный префикс соли DM-ключа из чистого ECDH (v2: только ключи пары,
/// без group_id/epoch/пароля группы).
const DM_ECDH_SALT_PREFIX: &[u8] = b"roy-dm-ecdh-v2:";

/// Доменный префикс соли гибридного DM-ключа (v2: только ключи пары,
/// без group_id/epoch/пароля группы).
const DM_HYBRID_SALT_PREFIX: &[u8] = b"roy-dm-hybrid-v2:";

/// Выводит DM-ключ из общего секрета ECDH и публичных ключей пары
/// участников (решение пользователя: DM-ключ только из пары ключей — без
/// group_id/epoch/пароля группы).
///
/// `dm_key` = PBKDF2(shared_secret, salt=`roy-dm-ecdh-v2:` ‖ first ‖
/// second), где first/second — публичные ключи X25519 пары в
/// лексикографическом (каноническом) порядке.
///
/// Ключ симметричен для пары: порядок участников не важен — перестановка
/// `peer_a_public`/`peer_b_public` даёт тот же ключ. Ключ зависит только от
/// ключей пары: одинаковые shared_secret и pubkeys в разных группах дают
/// один и тот же ключ.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если shared_secret или любой из
/// публичных ключей не 32 байта.
#[uniffi::export]
pub fn derive_dm_key_ecdh_pair(
    shared_secret: &[u8],
    peer_a_public: &[u8],
    peer_b_public: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if shared_secret.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let (first, second) = canonical_pubkeys(peer_a_public, peer_b_public)?;
    let salt = dm_salt(DM_ECDH_SALT_PREFIX, first, second);
    // PBKDF2 с итерациями=1: shared_secret уже является cryptographically
    // случайным секретом (ECDH), итерации только смешивают salt.
    Ok(pbkdf2_hmac_array::<Sha256, 32>(shared_secret, &salt, DM_KEY_PBKDF2_ROUNDS).to_vec())
}

/// Выводит **гибридный** DM-ключ из классического (X25519) и постквантового
/// (ML-KEM) секретов пары участников (этап B).
///
/// `dm_key` = PBKDF2(classical ‖ pq, salt=`roy-dm-hybrid-v2:` ‖ first ‖
/// second), где first/second — публичные ключи X25519 пары в
/// лексикографическом (каноническом) порядке.
///
/// Ключ симметричен для пары: порядок участников не важен, оба участника
/// выводят один и тот же ключ, если у обоих есть классический и PQ-секрет
/// пары. Ключ зависит **только от ключей пары** — не от `group_id`/`epoch`
/// (решение пользователя): одинаковые classical/pq-секреты и pubkeys пары
/// в разных группах дают один и тот же ключ.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если classical_secret, pq_secret или
/// любой из публичных ключей не 32 байта.
#[uniffi::export]
pub fn derive_dm_key_hybrid_pair(
    classical_secret: &[u8],
    pq_secret: &[u8],
    peer_a_public: &[u8],
    peer_b_public: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    if classical_secret.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if pq_secret.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    let (first, second) = canonical_pubkeys(peer_a_public, peer_b_public)?;
    let salt = dm_salt(DM_HYBRID_SALT_PREFIX, first, second);
    let mut material = Vec::with_capacity(2 * KEY_LEN);
    material.extend_from_slice(classical_secret);
    material.extend_from_slice(pq_secret);
    // PBKDF2 с итерациями=1: вход — cryptographically случайные секреты
    // (ECDH + ML-KEM), итерации только смешивают salt.
    Ok(pbkdf2_hmac_array::<Sha256, 32>(&material, &salt, DM_KEY_PBKDF2_ROUNDS).to_vec())
}

/// Строит payload служебного сообщения `public_key_exchange` формата **v2**
/// (этап B):
/// `[x25519_pk || mlkem_ek || ed25519_pk || mldsa_vk || sig_ed25519 || sig_mldsa]`.
///
/// Обе подписи (Ed25519 и ML-DSA) ставятся по первым 3200 байтам (весь
/// key-материал): аутентификация обмена — на уровне обоих наборов алгоритмов
/// (защита от MITM, включая квантового противника).
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — если публичные ключи невалидной длины
/// или подпись не может быть создана.
#[uniffi::export]
pub fn build_public_key_exchange_payload_v2(
    keypair: &IdentityKeyPair,
) -> Result<Vec<u8>, CryptoError> {
    if keypair.public_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if keypair.public_kem_key.len() != crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if keypair.public_signing_key.len() != KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }
    if keypair.public_signing_key_pq.len() != crate::post_quantum::ML_DSA_PUBLIC_KEY_LEN {
        return Err(CryptoError::KeyDerivation);
    }

    let mut material = Vec::with_capacity(EXCHANGE_V2_KEY_MATERIAL_LEN);
    material.extend_from_slice(&keypair.public_key);
    material.extend_from_slice(&keypair.public_kem_key);
    material.extend_from_slice(&keypair.public_signing_key);
    material.extend_from_slice(&keypair.public_signing_key_pq);
    debug_assert_eq!(material.len(), EXCHANGE_V2_KEY_MATERIAL_LEN);

    let signing_key = SigningKey::from_bytes(
        keypair
            .secret_signing_key
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::KeyDerivation)?,
    );
    let classical_sig = signing_key.sign(&material).to_bytes().to_vec();
    let pq_sig = ml_dsa_sign(&keypair.secret_signing_key_pq, &material).map_err(pq_error)?;

    let mut payload = Vec::with_capacity(
        EXCHANGE_V2_KEY_MATERIAL_LEN + ed25519_dalek::SIGNATURE_LENGTH + pq_sig.len(),
    );
    payload.extend_from_slice(&material);
    payload.extend_from_slice(&classical_sig);
    payload.extend_from_slice(&pq_sig);
    Ok(payload)
}

const EXCHANGE_V3_MAGIC: &[u8; 8] = b"ROYPKE3\0";
const EXCHANGE_V3_NAME_MAX: usize = 64;

/// Строит v3-обмен ключами с подписанным отображаемым именем владельца.
/// Имя — метка, не глобальный идентификатор; identity остаётся ключом.
#[uniffi::export]
pub fn build_public_key_exchange_payload_v3(
    keypair: &IdentityKeyPair,
    display_name: &str,
) -> Result<Vec<u8>, CryptoError> {
    let name = display_name.trim();
    if name.is_empty() || name.len() > EXCHANGE_V3_NAME_MAX {
        return Err(CryptoError::KeyDerivation);
    }
    let v2 = build_public_key_exchange_payload_v2(keypair)?;
    let key_material = &v2[..EXCHANGE_V2_KEY_MATERIAL_LEN];
    let mut signed = Vec::with_capacity(2 + name.len() + key_material.len());
    signed.extend_from_slice(&(name.len() as u16).to_le_bytes());
    signed.extend_from_slice(name.as_bytes());
    signed.extend_from_slice(key_material);
    let signing_key = SigningKey::from_bytes(
        keypair
            .secret_signing_key
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::KeyDerivation)?,
    );
    let classical_sig = signing_key.sign(&signed).to_bytes();
    let pq_sig = ml_dsa_sign(&keypair.secret_signing_key_pq, &signed).map_err(pq_error)?;
    let mut payload =
        Vec::with_capacity(EXCHANGE_V3_MAGIC.len() + signed.len() + 64 + pq_sig.len());
    payload.extend_from_slice(EXCHANGE_V3_MAGIC);
    payload.extend_from_slice(&signed);
    payload.extend_from_slice(&classical_sig);
    payload.extend_from_slice(&pq_sig);
    Ok(payload)
}

fn parse_public_key_exchange_v3(payload: &[u8]) -> Option<ParsedPublicKeyExchange> {
    if !payload.starts_with(EXCHANGE_V3_MAGIC) || payload.len() < 10 {
        return None;
    }
    let name_len = usize::from(u16::from_le_bytes(payload[8..10].try_into().ok()?));
    if name_len == 0 || name_len > EXCHANGE_V3_NAME_MAX {
        return None;
    }
    let signed_len = 2 + name_len + EXCHANGE_V2_KEY_MATERIAL_LEN;
    let expected = EXCHANGE_V3_MAGIC.len()
        + signed_len
        + ed25519_dalek::SIGNATURE_LENGTH
        + crate::post_quantum::ML_DSA_SIGNATURE_LEN;
    if payload.len() != expected {
        return None;
    }
    let signed = &payload[EXCHANGE_V3_MAGIC.len()..EXCHANGE_V3_MAGIC.len() + signed_len];
    let display_name = std::str::from_utf8(&signed[2..2 + name_len])
        .ok()?
        .to_string();
    let key_material = &signed[2 + name_len..];
    let sig_start = EXCHANGE_V3_MAGIC.len() + signed_len;
    let classical_sig = &payload[sig_start..sig_start + ed25519_dalek::SIGNATURE_LENGTH];
    let pq_sig = &payload[sig_start + ed25519_dalek::SIGNATURE_LENGTH..];
    let ed25519_pk = &key_material[32 + crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN
        ..32 + crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN + KEY_LEN];
    let mldsa_vk =
        &key_material[EXCHANGE_V2_KEY_MATERIAL_LEN - crate::post_quantum::ML_DSA_PUBLIC_KEY_LEN..];
    if !verify_ed25519_signature(ed25519_pk, signed, classical_sig)
        || !ml_dsa_verify(mldsa_vk, signed, pq_sig).unwrap_or(false)
    {
        return None;
    }
    Some(ParsedPublicKeyExchange {
        public_keys: PublicKeys {
            x25519_public: key_material[..KEY_LEN].to_vec(),
            mlkem_public: key_material
                [KEY_LEN..KEY_LEN + crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN]
                .to_vec(),
            ed25519_public: ed25519_pk.to_vec(),
            mldsa_public: mldsa_vk.to_vec(),
        },
        signature_classical: classical_sig.to_vec(),
        signature_post_quantum: pq_sig.to_vec(),
        display_name: Some(display_name),
    })
}

/// Разбирает payload служебного сообщения `public_key_exchange` (форматы
/// **v1** и **v2**).
///
/// Возвращает `None`, если payload не соответствует ни одному формату, ключи
/// невалидной длины или **подпись не прошла проверку** (подделка ключей
/// отклоняется — защита от MITM).
///
/// Формат v1 (старый, этап 17): `[x25519_pk (32) || ed25519_pk (32) ||
/// sig (64)]`, подпись только Ed25519 по x25519_pk.
#[uniffi::export]
pub fn parse_public_key_exchange(payload: &[u8]) -> Option<ParsedPublicKeyExchange> {
    let v2_len = EXCHANGE_V2_KEY_MATERIAL_LEN
        + ed25519_dalek::SIGNATURE_LENGTH
        + crate::post_quantum::ML_DSA_SIGNATURE_LEN;
    let v1_len = KEY_LEN * 2 + ed25519_dalek::SIGNATURE_LENGTH;

    if payload.starts_with(EXCHANGE_V3_MAGIC) {
        return parse_public_key_exchange_v3(payload);
    }
    if payload.len() == v2_len {
        let key_material = &payload[..EXCHANGE_V2_KEY_MATERIAL_LEN];
        let classical_sig = &payload[EXCHANGE_V2_KEY_MATERIAL_LEN
            ..EXCHANGE_V2_KEY_MATERIAL_LEN + ed25519_dalek::SIGNATURE_LENGTH];
        let pq_sig = &payload[EXCHANGE_V2_KEY_MATERIAL_LEN + ed25519_dalek::SIGNATURE_LENGTH..];

        // Проверяем обе подписи по key-материалу.
        let ed25519_pk = &key_material[32 + crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN
            ..32 + crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN + KEY_LEN];
        let mldsa_vk = &key_material
            [EXCHANGE_V2_KEY_MATERIAL_LEN - crate::post_quantum::ML_DSA_PUBLIC_KEY_LEN..];
        let ed25519_ok = verify_ed25519_signature(ed25519_pk, key_material, classical_sig);
        let mldsa_ok = ml_dsa_verify(mldsa_vk, key_material, pq_sig).unwrap_or(false);
        if ed25519_ok && mldsa_ok {
            Some(ParsedPublicKeyExchange {
                public_keys: PublicKeys {
                    x25519_public: key_material[..KEY_LEN].to_vec(),
                    mlkem_public: key_material
                        [KEY_LEN..KEY_LEN + crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN]
                        .to_vec(),
                    ed25519_public: ed25519_pk.to_vec(),
                    mldsa_public: mldsa_vk.to_vec(),
                },
                signature_classical: classical_sig.to_vec(),
                signature_post_quantum: pq_sig.to_vec(),
                display_name: None,
            })
        } else {
            None
        }
    } else if payload.len() == v1_len {
        let x25519_pk = &payload[..KEY_LEN];
        let ed25519_pk = &payload[KEY_LEN..KEY_LEN * 2];
        let sig = &payload[KEY_LEN * 2..];
        if verify_ed25519_signature(ed25519_pk, x25519_pk, sig) {
            Some(ParsedPublicKeyExchange {
                public_keys: PublicKeys {
                    x25519_public: x25519_pk.to_vec(),
                    // PQ-материала в v1 нет: клиент должен запросить его
                    // отдельным обменом (v2) и не считать участника
                    // PQ-готовым до этого.
                    mlkem_public: vec![],
                    ed25519_public: ed25519_pk.to_vec(),
                    mldsa_public: vec![],
                },
                signature_classical: sig.to_vec(),
                signature_post_quantum: vec![],
                display_name: None,
            })
        } else {
            None
        }
    } else {
        None
    }
}

/// Проверяет подпись Ed25519: `verifying_pk` проверяет `material` по
/// `signature` (verify_strict). Возвращает `false` при любой ошибке.
fn verify_ed25519_signature(verifying_pk: &[u8], material: &[u8], signature: &[u8]) -> bool {
    if verifying_pk.len() != KEY_LEN || signature.len() != ed25519_dalek::SIGNATURE_LENGTH {
        return false;
    }
    let vk = match ed25519_dalek::VerifyingKey::try_from(verifying_pk) {
        Ok(vk) => vk,
        Err(_) => return false,
    };
    let sig = match ed25519_dalek::Signature::try_from(signature) {
        Ok(sig) => sig,
        Err(_) => return false,
    };
    vk.verify_strict(material, &sig).is_ok()
}

/// Маппинг [`PostQuantumError`] в [`CryptoError`].
fn pq_error(e: PostQuantumError) -> CryptoError {
    match e {
        PostQuantumError::Random => CryptoError::KeyDerivation,
        PostQuantumError::InvalidKeyLength => CryptoError::KeyDerivation,
        PostQuantumError::InvalidKey => CryptoError::KeyDerivation,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_full_keypair_has_correct_lengths() {
        let kp = generate_identity_keypair().expect("keypair");
        assert_eq!(kp.secret_key.len(), KEY_LEN);
        assert_eq!(kp.public_key.len(), KEY_LEN);
        assert_eq!(kp.secret_signing_key.len(), KEY_LEN);
        assert_eq!(kp.public_signing_key.len(), KEY_LEN);
        assert_eq!(
            kp.secret_kem_seed.len(),
            crate::post_quantum::ML_KEM_SEED_LEN
        );
        assert_eq!(
            kp.public_kem_key.len(),
            crate::post_quantum::ML_KEM_PUBLIC_KEY_LEN
        );
        assert_eq!(
            kp.secret_signing_key_pq.len(),
            crate::post_quantum::ML_DSA_SEED_LEN
        );
        assert_eq!(
            kp.public_signing_key_pq.len(),
            crate::post_quantum::ML_DSA_PUBLIC_KEY_LEN
        );
        // Секреты не равны публичным (разные алгоритмы/длины).
        assert_ne!(kp.secret_key, kp.public_key);
        assert_ne!(kp.secret_signing_key, kp.public_signing_key);
    }

    #[test]
    fn derive_shared_secret_is_symmetric() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");
        let alice_to_bob =
            derive_shared_secret(&alice.secret_key, &bob.public_key).expect("ecdh a->b");
        let bob_to_alice =
            derive_shared_secret(&bob.secret_key, &alice.public_key).expect("ecdh b->a");
        assert_eq!(alice_to_bob, bob_to_alice);
        assert_eq!(alice_to_bob.len(), KEY_LEN);
    }

    #[test]
    fn hybrid_dm_key_is_pair_symmetric() {
        let alice = generate_identity_keypair().expect("alice");
        let bob = generate_identity_keypair().expect("bob");

        // classical = ECDH(alice_secret, bob_pk); pq-секрет пары одинаков
        // у обоих участников (один KEM-обмен).
        let classical = derive_shared_secret(&alice.secret_key, &bob.public_key).expect("ecdh");
        let pq = vec![0x5au8; KEY_LEN];

        let key_ab = derive_dm_key_hybrid_pair(&classical, &pq, &alice.public_key, &bob.public_key)
            .expect("key ab");
        let key_ba = derive_dm_key_hybrid_pair(&classical, &pq, &bob.public_key, &alice.public_key)
            .expect("key ba");
        assert_eq!(key_ab, key_ba);
        assert_eq!(key_ab.len(), KEY_LEN);

        // Другая пара (другие pubkeys) — другой ключ.
        let carol = generate_identity_keypair().expect("carol");
        let classical2 = derive_shared_secret(&alice.secret_key, &carol.public_key).expect("ecdh2");
        let key_ac =
            derive_dm_key_hybrid_pair(&classical2, &pq, &alice.public_key, &carol.public_key)
                .expect("key ac");
        assert_ne!(key_ab, key_ac);

        // Ключ зависит только от пары ключей: в сигнатуре нет group_id/epoch,
        // одинаковые секреты + та же пара дают один и тот же ключ при любом
        // вызове (детерминизм без скрытого контекста).
        let key_ab_again =
            derive_dm_key_hybrid_pair(&classical, &pq, &alice.public_key, &bob.public_key)
                .expect("key ab again");
        assert_eq!(key_ab, key_ab_again);
    }

    #[test]
    fn hybrid_dm_key_invalid_lengths_error() {
        let classical = vec![0u8; KEY_LEN];
        let pq = vec![0u8; KEY_LEN];
        let pk_a = vec![1u8; KEY_LEN];
        let pk_b = vec![2u8; KEY_LEN];
        assert!(derive_dm_key_hybrid_pair(&[0u8; 16], &pq, &pk_a, &pk_b).is_err());
        assert!(derive_dm_key_hybrid_pair(&classical, &[0u8; 16], &pk_a, &pk_b).is_err());
        assert!(derive_dm_key_hybrid_pair(&classical, &pq, &[0u8; 16], &pk_b).is_err());
        assert!(derive_dm_key_hybrid_pair(&classical, &pq, &pk_a, &[0u8; 16]).is_err());
    }

    #[test]
    fn ecdh_dm_key_is_pair_symmetric() {
        let shared = vec![0x42u8; KEY_LEN];
        let pk_a = vec![1u8; KEY_LEN];
        let pk_b = vec![2u8; KEY_LEN];
        let key_ab = derive_dm_key_ecdh_pair(&shared, &pk_a, &pk_b).expect("key ab");
        let key_ba = derive_dm_key_ecdh_pair(&shared, &pk_b, &pk_a).expect("key ba");
        assert_eq!(key_ab, key_ba);
        assert_eq!(key_ab.len(), KEY_LEN);

        // Другой shared secret — другой ключ.
        let other = vec![0x43u8; KEY_LEN];
        let key_other = derive_dm_key_ecdh_pair(&other, &pk_a, &pk_b).expect("key other");
        assert_ne!(key_ab, key_other);
    }

    #[test]
    fn ecdh_dm_key_invalid_lengths_error() {
        let shared = vec![0u8; KEY_LEN];
        let pk_a = vec![1u8; KEY_LEN];
        let pk_b = vec![2u8; KEY_LEN];
        assert!(derive_dm_key_ecdh_pair(&[0u8; 16], &pk_a, &pk_b).is_err());
        assert!(derive_dm_key_ecdh_pair(&shared, &[0u8; 16], &pk_b).is_err());
        assert!(derive_dm_key_ecdh_pair(&shared, &pk_a, &[0u8; 16]).is_err());
    }

    #[test]
    fn exchange_v2_roundtrip() {
        let kp = generate_identity_keypair().expect("kp");
        let payload = build_public_key_exchange_payload_v2(&kp).expect("build v2");
        assert_eq!(
            payload.len(),
            EXCHANGE_V2_KEY_MATERIAL_LEN
                + ed25519_dalek::SIGNATURE_LENGTH
                + crate::post_quantum::ML_DSA_SIGNATURE_LEN
        );

        let parsed = parse_public_key_exchange(&payload).expect("parse v2");
        assert_eq!(parsed.public_keys.x25519_public, kp.public_key);
        assert_eq!(parsed.public_keys.mlkem_public, kp.public_kem_key);
        assert_eq!(parsed.public_keys.ed25519_public, kp.public_signing_key);
        assert_eq!(parsed.public_keys.mldsa_public, kp.public_signing_key_pq);
        assert_eq!(
            parsed.signature_classical.len(),
            ed25519_dalek::SIGNATURE_LENGTH
        );
        assert_eq!(
            parsed.signature_post_quantum.len(),
            crate::post_quantum::ML_DSA_SIGNATURE_LEN
        );
    }

    #[test]
    fn exchange_v3_roundtrip_preserves_signed_display_name() {
        let kp = generate_identity_keypair().expect("kp");
        let payload = build_public_key_exchange_payload_v3(&kp, "  Алиса  ").expect("build v3");
        let parsed = parse_public_key_exchange(&payload).expect("parse v3");
        assert_eq!(parsed.public_keys.x25519_public, kp.public_key);
        assert_eq!(parsed.display_name.as_deref(), Some("Алиса"));
        assert_eq!(
            parsed.signature_post_quantum.len(),
            crate::post_quantum::ML_DSA_SIGNATURE_LEN
        );
        assert!(build_public_key_exchange_payload_v3(&kp, "   ").is_err());
        assert!(build_public_key_exchange_payload_v3(&kp, &"я".repeat(33)).is_err());
    }

    #[test]
    fn exchange_v3_tampered_display_name_rejected() {
        let kp = generate_identity_keypair().expect("kp");
        let mut payload = build_public_key_exchange_payload_v3(&kp, "Alice").expect("build v3");
        let name_pos = EXCHANGE_V3_MAGIC.len() + 2;
        payload[name_pos] = b'M';
        assert!(parse_public_key_exchange(&payload).is_none());
    }

    #[test]
    fn exchange_v2_tampered_key_material_rejected() {
        let kp = generate_identity_keypair().expect("kp");
        let mut payload = build_public_key_exchange_payload_v2(&kp).expect("build v2");
        payload[0] ^= 0xFF; // Подменяем x25519_pk.
        assert!(parse_public_key_exchange(&payload).is_none());
    }

    #[test]
    fn exchange_v1_still_parses() {
        let kp = generate_identity_keypair().expect("kp");
        // Старый формат: x25519_pk || ed25519_pk || sig(x25519_pk).
        let signing_key = SigningKey::from_bytes(
            kp.secret_signing_key
                .as_slice()
                .try_into()
                .expect("ed25519 seed"),
        );
        let classical_sig = signing_key.sign(&kp.public_key).to_bytes().to_vec();

        let mut payload = Vec::new();
        payload.extend_from_slice(&kp.public_key);
        payload.extend_from_slice(&kp.public_signing_key);
        payload.extend_from_slice(&classical_sig);

        let parsed = parse_public_key_exchange(&payload).expect("parse v1");
        assert_eq!(parsed.public_keys.x25519_public, kp.public_key);
        assert_eq!(parsed.public_keys.ed25519_public, kp.public_signing_key);
        assert!(parsed.public_keys.mlkem_public.is_empty());
        assert!(parsed.signature_post_quantum.is_empty());
    }

    #[test]
    fn exchange_invalid_length_or_signature_is_none() {
        let short = vec![0u8; 16];
        assert!(parse_public_key_exchange(&short).is_none());
        assert!(parse_public_key_exchange(b"").is_none());
        // Невалидная подпись ML-DSA → None.
        let kp = generate_identity_keypair().expect("kp");
        let mut payload = build_public_key_exchange_payload_v2(&kp).expect("build");
        let last = payload.len() - 1;
        payload[last] ^= 0xFF;
        assert!(parse_public_key_exchange(&payload).is_none());
    }

    #[test]
    fn derive_peer_id_is_deterministic_in_group() {
        let kp = generate_identity_keypair().expect("kp");
        let id1 = derive_group_peer_id("group-a", &kp.public_key).expect("peer id");
        let id2 = derive_group_peer_id("group-a", &kp.public_key).expect("peer id");
        assert_eq!(id1, id2);
        // hex(SHA-256) = 64 символа.
        assert_eq!(id1.len(), 64);
    }

    #[test]
    fn derive_peer_id_differs_per_device() {
        let a = generate_identity_keypair().expect("a");
        let b = generate_identity_keypair().expect("b");
        let id_a = derive_group_peer_id("group-a", &a.public_key).expect("peer a");
        let id_b = derive_group_peer_id("group-a", &b.public_key).expect("peer b");
        assert_ne!(id_a, id_b);
    }

    #[test]
    fn derive_peer_id_differs_per_group() {
        let kp = generate_identity_keypair().expect("kp");
        let id_g1 = derive_group_peer_id("group-one", &kp.public_key).expect("peer g1");
        let id_g2 = derive_group_peer_id("group-two", &kp.public_key).expect("peer g2");
        // Одно устройство в разных группах — разные peer_id (некоррелируемость).
        assert_ne!(id_g1, id_g2);
    }

    #[test]
    fn derive_peer_id_invalid_length_is_error() {
        let short = vec![0u8; 16];
        assert!(derive_group_peer_id("group-a", &short).is_err());
        assert!(derive_group_peer_id("group-a", b"").is_err());
        // Пустой group_id — ошибка.
        assert!(derive_group_peer_id("", &[0u8; KEY_LEN]).is_err());
    }
}
