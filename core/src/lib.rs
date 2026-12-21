//! РЇРґСЂРѕ mesh-РјРµСЃСЃРµРЅРґР¶РµСЂР° В«Р РѕР№В» (СЂР°Р±РѕС‡РµРµ РЅР°РёРјРµРЅРѕРІР°РЅРёРµ: roy).
//!
//! РџРѕР»РЅР°СЏ СЃРїРµС†РёС„РёРєР°С†РёСЏ: `docs/spec-v2.1.md`.
//!
//! Р­С‚Р°Рї 1 (Р»РѕРіРёРєР° СЏРґСЂР°): РѕС‡РµСЂРµРґСЊ store-and-forward (СЂР°Р·РґРµР» 5.1),
//! РґРµРґСѓРїР»РёРєР°С†РёСЏ (СЂР°Р·РґРµР»С‹ 2.3, 5.2), РјР°СЂС€СЂСѓС‚РёР·Р°С†РёСЏ РїРѕ РїСЂРёРѕСЂРёС‚РµС‚Р°Рј
//! Рё С‚СЂР°РЅСЃРїРѕСЂС‚Р°Рј (СЂР°Р·РґРµР»С‹ 4.2, 4.3). РљСЂРёРїС‚РѕРіСЂР°С„РёСЏ, С…СЂР°РЅРёР»РёС‰Рµ Рё
//! С‚СЂР°РЅСЃРїРѕСЂС‚РЅС‹Р№ СЃР»РѕР№ вЂ” СЌС‚Р°РїС‹ 2вЂ“4 СЂР°Р·РґРµР»Р° 11 СЃРїРµС†РёС„РёРєР°С†РёРё.

pub mod message;
pub mod queue;
pub mod routing;
pub mod types;

pub use message::{Dedup, Message};
pub use queue::{DropEvent, DropReason, Outbox, QueueLimits};
pub use routing::{route, Route, TransportAvailability, VideoBlockedReason};
pub use types::{ForwardedFrom, GroupId, MessageId, MessageType, PeerId, Priority};

