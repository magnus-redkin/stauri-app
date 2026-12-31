//! Application-side storage of the Logos adapter (`app.db`).
//!
//! `libchat` does not store message bodies and in the pinned revision restores
//! conversations only partly, so everything a chat UI needs to show after a
//! restart lives next to its encrypted `chat.db`:
//!
//! - messages go through `message-store` (`message_store_*` tables), with the
//!   conversation id as the chat id;
//! - conversations get the adapter's own `app_conversations` table: class,
//!   protocol, group title and description, members and activity timestamps.
//!
//! The connection is unencrypted for now; the notes module's rules on keys and
//! logging apply to the bodies kept here.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use message_store::rusqlite::{self, Connection, params};
use message_store::{Message, MessageStore, StoredMessage};

/// One row of the adapter's conversation table.
#[derive(Debug, Clone)]
pub struct Conversation {
    pub convo_id: String,
    /// `direct` or `group`.
    pub class: String,
    /// Protocol name reported by libchat (`DirectV1`, `GroupV1`, `GroupV3`).
    pub protocol: Option<String>,
    pub title: String,
    pub description: String,
    pub members: Vec<String>,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS app_conversations (
    convo_id TEXT PRIMARY KEY,
    class TEXT NOT NULL,
    protocol TEXT,
    title TEXT NOT NULL DEFAULT '',
    description TEXT NOT NULL DEFAULT '',
    members TEXT NOT NULL DEFAULT '[]',
    created_at_ms INTEGER NOT NULL,
    last_activity_ms INTEGER NOT NULL
);
";

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct AppStore {
    conn: Connection,
}

impl AppStore {
    /// Opens `app.db`, creating the message-store tables and the conversation
    /// table when needed.
    ///
    /// # Errors
    /// Returns the SQLite error when the file cannot be opened or migrated.
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::from_conn(Connection::open(path)?)
    }

