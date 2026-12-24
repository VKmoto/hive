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
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use getrandom::fill;
use rusqlite::{params, Connection};
use std::sync::{Arc, Mutex};

use crate::crypto::CryptoError;

/// Длина sender key / ML-KEM shared secret: 32 байта (AES-256 ключ).
const SENDER_KEY_LEN: usize = 32;
/// Длина nonce AES-GCM: 12 байт.
const NONCE_LEN: usize = 12;
/// Длина тега AES-GCM: 16 байт.
const TAG_LEN: usize = 16;
/// Длина публичного/приватного ключа Ed25519: 32 байта.
const ED25519_KEY_LEN: usize = 32;
/// Длина подписи Ed25519: 64 байта.
const ED25519_SIGNATURE_LEN: usize = 64;
/// Префикс домена для AAD упаковки sender key (аналог epoch-wrap).
const SENDER_KEY_WRAP_PREFIX: &[u8] = b"roy-sender-key-wrap-v1";
/// Домен подписи авторства sender-сообщения (SD-4): отделяет материал
/// подписи от любых других подписных материалов проекта.
const SENDER_MESSAGE_DOMAIN: &[u8] = b"roy-sender-message-v1";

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
/// `epoch` и `sender_peer_id` входят в AAD вместе с `group_id`: упаковка
/// одного участника/эпохи не может быть принята за упаковку другого.
/// Возвращает `[nonce (12) || ciphertext || tag (16)]`.
///
/// AAD = `roy-sender-key-wrap-v1:{group_id}:{epoch}:{sender_peer_id}`.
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
    epoch: u32,
    sender_peer_id: &str,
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
    let aad = format!(
        "{}:{}:{}:{}",
        String::from_utf8_lossy(SENDER_KEY_WRAP_PREFIX),
        group_id,
        epoch,
        sender_peer_id
    );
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
/// `group_id`, `epoch`, `sender_peer_id` должны совпадать с переданными при
/// упаковке. Возвращает sender key (32 байта).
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
    epoch: u32,
    sender_peer_id: &str,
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
    let aad = format!(
        "{}:{}:{}:{}",
        String::from_utf8_lossy(SENDER_KEY_WRAP_PREFIX),
        group_id,
        epoch,
        sender_peer_id
    );
    let payload = Payload {
        msg: ciphertext,
        aad: aad.as_bytes(),
    };
    let nonce =
        Nonce::try_from(nonce_bytes).map_err(|_| SenderKeysError::Crypto("nonce".into()))?;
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
    let nonce =
        Nonce::try_from(nonce_bytes).map_err(|_| SenderKeysError::Crypto("nonce".into()))?;
    cipher
        .decrypt(&nonce, payload)
        .map_err(|_| SenderKeysError::Crypto("decrypt failed".into()))
}

/// Контекст группового сообщения: метаданные, к которым привязана
/// подпись авторства ([`encrypt_sender_message`]). Все поля входа в
/// подписываемый материал: подмена группы/эпохи/типа/адресата ломает
/// подпись.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SenderMessageContext {
    /// Идентификатор группы.
    pub group_id: String,
    /// Эпоха sender keys группы (на момент отправки).
    pub epoch: u32,
    /// Идентификатор сообщения (совпадает с AAD шифрования sender key).
    pub message_id: String,
    /// peer_id отправителя (автор сообщения).
    pub sender_peer_id: String,
    /// peer_id получателя (адресат).
    pub recipient: String,
    /// Тип сообщения (например, `text`, `media`).
    pub message_type: String,
}

/// Вход [`encrypt_sender_message`]: контекст, plaintext, sender key
/// отправителя и его приватные подписные ключи (Ed25519 seed и ML-DSA
/// seed, по 32 байта).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EncryptSenderMessageInput {
    /// Контекст сообщения (входит в подписываемый материал).
    pub context: SenderMessageContext,
    /// Plaintext сообщения.
    pub plaintext: Vec<u8>,
    /// Sender key участника группы (32 байта).
    pub sender_key: Vec<u8>,
    /// Приватный ключ Ed25519 (32 байта, seed).
    pub signing_key: Vec<u8>,
    /// Приватный seed ML-DSA-65 (32 байта).
    pub signing_key_pq: Vec<u8>,
}

