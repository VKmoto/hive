//! Одноразовый прототип: Chrome TLS-отпечаток через wreq/BoringSSL и наш
//! существующий публичный WSS-протокол. Не входит в Android APK и не
//! заменяет рабочий OkHttp-транспорт.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, Stream, StreamExt};
use serde_json::{Value, json};
use wreq::ws::WebSocket;
use wreq::ws::message::Message;
use wreq_util::Emulation;

const HOST: &str = "relay.aikeybot.ru";
const URL: &str = "wss://relay.aikeybot.ru/roy";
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

async fn run() -> Result<()> {
    let response = wreq::websocket(URL)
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
    println!("WREQ_WSS_OPEN {URL}");

    let challenge = receive_json(&mut receiver).await?;
    if challenge["type"] != "challenge" {
        bail!("expected challenge, got {challenge}");
    }
    let nonce = STANDARD
        .decode(challenge["nonce"].as_str().context("missing challenge nonce")?)
        .context("challenge nonce base64")?;
    let identity = roy_core::generate_identity_keypair()?;
    let device_id = roy_core::relay_device_id(&identity.public_key)?;
    let proof = roy_core::sign_relay_auth(&identity, HOST, &nonce)?;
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
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    tokio::time::timeout(Duration::from_secs(30), run())
        .await
        .context("overall prototype timeout")?
        .context("wreq prototype failed")?;
    println!("WREQ_PROBE_COMPLETE");
    Ok(())
}
