//! Измеряет фактический отпечаток, который выдаёт wreq-util Chrome149.
//! Внешний echo-сервис получает только обычный анонимный HTTPS-запрос.

use anyhow::{Context, Result, bail};
use wreq_util::Emulation;

const FINGERPRINT_URL: &str = "https://tls.peet.ws/api/all";

#[tokio::main]
async fn main() -> Result<()> {
    let client = wreq::Client::builder()
        .emulation(Emulation::Chrome149)
        .build()
        .context("build wreq client")?;
    let response = client
        .get(FINGERPRINT_URL)
        .send()
        .await
        .context("fingerprint HTTP request")?;
    if !response.status().is_success() {
        bail!("fingerprint HTTP status {}", response.status());
    }
    let body = response.text().await.context("fingerprint body")?;
    let value: serde_json::Value =
        serde_json::from_str(&body).context("fingerprint response JSON")?;
    let tls = &value["tls"];
    println!("FINGERPRINT_URL={FINGERPRINT_URL}");
    println!("FINGERPRINT_HTTP_VERSION={}", value["http_version"]);
    println!("FINGERPRINT_JA3_HASH={}", tls["ja3_hash"]);
    println!("FINGERPRINT_JA4={}", tls["ja4"]);
    println!("FINGERPRINT_PEETPRINT_HASH={}", tls["peetprint_hash"]);
    println!("FINGERPRINT_USER_AGENT={}", value["user_agent"]);
    // JA3 text показывает порядок TLS version/ciphers/extensions/curves; он
    // полезнее хэша при разборе расхождений, но не содержит секретов.
    println!("FINGERPRINT_JA3_TEXT={}", tls["ja3_text"]);
    Ok(())
}
