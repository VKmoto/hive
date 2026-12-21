//! РћС‡РµСЂРµРґСЊ store-and-forward РѕС‚РїСЂР°РІРёС‚РµР»СЏ (СЃРїРµС†РёС„РёРєР°С†РёСЏ v2.1, СЂР°Р·РґРµР» 5.1).
//!
//! РћРіСЂР°РЅРёС‡РµРЅРёСЏ РїРѕ СѓРјРѕР»С‡Р°РЅРёСЋ (РїРѕР»СЊР·РѕРІР°С‚РµР»СЊ РјРѕР¶РµС‚ СѓРјРµРЅСЊС€РёС‚СЊ РІ РЅР°СЃС‚СЂРѕР№РєР°С…):
//! - [`limits::MAX_MESSAGES_PER_DEVICE`] СЃРѕРѕР±С‰РµРЅРёР№ РЅР° СѓСЃС‚СЂРѕР№СЃС‚РІРѕ;
//! - [`limits::MAX_BYTES_PER_DEVICE`] Р±Р°Р№С‚ РЅР° СѓСЃС‚СЂРѕР№СЃС‚РІРѕ;
//! - [`limits::MAX_MESSAGES_PER_RECIPIENT`] СЃРѕРѕР±С‰РµРЅРёР№ РЅР° РѕРґРЅРѕРіРѕ РїРѕР»СѓС‡Р°С‚РµР»СЏ.
//!
//! РџСЂРё РїРµСЂРµРїРѕР»РЅРµРЅРёРё РїСЂРёРјРµРЅСЏРµС‚СЃСЏ `drop_oldest` СЃ СЏРІРЅС‹Рј СѓРІРµРґРѕРјР»РµРЅРёРµРј РІ UI вЂ”
//! РјРѕР»С‡Р°Р»РёРІРѕРµ СѓРґР°Р»РµРЅРёРµ Р·Р°РїСЂРµС‰РµРЅРѕ (СЂР°Р·РґРµР» 5.1).
//!
//! РџРµСЂРµРґР°С‡Р° РІ СЌС„РёСЂ (СЂР°Р·РґРµР» 4.2): bulk РЅРµ Р·Р°РЅРёРјР°РµС‚ СЌС„РёСЂ, РїРѕРєР° РµСЃС‚СЊ
//! РЅРµРїРµСЂРµРґР°РЅРЅС‹Рµ high; РІРЅСѓС‚СЂРё РїСЂРёРѕСЂРёС‚РµС‚Р° СЃРѕРѕР±С‰РµРЅРёСЏ РёРґСѓС‚ РІ РїРѕСЂСЏРґРєРµ РґРѕР±Р°РІР»РµРЅРёСЏ.

use std::collections::{HashMap, VecDeque};

use crate::message::Message;
use crate::types::{limits, PeerId, Priority};

/// РћРіСЂР°РЅРёС‡РµРЅРёСЏ РѕС‡РµСЂРµРґРё. РџРѕР»СЊР·РѕРІР°С‚РµР»СЊ РјРѕР¶РµС‚ СѓРјРµРЅСЊС€РёС‚СЊ Р·РЅР°С‡РµРЅРёСЏ РІ РЅР°СЃС‚СЂРѕР№РєР°С…;
/// СѓРІРµР»РёС‡РµРЅРёРµ СЃРІРµСЂС… Р·РЅР°С‡РµРЅРёР№ СЃРїРµС†РёС„РёРєР°С†РёРё РЅРµ РїСЂРµРґСѓСЃРјРѕС‚СЂРµРЅРѕ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueLimits {
    pub max_messages: usize,
    pub max_bytes: u64,
    pub max_per_recipient: usize,
}

impl Default for QueueLimits {
    fn default() -> Self {
        Self {
            max_messages: limits::MAX_MESSAGES_PER_DEVICE,
            max_bytes: limits::MAX_BYTES_PER_DEVICE,
            max_per_recipient: limits::MAX_MESSAGES_PER_RECIPIENT,
        }
    }
}

/// РЎРѕР±С‹С‚РёРµ СЏРІРЅРѕРіРѕ СѓРґР°Р»РµРЅРёСЏ РёР· РѕС‡РµСЂРµРґРё (СЂР°Р·РґРµР» 5.1). РљР°Р¶РґРѕРµ СѓРґР°Р»РµРЅРёРµ
/// РґРѕР»Р¶РЅРѕ Р±С‹С‚СЊ РїРѕРєР°Р·Р°РЅРѕ РІ UI вЂ” РјРѕР»С‡Р°Р»РёРІРѕРµ СѓРґР°Р»РµРЅРёРµ Р·Р°РїСЂРµС‰РµРЅРѕ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropEvent {
    pub message_id: String,
    pub recipient: PeerId,
    pub reason: DropReason,
}

