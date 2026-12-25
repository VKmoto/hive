//! JNI-прототип: Chrome TLS-отпечаток через wreq/BoringSSL внутри процесса
//! Android. Не заменяет рабочий OkHttp-транспорт и вызывается только из
//! debug-триггера для проверки интеграции.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, Stream, StreamExt};
use jni::JNIEnv;
use jni::objects::{JByteArray, JObject, JString};
use jni::sys::{jboolean, jbyteArray, jint, jlong, jstring, JNI_FALSE, JNI_TRUE};
use serde_json::{Value, json};
use wreq::ws::WebSocket;
use wreq::ws::message::Message;
use wreq_util::Emulation;

const IO_TIMEOUT: Duration = Duration::from_secs(12);

async fn receive_json<S>(receiver: &mut S) -> Result<Value>
where
    S: Stream<Item = wreq::Result<Message>> + Unpin,
{
    loop {
        let message = tokio::time::timeout(IO_TIMEOUT, receiver.next())
            .await
            .context("timeout waiting for relay frame")?
            .context("relay closed connection")??;
        let payload = match message {
            Message::Text(text) => text.as_str().as_bytes().to_vec(),
            Message::Binary(frame) => roy_core::unpad_internet_frame(&frame)
                .context("bad padded server frame")?,
            Message::Ping(_) | Message::Pong(_) | Message::Close(_) => continue,
        };
        return Ok(serde_json::from_slice(&payload).context("invalid relay JSON")?);
    }
}

async fn send_json(sender: &mut SplitSink<WebSocket, Message>, value: &Value) -> Result<()> {
    let payload = serde_json::to_vec(value)?;
    let frame = roy_core::pad_internet_frame(&payload)?;
    sender
        .send(Message::binary(frame))
        .await
        .context("send padded frame")?;
    Ok(())
}

async fn run(host: &str) -> Result<String> {
    let url = format!("wss://{host}/roy");
    let response = wreq::websocket(url.as_str())
        .emulation(Emulation::Chrome149)
        .send()
        .await
        .context("wreq WSS handshake")?;
    let websocket = response
        .into_websocket()
        .await
        .context("upgrade to wreq WebSocket")?;
    let (mut sender, mut receiver): (SplitSink<WebSocket, Message>, SplitStream<WebSocket>) =
        websocket.split();
    println!("WREQ_WSS_OPEN {url}");

    let challenge = receive_json(&mut receiver).await?;
    if challenge["type"] != "challenge" {
        bail!("expected challenge, got {challenge}");
    }
    let nonce = STANDARD
        .decode(challenge["nonce"].as_str().context("missing challenge nonce")?)
        .context("challenge nonce base64")?;
    let identity = roy_core::generate_identity_keypair()?;
    let device_id = roy_core::relay_device_id(&identity.public_key)?;
    let proof = roy_core::sign_relay_auth(&identity, host, &nonce)?;
    let auth = json!({
        "type": "auth",
        "device_id": device_id,
        "x25519_public": STANDARD.encode(&identity.public_key),
        "ed25519_public": STANDARD.encode(&identity.public_signing_key),
        "mldsa_public": STANDARD.encode(&identity.public_signing_key_pq),
        "proof": {
            "ed25519_signature": STANDARD.encode(&proof.ed25519_signature),
            "mldsa_signature": STANDARD.encode(&proof.mldsa_signature),
        }
    });
    sender
        .send(Message::text(auth.to_string()))
        .await
        .context("send auth")?;
    let auth_ok = receive_json(&mut receiver).await?;
    if auth_ok["type"] != "auth_ok" {
        bail!("auth rejected: {auth_ok}");
    }
    println!("WREQ_AUTH_OK");

    let ping_nonce = [0x5a_u8; 16];
    let ping_nonce_b64 = STANDARD.encode(ping_nonce);
    send_json(
        &mut sender,
        &json!({"type": "ping", "nonce": ping_nonce_b64}),
    )
    .await?;
    let pong = receive_json(&mut receiver).await?;
    if pong["type"] != "pong" || pong["nonce"] != ping_nonce_b64 {
        bail!("bad pong: {pong}");
    }
    println!("WREQ_PONG_OK");

    let topic = roy_core::relay_topic_id("wreq-android-probe")?;
    send_json(
        &mut sender,
        &json!({"type": "subscribe", "topic": topic}),
    )
    .await?;
    let subscribed = receive_json(&mut receiver).await?;
    if subscribed["type"] != "subscribed" {
        bail!("subscribe rejected: {subscribed}");
    }
    println!("WREQ_SUBSCRIBED");
    send_json(
        &mut sender,
        &json!({
            "type": "publish",
            "topic": topic,
            "payload": STANDARD.encode(b"wreq-prototype-opaque-payload"),
        }),
    )
    .await?;
    let published = receive_json(&mut receiver).await?;
    if published["type"] != "published" {
        bail!("publish rejected: {published}");
    }
    println!("WREQ_PUBLISHED_OK delivered={}", published["delivered"]);
    let _ = sender.close().await;
    Ok("WREQ_AUTH_OK WREQ_PONG_OK WREQ_SUBSCRIBED WREQ_PUBLISHED_OK WREQ_PROBE_COMPLETE"
        .to_string())
}

