//! Отдельный журнал plugin↔plugin Data (не пользовательская лента DM).

use crate::plugin_session::PluginSessionError;
use rusqlite::{params, Connection};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PluginSessionMessage {
    pub message_id: String,
    pub session_id: String,
    pub sender_peer_id: String,
    pub plugin_id: String,
    pub application_type: String,
    pub payload: Vec<u8>,
    pub created_at_ms: u64,
}

#[derive(uniffi::Object)]
pub struct PluginMessageStore {
    conn: Mutex<Connection>,
}

#[uniffi::export]
impl PluginMessageStore {
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, PluginSessionError> {
        let store = Arc::new(Self {
            conn: Mutex::new(
                Connection::open(path).map_err(|e| PluginSessionError::Database(e.to_string()))?,
            ),
        });
        {
            let conn = store.lock()?;
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS plugin_session_messages (
                     message_id TEXT PRIMARY KEY,
                     session_id TEXT NOT NULL,
                     sender_peer_id TEXT NOT NULL,
                     plugin_id TEXT NOT NULL,
                     application_type TEXT NOT NULL,
                     payload BLOB NOT NULL,
                     created_at_ms INTEGER NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS plugin_session_messages_history
                 ON plugin_session_messages(session_id, plugin_id, created_at_ms);",
            )
            .map_err(|e| PluginSessionError::Database(e.to_string()))?;
        }
        Ok(store)
    }

    /// true — новое сообщение; false — этот message_id уже сохранён.
    #[allow(clippy::too_many_arguments)]
    pub fn append_message(
        &self,
        message_id: String,
        session_id: String,
        sender_peer_id: String,
        plugin_id: String,
        application_type: String,
        payload: Vec<u8>,
        created_at_ms: u64,
    ) -> Result<bool, PluginSessionError> {
        if message_id.is_empty()
            || message_id.len() > 128
            || session_id.is_empty()
            || sender_peer_id.is_empty()
            || plugin_id.is_empty()
            || application_type.is_empty()
            || payload.is_empty()
            || payload.len() > 1_048_576
        {
            return Err(PluginSessionError::InvalidState(
                "invalid plugin message".into(),
            ));
        }
        let conn = self.lock()?;
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO plugin_session_messages
                 (message_id, session_id, sender_peer_id, plugin_id,
                  application_type, payload, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    message_id,
                    session_id,
                    sender_peer_id,
                    plugin_id,
                    application_type,
                    payload,
                    created_at_ms as i64
                ],
            )
            .map_err(|e| PluginSessionError::Database(e.to_string()))?;
        Ok(changed == 1)
    }

    /// История конкретной сессии/плагина, старые сначала. Вызывающий хост
    /// обязан до вызова проверить, что локальный пользователь — участник.
    pub fn history(
        &self,
        session_id: &str,
        plugin_id: &str,
        limit: u32,
    ) -> Result<Vec<PluginSessionMessage>, PluginSessionError> {
        let capped = limit.min(1000) as i64;
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT message_id, session_id, sender_peer_id, plugin_id,
                        application_type, payload, created_at_ms
                 FROM (
                     SELECT rowid AS rid, message_id, session_id, sender_peer_id, plugin_id,
                            application_type, payload, created_at_ms
                     FROM plugin_session_messages
                     WHERE session_id = ?1 AND plugin_id = ?2
                     ORDER BY created_at_ms DESC, rid DESC LIMIT ?3
                 ) ORDER BY created_at_ms ASC, rid ASC",
            )
            .map_err(|e| PluginSessionError::Database(e.to_string()))?;
        let rows = statement
            .query_map(params![session_id, plugin_id, capped], |row| {
                Ok(PluginSessionMessage {
                    message_id: row.get(0)?,
                    session_id: row.get(1)?,
                    sender_peer_id: row.get(2)?,
                    plugin_id: row.get(3)?,
                    application_type: row.get(4)?,
                    payload: row.get(5)?,
                    created_at_ms: row.get::<_, i64>(6)? as u64,
                })
            })
            .map_err(|e| PluginSessionError::Database(e.to_string()))?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row.map_err(|e| PluginSessionError::Database(e.to_string()))?);
        }
        Ok(messages)
    }
}

impl PluginMessageStore {
    fn lock(&self) -> Result<MutexGuard<'_, Connection>, PluginSessionError> {
        self.conn
            .lock()
            .map_err(|_| PluginSessionError::Database("plugin message mutex poisoned".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn append_deduplicates_and_history_is_scoped_and_ordered() {
        let store = PluginMessageStore::open(":memory:").expect("store");
        assert!(store
            .append_message(
                "m1".into(),
                "s1".into(),
                "alice".into(),
                "chess".into(),
                "move".into(),
                b"e2e4".to_vec(),
                10,
            )
            .expect("append"));
        assert!(!store
            .append_message(
                "m1".into(),
                "s1".into(),
                "alice".into(),
                "chess".into(),
                "move".into(),
                b"d4".to_vec(),
                11,
            )
            .expect("duplicate"));
        store
            .append_message(
                "m2".into(),
                "s1".into(),
                "bob".into(),
                "chess".into(),
                "move".into(),
                b"e7e5".to_vec(),
                12,
            )
            .expect("append");
        store
            .append_message(
                "m3".into(),
                "s2".into(),
                "alice".into(),
                "chess".into(),
                "move".into(),
                b"d4".to_vec(),
                13,
            )
            .expect("append");
        let history = store.history("s1", "chess", 10).expect("history");
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].message_id, "m1");
        assert_eq!(history[0].payload, b"e2e4");
        assert_eq!(history[1].message_id, "m2");
        assert_eq!(store.history("s1", "other", 10).expect("other").len(), 0);
        assert!(store
            .append_message(
                "m4".into(),
                "s1".into(),
                "alice".into(),
                "chess".into(),
                "move".into(),
                Vec::new(),
                14,
            )
            .is_err());
    }
}
