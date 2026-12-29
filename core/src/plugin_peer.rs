//! Wire-конверт plugin↔plugin сообщений (MessageType::PluginPeer, код 22).
//! Шифрование/аутентификация выполняются транспортом Roy; этот модуль
//! проверяет только структуру полезной нагрузки.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use serde::{Deserialize, Serialize};

pub const PLUGIN_PEER_SCHEMA_VERSION: u32 = 1;
pub const PLUGIN_PEER_MAX_PAYLOAD_BYTES: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum PluginPeerError {
    Malformed(String),
    Invalid(String),
}

impl std::fmt::Display for PluginPeerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(message) => write!(f, "malformed plugin peer envelope: {message}"),
            Self::Invalid(message) => write!(f, "invalid plugin peer envelope: {message}"),
        }
    }
}

impl std::error::Error for PluginPeerError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(rename_all = "snake_case")]
pub enum PluginPeerKind {
    Invite,
    Accept,
    Decline,
    Close,
    Data,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
#[serde(deny_unknown_fields)]
pub struct PluginPeerEnvelope {
    pub schema_version: u32,
    pub kind: PluginPeerKind,
    pub session_id: String,
    pub source_plugin_id: String,
    pub target_plugin_id: String,
    #[serde(default)]
    pub game_id: String,
    #[serde(default)]
    pub application_type: String,
    #[serde(default)]
    pub payload_base64: String,
}

fn valid_token(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':' | b'@')
        })
}

fn validate(envelope: &PluginPeerEnvelope) -> Result<(), PluginPeerError> {
    if envelope.schema_version != PLUGIN_PEER_SCHEMA_VERSION {
        return Err(PluginPeerError::Invalid(
            "unsupported plugin peer schema".into(),
        ));
    }
    if !valid_token(&envelope.session_id, 128)
        || !valid_token(&envelope.source_plugin_id, 128)
        || !valid_token(&envelope.target_plugin_id, 128)
    {
        return Err(PluginPeerError::Invalid("bad session or plugin id".into()));
    }
    let payload = STANDARD
        .decode(&envelope.payload_base64)
        .map_err(|error| PluginPeerError::Invalid(error.to_string()))?;
    if payload.len() > PLUGIN_PEER_MAX_PAYLOAD_BYTES {
        return Err(PluginPeerError::Invalid("payload too large".into()));
    }
    match envelope.kind {
        PluginPeerKind::Invite => {
            if !valid_token(&envelope.game_id, 128)
                || !envelope.application_type.is_empty()
                || !payload.is_empty()
            {
                return Err(PluginPeerError::Invalid(
                    "invite requires game_id and no application payload".into(),
                ));
            }
        }
        PluginPeerKind::Data => {
            if !envelope.game_id.is_empty()
                || !valid_token(&envelope.application_type, 64)
                || payload.is_empty()
            {
                return Err(PluginPeerError::Invalid(
                    "data requires application type/payload without game_id".into(),
                ));
            }
        }
        PluginPeerKind::Accept | PluginPeerKind::Decline | PluginPeerKind::Close => {
            if !envelope.game_id.is_empty()
                || !envelope.application_type.is_empty()
                || !payload.is_empty()
            {
                return Err(PluginPeerError::Invalid(
                    "control message must not carry application payload".into(),
                ));
            }
        }
    }
    Ok(())
}

#[uniffi::export]
pub fn encode_plugin_peer_envelope(
    envelope: PluginPeerEnvelope,
) -> Result<Vec<u8>, PluginPeerError> {
    validate(&envelope)?;
    serde_json::to_vec(&envelope).map_err(|error| PluginPeerError::Malformed(error.to_string()))
}

/// Строит DM-приглашение первого сообщения. source/target — один и тот же
/// game plugin_id; Android-хост обязан брать его из аутентифицированного
/// установленного плагина, а не из недоверенного ввода.
#[uniffi::export]
pub fn encode_plugin_invite(
    session_id: String,
    plugin_id: String,
    game_id: String,
) -> Result<Vec<u8>, PluginPeerError> {
    encode_plugin_peer_envelope(PluginPeerEnvelope {
        schema_version: PLUGIN_PEER_SCHEMA_VERSION,
        kind: PluginPeerKind::Invite,
        session_id,
        source_plugin_id: plugin_id.clone(),
        target_plugin_id: plugin_id,
        game_id,
        application_type: String::new(),
        payload_base64: String::new(),
    })
}

fn encode_plugin_control(
    kind: PluginPeerKind,
    session_id: String,
    plugin_id: String,
) -> Result<Vec<u8>, PluginPeerError> {
    encode_plugin_peer_envelope(PluginPeerEnvelope {
        schema_version: PLUGIN_PEER_SCHEMA_VERSION,
        kind,
        session_id,
        source_plugin_id: plugin_id.clone(),
        target_plugin_id: plugin_id,
        game_id: String::new(),
        application_type: String::new(),
        payload_base64: String::new(),
    })
}

#[uniffi::export]
pub fn encode_plugin_accept(
    session_id: String,
    plugin_id: String,
) -> Result<Vec<u8>, PluginPeerError> {
    encode_plugin_control(PluginPeerKind::Accept, session_id, plugin_id)
}

#[uniffi::export]
pub fn encode_plugin_decline(
    session_id: String,
    plugin_id: String,
) -> Result<Vec<u8>, PluginPeerError> {
    encode_plugin_control(PluginPeerKind::Decline, session_id, plugin_id)
}

