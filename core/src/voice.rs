//! Голосовые заметки — Opus-кодирование (спецификация v2.1, разделы 4.1, 4.2).
//!
//! Голосовая заметка — сообщение [`MessageType::Voice`] с приоритетом
//! **high** (раздел 4.2: голос идёт по BLE, не вытесняется bulk-медиа).
//! Payload — Opus-пакет (RFC 6716), закодированный чистым Rust-кодеком
//! [`opus_pure`] (без нативных зависимостей).
//!
//! ## Формат payload
//!
//! ```text
//! [magic "ROYV" (4) || duration_ms (u32 LE) || sample_rate (u32 LE)
//!  || channels (u16 LE) || opus_packet ( остальное )]
//! ```
//!
//! Заголовок несёт метаданные для воспроизведения; Opus-пакет — сам звук.

use opus_pure::{Application, OpusDecoder, OpusEncoder};

use crate::message::Message;
use crate::types::{MessageType, PeerId};

/// Размер заголовка голосовой заметки: magic(4) + duration(4) + rate(4) +
/// channels(2) = 14 байт.
const HEADER_LEN: usize = 14;
/// Магическая метка голосовой заметки.
const MAGIC: &[u8; 4] = b"ROYV";

/// Максимальная длительность голосовой заметки: 5 минут (защита от
/// переполнения очереди, раздел 5.1).
const MAX_VOICE_DURATION_MS: u32 = 5 * 60 * 1000;

/// Ошибка голосовой заметки. Реализует `std::error::Error` и `uniffi::Error`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum VoiceError {
    /// Ошибка кодирования/декодирования Opus.
    Codec(String),
    /// Payload слишком короткий (нет заголовка или Opus-пакета).
    PacketTooShort,
    /// Неверная магическая метка (не голосовая заметка).
    BadMagic,
    /// Длительность превышает допустимый лимит.
    DurationTooLong,
}

impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Codec(msg) => write!(f, "voice codec error: {msg}"),
            Self::PacketTooShort => write!(f, "voice packet too short"),
            Self::BadMagic => write!(f, "voice packet: bad magic"),
            Self::DurationTooLong => write!(f, "voice duration exceeds limit"),
        }
    }
}

impl std::error::Error for VoiceError {}

impl From<opus_pure::Error> for VoiceError {
    fn from(e: opus_pure::Error) -> Self {
        VoiceError::Codec(e.to_string())
    }
}

