//! Чистая часть защищённого интернет-транспорта Roy (spec §14, §5.5).
//!
//! Здесь нет сетевого I/O и нет подмены TLS: модуль проверяет конфигурацию
//! WSS-релея, задаёт padded-кадры приложения и транспортно-зависимое
//! расписание повторов. Реальный TLS-канал обязан использовать только
//! `wss://` с валидным публичным сертификатом.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use getrandom::fill;
use sha2::{Digest, Sha256};

use crate::identity::IdentityKeyPair;
use crate::post_quantum::{ml_dsa_sign, ml_dsa_verify};

/// Ошибка конфигурации/кадра интернет-транспорта.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum InternetError {
    InvalidEndpoint(String),
    InvalidFrame(String),
    Random(String),
    InvalidAuth(String),
}

impl std::fmt::Display for InternetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InternetError::InvalidEndpoint(msg) => write!(f, "invalid WSS endpoint: {msg}"),
            InternetError::InvalidFrame(msg) => write!(f, "invalid internet frame: {msg}"),
            InternetError::Random(msg) => write!(f, "random source failed: {msg}"),
            InternetError::InvalidAuth(msg) => write!(f, "invalid relay auth: {msg}"),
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
    let rest = url
        .strip_prefix("wss://")
        .ok_or_else(|| InternetError::InvalidEndpoint("only wss:// scheme is allowed".into()))?;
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

/// Проверенный динамический список WSS-релеев: 1–16 уникальных endpoint.
/// Дубликаты по нормализованному host/port/path удаляются; невалидный любой
/// элемент отклоняет весь список (fail-closed), чтобы не откатиться на mesh
/// или insecure URL незаметно.
#[uniffi::export]
pub fn parse_wss_relay_list(urls: &[String]) -> Result<Vec<WssEndpoint>, InternetError> {
    if urls.is_empty() || urls.len() > 16 {
        return Err(InternetError::InvalidEndpoint(
            "relay list must contain 1..=16 WSS endpoints".into(),
        ));
    }
    let mut endpoints: Vec<WssEndpoint> = Vec::new();
    for url in urls {
        let endpoint = parse_wss_endpoint(url)?;
        if !endpoints.iter().any(|existing| {
            existing.host == endpoint.host
                && existing.port == endpoint.port
                && existing.path == endpoint.path
        }) {
            endpoints.push(endpoint);
        }
    }
    Ok(endpoints)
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
        fill(&mut frame[4 + payload.len()..])
            .map_err(|_| InternetError::Random("unable to generate padding bytes".into()))?;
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

/// Jitter задержки отправки WSS-кадра по §14.4: 50–500 мс. `sample` — любое
/// случайное u32 (например, SecureRandom.nextInt); равномерное покрытие 451
/// допустимого значения ms. Задержка применяется к уже готовому padded-кадру
/// и не заменяет TLS/padding.
#[uniffi::export]
pub fn wss_send_jitter_ms(sample: u32) -> u64 {
    50 + u64::from(sample % 451)
}

/// Случайный интервал прикладного heartbeat 20–45 с. В отличие от строго
/// периодического TCP/WebSocket ping это уменьшает ритмическую сигнатуру
/// соединения (§14.4). Сервер обязан ответить pong с тем же nonce.
#[uniffi::export]
pub fn wss_keepalive_interval_ms(sample: u32) -> u64 {
    20_000 + u64::from(sample % 25_001)
}

const RELAY_AUTH_DOMAIN: &[u8] = b"roy-relay-auth-v1\0";

/// Доказательство устройства релею: подписи challenge серверным nonce.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RelayAuthProof {
    pub ed25519_signature: Vec<u8>,
    pub mldsa_signature: Vec<u8>,
}