/// РџСЂРёС‡РёРЅР° СѓРґР°Р»РµРЅРёСЏ СЃРѕРѕР±С‰РµРЅРёСЏ РёР· РѕС‡РµСЂРµРґРё.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    /// РџСЂРµРІС‹С€РµРЅ РѕР±С‰РёР№ Р»РёРјРёС‚ СЃРѕРѕР±С‰РµРЅРёР№ РЅР° СѓСЃС‚СЂРѕР№СЃС‚РІРѕ.
    MaxMessages,
    /// РџСЂРµРІС‹С€РµРЅ РѕР±С‰РёР№ Р»РёРјРёС‚ Р±Р°Р№С‚ РЅР° СѓСЃС‚СЂРѕР№СЃС‚РІРѕ.
    MaxBytes,
    /// РџСЂРµРІС‹С€РµРЅ Р»РёРјРёС‚ СЃРѕРѕР±С‰РµРЅРёР№ РЅР° РѕРґРЅРѕРіРѕ РїРѕР»СѓС‡Р°С‚РµР»СЏ.
    PerRecipient,
}

/// РћС‡РµСЂРµРґСЊ РѕС‚РїСЂР°РІРёС‚РµР»СЏ СЃ РѕРіСЂР°РЅРёС‡РµРЅРёРµРј РїРѕ С‡РёСЃР»Сѓ СЃРѕРѕР±С‰РµРЅРёР№, Р±Р°Р№С‚Р°Рј Рё
/// СЃРѕРѕР±С‰РµРЅРёСЏРј РЅР° РїРѕР»СѓС‡Р°С‚РµР»СЏ.
#[derive(Debug)]
pub struct Outbox {
    limits: QueueLimits,
    messages: VecDeque<Message>,
    total_bytes: u64,
    per_recipient: HashMap<PeerId, usize>,
}

impl Outbox {
    /// РЎРѕР·РґР°С‘С‚ РѕС‡РµСЂРµРґСЊ СЃ Р·Р°РґР°РЅРЅС‹РјРё РѕРіСЂР°РЅРёС‡РµРЅРёСЏРјРё.
    pub fn new(limits: QueueLimits) -> Self {
        Self {
            limits,
            messages: VecDeque::new(),
            total_bytes: 0,
            per_recipient: HashMap::new(),
        }
    }

    /// Р”РѕР±Р°РІР»СЏРµС‚ СЃРѕРѕР±С‰РµРЅРёРµ РІ РєРѕРЅРµС† РѕС‡РµСЂРµРґРё.
    ///
    /// Р’РѕР·РІСЂР°С‰Р°РµС‚ СЃРѕР±С‹С‚РёСЏ `drop_oldest`, РїСЂРѕРёР·РѕС€РµРґС€РёРµ РїСЂРё РґРѕР±Р°РІР»РµРЅРёРё
    /// (РїСѓСЃС‚РѕР№ СЃРїРёСЃРѕРє, РµСЃР»Рё РїРµСЂРµРїРѕР»РЅРµРЅРёСЏ РЅРµ Р±С‹Р»Рѕ).
    pub fn push(&mut self, message: Message) -> Vec<DropEvent> {
        let mut dropped = Vec::new();
        self.total_bytes += message.size_bytes;
        *self
            .per_recipient
            .entry(message.recipient.clone())
            .or_insert(0) += 1;
        self.messages.push_back(message);
        self.enforce(&mut dropped);
        dropped
    }

    /// РЎР»РµРґСѓСЋС‰РµРµ СЃРѕРѕР±С‰РµРЅРёРµ РґР»СЏ РїРµСЂРµРґР°С‡Рё (peek): СЃРЅР°С‡Р°Р»Р° high, Р·Р°С‚РµРј bulk;
    /// РІРЅСѓС‚СЂРё РїСЂРёРѕСЂРёС‚РµС‚Р° вЂ” РІ РїРѕСЂСЏРґРєРµ РґРѕР±Р°РІР»РµРЅРёСЏ (СЂР°Р·РґРµР» 4.2).
    pub fn next(&self) -> Option<&Message> {
        self.messages
            .iter()
            .find(|m| m.priority == Priority::High)
            .or_else(|| self.messages.iter().next())
    }

