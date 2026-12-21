//! Очередь store-and-forward отправителя (спецификация v2.1, раздел 5.1).
//!
//! Ограничения по умолчанию (пользователь может уменьшить в настройках):
//! - [`limits::MAX_MESSAGES_PER_DEVICE`] сообщений на устройство;
//! - [`limits::MAX_BYTES_PER_DEVICE`] байт на устройство;
//! - [`limits::MAX_MESSAGES_PER_RECIPIENT`] сообщений на одного получателя.
//!
//! При переполнении применяется `drop_oldest` с явным уведомлением в UI —
//! молчаливое удаление запрещено (раздел 5.1).
//!
//! Передача в эфир (раздел 4.2): bulk не занимает эфир, пока есть
//! непереданные high; внутри приоритета сообщения идут в порядке добавления.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::message::Message;
use crate::types::{limits, PeerId, Priority};

/// Ограничения очереди. Пользователь может уменьшить значения в настройках;
/// увеличение сверх значений спецификации не предусмотрено.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QueueLimits {
    pub max_messages: u64,
    pub max_bytes: u64,
    pub max_per_recipient: u64,
}

impl Default for QueueLimits {
    fn default() -> Self {
        Self {
            max_messages: limits::MAX_MESSAGES_PER_DEVICE as u64,
            max_bytes: limits::MAX_BYTES_PER_DEVICE,
            max_per_recipient: limits::MAX_MESSAGES_PER_RECIPIENT as u64,
        }
    }
}

/// Событие явного удаления из очереди (раздел 5.1). Каждое удаление
/// должно быть показано в UI — молчаливое удаление запрещено.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DropEvent {
    pub message_id: String,
    pub recipient: PeerId,
    pub reason: DropReason,
}

/// Причина удаления сообщения из очереди.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DropReason {
    /// Превышен общий лимит сообщений на устройство.
    MaxMessages,
    /// Превышен общий лимит байт на устройство.
    MaxBytes,
    /// Превышен лимит сообщений на одного получателя.
    PerRecipient,
    /// Истёк TTL очереди отправителя (раздел 5.1: 7 дней).
    Expired,
}

/// Очередь отправителя с ограничением по числу сообщений, байтам и
/// сообщениям на получателя.
#[derive(Debug, uniffi::Object)]
pub struct Outbox {
    limits: QueueLimits,
    messages: VecDeque<(Instant, Message)>,
    total_bytes: u64,
    per_recipient: HashMap<PeerId, usize>,
}

#[uniffi::export]
impl Outbox {
    /// Создаёт очередь с заданными ограничениями.
    #[uniffi::constructor]
    pub fn new(limits: QueueLimits) -> Arc<Self> {
        Arc::new(Self {
            limits,
            messages: VecDeque::new(),
            total_bytes: 0,
            per_recipient: HashMap::new(),
        })
    }

    /// Добавляет сообщение в конец очереди.
    ///
    /// Возвращает события `drop_oldest`, произошедшие при добавлении
    /// (пустой список, если переполнения не было).
    pub fn push(&mut self, message: Message) -> Vec<DropEvent> {
        let mut dropped = Vec::new();
        self.total_bytes += message.size_bytes;
        *self
            .per_recipient
            .entry(message.recipient.clone())
            .or_insert(0) += 1;
        self.messages.push_back((Instant::now(), message));
        self.enforce(&mut dropped);
        dropped
    }

    /// Следующее сообщение для передачи (peek): сначала high, затем bulk;
    /// внутри приоритета — в порядке добавления (раздел 4.2).
    pub fn next_to_send(&self) -> Option<Message> {
        self.messages
            .iter()
            .find(|(_, m)| m.priority == Priority::High)
            .or_else(|| self.messages.iter().next())
            .map(|(_, m)| m.clone())
    }

    /// Забирает следующее сообщение для передачи и удаляет его из очереди.
    /// Порядок тот же, что у [`Outbox::next_to_send`].
    pub fn pop_next(&mut self) -> Option<Message> {
        let idx = self
            .messages
            .iter()
            .position(|(_, m)| m.priority == Priority::High)
            .or_else(|| (!self.messages.is_empty()).then_some(0))?;
        let (_, message) = self.messages.remove(idx).expect("idx из позиции");
        self.total_bytes = self.total_bytes.saturating_sub(message.size_bytes);
        self.decrement_recipient(&message.recipient);
        Some(message)
    }

