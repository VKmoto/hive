//! Р С›РЎвЂЎР ВµРЎР‚Р ВµР Т‘РЎРЉ store-and-forward Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р С‘РЎвЂљР ВµР В»РЎРЏ (РЎРѓР С—Р ВµРЎвЂ Р С‘РЎвЂћР С‘Р С”Р В°РЎвЂ Р С‘РЎРЏ v2.1, РЎР‚Р В°Р В·Р Т‘Р ВµР В» 5.1).
//!
//! Р С›Р С–РЎР‚Р В°Р Р…Р С‘РЎвЂЎР ВµР Р…Р С‘РЎРЏ Р С—Р С• РЎС“Р СР С•Р В»РЎвЂЎР В°Р Р…Р С‘РЎР‹ (Р С—Р С•Р В»РЎРЉР В·Р С•Р Р†Р В°РЎвЂљР ВµР В»РЎРЉ Р СР С•Р В¶Р ВµРЎвЂљ РЎС“Р СР ВµР Р…РЎРЉРЎв‚¬Р С‘РЎвЂљРЎРЉ Р Р† Р Р…Р В°РЎРѓРЎвЂљРЎР‚Р С•Р в„–Р С”Р В°РЎвЂ¦):
//! - [`limits::MAX_MESSAGES_PER_DEVICE`] РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р в„– Р Р…Р В° РЎС“РЎРѓРЎвЂљРЎР‚Р С•Р в„–РЎРѓРЎвЂљР Р†Р С•;
//! - [`limits::MAX_BYTES_PER_DEVICE`] Р В±Р В°Р в„–РЎвЂљ Р Р…Р В° РЎС“РЎРѓРЎвЂљРЎР‚Р С•Р в„–РЎРѓРЎвЂљР Р†Р С•;
//! - [`limits::MAX_MESSAGES_PER_RECIPIENT`] РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р в„– Р Р…Р В° Р С•Р Т‘Р Р…Р С•Р С–Р С• Р С—Р С•Р В»РЎС“РЎвЂЎР В°РЎвЂљР ВµР В»РЎРЏ.
//!
//! Р СџРЎР‚Р С‘ Р С—Р ВµРЎР‚Р ВµР С—Р С•Р В»Р Р…Р ВµР Р…Р С‘Р С‘ Р С—РЎР‚Р С‘Р СР ВµР Р…РЎРЏР ВµРЎвЂљРЎРѓРЎРЏ `drop_oldest` РЎРѓ РЎРЏР Р†Р Р…РЎвЂ№Р С РЎС“Р Р†Р ВµР Т‘Р С•Р СР В»Р ВµР Р…Р С‘Р ВµР С Р Р† UI РІР‚вЂќ
//! Р СР С•Р В»РЎвЂЎР В°Р В»Р С‘Р Р†Р С•Р Вµ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ Р В·Р В°Р С—РЎР‚Р ВµРЎвЂ°Р ВµР Р…Р С• (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 5.1).
//!
//! Р СџР ВµРЎР‚Р ВµР Т‘Р В°РЎвЂЎР В° Р Р† РЎРЊРЎвЂћР С‘РЎР‚ (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.2): bulk Р Р…Р Вµ Р В·Р В°Р Р…Р С‘Р СР В°Р ВµРЎвЂљ РЎРЊРЎвЂћР С‘РЎР‚, Р С—Р С•Р С”Р В° Р ВµРЎРѓРЎвЂљРЎРЉ
//! Р Р…Р ВµР С—Р ВµРЎР‚Р ВµР Т‘Р В°Р Р…Р Р…РЎвЂ№Р Вµ high; Р Р†Р Р…РЎС“РЎвЂљРЎР‚Р С‘ Р С—РЎР‚Р С‘Р С•РЎР‚Р С‘РЎвЂљР ВµРЎвЂљР В° РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ Р С‘Р Т‘РЎС“РЎвЂљ Р Р† Р С—Р С•РЎР‚РЎРЏР Т‘Р С”Р Вµ Р Т‘Р С•Р В±Р В°Р Р†Р В»Р ВµР Р…Р С‘РЎРЏ.

use std::collections::{HashMap, VecDeque};

