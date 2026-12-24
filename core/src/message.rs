//! Модель сообщения (спецификация v2.1, разделы 2.3, 4, 5.2).
//!
//! Дедупликация вынесена в персистентный [`crate::dedup::Dedup`] (SQLite,
//! переживает рестарт приложения).

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};

use crate::crypto::CryptoError;
use crate::identity::IdentityKeyPair;
use crate::post_quantum::{ml_dsa_sign, ml_dsa_verify};
use crate::types::{ForwardedFrom, MessageId, MessageType, PeerId, Priority};

/// Сообщение, создаваемое отправителем.
///
/// [`MessageId`] заполняется отправителем и используется для дедупликации
/// в mesh (раздел 2.3) и на gateway (раздел 5.2). [`size_bytes`] — размер
/// в байтах; он учитывается при ограничениях очереди (раздел 5.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct Message {
    pub id: MessageId,
    pub sender: PeerId,
    pub recipient: PeerId,
    pub message_type: MessageType,
    pub priority: Priority,
    pub payload: Vec<u8>,
    pub size_bytes: u64,
    /// Метаданные пересылки (раздел 4.4). Присутствуют только у пересланных.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forwarded_from: Option<ForwardedFrom>,
}

impl Message {
    /// Создаёт сообщение с приоритетом по умолчанию из [`MessageType`].
    pub fn new(
        id: MessageId,
        sender: PeerId,
        recipient: PeerId,
        message_type: MessageType,
        payload: Vec<u8>,
    ) -> Self {
        let priority = message_type.default_priority();
        let size_bytes = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        Self {
            id,
            sender,
            recipient,
            message_type,
            priority,
            payload,
            size_bytes,
            forwarded_from: None,
        }
    }

    /// Проставляет метаданные пересылки (раздел 4.4).
    pub fn with_forwarded_from(mut self, forwarded_from: ForwardedFrom) -> Self {
        self.forwarded_from = Some(forwarded_from);
        self
    }
}

/// Создаёт служебное сообщение подтверждения доставки [`MessageType::DeliveryAck`]
/// (раздел 5.5).
///
/// `acked_id` — identifier исходного сообщения, доставка которого
/// подтверждается; `is_read` — подтверждение прочтения (true) или доставки
/// (false). Payload: `[kind:u8][acked_id:UTF-8]`, где kind=0=delivered,
/// kind=1=read. ACK адресзуется исходному отправителю (`sender` ←
/// `recipient` исходного), приоритет высокий
/// ([`MessageType::DeliveryAck::default_priority`]).
#[uniffi::export]
pub fn build_delivery_ack_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    acked_id: String,
    is_read: bool,
) -> Message {
    let kind = if is_read { 1u8 } else { 0u8 };
    let mut payload = Vec::with_capacity(1 + acked_id.len());
    payload.push(kind);
    payload.extend_from_slice(acked_id.as_bytes());
    Message::new(id, sender, recipient, MessageType::DeliveryAck, payload)
}

/// Извлекает identifier подтверждённого сообщения из payload
/// [`MessageType::DeliveryAck`]. Возвращает `None`, если payload невалиден
/// (пустой или не UTF-8).
#[uniffi::export]
pub fn delivery_ack_acked_id(message: &Message) -> Option<String> {
    if message.payload.is_empty() {
        return None;
    }
    String::from_utf8(message.payload[1..].to_vec()).ok()
}

/// Извлекает флаг «прочтение» из payload [`MessageType::DeliveryAck`].
/// Возвращает `None`, если payload пустой.
#[uniffi::export]
pub fn delivery_ack_is_read(message: &Message) -> Option<bool> {
    if message.payload.is_empty() {
        return None;
    }
    Some(message.payload[0] == 1)
}

/// Создаёт личное сообщение [`MessageType::Direct`] (разделы 3, 7).
///
/// Payload — текст DM. Приоритет высокий (DM — текст, не медиа). DM
/// шифруются ключом пары отправителя и получателя на стороне клиента
/// (`derive_dm_key` + `encrypt_message`); ядро только моделирует сообщение.
#[uniffi::export]
pub fn build_direct_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    payload: Vec<u8>,
) -> Message {
    Message::new(id, sender, recipient, MessageType::Direct, payload)
}

/// Создаёт сообщение реакции [`MessageType::Reaction`] (раздел 15.9).
///
/// `message_id` — id сообщения, на которое ставится реакция; `emoji` —
/// символ эмодзи. Payload — JSON `{"message_id": id, "emoji": "👍"}`.
/// Реакция адресует всем участникам чата (`recipient` = `group_id` или
/// peer_id DM-партнёра). Приоритет высокий (служебное, как ACK).
#[uniffi::export]
pub fn build_reaction_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    message_id: String,
    emoji: String,
) -> Message {
    let payload = serde_json::json!({
        "message_id": message_id,
        "emoji": emoji,
    })
    .to_string()
    .into_bytes();
    Message::new(id, sender, recipient, MessageType::Reaction, payload)
}

/// Парсит payload [`MessageType::Reaction`]: (message_id, emoji).
/// Возвращает `None`, если payload не валидный JSON или не содержит полей.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ReactionData {
    pub message_id: String,
    pub emoji: String,
}

#[uniffi::export]
pub fn parse_reaction(message: &Message) -> Option<ReactionData> {
    let json: serde_json::Value = serde_json::from_slice(&message.payload).ok()?;
    let message_id = json.get("message_id")?.as_str()?.to_string();
    let emoji = json.get("emoji")?.as_str()?.to_string();
    Some(ReactionData { message_id, emoji })
}

/// Данные секрета эпохи группы ([`MessageType::EpochSecret`]).
///
/// `kem_ciphertext` — ML-KEM ciphertext (1088 байт), инкапсулированный под
/// публичный ML-KEM ключ получателя; получатель дешифрует его своим
/// приватным ML-KEM seed и получает общий секрет. `wrapped` — секрет эпохи,
/// упакованный под этот общий секрет (`wrap_group_secret_for_member`).
/// `group_id` и `epoch` — метаданные для проверки соответствия.
///
/// Подписи (Ed25519 + ML-DSA) проверяются в [`parse_epoch_secret`] и здесь
/// не возвращаются: получателю они не нужны после проверки.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EpochSecretData {
    pub group_id: String,
    pub epoch: u32,
    pub kem_ciphertext: Vec<u8>,
    pub wrapped: Vec<u8>,
}

