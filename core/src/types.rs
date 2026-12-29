//! Контракты данных спецификации v2.1.

use serde::{Deserialize, Serialize};

/// Идентификатор участника: единый для mesh и интернет-релея (раздел 2.3).
pub type PeerId = String;

/// Идентификатор группы (разделы 2.3, 3).
pub type GroupId = String;

/// Идентификатор сообщения для дедупликации (разделы 2.3, 5.2).
pub type MessageId = String;

/// Приоритеты передачи (раздел 4.2).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, uniffi::Enum,
)]
pub enum Priority {
    /// high: текст, голос, служебные кадры, игровые сообщения.
    High,
    /// bulk: фото, видео, файлы, APK плагинов.
    Bulk,
}

/// Типы сообщений (раздел 4.1). Сериализуется с полем `type` —
/// требования раздела 8 («payload с полем type»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MessageType {
    // Контент (content)
    Text,
    Voice,
    Photo,
    File,
    /// Короткий видеофайл: до 1 минуты, до 50 МБ (раздел 4.3).
    ShortVideo,
    // Служебные (service)
    GroupKeyRotate,
    DeliveryAck,
    Status,
    GameInvite,
    PluginManifestRequest,
    PluginManifest,
    PluginMissing,
    // Игровые (game)
    GameState,
    GameResult,
    GameMove,
    GameResign,
    /// Личное сообщение между участниками (разделы 3, 7). Payload — текст;
    /// шифруется ключом пары отправителя и получателя (раздел 7: «доступ к
    /// чужим DM технически невозможен»). Добавлен в конец списка (wire-правило:
    /// новые варианты не смещают индексы существующих).
    Direct,
    /// Обмен публичными ключами X25519 между участниками (этап 17, MLS).
    /// Payload — 32 байта public_key отправителя. Получатель сохраняет ключ
    /// для вывода DM-секрет via ECDH. Добавлен в конец списка (wire-правило).
    PublicKeyExchange,
    /// Реакция на сообщение (раздел 15.9): эмодзи-отметка участника.
    /// Payload — JSON `{"message_id": id, "emoji": "👍"}`. Добавлен в конец
    /// списка (wire-правило).
    Reaction,
    /// Секрет эпохи группы, доставляемый участнику «звездой» под его
    /// ML-KEM ключ (welcome-звезда, этап B / §24). Payload — упакованный
    /// секрет + метаданные (group_id, epoch) + подпись отправителя.
    /// Добавлен в конец списка (wire-правило).
    EpochSecret,
    /// Синхронизация DAG (этап 16, spec §23.7/§23.9): манифест владения
    /// или досылка событий при анти-entropy. Payload — JSON с манифестом
    /// или списком событий. Добавлен в конец списка (wire-правило).
    DagSync,
    /// Дистрибуция sender key участника (этап 17, spec §23.10 п.3): sender
    /// key, упакованный под ML-KEM общий секрет получателя (звезда).
    /// Payload — JSON с group_id, epoch, sender_peer_id, wrapped_sender_key
    /// и двойной подписью отправителя. Добавлен в конец списка (wire-правило).
    SenderKeyDistribution,
    /// Основной канал «плагин ↔ плагин через Roy»: конверт с адресами
    /// source/target plugin_id, channel, application type и payload. Это не
    /// пользовательская переписка чата; доставляется хостом только нужному
    /// установленному плагину. Добавлен в конец списка (wire-правило).
    PluginPeer,
}

impl MessageType {
    /// Приоритет по умолчанию для типа сообщения (раздел 4.2).
    pub fn default_priority(&self) -> Priority {
        match self {
            Self::Photo | Self::File | Self::ShortVideo => Priority::Bulk,
            _ => Priority::High,
        }
    }
}

/// Лимиты и константы спецификации v2.1.
pub mod limits {
    use std::time::Duration;

