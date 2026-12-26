//! Медиа-сообщения: фото, файлы, короткие видео (спецификация v2.1,
//! разделы 4.1, 4.3).
//!
//! Медиа — сообщения [`MessageType::Photo`]/[`MessageType::File`]/
//! [`MessageType::ShortVideo`] с приоритетом **bulk** (раздел 4.2: bulk не
//! занимает эфир, пока есть непереданные high; маршрутизация —
//! [`crate::routing::route`]: Wi-Fi Direct → gateway → BLE fallback).
//!
//! ## Лимиты (раздел 4.3)
//!
//! - Видео: до 1 минуты, до 50 МБ (константы в [`crate::types::limits`]).
//! - Фото/файлы: без жёсткого лимита ядра (лимиты очереди — раздел 5.1),
//!   но размер учитывается в `size_bytes` для ограничений очереди.

use crate::message::Message;

const VIDEO_PAYLOAD_MAGIC: &[u8; 8] = b"ROYVID1\0";

/// Разобранный payload короткого видео: длительность и исходные байты файла.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ParsedVideoPayload {
    pub duration_ms: u64,
    pub video: Vec<u8>,
}

/// Разбирает payload `SHORT_VIDEO`. Возвращает `None` для повреждённого
/// заголовка или превышения лимитов; произвольные байты не считаются видео.
#[uniffi::export]
pub fn parse_video_payload(payload: &[u8]) -> Option<ParsedVideoPayload> {
    if payload.len() < 12 || &payload[..8] != VIDEO_PAYLOAD_MAGIC {
        return None;
    }
    let duration_ms = u32::from_le_bytes(payload[8..12].try_into().ok()?) as u64;
    if duration_ms > limits::MAX_VIDEO_DURATION.as_millis() as u64 {
        return None;
    }
    let video = payload[12..].to_vec();
    if video.is_empty() || video.len() as u64 > limits::MAX_VIDEO_BYTES {
        return None;
    }
    Some(ParsedVideoPayload { duration_ms, video })
}
use crate::types::{limits, MessageType, PeerId};

/// Ошибка медиа-сообщения. Plain-enum: uniffi экспортирует варианты
/// в Kotlin как `enum class` (урок crypto.rs: `#[derive(uniffi::Error)]`
/// enum в Kotlin не экспортирует варианты).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum MediaError {
    /// Видео превышает допустимую длительность (раздел 4.3: до 1 минуты).
    VideoTooLong,
    /// Видео превышает допустимый размер (раздел 4.3: до 50 МБ).
    VideoTooLarge,
    /// Пустой payload (нет данных медиа).
    EmptyPayload,
}

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::VideoTooLong => write!(f, "video exceeds duration limit (60s)"),
            Self::VideoTooLarge => write!(f, "video exceeds size limit (50 MiB)"),
            Self::EmptyPayload => write!(f, "media payload is empty"),
        }
    }
}

impl std::error::Error for MediaError {}

/// Создаёт медиа-сообщение [`MessageType::Photo`] (раздел 4.1).
///
/// `payload` — байты фото (со сжатием). Приоритет — bulk (раздел 4.2).
#[uniffi::export]
pub fn build_photo_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    payload: Vec<u8>,
) -> Result<Message, MediaError> {
    if payload.is_empty() {
        return Err(MediaError::EmptyPayload);
    }
    Ok(Message::new(
        id,
        sender,
        recipient,
        MessageType::Photo,
        payload,
    ))
}

/// Создаёт медиа-сообщение [`MessageType::File`] (раздел 4.1).
///
/// `payload` — байты файла. Приоритет — bulk (раздел 4.2).
#[uniffi::export]
pub fn build_file_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    payload: Vec<u8>,
) -> Result<Message, MediaError> {
    if payload.is_empty() {
        return Err(MediaError::EmptyPayload);
    }
    Ok(Message::new(
        id,
        sender,
        recipient,
        MessageType::File,
        payload,
    ))
}

