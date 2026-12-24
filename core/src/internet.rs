//! Чистая часть защищённого интернет-транспорта Roy (spec §14, §5.5).
//!
//! Здесь нет сетевого I/O и нет подмены TLS: модуль проверяет конфигурацию
//! WSS-релея, задаёт padded-кадры приложения и транспортно-зависимое
//! расписание повторов. Реальный TLS-канал обязан использовать только
//! `wss://` с валидным публичным сертификатом.

use getrandom::fill;

/// Ошибка конфигурации/кадра интернет-транспорта.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum InternetError {
    InvalidEndpoint(String),
    InvalidFrame(String),
    Random(String),
}

impl std::fmt::Display for InternetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InternetError::InvalidEndpoint(msg) => write!(f, "invalid WSS endpoint: {msg}"),
            InternetError::InvalidFrame(msg) => write!(f, "invalid internet frame: {msg}"),
            InternetError::Random(msg) => write!(f, "random source failed: {msg}"),
        }
    }
}

impl std::error::Error for InternetError {}

/// Проверенный WSS-endpoint релея. Пользовательская часть URL (login/password)
/// запрещена: учётные данные не должны попадать в логи/конфигурацию открыто.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WssEndpoint {
    pub host: String,
    pub port: u16,
    pub path: String,
}

/// Разбирает и проверяет `wss://` URL. Отклоняет `ws://`, userinfo, query,
/// fragment, localhost/IP-literal и невалидные DNS-имена. Это fail-closed:
/// insecure-схема никогда не превращается в допустимый endpoint.
#[uniffi::export]
pub fn parse_wss_endpoint(url: &str) -> Result<WssEndpoint, InternetError> {
    if url.is_empty() || url.trim() != url {
        return Err(InternetError::InvalidEndpoint(
            "URL is empty or has surrounding whitespace".into(),
        ));
    }
    if url.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err(InternetError::InvalidEndpoint(
            "URL contains whitespace/control characters".into(),
        ));
    }
    let rest = url.strip_prefix("wss://").ok_or_else(|| {
        InternetError::InvalidEndpoint("only wss:// scheme is allowed".into())
    })?;
    if rest.is_empty() {
        return Err(InternetError::InvalidEndpoint("missing host".into()));
    }
    if rest.contains('#') || rest.contains('?') {
        return Err(InternetError::InvalidEndpoint(
            "fragment/query is not allowed in relay URL".into(),
        ));
    }
    if rest.contains('@') {
        return Err(InternetError::InvalidEndpoint(
            "userinfo/credentials are not allowed".into(),
        ));
    }
    let (authority, path_part) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, "/".to_string()),
    };
    if authority.is_empty() {
        return Err(InternetError::InvalidEndpoint("missing host".into()));
    }
    if authority.contains('[') || authority.contains(']') {
        return Err(InternetError::InvalidEndpoint(
            "IP literal is not allowed; use a public DNS hostname".into(),
        ));
    }
    let (host_raw, port) = match authority.rsplit_once(':') {
        Some((host, port_text)) => {
            if host.contains(':') || port_text.is_empty() {
                return Err(InternetError::InvalidEndpoint("malformed host:port".into()));
            }
            let port = port_text
                .parse::<u16>()
                .ok()
                .filter(|port| *port > 0)
                .ok_or_else(|| InternetError::InvalidEndpoint("invalid port".into()))?;
            (host, port)
        }
        None => (authority, 443_u16),
    };
    let host = host_raw.to_ascii_lowercase();
    if !valid_public_dns_host(&host) {
        return Err(InternetError::InvalidEndpoint(
            "host must be a public multi-label DNS name".into(),
        ));
    }
    Ok(WssEndpoint {
        host,
        port,
        path: path_part,
    })
}

fn valid_public_dns_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let labels_valid = labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    });
    if !labels_valid {
        return false;
    }
    // TLD не может быть чисто числовым: это отсекает IPv4-литералы.
    labels
        .last()
        .is_some_and(|label| label.bytes().any(|byte| byte.is_ascii_alphabetic()))
}

/// Разрешённые размеры padded-кадра (байты). Размеры служебных кадров и
/// небольших сообщений выравниваются до одной из корзин, чтобы DPI не видел
/// точную длину сообщения.
pub const INTERNET_FRAME_BUCKETS: [usize; 5] = [1_024, 4_096, 16_384, 65_536, 262_144];
pub const INTERNET_MAX_FRAME_BYTES: usize = 262_144;

/// Кодирует payload в padded-кадр: `[length:u32 LE][payload][random padding]`.
/// Полный размер всегда равен одной из фиксированных корзин.
#[uniffi::export]
pub fn pad_internet_frame(payload: &[u8]) -> Result<Vec<u8>, InternetError> {
    if payload.is_empty() {
        return Err(InternetError::InvalidFrame("empty payload".into()));
    }
    let needed = payload
        .len()
        .checked_add(4)
        .ok_or_else(|| InternetError::InvalidFrame("payload length overflow".into()))?;
    let bucket = INTERNET_FRAME_BUCKETS
        .iter()
        .copied()
        .find(|size| *size >= needed)
        .ok_or_else(|| InternetError::InvalidFrame("payload exceeds WSS frame limit".into()))?;
    let mut frame = vec![0_u8; bucket];
    let len = u32::try_from(payload.len())
        .map_err(|_| InternetError::InvalidFrame("payload length overflow".into()))?;
    frame[..4].copy_from_slice(&len.to_le_bytes());
    frame[4..4 + payload.len()].copy_from_slice(payload);
    if 4 + payload.len() < bucket {
        fill(&mut frame[4 + payload.len()..]).map_err(|_| {
            InternetError::Random("unable to generate padding bytes".into())
        })?;
    }
    Ok(frame)
}

