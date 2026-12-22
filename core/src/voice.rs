//! Голосовые заметки — Opus-кодирование (спецификация v2.1, разделы 4.1, 4.2).
//!
//! Голосовая заметка — сообщение [`MessageType::Voice`] с приоритетом
//! **high** (раздел 4.2: голос идёт по BLE, не вытесняется bulk-медиа).
//! Payload — Opus-потоки (RFC 6716), закодированные чистым Rust-кодеком
//! [`opus_pure`] (без нативных зависимостей).
//!
//! ## Формат payload
//!
//! ```text
//! [magic "ROYV" (4) || duration_ms (u32 LE) || sample_rate (u32 LE)
//!  || channels (u16 LE) || packet_count (u16 LE)
//!  || (packet_len (u16 LE) || opus_packet)*]
//! ```
//!
//! Заголовок несёт метаданные для воспроизведения; дальше — список
//! Opus-пакетов по 20 мс (стандартный размер кадра голосовых заметок),
//! каждый с 2-байтовым префиксом длины.

use opus_pure::{Application, OpusDecoder, OpusEncoder};

use crate::message::Message;
use crate::types::{MessageType, PeerId};

/// Размер заголовка голосовой заметки: magic(4) + duration(4) + rate(4) +
/// channels(2) + packet_count(2) = 16 байт.
const HEADER_LEN: usize = 16;
/// Магическая метка голосовой заметки.
const MAGIC: &[u8; 4] = b"ROYV";
/// Длительность кадра Opus: 20 мс (стандарт для голосовых заметок).
const FRAME_MS: usize = 20;

/// Максимальная длительность голосовой заметки: 5 минут (защита от
/// переполнения очереди, раздел 5.1).
const MAX_VOICE_DURATION_MS: u32 = 5 * 60 * 1000;

/// Ошибка голосовой заметки. Plain-enum: uniffi экспортирует варианты
/// в Kotlin как `enum class` (урок crypto.rs: `#[derive(uniffi::Error)]`
/// enum в Kotlin не экспортирует варианты).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VoiceError {
    /// Ошибка кодирования/декодирования Opus.
    Codec,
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
            Self::Codec => write!(f, "voice codec error"),
            Self::PacketTooShort => write!(f, "voice packet too short"),
            Self::BadMagic => write!(f, "voice packet: bad magic"),
            Self::DurationTooLong => write!(f, "voice duration exceeds limit"),
        }
    }
}

impl std::error::Error for VoiceError {}

impl From<opus_pure::Error> for VoiceError {
    fn from(_e: opus_pure::Error) -> Self {
        VoiceError::Codec
    }
}

/// Кодирует PCM-сэмпла (f32, диапазон [-1, 1]) в Opus-потоки голосовой
/// заметки «Рой».
///
/// `pcm` — интерлированные сэмплы (L, R, L, R, ... для стерео).
/// `sample_rate` — частота дискретизации (поддерживаются 8000/12000/16000/
/// 24000/48000).
/// `channels` — 1 (моно) или 2 (стерео).
/// `duration_ms` — длительность в миллисекундах (для заголовка).
///
/// Возвращает пакет вида `[заголовок || (len || opus_packet)*]` с кадрами
/// по 20 мс; хвост PCM дополняется тишиной до полного кадра.
#[uniffi::export]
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
        return Err(VoiceError::Codec);
    }

    let channels_us = channels as usize;
    // Сэмплов на канал в кадре 20 мс (например, 960 при 48 кГц).
    let frame_samples = (sample_rate as usize * FRAME_MS) / 1000;
    if frame_samples == 0 {
        return Err(VoiceError::Codec);
    }

    let mut encoder = OpusEncoder::new(
        sample_rate as i32,
        channels_us,
        // Voip: SILK-смещение для речи — голосовые заметки это речь.
        Application::Voip,
    )?;
    // Битрейт: 32 кбит/с моно, 64 кбит/с стерео — достаточно для речи,
    // экономит очередь (раздел 5.1).
    encoder.bitrate_bps = if channels == 1 { 32_000 } else { 64_000 };

    // Дополняем PCM тишиной до полного кадра (хвост короче 20 мс).
    let block = frame_samples * channels_us;
    let mut padded = pcm.to_vec();
    padded.resize(pcm.len().div_ceil(block) * block, 0.0);

    // Кодируем кадрами по 20 мс.
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut packet = vec![0u8; opus_pure::MAX_PACKET_BYTES];
    for chunk in padded.chunks(block) {
        let n = encoder.encode(chunk, frame_samples, &mut packet)?;
        packets.push(packet[..n].to_vec());
    }
    if packets.is_empty() {
        // Пустой PCM: один кадр тишины, чтобы декодер вернулся.
        let silent = vec![0.0f32; block];
        let n = encoder.encode(&silent, frame_samples, &mut packet)?;
        packets.push(packet[..n].to_vec());
    }

    // Собираем заголовок + пакеты с префиксами длин.
    let mut out = Vec::with_capacity(HEADER_LEN + packets.len() * 2 + packet.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&duration_ms.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    let packet_count = u16::try_from(packets.len()).map_err(|_| VoiceError::Codec)?;
    out.extend_from_slice(&packet_count.to_le_bytes());
    for p in &packets {
        let len = u16::try_from(p.len()).map_err(|_| VoiceError::Codec)?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(p);
    }
    Ok(out)
}