/// Kotlin: `com.hive.messenger.transport.WreqNative.probe(host: String)`.
/// Синхронно блокирует вызывающий фоновый поток Kotlin, не UI.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_probe(
    mut env: JNIEnv,
    _this: JObject,
    host: JString,
) -> jstring {
    let host: String = match env.get_string(&host) {
        Ok(value) => value.into(),
        Err(error) => return response_string(&mut env, format!("ERR host: {error}")),
    };
    let result = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("build tokio runtime")
        .and_then(|runtime| runtime.block_on(async {
            tokio::time::timeout(Duration::from_secs(30), run(&host))
                .await
                .context("overall prototype timeout")?
        }));
    let response = match result {
        Ok(status) => status,
        Err(error) => format!("ERR: {error:#}"),
    };
    response_string(&mut env, response)
}

fn response_string(env: &mut JNIEnv, value: String) -> jstring {
    env.new_string(value)
        .map(JString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

// ---------------------------------------------------------------------------
// Потоковый WebSocket-движок для WssTransport. Kotlin владеет протоколом
// (auth, ping, subscribe/publish) и reconnect-политикой; native даёт
// Chrome149/TLS socket с неблокирующими командами и событием через poll().
// ---------------------------------------------------------------------------

enum SocketCommand {
    Text(String),
    Binary(Vec<u8>),
    Close(u16, String),
}

enum SocketEvent {
    Open,
    Text(String),
    Binary(Vec<u8>),
    Closed(u16, String),
    Error(String),
}

fn encode_event(event: SocketEvent) -> Vec<u8> {
    let mut out = Vec::new();
    match event {
        SocketEvent::Open => out.push(1),
        SocketEvent::Text(text) => {
            out.push(2);
            out.extend_from_slice(text.as_bytes());
        }
        SocketEvent::Binary(bytes) => {
            out.push(3);
            out.extend_from_slice(&bytes);
        }
        SocketEvent::Closed(code, reason) => {
            out.push(4);
            out.extend_from_slice(&code.to_le_bytes());
            out.extend_from_slice(reason.as_bytes());
        }
        SocketEvent::Error(message) => {
            out.push(5);
            out.extend_from_slice(message.as_bytes());
        }
    }
    out
}

struct NativeSocket {
    commands: tokio::sync::mpsc::UnboundedSender<SocketCommand>,
    events: Mutex<VecDeque<Vec<u8>>>,
    wake: Condvar,
    finished: AtomicBool,
}

impl NativeSocket {
    fn emit(&self, event: SocketEvent) {
        if let Ok(mut queue) = self.events.lock() {
            queue.push_back(encode_event(event));
            self.wake.notify_all();
        }
    }

    fn finish(&self, event: SocketEvent) {
        self.emit(event);
        self.finished.store(true, Ordering::Release);
        self.wake.notify_all();
    }

    /// `None` — timeout; после Closed/Error и опустошения очереди — sentinel 0.
    fn poll(&self, timeout: Duration) -> Option<Vec<u8>> {
        let mut queue = self.events.lock().ok()?;
        loop {
            if let Some(event) = queue.pop_front() {
                return Some(event);
            }
            if self.finished.load(Ordering::Acquire) {
                return Some(vec![0]);
            }
            let (guard, wait) = self.wake.wait_timeout(queue, timeout).ok()?;
            queue = guard;
            if wait.timed_out() && queue.is_empty() {
                return None;
            }
        }
    }
}

static SCHEMA_ID: AtomicU64 = AtomicU64::new(1);
static SOCKETS: OnceLock<Mutex<HashMap<u64, Arc<NativeSocket>>>> = OnceLock::new();
static SOCKET_RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

fn sockets() -> &'static Mutex<HashMap<u64, Arc<NativeSocket>>> {
    SOCKETS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn socket_runtime() -> Result<&'static tokio::runtime::Runtime> {
    if let Some(runtime) = SOCKET_RUNTIME.get() {
        return Ok(runtime);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .thread_name("roy-wreq")
        .build()
        .context("build shared tokio runtime")?;
    let _ = SOCKET_RUNTIME.set(runtime);
    SOCKET_RUNTIME.get().context("shared runtime unavailable")
}

/// Kotlin: `WreqNative.openSocket(url: String): Long`; 0 — ошибка запуска.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_openSocket(
    mut env: JNIEnv,
    _this: JObject,
    url: JString,
) -> jlong {
    let url: String = match env.get_string(&url) {
        Ok(value) => value.into(),
        Err(_) => return 0,
    };
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let id = SCHEMA_ID.fetch_add(1, Ordering::Relaxed);
    let socket = Arc::new(NativeSocket {
        commands: tx,
        events: Mutex::new(VecDeque::new()),
        wake: Condvar::new(),
        finished: AtomicBool::new(false),
    });
    if let Ok(mut map) = sockets().lock() {
        map.insert(id, Arc::clone(&socket));
    } else {
        return 0;
    }
    let runtime = match socket_runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            socket.finish(SocketEvent::Error(error.to_string()));
            return id as jlong;
        }
    };
    runtime.spawn(async move {
        if let Err(error) = run_socket(url, rx, Arc::clone(&socket)).await {
            socket.finish(SocketEvent::Error(format!("{error:#}")));
        }
    });
    id as jlong
}