fn relay_auth_material(relay_host: &str, nonce: &[u8]) -> Result<Vec<u8>, InternetError> {
    let endpoint = parse_wss_endpoint(&format!("wss://{relay_host}/"))
        .map_err(|_| InternetError::InvalidAuth("invalid relay host".into()))?;
    if endpoint.host.len() > u16::MAX as usize {
        return Err(InternetError::InvalidAuth("relay host too long".into()));
    }
    if !(16..=64).contains(&nonce.len()) {
        return Err(InternetError::InvalidAuth(
            "nonce must be 16..=64 bytes".into(),
        ));
    }
    let host_bytes = endpoint.host.as_bytes();
    let mut material =
        Vec::with_capacity(RELAY_AUTH_DOMAIN.len() + 2 + host_bytes.len() + nonce.len());
    material.extend_from_slice(RELAY_AUTH_DOMAIN);
    material.extend_from_slice(&(host_bytes.len() as u16).to_le_bytes());
    material.extend_from_slice(host_bytes);
    material.extend_from_slice(nonce);
    Ok(material)
}

/// Подписывает серверный challenge ключами устройства. Приватные ключи
/// остаются на устройстве; релею передаются только подписи.
#[uniffi::export]
pub fn sign_relay_auth(
    keypair: &IdentityKeyPair,
    relay_host: &str,
    nonce: &[u8],
) -> Result<RelayAuthProof, InternetError> {
    if keypair.secret_signing_key.len() != 32 || keypair.secret_signing_key_pq.len() != 32 {
        return Err(InternetError::InvalidAuth(
            "malformed device signing keys".into(),
        ));
    }
    let material = relay_auth_material(relay_host, nonce)?;
    let signing_key = SigningKey::from_bytes(
        keypair
            .secret_signing_key
            .as_slice()
            .try_into()
            .map_err(|_| InternetError::InvalidAuth("bad Ed25519 key".into()))?,
    );
    let ed25519_signature = signing_key.sign(&material).to_bytes().to_vec();
    let mldsa_signature = ml_dsa_sign(&keypair.secret_signing_key_pq, &material)
        .map_err(|_| InternetError::InvalidAuth("ML-DSA sign failed".into()))?;
    Ok(RelayAuthProof {
        ed25519_signature,
        mldsa_signature,
    })
}

/// Проверка proof сервером/тестом по публичным ключам заявленного устройства.
#[uniffi::export]
pub fn verify_relay_auth(
    relay_host: &str,
    nonce: &[u8],
    ed25519_pk: &[u8],
    mldsa_pk: &[u8],
    proof: &RelayAuthProof,
) -> bool {
    let Ok(material) = relay_auth_material(relay_host, nonce) else {
        return false;
    };
    let Ok(vk) = ed25519_dalek::VerifyingKey::try_from(ed25519_pk) else {
        return false;
    };
    let Ok(signature) = ed25519_dalek::Signature::try_from(proof.ed25519_signature.as_slice())
    else {
        return false;
    };
    if vk.verify_strict(&material, &signature).is_err() {
        return false;
    }
    ml_dsa_verify(mldsa_pk, &material, &proof.mldsa_signature).unwrap_or(false)
}

const DIAGNOSTICS_UPLOAD_DOMAIN: &[u8] = b"roy-diagnostics-upload-v1\0";
const MAX_DIAGNOSTICS_LOG_BYTES: usize = 65_536;

fn diagnostics_upload_material(
    log: &str,
    device_id: &str,
    timestamp: u64,
    nonce: &[u8],
) -> Result<Vec<u8>, InternetError> {
    if log.is_empty() || log.len() > MAX_DIAGNOSTICS_LOG_BYTES {
        return Err(InternetError::InvalidAuth(
            "diagnostics log size out of bounds".into(),
        ));
    }
    if device_id.len() != 64
        || !device_id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(InternetError::InvalidAuth(
            "device_id must be lowercase hex X25519".into(),
        ));
    }
    if nonce.len() != 16 {
        return Err(InternetError::InvalidAuth(
            "diagnostics upload nonce must be 16 bytes".into(),
        ));
    }
    let digest = Sha256::digest(log.as_bytes());
    let mut material = Vec::with_capacity(DIAGNOSTICS_UPLOAD_DOMAIN.len() + 8 + 32 + 64 + 16);
    material.extend_from_slice(DIAGNOSTICS_UPLOAD_DOMAIN);
    material.extend_from_slice(&timestamp.to_le_bytes());
    material.extend_from_slice(&digest);
    material.extend_from_slice(device_id.as_bytes());
    material.extend_from_slice(nonce);
    Ok(material)
}

