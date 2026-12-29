//! Решения доверия подписи plugin-APK по §17.4–17.5.
//! Фактический SHA-256 сертификата APK вычисляет Android PackageManager.

use crate::plugin_manifest::PluginManifestError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PluginTrustDecision {
    /// APK подписан собственным ключом Roy (§17.5): TOFU-подтверждение не нужно.
    HostOwned,
    /// Первый контакт: доверие TOFU требует явного подтверждения пользователя.
    TrustOnFirstUse,
    /// Ключ совпадает с сохранённым для этого plugin_id/разработчика.
    Pinned,
    /// Ключ разработчика изменился и пользователь явно разрешил смену.
    KeyChangedApproved,
    /// Ключ изменился без явного согласия — установка должна быть отклонена.
    KeyChangedBlocked,
}

fn normalized_certificate(value: &str) -> Option<String> {
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let normalized = value.to_ascii_lowercase();
    Some(normalized)
}

/// Сверяет сертификаты и применяет TOFU/пиннинг. `allow_key_change` — только
/// результат явного диалога пользователя «Доверять?»; по умолчанию false.
#[uniffi::export]
pub fn evaluate_plugin_signing(
    manifest_cert_sha256: String,
    actual_cert_sha256: String,
    pinned_cert_sha256: Option<String>,
    host_cert_sha256: Option<String>,
    allow_key_change: bool,
) -> Result<PluginTrustDecision, PluginManifestError> {
    evaluate_plugin_signing_ref(
        &manifest_cert_sha256,
        &actual_cert_sha256,
        pinned_cert_sha256.as_deref(),
        host_cert_sha256.as_deref(),
        allow_key_change,
    )
}

fn evaluate_plugin_signing_ref(
    manifest_cert_sha256: &str,
    actual_cert_sha256: &str,
    pinned_cert_sha256: Option<&str>,
    host_cert_sha256: Option<&str>,
    allow_key_change: bool,
) -> Result<PluginTrustDecision, PluginManifestError> {
    let manifest = normalized_certificate(manifest_cert_sha256)
        .ok_or_else(|| PluginManifestError::Invalid("bad manifest certificate".into()))?;
    let actual = normalized_certificate(actual_cert_sha256)
        .ok_or_else(|| PluginManifestError::Invalid("bad APK certificate".into()))?;
    if manifest != actual {
        return Err(PluginManifestError::Invalid(
            "APK certificate does not match plugin.json".into(),
        ));
    }
    let normalized_pinned = match pinned_cert_sha256 {
        Some(value) => Some(
            normalized_certificate(value)
                .ok_or_else(|| PluginManifestError::Invalid("bad pinned certificate".into()))?,
        ),
        None => None,
    };
    let normalized_host = match host_cert_sha256 {
        Some(value) => Some(
            normalized_certificate(value)
                .ok_or_else(|| PluginManifestError::Invalid("bad host certificate".into()))?,
        ),
        None => None,
    };
    if normalized_host.as_deref() == Some(actual.as_str()) {
        return Ok(PluginTrustDecision::HostOwned);
    }
    match normalized_pinned {
        None => Ok(PluginTrustDecision::TrustOnFirstUse),
        Some(pinned) if pinned == actual => Ok(PluginTrustDecision::Pinned),
        Some(_) if allow_key_change => Ok(PluginTrustDecision::KeyChangedApproved),
        Some(_) => Ok(PluginTrustDecision::KeyChangedBlocked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cert(byte: &str) -> String {
        byte.repeat(32)
    }

    #[test]
    fn manifest_and_actual_apk_certificate_must_match() {
        let result = evaluate_plugin_signing_ref(&cert("ab"), &cert("cd"), None, None, false);
        assert!(result.is_err());
    }

    #[test]
    fn first_use_pinning_and_host_owned() {
        let actual = cert("ab");
        assert_eq!(
            evaluate_plugin_signing_ref(&actual, &actual, None, None, false).expect("first"),
            PluginTrustDecision::TrustOnFirstUse
        );
        assert_eq!(
            evaluate_plugin_signing_ref(&actual, &actual, Some(&cert("ab")), None, false)
                .expect("pinned"),
            PluginTrustDecision::Pinned
        );
        assert_eq!(
            evaluate_plugin_signing_ref(&actual, &actual, None, Some(&cert("ab")), false)
                .expect("host"),
            PluginTrustDecision::HostOwned
        );
    }

    #[test]
    fn changed_key_is_blocked_by_default_and_only_explicit_consent_allows() {
        let actual = cert("ab");
        let old = cert("cd");
        assert_eq!(
            evaluate_plugin_signing_ref(&actual, &actual, Some(&old), None, false)
                .expect("blocked"),
            PluginTrustDecision::KeyChangedBlocked
        );
        assert_eq!(
            evaluate_plugin_signing_ref(&actual, &actual, Some(&old), None, true)
                .expect("approved"),
            PluginTrustDecision::KeyChangedApproved
        );
    }

    #[test]
    fn malformed_or_unsigned_certificate_is_rejected() {
        assert!(evaluate_plugin_signing_ref("not-a-cert", &cert("ab"), None, None, false).is_err());
        assert!(evaluate_plugin_signing_ref(&cert("ab"), "", None, None, false).is_err());
        assert!(
            evaluate_plugin_signing_ref(&cert("ab"), &cert("ab"), Some("bad"), None, false)
                .is_err()
        );
    }
}