    /// Р—Р°Р±РёСЂР°РµС‚ СЃР»РµРґСѓСЋС‰РµРµ СЃРѕРѕР±С‰РµРЅРёРµ РґР»СЏ РїРµСЂРµРґР°С‡Рё Рё СѓРґР°Р»СЏРµС‚ РµРіРѕ РёР· РѕС‡РµСЂРµРґРё.
    /// РџРѕСЂСЏРґРѕРє С‚РѕС‚ Р¶Рµ, С‡С‚Рѕ Сѓ [`Outbox::next`].
    pub fn pop_next(&mut self) -> Option<Message> {
        let idx = self
            .messages
            .iter()
            .position(|m| m.priority == Priority::High)
            .or_else(|| (!self.messages.is_empty()).then_some(0))?;
        let message = self.messages.remove(idx);
        self.total_bytes = self.total_bytes.saturating_sub(message.size_bytes);
        self.decrement_recipient(&message.recipient);
        Some(message)
    }

    /// РљРѕР»РёС‡РµСЃС‚РІРѕ СЃРѕРѕР±С‰РµРЅРёР№ РІ РѕС‡РµСЂРµРґРё.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// РЎСѓРјРјР°СЂРЅС‹Р№ СЂР°Р·РјРµСЂ РѕС‡РµСЂРµРґРё РІ Р±Р°Р№С‚Р°С….
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// РЎРѕРѕР±С‰РµРЅРёСЏ РІ РїРѕСЂСЏРґРєРµ РґРѕР±Р°РІР»РµРЅРёСЏ.
    pub fn iter(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter()
    }

    /// РџСЂРёРІРѕРґРёС‚ РѕС‡РµСЂРµРґСЊ Рє РґРѕРїСѓСЃС‚РёРјРѕРјСѓ СЃРѕСЃС‚РѕСЏРЅРёСЋ, СѓРґР°Р»СЏСЏ СЃР°РјС‹Рµ СЃС‚Р°СЂС‹Рµ
    /// СЃРѕРѕР±С‰РµРЅРёСЏ Рё СЃРѕР±РёСЂР°СЏ СЃРѕР±С‹С‚РёСЏ РґР»СЏ UI.
    fn enforce(&mut self, dropped: &mut Vec<DropEvent>) {
        while self.messages.len() > self.limits.max_messages {
            self.drop_oldest(dropped, DropReason::MaxMessages);
        }
        while self.total_bytes > self.limits.max_bytes {
            self.drop_oldest(dropped, DropReason::MaxBytes);
        }

        // Р›РёРјРёС‚ РЅР° РїРѕР»СѓС‡Р°С‚РµР»СЏ: СѓРґР°Р»СЏРµРј СЃР°РјС‹Рµ СЃС‚Р°СЂС‹Рµ СЃРѕРѕР±С‰РµРЅРёСЏ СЃРІРµСЂС… Р»РёРјРёС‚Р°.
        let over_limit: Vec<PeerId> = self
            .per_recipient
            .iter()
            .filter(|(_, count)| **count > self.limits.max_per_recipient)
            .map(|(peer, _)| peer.clone())
            .collect();
        for peer in over_limit {
            while self.per_recipient.get(&peer).copied().unwrap_or(0)
                > self.limits.max_per_recipient
            {
                if !self.drop_oldest_for(&peer, dropped, DropReason::PerRecipient) {
                    break;
                }
            }
        }
    }

    /// РЈРґР°Р»СЏРµС‚ СЃР°РјРѕРµ СЃС‚Р°СЂРѕРµ СЃРѕРѕР±С‰РµРЅРёРµ РѕС‡РµСЂРµРґРё (РіР»РѕР±Р°Р»СЊРЅРѕ).
    fn drop_oldest(&mut self, dropped: &mut Vec<DropEvent>, reason: DropReason) -> bool {
        match self.messages.pop_front() {
            None => false,
            Some(message) => {
                self.record_drop(message, reason, dropped);
                true
            }
        }
    }

    /// РЈРґР°Р»СЏРµС‚ СЃР°РјРѕРµ СЃС‚Р°СЂРѕРµ СЃРѕРѕР±С‰РµРЅРёРµ РєРѕРЅРєСЂРµС‚РЅРѕРіРѕ РїРѕР»СѓС‡Р°С‚РµР»СЏ.
    fn drop_oldest_for(
        &mut self,
        peer: &PeerId,
        dropped: &mut Vec<DropEvent>,
        reason: DropReason,
    ) -> bool {
        let Some(idx) = self.messages.iter().position(|m| &m.recipient == peer) else {
            return false;
        };
        let message = self.messages.remove(idx);
        self.record_drop(message, reason, dropped);
        true
    }