    /// Количество сообщений в очереди.
    pub fn len(&self) -> u64 {
        self.messages.len() as u64
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Суммарный размер очереди в байтах.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Сообщения в порядке добавления (копия — для uniffi-границы).
    pub fn messages(&self) -> Vec<Message> {
        self.messages.iter().map(|(_, m)| m.clone()).collect()
    }

    /// Удаляет сообщения с истёкшим TTL, принимая [`Duration`] (универсальный
    /// тип uniffi). Молчаливое удаление запрещено: каждое удаление — событие.
    pub fn drop_expired(&mut self, elapsed: Duration) -> Vec<DropEvent> {
        self.drop_expired_at(Instant::now() - elapsed)
    }
}

impl Outbox {
    /// Тестовый конструктор без uniffi-обёртки: возвращает `Self` (не `Arc`),
    /// чтобы unit-тесты и proptest работали с обычным владением.
    #[cfg(test)]
    fn new_for_test(limits: QueueLimits) -> Self {
        Self {
            limits,
            messages: VecDeque::new(),
            total_bytes: 0,
            per_recipient: HashMap::new(),
        }
    }

    /// Приводит очередь к допустимому состоянию, удаляя самые старые
    /// сообщения и собирая события для UI.
    fn enforce(&mut self, dropped: &mut Vec<DropEvent>) {
        while (self.messages.len() as u64) > self.limits.max_messages {
            self.drop_oldest(dropped, DropReason::MaxMessages);
        }
        while self.total_bytes > self.limits.max_bytes {
            self.drop_oldest(dropped, DropReason::MaxBytes);
        }

        // Лимит на получателя: удаляем самые старые сообщения сверх лимита.
        let over_limit: Vec<PeerId> = self
            .per_recipient
            .iter()
            .filter(|(_, count)| **count > self.limits.max_per_recipient as usize)
            .map(|(peer, _)| peer.clone())
            .collect();
        for peer in over_limit {
            while self.per_recipient.get(&peer).copied().unwrap_or(0)
                > self.limits.max_per_recipient as usize
            {
                if !self.drop_oldest_for(&peer, dropped, DropReason::PerRecipient) {
                    break;
                }
            }
        }
    }

    /// Удаляет сообщения с истёкшим TTL (раздел 5.1: 7 дней) по абсолютному
    /// времени. Используется внутренне и в тестах с [`Instant`].
    fn drop_expired_at(&mut self, now: Instant) -> Vec<DropEvent> {
        let mut dropped = Vec::new();
        while let Some((queued_at, _)) = self.messages.front() {
            if now.duration_since(*queued_at) <= limits::SENDER_QUEUE_TTL {
                break;
            }
            let (_, message) = self.messages.pop_front().expect("проверено front");
            self.record_drop(message, DropReason::Expired, &mut dropped);
        }
        dropped
    }

    /// Удаляет самое старое сообщение очереди (глобально).
    fn drop_oldest(&mut self, dropped: &mut Vec<DropEvent>, reason: DropReason) -> bool {
        match self.messages.pop_front() {
            None => false,
            Some((_, message)) => {
                self.record_drop(message, reason, dropped);
                true
            }
        }
    }

    /// Удаляет самое старое сообщение конкретного получателя.
    fn drop_oldest_for(
        &mut self,
        peer: &PeerId,
        dropped: &mut Vec<DropEvent>,
        reason: DropReason,
    ) -> bool {
        let Some(idx) = self.messages.iter().position(|(_, m)| &m.recipient == peer) else {
            return false;
        };
        let (_, message) = self.messages.remove(idx).expect("idx из позиции");
        self.record_drop(message, reason, dropped);
        true
    }

    /// Учитывает удаление: байты, счётчик получателя и событие для UI.
    fn record_drop(&mut self, message: Message, reason: DropReason, dropped: &mut Vec<DropEvent>) {
        self.total_bytes = self.total_bytes.saturating_sub(message.size_bytes);
        self.decrement_recipient(&message.recipient);
        dropped.push(DropEvent {
            message_id: message.id,
            recipient: message.recipient,
            reason,
        });
    }

