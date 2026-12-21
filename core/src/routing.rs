//! Маршрутизация: выбор транспорта для сообщения.
//!
//! Спецификация v2.1:
//! - раздел 2.1 — транспорты (BLE, Wi-Fi Direct, Wi-Fi Aware, интернет-релей);
//! - раздел 4.2 — приоритеты (bulk не занимает эфир, пока есть непереданные high);
//! - раздел 4.3 — видео: только файловая передача, Wi-Fi Direct → gateway → отмена;
//! - раздел 5.2 — gateway как временный релей.

use crate::message::Message;
use crate::types::{MessageType, Priority};

/// Доступные транспорты на устройстве (раздел 2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransportAvailability {
    pub ble: bool,
    pub wifi_direct: bool,
    pub wifi_aware: bool,
    /// Есть ли активный gateway — участник с интернетом (раздел 5.2).
    pub gateway: bool,
}

/// Причина, по которой короткое видео не может быть отправлено (раздел 4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoBlockedReason {
    /// Нет ни Wi-Fi Direct, ни gateway — предложить отмену отправки.
    NoTransport,
}

/// Результат выбора транспорта для сообщения.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// BLE: текст, голос, служебные кадры, DM-адресация (раздел 2.1).
    Ble,
    /// Wi-Fi Direct: фото, файлы, короткие видео (разделы 2.1, 4.3).
    WifiDirect,
    /// Интернет-релей через gateway (раздел 5.2).
    Relay,
    /// Видео нельзя отправить: нет Wi-Fi Direct и нет gateway —
    /// показать диалог «Видео не может быть отправлено. Отменить отправку?»
    /// (раздел 4.3).
    VideoBlocked(VideoBlockedReason),
}

/// Выбирает транспорт для сообщения (разделы 4.2, 4.3).
///
/// - high-приоритет (текст, голос, служебные, игровые) — BLE;
/// - короткое видео — Wi-Fi Direct, иначе gateway, иначе [`Route::VideoBlocked`];
/// - прочий bulk (фото, файлы, APK плагинов) — Wi-Fi Direct, если доступен,
///   иначе BLE как fallback (раздел 12.1: «при отсутствии — корректный
///   fallback/очередь»).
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