/// Создаёт медиа-сообщение [`MessageType::ShortVideo`] (разделы 4.1, 4.3).
///
/// `payload` — байты видеофайла. Проверяются лимиты раздела 4.3:
/// длительность до 1 минуты и размер до 50 МБ.
///
/// `duration_ms` — длительность видео в миллисекундах (0 — не задана,
/// проверка длительности пропускается; размер проверяется всегда).
///
/// Приоритет — bulk (раздел 4.2).
#[uniffi::export]
pub fn build_video_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    payload: Vec<u8>,
    duration_ms: u64,
) -> Result<Message, MediaError> {
    if payload.is_empty() {
        return Err(MediaError::EmptyPayload);
    }
    if duration_ms > limits::MAX_VIDEO_DURATION.as_millis() as u64 {
        return Err(MediaError::VideoTooLong);
    }
    let size = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    if size > limits::MAX_VIDEO_BYTES {
        return Err(MediaError::VideoTooLarge);
    }
    let mut payload_with_meta = Vec::with_capacity(12 + payload.len());
    payload_with_meta.extend_from_slice(VIDEO_PAYLOAD_MAGIC);
    payload_with_meta.extend_from_slice(&(duration_ms as u32).to_le_bytes());
    payload_with_meta.extend_from_slice(&payload);
    Ok(Message::new(
        id,
        sender,
        recipient,
        MessageType::ShortVideo,
        payload_with_meta,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Priority;

    #[test]
    fn photo_has_bulk_priority() {
        let msg = build_photo_message("p1".into(), "alice".into(), "bob".into(), vec![1, 2, 3])
            .expect("photo");
        assert_eq!(msg.message_type, MessageType::Photo);
        assert_eq!(msg.priority, Priority::Bulk);
        assert_eq!(msg.size_bytes, 3);
    }

    #[test]
    fn file_has_bulk_priority() {
        let msg = build_file_message("f1".into(), "alice".into(), "bob".into(), vec![0u8; 10])
            .expect("file");
        assert_eq!(msg.message_type, MessageType::File);
        assert_eq!(msg.priority, Priority::Bulk);
    }

    #[test]
    fn video_within_limits_ok() {
        let msg = build_video_message(
            "v1".into(),
            "alice".into(),
            "bob".into(),
            vec![0u8; 1024],
            30_000,
        )
        .expect("video");
        assert_eq!(msg.message_type, MessageType::ShortVideo);
        assert_eq!(msg.priority, Priority::Bulk);
        let parsed = parse_video_payload(&msg.payload).expect("video envelope");
        assert_eq!(parsed.duration_ms, 30_000);
        assert_eq!(parsed.video, vec![0u8; 1024]);
    }

    #[test]
    fn video_too_long_rejected() {
        let err = build_video_message(
            "v2".into(),
            "alice".into(),
            "bob".into(),
            vec![0u8; 1024],
            limits::MAX_VIDEO_DURATION.as_millis() as u64 + 1,
        )
        .expect_err("too long");
        assert_eq!(err, MediaError::VideoTooLong);
    }

    #[test]
    fn video_too_large_rejected() {
        let err = build_video_message(
            "v3".into(),
            "alice".into(),
            "bob".into(),
            vec![0u8; limits::MAX_VIDEO_BYTES as usize + 1],
            30_000,
        )
        .expect_err("too large");
        assert_eq!(err, MediaError::VideoTooLarge);
    }

    #[test]
    fn malformed_video_header_is_rejected() {
        assert!(parse_video_payload(b"not-a-video").is_none());
        let mut msg = build_video_message(
            "v5".into(),
            "a".into(),
            "b".into(),
            vec![1, 2, 3],
            1_000,
        )
        .expect("video");
        msg.payload[0] ^= 1;
        assert!(parse_video_payload(&msg.payload).is_none());
    }

    #[test]
    fn empty_payload_rejected() {
        assert_eq!(
            build_photo_message("p2".into(), "a".into(), "b".into(), vec![]),
            Err(MediaError::EmptyPayload)
        );
        assert_eq!(
            build_file_message("f2".into(), "a".into(), "b".into(), vec![]),
            Err(MediaError::EmptyPayload)
        );
        assert_eq!(
            build_video_message("v4".into(), "a".into(), "b".into(), vec![], 1000),
            Err(MediaError::EmptyPayload)
        );
    }
}
