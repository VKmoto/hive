//! Модель сообщения (спецификация v2.1, разделы 2.3, 4, 5.2).
//!
//! Дедупликация вынесена в персистентный [`crate::dedup::Dedup`] (SQLite,
//! переживает рестарт приложения).

use serde::{Deserialize, Serialize};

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
}