/// Вход [`decrypt_sender_message`]: контекст, пакет, sender key и
/// публичные ключи отправителя для проверки подписей.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DecryptSenderMessageInput {
    /// Контекст сообщения (входит в проверяемый материал).
    pub context: SenderMessageContext,
    /// Пакет из [`encrypt_sender_message`].
    pub packet: Vec<u8>,
    /// Sender key отправителя (32 байта, из SenderKeysStore).
    pub sender_key: Vec<u8>,
    /// Публичный ключ Ed25519 отправителя (32 байта).
    pub ed25519_public: Vec<u8>,
    /// Публичный verifying key ML-DSA-65 отправителя (1952 байта).
    pub mldsa_public: Vec<u8>,
}

/// Длина length-prefix: u32 LE (4 байта).
const LP_LEN: usize = 4;

/// Length-prefix: `u32 LE` длина + байты (однозначная сериализация
/// переменных полей контекста в материал подписи).
fn lp(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(LP_LEN + bytes.len());
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

/// Материал подписи авторства:
/// `domain || lp(group_id) || epoch_le || lp(message_id) || lp(sender_peer_id)
/// || lp(recipient) || lp(message_type) || lp(packet)`, где
/// domain = `roy-sender-message-v1`, `lp` = u32 LE длина + байты.
/// Используются ВСЕ поля контекста: подмена заголовка/группы/эпохи/типа/
/// адресата ломает подпись.
fn sender_message_material(context: &SenderMessageContext, packet: &[u8]) -> Vec<u8> {
    let mut material = Vec::new();
    material.extend_from_slice(SENDER_MESSAGE_DOMAIN);
    material.extend_from_slice(&lp(context.group_id.as_bytes()));
    material.extend_from_slice(&context.epoch.to_le_bytes());
    material.extend_from_slice(&lp(context.message_id.as_bytes()));
    material.extend_from_slice(&lp(context.sender_peer_id.as_bytes()));
    material.extend_from_slice(&lp(context.recipient.as_bytes()));
    material.extend_from_slice(&lp(context.message_type.as_bytes()));
    material.extend_from_slice(&lp(packet));
    material
}

/// Шифрует и **подписывает авторство** группового сообщения (SD-4): без
/// подписи получатель, знающий лишь симметричный sender key, мог бы
/// подделать автора — подпись привязывает пакет к личности отправителя.
///
/// Порядок:
/// 1. `encrypt_with_sender_key(&plaintext, &context.message_id, &sender_key)`
///    — симметричное шифрование `[nonce (12) || ct || tag (16)]`;
/// 2. подпись материала (см. [`sender_message_material`]) ключами Ed25519
///    (`SigningKey::from_bytes`, `sign`) и ML-DSA-65
///    ([`crate::post_quantum::ml_dsa_sign`]).
///
/// Формат итогового packet:
/// `[sig_ed25519 (64) || sig_mldsa (3309) || encrypted (nonce||ct||tag)]`.
///
/// Подписывается материал по ВСЕМ полям контекста (`group_id`, `epoch`,
/// `message_id`, `sender_peer_id`, `recipient`, `message_type`) плюс сам
/// encrypted-блок: подмена любого поля или шифротекста ломает обе подписи.
///
/// # Errors
///
/// [`SenderKeysError::InvalidKeyLength`] — sender key, Ed25519 seed или
/// ML-DSA seed не 32 байта; [`SenderKeysError::Crypto`] — ошибка шифрования
/// или подписи.
#[uniffi::export]
pub fn encrypt_sender_message(
    input: EncryptSenderMessageInput,
) -> Result<Vec<u8>, SenderKeysError> {
    if input.sender_key.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    if input.signing_key.len() != ED25519_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    if input.signing_key_pq.len() != crate::post_quantum::ML_DSA_SEED_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }

    let encrypted = encrypt_with_sender_key(
        &input.plaintext,
        &input.context.message_id,
        &input.sender_key,
    )?;

    let material = sender_message_material(&input.context, &encrypted);
    let sk = SigningKey::from_bytes(
        input
            .signing_key
            .as_slice()
            .try_into()
            .map_err(|_| SenderKeysError::Crypto("invalid ed25519 key".into()))?,
    );
    let sig_ed = sk.sign(&material).to_bytes();
    let sig_pq = crate::post_quantum::ml_dsa_sign(&input.signing_key_pq, &material)
        .map_err(|_| SenderKeysError::Crypto("ml-dsa sign failed".into()))?;

    let mut packet = Vec::with_capacity(
        ED25519_SIGNATURE_LEN + crate::post_quantum::ML_DSA_SIGNATURE_LEN + encrypted.len(),
    );
    packet.extend_from_slice(&sig_ed);
    packet.extend_from_slice(&sig_pq);
    packet.extend_from_slice(&encrypted);
    Ok(packet)
}

