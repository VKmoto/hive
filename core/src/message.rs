//! Модель сообщения и дедупликация (спецификация v2.1, разделы 2.3, 4, 5.2).

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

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

/// Реестр дедупликации по [`MessageId`] (разделы 2.3, 5.2).
///
/// Хранит уже известные идентификаторы; `insert` возвращает `false`,
/// если идентификатор уже встречался (дубликат).
///
/// Экспортируется в Kotlin как uniffi-объект: реестр под `Mutex`
/// (uniffi-объекты передаются через `Arc` — паттерн [`crate::queue::Outbox`]).
#[derive(Debug, Default, uniffi::Object)]
pub struct Dedup {
    seen: Mutex<HashSet<MessageId>>,
}

#[uniffi::export]
impl Dedup {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Регистрирует идентификатор. Возвращает `true`, если сообщение новое,
    /// и `false`, если это дубликат.
    pub fn insert(&self, id: &str) -> bool {
        self.lock().insert(id.to_owned())
    }

    /// Проверяет, встречался ли идентификатор, без регистрации.
    pub fn contains(&self, id: &str) -> bool {
        self.lock().contains(id)
    }
}

impl Dedup {
    /// Берёт блокировку реестра; паника только при отравленном мьютексе.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<MessageId>> {
        self.seen.lock().expect("mutex не отравлен")
    }
}

/// Создаёт служебное сообщение подтверждения доставки [`MessageType::DeliveryAck`]
/// (раздел 5.5).
///
/// `acked_id` — identifier исходного сообщения, доставка которого
/// подтверждается; он кладётся в payload как UTF-8 байты. ACK адресзуется
/// исходному отправителю (`sender` ← `recipient` исходного), приоритет
/// высокий ([`MessageType::DeliveryAck::default_priority`]).
#[uniffi::export]
pub fn build_delivery_ack_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    acked_id: String,
) -> Message {
    Message::new(
        id,
        sender,
        recipient,
        MessageType::DeliveryAck,
        acked_id.into_bytes(),
    )
}

/// Извлекает identifier подтверждённого сообщения из payload
/// [`MessageType::DeliveryAck`]. Возвращает `None`, если payload не UTF-8.
#[uniffi::export]
pub fn delivery_ack_acked_id(message: &Message) -> Option<String> {
    String::from_utf8(message.payload.clone()).ok()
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
    fn dedup_insert_is_idempotent() {
        let dedup = Dedup::new();
        assert!(dedup.insert("m1"));
        assert!(!dedup.insert("m1"));
        assert!(dedup.contains("m1"));
        assert!(!dedup.contains("m2"));
    }

    #[test]
    fn delivery_ack_roundtrip() {
        let ack = build_delivery_ack_message(
            "ack-1".into(),
            "bob".into(),
            "alice".into(),
            "orig-42".into(),
        );
        assert_eq!(ack.message_type, MessageType::DeliveryAck);
        assert_eq!(ack.priority, Priority::High);
        // Payload — UTF-8 байты исходного id.
        assert_eq!(ack.payload, b"orig-42");
        // Извлечение обратно.
        assert_eq!(delivery_ack_acked_id(&ack), Some("orig-42".to_string()));
    }

    #[test]
    fn delivery_ack_acked_id_invalid_utf8_is_none() {
        let mut ack =
            build_delivery_ack_message("ack-1".into(), "bob".into(), "alice".into(), "orig".into());
        // Подменяем payload невалидным UTF-8 (0xFF — не start-байт).
        ack.payload = vec![0xFF, 0xFE];
        assert_eq!(delivery_ack_acked_id(&ack), None);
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
}
