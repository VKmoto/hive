//! Message routing: transport selection by priority (spec v2.1).
//!
//! Spec v2.1:
//! - Section 2.1 — transports (BLE, Wi-Fi Direct, Wi-Fi Aware, internet relay);
//! - Section 4.2 — priorities (bulk does not take the air while there are
//!   untransferred high; within a priority, messages go in insertion order);
//! - Section 4.3 — video: file transfer only, Wi-Fi Direct → gateway → cancel
//!   dialog when neither is available;
//! - Section 5.2 — gateway is a dynamic role of any online participant.

use crate::message::Message;
use crate::types::{MessageType, Priority};

/// Available transports for a device (spec section 2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, uniffi::Record)]
pub struct TransportAvailability {
    pub ble: bool,
    pub wifi_direct: bool,
    pub wifi_aware: bool,
    /// There is an active gateway — the participant has internet access
    /// (spec section 5.2).
    pub gateway: bool,
    /// Есть аутентифицированная живая WSS-сессия интернет-релея (этап 5).
    pub internet_wss: bool,
}

/// Reason why a video cannot be sent (spec section 4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VideoBlockedReason {
    /// Neither Wi-Fi Direct nor a gateway is available — offer cancellation
    /// instead of queueing indefinitely.
    NoTransport,
}

/// The result of routing a message to a transport.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Route {
    /// BLE: text, voice, service frames, DM addressing (spec section 2.1).
    Ble,
    /// Wi-Fi Direct: photo, video, short files (spec sections 2.1, 4.3).
    WifiDirect,
    /// Internet relay via a gateway (spec section 5.2).
    Relay,
    /// Прямой аутентифицированный WSS-канал через интернет-релей (этап 5).
    Wss,
    /// Video cannot be sent: no Wi-Fi Direct and no gateway —
    /// offer cancellation instead of queueing indefinitely. The UI shows
    /// a dialog: "Video cannot be sent. Cancel sending?" (spec section 4.3).
    VideoBlocked(VideoBlockedReason),
}

