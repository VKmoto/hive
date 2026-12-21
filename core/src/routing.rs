//! Р СљР В°РЎР‚РЎв‚¬РЎР‚РЎС“РЎвЂљР С‘Р В·Р В°РЎвЂ Р С‘РЎРЏ: Р Р†РЎвЂ№Р В±Р С•РЎР‚ РЎвЂљРЎР‚Р В°Р Р…РЎРѓР С—Р С•РЎР‚РЎвЂљР В° Р Т‘Р В»РЎРЏ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ.
//!
//! Р РЋР С—Р ВµРЎвЂ Р С‘РЎвЂћР С‘Р С”Р В°РЎвЂ Р С‘РЎРЏ v2.1:
//! - РЎР‚Р В°Р В·Р Т‘Р ВµР В» 2.1 РІР‚вЂќ РЎвЂљРЎР‚Р В°Р Р…РЎРѓР С—Р С•РЎР‚РЎвЂљРЎвЂ№ (BLE, Wi-Fi Direct, Wi-Fi Aware, Р С‘Р Р…РЎвЂљР ВµРЎР‚Р Р…Р ВµРЎвЂљ-РЎР‚Р ВµР В»Р ВµР в„–);
//! - РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.2 РІР‚вЂќ Р С—РЎР‚Р С‘Р С•РЎР‚Р С‘РЎвЂљР ВµРЎвЂљРЎвЂ№ (bulk Р Р…Р Вµ Р В·Р В°Р Р…Р С‘Р СР В°Р ВµРЎвЂљ РЎРЊРЎвЂћР С‘РЎР‚, Р С—Р С•Р С”Р В° Р ВµРЎРѓРЎвЂљРЎРЉ Р Р…Р ВµР С—Р ВµРЎР‚Р ВµР Т‘Р В°Р Р…Р Р…РЎвЂ№Р Вµ high);
//! - РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.3 РІР‚вЂќ Р Р†Р С‘Р Т‘Р ВµР С•: РЎвЂљР С•Р В»РЎРЉР С”Р С• РЎвЂћР В°Р в„–Р В»Р С•Р Р†Р В°РЎРЏ Р С—Р ВµРЎР‚Р ВµР Т‘Р В°РЎвЂЎР В°, Wi-Fi Direct РІвЂ вЂ™ gateway РІвЂ вЂ™ Р С•РЎвЂљР СР ВµР Р…Р В°;
//! - РЎР‚Р В°Р В·Р Т‘Р ВµР В» 5.2 РІР‚вЂќ gateway Р С”Р В°Р С” Р Р†РЎР‚Р ВµР СР ВµР Р…Р Р…РЎвЂ№Р в„– РЎР‚Р ВµР В»Р ВµР в„–.

use crate::message::Message;
use crate::types::{MessageType, Priority};

/// Р вЂќР С•РЎРѓРЎвЂљРЎС“Р С—Р Р…РЎвЂ№Р Вµ РЎвЂљРЎР‚Р В°Р Р…РЎРѓР С—Р С•РЎР‚РЎвЂљРЎвЂ№ Р Р…Р В° РЎС“РЎРѓРЎвЂљРЎР‚Р С•Р в„–РЎРѓРЎвЂљР Р†Р Вµ (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransportAvailability {
    pub ble: bool,
    pub wifi_direct: bool,
    pub wifi_aware: bool,
    /// Р вЂўРЎРѓРЎвЂљРЎРЉ Р В»Р С‘ Р В°Р С”РЎвЂљР С‘Р Р†Р Р…РЎвЂ№Р в„– gateway РІР‚вЂќ РЎС“РЎвЂЎР В°РЎРѓРЎвЂљР Р…Р С‘Р С” РЎРѓ Р С‘Р Р…РЎвЂљР ВµРЎР‚Р Р…Р ВµРЎвЂљР С•Р С (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 5.2).
    pub gateway: bool,
}

/// Р СџРЎР‚Р С‘РЎвЂЎР С‘Р Р…Р В°, Р С—Р С• Р С”Р С•РЎвЂљР С•РЎР‚Р С•Р в„– Р С”Р С•РЎР‚Р С•РЎвЂљР С”Р С•Р Вµ Р Р†Р С‘Р Т‘Р ВµР С• Р Р…Р Вµ Р СР С•Р В¶Р ВµРЎвЂљ Р В±РЎвЂ№РЎвЂљРЎРЉ Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р В»Р ВµР Р…Р С• (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoBlockedReason {
    /// Р СњР ВµРЎвЂљ Р Р…Р С‘ Wi-Fi Direct, Р Р…Р С‘ gateway РІР‚вЂќ Р С—РЎР‚Р ВµР Т‘Р В»Р С•Р В¶Р С‘РЎвЂљРЎРЉ Р С•РЎвЂљР СР ВµР Р…РЎС“ Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р С”Р С‘.
    NoTransport,
}

