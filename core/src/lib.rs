//! Ядро mesh-мессенджера «Рой» (рабочее наименование: roy).
//!
//! Полная спецификация: `docs/spec-v2.9.md`.
//!
//! Этап 1 (логика ядра): группы и ротация ключей (раздел 3),
//! очередь store-and-forward (раздел 5.1), дедупликация (разделы 2.3, 5.2),
//! маршрутизация по приоритетам и транспортам (разделы 4.2, 4.3).
//! Этап 2: криптография mesh-пакетов AES-GCM (раздел 7), DM, медиа.
//! Хранилище и транспортный слой — этапы 2–4 раздела 11 спецификации.

// uniffi: defines the UniFfiTag scaffolding at the crate root, required by
// all derive macros in this crate (Record, Enum, Object) and #[uniffi::export].
uniffi::setup_scaffolding!();

pub mod crypto;
pub mod dag;
pub mod dedup;
pub mod delivery;
pub mod direct_message;
pub mod groups;
pub mod identity;
pub mod identity_store;
pub mod internet;
pub mod media;
pub mod membership;
pub mod message;
pub mod moderation;
pub mod persistent_queue;
pub mod plugin_manifest;
pub mod plugin_message_store;
pub mod plugin_peer;
pub mod plugin_relationship;
pub mod plugin_session;
pub mod plugin_trust;
pub mod post_quantum;
pub mod queue;
pub mod routing;
pub mod sender_keys;
pub mod storage;
pub mod types;
pub mod vault;
pub mod voice;
pub mod wire;

