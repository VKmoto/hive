//! Компактный бинарный wire-формат для [`Message`] (спецификация v2.1, разделы 2.3, 5.3).
//!
//! Формат используется mesh-транспортом (BLE) и интернет-транспортом релея:
//! один [`Message`] ↔ один массив байт. Разбиение на кадры размера MTU —
//! ответственность транспорта, а не формата.
//!
//! Раскладка (little-endian):
//!
//! | Поле             | Тип                          |
//! |------------------|------------------------------|
//! | message_type     | u8 — индекс варианта         |
//! | priority         | u8 — 0 = High, 1 = Bulk      |
//! | flags            | u8 — бит 0: есть forwarded_from |
//! | id               | u16 длина + UTF-8 байты      |
//! | sender           | u16 длина + UTF-8 байты      |
//! | recipient        | u16 длина + UTF-8 байты      |
//! | payload          | u32 длина + байты            |
//! | size_bytes       | u64                          |
//! | forwarded_from\* | три поля «u16 длина + UTF-8» |
//!
//! \* — только если установлен бит 0 флагов. Неизвестные биты флагов
//! игнорируются (запас на будущее); лишние байты после сообщения — ошибка
//! ([`WireFormatError::TrailingBytes`]).
//!
//! Индексы вариантов message_type следуют порядку объявления в
//! [`crate::types::MessageType`]; новые варианты добавляются в конец списка
//! (спецификация — источник истины, раздел 4.1). Декодирование строгое:
//! вход — недоверенный mesh-трафик, любое несогласованность — ошибка.

use crate::message::Message;
use crate::types::{ForwardedFrom, MessageType, Priority};

/// Причина, по которой [`Message`] не удалось декодировать или закодировать.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Error)]
pub enum WireFormatError {
    /// Массив байт закончился до конца поля.
    Truncated,
    /// Строковое поле не является корректным UTF-8.
    InvalidUtf8,
    /// Неизвестный индекс варианта `message_type`.
    UnknownMessageType,
    /// Неизвестный индекс `priority`.
    UnknownPriority,
    /// `size_bytes` не совпадает с длиной payload.
    InconsistentSize,
    /// После сообщения остались лишние байты.
    TrailingBytes,
    /// Строковое поле длиннее ограничения формата (u16).
    StringTooLong,
    /// Payload длиннее ограничения формата (u32).
    PayloadTooLarge,
}

impl std::fmt::Display for WireFormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Truncated => write!(f, "truncated message"),
            Self::InvalidUtf8 => write!(f, "invalid utf-8 in message field"),
            Self::UnknownMessageType => write!(f, "unknown message type"),
            Self::UnknownPriority => write!(f, "unknown priority"),
            Self::InconsistentSize => write!(f, "size_bytes does not match payload length"),
            Self::TrailingBytes => write!(f, "trailing bytes after message"),
            Self::StringTooLong => write!(f, "string field exceeds u16 limit"),
            Self::PayloadTooLarge => write!(f, "payload exceeds u32 limit"),
        }
    }
}

impl std::error::Error for WireFormatError {}

/// Запись wire-формата (little-endian).
struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    /// Строка как «u16 длина + UTF-8 байты».
    fn text(&mut self, value: &str) -> Result<(), WireFormatError> {
        let bytes = value.as_bytes();
        let len = u16::try_from(bytes.len()).map_err(|_| WireFormatError::StringTooLong)?;
        self.u16(len);
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
}

