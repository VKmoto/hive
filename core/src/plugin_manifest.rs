//! Строгий паспорт plugin-APK (этап 8, §9.2/§17.4).
//!
//! Парсер ничего не устанавливает и не доверяет подписи: он проверяет только
//! структуру и допустимые capability. Фактическую подпись APK хосту верифицирует
//! Android PackageManager до вызова этого модуля.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum PluginManifestError {
    Malformed(String),
    Invalid(String),
    UnsupportedHostApi(String),
    HostTooOld(String),
}

impl std::fmt::Display for PluginManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(message) => write!(f, "malformed plugin.json: {message}"),
            Self::Invalid(message) => write!(f, "invalid plugin manifest: {message}"),
            Self::UnsupportedHostApi(message) => {
                write!(f, "unsupported plugin host API: {message}")
            }
            Self::HostTooOld(message) => write!(f, "host is too old for plugin: {message}"),
        }
    }
}

impl std::error::Error for PluginManifestError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct PluginCapabilities {
    /// Разрешённые движки: sendPlugin/onPluginMessage (основной plugin↔plugin),
    /// send, sendDm, getHistory, onMessage, onPeerState. sendVote,
    /// sendGameInvite и membership/DAG-типы запрещены архитектурно.
    pub engine: Vec<String>,
    #[serde(default)]
    pub message_types: Vec<String>,
    #[serde(default)]
    pub runtime_permissions: Vec<String>,
    #[serde(default)]
    pub notifications: bool,
    #[serde(default)]
    pub camera: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub plugin_id: String,
    pub name: String,
    pub version: String,
    #[serde(rename = "minHostVersion")]
    pub min_host_version: String,
    #[serde(rename = "hostApiVersion")]
    pub host_api_version: u32,
    pub developer_id: String,
    pub repo_url: String,
    pub signing_cert_sha256: String,
    #[serde(default)]
    pub changelog: String,
    pub capabilities: PluginCapabilities,
}

const ENGINE_ALLOWLIST: &[&str] = &[
    "sendPlugin",
    "onPluginMessage",
    "send",
    "sendDm",
    "getHistory",
    "onMessage",
    "onPeerState",
];

fn valid_plugin_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        && value.bytes().any(|byte| byte.is_ascii_alphanumeric())
}