pub use crypto::{
    decrypt_dm_payload, decrypt_message, decrypt_message_payload, derive_dm_at_rest_key,
    derive_dm_key, derive_group_key, encrypt_dm_payload, encrypt_message, encrypt_message_payload,
    generate_group_epoch_secret, unwrap_group_secret_for_member, wrap_group_secret_for_member,
    CryptoError,
};
pub use dag::{
    build_dag_event, event_id, missing_events, verify_dag_event, DagError, DagEvent, DagEventInput,
    DagEventKind, DagManifest, DagStore,
};
pub use dedup::{Dedup, DedupError};
pub use delivery::{AckKind, DeliveryRegistry, DeliveryRegistryError, RegistryStatus};
pub use direct_message::{DirectMessage, DirectMessageStore, DirectMessageStoreError, PeerSummary};
pub use groups::{
    create_invite, generate_invite_qr, verify_invite, Epoch, Group, GroupInvite, JoinResult,
    KeyRotation, QrError, QrMatrix, INVITE_TTL_SECONDS,
};
pub use identity::{
    build_public_key_exchange_payload_v2, derive_dm_key_ecdh_pair, derive_dm_key_hybrid_pair,
    derive_group_peer_id, derive_shared_secret, generate_identity_keypair,
    parse_public_key_exchange, public_keys_from_identity, IdentityKeyPair, ParsedPublicKeyExchange,
    PublicKeys,
};
pub use identity_store::{IdentityBlobs, IdentityStore, IdentityStoreError, PeerPublicKeys};
pub use internet::{
    pad_internet_frame, parse_wss_endpoint, parse_wss_relay_list, relay_device_id, relay_topic_id,
    sign_diagnostics_upload, sign_relay_auth, unpad_internet_frame, verify_diagnostics_upload,
    verify_relay_auth, wss_keepalive_interval_ms, wss_retry_delay_ms, wss_send_jitter_ms,
    InternetError, RelayAuthProof, WssEndpoint, INTERNET_FRAME_BUCKETS, INTERNET_MAX_FRAME_BYTES,
};
pub use media::{
    build_file_message, build_photo_message, build_video_message, parse_video_payload, MediaError,
    ParsedVideoPayload,
};
pub use membership::{
    decode_membership_payload, decode_membership_vote_payload, encode_membership_payload,
    encode_membership_vote_payload, membership_genesis_payload_for, membership_join_payload_for,
    membership_payload_for, membership_vote_payload_for, MembershipError, MembershipLog,
    MembershipPayload, MembershipState, MembershipVotePayload,
};
pub use message::{
    build_dag_sync_message, build_delivery_ack_message, build_direct_message,
    build_epoch_secret_message, build_reaction_message, build_sender_key_distribution_message,
    build_signed_dag_sync_message, delivery_ack_acked_id, delivery_ack_is_read, parse_dag_sync,
    parse_epoch_secret, parse_reaction, parse_sender_key_distribution, verify_dag_sync_signature,
    DagSyncData, EpochSecretData, EpochSecretInput, Message, ReactionData,
    SenderKeyDistributionData, SenderKeyDistributionInput,
};
pub use moderation::{
    decode_moderation_ban_payload, decode_moderation_mute_payload,
    decode_moderation_request_payload, decode_moderation_unmute_payload,
    decode_moderation_vote_payload, encode_moderation_ban_payload, encode_moderation_mute_payload,
    encode_moderation_request_payload, encode_moderation_unmute_payload,
    encode_moderation_vote_payload, moderation_decision_rule, moderation_mechanism,
    moderation_timeout_ms, removal_ban_duration_ms, select_three_judges, stacked_mute_until,
    ModerationAction, ModerationBanPayload, ModerationCapability, ModerationDecisionRule,
    ModerationDenial, ModerationError, ModerationLedger, ModerationMechanism,
    ModerationMutePayload, ModerationPassedDecision, ModerationRequestPayload,
    ModerationRestriction, ModerationTally, ModerationUnmutePayload, ModerationVoteOutcome,
    ModerationVotePayload,
};
pub use persistent_queue::{PersistentOutbox, QueueStoreError};
pub use plugin_manifest::{
    check_plugin_manifest_compatible, parse_plugin_manifest, PluginCapabilities, PluginManifest,
    PluginManifestError,
};
pub use plugin_message_store::{PluginMessageStore, PluginSessionMessage};
pub use plugin_peer::{
    decode_plugin_peer_envelope, encode_plugin_accept, encode_plugin_data, encode_plugin_decline,
    encode_plugin_invite, encode_plugin_peer_envelope, PluginPeerEnvelope, PluginPeerError,
    PluginPeerKind, PLUGIN_PEER_MAX_PAYLOAD_BYTES, PLUGIN_PEER_SCHEMA_VERSION,
};
pub use plugin_relationship::{plugin_invite_bases, PluginContactEligibility, PluginInviteBasis};
pub use plugin_session::{PluginSessionError, PluginSessionInfo, PluginSessionStore};
pub use plugin_trust::{evaluate_plugin_signing, PluginTrustDecision};
pub use post_quantum::{
    generate_ml_dsa_keypair, generate_ml_kem_keypair, ml_dsa_sign, ml_dsa_verify,
    ml_kem_decapsulate, ml_kem_encapsulate, MlDsaKeyPair, MlKemEncapsulation, MlKemKeyPair,
    PostQuantumError,
};
pub use queue::{default_queue_limits, DropEvent, DropReason, Outbox, QueueLimits};
pub use routing::{route, Route, TransportAvailability, VideoBlockedReason};
pub use sender_keys::{
    decrypt_sender_message, decrypt_with_sender_key, encrypt_sender_message,
    encrypt_with_sender_key, generate_sender_key, unwrap_sender_key_for_member,
    wrap_sender_key_for_member, DecryptSenderMessageInput, EncryptSenderMessageInput,
    SenderKeysError, SenderKeysStore, SenderKeysStoreError, SenderMessageContext,
};
pub use storage::{ChatSummary, Direction, Storage, StorageError, StoredMessage};
pub use types::{DeliveryStatus, ForwardedFrom, GroupId, MessageId, MessageType, PeerId, Priority};
pub use vault::{GroupCredentials, GroupVault, GroupVaultError};
pub use voice::{
    build_voice_message, decode_voice_note, encode_voice_note, VoiceAudio, VoiceError,
};
pub use wire::{decode_message, encode_message, WireFormatError};