use crate::message::Message;
use crate::types::{limits, PeerId, Priority};

/// Р С›Р С–РЎР‚Р В°Р Р…Р С‘РЎвЂЎР ВµР Р…Р С‘РЎРЏ Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘. Р СџР С•Р В»РЎРЉР В·Р С•Р Р†Р В°РЎвЂљР ВµР В»РЎРЉ Р СР С•Р В¶Р ВµРЎвЂљ РЎС“Р СР ВµР Р…РЎРЉРЎв‚¬Р С‘РЎвЂљРЎРЉ Р В·Р Р…Р В°РЎвЂЎР ВµР Р…Р С‘РЎРЏ Р Р† Р Р…Р В°РЎРѓРЎвЂљРЎР‚Р С•Р в„–Р С”Р В°РЎвЂ¦;
/// РЎС“Р Р†Р ВµР В»Р С‘РЎвЂЎР ВµР Р…Р С‘Р Вµ РЎРѓР Р†Р ВµРЎР‚РЎвЂ¦ Р В·Р Р…Р В°РЎвЂЎР ВµР Р…Р С‘Р в„– РЎРѓР С—Р ВµРЎвЂ Р С‘РЎвЂћР С‘Р С”Р В°РЎвЂ Р С‘Р С‘ Р Р…Р Вµ Р С—РЎР‚Р ВµР Т‘РЎС“РЎРѓР СР С•РЎвЂљРЎР‚Р ВµР Р…Р С•.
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

/// Р РЋР С•Р В±РЎвЂ№РЎвЂљР С‘Р Вµ РЎРЏР Р†Р Р…Р С•Р С–Р С• РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘РЎРЏ Р С‘Р В· Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘ (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 5.1). Р С™Р В°Р В¶Р Т‘Р С•Р Вµ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ
/// Р Т‘Р С•Р В»Р В¶Р Р…Р С• Р В±РЎвЂ№РЎвЂљРЎРЉ Р С—Р С•Р С”Р В°Р В·Р В°Р Р…Р С• Р Р† UI РІР‚вЂќ Р СР С•Р В»РЎвЂЎР В°Р В»Р С‘Р Р†Р С•Р Вµ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ Р В·Р В°Р С—РЎР‚Р ВµРЎвЂ°Р ВµР Р…Р С•.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DropEvent {
    pub message_id: String,
    pub recipient: PeerId,
    pub reason: DropReason,
}

/// Р СџРЎР‚Р С‘РЎвЂЎР С‘Р Р…Р В° РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘РЎРЏ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ Р С‘Р В· Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    /// Р СџРЎР‚Р ВµР Р†РЎвЂ№РЎв‚¬Р ВµР Р… Р С•Р В±РЎвЂ°Р С‘Р в„– Р В»Р С‘Р СР С‘РЎвЂљ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р в„– Р Р…Р В° РЎС“РЎРѓРЎвЂљРЎР‚Р С•Р в„–РЎРѓРЎвЂљР Р†Р С•.
    MaxMessages,
    /// Р СџРЎР‚Р ВµР Р†РЎвЂ№РЎв‚¬Р ВµР Р… Р С•Р В±РЎвЂ°Р С‘Р в„– Р В»Р С‘Р СР С‘РЎвЂљ Р В±Р В°Р в„–РЎвЂљ Р Р…Р В° РЎС“РЎРѓРЎвЂљРЎР‚Р С•Р в„–РЎРѓРЎвЂљР Р†Р С•.
    MaxBytes,
    /// Р СџРЎР‚Р ВµР Р†РЎвЂ№РЎв‚¬Р ВµР Р… Р В»Р С‘Р СР С‘РЎвЂљ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р в„– Р Р…Р В° Р С•Р Т‘Р Р…Р С•Р С–Р С• Р С—Р С•Р В»РЎС“РЎвЂЎР В°РЎвЂљР ВµР В»РЎРЏ.
    PerRecipient,
}