fn valid_token(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn parse_semver(value: &str) -> Option<(u64, u64, u64)> {
    let core = value
        .split_once('-')
        .map(|(core, _)| core)
        .unwrap_or(value)
        .split('+')
        .next()
        .unwrap_or(value);
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn validate_capabilities(capabilities: &PluginCapabilities) -> Result<(), PluginManifestError> {
    let mut engines = std::collections::BTreeSet::new();
    for engine in &capabilities.engine {
        if !ENGINE_ALLOWLIST.contains(&engine.as_str()) {
            return Err(PluginManifestError::Invalid(format!(
                "engine capability is not allowed: {engine}"
            )));
        }
        if !engines.insert(engine.as_str()) {
            return Err(PluginManifestError::Invalid(format!(
                "duplicate engine capability: {engine}"
            )));
        }
    }
    let mut types = std::collections::BTreeSet::new();
    for message_type in &capabilities.message_types {
        if !valid_token(message_type, 64) || !types.insert(message_type.as_str()) {
            return Err(PluginManifestError::Invalid(format!(
                "invalid or duplicate message type: {message_type}"
            )));
        }
    }
    let mut permissions = std::collections::BTreeSet::new();
    for permission in &capabilities.runtime_permissions {
        if !matches!(permission.as_str(), "camera" | "notifications")
            || !permissions.insert(permission.as_str())
        {
            return Err(PluginManifestError::Invalid(format!(
                "unsupported runtime permission: {permission}"
            )));
        }
    }
    Ok(())
}

/// Разбирает `plugin.json` без молчаливого игнорирования неизвестных полей.
#[uniffi::export]
pub fn parse_plugin_manifest(json: &str) -> Result<PluginManifest, PluginManifestError> {
    let manifest: PluginManifest = serde_json::from_str(json)
        .map_err(|error| PluginManifestError::Malformed(error.to_string()))?;
    if !valid_plugin_id(&manifest.plugin_id) {
        return Err(PluginManifestError::Invalid("bad plugin_id".into()));
    }
    if manifest.name.trim().is_empty() || manifest.name.len() > 128 {
        return Err(PluginManifestError::Invalid("bad plugin name".into()));
    }
    if parse_semver(&manifest.version).is_none() {
        return Err(PluginManifestError::Invalid(
            "version must be semver".into(),
        ));
    }
    if parse_semver(&manifest.min_host_version).is_none() {
        return Err(PluginManifestError::Invalid(
            "minHostVersion must be semver".into(),
        ));
    }
    if manifest.host_api_version == 0 {
        return Err(PluginManifestError::Invalid(
            "hostApiVersion must be positive".into(),
        ));
    }
    if !valid_token(&manifest.developer_id, 128) {
        return Err(PluginManifestError::Invalid("bad developer_id".into()));
    }
    if !manifest.repo_url.starts_with("https://github.com/")
        || manifest.repo_url.len() > 512
        || manifest.repo_url.chars().any(char::is_whitespace)
    {
        return Err(PluginManifestError::Invalid(
            "repo_url must be an https://github.com/ URL".into(),
        ));
    }
    if manifest.signing_cert_sha256.len() != 64
        || !manifest
            .signing_cert_sha256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(PluginManifestError::Invalid(
            "signing_cert_sha256 must be 64 hex characters".into(),
        ));
    }
    validate_capabilities(&manifest.capabilities)?;
    Ok(manifest)
}

/// Проверяет, что манифест совместим с конкретной версией Roy.
#[uniffi::export]
pub fn check_plugin_manifest_compatible(
    manifest: &PluginManifest,
    host_version: &str,
    supported_host_api: u32,
) -> Result<(), PluginManifestError> {
    if manifest.host_api_version != supported_host_api {
        return Err(PluginManifestError::UnsupportedHostApi(format!(
            "plugin requires {}, host supports {}",
            manifest.host_api_version, supported_host_api
        )));
    }
    let required = parse_semver(&manifest.min_host_version)
        .ok_or_else(|| PluginManifestError::Invalid("minHostVersion must be semver".into()))?;
    let host = parse_semver(host_version)
        .ok_or_else(|| PluginManifestError::Invalid("host version must be semver".into()))?;
    if required > host {
        return Err(PluginManifestError::HostTooOld(format!(
            "requires {}, host is {}",
            manifest.min_host_version, host_version
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_json() -> String {
        serde_json::json!({
            "plugin_id": "com.example.chess",
            "name": "Chess",
            "version": "1.0.0",
            "minHostVersion": "2.9.0",
            "hostApiVersion": 1,
            "developer_id": "example",
            "repo_url": "https://github.com/example/chess",
            "signing_cert_sha256": "ab".repeat(32),
            "capabilities": {
                "engine": ["sendPlugin", "onPluginMessage"],
                "message_types": ["chess.move"],
                "runtime_permissions": [],
                "notifications": false,
                "camera": false
            }
        })
        .to_string()
    }

    #[test]
    fn parses_primary_plugin_peer_only_manifest() {
        let manifest = parse_plugin_manifest(&valid_json()).expect("valid");
        assert_eq!(manifest.plugin_id, "com.example.chess");
        assert_eq!(
            manifest.capabilities.engine,
            ["sendPlugin", "onPluginMessage"]
        );
        check_plugin_manifest_compatible(&manifest, "2.9.0", 1).expect("compatible");
    }

    #[test]
    fn rejects_vote_and_unknown_engine() {
        for engine in [
            "sendVote",
            "sendGameInvite",
            "Join",
            "sendDagSync",
            "unknown",
        ] {
            let json = valid_json().replace("sendPlugin", engine);
            assert!(parse_plugin_manifest(&json).is_err(), "{engine}");
        }
    }

    #[test]
    fn rejects_unknown_fields_bad_cert_and_incompatible_versions() {
        let with_unknown =
            valid_json().replace("\"camera\":false", "\"camera\":false,\"dangerous\":true");
        assert!(parse_plugin_manifest(&with_unknown).is_err());
        let bad_cert = valid_json().replace(&"ab".repeat(32), "not-a-certificate");
        assert!(parse_plugin_manifest(&bad_cert).is_err());
        let manifest = parse_plugin_manifest(&valid_json()).expect("valid");
        assert!(matches!(
            check_plugin_manifest_compatible(&manifest, "2.8.9", 1),
            Err(PluginManifestError::HostTooOld(_))
        ));
        assert!(matches!(
            check_plugin_manifest_compatible(&manifest, "2.9.0", 2),
            Err(PluginManifestError::UnsupportedHostApi(_))
        ));
    }
}
