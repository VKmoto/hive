//! Roy relay: аутентифицированный WebSocket-сервис для шифрованных блобов.
//!
//! TLS завершается на доверенном reverse proxy (Nginx) с публичным CA.
//! Этот процесс слушает только loopback и не умеет принимать открытый
//! интернет-трафик. Он не расшифровывает Roy-сообщения: видит только
//! непрозрачные topic и непрозрачные payload'ы.

use std::collections::{HashMap, HashSet, VecDeque};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use roy_core::{
    pad_internet_frame, relay_device_id, unpad_internet_frame, verify_relay_auth, RelayAuthProof,
};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

mod mailbox;
use mailbox::Mailbox;

const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_TOPICS_PER_CONNECTION: usize = 256;
const COMMAND_BURST: f64 = 100.0;
const COMMANDS_PER_SECOND: f64 = 50.0;
const DECOY_HTML: &str =
    "<!doctype html><html><head><meta charset=utf-8><meta name=viewport content=\"width=device-width,initial-scale=1\">\
     <link rel=icon href=/favicon.svg type=image/svg+xml>\
     <title>Service status</title><style>body{font:16px system-ui,sans-serif;max-width:38rem;margin:3rem auto;padding:0 1rem;color:#243040}\
     main{border:1px solid #d8dee9;border-radius:12px;padding:1.4rem 1.8rem}li{color:#1d6b40}</style></head>\
     <body><main><h1>Service status</h1><p>The service is available and accepting HTTPS connections.</p>\
     <ul><li>Operational</li></ul></main></body></html>";
const FAVICON_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 32 32\">\
     <rect width=\"32\" height=\"32\" rx=\"7\" fill=\"#1d6b40\"/>\
     <path d=\"M8 15h4l3-7 3 16 3-9h3\" fill=\"none\" stroke=\"white\" stroke-width=\"2\"/>\
     </svg>";
const NOT_FOUND_HTML: &str =
    "<!doctype html><html><head><title>404 Not Found</title></head><body><h1>404 Not Found</h1></body></html>";

const UPLOAD_TTL_SECONDS: u64 = 7 * 24 * 60 * 60;
const UPLOAD_WINDOW_SECONDS: u64 = 60 * 60;
const MAX_UPLOADS_PER_HOUR: usize = 60;
const MAX_UPLOADS_PER_DEVICE_HOUR: usize = 10;
const MAX_TIMESTAMP_SKEW_SECONDS: u64 = 300;
const MAX_HTTP_REQUEST_BYTES: usize = 100 * 1024;

#[cfg(test)]
fn plain_http_response() -> Vec<u8> {
    http_static("200 OK", "text/html; charset=utf-8", DECOY_HTML, false)
}

fn http_static(status: &str, content_type: &str, body: &str, head_only: bool) -> Vec<u8> {
    let payload = if head_only { "" } else { body };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\n\
         Content-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n{}",
        body.len(),
        payload
    )
    .into_bytes()
}

fn plain_http_response_for(request_prefix: &[u8]) -> Vec<u8> {
    let head = String::from_utf8_lossy(request_prefix);
    let parts: Vec<&str> = head
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect();
    let method = parts.first().copied().unwrap_or_default();
    let target = parts
        .get(1)
        .copied()
        .unwrap_or_default()
        .split('?')
        .next()
        .unwrap_or_default();
    let head_only = method == "HEAD";
    if method != "GET" && !head_only {
        return http_static(
            "405 Method Not Allowed",
            "text/html; charset=utf-8",
            NOT_FOUND_HTML,
            false,
        );
    }
    match target {
        "/" | "/index.html" => {
            http_static("200 OK", "text/html; charset=utf-8", DECOY_HTML, head_only)
        }
        "/robots.txt" => http_static(
            "200 OK",
            "text/plain; charset=utf-8",
            "User-agent: *\nDisallow: /\n",
            head_only,
        ),
        "/favicon.svg" => http_static("200 OK", "image/svg+xml", FAVICON_SVG, head_only),
        _ => http_static(
            "404 Not Found",
            "text/html; charset=utf-8",
            NOT_FOUND_HTML,
            head_only,
        ),
    }
}

fn is_websocket_upgrade(prefix: &[u8]) -> bool {
    let head = String::from_utf8_lossy(prefix).to_ascii_lowercase();
    head.starts_with("get ") && head.contains("upgrade: websocket")
}

/// Простой token bucket на одно WebSocket-соединение. Не даёт одному
/// аутентифицированному клиенту монополизировать CPU relay пачкой команд.
struct CommandBudget {
    tokens: f64,
    last_refill: Instant,
}

impl CommandBudget {
    fn new(now: Instant) -> Self {
        Self {
            tokens: COMMAND_BURST,
            last_refill: now,
        }
    }

