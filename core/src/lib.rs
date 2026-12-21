//! Ядро mesh-мессенджера «Рой» (рабочее наименование: roy).
//!
//! Полная спецификация: `docs/spec-v2.1.md`.
//!
//! Этап 0 (скелет): контракты данных и константы из спецификации.
//! Маршрутизация, store-and-forward, криптография и транспортный слой —
//! этапы 1–4 раздела 11 спецификации.

pub mod types;

pub use types::{ForwardedFrom, GroupId, MessageId, MessageType, PeerId, Priority};
