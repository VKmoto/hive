//! Durable encrypted mailbox relay (spec §5.3): opaque payloads only.

use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const MAILBOX_TTL_MILLIS: u64 = 72 * 60 * 60 * 1000;
pub const MAX_MAILBOX_BYTES_PER_TOPIC: u64 = 256 * 1024 * 1024;
pub const MAX_MAILBOX_ENTRIES_PER_TOPIC: usize = 4096;
pub const MAX_MAILBOX_PAYLOAD_BYTES: usize = 196_608;
pub const MAX_MAILBOX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_MAILBOX_TOTAL_ENTRIES: usize = 32_768;

pub struct Mailbox {
    root: PathBuf,
    sequence: AtomicU64,
    access: Mutex<()>,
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
            access: Mutex::new(()),
        })
    }

    fn global_usage(&self, now_ms: u64) -> Result<(u64, usize), String> {
        let mut bytes = 0_u64;
        let mut count = 0_usize;
        let topics = fs::read_dir(&self.root)
            .map_err(|error| format!("mailbox root read failed: {error}"))?;
        for topic in topics.flatten() {
            if !topic.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                continue;
            }
            let Some(topic_name) = topic.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let mut entries = self.entries(&topic_name)?;
            self.prune(&mut entries, now_ms);
            for entry in entries {
                bytes =
                    bytes.saturating_add(fs::metadata(&entry.path).map(|m| m.len()).unwrap_or(0));
                count = count.saturating_add(1);
            }
        }
        Ok((bytes, count))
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
        let _guard = self
            .access
            .lock()
            .map_err(|_| "mailbox lock poisoned".to_string())?;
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
        let (global_bytes, global_entries) = self.global_usage(now_ms)?;
        if global_entries >= MAX_MAILBOX_TOTAL_ENTRIES
            || global_bytes.saturating_add(payload.len() as u64) > MAX_MAILBOX_TOTAL_BYTES
        {
            return Err("mailbox storage is full".to_string());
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
        let _guard = self
            .access
            .lock()
            .map_err(|_| "mailbox lock poisoned".to_string())?;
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

    /// Удаляет истёкшие блобы по всем topic, даже если к ним не обращались.
    pub fn prune_expired(&self, now_ms: u64) -> Result<(u64, usize), String> {
        let _guard = self
            .access
            .lock()
            .map_err(|_| "mailbox lock poisoned".to_string())?;
        self.global_usage(now_ms)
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

    #[test]
    fn concurrent_identical_publish_is_stored_once() {
        let root = temp_dir("concurrent");
        let mailbox = std::sync::Arc::new(Mailbox::open(root.clone()).expect("mailbox"));
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let topic = "DDDDDDDDDDDDDDDDDDDDDD";
        let mut threads = Vec::new();
        for _ in 0..8 {
            let mailbox = std::sync::Arc::clone(&mailbox);
            let barrier = std::sync::Arc::clone(&barrier);
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                mailbox.put(topic, b"same-ciphertext", 100).expect("put")
            }));
        }
        let stored = threads
            .into_iter()
            .map(|thread| thread.join().expect("thread"))
            .filter(|stored| *stored)
            .count();
        assert_eq!(stored, 1);
        assert_eq!(mailbox.fetch(topic, 101).expect("fetch").len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_empty_and_oversized_payload() {
        let root = temp_dir("bounds");
        let mailbox = Mailbox::open(root.clone()).expect("mailbox");
        let topic = "EEEEEEEEEEEEEEEEEEEEEE";
        assert!(mailbox.put(topic, &[], 1).is_err());
        assert!(mailbox
            .put(topic, &vec![0_u8; MAX_MAILBOX_PAYLOAD_BYTES + 1], 1)
            .is_err());
        assert!(mailbox.fetch(topic, 1).expect("empty").is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn new_put_prunes_expired_entries_in_other_topics() {
        let root = temp_dir("global-prune");
        let mailbox = Mailbox::open(root.clone()).expect("mailbox");
        let old_topic = "FFFFFFFFFFFFFFFFFFFFFF";
        let live_topic = "GGGGGGGGGGGGGGGGGGGGGG";
        mailbox.put(old_topic, b"old", 1_000).expect("old put");
        mailbox
            .put(live_topic, b"new", 1_000 + MAILBOX_TTL_MILLIS + 1)
            .expect("new put");
        assert!(mailbox
            .fetch(old_topic, 1_000 + MAILBOX_TTL_MILLIS + 2)
            .expect("old fetch")
            .is_empty());
        assert_eq!(
            mailbox
                .fetch(live_topic, 1_000 + MAILBOX_TTL_MILLIS + 2)
                .expect("live fetch")
                .len(),
            1
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn background_sweep_expires_idle_topic() {
        let root = temp_dir("sweep");
        let mailbox = Mailbox::open(root.clone()).expect("mailbox");
        let topic = "HHHHHHHHHHHHHHHHHHHHHH";
        mailbox.put(topic, b"idle", 5_000).expect("put idle");
        let (bytes, entries) = mailbox
            .prune_expired(5_000 + MAILBOX_TTL_MILLIS + 1)
            .expect("sweep");
        assert_eq!(bytes, 0);
        assert_eq!(entries, 0);
        assert!(mailbox
            .fetch(topic, 5_000 + MAILBOX_TTL_MILLIS + 2)
            .expect("fetch after sweep")
            .is_empty());
        let _ = fs::remove_dir_all(root);
    }
}