    fn from_conn(mut conn: Connection) -> rusqlite::Result<Self> {
        MessageStore::migrate(&mut conn)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn })
    }

    /// Records a message body and bumps the conversation's activity time.
    ///
    /// # Errors
    /// Returns the SQLite error from `message-store`.
    pub fn record_message(&self, message: &Message) -> rusqlite::Result<i64> {
        let seq = MessageStore::new(&self.conn).record(message)?;
        self.conn.execute(
            "UPDATE app_conversations SET last_activity_ms = ?2 WHERE convo_id = ?1",
            params![message.convo_id, message.timestamp_ms],
        )?;
        Ok(seq)
    }

    /// Marks a sent message delivered by its conversation and message id.
    ///
    /// # Errors
    /// Returns the SQLite error from `message-store`.
    pub fn mark_delivered(&self, convo_id: &str, message_id: &str) -> rusqlite::Result<bool> {
        MessageStore::new(&self.conn).mark_delivered(convo_id, message_id)
    }

    /// The newest `limit` stored messages of a conversation, oldest first.
    ///
    /// # Errors
    /// Returns the SQLite error from `message-store`.
    pub fn messages(&self, convo_id: &str, limit: usize) -> rusqlite::Result<Vec<StoredMessage>> {
        MessageStore::new(&self.conn).messages(convo_id, None, limit)
    }

    /// The stored class (`direct`/`group`) of a conversation, if it is known.
    ///
    /// # Errors
    /// Returns the SQLite error when the query fails.
    pub fn class_of(&self, convo_id: &str) -> rusqlite::Result<Option<String>> {
        match self.conn.query_row(
            "SELECT class FROM app_conversations WHERE convo_id = ?1",
            [convo_id],
            |row| row.get(0),
        ) {
            Ok(class) => Ok(Some(class)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Description of a stored conversation, if it is known.
    ///
    /// # Errors
    /// Returns the SQLite error when the query fails.
    pub fn description_of(&self, convo_id: &str) -> rusqlite::Result<Option<String>> {
        match self.conn.query_row(
            "SELECT description FROM app_conversations WHERE convo_id = ?1",
            [convo_id],
            |row| row.get(0),
        ) {
            Ok(description) => Ok(Some(description)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Stored title and description of a conversation, if it is known.
    ///
    /// # Errors
    /// Returns the SQLite error when the query fails.
    pub fn title_and_description(
        &self,
        convo_id: &str,
    ) -> rusqlite::Result<Option<(String, String)>> {
        match self.conn.query_row(
            "SELECT title, description FROM app_conversations WHERE convo_id = ?1",
            [convo_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ) {
            Ok(pair) => Ok(Some(pair)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Conversations stored with exactly this description, newest activity
    /// first.
    ///
    /// # Errors
    /// Returns the SQLite error when the query fails.
    pub fn conversations_by_description(
        &self,
        description: &str,
    ) -> rusqlite::Result<Vec<Conversation>> {
        let mut stmt = self.conn.prepare(
            "SELECT convo_id, class, protocol, title, description, members
             FROM app_conversations WHERE description = ?1
             ORDER BY last_activity_ms DESC, convo_id",
        )?;
        let rows = stmt.query_map([description], |row| {
            let members: String = row.get(5)?;
            Ok(Conversation {
                convo_id: row.get(0)?,
                class: row.get(1)?,
                protocol: row.get(2)?,
                title: row.get(3)?,
                description: row.get(4)?,
                members: serde_json::from_str(&members).unwrap_or_default(),
            })
        })?;
        rows.collect()
    }

    /// Every stored message of a conversation, oldest first.
    ///
    /// # Errors
    /// Returns the SQLite error from `message-store`.
    pub fn all_messages(&self, convo_id: &str) -> rusqlite::Result<Vec<StoredMessage>> {
        let store = MessageStore::new(&self.conn);
        let mut all: Vec<StoredMessage> = Vec::new();
        let mut before: Option<i64> = None;
        loop {
            let page = store.messages(convo_id, before, 500)?;
            let Some(first) = page.first().map(|m| m.seq) else {
                break;
            };
            let short = page.len() < 500;
            all.extend(page);
            if short || Some(first) == before {
                break;
            }
            before = Some(first);
        }
        all.sort_by_key(|m| m.seq);
        Ok(all)
    }

    /// Inserts or replaces a conversation row as a whole. `created_at_ms` is
    /// kept from the first save.
    ///
    /// # Errors
    /// Returns the SQLite error when the insert fails.
    pub fn save_conversation(&self, convo: &Conversation) -> rusqlite::Result<()> {
        let members = serde_json::to_string(&convo.members).unwrap_or_else(|_| "[]".into());
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO app_conversations (
                convo_id, class, protocol, title, description, members,
                created_at_ms, last_activity_ms
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
            ON CONFLICT(convo_id) DO UPDATE SET
                class = excluded.class,
                protocol = COALESCE(excluded.protocol, app_conversations.protocol),
                title = excluded.title,
                description = excluded.description,
                members = excluded.members",
            params![
                convo.convo_id,
                convo.class,
                convo.protocol,
                convo.title,
                convo.description,
                members,
                now,
            ],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use message_store::Direction;

    fn store() -> AppStore {
        AppStore::from_conn(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn convo(id: &str, class: &str) -> Conversation {
        Conversation {
            convo_id: id.into(),
            class: class.into(),
            protocol: Some("GroupV3".into()),
            title: "Team".into(),
            description: "desc".into(),
            members: vec!["alice".into(), "bob".into()],
        }
    }

    fn message(convo_id: &str, direction: Direction, content: &str) -> Message {
        Message {
            chat_id: convo_id.into(),
            convo_id: convo_id.into(),
            direction,
            sender_account: Some("alice".into()),
            sender_installation: Some("alice-inst".into()),
            message_id: Some(content.into()),
            timestamp_ms: 1_800_000_000_000,
            content: content.as_bytes().to_vec(),
        }
    }

    #[test]
    fn a_conversation_round_trips_with_class_title_and_members() {
        let store = store();
        store.save_conversation(&convo("c1", "group")).unwrap();
        assert_eq!(store.class_of("c1").unwrap().as_deref(), Some("group"));
        assert_eq!(store.class_of("other").unwrap(), None);

        // Saving again updates the row and keeps a missing protocol from wiping
        // the stored one.
        let mut updated = convo("c1", "direct");
        updated.protocol = None;
        updated.title = "Renamed".into();
        store.save_conversation(&updated).unwrap();
        assert_eq!(store.class_of("c1").unwrap().as_deref(), Some("direct"));
        let (title, protocol): (String, Option<String>) = store
            .conn
            .query_row(
                "SELECT title, protocol FROM app_conversations WHERE convo_id = 'c1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(title, "Renamed");
        assert_eq!(protocol.as_deref(), Some("GroupV3"));
    }

    #[test]
    fn messages_keep_direction_sender_order_and_delivery() {
        let store = store();
        store.save_conversation(&convo("c1", "group")).unwrap();
        store
            .record_message(&message("c1", Direction::Sent, "first"))
            .unwrap();
        store
            .record_message(&message("c1", Direction::Received, "second"))
            .unwrap();

        let page = store.messages("c1", 10).unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].message.content, b"first");
        assert_eq!(page[0].message.direction, Direction::Sent);
        assert_eq!(page[1].message.content, b"second");
        assert_eq!(page[1].message.direction, Direction::Received);

        assert!(store.mark_delivered("c1", "first").unwrap());
        assert!(!store.mark_delivered("c1", "first").unwrap());
        assert!(!store.mark_delivered("c1", "missing").unwrap());
        let page = store.messages("c1", 10).unwrap();
        assert!(page[0].delivered);
        assert!(!page[1].delivered);
    }
}