/// Кодирует PCM-сэмпла (f32, диапазон [-1, 1]) в Opus-пакет с заголовком
/// голосовой заметки «Рой».
///
/// `pcm` — интерлированные сэмплы (L, R, L, R, ... для стерео).
/// `sample_rate` — частота дискретизации (支持 8000/12000/16000/24000/48000).
/// `channels` — 1 (моно) или 2 (стерео).
/// `duration_ms` — длительность в миллисекундах (для заголовка).
///
/// Возвращает пакет вида `[magic || duration || rate || channels || opus]`.
pub fn encode_voice_note(
    pcm: &[f32],
    sample_rate: u32,
    channels: u16,
    duration_ms: u32,
) -> Result<Vec<u8>, VoiceError> {
    if duration_ms > MAX_VOICE_DURATION_MS {
        return Err(VoiceError::DurationTooLong);
    }
    if channels == 0 {
        return Err(VoiceError::Codec("channels must be 1 or 2".to_owned()));
    }

    // Кодируем весь PCM одним Opus-энкодером. Opus кодирует блоками по
    // 2.5/5/10/20/40/60 мс; для простоты этап 2 кодируем одним блоком
    // (pcm.len() / channels сэмплов на канал).
    let frame = pcm.len() / channels as usize;
    let mut encoder = OpusEncoder::new(sample_rate as i32, channels as usize, Application::Audio)?;
    let mut packet = vec![0u8; opus_pure::MAX_PACKET_BYTES];
    let n = encoder.encode(pcm, frame, &mut packet)?;
    let opus_packet = &packet[..n];

    // Собираем заголовок + Opus-пакет.
    let mut out = Vec::with_capacity(HEADER_LEN + opus_packet.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&duration_ms.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(opus_packet);
    Ok(out)
}

/// Декодирует Opus-пакет голосовой заметки «Рой» в PCM-сэмплa (f32).
///
/// Возвращает `(pcm, sample_rate, channels)`.
pub fn decode_voice_note(payload: &[u8]) -> Result<(Vec<f32>, u32, u16), VoiceError> {
    if payload.len() < HEADER_LEN {
        return Err(VoiceError::PacketTooShort);
    }
    if &payload[..4] != MAGIC {
        return Err(VoiceError::BadMagic);
    }
    let duration_ms = u32::from_le_bytes(payload[4..8].try_into().unwrap());
    let sample_rate = u32::from_le_bytes(payload[8..12].try_into().unwrap());
    let channels = u16::from_le_bytes(payload[12..14].try_into().unwrap());
    let opus_packet = &payload[HEADER_LEN..];

    let mut decoder = OpusDecoder::new(sample_rate as i32, channels as usize)?;
    // Максимальный размер выхода: 120 мс * 48 кГц * 2 канала = 11520 сэмплов.
    let max_samples = 120 * 48 * 2;
    let mut pcm = vec![0.0f32; max_samples];
    let n = decoder.decode(opus_packet, &mut pcm, false)?;
    pcm.truncate(n);
    // Проверяем, что длительность в допустимых пределах.
    if duration_ms > MAX_VOICE_DURATION_MS {
        return Err(VoiceError::DurationTooLong);
    }
    Ok((pcm, sample_rate, channels))
}

/// Создаёт голосовое сообщение [`MessageType::Voice`] с приоритетом high
/// (раздел 4.2). `payload` — Opus-пакет из [`encode_voice_note`].
pub fn build_voice_message(
    id: String,
    sender: PeerId,
    recipient: PeerId,
    payload: Vec<u8>,
) -> Message {
    Message::new(id, sender, recipient, MessageType::Voice, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Генерирует короткий PCM-сигнал (тихий шум) для теста.
    fn sample_pcm(samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| (i as f32 * 0.01).sin() * 0.1)
            .collect()
    }

    #[test]
    fn encode_decode_roundtrip() {
        // 20 мс при 48 кГц моно = 960 сэмплов.
        let pcm = sample_pcm(960);
        let payload = encode_voice_note(&pcm, 48_000, 1, 20).expect("encode");
        let (decoded, rate, channels) = decode_voice_note(&payload).expect("decode");
        assert_eq!(rate, 48_000);
        assert_eq!(channels, 1);
        // Opus — lossy: точное совпадение не гарантировано, но декодер
        // должен вернуть непустой PCM.
        assert!(!decoded.is_empty());
    }

    #[test]
    fn bad_magic_rejected() {
        let mut payload = vec![0u8; HEADER_LEN + 10];
        payload[..4].copy_from_slice(b"XXXX");
        assert_eq!(decode_voice_note(&payload), Err(VoiceError::BadMagic));
    }

    #[test]
    fn packet_too_short_rejected() {
        assert_eq!(
            decode_voice_note(&[0u8; 5]),
            Err(VoiceError::PacketTooShort)
        );
    }

    #[test]
    fn duration_too_long_rejected() {
        let pcm = sample_pcm(960);
        assert_eq!(
            encode_voice_note(&pcm, 48_000, 1, MAX_VOICE_DURATION_MS + 1),
            Err(VoiceError::DurationTooLong)
        );
    }

    #[test]
    fn voice_message_has_high_priority() {
        let msg = build_voice_message(
            "v1".into(),
            "alice".into(),
            "bob".into(),
            vec![0u8; HEADER_LEN],
        );
        assert_eq!(msg.message_type, MessageType::Voice);
        assert_eq!(msg.priority, crate::types::Priority::High);
    }
}