/// Входные данные для построения [`MessageType::EpochSecret`]
/// (welcome-звезда, этап B / §24). Record вместо 9 аргументов функции —
/// idiomatic для uniffi и обходит clippy `too_many_arguments`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EpochSecretInput {
    pub id: String,
    pub sender: PeerId,
    pub recipient: PeerId,
    pub group_id: String,
    pub epoch: u32,
    /// ML-KEM ciphertext (инкапсулирован под ML-KEM ключ получателя).
    pub kem_ciphertext: Vec<u8>,
    /// Секрет эпохи, упакованный под общий ML-KEM секрет.
    pub wrapped: Vec<u8>,
    /// Приватный ключ Ed25519 отправителя (32 байта).
    pub signing_key: Vec<u8>,
    /// Приватный seed ML-DSA отправителя (32 байта).
    pub signing_key_pq: Vec<u8>,
}

/// Префикс-домен подписи секрета эпохи: отделяет материал подписи от
/// других подписываемых структур (domain separation).
const EPOCH_SECRET_SIGN_PREFIX: &[u8] = b"roy-epoch-secret-v1";

/// Материал подписи секрета эпохи: префикс домена + ciphertext + wrapped.
/// Подпись покрывает все передаваемые байты секрета — подмена любого из
/// них делает подпись невалидной.
fn epoch_secret_material(kem_ciphertext: &[u8], wrapped: &[u8]) -> Vec<u8> {
    let mut material =
        Vec::with_capacity(EPOCH_SECRET_SIGN_PREFIX.len() + kem_ciphertext.len() + wrapped.len());
    material.extend_from_slice(EPOCH_SECRET_SIGN_PREFIX);
    material.extend_from_slice(kem_ciphertext);
    material.extend_from_slice(wrapped);
    material
}

/// Создаёт служебное сообщение секрета эпохи [`MessageType::EpochSecret`]
/// (welcome-звезда, этап B / §24, SECURITY_DEBT SD-1).
///
/// Payload — JSON `{"group_id": .., "epoch": .., "kem_ciphertext": base64,
/// "wrapped": base64, "sig_ed25519": base64, "sig_mldsa": base64}`.
/// `kem_ciphertext` инкапсулирован под ML-KEM ключ получателя; `wrapped` —
/// секрет эпохи, упакованный под общий ML-KEM секрет. Двойная подпись
/// (Ed25519 + ML-DSA) ставится по материалу [`epoch_secret_material`] —
/// аутентификация отправителя: получатель проверяет её по сохранённым
/// ключам отправителя ([`parse_epoch_secret`]). Приоритет высокий.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — подписные ключи невалидной длины или
/// ошибка ML-DSA подписи.
#[uniffi::export]
pub fn build_epoch_secret_message(input: EpochSecretInput) -> Result<Message, CryptoError> {
    let material = epoch_secret_material(&input.kem_ciphertext, &input.wrapped);
    let sk = SigningKey::from_bytes(
        input
            .signing_key
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::KeyDerivation)?,
    );
    let sig_classical = sk.sign(&material).to_bytes().to_vec();
    let sig_pq =
        ml_dsa_sign(&input.signing_key_pq, &material).map_err(|_| CryptoError::KeyDerivation)?;
    let payload = serde_json::json!({
        "group_id": input.group_id,
        "epoch": input.epoch,
        "kem_ciphertext": STANDARD.encode(&input.kem_ciphertext),
        "wrapped": STANDARD.encode(&input.wrapped),
        "sig_ed25519": STANDARD.encode(&sig_classical),
        "sig_mldsa": STANDARD.encode(&sig_pq),
    })
    .to_string()
    .into_bytes();
    Ok(Message::new(
        input.id,
        input.sender,
        input.recipient,
        MessageType::EpochSecret,
        payload,
    ))
}

/// Разбирает и **проверяет подпись** payload [`MessageType::EpochSecret`].
///
/// Возвращает `None`, если payload невалидный JSON, base64-поля не
/// декодируются или **любая из двух подписей не прошла проверку** по
/// ключам отправителя (`sender_ed25519_public`, `sender_mldsa_public` —
/// сохранённые в IdentityStore ключи, установленные через подписанный
/// обмен ключей). Fail-closed: неподписанный/поддельный секрет отклоняется —
/// подмена pq_secret невозможна без ключей отправителя.
#[uniffi::export]
pub fn parse_epoch_secret(
    message: &Message,
    sender_ed25519_public: &[u8],
    sender_mldsa_public: &[u8],
) -> Option<EpochSecretData> {
    if message.message_type != MessageType::EpochSecret {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&message.payload).ok()?;
    let group_id = json.get("group_id")?.as_str()?.to_string();
    let epoch = u32::try_from(json.get("epoch")?.as_u64()?).ok()?;
    let kem_ciphertext = STANDARD
        .decode(json.get("kem_ciphertext")?.as_str()?)
        .ok()?;
    let wrapped = STANDARD.decode(json.get("wrapped")?.as_str()?).ok()?;
    if kem_ciphertext.len() != crate::post_quantum::ML_KEM_CIPHERTEXT_LEN {
        return None;
    }
    let sig_classical = STANDARD.decode(json.get("sig_ed25519")?.as_str()?).ok()?;
    let sig_pq = STANDARD.decode(json.get("sig_mldsa")?.as_str()?).ok()?;
    // Проверка подписей по материалу: обе должны пройти (гибрид стойкости).
    let material = epoch_secret_material(&kem_ciphertext, &wrapped);
    let vk = ed25519_dalek::VerifyingKey::try_from(sender_ed25519_public).ok()?;
    let sig = ed25519_dalek::Signature::try_from(sig_classical.as_slice()).ok()?;
    vk.verify_strict(&material, &sig).ok()?;
    let pq_ok = ml_dsa_verify(sender_mldsa_public, &material, &sig_pq).unwrap_or(false);
    if !pq_ok {
        return None;
    }
    Some(EpochSecretData {
        group_id,
        epoch,
        kem_ciphertext,
        wrapped,
    })
}