    fn take(&mut self, now: Instant) -> bool {
        let elapsed = now
            .saturating_duration_since(self.last_refill)
            .as_secs_f64();
        self.tokens = (self.tokens + elapsed * COMMANDS_PER_SECOND).min(COMMAND_BURST);
        self.last_refill = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
struct Hub {
    clients: HashMap<u64, Client>,
    mailbox: Option<Arc<Mailbox>>,
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

struct Client {
    outbound: mpsc::UnboundedSender<Vec<u8>>,
    topics: HashSet<String>,
}

impl Hub {
    fn add_client(&mut self, id: u64, outbound: mpsc::UnboundedSender<Vec<u8>>) {
        self.clients.insert(
            id,
            Client {
                outbound,
                topics: HashSet::new(),
            },
        );
    }

    fn subscribe(&mut self, id: u64, topic: &str) -> Result<bool, String> {
        let client = self
            .clients
            .get_mut(&id)
            .ok_or_else(|| "unknown connection".to_string())?;
        if !client.topics.contains(topic) && client.topics.len() >= MAX_TOPICS_PER_CONNECTION {
            return Err("too many subscriptions".to_string());
        }
        Ok(client.topics.insert(topic.to_string()))
    }

    fn unsubscribe(&mut self, id: u64, topic: &str) -> bool {
        self.clients
            .get_mut(&id)
            .is_some_and(|client| client.topics.remove(topic))
    }

    fn remove(&mut self, id: u64) {
        self.clients.remove(&id);
    }

    /// Рассылает уже padded-кадр подписчикам topic, исключая отправителя.
    fn publish(&self, from: u64, topic: &str, frame: Vec<u8>) -> usize {
        let mut delivered = 0;
        for (id, client) in &self.clients {
            if *id != from
                && client.topics.contains(topic)
                && client.outbound.send(frame.clone()).is_ok()
            {
                delivered += 1;
            }
        }
        delivered
    }
}

#[derive(Deserialize)]
struct ProofDto {
    ed25519_signature: String,
    mldsa_signature: String,
}

#[derive(Deserialize)]
struct AuthRequest {
    #[serde(rename = "type")]
    kind: String,
    device_id: String,
    x25519_public: String,
    ed25519_public: String,
    mldsa_public: String,
    proof: ProofDto,
}

#[derive(Serialize)]
struct Challenge<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    nonce: &'a str,
}

#[derive(Serialize)]
struct AuthOk {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Deserialize)]
struct Command {
    #[serde(rename = "type")]
    kind: String,
    topic: Option<String>,
    payload: Option<String>,
    nonce: Option<String>,
}

#[derive(Serialize)]
struct ForwardedMessage<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    topic: &'a str,
    payload: &'a str,
}

#[derive(Deserialize)]
struct DiagnosticsUploadRequest {
    version: u8,
    device_id: String,
    x25519_public: String,
    ed25519_public: String,
    mldsa_public: String,
    timestamp: u64,
    nonce: String,
    log: String,
    proof: ProofDto,
}

#[derive(Default)]
struct UploadState {
    seen_nonces: HashMap<String, u64>,
    global_uploads: VecDeque<u64>,
    device_uploads: HashMap<String, VecDeque<u64>>,
}

impl UploadState {
    fn allow(
        &mut self,
        device_id: &str,
        nonce: &str,
        timestamp: u64,
        now: u64,
    ) -> Result<(), &'static str> {
        if timestamp.abs_diff(now) > MAX_TIMESTAMP_SKEW_SECONDS {
            return Err("stale upload timestamp");
        }
        self.seen_nonces.retain(|_, expiry| *expiry >= now);
        if self.seen_nonces.contains_key(nonce) {
            return Err("upload nonce already used");
        }
        let cutoff = now.saturating_sub(UPLOAD_WINDOW_SECONDS);
        while self
            .global_uploads
            .front()
            .is_some_and(|value| *value <= cutoff)
        {
            self.global_uploads.pop_front();
        }
        let device_queue = self
            .device_uploads
            .entry(device_id.to_string())
            .or_default();
        while device_queue.front().is_some_and(|value| *value <= cutoff) {
            device_queue.pop_front();
        }
        if self.global_uploads.len() >= MAX_UPLOADS_PER_HOUR {
            return Err("global upload rate limit");
        }
        if device_queue.len() >= MAX_UPLOADS_PER_DEVICE_HOUR {
            return Err("device upload rate limit");
        }
        self.seen_nonces
            .insert(nonce.to_string(), now.saturating_add(600));
        self.global_uploads.push_back(now);
        device_queue.push_back(now);
        Ok(())
    }
}

#[derive(Serialize)]
struct CommandAck<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    topic: Option<&'a str>,
    delivered: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mailbox: Option<bool>,
}

fn b64decode(value: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(value.as_bytes())
        .map_err(|_| "invalid base64".to_string())
}

fn validate_topic(topic: &str) -> Result<(), String> {
    let decoded = URL_SAFE_NO_PAD
        .decode(topic.as_bytes())
        .map_err(|_| "invalid topic encoding".to_string())?;
    if decoded.len() != 16 || topic.len() != 22 {
        return Err("topic must be a 128-bit relay topic".to_string());
    }
    Ok(())
}

fn verify_auth(request: &AuthRequest, host: &str, nonce: &[u8]) -> Result<(), String> {
    if request.kind != "auth" {
        return Err("auth message expected".to_string());
    }
    let x25519 = b64decode(&request.x25519_public)?;
    let ed25519 = b64decode(&request.ed25519_public)?;
    let mldsa = b64decode(&request.mldsa_public)?;
    if relay_device_id(&x25519).map_err(|_| "bad X25519 key".to_string())? != request.device_id {
        return Err("device_id does not match X25519 key".to_string());
    }
    if ed25519.len() != 32 {
        return Err("bad Ed25519 public key".to_string());
    }
    let proof = RelayAuthProof {
        ed25519_signature: b64decode(&request.proof.ed25519_signature)?,
        mldsa_signature: b64decode(&request.proof.mldsa_signature)?,
    };
    if !verify_relay_auth(host, nonce, &ed25519, &mldsa, &proof) {
        return Err("challenge signature verification failed".to_string());
    }
    Ok(())
}

fn ack(
    kind: &str,
    topic: Option<&str>,
    delivered: Option<usize>,
    mailbox: Option<bool>,
) -> Result<Vec<u8>, String> {
    let json = serde_json::to_vec(&CommandAck {
        kind,
        topic,
        delivered,
        mailbox,
    })
    .map_err(|_| "ack serialization failed".to_string())?;
    pad_internet_frame(&json).map_err(|_| "ack padding failed".to_string())
}