    /// 500 сообщений на устройство (раздел 5.1).
    pub const MAX_MESSAGES_PER_DEVICE: usize = 500;
    /// 256 МиБ на устройство (раздел 5.1): вмещает фото/подборки до 50 МиБ
    /// и разумный запас других сообщений в очереди.
    pub const MAX_BYTES_PER_DEVICE: u64 = 256 * 1024 * 1024;
    /// 50 сообщений на одного получателя (раздел 5.1).
    pub const MAX_MESSAGES_PER_RECIPIENT: usize = 50;
    /// TTL очереди отправителя: 7 дней (раздел 5.1).
    pub const SENDER_QUEUE_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
    /// TTL на публичном релее: 72 часа (раздел 5.3).
    pub const RELAY_TTL: Duration = Duration::from_secs(72 * 60 * 60);
    /// Группы до 50 участников (разделы 1.1, 3).
    pub const MAX_GROUP_MEMBERS: usize = 50;
    /// Видео: до 1 минуты (раздел 4.3).
    pub const MAX_VIDEO_DURATION: Duration = Duration::from_secs(60);
    /// Видео: до 50 МБ (раздел 4.3).
    pub const MAX_VIDEO_BYTES: u64 = 50 * 1024 * 1024;
}

/// Метаданные межгрупповой пересылки (раздел 4.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, uniffi::Record)]
pub struct ForwardedFrom {
    pub group_id: GroupId,
    pub message_id: MessageId,
}

/// Статус доставки сообщения (раздел 5.5: подтверждения `delivered_to`).
///
/// Отражает жизненный цикл исходящего сообщения: отправлено → доставлено
/// получателю → прочитано. Используется UI для индикаторов ✓/✓✓ в
/// пузырях сообщений. Входящие сообщения всегда [`DeliveryStatus::Delivered`]
/// (уже доставлены до хранения).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, uniffi::Enum)]
pub enum DeliveryStatus {
    /// В локальной очереди, ещё не передавалось транспорту.
    Queued,
    /// Транспорт сейчас передаёт это сообщение.
    Sending,
    /// Отправлено: транспорт принял сообщение, ожидается DeliveryAck.
    Sent,
    /// Доставлено: получено устройством-получателем (подтверждение `delivered_to`).
    Delivered,
    /// Прочитано: получатель открыл сообщение (подтверждение чтения).
    Read,
    /// Локальная терминальная ошибка: сообщение не удалось отправить или
    /// оно истекло в очереди без подтверждения. Не является wire-статусом.
    Failed,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec_v2_1() {
        assert_eq!(limits::MAX_MESSAGES_PER_DEVICE, 500);
        assert_eq!(limits::MAX_BYTES_PER_DEVICE, 256 * 1024 * 1024);
        assert_eq!(limits::MAX_MESSAGES_PER_RECIPIENT, 50);
        assert_eq!(limits::SENDER_QUEUE_TTL.as_secs(), 7 * 24 * 3600);
        assert_eq!(limits::RELAY_TTL.as_secs(), 72 * 3600);
        assert_eq!(limits::MAX_GROUP_MEMBERS, 50);
        assert_eq!(limits::MAX_VIDEO_DURATION.as_secs(), 60);
        assert_eq!(limits::MAX_VIDEO_BYTES, 50 * 1024 * 1024);
    }

    #[test]
    fn priorities_match_spec() {
        assert_eq!(MessageType::Text.default_priority(), Priority::High);
        assert_eq!(MessageType::Voice.default_priority(), Priority::High);
        assert_eq!(MessageType::GameMove.default_priority(), Priority::High);
        assert_eq!(MessageType::Photo.default_priority(), Priority::Bulk);
        assert_eq!(MessageType::File.default_priority(), Priority::Bulk);
        assert_eq!(MessageType::ShortVideo.default_priority(), Priority::Bulk);
    }

    #[test]
    fn message_type_serializes_with_type_field() {
        let json = serde_json::to_string(&MessageType::GameMove).expect("serialize");
        assert_eq!(json, r#"{"type":"game_move"}"#);
    }
}
