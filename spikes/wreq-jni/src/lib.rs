//! JNI-прототип: Chrome TLS-отпечаток через wreq/BoringSSL внутри процесса
//! Android. Не заменяет рабочий OkHttp-транспорт и вызывается только из
//! debug-триггера для проверки интеграции.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, Stream, StreamExt};
use jni::JNIEnv;
use jni::objects::{JObject, JString};
use jni::sys::jstring;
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