/// Р С›РЎвЂЎР ВµРЎР‚Р ВµР Т‘РЎРЉ Р С•РЎвЂљР С—РЎР‚Р В°Р Р†Р С‘РЎвЂљР ВµР В»РЎРЏ РЎРѓ Р С•Р С–РЎР‚Р В°Р Р…Р С‘РЎвЂЎР ВµР Р…Р С‘Р ВµР С Р С—Р С• РЎвЂЎР С‘РЎРѓР В»РЎС“ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р в„–, Р В±Р В°Р в„–РЎвЂљР В°Р С Р С‘
/// РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏР С Р Р…Р В° Р С—Р С•Р В»РЎС“РЎвЂЎР В°РЎвЂљР ВµР В»РЎРЏ.
#[derive(Debug)]
pub struct Outbox {
    limits: QueueLimits,
    messages: VecDeque<Message>,
    total_bytes: u64,
    per_recipient: HashMap<PeerId, usize>,
}

impl Outbox {
    /// Р РЋР С•Р В·Р Т‘Р В°РЎвЂРЎвЂљ Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘РЎРЉ РЎРѓ Р В·Р В°Р Т‘Р В°Р Р…Р Р…РЎвЂ№Р СР С‘ Р С•Р С–РЎР‚Р В°Р Р…Р С‘РЎвЂЎР ВµР Р…Р С‘РЎРЏР СР С‘.
    pub fn new(limits: QueueLimits) -> Self {
        Self {
            limits,
            messages: VecDeque::new(),
            total_bytes: 0,
            per_recipient: HashMap::new(),
        }
    }

    /// Р вЂќР С•Р В±Р В°Р Р†Р В»РЎРЏР ВµРЎвЂљ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р Вµ Р Р† Р С”Р С•Р Р…Р ВµРЎвЂ  Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘.
    ///
    /// Р вЂ™Р С•Р В·Р Р†РЎР‚Р В°РЎвЂ°Р В°Р ВµРЎвЂљ РЎРѓР С•Р В±РЎвЂ№РЎвЂљР С‘РЎРЏ `drop_oldest`, Р С—РЎР‚Р С•Р С‘Р В·Р С•РЎв‚¬Р ВµР Т‘РЎв‚¬Р С‘Р Вµ Р С—РЎР‚Р С‘ Р Т‘Р С•Р В±Р В°Р Р†Р В»Р ВµР Р…Р С‘Р С‘
    /// (Р С—РЎС“РЎРѓРЎвЂљР С•Р в„– РЎРѓР С—Р С‘РЎРѓР С•Р С”, Р ВµРЎРѓР В»Р С‘ Р С—Р ВµРЎР‚Р ВµР С—Р С•Р В»Р Р…Р ВµР Р…Р С‘РЎРЏ Р Р…Р Вµ Р В±РЎвЂ№Р В»Р С•).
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

    /// Р РЋР В»Р ВµР Т‘РЎС“РЎР‹РЎвЂ°Р ВµР Вµ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р Вµ Р Т‘Р В»РЎРЏ Р С—Р ВµРЎР‚Р ВµР Т‘Р В°РЎвЂЎР С‘ (peek): РЎРѓР Р…Р В°РЎвЂЎР В°Р В»Р В° high, Р В·Р В°РЎвЂљР ВµР С bulk;
    /// Р Р†Р Р…РЎС“РЎвЂљРЎР‚Р С‘ Р С—РЎР‚Р С‘Р С•РЎР‚Р С‘РЎвЂљР ВµРЎвЂљР В° РІР‚вЂќ Р Р† Р С—Р С•РЎР‚РЎРЏР Т‘Р С”Р Вµ Р Т‘Р С•Р В±Р В°Р Р†Р В»Р ВµР Р…Р С‘РЎРЏ (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.2).
    pub fn next(&self) -> Option<&Message> {
        self.messages
            .iter()
            .find(|m| m.priority == Priority::High)
            .or_else(|| self.messages.iter().next())
    }

