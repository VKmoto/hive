//! Авторитетные приватные игровые сессии plugin↔plugin через Roy.
//!
//! Сеть, проверка существующей связи (общая группа / DM) и шифрование
//! остаются у Android-хоста. Этот модуль хранит состав сессии и не даёт
//! отправить plugin-peer сообщение человеку, который не принял приглашение.

use rusqlite::{params, Connection, OptionalExtension};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum PluginSessionError {
    Database(String),
    InvalidState(String),
}

impl std::fmt::Display for PluginSessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Database(message) => write!(f, "plugin session database error: {message}"),
            Self::InvalidState(message) => write!(f, "invalid plugin session: {message}"),
        }
    }
}

impl std::error::Error for PluginSessionError {}

impl From<rusqlite::Error> for PluginSessionError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PluginSessionInfo {
    pub session_id: String,
    pub game_id: String,
    pub plugin_id: String,
    pub host_peer_id: String,
    pub closed: bool,
    pub invited_peers: Vec<String>,
    pub accepted_peers: Vec<String>,
}

#[derive(uniffi::Object)]
pub struct PluginSessionStore {
    conn: Mutex<Connection>,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-' | b':' | b'@')
        })
}

#[uniffi::export]
impl PluginSessionStore {
    #[uniffi::constructor]
    pub fn open(path: &str) -> Result<Arc<Self>, PluginSessionError> {
        let conn = Connection::open(path)?;
        let store = Arc::new(Self {
            conn: Mutex::new(conn),
        });
        store.init_schema()?;
        Ok(store)
    }

