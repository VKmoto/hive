//! Durable encrypted mailbox relay (spec §5.3): opaque payloads only.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAILBOX_TTL_MILLIS: u64 = 72 * 60 * 60 * 1000;
pub const MAX_MAILBOX_BYTES_PER_TOPIC: u64 = 256 * 1024 * 1024;
pub const MAX_MAILBOX_ENTRIES_PER_TOPIC: usize = 4096;
pub const MAX_MAILBOX_PAYLOAD_BYTES: usize = 196_608;

pub struct Mailbox {
    root: PathBuf,
    sequence: AtomicU64,
}

struct Entry {
    path: PathBuf,
    created_ms: u64,
    digest: String,
}

fn parse_entry(path: &Path) -> Option<Entry> {
    let name = path.file_name()?.to_str()?;
    let mut parts = name.split('-');
    let created_ms = u64::from_str_radix(parts.next()?, 16).ok()?;
    let _sequence = u64::from_str_radix(parts.next()?, 16).ok()?;
    let digest = parts.next()?.to_string();
    if digest.len() != 64 {
        return None;
    }
    Some(Entry {
        path: path.to_path_buf(),
        created_ms,
        digest,
    })
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

impl Mailbox {
    pub fn open(root: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&root)?;
        Ok(Self {
            root,
            sequence: AtomicU64::new(0),
        })
    }

    fn topic_dir(&self, topic: &str) -> PathBuf {
        self.root.join(topic)
    }

    fn entries(&self, topic: &str) -> Result<Vec<Entry>, String> {
        let dir = self.topic_dir(topic);
        let mut entries = Vec::new();
        let read = match fs::read_dir(&dir) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(entries),
            Err(error) => return Err(format!("mailbox read failed: {error}")),
        };
        for item in read.flatten() {
            if let Some(entry) = parse_entry(&item.path()) {
                entries.push(entry);
            }
        }
        entries.sort_by(|a, b| {
            a.created_ms
                .cmp(&b.created_ms)
                .then_with(|| a.path.cmp(&b.path))
        });
        Ok(entries)
    }

    fn prune(&self, entries: &mut Vec<Entry>, now_ms: u64) {
        entries.retain(|entry| {
            if now_ms.saturating_sub(entry.created_ms) > MAILBOX_TTL_MILLIS {
                let _ = fs::remove_file(&entry.path);
                false
            } else {
                true
            }
        });
    }

    /// Идемпотентно сохраняет блоб. `Ok(false)` — уже был в mailbox.
    pub fn put(&self, topic: &str, payload: &[u8], now_ms: u64) -> Result<bool, String> {
        if payload.is_empty() || payload.len() > MAX_MAILBOX_PAYLOAD_BYTES {
            return Err("mailbox payload size out of bounds".to_string());
        }
        let dir = self.topic_dir(topic);
        fs::create_dir_all(&dir).map_err(|error| format!("mailbox dir failed: {error}"))?;
        let mut entries = self.entries(topic)?;
        self.prune(&mut entries, now_ms);
        let digest = hex(&Sha256::digest(payload));
        if entries.iter().any(|entry| entry.digest == digest) {
            return Ok(false);
        }
        let mut total_bytes = 0_u64;
        for entry in &entries {
            total_bytes =
                total_bytes.saturating_add(fs::metadata(&entry.path).map(|m| m.len()).unwrap_or(0));
        }
        if entries.len() >= MAX_MAILBOX_ENTRIES_PER_TOPIC
            || total_bytes.saturating_add(payload.len() as u64) > MAX_MAILBOX_BYTES_PER_TOPIC
        {
            return Err("mailbox topic is full".to_string());
        }
        let sequence = self.sequence.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".tmp-{}-{sequence}", std::process::id()));
        let mut file =
            fs::File::create(&temp).map_err(|error| format!("mailbox temp failed: {error}"))?;
        file.write_all(payload)
            .and_then(|_| file.sync_all())
            .map_err(|error| format!("mailbox write failed: {error}"))?;
        let target = dir.join(format!("{now_ms:016x}-{sequence:016x}-{digest}"));
        fs::rename(&temp, &target).map_err(|error| {
            let _ = fs::remove_file(&temp);
            format!("mailbox commit failed: {error}")
        })?;
        Ok(true)
    }

    /// Возвращает блобы в порядке принятия; просроченные удаляются.
    pub fn fetch(&self, topic: &str, now_ms: u64) -> Result<Vec<Vec<u8>>, String> {
        let mut entries = self.entries(topic)?;
        self.prune(&mut entries, now_ms);
        let mut result = Vec::new();
        for entry in entries {
            match fs::read(&entry.path) {
                Ok(bytes) => result.push(bytes),
                Err(_) => {
                    let _ = fs::remove_file(&entry.path);
                }
            }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "roy-mailbox-{name}-{unique}-{}",
            std::process::id()
        ))
    }

    #[test]
    fn stores_opaque_blob_and_fetches_after_reconnect() {
        let root = temp_dir("reconnect");
        let mailbox = Mailbox::open(root.clone()).expect("mailbox");
        let topic = "AAAAAAAAAAAAAAAAAAAAAA";
        assert!(mailbox.put(topic, b"ciphertext", 10).expect("put"));
        assert_eq!(
            mailbox.fetch(topic, 11).expect("fetch"),
            vec![b"ciphertext".to_vec()]
        );
        drop(mailbox);
        let reopened = Mailbox::open(root.clone()).expect("reopen");
        assert_eq!(
            reopened.fetch(topic, 12).expect("fetch"),
            vec![b"ciphertext".to_vec()]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn deduplicates_by_contents_and_preserves_order() {
        let root = temp_dir("dedup");
        let mailbox = Mailbox::open(root.clone()).expect("mailbox");
        let topic = "BBBBBBBBBBBBBBBBBBBBBB";
        assert!(mailbox.put(topic, b"one", 1).expect("one"));
        assert!(!mailbox.put(topic, b"one", 2).expect("duplicate"));
        assert!(mailbox.put(topic, b"two", 3).expect("two"));
        assert_eq!(
            mailbox.fetch(topic, 4).expect("fetch"),
            vec![b"one".to_vec(), b"two".to_vec()]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn expires_entries_after_ttl() {
        let root = temp_dir("ttl");
        let mailbox = Mailbox::open(root.clone()).expect("mailbox");
        let topic = "CCCCCCCCCCCCCCCCCCCCCC";
        mailbox.put(topic, b"soon-expired", 1_000).expect("put");
        assert_eq!(
            mailbox
                .fetch(topic, 1_000 + MAILBOX_TTL_MILLIS)
                .expect("at ttl")
                .len(),
            1
        );
        assert!(mailbox
            .fetch(topic, 1_000 + MAILBOX_TTL_MILLIS + 1)
            .expect("expired")
            .is_empty());
        let _ = fs::remove_dir_all(root);
    }
}