    fn decrement_recipient(&mut self, peer: &PeerId) {
        if let Some(count) = self.per_recipient.get_mut(peer) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.per_recipient.remove(peer);
            }
        }
    }
}

impl Default for Outbox {
    fn default() -> Self {
        Self {
            limits: QueueLimits::default(),
            messages: VecDeque::new(),
            total_bytes: 0,
            per_recipient: HashMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::message::Message;
    use crate::types::{MessageType, Priority};

    fn text(id: &str, recipient: &str, bytes: usize) -> Message {
        Message::new(
            id.into(),
            "alice".into(),
            recipient.into(),
            MessageType::Text,
            vec![0u8; bytes],
        )
    }

    fn with_priority(message: Message, priority: Priority) -> Message {
        let mut message = message;
        message.priority = priority;
        message
    }

    #[test]
    fn push_and_len() {
        let mut outbox = Outbox::default();
        assert!(outbox.is_empty());
        outbox.push(text("m1", "bob", 10));
        assert_eq!(outbox.len(), 1);
        assert_eq!(outbox.total_bytes(), 10);
    }

    #[test]
    fn drop_oldest_when_max_messages_exceeded() {
        let limits = QueueLimits {
            max_messages: 2,
            max_bytes: u64::MAX,
            max_per_recipient: u64::MAX,
        };
        let mut outbox = Outbox::new_for_test(limits);
        outbox.push(text("m1", "bob", 1));
        outbox.push(text("m2", "bob", 1));
        let dropped = outbox.push(text("m3", "bob", 1));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "m1");
        assert_eq!(dropped[0].reason, DropReason::MaxMessages);
        assert_eq!(outbox.len(), 2);
    }

    #[test]
    fn drop_oldest_when_max_bytes_exceeded() {
        let limits = QueueLimits {
            max_messages: u64::MAX,
            max_bytes: 15,
            max_per_recipient: u64::MAX,
        };
        let mut outbox = Outbox::new_for_test(limits);
        outbox.push(text("m1", "bob", 1));
        // Лимит 15 байт: при добавлении m2 (ещё 10 байт) сумма 20 > 15 —
        // очередь удаляет самое старое сообщение m1.
        let dropped = outbox.push(text("m2", "bob", 10));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "m1");
        assert_eq!(dropped[0].reason, DropReason::MaxBytes);
        assert_eq!(outbox.len(), 1);
        assert!(outbox.total_bytes() <= 15);
    }

