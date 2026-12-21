//! Ядро mesh-мессенджера «Рой» (рабочее наименование: roy).
//!
//! Полная спецификация: `docs/spec-v2.1.md`.
//!
//! Этап 1 (логика ядра): группы и ротация ключей (раздел 3),
//! очередь store-and-forward (раздел 5.1), дедупликация (разделы 2.3, 5.2),
//! маршрутизация по приоритетам и транспортам (разделы 4.2, 4.3).
//! Криптография, хранилище и транспортный слой — этапы 2–4 раздела 11
//! спецификации.

pub mod groups;
pub mod message;
pub mod queue;
pub mod routing;
pub mod types;

pub use groups::{Epoch, Group, GroupInvite, JoinError, KeyRotation};
pub use message::{Dedup, Message};
pub use queue::{DropEvent, DropReason, Outbox, QueueLimits};
pub use routing::{Route, TransportAvailability, VideoBlockedReason, route};
pub use types::{ForwardedFrom, GroupId, MessageId, MessageType, PeerId, Priority};