/// Дешифрует и **проверяет подпись авторства** группового сообщения
/// (обратна [`encrypt_sender_message`], SD-4).
///
/// Fail-closed: сначала проверяются обе подписи (Ed25519 `verify_strict` и
/// [`crate::post_quantum::ml_dsa_verify`]) по материалу со ВСЕМИ полями
/// контекста; при любой неверной подписи —
/// [`SenderKeysError::Crypto`] («sender signature invalid») **до**
/// расшифровки. Только затем payload расшифровывается sender key'ом
/// ([`decrypt_with_sender_key`]).
///
/// Формат packet:
/// `[sig_ed25519 (64) || sig_mldsa (3309) || encrypted (nonce||ct||tag)]`.
///
/// # Errors
///
/// [`SenderKeysError::PacketTooShort`] — пакет короче
/// `64 + 3309 + 12 + 16`; [`SenderKeysError::InvalidKeyLength`] — sender
/// key, Ed25519 public key или ML-DSA public key невалидной длины;
/// [`SenderKeysError::Crypto`] — подпись не прошла проверку или дешифровка
/// не удалась (ключ/AAD не совпадают).
#[uniffi::export]
pub fn decrypt_sender_message(
    input: DecryptSenderMessageInput,
) -> Result<Vec<u8>, SenderKeysError> {
    if input.sender_key.len() != SENDER_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    if input.ed25519_public.len() != ED25519_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    if input.mldsa_public.len() != crate::post_quantum::ML_DSA_PUBLIC_KEY_LEN {
        return Err(SenderKeysError::InvalidKeyLength);
    }
    let min_len =
        ED25519_SIGNATURE_LEN + crate::post_quantum::ML_DSA_SIGNATURE_LEN + NONCE_LEN + TAG_LEN;
    if input.packet.len() < min_len {
        return Err(SenderKeysError::PacketTooShort);
    }

    let (sig_ed, rest) = input.packet.split_at(ED25519_SIGNATURE_LEN);
    let (sig_pq, encrypted) = rest.split_at(crate::post_quantum::ML_DSA_SIGNATURE_LEN);

    let material = sender_message_material(&input.context, encrypted);
    let vk = VerifyingKey::from_bytes(
        input
            .ed25519_public
            .as_slice()
            .try_into()
            .map_err(|_| SenderKeysError::Crypto("invalid ed25519 public key".into()))?,
    )
    .map_err(|_| SenderKeysError::Crypto("invalid ed25519 public key".into()))?;
    let ed_sig = ed25519_dalek::Signature::try_from(sig_ed)
        .map_err(|_| SenderKeysError::Crypto("invalid ed25519 signature".into()))?;
    vk.verify_strict(&material, &ed_sig)
        .map_err(|_| SenderKeysError::Crypto("sender signature invalid".into()))?;
    let pq_ok =
        crate::post_quantum::ml_dsa_verify(&input.mldsa_public, &material, sig_pq).unwrap_or(false);
    if !pq_ok {
        return Err(SenderKeysError::Crypto("sender signature invalid".into()));
    }

    decrypt_with_sender_key(encrypted, &input.context.message_id, &input.sender_key)
}