/// Данные дистрибуции sender key ([`MessageType::SenderKeyDistribution`],
/// этап 17, spec §23.10 п.3).
///
/// Sender key участника, упакованный под ML-KEM общий секрет получателя
/// (звезда). `kem_ciphertext` нужен получателю для декапсуляции общего
/// секрета его приватным ML-KEM seed; `wrapped_sender_key` затем
/// расшифровывается этим общим секретом. Подпись отправителя
/// аутентифицирует источник.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SenderKeyDistributionData {
    pub group_id: String,
    pub epoch: u32,
    /// peer_id отправителя sender key (владелец ключа).
    pub sender_peer_id: PeerId,
    /// ML-KEM ciphertext (1088 байт), инкапсулированный под публичный ключ
    /// получателя.
    pub kem_ciphertext: Vec<u8>,
    /// Sender key, упакованный под общий ML-KEM секрет получателя.
    pub wrapped_sender_key: Vec<u8>,
}

/// Входные данные для построения [`MessageType::SenderKeyDistribution`].
/// Record вместо множества аргументов — idiomatic для uniffi и обходит
/// clippy `too_many_arguments`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SenderKeyDistributionInput {
    pub id: String,
    pub sender: PeerId,
    pub recipient: PeerId,
    pub group_id: String,
    pub epoch: u32,
    /// peer_id владельца sender key (обычно == sender).
    pub sender_peer_id: PeerId,
    /// ML-KEM ciphertext (1088 байт), инкапсулированный под публичный ключ
    /// получателя.
    pub kem_ciphertext: Vec<u8>,
    /// Sender key, упакованный под общий ML-KEM секрет получателя.
    pub wrapped_sender_key: Vec<u8>,
    /// Приватный ключ Ed25519 отправителя (32 байта).
    pub signing_key: Vec<u8>,
    /// Приватный seed ML-DSA отправителя (32 байта).
    pub signing_key_pq: Vec<u8>,
}

/// Префикс-домен подписи дистрибуции sender key (domain separation).
const SENDER_KEY_DIST_SIGN_PREFIX: &[u8] = b"roy-sender-key-dist-v1";

/// Кодирует байтовую строку с длиной (u32 LE) в материал подписи, чтобы
/// границы изменяемых полей были однозначными.
fn push_len_prefixed(material: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    material.extend_from_slice(&len.to_le_bytes());
    material.extend_from_slice(bytes);
}

/// Материал подписи дистрибуции sender key: префикс домена + group_id +
/// epoch + sender_peer_id + recipient + kem_ciphertext + wrapped_sender_key.
/// Подпись покрывает все передаваемые поля — подмена любого из них делает
/// подпись невалидной.
fn sender_key_dist_material(
    group_id: &str,
    epoch: u32,
    sender_peer_id: &str,
    recipient: &str,
    kem_ciphertext: &[u8],
    wrapped_sender_key: &[u8],
) -> Vec<u8> {
    let mut material = Vec::new();
    material.extend_from_slice(SENDER_KEY_DIST_SIGN_PREFIX);
    push_len_prefixed(&mut material, group_id.as_bytes());
    material.extend_from_slice(&epoch.to_le_bytes());
    push_len_prefixed(&mut material, sender_peer_id.as_bytes());
    push_len_prefixed(&mut material, recipient.as_bytes());
    push_len_prefixed(&mut material, kem_ciphertext);
    push_len_prefixed(&mut material, wrapped_sender_key);
    material
}

/// Создаёт служебное сообщение дистрибуции sender key
/// ([`MessageType::SenderKeyDistribution`], этап 17, spec §23.10 п.3).
///
/// Payload — JSON `{"group_id": .., "epoch": .., "sender_peer_id": ..,
/// "kem_ciphertext": base64, "wrapped_sender_key": base64,
/// "sig_ed25519": base64, "sig_mldsa": base64}`. `kem_ciphertext` —
/// ML-KEM ciphertext под ключ получателя; `wrapped_sender_key` — sender key,
/// упакованный под общий ML-KEM секрет получателя. Двойная подпись
/// (Ed25519 + ML-DSA) ставится по материалу [`sender_key_dist_material`] —
/// аутентификация отправителя: получатель проверяет её по сохранённым ключам
/// ([`parse_sender_key_distribution`]). Приоритет высокий.
///
/// # Errors
///
/// [`CryptoError::KeyDerivation`] — подписные ключи невалидной длины или
/// ошибка ML-DSA подписи.
#[uniffi::export]
pub fn build_sender_key_distribution_message(
    input: SenderKeyDistributionInput,
) -> Result<Message, CryptoError> {
    if input.sender != input.sender_peer_id
        || input.kem_ciphertext.len() != crate::post_quantum::ML_KEM_CIPHERTEXT_LEN
    {
        return Err(CryptoError::KeyDerivation);
    }
    let material = sender_key_dist_material(
        &input.group_id,
        input.epoch,
        &input.sender_peer_id,
        &input.recipient,
        &input.kem_ciphertext,
        &input.wrapped_sender_key,
    );
    let sk = SigningKey::from_bytes(
        input
            .signing_key
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::KeyDerivation)?,
    );
    let sig_classical = sk.sign(&material).to_bytes().to_vec();
    let sig_pq =
        ml_dsa_sign(&input.signing_key_pq, &material).map_err(|_| CryptoError::KeyDerivation)?;
    let payload = serde_json::json!({
        "group_id": input.group_id,
        "epoch": input.epoch,
        "sender_peer_id": input.sender_peer_id,
        "kem_ciphertext": STANDARD.encode(&input.kem_ciphertext),
        "wrapped_sender_key": STANDARD.encode(&input.wrapped_sender_key),
        "sig_ed25519": STANDARD.encode(&sig_classical),
        "sig_mldsa": STANDARD.encode(&sig_pq),
    })
    .to_string()
    .into_bytes();
    Ok(Message::new(
        input.id,
        input.sender,
        input.recipient,
        MessageType::SenderKeyDistribution,
        payload,
    ))
}