async fn run_socket(
    url: String,
    mut commands: tokio::sync::mpsc::UnboundedReceiver<SocketCommand>,
    socket: Arc<NativeSocket>,
) -> Result<()> {
    let response = tokio::time::timeout(
        Duration::from_secs(20),
        wreq::websocket(url.as_str()).emulation(Emulation::Chrome149).send(),
    )
    .await
    .context("WebSocket connect timeout")?
    .context("wreq WebSocket connect")?;
    let websocket = response.into_websocket().await.context("WebSocket upgrade")?;
    let (mut sender, mut receiver) = websocket.split();
    socket.emit(SocketEvent::Open);
    let mut local_close: Option<(u16, String)> = None;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                Some(SocketCommand::Text(text)) => {
                    sender.send(Message::text(text)).await.context("send text")?;
                }
                Some(SocketCommand::Binary(bytes)) => {
                    sender.send(Message::binary(bytes)).await.context("send binary")?;
                }
                Some(SocketCommand::Close(code, reason)) => {
                    local_close = Some((code, reason));
                    break;
                }
                None => break,
            },
            incoming = receiver.next() => match incoming {
                Some(Ok(Message::Text(text))) => socket.emit(SocketEvent::Text(text.to_string())),
                Some(Ok(Message::Binary(bytes))) => socket.emit(SocketEvent::Binary(bytes.to_vec())),
                Some(Ok(Message::Close(frame))) => {
                    let (code, reason) = frame.map(|f| (u16::from(f.code), f.reason.to_string()))
                        .unwrap_or((1000, String::new()));
                    socket.finish(SocketEvent::Closed(code, reason));
                    let _ = sender.close().await;
                    return Ok(());
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => bail!("wreq receive: {error}"),
                None => {
                    socket.finish(SocketEvent::Closed(1006, "stream ended".to_string()));
                    return Ok(());
                }
            },
        }
    }
    let _ = sender.close().await;
    if let Some((code, reason)) = local_close {
        socket.finish(SocketEvent::Closed(code, reason));
    } else {
        socket.finish(SocketEvent::Closed(1000, "closed".to_string()));
    }
    Ok(())
}