    /// Р вЂ”Р В°Р В±Р С‘РЎР‚Р В°Р ВµРЎвЂљ РЎРѓР В»Р ВµР Т‘РЎС“РЎР‹РЎвЂ°Р ВµР Вµ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р Вµ Р Т‘Р В»РЎРЏ Р С—Р ВµРЎР‚Р ВµР Т‘Р В°РЎвЂЎР С‘ Р С‘ РЎС“Р Т‘Р В°Р В»РЎРЏР ВµРЎвЂљ Р ВµР С–Р С• Р С‘Р В· Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘.
    /// Р СџР С•РЎР‚РЎРЏР Т‘Р С•Р С” РЎвЂљР С•РЎвЂљ Р В¶Р Вµ, РЎвЂЎРЎвЂљР С• РЎС“ [`Outbox::next`].
    pub fn pop_next(&mut self) -> Option<Message> {
        let idx = self
            .messages
            .iter()
            .position(|m| m.priority == Priority::High)
            .or_else(|| (!self.messages.is_empty()).then_some(0))?;
        let message = self.messages.remove(idx).expect("idx из позиicionа");
        self.total_bytes = self.total_bytes.saturating_sub(message.size_bytes);
        self.decrement_recipient(&message.recipient);
        Some(message)
    }

    /// Р С™Р С•Р В»Р С‘РЎвЂЎР ВµРЎРѓРЎвЂљР Р†Р С• РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р в„– Р Р† Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Р РЋРЎС“Р СР СР В°РЎР‚Р Р…РЎвЂ№Р в„– РЎР‚Р В°Р В·Р СР ВµРЎР‚ Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘ Р Р† Р В±Р В°Р в„–РЎвЂљР В°РЎвЂ¦.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Р РЋР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ Р Р† Р С—Р С•РЎР‚РЎРЏР Т‘Р С”Р Вµ Р Т‘Р С•Р В±Р В°Р Р†Р В»Р ВµР Р…Р С‘РЎРЏ.
    pub fn iter(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter()
    }