/// Ошибка хранилища sender keys. Реализует `std::error::Error` и
/// `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum SenderKeysStoreError {
    /// Ошибка SQLite (открытие файла, запрос).
    Database(String),
}

impl std::fmt::Display for SenderKeysStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SenderKeysStoreError::Database(msg) => write!(f, "sender keys store error: {msg}"),
        }
    }
}

impl std::error::Error for SenderKeysStoreError {}

impl From<rusqlite::Error> for SenderKeysStoreError {
    fn from(e: rusqlite::Error) -> Self {
        SenderKeysStoreError::Database(e.to_string())
    }
}

/// Хранилище sender keys участников группы (этап 17, spec §23.10).
///
/// SQLite `roy_sender_keys.db`: таблица `sender_keys` —
/// `(group_id, sender_peer_id, epoch, sender_key_blob)`. `sender_key_blob`
/// — sender key участника, **зашифрованный ключом Android Keystore** на
/// стороне клиента (keystoreEncrypt/Decrypt — лямбды из MainActivity). Rust-
/// ядро operates с непрозрачным blob'ом: при чтении из БД plaintext ключа
/// не существует (паттерн [`crate::identity_store::IdentityStore`]).
///
/// Ключ уникален по `(group_id, sender_peer_id, epoch)`: при rekey (смена
/// эпохи) добавляется новая запись, старые эпохи можно чистить.
#[derive(Debug, uniffi::Object)]
pub struct SenderKeysStore {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl SenderKeysStore {
    /// Открывает (или создаёт) хранилище sender keys по пути к файлу SQLite.
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, SenderKeysStoreError> {
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Сохраняет sender key участника `sender` для группы `group` в эпохе
    /// `epoch`. `sender_key_blob` — зашифрованный Keystore-ключом blob.
    /// Идемпотентно (INSERT OR REPLACE по ключу).
    pub fn save_sender_key(
        &self,
        group: &str,
        sender: &str,
        epoch: u32,
        sender_key_blob: &[u8],
    ) -> Result<(), SenderKeysStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "INSERT OR REPLACE INTO sender_keys
             (group_id, sender_peer_id, epoch, sender_key_blob)
             VALUES (?1, ?2, ?3, ?4)",
            params![group, sender, epoch as i64, sender_key_blob],
        )?;
        Ok(())
    }