    #[test]
    fn drop_oldest_when_per_recipient_exceeded() {
        let limits = QueueLimits {
            max_messages: u64::MAX,
            max_bytes: u64::MAX,
            max_per_recipient: 1,
        };
        let mut outbox = Outbox::new_for_test(limits);
        outbox.push(text("m1", "bob", 1));
        outbox.push(text("m2", "carol", 1));
        let dropped = outbox.push(text("m3", "bob", 1));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "m1");
        assert_eq!(dropped[0].reason, DropReason::PerRecipient);
        assert_eq!(outbox.len(), 2);
    }

    #[test]
    fn pop_next_prefers_high_then_fifo() {
        let mut outbox = Outbox::default();
        outbox.push(with_priority(text("h1", "bob", 1), Priority::High));
        outbox.push(with_priority(text("b1", "bob", 1), Priority::Bulk));
        outbox.push(with_priority(text("h2", "bob", 1), Priority::High));
        outbox.push(with_priority(text("b2", "bob", 1), Priority::Bulk));
        assert_eq!(outbox.pop_next().unwrap().id, "h1");
        assert_eq!(outbox.pop_next().unwrap().id, "h2");
        assert_eq!(outbox.pop_next().unwrap().id, "b1");
        assert_eq!(outbox.pop_next().unwrap().id, "b2");
    }

    #[test]
    fn message_larger_than_byte_limit_is_dropped_with_event() {
        let limits = QueueLimits {
            max_messages: u64::MAX,
            max_bytes: 5,
            max_per_recipient: u64::MAX,
        };
        let mut outbox = Outbox::new_for_test(limits);
        let dropped = outbox.push(text("big", "bob", 100));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "big");
        assert!(outbox.is_empty());
    }

    #[test]
    fn expired_messages_are_dropped_with_event() {
        let mut outbox = Outbox::default();
        outbox.push(text("m1", "bob", 1));
        outbox.push(text("m2", "bob", 1));
        // TTL ещё не истёк — удалений нет.
        assert!(outbox.drop_expired(Duration::ZERO).is_empty());
        assert_eq!(outbox.len(), 2);
        // Через 8 дней очередь считается просроченной: оба сообщения
        // удалены с явными событиями (молчаливое удаление запрещено).
        let dropped = outbox.drop_expired(Duration::from_secs(8 * 24 * 3600));
        assert_eq!(dropped.len(), 2);
        assert!(dropped.iter().all(|d| d.reason == DropReason::Expired));
        assert!(outbox.is_empty());
    }

    #[test]
    fn drop_expired_keeps_fresh_messages() {
        let mut outbox = Outbox::default();
        outbox.push(text("m1", "bob", 1));
        // Небольшой сдвиг времени — сообщения ещё свежее TTL.
        let dropped = outbox.drop_expired(Duration::from_secs(60));
        assert!(dropped.is_empty());
        assert_eq!(outbox.len(), 1);
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use crate::message::Message;
    use crate::types::{MessageType, Priority};
    use proptest::prelude::*;

    proptest! {
        /// После любого набора push очередь соблюдает все три ограничения,
        /// а каждое удаление явно учтено (молчаливое удаление запрещено).
        #[test]
        fn outbox_respects_limits_and_reports_drops(
            max_messages in 1..60u64,
            max_bytes in 1..20_000u64,
            max_per_recipient in 1..30u64,
            pushes in proptest::collection::vec(
                ("[a-f0-9]{4,10}", "[a-f0-9]{2,6}", 1..800usize),
                0..250,
            ),
        ) {
            let limits = QueueLimits {
                max_messages,
                max_bytes,
                max_per_recipient,
            };
            let mut outbox = Outbox::new_for_test(limits.clone());
            let mut dropped = 0u64;
            let total = pushes.len();

            for (id, recipient, bytes) in pushes {
                let message = Message::new(
                    id,
                    "alice".into(),
                    recipient,
                    MessageType::Text,
                    vec![0u8; bytes],
                );
                let events = outbox.push(message);
                dropped += events.len() as u64;

                prop_assert!(outbox.len() <= limits.max_messages);
                prop_assert!(outbox.total_bytes() <= limits.max_bytes);

                let mut per_recipient: std::collections::HashMap<String, usize> =
                    std::collections::HashMap::new();
                for message in outbox.messages() {
                    *per_recipient.entry(message.recipient.clone()).or_insert(0) += 1;
                }
                for (_, count) in per_recipient {
                    prop_assert!(count <= limits.max_per_recipient as usize);
                }
            }

            // Молчаливое удаление запрещено: после всех push каждое
            // сообщение учтено — либо в очереди, либо в удалениях.
            prop_assert_eq!(outbox.len() as usize + dropped as usize, total);
        }

        /// Передача забирает сначала все high, затем bulk; внутри
        /// приоритета порядок добавления сохраняется (раздел 4.2).
        #[test]
        fn pop_next_returns_high_first_then_fifo(
            indices in proptest::collection::vec(0u8..2, 1..40),
        ) {
            let mut outbox = Outbox::default();
            let mut high_ids = Vec::new();
            let mut bulk_ids = Vec::new();

            for (i, &idx) in indices.iter().enumerate() {
                let priority = if idx == 0 { Priority::High } else { Priority::Bulk };
                let id = format!("m{i}");
                let message = with_priority(text(id.clone(), "bob", 1), priority);
                if priority == Priority::High {
                    high_ids.push(id);
                } else {
                    bulk_ids.push(id);
                }
                outbox.push(message);
            }

            let mut popped = Vec::new();
            while let Some(message) = outbox.pop_next() {
                popped.push(message.id);
            }

            let mut expected = high_ids;
            expected.extend(bulk_ids);
            prop_assert_eq!(popped, expected);
        }
    }

    fn text(id: String, recipient: &str, bytes: usize) -> Message {
        Message::new(
            id,
            "alice".into(),
            recipient.into(),
            MessageType::Text,
            vec![0u8; bytes],
        )
    }

    fn with_priority(message: Message, priority: Priority) -> Message {
        let mut message = message;
        message.priority = priority;
        message
    }
}
