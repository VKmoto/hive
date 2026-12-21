//! РњР°СЂС€СЂСѓС‚РёР·Р°С†РёСЏ: РІС‹Р±РѕСЂ С‚СЂР°РЅСЃРїРѕСЂС‚Р° РґР»СЏ СЃРѕРѕР±С‰РµРЅРёСЏ.
//!
//! РЎРїРµС†РёС„РёРєР°С†РёСЏ v2.1:
//! - СЂР°Р·РґРµР» 2.1 вЂ” С‚СЂР°РЅСЃРїРѕСЂС‚С‹ (BLE, Wi-Fi Direct, Wi-Fi Aware, РёРЅС‚РµСЂРЅРµС‚-СЂРµР»РµР№);
//! - СЂР°Р·РґРµР» 4.2 вЂ” РїСЂРёРѕСЂРёС‚РµС‚С‹ (bulk РЅРµ Р·Р°РЅРёРјР°РµС‚ СЌС„РёСЂ, РїРѕРєР° РµСЃС‚СЊ РЅРµРїРµСЂРµРґР°РЅРЅС‹Рµ high);
//! - СЂР°Р·РґРµР» 4.3 вЂ” РІРёРґРµРѕ: С‚РѕР»СЊРєРѕ С„Р°Р№Р»РѕРІР°СЏ РїРµСЂРµРґР°С‡Р°, Wi-Fi Direct в†’ gateway в†’ РѕС‚РјРµРЅР°;
//! - СЂР°Р·РґРµР» 5.2 вЂ” gateway РєР°Рє РІСЂРµРјРµРЅРЅС‹Р№ СЂРµР»РµР№.

use crate::message::Message;
use crate::types::{MessageType, Priority};

/// Р”РѕСЃС‚СѓРїРЅС‹Рµ С‚СЂР°РЅСЃРїРѕСЂС‚С‹ РЅР° СѓСЃС‚СЂРѕР№СЃС‚РІРµ (СЂР°Р·РґРµР» 2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransportAvailability {
    pub ble: bool,
    pub wifi_direct: bool,
    pub wifi_aware: bool,
    /// Р•СЃС‚СЊ Р»Рё Р°РєС‚РёРІРЅС‹Р№ gateway вЂ” СѓС‡Р°СЃС‚РЅРёРє СЃ РёРЅС‚РµСЂРЅРµС‚РѕРј (СЂР°Р·РґРµР» 5.2).
    pub gateway: bool,
}

/// РџСЂРёС‡РёРЅР°, РїРѕ РєРѕС‚РѕСЂРѕР№ РєРѕСЂРѕС‚РєРѕРµ РІРёРґРµРѕ РЅРµ РјРѕР¶РµС‚ Р±С‹С‚СЊ РѕС‚РїСЂР°РІР»РµРЅРѕ (СЂР°Р·РґРµР» 4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoBlockedReason {
    /// РќРµС‚ РЅРё Wi-Fi Direct, РЅРё gateway вЂ” РїСЂРµРґР»РѕР¶РёС‚СЊ РѕС‚РјРµРЅСѓ РѕС‚РїСЂР°РІРєРё.
    NoTransport,
}

/// Р РµР·СѓР»СЊС‚Р°С‚ РІС‹Р±РѕСЂР° С‚СЂР°РЅСЃРїРѕСЂС‚Р° РґР»СЏ СЃРѕРѕР±С‰РµРЅРёСЏ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// BLE: С‚РµРєСЃС‚, РіРѕР»РѕСЃ, СЃР»СѓР¶РµР±РЅС‹Рµ РєР°РґСЂС‹, DM-Р°РґСЂРµСЃР°С†РёСЏ (СЂР°Р·РґРµР» 2.1).
    Ble,
    /// Wi-Fi Direct: С„РѕС‚Рѕ, С„Р°Р№Р»С‹, РєРѕСЂРѕС‚РєРёРµ РІРёРґРµРѕ (СЂР°Р·РґРµР»С‹ 2.1, 4.3).
    WifiDirect,
    /// РРЅС‚РµСЂРЅРµС‚-СЂРµР»РµР№ С‡РµСЂРµР· gateway (СЂР°Р·РґРµР» 5.2).
    Relay,
    /// Р’РёРґРµРѕ РЅРµР»СЊР·СЏ РѕС‚РїСЂР°РІРёС‚СЊ: РЅРµС‚ Wi-Fi Direct Рё РЅРµС‚ gateway вЂ”
    /// РїРѕРєР°Р·Р°С‚СЊ РґРёР°Р»РѕРі В«Р’РёРґРµРѕ РЅРµ РјРѕР¶РµС‚ Р±С‹С‚СЊ РѕС‚РїСЂР°РІР»РµРЅРѕ. РћС‚РјРµРЅРёС‚СЊ РѕС‚РїСЂР°РІРєСѓ?В»
    /// (СЂР°Р·РґРµР» 4.3).
    VideoBlocked(VideoBlockedReason),
}

/// Р’С‹Р±РёСЂР°РµС‚ С‚СЂР°РЅСЃРїРѕСЂС‚ РґР»СЏ СЃРѕРѕР±С‰РµРЅРёСЏ (СЂР°Р·РґРµР»С‹ 4.2, 4.3).
///
/// - high-РїСЂРёРѕСЂРёС‚РµС‚ (С‚РµРєСЃС‚, РіРѕР»РѕСЃ, СЃР»СѓР¶РµР±РЅС‹Рµ, РёРіСЂРѕРІС‹Рµ) вЂ” BLE;
/// - РєРѕСЂРѕС‚РєРѕРµ РІРёРґРµРѕ вЂ” Wi-Fi Direct, РёРЅР°С‡Рµ gateway, РёРЅР°С‡Рµ [`Route::VideoBlocked`];
/// - РїСЂРѕС‡РёР№ bulk (С„РѕС‚Рѕ, С„Р°Р№Р»С‹, APK РїР»Р°РіРёРЅРѕРІ) вЂ” Wi-Fi Direct, РµСЃР»Рё РґРѕСЃС‚СѓРїРµРЅ,
///   РёРЅР°С‡Рµ BLE РєР°Рє fallback (СЂР°Р·РґРµР» 12.1: В«РїСЂРё РѕС‚СЃСѓС‚СЃС‚РІРёРё вЂ” РєРѕСЂСЂРµРєС‚РЅС‹Р№
///   fallback/РѕС‡РµСЂРµРґСЊВ»).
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