    /// Р СџРЎР‚Р С‘Р Р†Р С•Р Т‘Р С‘РЎвЂљ Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘РЎРЉ Р С” Р Т‘Р С•Р С—РЎС“РЎРѓРЎвЂљР С‘Р СР С•Р СРЎС“ РЎРѓР С•РЎРѓРЎвЂљР С•РЎРЏР Р…Р С‘РЎР‹, РЎС“Р Т‘Р В°Р В»РЎРЏРЎРЏ РЎРѓР В°Р СРЎвЂ№Р Вµ РЎРѓРЎвЂљР В°РЎР‚РЎвЂ№Р Вµ
    /// РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ Р С‘ РЎРѓР С•Р В±Р С‘РЎР‚Р В°РЎРЏ РЎРѓР С•Р В±РЎвЂ№РЎвЂљР С‘РЎРЏ Р Т‘Р В»РЎРЏ UI.
    fn enforce(&mut self, dropped: &mut Vec<DropEvent>) {
        while self.messages.len() > self.limits.max_messages {
            self.drop_oldest(dropped, DropReason::MaxMessages);
        }
        while self.total_bytes > self.limits.max_bytes {
            self.drop_oldest(dropped, DropReason::MaxBytes);
        }

        // Р вЂєР С‘Р СР С‘РЎвЂљ Р Р…Р В° Р С—Р С•Р В»РЎС“РЎвЂЎР В°РЎвЂљР ВµР В»РЎРЏ: РЎС“Р Т‘Р В°Р В»РЎРЏР ВµР С РЎРѓР В°Р СРЎвЂ№Р Вµ РЎРѓРЎвЂљР В°РЎР‚РЎвЂ№Р Вµ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘РЎРЏ РЎРѓР Р†Р ВµРЎР‚РЎвЂ¦ Р В»Р С‘Р СР С‘РЎвЂљР В°.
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

    /// Р Р€Р Т‘Р В°Р В»РЎРЏР ВµРЎвЂљ РЎРѓР В°Р СР С•Р Вµ РЎРѓРЎвЂљР В°РЎР‚Р С•Р Вµ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р Вµ Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘Р С‘ (Р С–Р В»Р С•Р В±Р В°Р В»РЎРЉР Р…Р С•).
    fn drop_oldest(&mut self, dropped: &mut Vec<DropEvent>, reason: DropReason) -> bool {
        match self.messages.pop_front() {
            None => false,
            Some(message) => {
                self.record_drop(message, reason, dropped);
                true
            }
        }
    }

    /// Р Р€Р Т‘Р В°Р В»РЎРЏР ВµРЎвЂљ РЎРѓР В°Р СР С•Р Вµ РЎРѓРЎвЂљР В°РЎР‚Р С•Р Вµ РЎРѓР С•Р С•Р В±РЎвЂ°Р ВµР Р…Р С‘Р Вµ Р С”Р С•Р Р…Р С”РЎР‚Р ВµРЎвЂљР Р…Р С•Р С–Р С• Р С—Р С•Р В»РЎС“РЎвЂЎР В°РЎвЂљР ВµР В»РЎРЏ.
    fn drop_oldest_for(
        &mut self,
        peer: &PeerId,
        dropped: &mut Vec<DropEvent>,
        reason: DropReason,
    ) -> bool {
        let Some(idx) = self.messages.iter().position(|m| &m.recipient == peer) else {
            return false;
        };
        let message = self.messages.remove(idx).expect("idx из позиicionа");
        self.record_drop(message, reason, dropped);
        true
    }

    /// Р Р€РЎвЂЎР С‘РЎвЂљРЎвЂ№Р Р†Р В°Р ВµРЎвЂљ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ: Р В±Р В°Р в„–РЎвЂљРЎвЂ№, РЎРѓРЎвЂЎРЎвЂРЎвЂљРЎвЂЎР С‘Р С” Р С—Р С•Р В»РЎС“РЎвЂЎР В°РЎвЂљР ВµР В»РЎРЏ Р С‘ РЎРѓР С•Р В±РЎвЂ№РЎвЂљР С‘Р Вµ Р Т‘Р В»РЎРЏ UI.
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
        /// Р СџР С•РЎРѓР В»Р Вµ Р В»РЎР‹Р В±Р С•Р С–Р С• Р Р…Р В°Р В±Р С•РЎР‚Р В° push Р С•РЎвЂЎР ВµРЎР‚Р ВµР Т‘РЎРЉ РЎРѓР С•Р В±Р В»РЎР‹Р Т‘Р В°Р ВµРЎвЂљ Р Р†РЎРѓР Вµ РЎвЂљРЎР‚Р С‘ Р С•Р С–РЎР‚Р В°Р Р…Р С‘РЎвЂЎР ВµР Р…Р С‘РЎРЏ,
        /// Р В° Р С”Р В°Р В¶Р Т‘Р С•Р Вµ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ РЎРЏР Р†Р Р…Р С• РЎС“РЎвЂЎРЎвЂљР ВµР Р…Р С• (Р СР С•Р В»РЎвЂЎР В°Р В»Р С‘Р Р†Р С•Р Вµ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ Р В·Р В°Р С—РЎР‚Р ВµРЎвЂ°Р ВµР Р…Р С•).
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

                // Р СљР С•Р В»РЎвЂЎР В°Р В»Р С‘Р Р†Р С•Р Вµ РЎС“Р Т‘Р В°Р В»Р ВµР Р…Р С‘Р Вµ Р В·Р В°Р С—РЎР‚Р ВµРЎвЂ°Р ВµР Р…Р С•: Р С”Р В°Р В¶Р Т‘РЎвЂ№Р в„– push РЎС“РЎвЂЎРЎвЂљРЎвЂР Р….
                prop_assert_eq!(pushed, outbox.len() + dropped);
            }
        }

        /// Р СџР ВµРЎР‚Р ВµР Т‘Р В°РЎвЂЎР В° Р В·Р В°Р В±Р С‘РЎР‚Р В°Р ВµРЎвЂљ РЎРѓР Р…Р В°РЎвЂЎР В°Р В»Р В° Р Р†РЎРѓР Вµ high, Р В·Р В°РЎвЂљР ВµР С bulk; Р Р†Р Р…РЎС“РЎвЂљРЎР‚Р С‘
        /// Р С—РЎР‚Р С‘Р С•РЎР‚Р С‘РЎвЂљР ВµРЎвЂљР В° Р С—Р С•РЎР‚РЎРЏР Т‘Р С•Р С” Р Т‘Р С•Р В±Р В°Р Р†Р В»Р ВµР Р…Р С‘РЎРЏ РЎРѓР С•РЎвЂ¦РЎР‚Р В°Р Р…РЎРЏР ВµРЎвЂљРЎРѓРЎРЏ (РЎР‚Р В°Р В·Р Т‘Р ВµР В» 4.2).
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