/// Подписывает bounded diagnostics log для HTTPS upload на relay hosting.
/// Подпись покрывает timestamp, SHA-256 лога, device_id и nonce; сервер
/// проверяет свежесть timestamp и не принимает повтор nonce.
#[uniffi::export]
pub fn sign_diagnostics_upload(
    keypair: &IdentityKeyPair,
    device_id: &str,
    timestamp: u64,
    nonce: &[u8],
    log: &str,
) -> Result<RelayAuthProof, InternetError> {
    if keypair.secret_signing_key.len() != 32 || keypair.secret_signing_key_pq.len() != 32 {
        return Err(InternetError::InvalidAuth(
            "malformed device signing keys".into(),
        ));
    }
    let material = diagnostics_upload_material(log, device_id, timestamp, nonce)?;
    let signing_key = SigningKey::from_bytes(
        keypair
            .secret_signing_key
            .as_slice()
            .try_into()
            .map_err(|_| InternetError::InvalidAuth("bad Ed25519 key".into()))?,
    );
    let ed25519_signature = signing_key.sign(&material).to_bytes().to_vec();
    let mldsa_signature = ml_dsa_sign(&keypair.secret_signing_key_pq, &material)
        .map_err(|_| InternetError::InvalidAuth("ML-DSA sign failed".into()))?;
    Ok(RelayAuthProof {
        ed25519_signature,
        mldsa_signature,
    })
}

/// Проверка подписи diagnostics upload сервером.
#[uniffi::export]
pub fn verify_diagnostics_upload(
    log: &str,
    device_id: &str,
    ed25519_pk: &[u8],
    mldsa_pk: &[u8],
    timestamp: u64,
    nonce: &[u8],
    proof: &RelayAuthProof,
) -> bool {
    let Ok(material) = diagnostics_upload_material(log, device_id, timestamp, nonce) else {
        return false;
    };
    let Ok(vk) = ed25519_dalek::VerifyingKey::try_from(ed25519_pk) else {
        return false;
    };
    let Ok(signature) = ed25519_dalek::Signature::try_from(proof.ed25519_signature.as_slice())
    else {
        return false;
    };
    if vk.verify_strict(&material, &signature).is_err() {
        return false;
    }
    ml_dsa_verify(mldsa_pk, &material, &proof.mldsa_signature).unwrap_or(false)
}

/// Непрозрачный идентификатор topic для публичного релея: SHA-256 от
/// group_id с доменным разделением, 128 бит в URL-safe base64. Релей не видит
/// исходный group_id, но все участники группы выводят одинаковый topic.
#[uniffi::export]
pub fn relay_topic_id(group_id: &str) -> Result<String, InternetError> {
    if group_id.is_empty() || group_id.len() > 256 {
        return Err(InternetError::InvalidAuth(
            "group_id length must be 1..=256 bytes".into(),
        ));
    }
    let mut hasher = Sha256::new();
    hasher.update(b"roy-relay-topic-v1\0");
    hasher.update(group_id.as_bytes());
    let digest = hasher.finalize();
    Ok(URL_SAFE_NO_PAD.encode(&digest[..16]))
}