/// Разбирает и **проверяет подпись** payload
/// [`MessageType::SenderKeyDistribution`].
///
/// Возвращает `None`, если payload невалидный JSON, base64-поля не
/// декодируются или **любая из двух подписей не прошла проверку** по
/// ключам отправителя (`sender_ed25519_public`, `sender_mldsa_public`).
/// Fail-closed: неподписанный/поддельный sender key отклоняется — подмена
/// sender key невозможна без ключей отправителя.
#[uniffi::export]
pub fn parse_sender_key_distribution(
    message: &Message,
    sender_ed25519_public: &[u8],
    sender_mldsa_public: &[u8],
) -> Option<SenderKeyDistributionData> {
    if message.message_type != MessageType::SenderKeyDistribution {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&message.payload).ok()?;
    let group_id = json.get("group_id")?.as_str()?.to_string();
    let epoch = u32::try_from(json.get("epoch")?.as_u64()?).ok()?;
    let sender_peer_id = json.get("sender_peer_id")?.as_str()?.to_string();
    // Отправитель может рассылать только собственный sender key: иначе
    // валидно подписанный пакет одного участника подменял бы ключ другого.
    if message.sender != sender_peer_id {
        return None;
    }
    let kem_ciphertext = STANDARD
        .decode(json.get("kem_ciphertext")?.as_str()?)
        .ok()?;
    if kem_ciphertext.len() != crate::post_quantum::ML_KEM_CIPHERTEXT_LEN {
        return None;
    }
    let wrapped_sender_key = STANDARD
        .decode(json.get("wrapped_sender_key")?.as_str()?)
        .ok()?;
    let sig_classical = STANDARD.decode(json.get("sig_ed25519")?.as_str()?).ok()?;
    let sig_pq = STANDARD.decode(json.get("sig_mldsa")?.as_str()?).ok()?;
    // Проверка подписей по материалу: обе должны пройти (гибрид стойкости).
    let material = sender_key_dist_material(
        &group_id,
        epoch,
        &sender_peer_id,
        &message.recipient,
        &kem_ciphertext,
        &wrapped_sender_key,
    );
    let vk = ed25519_dalek::VerifyingKey::try_from(sender_ed25519_public).ok()?;
    let sig = ed25519_dalek::Signature::try_from(sig_classical.as_slice()).ok()?;
    vk.verify_strict(&material, &sig).ok()?;
    let pq_ok = ml_dsa_verify(sender_mldsa_public, &material, &sig_pq).unwrap_or(false);
    if !pq_ok {
        return None;
    }
    Some(SenderKeyDistributionData {
        group_id,
        epoch,
        sender_peer_id,
        kem_ciphertext,
        wrapped_sender_key,
    })
}

/// Данные синхронизации DAG ([`MessageType::DagSync`], этап 16).
///
/// Либо манифест владения (`event_ids` — список event_id группы), либо
/// досылка событий (`events` — полные [`crate::dag::DagEvent`]), либо запрос
/// пропусков (`requested_event_ids` — event_id, отсутствующие у отправителя).
/// `group_id` — группа, к которой относится синхронизация.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DagSyncData {
    pub group_id: String,
    /// Манифест: event_id, которыми владеет отправитель (анти-entropy).
    pub event_ids: Vec<String>,
    /// Досылка: полные события (для пропусков из манифеста получателя).
    pub events: Vec<crate::dag::DagEvent>,
    /// Запрос: event_id, отсутствующие у отправителя (анти-entropy: получатель
    /// просит дослать события, которых нет в его манифесте).
    pub requested_event_ids: Vec<String>,
}

/// Строит служебное сообщение [`MessageType::DagSync`] (этап 16, spec
/// §23.7). Payload — JSON `{group_id, event_ids: [...], events: [...],
/// requested_event_ids: [...]}`.
///
/// `requested_event_ids` — event_id, отсутствующие у отправителя: получатель
/// запрашивает их досылку (анти-entropy). Пустой вектор, если запрос не
/// требуется.
///
/// Сообщения DAG синхронизации **не шифруются ключом группы**: содержимое —
/// подписанные события (защита обеспечивается подписями авторов в самих
/// событиях), а манифест — только хеши. Получатель проверяет подписи
/// событий ([`crate::dag::verify_dag_event`]) перед применением.
#[uniffi::export]
pub fn build_dag_sync_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    group_id: String,
    event_ids: Vec<String>,
    events: Vec<crate::dag::DagEvent>,
    requested_event_ids: Vec<String>,
) -> Result<Message, CryptoError> {
    let payload = serde_json::to_vec(&serde_json::json!({
        "group_id": group_id,
        "event_ids": event_ids,
        "events": events,
        "requested_event_ids": requested_event_ids,
    }))
    .map_err(|_| CryptoError::KeyDerivation)?;
    Ok(Message::new(
        id,
        sender,
        recipient,
        MessageType::DagSync,
        payload,
    ))
}

/// Канонический материал подписи DAG sync. Покрывает метаданные внешнего
/// Message (id/sender/recipient) и все поля синхронизации, но не поле auth.
fn dag_sync_sign_material(
    message: &Message,
    payload: &serde_json::Value,
) -> Option<Vec<u8>> {
    let group_id = payload.get("group_id")?;
    let event_ids = payload.get("event_ids")?;
    let events = payload.get("events")?;
    let requested_event_ids = payload.get("requested_event_ids")?;
    let canonical = serde_json::json!({
        "version": 1u8,
        "id": message.id,
        "sender": message.sender,
        "recipient": message.recipient,
        "group_id": group_id,
        "event_ids": event_ids,
        "events": events,
        "requested_event_ids": requested_event_ids,
    });
    let bytes = serde_json::to_vec(&canonical).ok()?;
    let mut material = Vec::with_capacity(18 + bytes.len());
    material.extend_from_slice(b"roy-dag-sync-v1\0");
    material.extend_from_slice(&bytes);
    Some(material)
}