    /// Возвращает sender key blob участника `sender` для группы `group`
    /// или `None`, если ключ не сохранялся.
    pub fn get_sender_key(
        &self,
        group: &str,
        sender: &str,
        epoch: u32,
    ) -> Result<Option<Vec<u8>>, SenderKeysStoreError> {
        let conn = self.lock()?;
        let result: Result<Vec<u8>, rusqlite::Error> = conn.query_row(
            "SELECT sender_key_blob FROM sender_keys
             WHERE group_id = ?1 AND sender_peer_id = ?2 AND epoch = ?3",
            params![group, sender, epoch as i64],
            |row| row.get(0),
        );
        match result {
            Ok(blob) => Ok(Some(blob)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(SenderKeysStoreError::Database(e.to_string())),
        }
    }

    /// Возвращает список sender'ов группы `group` (peer_id), у которых есть
    /// sender key в эпохе `epoch`.
    pub fn list_senders(
        &self,
        group: &str,
        epoch: u32,
    ) -> Result<Vec<String>, SenderKeysStoreError> {
        let conn = self.lock()?;
        let mut stmt = conn.prepare(
            "SELECT sender_peer_id FROM sender_keys
             WHERE group_id = ?1 AND epoch = ?2
             ORDER BY sender_peer_id ASC",
        )?;
        let rows = stmt.query_map(params![group, epoch as i64], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Удаляет sender key участника `sender` для группы `group` (например,
    /// при leave/remove участника или при очистке старых эпох).
    pub fn delete_sender_key(
        &self,
        group: &str,
        sender: &str,
        epoch: u32,
    ) -> Result<(), SenderKeysStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "DELETE FROM sender_keys
             WHERE group_id = ?1 AND sender_peer_id = ?2 AND epoch = ?3",
            params![group, sender, epoch as i64],
        )?;
        Ok(())
    }

    /// Удаляет все sender keys группы, кроме указанной актуальной эпохи.
    /// Вызывать только после успешной ротации и распространения новых ключей:
    /// старые эпохи больше не нужны для расшифровки будущих сообщений и
    /// должны быть уничтожены для forward secrecy.
    pub fn prune_old_sender_keys(
        &self,
        group: &str,
        keep_epoch: u32,
    ) -> Result<u64, SenderKeysStoreError> {
        let conn = self.lock()?;
        let deleted = conn.execute(
            "DELETE FROM sender_keys WHERE group_id = ?1 AND epoch <> ?2",
            params![group, keep_epoch as i64],
        )?;
        Ok(deleted as u64)
    }
}

impl SenderKeysStore {
    /// Берёт блокировку соединения; паника только при отравленном мьютексе.
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, SenderKeysStoreError> {
        self.conn
            .lock()
            .map_err(|_| SenderKeysStoreError::Database("mutex poisoned".to_owned()))
    }

    /// Создаёт схему хранилища sender keys.
    fn init_schema(&self) -> Result<(), SenderKeysStoreError> {
        let conn = self.lock()?;
        conn.execute(
            "CREATE TABLE IF NOT EXISTS sender_keys (
                group_id TEXT NOT NULL,
                sender_peer_id TEXT NOT NULL,
                epoch INTEGER NOT NULL,
                sender_key_blob BLOB NOT NULL,
                PRIMARY KEY (group_id, sender_peer_id, epoch)
             )",
            [],
        )?;
        Ok(())
    }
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
        let wrapped =
            wrap_sender_key_for_member(&sender_key, &encaps.shared_secret, "group-1", 3, "alice")
                .expect("wrap");
        // Получатель дешифрует общий секрет своим secret seed.
        let shared = crate::post_quantum::ml_kem_decapsulate(&kp.secret_seed, &encaps.ciphertext)
            .expect("decaps");
        let unwrapped =
            unwrap_sender_key_for_member(&wrapped, &shared, "group-1", 3, "alice").expect("unwrap");
        assert_eq!(sender_key, unwrapped);
    }

    #[test]
    fn sender_key_wrong_group_fails() {
        let sender_key = generate_sender_key().expect("sender key");
        let kp = generate_ml_kem_keypair().expect("kem keypair");
        let encaps = ml_kem_encapsulate(&kp.public_key).expect("encaps");
        let wrapped =
            wrap_sender_key_for_member(&sender_key, &encaps.shared_secret, "group-1", 3, "alice")
                .expect("wrap");
        // Дешифровка под другую группу —fail (AAD не совпадает).
        let result =
            unwrap_sender_key_for_member(&wrapped, &encaps.shared_secret, "group-2", 3, "alice");
        assert!(result.is_err());
    }