/// Проверяет bucket/padding и извлекает исходный payload.
#[uniffi::export]
pub fn unpad_internet_frame(frame: &[u8]) -> Result<Vec<u8>, InternetError> {
    if !INTERNET_FRAME_BUCKETS.contains(&frame.len()) {
        return Err(InternetError::InvalidFrame(
            "frame size is not an allowed padding bucket".into(),
        ));
    }
    let len_bytes: [u8; 4] = frame
        .get(..4)
        .ok_or_else(|| InternetError::InvalidFrame("missing length prefix".into()))?
        .try_into()
        .map_err(|_| InternetError::InvalidFrame("short length prefix".into()))?;
    let len = u32::from_le_bytes(len_bytes) as usize;
    if len == 0 || len > frame.len().saturating_sub(4) {
        return Err(InternetError::InvalidFrame(
            "declared payload length is out of bounds".into(),
        ));
    }
    Ok(frame[4..4 + len].to_vec())
}

/// Транспортно-зависимое расписание прямого WSS: при ошибке соединения
/// 15→30→60→120→300→900→1800→3600 с с ±20% jitter. Без известной
/// сессии/присутствия возвращает `None` — сообщение parked и попытка не
/// расходуется. `jitter_sample` — случайное u16 (например, из getrandom).
#[uniffi::export]
pub fn wss_retry_delay_ms(
    failure_count: u32,
    jitter_sample: u16,
    has_session: bool,
) -> Option<u64> {
    if !has_session {
        return None;
    }
    const BASE_SECONDS: [u64; 8] = [15, 30, 60, 120, 300, 900, 1800, 3600];
    let index = failure_count.saturating_sub(1).min(7) as usize;
    let base_ms = BASE_SECONDS[index] * 1_000;
    // 8000..=12000 в единицах 1/10000 даёт диапазон 80%..120%.
    let factor = 8_000_u64 + u64::from(jitter_sample % 4_001);
    Some(base_ms.saturating_mul(factor) / 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_accepts_wss_with_path_and_port() {
        let endpoint = parse_wss_endpoint("wss://Relay.Example.org:9443/roy/v1").expect("wss");
        assert_eq!(endpoint.host, "relay.example.org");
        assert_eq!(endpoint.port, 9443);
        assert_eq!(endpoint.path, "/roy/v1");
        let default_port = parse_wss_endpoint("wss://relay.example.org").expect("default");
        assert_eq!(default_port.port, 443);
        assert_eq!(default_port.path, "/");
    }

    #[test]
    fn endpoint_rejects_insecure_or_ambiguous_forms() {
        for url in [
            "ws://relay.example.org/roy",
            "http://relay.example.org/",
            "wss://user:pass@relay.example.org/",
            "wss://relay.example.org/?token=secret",
            "wss://relay.example.org/#fragment",
            "wss://127.0.0.1/",
            "wss://localhost/",
            "wss://relay.example.org:0/",
            "wss://relay.example.org:70000/",
            " wss://relay.example.org/",
            "wss://relay.example.org/\n",
            "wss://-bad.example.org/",
        ] {
            assert!(
                parse_wss_endpoint(url).is_err(),
                "must reject {url:?}"
            );
        }
    }

    #[test]
    fn padded_frame_roundtrip_all_buckets() {
        for size in [1_usize, 100, 1_020, 1_021, 4_092, 16_380, 65_532] {
            let payload = vec![0xA5_u8; size];
            let frame = pad_internet_frame(&payload).expect("pad");
            assert!(INTERNET_FRAME_BUCKETS.contains(&frame.len()));
            assert_eq!(unpad_internet_frame(&frame).expect("unpad"), payload);
        }
    }

    #[test]
    fn padding_hides_payload_length_inside_same_bucket() {
        let a = pad_internet_frame(&[1_u8; 10]).expect("a");
        let b = pad_internet_frame(&[2_u8; 900]).expect("b");
        assert_eq!(a.len(), 1_024);
        assert_eq!(b.len(), 1_024);
    }

    #[test]
    fn invalid_frame_is_rejected() {
        assert!(pad_internet_frame(&[]).is_err());
        let oversized = vec![0_u8; INTERNET_MAX_FRAME_BYTES];
        assert!(pad_internet_frame(&oversized).is_err());
        assert!(unpad_internet_frame(&[0_u8; 32]).is_err());
        let mut frame = pad_internet_frame(b"hello").expect("frame");
        frame[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(unpad_internet_frame(&frame).is_err());
    }

    #[test]
    fn wss_backoff_is_long_bounded_and_jittered() {
        assert_eq!(wss_retry_delay_ms(1, 0, true), Some(12_000));
        assert_eq!(wss_retry_delay_ms(1, 4_000, true), Some(18_000));
        assert_eq!(wss_retry_delay_ms(2, 0, true), Some(24_000));
        assert_eq!(wss_retry_delay_ms(8, 2_000, true), Some(3_600_000));
        assert_eq!(wss_retry_delay_ms(50, 2_000, true), Some(3_600_000));
        assert_eq!(wss_retry_delay_ms(1, 2_000, false), None);
    }
}