/// Р В Р ВµР В·РЎС“Р В»РЎРЉРЎвЂљР В°РЎвЂљ Р Р†РЎвЂ№Р В±Р С•РЎР‚Р В° РЎвЂљРЎР‚Р В°Р Р…РЎРѓР С—Р С•РЎР‚РЎвЂљР В° Р Т‘Р В»РЎРЏ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// BLE: РЎвЂљР ВµР С”РЎРѓРЎвЂљ, Р С–Р С•Р В»Р С•РЎРѓ, РЎРѓР В»РЎС“Р В¶Р ВµР В±Р Р…РЎвЂ№Р Вµ Р С”Р В°Р Т‘РЎР‚РЎвЂ№, DM-Р В°Р Т‘РЎР‚Р ВµРЎРѓР В°РЎвЂ Р С‘РЎРЏ (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 2.1).
    Ble,
    /// Wi-Fi Direct: РЎвЂћР С•РЎвЂљР С•, РЎвЂћР В°Р в„–Р В»РЎвЂ№, Р С”Р С•РЎР‚Р С•РЎвЂљР С”Р С‘Р Вµ Р Р†Р С‘Р Т‘Р ВµР С• (РЎР‚Р В°Р В·Р Т‘Р ВµР В»РЎвЂ№ 2.1, 4.3).
    WifiDirect,
    /// Р ВР Р…РЎвЂљР ВµРЎР‚Р Р…Р ВµРЎвЂљ-РЎР‚Р ВµР В»Р ВµР в„– РЎвЂЎР ВµРЎР‚Р ВµР В· gateway (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 5.2).
    Relay,
    /// Р вЂ™Р С‘Р Т‘Р ВµР С• Р Р…Р ВµР В»РЎРЉР В·РЎРЏ Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р С‘РЎвЂљРЎРЉ: Р Р…Р ВµРЎвЂљ Wi-Fi Direct Р С‘ Р Р…Р ВµРЎвЂљ gateway РІР‚вЂќ
    /// Р С—Р С•Р С”Р В°Р В·Р В°РЎвЂљРЎРЉ Р Т‘Р С‘Р В°Р В»Р С•Р С– Р’В«Р вЂ™Р С‘Р Т‘Р ВµР С• Р Р…Р Вµ Р СР С•Р В¶Р ВµРЎвЂљ Р В±РЎвЂ№РЎвЂљРЎРЉ Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р В»Р ВµР Р…Р С•. Р С›РЎвЂљР СР ВµР Р…Р С‘РЎвЂљРЎРЉ Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р С”РЎС“?Р’В»
    /// (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.3).
    VideoBlocked(VideoBlockedReason),
}

/// Р вЂ™РЎвЂ№Р В±Р С‘РЎР‚Р В°Р ВµРЎвЂљ РЎвЂљРЎР‚Р В°Р Р…РЎРѓР С—Р С•РЎР‚РЎвЂљ Р Т‘Р В»РЎРЏ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ (РЎР‚Р В°Р В·Р Т‘Р ВµР В»РЎвЂ№ 4.2, 4.3).
///
/// - high-Р С—РЎР‚Р С‘Р С•РЎР‚Р С‘РЎвЂљР ВµРЎвЂљ (РЎвЂљР ВµР С”РЎРѓРЎвЂљ, Р С–Р С•Р В»Р С•РЎРѓ, РЎРѓР В»РЎС“Р В¶Р ВµР В±Р Р…РЎвЂ№Р Вµ, Р С‘Р С–РЎР‚Р С•Р Р†РЎвЂ№Р Вµ) РІР‚вЂќ BLE;
/// - Р С”Р С•РЎР‚Р С•РЎвЂљР С”Р С•Р Вµ Р Р†Р С‘Р Т‘Р ВµР С• РІР‚вЂќ Wi-Fi Direct, Р С‘Р Р…Р В°РЎвЂЎР Вµ gateway, Р С‘Р Р…Р В°РЎвЂЎР Вµ [`Route::VideoBlocked`];
/// - Р С—РЎР‚Р С•РЎвЂЎР С‘Р в„– bulk (РЎвЂћР С•РЎвЂљР С•, РЎвЂћР В°Р в„–Р В»РЎвЂ№, APK Р С—Р В»Р В°Р С–Р С‘Р Р…Р С•Р Р†) РІР‚вЂќ Wi-Fi Direct, Р ВµРЎРѓР В»Р С‘ Р Т‘Р С•РЎРѓРЎвЂљРЎС“Р С—Р ВµР Р…,
///   Р С‘Р Р…Р В°РЎвЂЎР Вµ BLE Р С”Р В°Р С” fallback (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 12.1: Р’В«Р С—РЎР‚Р С‘ Р С•РЎвЂљРЎРѓРЎС“РЎвЂљРЎРѓРЎвЂљР Р†Р С‘Р С‘ РІР‚вЂќ Р С”Р С•РЎР‚РЎР‚Р ВµР С”РЎвЂљР Р…РЎвЂ№Р в„–
///   fallback/Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘РЎРЉР’В»).
pub fn route(message: &Message, availability: &TransportAvailability) -> Route {
    match message.priority {
        Priority::High => Route::Ble,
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
                if availability.wifi_direct {
                    Route::WifiDirect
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
        let availability = TransportAvailability::default();
        assert_eq!(route(&msg(MessageType::Text), &availability), Route::Ble);
        assert_eq!(
            route(&msg(MessageType::GameMove), &availability),
            Route::Ble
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