fn error_frame(message: &str) -> Option<Vec<u8>> {
    let json = serde_json::to_vec(&serde_json::json!({
        "type": "error",
        "message": message,
    }))
    .ok()?;
    pad_internet_frame(&json).ok()
}

fn handle_command(
    bytes: &[u8],
    connection_id: u64,
    hub: &Arc<Mutex<Hub>>,
) -> Result<Vec<Vec<u8>>, String> {
    let plain = unpad_internet_frame(bytes).map_err(|_| "invalid padded frame".to_string())?;
    let command: Command =
        serde_json::from_slice(&plain).map_err(|_| "invalid command JSON".to_string())?;
    match command.kind.as_str() {
        "subscribe" => {
            let topic = command.topic.ok_or_else(|| "topic missing".to_string())?;
            validate_topic(&topic)?;
            let newly_subscribed = hub
                .lock()
                .map_err(|_| "hub poisoned".to_string())?
                .subscribe(connection_id, &topic)?;
            let mut frames = vec![ack("subscribed", Some(&topic), None, None)?];
            if newly_subscribed {
                let mailbox = hub
                    .lock()
                    .map_err(|_| "hub poisoned".to_string())?
                    .mailbox
                    .clone();
                if let Some(mailbox) = mailbox {
                    for raw in mailbox.fetch(&topic, now_millis())? {
                        let payload = STANDARD.encode(raw);
                        let forwarded = serde_json::to_vec(&ForwardedMessage {
                            kind: "message",
                            topic: &topic,
                            payload: &payload,
                        })
                        .map_err(|_| "forward serialization failed".to_string())?;
                        frames.push(
                            pad_internet_frame(&forwarded)
                                .map_err(|_| "forward padding failed".to_string())?,
                        );
                    }
                }
            }
            Ok(frames)
        }
        "unsubscribe" => {
            let topic = command.topic.ok_or_else(|| "topic missing".to_string())?;
            validate_topic(&topic)?;
            hub.lock()
                .map_err(|_| "hub poisoned".to_string())?
                .unsubscribe(connection_id, &topic);
            Ok(vec![ack("unsubscribed", Some(&topic), None, None)?])
        }
        "publish" => {
            let topic = command.topic.ok_or_else(|| "topic missing".to_string())?;
            validate_topic(&topic)?;
            let payload = command
                .payload
                .ok_or_else(|| "payload missing".to_string())?;
            let raw = b64decode(&payload)?;
            if raw.is_empty() || raw.len() > 196_608 {
                return Err("relay payload size out of bounds".to_string());
            }
            let mailbox = hub
                .lock()
                .map_err(|_| "hub poisoned".to_string())?
                .mailbox
                .clone();
            let mailbox_stored = if let Some(mailbox) = mailbox {
                mailbox.put(&topic, &raw, now_millis())?;
                true
            } else {
                false
            };
            let forwarded = serde_json::to_vec(&ForwardedMessage {
                kind: "message",
                topic: &topic,
                payload: &payload,
            })
            .map_err(|_| "forward serialization failed".to_string())?;
            let frame =
                pad_internet_frame(&forwarded).map_err(|_| "forward padding failed".to_string())?;
            let delivered = hub.lock().map_err(|_| "hub poisoned".to_string())?.publish(
                connection_id,
                &topic,
                frame,
            );
            Ok(vec![ack(
                "published",
                Some(&topic),
                Some(delivered),
                Some(mailbox_stored),
            )?])
        }
        "ping" => {
            let nonce = command.nonce.ok_or_else(|| "nonce missing".to_string())?;
            let decoded = STANDARD
                .decode(nonce.as_bytes())
                .map_err(|_| "invalid ping nonce".to_string())?;
            if decoded.len() != 16 {
                return Err("ping nonce must be 16 bytes".to_string());
            }
            let pong = serde_json::to_vec(&serde_json::json!({
                "type": "pong",
                "nonce": nonce,
            }))
            .map_err(|_| "pong serialization failed".to_string())?;
            Ok(vec![
                pad_internet_frame(&pong).map_err(|_| "pong padding failed".to_string())?
            ])
        }
        _ => Err("unknown command".to_string()),
    }
}