/// Чтение wire-формата со строгой проверкой границ.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    /// Берёт `n` байт; нехватка байт — [`WireFormatError::Truncated`].
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireFormatError> {
        let end = self.pos.checked_add(n).ok_or(WireFormatError::Truncated)?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(WireFormatError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, WireFormatError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, WireFormatError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, WireFormatError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, WireFormatError> {
        let b = self.take(8)?;
        Ok(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    /// Строка как «u16 длина + UTF-8 байты».
    fn text(&mut self) -> Result<String, WireFormatError> {
        let len = self.u16()? as usize;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| WireFormatError::InvalidUtf8)
    }
}

/// Индекс варианта `message_type` в wire-формате.
///
/// Полное совпадение: добавление варианта в [`MessageType`] сломает
/// компиляцию этого match, пока решение не зафиксировано.
fn message_type_index(ty: &MessageType) -> u8 {
    match ty {
        MessageType::Text => 0,
        MessageType::Voice => 1,
        MessageType::Photo => 2,
        MessageType::File => 3,
        MessageType::ShortVideo => 4,
        MessageType::GroupKeyRotate => 5,
        MessageType::DeliveryAck => 6,
        MessageType::Status => 7,
        MessageType::GameInvite => 8,
        MessageType::PluginManifestRequest => 9,
        MessageType::PluginManifest => 10,
        MessageType::PluginMissing => 11,
        MessageType::GameState => 12,
        MessageType::GameResult => 13,
        MessageType::GameMove => 14,
        MessageType::GameResign => 15,
        MessageType::Direct => 16,
        MessageType::PublicKeyExchange => 17,
        MessageType::Reaction => 18,
        MessageType::EpochSecret => 19,
        MessageType::DagSync => 20,
        MessageType::SenderKeyDistribution => 21,
    }
}

/// Обратное преобразование индекса `message_type`.
fn message_type_from_index(index: u8) -> Result<MessageType, WireFormatError> {
    match index {
        0 => Ok(MessageType::Text),
        1 => Ok(MessageType::Voice),
        2 => Ok(MessageType::Photo),
        3 => Ok(MessageType::File),
        4 => Ok(MessageType::ShortVideo),
        5 => Ok(MessageType::GroupKeyRotate),
        6 => Ok(MessageType::DeliveryAck),
        7 => Ok(MessageType::Status),
        8 => Ok(MessageType::GameInvite),
        9 => Ok(MessageType::PluginManifestRequest),
        10 => Ok(MessageType::PluginManifest),
        11 => Ok(MessageType::PluginMissing),
        12 => Ok(MessageType::GameState),
        13 => Ok(MessageType::GameResult),
        14 => Ok(MessageType::GameMove),
        15 => Ok(MessageType::GameResign),
        16 => Ok(MessageType::Direct),
        17 => Ok(MessageType::PublicKeyExchange),
        18 => Ok(MessageType::Reaction),
        19 => Ok(MessageType::EpochSecret),
        20 => Ok(MessageType::DagSync),
        21 => Ok(MessageType::SenderKeyDistribution),
        _ => Err(WireFormatError::UnknownMessageType),
    }
}

/// Индекс `priority` в wire-формате.
fn priority_index(priority: &Priority) -> u8 {
    match priority {
        Priority::High => 0,
        Priority::Bulk => 1,
    }
}

/// Обратное преобразование индекса `priority`.
fn priority_from_index(index: u8) -> Result<Priority, WireFormatError> {
    match index {
        0 => Ok(Priority::High),
        1 => Ok(Priority::Bulk),
        _ => Err(WireFormatError::UnknownPriority),
    }
}

/// Сериализует [`Message`] в wire-формат (little-endian).
///
/// Ошибка возможна только для строковых полей длиннее u16
/// ([`WireFormatError::StringTooLong`]) и payload длиннее u32
/// ([`WireFormatError::PayloadTooLarge`]).
#[uniffi::export]
pub fn encode_message(message: &Message) -> Result<Vec<u8>, WireFormatError> {
    let mut writer = Writer::new();
    writer.u8(message_type_index(&message.message_type));
    writer.u8(priority_index(&message.priority));
    writer.u8(u8::from(message.forwarded_from.is_some()));
    writer.text(&message.id)?;
    writer.text(&message.sender)?;
    writer.text(&message.recipient)?;
    let payload_len =
        u32::try_from(message.payload.len()).map_err(|_| WireFormatError::PayloadTooLarge)?;
    writer.u32(payload_len);
    writer.bytes.extend_from_slice(&message.payload);
    writer.u64(message.size_bytes);
    if let Some(forwarded) = &message.forwarded_from {
        writer.text(&forwarded.group_id)?;
        writer.text(&forwarded.message_id)?;
        writer.text(&forwarded.original_sender_id)?;
    }
    Ok(writer.bytes)
}

/// Десериализует [`Message`] из wire-формата. Декодирование строгое:
/// вход — недоверенный mesh-трафик, любое несогласованность — ошибка.
#[uniffi::export]
pub fn decode_message(bytes: Vec<u8>) -> Result<Message, WireFormatError> {
    let mut reader = Reader::new(&bytes);
    let message_type = message_type_from_index(reader.u8()?)?;
    let priority = priority_from_index(reader.u8()?)?;
    let flags = reader.u8()?;
    let id = reader.text()?;
    let sender = reader.text()?;
    let recipient = reader.text()?;
    let payload_len = reader.u32()? as usize;
    let payload = reader.take(payload_len)?.to_vec();
    let size_bytes = reader.u64()?;
    let forwarded_from = if flags & 1 != 0 {
        Some(ForwardedFrom {
            group_id: reader.text()?,
            message_id: reader.text()?,
            original_sender_id: reader.text()?,
        })
    } else {
        None
    };
    if reader.pos != bytes.len() {
        return Err(WireFormatError::TrailingBytes);
    }
    if size_bytes != payload.len() as u64 {
        return Err(WireFormatError::InconsistentSize);
    }
    Ok(Message {
        id,
        sender,
        recipient,
        message_type,
        priority,
        payload,
        size_bytes,
        forwarded_from,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Message {
        Message::new(
            "m1".into(),
            "alice".into(),
            "bob".into(),
            MessageType::Text,
            vec![1, 2, 3],
        )
    }

    #[test]
    fn roundtrip_without_forwarded_from() {
        let message = sample();
        let encoded = encode_message(&message).expect("encode");
        let decoded = decode_message(encoded).expect("decode");
        assert_eq!(decoded, message);
    }

    #[test]
    fn roundtrip_with_forwarded_from() {
        let message = sample().with_forwarded_from(ForwardedFrom {
            group_id: "group-1".into(),
            message_id: "orig-1".into(),
            original_sender_id: "carol".into(),
        });
        let encoded = encode_message(&message).expect("encode");
        let decoded = decode_message(encoded).expect("decode");
        assert_eq!(decoded, message);
    }

    #[test]
    fn roundtrip_all_message_types() {
        for ty in [
            MessageType::Text,
            MessageType::Voice,
            MessageType::Photo,
            MessageType::File,
            MessageType::ShortVideo,
            MessageType::GroupKeyRotate,
            MessageType::DeliveryAck,
            MessageType::Status,
            MessageType::GameInvite,
            MessageType::PluginManifestRequest,
            MessageType::PluginManifest,
            MessageType::PluginMissing,
            MessageType::GameState,
            MessageType::GameResult,
            MessageType::GameMove,
            MessageType::GameResign,
            MessageType::Direct,
            MessageType::PublicKeyExchange,
            MessageType::Reaction,
            MessageType::EpochSecret,
            MessageType::DagSync,
            MessageType::SenderKeyDistribution,
        ] {
            let message = Message::new("m".into(), "a".into(), "b".into(), ty, vec![7]);
            let encoded = encode_message(&message).expect("encode");
            let decoded = decode_message(encoded).expect("decode");
            assert_eq!(decoded, message);
        }
    }

    #[test]
    fn roundtrip_empty_payload() {
        let message = Message::new(
            "m".into(),
            "a".into(),
            "b".into(),
            MessageType::Text,
            vec![],
        );
        let encoded = encode_message(&message).expect("encode");
        let decoded = decode_message(encoded).expect("decode");
        assert_eq!(decoded, message);
    }

    #[test]
    fn overridden_priority_roundtrips() {
        let mut message = sample();
        message.priority = Priority::Bulk;
        let encoded = encode_message(&message).expect("encode");
        let decoded = decode_message(encoded).expect("decode");
        assert_eq!(decoded, message);
    }

    #[test]
    fn truncated_input_is_rejected() {
        let encoded = encode_message(&sample()).expect("encode");
        let truncated = encoded[..encoded.len() - 1].to_vec();
        assert_eq!(decode_message(truncated), Err(WireFormatError::Truncated));
    }

    #[test]
    fn trailing_bytes_are_rejected() {
        let mut encoded = encode_message(&sample()).expect("encode");
        encoded.push(0xFF);
        assert_eq!(decode_message(encoded), Err(WireFormatError::TrailingBytes));
    }

    #[test]
    fn unknown_message_type_is_rejected() {
        let mut encoded = encode_message(&sample()).expect("encode");
        encoded[0] = 200;
        assert_eq!(
            decode_message(encoded),
            Err(WireFormatError::UnknownMessageType)
        );
    }

    #[test]
    fn unknown_priority_is_rejected() {
        let mut encoded = encode_message(&sample()).expect("encode");
        encoded[1] = 2;
        assert_eq!(
            decode_message(encoded),
            Err(WireFormatError::UnknownPriority)
        );
    }

    #[test]
    fn invalid_utf8_is_rejected() {
        let mut encoded = encode_message(&sample()).expect("encode");
        // Поле id: заголовок (3 байта) + u16 длина + байты; ломаем второй
        // байт id невалидной UTF-8 последовательностью.
        let id_offset = 3 + 2;
        encoded[id_offset + 1] = 0xFF;
        assert_eq!(decode_message(encoded), Err(WireFormatError::InvalidUtf8));
    }

    #[test]
    fn inconsistent_size_is_rejected() {
        let mut encoded = encode_message(&sample()).expect("encode");
        // size_bytes — последний u64 (без forwarded_from): ломаем согласованность.
        let size_offset = encoded.len() - 8;
        encoded[size_offset] ^= 0x01;
        assert_eq!(
            decode_message(encoded),
            Err(WireFormatError::InconsistentSize)
        );
    }
}