/// Декодированная голосовая заметка: PCM-сэмплa + метаданные для
/// воспроизведения.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct VoiceAudio {
    /// PCM-сэмплa (f32, диапазон [-1, 1], интерлированные каналы).
    pub pcm: Vec<f32>,
    /// Частота дискретизации (Гц).
    pub sample_rate: u32,
    /// Количество каналов (1 — моно, 2 — стерео).
    pub channels: u16,
}

/// Декодирует Opus-потоки голосовой заметки «Рой» в PCM-сэмплa (f32).
///
/// Возвращает [`VoiceAudio`] (pcm + sample_rate + channels).
#[uniffi::export]
pub fn decode_voice_note(payload: &[u8]) -> Result<VoiceAudio, VoiceError> {
    if payload.len() < HEADER_LEN {
        return Err(VoiceError::PacketTooShort);
    }
    if &payload[..4] != MAGIC {
        return Err(VoiceError::BadMagic);
    }
    let duration_ms = u32::from_le_bytes(payload[4..8].try_into().unwrap());
    let sample_rate = u32::from_le_bytes(payload[8..12].try_into().unwrap());
    let channels = u16::from_le_bytes(payload[12..14].try_into().unwrap());
    let packet_count = u16::from_le_bytes(payload[14..16].try_into().unwrap());
    if duration_ms > MAX_VOICE_DURATION_MS {
        return Err(VoiceError::DurationTooLong);
    }

    let channels_us = channels as usize;
    let frame_samples = (sample_rate as usize * FRAME_MS) / 1000;
    if frame_samples == 0 || channels_us == 0 {
        return Err(VoiceError::Codec);
    }
    let mut decoder = OpusDecoder::new(sample_rate as i32, channels_us)?;

    let mut pcm = Vec::new();
    let mut offset = HEADER_LEN;
    for _ in 0..packet_count {
        if offset + 2 > payload.len() {
            return Err(VoiceError::PacketTooShort);
        }
        let len = u16::from_le_bytes(payload[offset..offset + 2].try_into().unwrap()) as usize;
        offset += 2;
        if offset + len > payload.len() {
            return Err(VoiceError::PacketTooShort);
        }
        // Выход на кадр: 120 мс максимум на пакет (защита от мусора).
        let max_frame = (sample_rate as usize * 120) / 1000;
        let mut frame = vec![0.0f32; max_frame * channels_us];
        let n = decoder.decode(&payload[offset..offset + len], frame_samples, &mut frame)?;
        frame.truncate(n);
        pcm.extend_from_slice(&frame);
        offset += len;
    }
    Ok(VoiceAudio {
        pcm,
        sample_rate,
        channels,
    })
}

/// Создаёт голосовое сообщение [`MessageType::Voice`] с приоритетом high
/// (раздел 4.2). `payload` — пакет из [`encode_voice_note`].
#[uniffi::export]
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
    fn encode_decode_roundtrip_mono() {
        // 20 мс при 48 кГц моно = 960 сэмплов.
        let pcm = sample_pcm(960);
        let payload = encode_voice_note(&pcm, 48_000, 1, 20).expect("encode");
        let audio = decode_voice_note(&payload).expect("decode");
        assert_eq!(audio.sample_rate, 48_000);
        assert_eq!(audio.channels, 1);
        // Opus — lossy: точное совпадение не гарантировано, но декодер
        // должен вернуть непустой PCM.
        assert!(!audio.pcm.is_empty());
    }

    #[test]
    fn encode_decode_roundtrip_stereo() {
        // 40 мс стерео = 3840 сэмплов (2 канала × 1920).
        let pcm = sample_pcm(3840);
        let payload = encode_voice_note(&pcm, 48_000, 2, 40).expect("encode");
        let audio = decode_voice_note(&payload).expect("decode");
        assert_eq!(audio.channels, 2);
        assert!(!audio.pcm.is_empty());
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