fn http_response(status: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

async fn read_http_request(stream: &mut TcpStream) -> Result<(String, Vec<u8>), String> {
    let mut buffer = Vec::with_capacity(8192);
    let mut chunk = [0_u8; 4096];
    loop {
        let read = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut chunk))
            .await
            .map_err(|_| "request timeout".to_string())?
            .map_err(|_| "request read failed".to_string())?;
        if read == 0 {
            return Err("incomplete request".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_HTTP_REQUEST_BYTES {
            return Err("request too large".to_string());
        }
        let Some(header_end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&buffer[..header_end]).to_ascii_lowercase();
        let content_length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .ok_or_else(|| "content-length required".to_string())?;
        let body_start = header_end + 4;
        let total = body_start
            .checked_add(content_length)
            .ok_or_else(|| "content-length overflow".to_string())?;
        if total > MAX_HTTP_REQUEST_BYTES {
            return Err("request too large".to_string());
        }
        if buffer.len() >= total {
            return Ok((head, buffer[body_start..total].to_vec()));
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn cleanup_uploads(directory: &Path, now: std::time::SystemTime) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("log") {
            continue;
        }
        let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
            continue;
        };
        let expired = now
            .duration_since(modified)
            .map(|age| age.as_secs() > UPLOAD_TTL_SECONDS)
            .unwrap_or(false);
        if expired {
            let _ = fs::remove_file(path);
        }
    }
}

async fn handle_diagnostics_upload(
    mut stream: TcpStream,
    uploads: Arc<Mutex<UploadState>>,
    upload_dir: Arc<PathBuf>,
) {
    let (head, body) = match read_http_request(&mut stream).await {
        Ok(value) => value,
        Err(reason) => {
            let response = http_response(
                "400 Bad Request",
                &serde_json::json!({"ok": false, "error": reason}).to_string(),
            );
            let _ = stream.write_all(&response).await;
            return;
        }
    };
    let https_proxy = head
        .lines()
        .any(|line| line.trim() == "x-forwarded-proto: https");
    if !head.starts_with("post /api/diagnostics ") || !https_proxy {
        let response = http_response(
            "403 Forbidden",
            &serde_json::json!({"ok": false, "error": "https proxy required"}).to_string(),
        );
        let _ = stream.write_all(&response).await;
        return;
    }
    let respond = |status: &str, body: String| http_response(status, &body);
    let request: DiagnosticsUploadRequest = match serde_json::from_slice(&body) {
        Ok(value) => value,
        Err(_) => {
            let _ = stream
                .write_all(&respond(
                    "400 Bad Request",
                    serde_json::json!({"ok": false, "error": "invalid json"}).to_string(),
                ))
                .await;
            return;
        }
    };
    if request.version != 1 || request.log.len() > 65_536 {
        let _ = stream
            .write_all(&respond(
                "400 Bad Request",
                serde_json::json!({"ok": false, "error": "unsupported upload"}).to_string(),
            ))
            .await;
        return;
    }
    let decode_field = |value: &str| {
        STANDARD
            .decode(value.as_bytes())
            .map_err(|_| "invalid base64".to_string())
    };
    let verified = (|| -> Result<(), String> {
        let x25519 = decode_field(&request.x25519_public)?;
        let ed25519 = decode_field(&request.ed25519_public)?;
        let mldsa = decode_field(&request.mldsa_public)?;
        let nonce_bytes = decode_field(&request.nonce)?;
        let device_id = relay_device_id(&x25519).map_err(|_| "bad X25519 key".to_string())?;
        if device_id != request.device_id {
            return Err("device_id mismatch".to_string());
        }
        let proof = RelayAuthProof {
            ed25519_signature: decode_field(&request.proof.ed25519_signature)?,
            mldsa_signature: decode_field(&request.proof.mldsa_signature)?,
        };
        let valid = roy_core::verify_diagnostics_upload(
            &request.log,
            &request.device_id,
            &ed25519,
            &mldsa,
            request.timestamp,
            &nonce_bytes,
            &proof,
        );
        if !valid {
            return Err("invalid diagnostics signature".to_string());
        }
        Ok(())
    })();
    if let Err(reason) = verified {
        let _ = stream
            .write_all(&respond(
                "401 Unauthorized",
                serde_json::json!({"ok": false, "error": reason}).to_string(),
            ))
            .await;
        return;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    match uploads
        .lock()
        .map_err(|_| "upload state poisoned".to_string())
        .and_then(|mut state| {
            state
                .allow(&request.device_id, &request.nonce, request.timestamp, now)
                .map_err(str::to_string)
        }) {
        Ok(()) => {}
        Err(reason) => {
            let status = if reason.contains("rate") {
                "429 Too Many Requests"
            } else {
                "400 Bad Request"
            };
            let _ = stream
                .write_all(&respond(
                    status,
                    serde_json::json!({"ok": false, "error": reason}).to_string(),
                ))
                .await;
            return;
        }
    }
    let mut random_id = [0_u8; 16];
    if getrandom::fill(&mut random_id).is_err() {
        return;
    }
    let upload_id = hex(&random_id);
    let path = upload_dir.join(format!("log-{now}-{upload_id}.log"));
    let stored = OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(request.log.as_bytes()));
    if stored.is_err() {
        let _ = stream
            .write_all(&respond(
                "500 Internal Server Error",
                r#"{"ok":false,"error":"storage failed"}"#.to_string(),
            ))
            .await;
        return;
    }
    cleanup_uploads(&upload_dir, std::time::SystemTime::now());
    let _ = stream
        .write_all(&respond(
            "200 OK",
            serde_json::json!({"ok": true, "id": upload_id}).to_string(),
        ))
        .await;
}

async fn handle_connection(
    stream: TcpStream,
    peer: SocketAddr,
    host: Arc<String>,
    hub: Arc<Mutex<Hub>>,
    next_id: Arc<AtomicU64>,
    uploads: Arc<Mutex<UploadState>>,
    upload_dir: Arc<PathBuf>,
) {
    // Маскировка от активного сканирования (§14.5): обычный HTTP-запрос без
    // WebSocket upgrade получает нейтральную страницу, а не ошибку relay.
    let mut prefix = [0_u8; 2048];
    let prefix_len = tokio::time::timeout(Duration::from_secs(3), stream.peek(&mut prefix))
        .await
        .ok()
        .and_then(|result| result.ok())
        .unwrap_or(0);
    if !is_websocket_upgrade(&prefix[..prefix_len]) {
        if prefix[..prefix_len].starts_with(b"POST /api/diagnostics ") {
            handle_diagnostics_upload(stream, uploads, upload_dir).await;
            return;
        }
        let mut stream = stream;
        let _ = stream
            .write_all(&plain_http_response_for(&prefix[..prefix_len]))
            .await;
        let _ = stream.shutdown().await;
        return;
    }
    let Ok(ws) = tokio_tungstenite::accept_async(stream).await else {
        eprintln!("relay: websocket handshake failed from {peer}");
        return;
    };
    let (mut write, mut read) = ws.split();
    let mut nonce = [0_u8; 32];
    if getrandom::fill(&mut nonce).is_err() {
        return;
    }
    let nonce_b64 = STANDARD.encode(nonce);
    let challenge = serde_json::to_string(&Challenge {
        kind: "challenge",
        nonce: &nonce_b64,
    })
    .unwrap_or_default();
    if write.send(Message::Text(challenge.into())).await.is_err() {
        return;
    }

    let first = timeout(AUTH_TIMEOUT, read.next()).await;
    let auth_text = match first {
        Ok(Some(Ok(Message::Text(text)))) => text.as_str().to_string(),
        _ => {
            let _ = write
                .send(Message::Text(
                    serde_json::json!({"type":"error","message":"authentication timeout"})
                        .to_string()
                        .into(),
                ))
                .await;
            return;
        }
    };
    let auth: AuthRequest = match serde_json::from_str(&auth_text) {
        Ok(value) => value,
        Err(_) => return,
    };
    if let Err(reason) = verify_auth(&auth, &host, &nonce) {
        eprintln!("relay: auth rejected for {peer}: {reason}");
        let error = serde_json::json!({"type":"error","message":reason}).to_string();
        let _ = write.send(Message::Text(error.into())).await;
        return;
    }
    if write
        .send(Message::Text(
            serde_json::to_string(&AuthOk { kind: "auth_ok" })
                .unwrap_or_default()
                .into(),
        ))
        .await
        .is_err()
    {
        return;
    }

    let connection_id = next_id.fetch_add(1, Ordering::Relaxed);
    let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let mut command_budget = CommandBudget::new(Instant::now());
    if let Ok(mut guard) = hub.lock() {
        guard.add_client(connection_id, outbound_tx);
    } else {
        return;
    }

    loop {
        tokio::select! {
            incoming = read.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        if !command_budget.take(Instant::now()) {
                            if let Some(frame) = error_frame("command rate limit exceeded") {
                                let _ = write.send(Message::Binary(frame.into())).await;
                            }
                            break;
                        }
                        match handle_command(&bytes, connection_id, &hub) {
                            Ok(frames) => {
                                let mut write_failed = false;
                                for frame in frames {
                                    if write.send(Message::Binary(frame.into())).await.is_err() {
                                        write_failed = true;
                                        break;
                                    }
                                }
                                if write_failed {
                                    break;
                                }
                            }
                            Err(reason) => {
                                if let Some(frame) = error_frame(&reason) {
                                    let _ = write.send(Message::Binary(frame.into())).await;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            outbound = outbound_rx.recv() => {
                match outbound {
                    Some(frame) => {
                        if write.send(Message::Binary(frame.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
        }
    }
    if let Ok(mut guard) = hub.lock() {
        guard.remove(connection_id);
    }
}

fn listen_address(value: &str, behind_reverse_proxy: bool) -> Result<SocketAddr, String> {
    let parsed: SocketAddr = value
        .parse()
        .map_err(|_| "listen must be an IP:port socket address".to_string())?;
    let container_internal = behind_reverse_proxy && parsed.ip().is_unspecified();
    if !parsed.ip().is_loopback() && !container_internal {
        return Err(
            "plain WebSocket relay requires loopback or --behind-reverse-proxy with 0.0.0.0/:: inside private container network".into(),
        );
    }
    Ok(parsed)
}

fn parse_args() -> Result<(String, SocketAddr, PathBuf, PathBuf), String> {
    let mut args = env::args().skip(1);
    let mut host: Option<String> = None;
    let mut listen = "127.0.0.1:8787".to_string();
    let mut behind_reverse_proxy = false;
    let mut upload_dir = PathBuf::from("/data/diagnostics");
    let mut mailbox_dir = PathBuf::from("/data/mailbox");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => host = args.next(),
            "--listen" => {
                listen = args
                    .next()
                    .ok_or_else(|| "--listen requires IP:port".to_string())?
            }
            "--behind-reverse-proxy" => behind_reverse_proxy = true,
            "--upload-dir" => {
                upload_dir = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--upload-dir requires a path".to_string())?,
                )
            }
            "--mailbox-dir" => {
                mailbox_dir = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--mailbox-dir requires a path".to_string())?,
                )
            }
            _ => return Err(format!("unknown argument: {arg}")),
        }
    }
    let host = host.ok_or_else(|| "--host <public-relay-hostname> is required".to_string())?;
    let listen = listen_address(&listen, behind_reverse_proxy)?;
    Ok((host, listen, upload_dir, mailbox_dir))
}

#[tokio::main]
async fn main() {
    let (host, listen, upload_dir, mailbox_dir) = match parse_args() {
        Ok(value) => value,
        Err(reason) => {
            eprintln!("roy-relay: {reason}");
            std::process::exit(2);
        }
    };
    if let Err(error) = fs::create_dir_all(&upload_dir) {
        eprintln!("roy-relay: upload dir {upload_dir:?} not ready: {error}");
    }
    let listener = match TcpListener::bind(listen).await {
        Ok(value) => value,
        Err(error) => {
            eprintln!("roy-relay: bind {listen} failed: {error}");
            std::process::exit(1);
        }
    };
    println!("roy-relay listening on {listen} for public host {host}");
    let host = Arc::new(host);
    let mailbox = match Mailbox::open(mailbox_dir.clone()) {
        Ok(mailbox) => Some(Arc::new(mailbox)),
        Err(error) => {
            eprintln!("roy-relay: mailbox dir {mailbox_dir:?} not ready: {error}");
            None
        }
    };
    let hub = Arc::new(Mutex::new(Hub {
        mailbox: mailbox.clone(),
        ..Hub::default()
    }));
    if let Some(mailbox) = mailbox {
        tokio::spawn(async move {
            let mut sweeper = tokio::time::interval(Duration::from_secs(60 * 60));
            loop {
                sweeper.tick().await;
                if let Err(error) = mailbox.prune_expired(now_millis()) {
                    eprintln!("roy-relay: mailbox sweep failed: {error}");
                }
            }
        });
    }
    let next_id = Arc::new(AtomicU64::new(1));
    let uploads = Arc::new(Mutex::new(UploadState::default()));
    let upload_dir = Arc::new(upload_dir);
    cleanup_uploads(&upload_dir, std::time::SystemTime::now());
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(value) => value,
            Err(error) => {
                eprintln!("roy-relay: accept failed: {error}");
                continue;
            }
        };
        let host = Arc::clone(&host);
        let hub = Arc::clone(&hub);
        let next_id = Arc::clone(&next_id);
        let uploads = Arc::clone(&uploads);
        let upload_dir = Arc::clone(&upload_dir);
        tokio::spawn(async move {
            handle_connection(stream, peer, host, hub, next_id, uploads, upload_dir).await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::net::TcpStream;
    use tokio_tungstenite::connect_async;
    use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

    type TestSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

    async fn next_text(socket: &mut TestSocket) -> String {
        loop {
            match socket.next().await.expect("frame").expect("ws") {
                Message::Text(text) => return text.as_str().to_string(),
                Message::Ping(_) | Message::Pong(_) => continue,
                other => panic!("unexpected frame: {other:?}"),
            }
        }
    }

    async fn next_binary(socket: &mut TestSocket) -> Vec<u8> {
        loop {
            match socket.next().await.expect("frame").expect("ws") {
                Message::Binary(bytes) => return bytes.to_vec(),
                Message::Ping(_) | Message::Pong(_) => continue,
                other => panic!("unexpected frame: {other:?}"),
            }
        }
    }

    async fn connect_authenticated(url: &str, host: &str) -> TestSocket {
        let (mut socket, _) = connect_async(url).await.expect("connect ws");
        let challenge: serde_json::Value =
            serde_json::from_str(&next_text(&mut socket).await).expect("challenge json");
        assert_eq!(challenge["type"], "challenge");
        let nonce = STANDARD
            .decode(challenge["nonce"].as_str().expect("nonce"))
            .expect("nonce base64");
        let keypair = roy_core::generate_identity_keypair().expect("identity");
        let proof = roy_core::sign_relay_auth(&keypair, host, &nonce).expect("sign");
        let auth = serde_json::json!({
            "type": "auth",
            "device_id": roy_core::relay_device_id(&keypair.public_key).expect("id"),
            "x25519_public": STANDARD.encode(&keypair.public_key),
            "ed25519_public": STANDARD.encode(&keypair.public_signing_key),
            "mldsa_public": STANDARD.encode(&keypair.public_signing_key_pq),
            "proof": {
                "ed25519_signature": STANDARD.encode(&proof.ed25519_signature),
                "mldsa_signature": STANDARD.encode(&proof.mldsa_signature),
            }
        });
        socket
            .send(Message::Text(auth.to_string().into()))
            .await
            .expect("send auth");
        let response: serde_json::Value =
            serde_json::from_str(&next_text(&mut socket).await).expect("auth response");
        assert_eq!(response["type"], "auth_ok");
        socket
    }

    #[test]
    fn topic_requires_128_bit_opaque_id() {
        let topic = roy_core::relay_topic_id("group-alpha").expect("topic");
        assert!(validate_topic(&topic).is_ok());
        assert!(validate_topic("group-alpha").is_err());
        assert!(validate_topic("short").is_err());
    }

    #[test]
    fn hub_routes_only_subscribed_topic_and_not_sender() {
        let mut hub = Hub::default();
        let (sender_a, mut rx_a) = mpsc::unbounded_channel();
        let (sender_b, mut rx_b) = mpsc::unbounded_channel();
        hub.add_client(1, sender_a);
        hub.add_client(2, sender_b);
        let topic = roy_core::relay_topic_id("group-alpha").expect("topic");
        hub.subscribe(1, &topic).expect("subscribe sender");
        hub.subscribe(2, &topic).expect("subscribe receiver");
        let delivered = hub.publish(1, &topic, vec![1, 2, 3]);
        assert_eq!(delivered, 1);
        assert!(rx_a.try_recv().is_err());
        assert_eq!(rx_b.try_recv().expect("delivered"), vec![1, 2, 3]);

        let other = roy_core::relay_topic_id("group-beta").expect("other");
        let delivered_other = hub.publish(2, &other, vec![9]);
        assert_eq!(delivered_other, 0);
        hub.unsubscribe(2, &topic);
        assert_eq!(hub.publish(1, &topic, vec![4]), 0);
        hub.remove(2);
        assert_eq!(hub.clients.len(), 1);
    }

    #[test]
    fn rollout_validation_accepts_only_loopback() {
        assert!(listen_address("127.0.0.1:8787", false).is_ok());
        assert!(listen_address("0.0.0.0:8787", false).is_err());
        assert!(listen_address("[::]:8787", false).is_err());
        assert!(listen_address("0.0.0.0:8787", true).is_ok());
        assert!(listen_address("192.168.1.2:8787", true).is_err());
    }

    #[test]
    fn command_budget_limits_burst_and_refills() {
        let start = Instant::now();
        let mut budget = CommandBudget::new(start);
        for _ in 0..COMMAND_BURST as usize {
            assert!(budget.take(start));
        }
        assert!(!budget.take(start));
        // Через 21 мс при 50 командах/с накапливается одна команда.
        assert!(budget.take(start + Duration::from_millis(21)));
        assert!(!budget.take(start + Duration::from_millis(21)));
    }

    #[test]
    fn diagnostics_upload_budget_checks_time_nonce_and_rates() {
        let mut state = UploadState::default();
        let now = 1_700_000_000;
        for index in 0..MAX_UPLOADS_PER_DEVICE_HOUR {
            assert!(state
                .allow("device-a", &format!("nonce-{index}"), now, now)
                .is_ok());
        }
        assert_eq!(
            state.allow("device-a", "nonce-extra", now, now),
            Err("device upload rate limit")
        );
        assert!(state.allow("device-b", "nonce-b", now, now).is_ok());
        assert_eq!(
            state.allow("device-c", "nonce-c", now, now + 1_000),
            Err("stale upload timestamp")
        );
        let mut replay = UploadState::default();
        assert!(replay.allow("device-a", "same", now, now).is_ok());
        assert_eq!(
            replay.allow("device-a", "same", now, now),
            Err("upload nonce already used")
        );
        // Через час окно очищается.
        assert!(state
            .allow(
                "device-a",
                "after-window",
                now + UPLOAD_WINDOW_SECONDS + 1,
                now + UPLOAD_WINDOW_SECONDS + 1
            )
            .is_ok());
    }

    #[test]
    fn plain_http_gets_neutral_web_page_and_ws_is_distinguished() {
        let response = String::from_utf8(plain_http_response()).expect("utf8");
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("text/html"));
        assert!(!response.to_ascii_lowercase().contains("roy"));
        assert!(is_websocket_upgrade(
            b"GET /roy HTTP/1.1\r\nHost: relay.test\r\nUpgrade: WebSocket\r\n"
        ));
        assert!(!is_websocket_upgrade(
            b"GET / HTTP/1.1\r\nHost: relay.test\r\n"
        ));
        let robots = String::from_utf8(plain_http_response_for(
            b"GET /robots.txt HTTP/1.1\r\nHost: relay.test\r\n",
        ))
        .expect("robots");
        assert!(robots.starts_with("HTTP/1.1 200 OK"));
        assert!(robots.contains("text/plain"));
        assert!(robots.contains("Disallow: /"));
        let favicon = String::from_utf8(plain_http_response_for(
            b"GET /favicon.svg HTTP/1.1\r\nHost: relay.test\r\n",
        ))
        .expect("favicon");
        assert!(favicon.contains("image/svg+xml"));
        let missing = String::from_utf8(plain_http_response_for(
            b"GET /not-found HTTP/1.1\r\nHost: relay.test\r\n",
        ))
        .expect("missing");
        assert!(missing.starts_with("HTTP/1.1 404 Not Found"));
        let head = String::from_utf8(plain_http_response_for(
            b"HEAD / HTTP/1.1\r\nHost: relay.test\r\n",
        ))
        .expect("head");
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert!(head.ends_with("\r\n\r\n"));
    }

    #[tokio::test]
    async fn authenticated_ws_publish_is_delivered_to_topic_subscriber() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let host = Arc::new("relay.test".to_string());
        let hub = Arc::new(Mutex::new(Hub::default()));
        let next_id = Arc::new(AtomicU64::new(1));
        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (stream, peer) = listener.accept().await.expect("accept");
                let host = Arc::clone(&host);
                let hub = Arc::clone(&hub);
                let next_id = Arc::clone(&next_id);
                let uploads = Arc::new(Mutex::new(UploadState::default()));
                tokio::spawn(handle_connection(
                    stream,
                    peer,
                    host,
                    hub,
                    next_id,
                    uploads,
                    Arc::new(std::env::temp_dir()),
                ));
            }
        });
        let url = format!("ws://{addr}/roy");
        let mut publisher = connect_authenticated(&url, "relay.test").await;
        let mut subscriber = connect_authenticated(&url, "relay.test").await;
        let topic = roy_core::relay_topic_id("group-integration").expect("topic");
        let ping_nonce = STANDARD.encode([7_u8; 16]);
        let ping = serde_json::json!({
            "type": "ping",
            "nonce": ping_nonce,
        })
        .to_string()
        .into_bytes();
        publisher
            .send(Message::Binary(
                pad_internet_frame(&ping).expect("pad ping").into(),
            ))
            .await
            .expect("send ping");
        let pong = unpad_internet_frame(&next_binary(&mut publisher).await).expect("unpad pong");
        let pong: serde_json::Value = serde_json::from_slice(&pong).expect("pong json");
        assert_eq!(pong["type"], "pong");
        assert_eq!(pong["nonce"], ping_nonce);

        let subscribe = serde_json::json!({
            "type": "subscribe",
            "topic": topic,
        })
        .to_string()
        .into_bytes();
        subscriber
            .send(Message::Binary(
                pad_internet_frame(&subscribe).expect("pad sub").into(),
            ))
            .await
            .expect("send sub");
        let ack = unpad_internet_frame(&next_binary(&mut subscriber).await).expect("unpad ack");
        let ack: serde_json::Value = serde_json::from_slice(&ack).expect("ack json");
        assert_eq!(ack["type"], "subscribed");

        let opaque_roy_message = vec![0x52, 0x4f, 0x59, 1, 2, 3, 4];
        let payload = STANDARD.encode(&opaque_roy_message);
        let publish = serde_json::json!({
            "type": "publish",
            "topic": topic,
            "payload": payload,
        })
        .to_string()
        .into_bytes();
        publisher
            .send(Message::Binary(
                pad_internet_frame(&publish).expect("pad pub").into(),
            ))
            .await
            .expect("send pub");

        let forwarded =
            unpad_internet_frame(&next_binary(&mut subscriber).await).expect("unpad forward");
        let forwarded: serde_json::Value =
            serde_json::from_slice(&forwarded).expect("forward json");
        assert_eq!(forwarded["type"], "message");
        assert_eq!(forwarded["topic"], topic);
        assert_eq!(forwarded["payload"], payload);
        server.abort();
    }

    #[tokio::test]
    async fn signed_diagnostics_upload_is_stored() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let upload_dir = std::env::temp_dir().join(format!("roy-relay-upload-{unique}"));
        fs::create_dir_all(&upload_dir).expect("dir");
        let upload_dir = Arc::new(upload_dir);
        let host = Arc::new("relay.test".to_string());
        let hub = Arc::new(Mutex::new(Hub::default()));
        let next_id = Arc::new(AtomicU64::new(1));
        let uploads = Arc::new(Mutex::new(UploadState::default()));
        let connection_uploads = Arc::clone(&uploads);
        let connection_dir = Arc::clone(&upload_dir);
        let server = tokio::spawn(async move {
            let (stream, peer) = listener.accept().await.expect("accept");
            handle_connection(
                stream,
                peer,
                host,
                hub,
                next_id,
                connection_uploads,
                connection_dir,
            )
            .await;
        });
        let keypair = roy_core::generate_identity_keypair().expect("identity");
        let device_id = roy_core::relay_device_id(&keypair.public_key).expect("id");
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_secs();
        let nonce = [3_u8; 16];
        let log = "12:00:00 I/RoyApp: UI initialized";
        let proof = roy_core::sign_diagnostics_upload(&keypair, &device_id, now, &nonce, log)
            .expect("sign");
        let body = serde_json::json!({
            "version": 1,
            "device_id": device_id,
            "x25519_public": STANDARD.encode(&keypair.public_key),
            "ed25519_public": STANDARD.encode(&keypair.public_signing_key),
            "mldsa_public": STANDARD.encode(&keypair.public_signing_key_pq),
            "timestamp": now,
            "nonce": STANDARD.encode(nonce),
            "log": log,
            "proof": {
                "ed25519_signature": STANDARD.encode(&proof.ed25519_signature),
                "mldsa_signature": STANDARD.encode(&proof.mldsa_signature),
            }
        })
        .to_string();
        let request = format!(
            "POST /api/diagnostics HTTP/1.1\r\nHost: relay.aikeybot.ru\r\n\
             X-Forwarded-Proto: https\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let mut stream = TcpStream::connect(addr).await.expect("connect");
        stream.write_all(request.as_bytes()).await.expect("write");
        let mut response = Vec::new();
        stream.read_to_end(&mut response).await.expect("read");
        let response = String::from_utf8_lossy(&response);
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert!(response.contains("\"ok\":true"));
        let stored: Vec<_> = fs::read_dir(upload_dir.as_ref())
            .expect("read dir")
            .flatten()
            .collect();
        assert_eq!(stored.len(), 1);
        assert_eq!(fs::read_to_string(stored[0].path()).expect("log"), log);
        server.await.expect("server task");
        let _ = fs::remove_dir_all(upload_dir.as_ref());
    }

    #[test]
    fn published_blob_is_replayed_to_new_subscriber() {
        use crate::mailbox::Mailbox;

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("roy-mailbox-replay-{unique}"));
        let mailbox = Arc::new(Mailbox::open(dir.clone()).expect("mailbox"));
        let hub = Arc::new(Mutex::new(Hub {
            mailbox: Some(Arc::clone(&mailbox)),
            ..Hub::default()
        }));
        let (tx, _rx) = mpsc::unbounded_channel();
        hub.lock().expect("hub").add_client(1, tx);
        let topic = "AAAAAAAAAAAAAAAAAAAAAA";
        let opaque = vec![1_u8, 2, 3, 4];
        let payload = STANDARD.encode(&opaque);
        let publish = pad_internet_frame(
            serde_json::to_string(&serde_json::json!({
                "type": "publish", "topic": topic, "payload": payload,
            }))
            .expect("json")
            .as_bytes(),
        )
        .expect("pad publish");
        let published = handle_command(&publish, 1, &hub).expect("publish");
        let ack: serde_json::Value =
            serde_json::from_slice(&unpad_internet_frame(&published[0]).expect("unpad ack"))
                .expect("ack json");
        assert_eq!(ack["type"], "published");
        assert_eq!(ack["delivered"], 0);
        assert_eq!(ack["mailbox"], true);

        let (tx, _rx) = mpsc::unbounded_channel();
        hub.lock().expect("hub").add_client(2, tx);
        let subscribe = pad_internet_frame(
            serde_json::to_string(&serde_json::json!({
                "type": "subscribe", "topic": topic,
            }))
            .expect("json")
            .as_bytes(),
        )
        .expect("pad subscribe");
        let frames = handle_command(&subscribe, 2, &hub).expect("subscribe");
        assert_eq!(frames.len(), 2, "ack + replayed blob");
        let replayed: serde_json::Value =
            serde_json::from_slice(&unpad_internet_frame(&frames[1]).expect("unpad replay"))
                .expect("forward json");
        assert_eq!(replayed["type"], "message");
        assert_eq!(replayed["topic"], topic);
        assert_eq!(replayed["payload"], payload);
        let _ = fs::remove_dir_all(dir);
    }
}