    #[test]
    fn sender_key_wrap_binds_epoch_and_sender() {
        let sender_key = generate_sender_key().expect("sender key");
        let kp = generate_ml_kem_keypair().expect("kem keypair");
        let encaps = ml_kem_encapsulate(&kp.public_key).expect("encaps");
        let wrapped =
            wrap_sender_key_for_member(&sender_key, &encaps.shared_secret, "group-1", 3, "alice")
                .expect("wrap");
        // Другая эпоха и другой владелец ключа не проходят проверку AAD.
        let wrong_epoch =
            unwrap_sender_key_for_member(&wrapped, &encaps.shared_secret, "group-1", 4, "alice");
        let wrong_sender =
            unwrap_sender_key_for_member(&wrapped, &encaps.shared_secret, "group-1", 3, "bob");
        assert!(wrong_epoch.is_err());
        assert!(wrong_sender.is_err());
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

    #[test]
    fn sender_keys_store_roundtrip() {
        let store = SenderKeysStore::open(":memory:").expect("open store");
        let blob = vec![1u8; 32];
        store
            .save_sender_key("group-1", "alice", 0, &blob)
            .expect("save");
        let got = store
            .get_sender_key("group-1", "alice", 0)
            .expect("get")
            .expect("some");
        assert_eq!(blob, got);
        let senders = store.list_senders("group-1", 0).expect("list");
        assert_eq!(senders, vec!["alice".to_owned()]);
    }

    #[test]
    fn sender_keys_store_epoch_isolation() {
        let store = SenderKeysStore::open(":memory:").expect("open store");
        store
            .save_sender_key("group-1", "alice", 0, &[1u8; 32])
            .expect("save e0");
        store
            .save_sender_key("group-1", "alice", 1, &[2u8; 32])
            .expect("save e1");
        // Разные эпохи — разные ключи.
        let e0 = store
            .get_sender_key("group-1", "alice", 0)
            .expect("get")
            .expect("some");
        let e1 = store
            .get_sender_key("group-1", "alice", 1)
            .expect("get")
            .expect("some");
        assert_ne!(e0, e1);
        // list_senders по эпохе.
        let senders_e1 = store.list_senders("group-1", 1).expect("list");
        assert_eq!(senders_e1, vec!["alice".to_owned()]);
    }

    #[test]
    fn sender_keys_store_delete() {
        let store = SenderKeysStore::open(":memory:").expect("open store");
        store
            .save_sender_key("group-1", "alice", 0, &[1u8; 32])
            .expect("save");
        store
            .delete_sender_key("group-1", "alice", 0)
            .expect("delete");
        let got = store.get_sender_key("group-1", "alice", 0).expect("get");
        assert!(got.is_none());
    }

    /// Полные входные данные для подписанного sender-сообщения (SD-4):
    /// sender key, ключевая пара Identity и контекст по умолчанию.
    struct SignedSenderFixture {
        sender_key: Vec<u8>,
        signing_key: Vec<u8>,
        signing_key_pq: Vec<u8>,
        ed25519_public: Vec<u8>,
        mldsa_public: Vec<u8>,
        context: SenderMessageContext,
    }

    fn fixture() -> SignedSenderFixture {
        let kp = crate::identity::generate_identity_keypair().expect("identity keypair");
        SignedSenderFixture {
            sender_key: vec![7u8; SENDER_KEY_LEN],
            signing_key: kp.secret_signing_key,
            signing_key_pq: kp.secret_signing_key_pq,
            ed25519_public: kp.public_signing_key,
            mldsa_public: kp.public_signing_key_pq,
            context: SenderMessageContext {
                group_id: "group-1".to_owned(),
                epoch: 3,
                message_id: "msg-1".to_owned(),
                sender_peer_id: "alice".to_owned(),
                recipient: "bob".to_owned(),
                message_type: "text".to_owned(),
            },
        }
    }

    fn encrypt_input(f: &SignedSenderFixture, plaintext: &[u8]) -> EncryptSenderMessageInput {
        EncryptSenderMessageInput {
            context: f.context.clone(),
            plaintext: plaintext.to_vec(),
            sender_key: f.sender_key.clone(),
            signing_key: f.signing_key.clone(),
            signing_key_pq: f.signing_key_pq.clone(),
        }
    }

    fn decrypt_input(f: &SignedSenderFixture, packet: &[u8]) -> DecryptSenderMessageInput {
        DecryptSenderMessageInput {
            context: f.context.clone(),
            packet: packet.to_vec(),
            sender_key: f.sender_key.clone(),
            ed25519_public: f.ed25519_public.clone(),
            mldsa_public: f.mldsa_public.clone(),
        }
    }

    #[test]
    fn signed_sender_message_roundtrip() {
        let f = fixture();
        let plaintext = b"hello group, signed authorship".to_vec();
        let packet = encrypt_sender_message(encrypt_input(&f, &plaintext)).expect("encrypt");
        let decrypted = decrypt_sender_message(decrypt_input(&f, &packet)).expect("decrypt");
        assert_eq!(plaintext, decrypted);
        // Формат: sig_ed (64) || sig_pq (3309) || encrypted (>= nonce+tag).
        assert!(
            packet.len()
                >= ED25519_SIGNATURE_LEN
                    + crate::post_quantum::ML_DSA_SIGNATURE_LEN
                    + NONCE_LEN
                    + TAG_LEN
        );
    }

    #[test]
    fn signed_sender_message_tampered_context_fails() {
        let f = fixture();
        let packet = encrypt_sender_message(encrypt_input(&f, b"payload")).expect("encrypt");
        // Подмена каждого значимого поля контекста ломает подпись авторства.
        for (field, tampered) in [
            ("recipient", "eve"),
            ("message_id", "msg-2"),
            ("sender_peer_id", "mallory"),
            ("message_type", "media"),
        ] {
            let mut ctx = f.context.clone();
            match field {
                "recipient" => ctx.recipient = tampered.to_owned(),
                "message_id" => ctx.message_id = tampered.to_owned(),
                "sender_peer_id" => ctx.sender_peer_id = tampered.to_owned(),
                _ => ctx.message_type = tampered.to_owned(),
            }
            let input = DecryptSenderMessageInput {
                context: ctx,
                ..decrypt_input(&f, &packet)
            };
            assert!(
                decrypt_sender_message(input).is_err(),
                "tampered {field} must fail"
            );
        }
        // Подмена epoch.
        let mut ctx = f.context.clone();
        ctx.epoch = 4;
        let input = DecryptSenderMessageInput {
            context: ctx,
            ..decrypt_input(&f, &packet)
        };
        assert!(decrypt_sender_message(input).is_err());
        // Подмена group_id.
        let mut ctx = f.context.clone();
        ctx.group_id = "group-2".to_owned();
        let input = DecryptSenderMessageInput {
            context: ctx,
            ..decrypt_input(&f, &packet)
        };
        assert!(decrypt_sender_message(input).is_err());
    }

    #[test]
    fn signed_sender_message_wrong_ed25519_key_fails() {
        let f = fixture();
        let other = crate::identity::generate_identity_keypair().expect("other keypair");
        let packet = encrypt_sender_message(encrypt_input(&f, b"payload")).expect("encrypt");
        let mut input = decrypt_input(&f, &packet);
        input.ed25519_public = other.public_signing_key;
        let result = decrypt_sender_message(input);
        assert_eq!(
            result,
            Err(SenderKeysError::Crypto("sender signature invalid".into()))
        );
    }

    #[test]
    fn signed_sender_message_wrong_mldsa_key_fails() {
        let f = fixture();
        let other = crate::identity::generate_identity_keypair().expect("other keypair");
        let packet = encrypt_sender_message(encrypt_input(&f, b"payload")).expect("encrypt");
        let mut input = decrypt_input(&f, &packet);
        input.mldsa_public = other.public_signing_key_pq;
        let result = decrypt_sender_message(input);
        assert_eq!(
            result,
            Err(SenderKeysError::Crypto("sender signature invalid".into()))
        );
    }

    #[test]
    fn signed_sender_message_tampered_ciphertext_fails() {
        let f = fixture();
        let mut packet = encrypt_sender_message(encrypt_input(&f, b"payload")).expect("encrypt");
        // Подмена байта шифротекста (после двух подписей): материал
        // подписи не совпадёт — fail до расшифровки.
        let last = packet.len() - 1;
        packet[last] ^= 0x01;
        let result = decrypt_sender_message(decrypt_input(&f, &packet));
        assert_eq!(
            result,
            Err(SenderKeysError::Crypto("sender signature invalid".into()))
        );
    }

    #[test]
    fn signed_sender_message_wrong_sender_key_fails_after_valid_signature() {
        let f = fixture();
        let packet = encrypt_sender_message(encrypt_input(&f, b"payload")).expect("encrypt");
        // Подписи валидны, но sender key чужой: дешифровка (тег AES-GCM)
        // падает ПОСЛЕ проверки подписей.
        let mut input = decrypt_input(&f, &packet);
        input.sender_key = vec![9u8; SENDER_KEY_LEN];
        let result = decrypt_sender_message(input);
        assert!(matches!(result, Err(SenderKeysError::Crypto(_))));
    }

    #[test]
    fn signed_sender_message_packet_too_short() {
        let f = fixture();
        let mut input = decrypt_input(&f, &[]);
        input.packet = vec![0u8; 10];
        assert_eq!(
            decrypt_sender_message(input),
            Err(SenderKeysError::PacketTooShort)
        );
    }

    #[test]
    fn signed_sender_message_invalid_key_lengths() {
        let f = fixture();
        // Короткий sender_key на encrypt.
        let mut input = encrypt_input(&f, b"payload");
        input.sender_key = vec![0u8; 16];
        assert_eq!(
            encrypt_sender_message(input),
            Err(SenderKeysError::InvalidKeyLength)
        );
        // Короткий signing_key на encrypt.
        let mut input = encrypt_input(&f, b"payload");
        input.signing_key = vec![0u8; 16];
        assert_eq!(
            encrypt_sender_message(input),
            Err(SenderKeysError::InvalidKeyLength)
        );
        // Короткий signing_key_pq на encrypt.
        let mut input = encrypt_input(&f, b"payload");
        input.signing_key_pq = vec![0u8; 16];
        assert_eq!(
            encrypt_sender_message(input),
            Err(SenderKeysError::InvalidKeyLength)
        );
        // Короткий ed25519_public на decrypt.
        let mut input = decrypt_input(&f, &[]);
        input.ed25519_public = vec![0u8; 16];
        assert_eq!(
            decrypt_sender_message(input),
            Err(SenderKeysError::InvalidKeyLength)
        );
        // Короткий mldsa_public на decrypt.
        let mut input = decrypt_input(&f, &[]);
        input.mldsa_public = vec![0u8; 16];
        assert_eq!(
            decrypt_sender_message(input),
            Err(SenderKeysError::InvalidKeyLength)
        );
    }

    #[test]
    fn prune_old_sender_keys_keeps_only_current_epoch_in_group() {
        let store = SenderKeysStore::open(":memory:").expect("open store");
        for epoch in 0..3u32 {
            store
                .save_sender_key("group-1", "alice", epoch, &[epoch as u8; 32])
                .expect("save");
        }
        store
            .save_sender_key("group-2", "alice", 0, &[9u8; 32])
            .expect("save other group");
        let deleted = store
            .prune_old_sender_keys("group-1", 2)
            .expect("prune");
        assert_eq!(deleted, 2);
        assert!(store
            .get_sender_key("group-1", "alice", 0)
            .expect("get old 0")
            .is_none());
        assert!(store
            .get_sender_key("group-1", "alice", 1)
            .expect("get old 1")
            .is_none());
        assert!(store
            .get_sender_key("group-1", "alice", 2)
            .expect("get keep")
            .is_some());
        assert!(store
            .get_sender_key("group-2", "alice", 0)
            .expect("other group")
            .is_some());
    }
}