fn with_socket<T>(handle: jlong, fallback: T, action: impl FnOnce(&NativeSocket) -> T) -> T {
    let socket = sockets()
        .lock()
        .ok()
        .and_then(|map| map.get(&(handle as u64)).cloned());
    match socket {
        Some(socket) => action(&socket),
        None => fallback,
    }
}

/// Kotlin: `WreqNative.poll(handle: Long, timeoutMs: Int): ByteArray?`.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_poll(
    env: JNIEnv,
    _this: JObject,
    handle: jlong,
    timeout_ms: jint,
) -> jbyteArray {
    let event = with_socket(handle, None, |socket| {
        socket.poll(Duration::from_millis(timeout_ms.max(0) as u64))
    });
    match event {
        Some(bytes) => match env.byte_array_from_slice(&bytes) {
            Ok(array) => array.into_raw(),
            Err(_) => std::ptr::null_mut(),
        },
        None => std::ptr::null_mut(),
    }
}

fn send_command(handle: jlong, command: SocketCommand) -> jboolean {
    with_socket(handle, JNI_FALSE, |socket| {
        if socket.finished.load(Ordering::Acquire) || socket.commands.send(command).is_err() {
            JNI_FALSE
        } else {
            JNI_TRUE
        }
    })
}

/// Kotlin: `WreqNative.sendText(handle, text): Boolean`.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_sendText(
    mut env: JNIEnv,
    _this: JObject,
    handle: jlong,
    text: JString,
) -> jboolean {
    match env.get_string(&text) {
        Ok(value) => send_command(handle, SocketCommand::Text(value.into())),
        Err(_) => JNI_FALSE,
    }
}

/// Kotlin: `WreqNative.sendBinary(handle, data): Boolean`.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_sendBinary(
    env: JNIEnv,
    _this: JObject,
    handle: jlong,
    data: JByteArray,
) -> jboolean {
    match env.convert_byte_array(&data) {
        Ok(bytes) => send_command(handle, SocketCommand::Binary(bytes)),
        Err(_) => JNI_FALSE,
    }
}

/// Kotlin: `WreqNative.closeSocket(handle)`. Не блокирует caller.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_closeSocket(
    _env: JNIEnv,
    _this: JObject,
    handle: jlong,
) {
    let removed = sockets()
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&(handle as u64)));
    if let Some(socket) = removed {
        let _ = socket.commands.send(SocketCommand::Close(1000, "stop".to_string()));
        socket.finish(SocketEvent::Closed(1000, "stop".to_string()));
    }
}

/// Kotlin: `WreqNative.fingerprint()`. Возвращает компактную строку с
/// фактически отправленными JA4/Peetprint и User-Agent для диагностики.
#[no_mangle]
pub extern "system" fn Java_com_hive_messenger_transport_WreqNative_fingerprint(
    mut env: JNIEnv,
    _this: JObject,
) -> jstring {
    let result = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("build tokio runtime")
        .and_then(|runtime| {
            runtime.block_on(async {
                let client = wreq::Client::builder()
                    .emulation(Emulation::Chrome149)
                    .build()
                    .context("build fingerprint client")?;
                let response = client
                    .get("https://tls.peet.ws/api/all")
                    .send()
                    .await
                    .context("fingerprint request")?;
                if !response.status().is_success() {
                    bail!("fingerprint HTTP status {}", response.status());
                }
                let body = response.text().await.context("fingerprint body")?;
                let value: Value =
                    serde_json::from_str(&body).context("fingerprint response JSON")?;
                let tls = &value["tls"];
                Ok(format!(
                    "HTTP={} JA4={} PEETPRINT={} UA={}",
                    value["http_version"], tls["ja4"], tls["peetprint_hash"], value["user_agent"]
                ))
            })
        });
    let response = match result {
        Ok(value) => value,
        Err(error) => format!("ERR: {error:#}"),
    };
    response_string(&mut env, response)
}