/// Строит DAG sync с гибридной подписью Ed25519 + ML-DSA поверх канонических
/// метаданных и JSON-полей синхронизации. Подпись позволяет транзитному узлу
/// аутентифицировать manifest/request до multi-hop relay.
#[uniffi::export]
pub fn build_signed_dag_sync_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    group_id: String,
    event_ids: Vec<String>,
    events: Vec<crate::dag::DagEvent>,
    requested_event_ids: Vec<String>,
    keypair: &IdentityKeyPair,
) -> Result<Message, CryptoError> {
    if keypair.secret_signing_key.len() != 32 || keypair.secret_signing_key_pq.len() != 32 {
        return Err(CryptoError::KeyDerivation);
    }
    let unsigned = serde_json::json!({
        "group_id": &group_id,
        "event_ids": &event_ids,
        "events": &events,
        "requested_event_ids": &requested_event_ids,
    });
    let unsigned_bytes = serde_json::to_vec(&unsigned).map_err(|_| CryptoError::KeyDerivation)?;
    let mut message = Message::new(
        id,
        sender,
        recipient,
        MessageType::DagSync,
        unsigned_bytes,
    );
    let material =
        dag_sync_sign_material(&message, &unsigned).ok_or(CryptoError::KeyDerivation)?;
    let signing_key = SigningKey::from_bytes(
        keypair
            .secret_signing_key
            .as_slice()
            .try_into()
            .map_err(|_| CryptoError::KeyDerivation)?,
    );
    let classical_sig = signing_key.sign(&material).to_bytes();
    let pq_sig = ml_dsa_sign(&keypair.secret_signing_key_pq, &material)
        .map_err(|_| CryptoError::KeyDerivation)?;
    let signed = serde_json::json!({
        "group_id": &group_id,
        "event_ids": &event_ids,
        "events": &events,
        "requested_event_ids": &requested_event_ids,
        "auth": {
            "version": 1u8,
            "ed25519": STANDARD.encode(classical_sig),
            "mldsa": STANDARD.encode(pq_sig),
        },
    });
    message.payload =
        serde_json::to_vec(&signed).map_err(|_| CryptoError::KeyDerivation)?;
    message.size_bytes = message.payload.len() as u64;
    Ok(message)
}

/// Проверяет гибридную подпись DAG sync строго по публичным ключам автора.
/// Непроверенное/legacy сообщение не должно пересылаться транзитным узлом.
#[uniffi::export]
pub fn verify_dag_sync_signature(
    message: &Message,
    ed25519_pk: &[u8],
    mldsa_pk: &[u8],
) -> bool {
    if message.message_type != MessageType::DagSync {
        return false;
    }
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&message.payload) else {
        return false;
    };
    let Some(auth) = json.get("auth") else {
        return false;
    };
    if auth.get("version").and_then(serde_json::Value::as_u64) != Some(1) {
        return false;
    }
    let Some(ed_b64) = auth.get("ed25519").and_then(serde_json::Value::as_str) else {
        return false;
    };
    let Some(pq_b64) = auth.get("mldsa").and_then(serde_json::Value::as_str) else {
        return false;
    };
    let Ok(ed_sig) = STANDARD.decode(ed_b64) else {
        return false;
    };
    let Ok(pq_sig) = STANDARD.decode(pq_b64) else {
        return false;
    };
    let Some(material) = dag_sync_sign_material(message, &json) else {
        return false;
    };
    let Ok(vk) = ed25519_dalek::VerifyingKey::try_from(ed25519_pk) else {
        return false;
    };
    let Ok(signature) = ed25519_dalek::Signature::try_from(ed_sig.as_slice()) else {
        return false;
    };
    if vk.verify_strict(&material, &signature).is_err() {
        return false;
    }
    ml_dsa_verify(mldsa_pk, &material, &pq_sig).unwrap_or(false)
}