    /// Хост-инициатор создаёт сессию. Приглашённые ещё не имеют права
    /// получать/отправлять plugin-peer, пока явно не примут приглашение.
    pub fn create_session(
        &self,
        session_id: &str,
        game_id: &str,
        plugin_id: &str,
        host_peer_id: &str,
        invited_peers: Vec<String>,
        now_ms: u64,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        if ![session_id, game_id, plugin_id, host_peer_id]
            .iter()
            .all(|value| valid_id(value))
        {
            return Err(PluginSessionError::InvalidState(
                "invalid session/game/plugin/peer id".into(),
            ));
        }
        let mut invited = invited_peers;
        invited.sort();
        invited.dedup();
        if invited.is_empty() || invited.iter().any(|peer| peer == host_peer_id) {
            return Err(PluginSessionError::InvalidState(
                "need distinct invited peers, host cannot invite self".into(),
            ));
        }
        if invited.iter().any(|peer| !valid_id(peer)) {
            return Err(PluginSessionError::InvalidState(
                "invalid invited peer id".into(),
            ));
        }
        {
            let mut conn = self.lock()?;
            let transaction = conn.transaction()?;
            transaction.execute(
                "INSERT INTO plugin_sessions
                 (session_id, game_id, plugin_id, host_peer_id, closed, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![session_id, game_id, plugin_id, host_peer_id, now_ms as i64],
            )?;
            transaction.execute(
                "INSERT INTO plugin_session_peers (session_id, peer_id, state)
                 VALUES (?1, ?2, 'accepted')",
                params![session_id, host_peer_id],
            )?;
            for peer in &invited {
                transaction.execute(
                    "INSERT INTO plugin_session_peers (session_id, peer_id, state)
                     VALUES (?1, ?2, 'invited')",
                    params![session_id, peer],
                )?;
            }
            transaction.commit()?;
        }
        self.session(session_id)
    }

    /// Импортирует адресное приглашение на устройстве получателя. Право
    /// отправить это приглашение проверяет Android-хост по своей связи с
    /// host_peer_id; до accept локальный плагин не может получать сообщения.
    pub fn import_invitation(
        &self,
        session_id: &str,
        game_id: &str,
        plugin_id: &str,
        host_peer_id: &str,
        local_peer_id: &str,
        now_ms: u64,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        if ![session_id, game_id, plugin_id, host_peer_id, local_peer_id]
            .iter()
            .all(|value| valid_id(value))
            || host_peer_id == local_peer_id
        {
            return Err(PluginSessionError::InvalidState(
                "invalid invitation identity".into(),
            ));
        }
        {
            let mut conn = self.lock()?;
            let transaction = conn.transaction()?;
            let exists: i64 = transaction.query_row(
                "SELECT COUNT(*) FROM plugin_sessions WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )?;
            if exists > 0 {
                return Err(PluginSessionError::InvalidState(
                    "session already exists".into(),
                ));
            }
            transaction.execute(
                "INSERT INTO plugin_sessions
                 (session_id, game_id, plugin_id, host_peer_id, closed, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, ?5)",
                params![session_id, game_id, plugin_id, host_peer_id, now_ms as i64],
            )?;
            transaction.execute(
                "INSERT INTO plugin_session_peers (session_id, peer_id, state)
                 VALUES (?1, ?2, 'accepted')",
                params![session_id, host_peer_id],
            )?;
            transaction.execute(
                "INSERT INTO plugin_session_peers (session_id, peer_id, state)
                 VALUES (?1, ?2, 'invited')",
                params![session_id, local_peer_id],
            )?;
            transaction.commit()?;
        }
        self.session(session_id)
    }

    pub fn accept_invite(
        &self,
        session_id: &str,
        peer_id: &str,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        self.change_invite_state(session_id, peer_id, "accepted")
    }

    pub fn decline_invite(
        &self,
        session_id: &str,
        peer_id: &str,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        self.change_invite_state(session_id, peer_id, "declined")
    }

    pub fn session(&self, session_id: &str) -> Result<PluginSessionInfo, PluginSessionError> {
        let conn = self.lock()?;
        Self::load_session(&conn, session_id)
    }

    /// Разрешён ли отправитель как участник принятой открытой сессии.
    pub fn can_send(
        &self,
        session_id: &str,
        sender_peer_id: &str,
    ) -> Result<bool, PluginSessionError> {
        let conn = self.lock()?;
        let state: Option<(bool, String)> = conn
            .query_row(
                "SELECT s.closed, p.state FROM plugin_sessions s
                 JOIN plugin_session_peers p ON p.session_id = s.session_id
                 WHERE s.session_id = ?1 AND p.peer_id = ?2",
                params![session_id, sender_peer_id],
                |row| Ok((row.get::<_, i64>(0)? != 0, row.get(1)?)),
            )
            .optional()?;
        Ok(matches!(state, Some((false, ref state)) if state == "accepted"))
    }

    /// Только принявшие участники. Приглашённые и отказавшиеся исключены.
    pub fn delivery_recipients(&self, session_id: &str) -> Result<Vec<String>, PluginSessionError> {
        let conn = self.lock()?;
        let closed: i64 = conn
            .query_row(
                "SELECT closed FROM plugin_sessions WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .optional()?
            .ok_or_else(|| PluginSessionError::InvalidState("session not found".into()))?;
        if closed != 0 {
            return Ok(Vec::new());
        }
        let mut statement = conn.prepare(
            "SELECT peer_id FROM plugin_session_peers
             WHERE session_id = ?1 AND state = 'accepted' ORDER BY peer_id",
        )?;
        let rows = statement.query_map(params![session_id], |row| row.get::<_, String>(0))?;
        let mut peers = Vec::new();
        for peer in rows {
            peers.push(peer?);
        }
        Ok(peers)
    }

    /// Закрыть сессию может только её инициатор. После закрытия delivery
    /// recipients и can_send всегда отрицательны.
    pub fn close_session(
        &self,
        session_id: &str,
        host_peer_id: &str,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        let conn = self.lock()?;
        let changed = conn.execute(
            "UPDATE plugin_sessions SET closed = 1
             WHERE session_id = ?1 AND host_peer_id = ?2",
            params![session_id, host_peer_id],
        )?;
        if changed == 0 {
            return Err(PluginSessionError::InvalidState(
                "only host can close an existing session".into(),
            ));
        }
        Self::load_session(&conn, session_id)
    }

    /// Открытые сессии, где peer явно принял участие. Приглашённые без
    /// accept не появляются. Закрытые сессии также исключены.
    pub fn sessions_for_peer(
        &self,
        peer_id: &str,
    ) -> Result<Vec<PluginSessionInfo>, PluginSessionError> {
        let ids = {
            let conn = self.lock()?;
            let mut statement = conn.prepare(
                "SELECT s.session_id FROM plugin_sessions s
                 JOIN plugin_session_peers p ON p.session_id = s.session_id
                 WHERE p.peer_id = ?1 AND p.state = 'accepted' AND s.closed = 0
                 ORDER BY s.created_at ASC, s.session_id ASC",
            )?;
            let rows = statement.query_map(params![peer_id], |row| row.get::<_, String>(0))?;
            let mut ids = Vec::new();
            for id in rows {
                ids.push(id?);
            }
            ids
        };
        let mut sessions = Vec::new();
        for id in ids {
            sessions.push(self.session(&id)?);
        }
        Ok(sessions)
    }
}

impl PluginSessionStore {
    fn lock(&self) -> Result<MutexGuard<'_, Connection>, PluginSessionError> {
        self.conn
            .lock()
            .map_err(|_| PluginSessionError::Database("session mutex poisoned".into()))
    }

    fn init_schema(&self) -> Result<(), PluginSessionError> {
        let conn = self.lock()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS plugin_sessions (
                 session_id TEXT PRIMARY KEY,
                 game_id TEXT NOT NULL,
                 plugin_id TEXT NOT NULL,
                 host_peer_id TEXT NOT NULL,
                 closed INTEGER NOT NULL DEFAULT 0,
                 created_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS plugin_session_peers (
                 session_id TEXT NOT NULL,
                 peer_id TEXT NOT NULL,
                 state TEXT NOT NULL,
                 PRIMARY KEY (session_id, peer_id)
             );",
        )?;
        Ok(())
    }

    fn load_session(
        conn: &Connection,
        session_id: &str,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        let (game_id, plugin_id, host_peer_id, closed): (String, String, String, i64) = conn
            .query_row(
                "SELECT game_id, plugin_id, host_peer_id, closed
                 FROM plugin_sessions WHERE session_id = ?1",
                params![session_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()?
            .ok_or_else(|| PluginSessionError::InvalidState("session not found".into()))?;
        let mut invited = Vec::new();
        let mut accepted = Vec::new();
        let mut statement = conn.prepare(
            "SELECT peer_id, state FROM plugin_session_peers
             WHERE session_id = ?1 ORDER BY peer_id",
        )?;
        let rows = statement.query_map(params![session_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (peer, state) = row?;
            match state.as_str() {
                "invited" => invited.push(peer),
                "accepted" => accepted.push(peer),
                _ => {}
            }
        }
        Ok(PluginSessionInfo {
            session_id: session_id.to_owned(),
            game_id,
            plugin_id,
            host_peer_id,
            closed: closed != 0,
            invited_peers: invited,
            accepted_peers: accepted,
        })
    }

    fn change_invite_state(
        &self,
        session_id: &str,
        peer_id: &str,
        target_state: &str,
    ) -> Result<PluginSessionInfo, PluginSessionError> {
        {
            let conn = self.lock()?;
            let current: Option<(bool, String)> = conn
                .query_row(
                    "SELECT s.closed, p.state FROM plugin_sessions s
                     JOIN plugin_session_peers p ON p.session_id = s.session_id
                     WHERE s.session_id = ?1 AND p.peer_id = ?2",
                    params![session_id, peer_id],
                    |row| Ok((row.get::<_, i64>(0)? != 0, row.get(1)?)),
                )
                .optional()?;
            let Some((closed, state)) = current else {
                return Err(PluginSessionError::InvalidState(
                    "invitation not found".into(),
                ));
            };
            if closed {
                return Err(PluginSessionError::InvalidState("session is closed".into()));
            }
            if state == target_state {
                return Self::load_session(&conn, session_id);
            }
            if state != "invited" {
                return Err(PluginSessionError::InvalidState(
                    "invitation already resolved".into(),
                ));
            }
            conn.execute(
                "UPDATE plugin_session_peers SET state = ?1
                 WHERE session_id = ?2 AND peer_id = ?3 AND state = 'invited'",
                params![target_state, session_id, peer_id],
            )?;
        }
        self.session(session_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invited_peer_cannot_participate_until_acceptance() {
        let store = PluginSessionStore::open(":memory:").expect("store");
        let info = store
            .create_session(
                "session-1",
                "chess",
                "com.example.chess",
                "alice",
                vec!["carol".into(), "bob".into()],
                1,
            )
            .expect("create");
        assert_eq!(
            info.invited_peers,
            vec!["bob".to_owned(), "carol".to_owned()]
        );
        assert_eq!(info.accepted_peers, vec!["alice".to_owned()]);
        assert!(store.can_send("session-1", "alice").expect("host"));
        assert!(!store.can_send("session-1", "bob").expect("invited only"));
        assert_eq!(
            store.delivery_recipients("session-1").expect("recipients"),
            vec!["alice".to_owned()]
        );
        let accepted = store.accept_invite("session-1", "bob").expect("accept");
        assert!(accepted.accepted_peers.contains(&"bob".to_owned()));
        assert!(store.can_send("session-1", "bob").expect("accepted sender"));
        assert_eq!(
            store.delivery_recipients("session-1").expect("recipients"),
            vec!["alice".to_owned(), "bob".to_owned()]
        );
        let declined = store.decline_invite("session-1", "carol").expect("decline");
        assert!(!declined.accepted_peers.contains(&"carol".to_owned()));
        assert!(store.accept_invite("session-1", "carol").is_err());
        assert!(!store.can_send("session-1", "dave").expect("outsider"));
    }

    #[test]
    fn imported_invite_requires_local_accept_and_host_can_close() {
        let store = PluginSessionStore::open(":memory:").expect("store");
        let info = store
            .import_invitation("session-2", "chess", "com.example.chess", "alice", "bob", 5)
            .expect("import");
        assert_eq!(info.invited_peers, vec!["bob".to_owned()]);
        assert!(!store.can_send("session-2", "bob").expect("not accepted"));
        store.accept_invite("session-2", "bob").expect("accept");
        assert!(store.can_send("session-2", "bob").expect("accepted"));
        assert!(store.close_session("session-2", "bob").is_err());
        let closed = store
            .close_session("session-2", "alice")
            .expect("host closes");
        assert!(closed.closed);
        assert!(!store.can_send("session-2", "alice").expect("closed"));
        assert!(store
            .delivery_recipients("session-2")
            .expect("closed recipients")
            .is_empty());
    }

    #[test]
    fn rejects_self_invitation_duplicate_session_and_invalid_id() {
        let store = PluginSessionStore::open(":memory:").expect("store");
        assert!(store
            .create_session("s", "g", "p", "alice", vec!["alice".into()], 1)
            .is_err());
        assert!(store
            .create_session("", "g", "p", "alice", vec!["bob".into()], 1)
            .is_err());
        store
            .create_session("s", "g", "p", "alice", vec!["bob".into()], 1)
            .expect("valid");
        assert!(store
            .create_session("s", "g", "p", "alice", vec!["carol".into()], 2)
            .is_err());
    }

    #[test]
    fn lists_only_open_accepted_sessions_for_peer() {
        let store = PluginSessionStore::open(":memory:").expect("store");
        store
            .create_session("s1", "g", "p", "alice", vec!["bob".into()], 1)
            .expect("create");
        assert!(store.sessions_for_peer("bob").expect("bob").is_empty());
        store
            .create_session("s2", "g", "p", "alice", vec!["bob".into()], 2)
            .expect("create");
        store.accept_invite("s1", "bob").expect("accept");
        let listed = store.sessions_for_peer("bob").expect("list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].session_id, "s1");
        store.close_session("s1", "alice").expect("close");
        assert!(store.sessions_for_peer("bob").expect("after close").is_empty());
    }
}