/// Select the transport for a message (spec sections 4.2, 4.3).
///
/// - high priority (text, voice, service frames, game messages) → BLE,
///   fallback to Wi-Fi Direct if BLE unavailable (stage 3: BLE off → Wi-Fi);
/// - photo/video → Wi-Fi Direct, then gateway, otherwise [`Route::VideoBlocked`];
/// - other bulk (photo, file, plugin APK) → Wi-Fi Direct, затем WSS
///   (chunked), иначе BLE fallback (spec section 12.1);
/// - if no transport available → [`Route::VideoBlocked`] for video,
///   [`Route::Ble`] (BLE preferred, caller checks availability) for others.
#[uniffi::export]
pub fn route(message: &Message, availability: &TransportAvailability) -> Route {
    match message.priority {
        Priority::High => {
            // high: BLE preferred; fallback to Wi-Fi Direct if BLE off.
            if availability.ble {
                Route::Ble
            } else if availability.wifi_direct {
                Route::WifiDirect
            } else if availability.internet_wss {
                // Mesh-транспорта нет, но есть живая WSS-сессия.
                Route::Wss
            } else {
                // No transport: return Ble as preferred (caller checks
                // availability and keeps message in queue if unavailable).
                Route::Ble
            }
        }
        Priority::Bulk => match message.message_type {
            MessageType::ShortVideo => {
                if availability.wifi_direct {
                    Route::WifiDirect
                } else if availability.gateway {
                    Route::Relay
                } else {
                    Route::VideoBlocked(VideoBlockedReason::NoTransport)
                }
            }
            _ => {
                // bulk (photo, file): Wi-Fi Direct preferred, затем WSS
                // (большое фото режется на chunked publish), иначе BLE.
                if availability.wifi_direct {
                    Route::WifiDirect
                } else if availability.internet_wss {
                    Route::Wss
                } else {
                    Route::Ble
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Message;

    fn msg(message_type: MessageType) -> Message {
        Message::new(
            "m1".into(),
            "alice".into(),
            "bob".into(),
            message_type,
            vec![0u8; 4],
        )
    }

    #[test]
    fn high_priority_goes_via_ble() {
        let availability = TransportAvailability {
            ble: true,
            ..Default::default()
        };
        assert_eq!(route(&msg(MessageType::Text), &availability), Route::Ble);
        assert_eq!(
            route(&msg(MessageType::GameMove), &availability),
            Route::Ble
        );
    }

    #[test]
    fn high_priority_falls_back_to_wifi_direct_when_ble_off() {
        let availability = TransportAvailability {
            ble: false,
            wifi_direct: true,
            ..Default::default()
        };
        assert_eq!(
            route(&msg(MessageType::Text), &availability),
            Route::WifiDirect
        );
        assert_eq!(
            route(&msg(MessageType::Voice), &availability),
            Route::WifiDirect
        );
    }

    #[test]
    fn high_priority_returns_ble_when_no_transport_available() {
        let availability = TransportAvailability::default();
        // No BLE, no Wi-Fi Direct: route() returns Ble as preferred
        // (caller checks availability and keeps message in queue).
        assert_eq!(route(&msg(MessageType::Text), &availability), Route::Ble);
    }

    #[test]
    fn high_priority_uses_wss_only_when_mesh_unavailable() {
        let only_wss = TransportAvailability {
            internet_wss: true,
            ..Default::default()
        };
        assert_eq!(route(&msg(MessageType::Text), &only_wss), Route::Wss);
        assert_eq!(route(&msg(MessageType::Voice), &only_wss), Route::Wss);
        let mesh_and_wss = TransportAvailability {
            ble: true,
            internet_wss: true,
            ..Default::default()
        };
        assert_eq!(route(&msg(MessageType::Text), &mesh_and_wss), Route::Ble);
    }

    #[test]
    fn video_is_not_routed_to_plain_wss_frames() {
        let only_wss = TransportAvailability {
            internet_wss: true,
            ..Default::default()
        };
        assert_eq!(
            route(&msg(MessageType::ShortVideo), &only_wss),
            Route::VideoBlocked(VideoBlockedReason::NoTransport)
        );
    }

    #[test]
    fn photo_uses_wifi_direct_when_available() {
        let availability = TransportAvailability {
            wifi_direct: true,
            ..Default::default()
        };
        assert_eq!(
            route(&msg(MessageType::Photo), &availability),
            Route::WifiDirect
        );
    }

    #[test]
    fn photo_falls_back_to_ble_without_wifi_direct() {
        let availability = TransportAvailability::default();
        assert_eq!(route(&msg(MessageType::Photo), &availability), Route::Ble);
    }

    #[test]
    fn photo_prefers_wss_over_ble_when_wifi_direct_is_absent() {
        let availability = TransportAvailability {
            ble: true,
            internet_wss: true,
            ..Default::default()
        };
        assert_eq!(route(&msg(MessageType::Photo), &availability), Route::Wss);
        assert_eq!(route(&msg(MessageType::File), &availability), Route::Wss);
    }

    #[test]
    fn video_prefers_wifi_direct() {
        let availability = TransportAvailability {
            wifi_direct: true,
            gateway: true,
            ..Default::default()
        };
        assert_eq!(
            route(&msg(MessageType::ShortVideo), &availability),
            Route::WifiDirect
        );
    }

    #[test]
    fn video_uses_relay_without_wifi_direct_but_with_gateway() {
        let availability = TransportAvailability {
            gateway: true,
            ..Default::default()
        };
        assert_eq!(
            route(&msg(MessageType::ShortVideo), &availability),
            Route::Relay
        );
    }

    #[test]
    fn video_blocked_without_wifi_direct_and_gateway() {
        let availability = TransportAvailability::default();
        assert_eq!(
            route(&msg(MessageType::ShortVideo), &availability),
            Route::VideoBlocked(VideoBlockedReason::NoTransport)
        );
    }
}