    /// РЈС‡РёС‚С‹РІР°РµС‚ СѓРґР°Р»РµРЅРёРµ: Р±Р°Р№С‚С‹, СЃС‡С‘С‚С‡РёРє РїРѕР»СѓС‡Р°С‚РµР»СЏ Рё СЃРѕР±С‹С‚РёРµ РґР»СЏ UI.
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
        Self::new(QueueLimits::default())
    }
}

#[cfg(test)]
mod tests {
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
            max_per_recipient: usize::MAX,
        };
        let mut outbox = Outbox::new(limits);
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
            max_messages: usize::MAX,
            max_bytes: 15,
            max_per_recipient: usize::MAX,
        };
        let mut outbox = Outbox::new(limits);
        outbox.push(text("m1", "bob", 10));
        outbox.push(text("m2", "bob", 10));
        let dropped = outbox.push(text("m3", "bob", 1));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "m1");
        assert_eq!(dropped[0].reason, DropReason::MaxBytes);
        assert!(outbox.total_bytes() <= 15);
    }

    #[test]
    fn drop_oldest_when_per_recipient_exceeded() {
        let limits = QueueLimits {
            max_messages: usize::MAX,
            max_bytes: u64::MAX,
            max_per_recipient: 1,
        };
        let mut outbox = Outbox::new(limits);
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
            max_messages: usize::MAX,
            max_bytes: 5,
            max_per_recipient: usize::MAX,
        };
        let mut outbox = Outbox::new(limits);
        let dropped = outbox.push(text("big", "bob", 100));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].message_id, "big");
        assert!(outbox.is_empty());
    }
}

#[cfg(test)]
mod proptests {
    use super::*;
    use crate::message::Message;
    use crate::types::{MessageType, Priority};
    use proptest::prelude::*;

    proptest! {
        /// РџРѕСЃР»Рµ Р»СЋР±РѕРіРѕ РЅР°Р±РѕСЂР° push РѕС‡РµСЂРµРґСЊ СЃРѕР±Р»СЋРґР°РµС‚ РІСЃРµ С‚СЂРё РѕРіСЂР°РЅРёС‡РµРЅРёСЏ,
        /// Р° РєР°Р¶РґРѕРµ СѓРґР°Р»РµРЅРёРµ СЏРІРЅРѕ СѓС‡С‚РµРЅРѕ (РјРѕР»С‡Р°Р»РёРІРѕРµ СѓРґР°Р»РµРЅРёРµ Р·Р°РїСЂРµС‰РµРЅРѕ).
        #[test]
        fn outbox_respects_limits_and_reports_drops(
            max_messages in 1..60usize,
            max_bytes in 1..20_000u64,
            max_per_recipient in 1..30usize,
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
            let mut outbox = Outbox::new(limits.clone());
            let mut pushed = 0usize;
            let mut dropped = 0usize;

            for (id, recipient, bytes) in pushes {
                let message = Message::new(
                    id,
                    "alice".into(),
                    recipient,
                    MessageType::Text,
                    vec![0u8; bytes],
                );
                let events = outbox.push(message);
                pushed += 1;
                dropped += events.len();

                prop_assert!(outbox.len() <= limits.max_messages);
                prop_assert!(outbox.total_bytes() <= limits.max_bytes);

                let mut per_recipient: std::collections::HashMap<String, usize> =
                    std::collections::HashMap::new();
                for message in outbox.iter() {
                    *per_recipient.entry(message.recipient.clone()).or_insert(0) += 1;
                }
                for (_, count) in per_recipient {
                    prop_assert!(count <= limits.max_per_recipient);
                }

                // РњРѕР»С‡Р°Р»РёРІРѕРµ СѓРґР°Р»РµРЅРёРµ Р·Р°РїСЂРµС‰РµРЅРѕ: РєР°Р¶РґС‹Р№ push СѓС‡С‚С‘РЅ.
                prop_assert_eq!(pushed, outbox.len() + dropped);
            }
        }

        /// РџРµСЂРµРґР°С‡Р° Р·Р°Р±РёСЂР°РµС‚ СЃРЅР°С‡Р°Р»Р° РІСЃРµ high, Р·Р°С‚РµРј bulk; РІРЅСѓС‚СЂРё
        /// РїСЂРёРѕСЂРёС‚РµС‚Р° РїРѕСЂСЏРґРѕРє РґРѕР±Р°РІР»РµРЅРёСЏ СЃРѕС…СЂР°РЅСЏРµС‚СЃСЏ (СЂР°Р·РґРµР» 4.2).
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