/// Разбирает payload [`MessageType::DagSync`]. Возвращает `None`, если
/// payload невалидный JSON, поля отсутствуют или тип сообщения не
/// [`MessageType::DagSync`].
///
/// Поле `requested_event_ids` необязательно (обратная совместимость): при
/// отсутствии или не-массиве — пустой вектор.
///
/// События из payload **не проверяются** на подписи здесь — это делает
/// клиент через [`crate::dag::verify_dag_event`] (проверка по ключам
/// автора из IdentityStore).
#[uniffi::export]
pub fn parse_dag_sync(message: &Message) -> Option<DagSyncData> {
    if message.message_type != MessageType::DagSync {
        return None;
    }
    let json: serde_json::Value = serde_json::from_slice(&message.payload).ok()?;
    let group_id = json.get("group_id")?.as_str()?.to_string();
    let event_ids = json
        .get("event_ids")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let events = json
        .get("events")?
        .as_array()?
        .iter()
        .filter_map(|v| serde_json::from_value::<crate::dag::DagEvent>(v.clone()).ok())
        .collect();
    let requested_event_ids = json
        .get("requested_event_ids")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    Some(DagSyncData {
        group_id,
        event_ids,
        events,
        requested_event_ids,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::MessageType;

    #[test]
    fn new_message_uses_default_priority_and_size() {
        let msg = Message::new(
            "m1".into(),
            "alice".into(),
            "bob".into(),
            MessageType::Text,
            vec![1, 2, 3],
        );
        assert_eq!(msg.priority, Priority::High);
        assert_eq!(msg.size_bytes, 3);
        assert!(msg.forwarded_from.is_none());
    }

    #[test]
    fn bulk_message_has_bulk_priority() {
        let msg = Message::new(
            "m2".into(),
            "alice".into(),
            "bob".into(),
            MessageType::Photo,
            vec![0; 10],
        );
        assert_eq!(msg.priority, Priority::Bulk);
    }

    #[test]
    fn delivery_ack_roundtrip() {
        let ack = build_delivery_ack_message(
            "ack-1".into(),
            "bob".into(),
            "alice".into(),
            "orig-42".into(),
            false,
        );
        assert_eq!(ack.message_type, MessageType::DeliveryAck);
        assert_eq!(ack.priority, Priority::High);
        // Payload — [kind:u8][acked_id:UTF-8].
        assert_eq!(
            ack.payload,
            vec![0u8, b'o', b'r', b'i', b'g', b'-', b'4', b'2']
        );
        // Извлечение обратно.
        assert_eq!(delivery_ack_acked_id(&ack), Some("orig-42".to_string()));
        assert_eq!(delivery_ack_is_read(&ack), Some(false));
    }

    #[test]
    fn delivery_ack_read_roundtrip() {
        let ack = build_delivery_ack_message(
            "ack-2".into(),
            "bob".into(),
            "alice".into(),
            "orig-99".into(),
            true,
        );
        assert_eq!(delivery_ack_acked_id(&ack), Some("orig-99".to_string()));
        assert_eq!(delivery_ack_is_read(&ack), Some(true));
    }

    #[test]
    fn delivery_ack_parse_invalid_utf8_is_none() {
        let mut ack = build_delivery_ack_message(
            "ack-1".into(),
            "bob".into(),
            "alice".into(),
            "orig".into(),
            false,
        );
        // Подменяем payload невалидным UTF-8 (0xFF — не start-байт).
        ack.payload = vec![0u8, 0xFF, 0xFE];
        assert_eq!(delivery_ack_acked_id(&ack), None);
    }

    #[test]
    fn delivery_ack_parse_empty_payload_is_none() {
        let ack = Message::new(
            "ack-1".into(),
            "bob".into(),
            "alice".into(),
            MessageType::DeliveryAck,
            vec![],
        );
        assert_eq!(delivery_ack_acked_id(&ack), None);
        assert_eq!(delivery_ack_is_read(&ack), None);
    }

    #[test]
    fn build_direct_message_has_high_priority() {
        let msg = build_direct_message(
            "dm-1".into(),
            "alice".into(),
            "bob".into(),
            b"secret".to_vec(),
        );
        assert_eq!(msg.message_type, MessageType::Direct);
        assert_eq!(msg.priority, Priority::High);
        assert_eq!(msg.payload, b"secret");
        assert_eq!(msg.size_bytes, 6);
    }

    #[test]
    fn build_reaction_message_roundtrip() {
        let msg = build_reaction_message(
            "r-1".into(),
            "alice".into(),
            "group-1".into(),
            "orig-42".into(),
            "👍".to_string(),
        );
        assert_eq!(msg.message_type, MessageType::Reaction);
        assert_eq!(msg.priority, Priority::High);
        let parsed = parse_reaction(&msg);
        assert_eq!(
            parsed,
            Some(ReactionData {
                message_id: "orig-42".to_string(),
                emoji: "👍".to_string(),
            })
        );
    }

    #[test]
    fn parse_reaction_invalid_json_is_none() {
        let msg = Message::new(
            "r-1".into(),
            "alice".into(),
            "group-1".into(),
            MessageType::Reaction,
            b"not json".to_vec(),
        );
        assert_eq!(parse_reaction(&msg), None);
    }

    #[test]
    fn parse_reaction_missing_fields_is_none() {
        let msg = Message::new(
            "r-1".into(),
            "alice".into(),
            "group-1".into(),
            MessageType::Reaction,
            br#"{"message_id":"orig-42"}"#.to_vec(),
        );
        assert_eq!(parse_reaction(&msg), None);
    }

    // --- EpochSecret (welcome-звезда, этап B / §24) ---

    #[test]
    fn build_epoch_secret_message_roundtrip() {
        use crate::identity::generate_identity_keypair;
        let kp = generate_identity_keypair().expect("keypair");
        let input = EpochSecretInput {
            id: "e-1".into(),
            sender: "alice".into(),
            recipient: "bob".into(),
            group_id: "group-1".into(),
            epoch: 5,
            kem_ciphertext: vec![0xBBu8; 1088],
            wrapped: vec![0xAAu8; 40],
            signing_key: kp.secret_signing_key.clone(),
            signing_key_pq: kp.secret_signing_key_pq.clone(),
        };
        let msg = build_epoch_secret_message(input.clone()).expect("build");
        assert_eq!(msg.message_type, MessageType::EpochSecret);
        assert_eq!(msg.priority, Priority::High);
        // Проверка подписи по публичным ключам отправителя — проходит.
        let parsed = parse_epoch_secret(&msg, &kp.public_signing_key, &kp.public_signing_key_pq);
        assert_eq!(
            parsed,
            Some(EpochSecretData {
                group_id: "group-1".to_string(),
                epoch: 5,
                kem_ciphertext: input.kem_ciphertext,
                wrapped: input.wrapped,
            })
        );
    }

    #[test]
    fn parse_epoch_secret_wrong_signing_key_is_none() {
        use crate::identity::generate_identity_keypair;
        let kp = generate_identity_keypair().expect("keypair");
        let other = generate_identity_keypair().expect("other keypair");
        let input = EpochSecretInput {
            id: "e-1".into(),
            sender: "alice".into(),
            recipient: "bob".into(),
            group_id: "group-1".into(),
            epoch: 5,
            kem_ciphertext: vec![0u8; 1088],
            wrapped: vec![0u8; 40],
            signing_key: kp.secret_signing_key.clone(),
            signing_key_pq: kp.secret_signing_key_pq.clone(),
        };
        let msg = build_epoch_secret_message(input.clone()).expect("build");
        // Подпись проверять по ЧУЖОМУ ключу → не проходит.
        assert!(
            parse_epoch_secret(&msg, &other.public_signing_key, &kp.public_signing_key_pq)
                .is_none()
        );
        // И по ЧУЖОМУ ML-DSA ключу → не проходит.
        assert!(
            parse_epoch_secret(&msg, &kp.public_signing_key, &other.public_signing_key_pq)
                .is_none()
        );
    }

    #[test]
    fn parse_epoch_secret_invalid_payload_is_none() {
        let msg = Message::new(
            "e-1".into(),
            "alice".into(),
            "bob".into(),
            MessageType::EpochSecret,
            b"not json".to_vec(),
        );
        assert_eq!(parse_epoch_secret(&msg, &[], &[]), None);
    }

    #[test]
    fn parse_epoch_secret_missing_fields_is_none() {
        let msg = Message::new(
            "e-1".into(),
            "alice".into(),
            "bob".into(),
            MessageType::EpochSecret,
            br#"{"group_id":"group-1","epoch":5}"#.to_vec(),
        );
        assert_eq!(parse_epoch_secret(&msg, &[], &[]), None);
    }

    #[test]
    fn parse_epoch_secret_rejects_wrong_type_and_short_ciphertext() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let input = EpochSecretInput {
            id: "e-1".into(),
            sender: "alice".into(),
            recipient: "bob".into(),
            group_id: "group-1".into(),
            epoch: 5,
            kem_ciphertext: vec![0xBBu8; 1088],
            wrapped: vec![0xAAu8; 60],
            signing_key: kp.secret_signing_key.clone(),
            signing_key_pq: kp.secret_signing_key_pq.clone(),
        };
        let msg = build_epoch_secret_message(input.clone()).expect("build");
        let mut wrong_type = msg.clone();
        wrong_type.message_type = MessageType::Text;
        assert!(parse_epoch_secret(
            &wrong_type,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());

        let mut short_input = input;
        short_input.kem_ciphertext = vec![0xBBu8; 32];
        let short_ciphertext = build_epoch_secret_message(short_input).expect("signed short ct");
        assert!(parse_epoch_secret(
            &short_ciphertext,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
    }

    // --- SenderKeyDistribution (этап 17) ---

    fn sender_key_dist_input(kp: &crate::identity::IdentityKeyPair) -> SenderKeyDistributionInput {
        SenderKeyDistributionInput {
            id: "sk-1".into(),
            sender: "alice".into(),
            recipient: "bob".into(),
            group_id: "group-1".into(),
            epoch: 7,
            sender_peer_id: "alice".into(),
            kem_ciphertext: vec![0xBBu8; 1088],
            wrapped_sender_key: vec![0xAAu8; 60],
            signing_key: kp.secret_signing_key.clone(),
            signing_key_pq: kp.secret_signing_key_pq.clone(),
        }
    }

    #[test]
    fn build_parse_sender_key_distribution_roundtrip() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let input = sender_key_dist_input(&kp);
        let msg = build_sender_key_distribution_message(input.clone()).expect("build");
        assert_eq!(msg.message_type, MessageType::SenderKeyDistribution);
        assert_eq!(msg.priority, Priority::High);
        let parsed =
            parse_sender_key_distribution(&msg, &kp.public_signing_key, &kp.public_signing_key_pq)
                .expect("parse");
        assert_eq!(parsed.group_id, "group-1");
        assert_eq!(parsed.epoch, 7);
        assert_eq!(parsed.sender_peer_id, "alice");
        assert_eq!(parsed.kem_ciphertext, input.kem_ciphertext);
        assert_eq!(parsed.wrapped_sender_key, input.wrapped_sender_key);
    }

    #[test]
    fn sender_key_distribution_binds_sender_recipient_and_wire_type() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let msg = build_sender_key_distribution_message(sender_key_dist_input(&kp)).expect("build");
        let mut wrong_sender = msg.clone();
        wrong_sender.sender = "mallory".into();
        assert!(parse_sender_key_distribution(
            &wrong_sender,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
        let mut wrong_recipient = msg.clone();
        wrong_recipient.recipient = "mallory".into();
        assert!(parse_sender_key_distribution(
            &wrong_recipient,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
        let mut wrong_type = msg;
        wrong_type.message_type = MessageType::Text;
        assert!(parse_sender_key_distribution(
            &wrong_type,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
    }

    #[test]
    fn sender_key_distribution_rejects_bad_ciphertext_or_epoch() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let mut input = sender_key_dist_input(&kp);
        input.kem_ciphertext = vec![0xBBu8; 1087];
        assert!(build_sender_key_distribution_message(input).is_err());

        let msg = build_sender_key_distribution_message(sender_key_dist_input(&kp)).expect("build");
        let mut json: serde_json::Value = serde_json::from_slice(&msg.payload).expect("json");
        // u32::MAX + 8 при старом `as u32` превращалось обратно в 7, поэтому
        // подпись исходного пакета оставалась валидной. Новый parser обязан
        // отклонить epoch до проверки подписи, а не молча обрезать число.
        json["epoch"] = serde_json::json!(u64::from(u32::MAX) + 8);
        let mut too_large = msg;
        too_large.payload = serde_json::to_vec(&json).expect("encode json");
        assert!(parse_sender_key_distribution(
            &too_large,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
    }

    #[test]
    fn sender_key_distribution_wrong_key_or_tampered_payload_is_none() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let other = crate::identity::generate_identity_keypair().expect("other");
        let msg = build_sender_key_distribution_message(sender_key_dist_input(&kp)).expect("build");
        assert!(parse_sender_key_distribution(
            &msg,
            &other.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
        let mut tampered = msg;
        let mut json: serde_json::Value = serde_json::from_slice(&tampered.payload).expect("json");
        json["epoch"] = serde_json::json!(8);
        tampered.payload = serde_json::to_vec(&json).expect("encode json");
        assert!(parse_sender_key_distribution(
            &tampered,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
    }

    #[test]
    fn sender_key_distribution_signed_short_ciphertext_is_rejected() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let short_ciphertext = vec![0xBBu8; 32];
        let wrapped = vec![0xAAu8; 60];
        // Собираем пакет в обход builder, чтобы подписи были валидны, а
        // ciphertext — заведомо неверной длины. Parser обязан отказать.
        let material =
            sender_key_dist_material("group-1", 7, "alice", "bob", &short_ciphertext, &wrapped);
        let signing_key =
            SigningKey::from_bytes(kp.secret_signing_key.as_slice().try_into().expect("seed"));
        let sig_classical = signing_key.sign(&material).to_bytes();
        let sig_pq = ml_dsa_sign(&kp.secret_signing_key_pq, &material).expect("ml-dsa sign");
        let payload = serde_json::json!({
            "group_id": "group-1",
            "epoch": 7,
            "sender_peer_id": "alice",
            "kem_ciphertext": STANDARD.encode(&short_ciphertext),
            "wrapped_sender_key": STANDARD.encode(&wrapped),
            "sig_ed25519": STANDARD.encode(sig_classical),
            "sig_mldsa": STANDARD.encode(sig_pq),
        });
        let msg = Message::new(
            "sk-1".into(),
            "alice".into(),
            "bob".into(),
            MessageType::SenderKeyDistribution,
            serde_json::to_vec(&payload).expect("payload"),
        );
        assert!(parse_sender_key_distribution(
            &msg,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        )
        .is_none());
    }

    // --- DagSync (этап 16, анти-entropy) ---

    #[test]
    fn build_parse_dag_sync_roundtrip() {
        let msg = build_dag_sync_message(
            "d-1".into(),
            "alice".into(),
            "bob".into(),
            "group-1".into(),
            vec!["a".into(), "b".into()],
            vec![],
            vec![],
        )
        .expect("build");
        assert_eq!(msg.message_type, MessageType::DagSync);
        let parsed = parse_dag_sync(&msg).expect("parse");
        assert_eq!(parsed.group_id, "group-1");
        assert_eq!(parsed.event_ids, vec!["a".to_string(), "b".to_string()]);
        assert!(parsed.events.is_empty());
        assert!(parsed.requested_event_ids.is_empty());
    }

    #[test]
    fn dag_sync_roundtrip_requested_event_ids() {
        // Запрос пропусков: манифест пуст, requested_event_ids непустой —
        // все три списка переживают roundtrip build → parse.
        let msg = build_dag_sync_message(
            "d-2".into(),
            "alice".into(),
            "bob".into(),
            "group-1".into(),
            vec![],
            vec![],
            vec!["miss-1".into(), "miss-2".into()],
        )
        .expect("build");
        assert_eq!(msg.message_type, MessageType::DagSync);
        let parsed = parse_dag_sync(&msg).expect("parse");
        assert_eq!(parsed.group_id, "group-1");
        assert!(parsed.event_ids.is_empty());
        assert!(parsed.events.is_empty());
        assert_eq!(
            parsed.requested_event_ids,
            vec!["miss-1".to_string(), "miss-2".to_string()]
        );
        // Запрос и манифест одновременно: event_ids и requested_event_ids.
        let combined = build_dag_sync_message(
            "d-3".into(),
            "alice".into(),
            "bob".into(),
            "group-1".into(),
            vec!["a".into()],
            vec![],
            vec!["x".into()],
        )
        .expect("build");
        let parsed = parse_dag_sync(&combined).expect("parse combined");
        assert_eq!(parsed.event_ids, vec!["a".to_string()]);
        assert_eq!(parsed.requested_event_ids, vec!["x".to_string()]);
    }

    #[test]
    fn signed_dag_sync_roundtrip_and_reject_tampering() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let other = crate::identity::generate_identity_keypair().expect("other keypair");
        let msg = build_signed_dag_sync_message(
            "ds-1".into(),
            "alice".into(),
            "bob".into(),
            "group-1".into(),
            vec!["a".into(), "b".into()],
            vec![],
            vec!["missing".into()],
            &kp,
        )
        .expect("build signed");
        assert_eq!(msg.message_type, MessageType::DagSync);
        let parsed = parse_dag_sync(&msg).expect("parse signed");
        assert_eq!(parsed.group_id, "group-1");
        assert_eq!(parsed.event_ids, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(parsed.requested_event_ids, vec!["missing".to_string()]);
        assert!(verify_dag_sync_signature(
            &msg,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        ));
        assert!(!verify_dag_sync_signature(
            &msg,
            &other.public_signing_key,
            &other.public_signing_key_pq
        ));

        let legacy = build_dag_sync_message(
            "ds-legacy".into(),
            "alice".into(),
            "bob".into(),
            "group-1".into(),
            vec!["a".into()],
            vec![],
            vec![],
        )
        .expect("legacy");
        assert!(!verify_dag_sync_signature(
            &legacy,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        ));

        let mut forged_payload = msg.clone();
        let mut json: serde_json::Value =
            serde_json::from_slice(&forged_payload.payload).expect("json");
        json["event_ids"] = serde_json::json!(["evil"]);
        forged_payload.payload = serde_json::to_vec(&json).expect("payload");
        assert!(!verify_dag_sync_signature(
            &forged_payload,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        ));

        let mut forged_sender = msg;
        forged_sender.sender = "mallory".into();
        assert!(!verify_dag_sync_signature(
            &forged_sender,
            &kp.public_signing_key,
            &kp.public_signing_key_pq
        ));
    }

    #[test]
    fn parse_dag_sync_missing_requested_field_is_empty_vec() {
        // Payload старого формата (без requested_event_ids) парсится: поле
        // опущено → пустой Vec (обратная совместимость).
        let payload = br#"{"group_id":"group-1","event_ids":["a"],"events":[]}"#.to_vec();
        let msg = Message::new(
            "d-4".into(),
            "alice".into(),
            "bob".into(),
            MessageType::DagSync,
            payload,
        );
        let parsed = parse_dag_sync(&msg).expect("parse legacy payload");
        assert_eq!(parsed.group_id, "group-1");
        assert_eq!(parsed.event_ids, vec!["a".to_string()]);
        assert!(parsed.events.is_empty());
        assert!(parsed.requested_event_ids.is_empty());
    }

    #[test]
    fn parse_dag_sync_wrong_message_type_is_none() {
        // Тип сообщения обязан быть DagSync: любой другой тип → None.
        let msg = build_dag_sync_message(
            "d-5".into(),
            "alice".into(),
            "bob".into(),
            "group-1".into(),
            vec![],
            vec![],
            vec![],
        )
        .expect("build");
        let mut wrong_type = msg;
        wrong_type.message_type = MessageType::Text;
        assert_eq!(parse_dag_sync(&wrong_type), None);
    }

    #[test]
    fn parse_dag_sync_invalid_payload_is_none() {
        let msg = Message::new(
            "d-1".into(),
            "alice".into(),
            "bob".into(),
            MessageType::DagSync,
            b"not json".to_vec(),
        );
        assert_eq!(parse_dag_sync(&msg), None);
    }
}