/// Игровое plugin↔plugin сообщение (не видимый текст чата). source/target
/// plugin_id одинаковы и берутся из аутентифицированного контекста хоста.
#[uniffi::export]
pub fn encode_plugin_data(
    session_id: String,
    plugin_id: String,
    application_type: String,
    payload: Vec<u8>,
) -> Result<Vec<u8>, PluginPeerError> {
    encode_plugin_peer_envelope(PluginPeerEnvelope {
        schema_version: PLUGIN_PEER_SCHEMA_VERSION,
        kind: PluginPeerKind::Data,
        session_id,
        source_plugin_id: plugin_id.clone(),
        target_plugin_id: plugin_id,
        game_id: String::new(),
        application_type,
        payload_base64: STANDARD.encode(payload),
    })
}

#[uniffi::export]
pub fn decode_plugin_peer_envelope(bytes: Vec<u8>) -> Result<PluginPeerEnvelope, PluginPeerError> {
    if bytes.len() > PLUGIN_PEER_MAX_PAYLOAD_BYTES + 65_536 {
        return Err(PluginPeerError::Invalid(
            "plugin peer envelope too large".into(),
        ));
    }
    let envelope: PluginPeerEnvelope = serde_json::from_slice(&bytes)
        .map_err(|error| PluginPeerError::Malformed(error.to_string()))?;
    validate(&envelope)?;
    Ok(envelope)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> PluginPeerEnvelope {
        PluginPeerEnvelope {
            schema_version: 1,
            kind: PluginPeerKind::Data,
            session_id: "session-1".into(),
            source_plugin_id: "com.example.chess".into(),
            target_plugin_id: "com.example.chess".into(),
            game_id: String::new(),
            application_type: "chess.move".into(),
            payload_base64: STANDARD.encode(b"e2e4"),
        }
    }

    #[test]
    fn data_roundtrips() {
        let envelope = invite();
        let bytes = encode_plugin_peer_envelope(envelope.clone()).expect("encode");
        assert_eq!(
            decode_plugin_peer_envelope(bytes).expect("decode"),
            envelope
        );
    }

    #[test]
    fn invite_has_game_and_no_text_payload() {
        let mut envelope = invite();
        envelope.kind = PluginPeerKind::Invite;
        envelope.game_id = "chess".into();
        envelope.application_type.clear();
        envelope.payload_base64.clear();
        encode_plugin_peer_envelope(envelope.clone()).expect("invite");
        envelope.payload_base64 = STANDARD.encode(b"hi");
        assert!(encode_plugin_peer_envelope(envelope).is_err());
    }

    #[test]
    fn invite_helper_roundtrips_as_invite() {
        let bytes = encode_plugin_invite(
            "session-1".into(),
            "com.example.chess".into(),
            "chess".into(),
        )
        .expect("invite");
        let envelope = decode_plugin_peer_envelope(bytes).expect("decode");
        assert_eq!(envelope.kind, PluginPeerKind::Invite);
        assert_eq!(envelope.game_id, "chess");
        assert_eq!(envelope.source_plugin_id, envelope.target_plugin_id);
    }

    #[test]
    fn accept_and_decline_helpers_have_control_kind_and_no_payload() {
        let bytes =
            encode_plugin_accept("session-1".into(), "com.example.chess".into()).expect("accept");
        let envelope = decode_plugin_peer_envelope(bytes).expect("decode");
        assert_eq!(envelope.kind, PluginPeerKind::Accept);
        assert!(envelope.payload_base64.is_empty());
        let decline =
            encode_plugin_decline("session-1".into(), "com.example.chess".into()).expect("decline");
        assert_eq!(
            decode_plugin_peer_envelope(decline).expect("decode").kind,
            PluginPeerKind::Decline
        );
    }

    #[test]
    fn data_helper_roundtrips_application_payload() {
        let bytes = encode_plugin_data(
            "session-1".into(),
            "com.example.chess".into(),
            "chess.move".into(),
            b"e2e4".to_vec(),
        )
        .expect("data");
        let envelope = decode_plugin_peer_envelope(bytes).expect("decode");
        assert_eq!(envelope.kind, PluginPeerKind::Data);
        assert_eq!(
            STANDARD.decode(envelope.payload_base64).expect("payload"),
            b"e2e4"
        );
        assert!(encode_plugin_data(
            "session-1".into(),
            "com.example.chess".into(),
            "chess.move".into(),
            Vec::new(),
        )
        .is_err());
    }

    #[test]
    fn rejects_wrong_schema_bad_base64_unknown_and_oversize() {
        let mut envelope = invite();
        envelope.schema_version = 2;
        assert!(encode_plugin_peer_envelope(envelope).is_err());
        let mut envelope = invite();
        envelope.payload_base64 = "not base64".into();
        assert!(encode_plugin_peer_envelope(envelope).is_err());
        let mut envelope = invite();
        envelope.application_type.clear();
        assert!(encode_plugin_peer_envelope(envelope).is_err());
        let mut envelope = invite();
        envelope.payload_base64 = STANDARD.encode(vec![0_u8; PLUGIN_PEER_MAX_PAYLOAD_BYTES + 1]);
        assert!(encode_plugin_peer_envelope(envelope).is_err());
    }

    #[test]
    fn control_messages_have_no_application_data() {
        let mut envelope = invite();
        envelope.kind = PluginPeerKind::Accept;
        assert!(encode_plugin_peer_envelope(envelope).is_err());
    }
}