/// Непротиворечивый device_id для relay-auth: lowercase hex X25519 public key
/// (тот же адрес устройства, что DM-адрес spec §7). Сервер сверяет его с
/// переданным x25519_public и не принимает заявленный чужой device_id.
#[uniffi::export]
pub fn relay_device_id(x25519_public: &[u8]) -> Result<String, InternetError> {
    if x25519_public.len() != 32 {
        return Err(InternetError::InvalidAuth(
            "X25519 public key must be 32 bytes".into(),
        ));
    }
    Ok(x25519_public
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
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
            assert!(parse_wss_endpoint(url).is_err(), "must reject {url:?}");
        }
    }

    #[test]
    fn relay_list_validates_all_and_deduplicates() {
        let list = parse_wss_relay_list(&[
            "wss://relay.example.org/roy".into(),
            "wss://RELAY.example.org:443/roy".into(),
            "wss://relay2.example.org:9443/roy/v1".into(),
        ])
        .expect("list");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].host, "relay.example.org");
        assert_eq!(list[1].port, 9443);
        assert!(parse_wss_relay_list(&[]).is_err());
        assert!(parse_wss_relay_list(&[
            "wss://relay.example.org/roy".into(),
            "ws://evil.example.org/roy".into(),
        ])
        .is_err());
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

    #[test]
    fn wss_send_jitter_covers_50_to_500_ms() {
        assert_eq!(wss_send_jitter_ms(0), 50);
        assert_eq!(wss_send_jitter_ms(450), 500);
        assert_eq!(wss_send_jitter_ms(451), 50);
        for sample in [1, 17, 200, 449, 10_000] {
            let delay = wss_send_jitter_ms(sample);
            assert!((50..=500).contains(&delay));
        }
    }

    #[test]
    fn wss_keepalive_interval_is_randomized_20_to_45_seconds() {
        assert_eq!(wss_keepalive_interval_ms(0), 20_000);
        assert_eq!(wss_keepalive_interval_ms(25_000), 45_000);
        assert_eq!(wss_keepalive_interval_ms(25_001), 20_000);
        for sample in [1, 13_337, 24_999, 77_777] {
            let interval = wss_keepalive_interval_ms(sample);
            assert!((20_000..=45_000).contains(&interval));
        }
    }

    #[test]
    fn relay_auth_proof_binds_host_nonce_and_device_keys() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let other = crate::identity::generate_identity_keypair().expect("other");
        let nonce = [7_u8; 32];
        let proof = sign_relay_auth(&kp, "relay.aikeybot.ru", &nonce).expect("proof");
        assert!(verify_relay_auth(
            "relay.aikeybot.ru",
            &nonce,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            &proof
        ));
        assert!(!verify_relay_auth(
            "evil.example.org",
            &nonce,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            &proof
        ));
        let mut changed_nonce = nonce;
        changed_nonce[0] ^= 1;
        assert!(!verify_relay_auth(
            "relay.aikeybot.ru",
            &changed_nonce,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            &proof
        ));
        assert!(!verify_relay_auth(
            "relay.aikeybot.ru",
            &nonce,
            &other.public_signing_key,
            &other.public_signing_key_pq,
            &proof
        ));
        let mut bad_proof = proof;
        bad_proof.ed25519_signature[0] ^= 1;
        assert!(!verify_relay_auth(
            "relay.aikeybot.ru",
            &nonce,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            &bad_proof
        ));
    }

    #[test]
    fn relay_topic_is_stable_opaque_and_group_bound() {
        let a = relay_topic_id("group-secret-alpha").expect("a");
        let b = relay_topic_id("group-secret-alpha").expect("b");
        let c = relay_topic_id("group-secret-beta").expect("c");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 22); // 16 байт в base64url без padding.
        assert!(!a.contains("group-secret"));
    }

    #[test]
    fn relay_device_id_is_x25519_hex() {
        let public = [0xAB_u8; 32];
        assert_eq!(relay_device_id(&public).expect("id"), "ab".repeat(32));
        assert!(relay_device_id(&[0_u8; 31]).is_err());
    }

    #[test]
    fn diagnostics_upload_proof_binds_log_timestamp_device_and_nonce() {
        let kp = crate::identity::generate_identity_keypair().expect("keypair");
        let device_id = relay_device_id(&kp.public_key).expect("id");
        let nonce = [9_u8; 16];
        let log = "12:00:00 I/RoyApp: UI initialized\n12:00:01 I/RoyWss: auth sent";
        let proof =
            sign_diagnostics_upload(&kp, &device_id, 1_700_000_000, &nonce, log).expect("proof");
        assert!(verify_diagnostics_upload(
            log,
            &device_id,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            1_700_000_000,
            &nonce,
            &proof
        ));
        assert!(!verify_diagnostics_upload(
            "tampered",
            &device_id,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            1_700_000_000,
            &nonce,
            &proof
        ));
        assert!(!verify_diagnostics_upload(
            log,
            &device_id,
            &kp.public_signing_key,
            &kp.public_signing_key_pq,
            1_700_000_001,
            &nonce,
            &proof
        ));
        assert!(sign_diagnostics_upload(&kp, &device_id, 1, &nonce, &"x".repeat(65_537)).is_err());
    }
}
