//! SQLite store: dedup receipts, session reducer and revisioned change log (spec §3, §8, §9).

use crate::event::{Event, Scope, Status, WindowHint};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};

pub use rusqlite::Error as DbError;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub host_id: String,
    pub agent_type: String,
    pub session_id: String,
    pub status: Status,
    /// Turn ID from the source, when it provides one.
    pub turn_id: Option<String>,
    pub turn_count: u32,
    pub project_name: Option<String>,
    pub window_hint: Option<WindowHint>,
    /// A turn finished and the user has not looked at it yet.
    pub unseen: bool,
    /// The user asked to be reminded of this turn later, not before this time.
    #[serde(default)]
    pub snoozed_until: Option<DateTime<Utc>>,
    /// Restored from disk after a restart; no fresh event has confirmed it yet.
    pub needs_verify: bool,
    pub updated_at: DateTime<Utc>,
    pub revision: i64,
}

/// Identifies one session row (spec §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionKey {
    pub host_id: String,
    pub agent_type: String,
    pub session_id: String,
}

/// What the user did with a finished turn on the widget (spec §9 mark_seen / snooze_turn).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Attention {
    Seen,
    SnoozeUntil(DateTime<Utc>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub host_id: String,
    pub agent_type: String,
    pub event_id: String,
    pub project_name: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    Session(Session),
    Notification(Notification),
}

/// One SSE batch: `{"revision": n, "session": {...}}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub revision: i64,
    #[serde(flatten)]
    pub change: Change,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub revision: i64,
    pub sessions: Vec<Session>,
    pub notifications: Vec<Notification>,
}

#[derive(Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // returned once per request, never stored
pub enum Ingest {
    /// Stored. `change` is None when the event was older than the state it would replace.
    Accepted {
        revision: i64,
        change: Option<ChangeRecord>,
    },
    Duplicate {
        revision: i64,
    },
    Conflict,
}

const SCHEMA_V1: &str = "
CREATE TABLE sessions (
  host_id TEXT NOT NULL, agent_type TEXT NOT NULL, session_id TEXT NOT NULL, data TEXT NOT NULL,
  PRIMARY KEY (host_id, agent_type, session_id));
CREATE TABLE notifications (revision INTEGER PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE event_receipts (
  host_id TEXT NOT NULL, event_id TEXT NOT NULL, fingerprint TEXT NOT NULL,
  revision INTEGER NOT NULL, received_at TEXT NOT NULL,
  PRIMARY KEY (host_id, event_id));
CREATE TABLE changes (revision INTEGER PRIMARY KEY, data TEXT NOT NULL);
PRAGMA user_version = 1;
";

/// v2: changes carry their creation time (Unix seconds) so old ones can be pruned (spec §9).
const MIGRATE_V2: &str = "
ALTER TABLE changes ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
UPDATE changes SET created_at = unixepoch();
PRAGMA user_version = 2;
";

const KEEP_CHANGES_DAYS: i64 = 7;
const KEEP_RECEIPTS_DAYS: i64 = 30;
const PRUNE_BATCH: i64 = 500;

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> rusqlite::Result<Self> {
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < 1 {
            conn.execute_batch(SCHEMA_V1)?;
        }
        if version < 2 {
            conn.execute_batch(MIGRATE_V2)?;
        }
        let mut store = Store { conn };
        let tx = store.conn.transaction()?;
        for mut session in load_sessions(&tx)? {
            session.needs_verify = true;
            put_session(&tx, &session)?;
        }
        tx.commit()?;
        Ok(store)
    }

    pub fn revision(&self) -> rusqlite::Result<i64> {
        current_revision(&self.conn)
    }

    /// Validated event in, one transaction: receipt, state change and change-log row.
    pub fn ingest(&mut self, event: &Event) -> rusqlite::Result<Ingest> {
        // message is opt-in content (spec §8), so it never reaches disk, not even in the fingerprint.
        let fingerprint = to_json(&Event {
            message: None,
            ..event.clone()
        });
        let tx = self.conn.transaction()?;
        let prior: Option<(String, i64)> = tx
            .query_row(
                "SELECT fingerprint, revision FROM event_receipts WHERE host_id = ?1 AND event_id = ?2",
                params![event.host_id, event.event_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((prior_fingerprint, revision)) = prior {
            return Ok(if prior_fingerprint == fingerprint {
                Ingest::Duplicate { revision }
            } else {
                Ingest::Conflict
            });
        }

        let next = current_revision(&tx)? + 1;
        let change = match event.scope {
            Scope::Session => apply_session(&tx, event, next)?.map(Change::Session),
            Scope::Application => {
                let notification = Notification {
                    host_id: event.host_id.clone(),
                    agent_type: event.agent_type.clone(),
                    event_id: event.event_id.clone(),
                    project_name: event.project_name.clone(),
                    timestamp: event.timestamp,
                    revision: next,
                };
                tx.execute(
                    "INSERT INTO notifications (revision, data) VALUES (?1, ?2)",
                    params![next, to_json(&notification)],
                )?;
                Some(Change::Notification(notification))
            }
        };
        let record = change.map(|change| ChangeRecord {
            revision: next,
            change,
        });
        let revision = match &record {
            Some(r) => {
                tx.execute(
                    "INSERT INTO changes (revision, data, created_at) VALUES (?1, ?2, unixepoch())",
                    params![r.revision, to_json(&r.change)],
                )?;
                r.revision
            }
            None => next - 1,
        };
        tx.execute(
            "INSERT INTO event_receipts (host_id, event_id, fingerprint, revision, received_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                event.host_id,
                event.event_id,
                fingerprint,
                revision,
                Utc::now().to_rfc3339()
            ],
        )?;
        tx.commit()?;
        Ok(Ingest::Accepted {
            revision,
            change: record,
        })
    }

    /// Sessions, notifications and revision from one consistent read.
    pub fn snapshot(&mut self) -> rusqlite::Result<Snapshot> {
        let tx = self.conn.transaction()?;
        let snapshot = Snapshot {
            revision: current_revision(&tx)?,
            sessions: load_sessions(&tx)?,
            notifications: load_json(
                &tx,
                "SELECT data FROM notifications ORDER BY revision DESC LIMIT 100",
                [],
            )?,
        };
        tx.commit()?;
        Ok(snapshot)
    }

    /// Applies a widget action to `turn_count` of a session. None when nothing changed, or the
    /// turn is no longer current (a newer turn started after the click).
    pub fn set_attention(
        &mut self,
        key: &SessionKey,
        turn_count: u32,
        attention: Attention,
    ) -> rusqlite::Result<Option<ChangeRecord>> {
        let tx = self.conn.transaction()?;
        let Some(mut session) = tx
            .query_row(
                "SELECT data FROM sessions WHERE host_id = ?1 AND agent_type = ?2 AND session_id = ?3",
                params![key.host_id, key.agent_type, key.session_id],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(|data| from_json::<Session>(&data))
        else {
            return Ok(None);
        };
        if session.turn_count != turn_count {
            return Ok(None);
        }
        let before = session.clone();
        match attention {
            Attention::Seen => {
                session.unseen = false;
                session.snoozed_until = None;
            }
            Attention::SnoozeUntil(until) => session.snoozed_until = Some(until),
        }
        if session == before {
            return Ok(None);
        }
        let revision = current_revision(&tx)? + 1;
        session.revision = revision;
        put_session(&tx, &session)?;
        let change = Change::Session(session);
        tx.execute(
            "INSERT INTO changes (revision, data, created_at) VALUES (?1, ?2, unixepoch())",
            params![revision, to_json(&change)],
        )?;
        tx.commit()?;
        Ok(Some(ChangeRecord { revision, change }))
    }

    /// Oldest revision still in the change log; a cursor before it needs a fresh snapshot.
    pub fn oldest_change(&self) -> rusqlite::Result<Option<i64>> {
        self.conn
            .query_row("SELECT MIN(revision) FROM changes", [], |r| r.get(0))
    }

    /// Drops changes older than 7 days (never the newest, which carries the current revision),
    /// receipts older than 30 days and notifications no longer covered by the change log.
    /// Deletes in small batches so a hook never waits long on the store. Returns rows removed.
    pub fn prune(&self, now: DateTime<Utc>) -> rusqlite::Result<usize> {
        let changes_cutoff = (now - chrono::Duration::days(KEEP_CHANGES_DAYS)).timestamp();
        let receipts_cutoff = (now - chrono::Duration::days(KEEP_RECEIPTS_DAYS)).to_rfc3339();
        // Each statement deletes at most PRUNE_BATCH rows; repeat until a batch comes up short.
        let drain = |sql: &str, cutoff: &dyn rusqlite::ToSql| -> rusqlite::Result<usize> {
            let mut removed = 0;
            loop {
                let n = self.conn.execute(sql, params![cutoff, PRUNE_BATCH])?;
                removed += n;
                if n < PRUNE_BATCH as usize {
                    return Ok(removed);
                }
            }
        };
        let mut removed = drain(
            "DELETE FROM changes WHERE revision IN (SELECT revision FROM changes
             WHERE created_at < ?1 AND revision < (SELECT MAX(revision) FROM changes) LIMIT ?2)",
            &changes_cutoff,
        )?;
        removed += drain(
            "DELETE FROM event_receipts WHERE rowid IN
             (SELECT rowid FROM event_receipts WHERE received_at < ?1 LIMIT ?2)",
            &receipts_cutoff,
        )?;
        let oldest = self.oldest_change()?.unwrap_or(0);
        removed += drain(
            "DELETE FROM notifications WHERE revision IN
             (SELECT revision FROM notifications WHERE revision < ?1 LIMIT ?2)",
            &oldest,
        )?;
        Ok(removed)
    }

    pub fn changes_since(&self, after: i64) -> rusqlite::Result<Vec<ChangeRecord>> {
        let mut stmt = self
            .conn
            .prepare("SELECT revision, data FROM changes WHERE revision > ?1 ORDER BY revision")?;
        let rows = stmt.query_map([after], |r| {
            Ok(ChangeRecord {
                revision: r.get(0)?,
                change: from_json(&r.get::<_, String>(1)?),
            })
        })?;
        rows.collect()
    }
}

fn finished(status: Status) -> bool {
    matches!(status, Status::Completed | Status::Error)
}

/// The reducer (spec §8). Returns None when the event is older than the stored state.
fn apply_session(
    conn: &Connection,
    event: &Event,
    revision: i64,
) -> rusqlite::Result<Option<Session>> {
    let session_id = event.session_id.clone().expect("validated: session scope");
    let status = event.status.expect("validated: session scope");
    let prev: Option<Session> = conn
        .query_row(
            "SELECT data FROM sessions WHERE host_id = ?1 AND agent_type = ?2 AND session_id = ?3",
            params![event.host_id, event.agent_type, session_id],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .map(|data| from_json(&data));

    let session = match prev {
        // A late event never overrides newer state.
        Some(prev) if event.timestamp < prev.updated_at => return Ok(None),
        Some(prev) => {
            let new_turn = match &event.turn_id {
                Some(turn) => prev.turn_id.as_ref() != Some(turn),
                // No turn IDs from the source: a turn starts when work resumes from rest.
                None => {
                    status == Status::Running
                        && !matches!(prev.status, Status::Running | Status::WaitingPermission)
                }
            };
            Session {
                turn_id: event
                    .turn_id
                    .clone()
                    .or(if new_turn { None } else { prev.turn_id }),
                turn_count: prev.turn_count + u32::from(new_turn),
                unseen: finished(status) || (!new_turn && prev.unseen),
                snoozed_until: if new_turn { None } else { prev.snoozed_until },
                project_name: event.project_name.clone().or(prev.project_name),
                window_hint: event.window_hint.clone().or(prev.window_hint),
                ..new_session(event, session_id, status, revision)
            }
        }
        None => Session {
            turn_count: u32::from(event.turn_id.is_some() || status == Status::Running),
            ..new_session(event, session_id, status, revision)
        },
    };
    put_session(conn, &session)?;
    Ok(Some(session))
}

fn new_session(event: &Event, session_id: String, status: Status, revision: i64) -> Session {
    Session {
        host_id: event.host_id.clone(),
        agent_type: event.agent_type.clone(),
        session_id,
        status,
        turn_id: event.turn_id.clone(),
        turn_count: 0,
        project_name: event.project_name.clone(),
        window_hint: event.window_hint.clone(),
        unseen: finished(status),
        snoozed_until: None,
        needs_verify: false,
        updated_at: event.timestamp,
        revision,
    }
}

fn put_session(conn: &Connection, s: &Session) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO sessions (host_id, agent_type, session_id, data) VALUES (?1, ?2, ?3, ?4)",
        params![s.host_id, s.agent_type, s.session_id, to_json(s)],
    )?;
    Ok(())
}

fn load_sessions(conn: &Connection) -> rusqlite::Result<Vec<Session>> {
    load_json(
        conn,
        "SELECT data FROM sessions ORDER BY host_id, agent_type, session_id",
        [],
    )
}

fn load_json<T: DeserializeOwned>(
    conn: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> rusqlite::Result<Vec<T>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |r| Ok(from_json(&r.get::<_, String>(0)?)))?;
    rows.collect()
}

fn current_revision(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COALESCE(MAX(revision), 0) FROM changes", [], |r| {
        r.get(0)
    })
}

fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data serializes")
}

fn from_json<T: DeserializeOwned>(data: &str) -> T {
    serde_json::from_str(data).expect("rows are written by to_json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{EventKind, Source};

    fn event(id: &str, status: Status, secs: i64) -> Event {
        Event {
            schema_version: 1,
            event_id: id.into(),
            host_id: "h".into(),
            agent_type: "claude-code".into(),
            scope: Scope::Session,
            source: Source::Hook,
            session_id: Some("s1".into()),
            turn_id: None,
            status: Some(status),
            event_kind: None,
            project_name: Some("P".into()),
            message: None,
            window_hint: None,
            source_sequence: None,
            timestamp: DateTime::from_timestamp(secs, 0).unwrap(),
        }
    }

    fn only_session(store: &mut Store) -> Session {
        let mut sessions = store.snapshot().unwrap().sessions;
        assert_eq!(sessions.len(), 1);
        sessions.remove(0)
    }

    #[test]
    fn dedup_by_host_and_event_id() {
        let mut store = Store::open_in_memory().unwrap();
        let e = event("e1", Status::Running, 10);
        assert!(matches!(
            store.ingest(&e).unwrap(),
            Ingest::Accepted {
                revision: 1,
                change: Some(_)
            }
        ));
        assert_eq!(store.ingest(&e).unwrap(), Ingest::Duplicate { revision: 1 });
        let different = event("e1", Status::Completed, 10);
        assert_eq!(store.ingest(&different).unwrap(), Ingest::Conflict);
        let other_host = Event {
            host_id: "h2".into(),
            ..e
        };
        assert!(matches!(
            store.ingest(&other_host).unwrap(),
            Ingest::Accepted { revision: 2, .. }
        ));
    }

    #[test]
    fn two_prompts_are_two_turns_on_one_row() {
        let mut store = Store::open_in_memory().unwrap();
        for (i, status) in [
            Status::Idle,
            Status::Running,
            Status::WaitingPermission,
            Status::Running,
            Status::Completed,
            Status::Running,
            Status::Completed,
        ]
        .into_iter()
        .enumerate()
        {
            store
                .ingest(&event(&format!("e{i}"), status, i as i64))
                .unwrap();
        }
        let s = only_session(&mut store);
        assert_eq!(s.turn_count, 2);
        assert_eq!(s.status, Status::Completed);
        assert!(s.unseen);
    }

    #[test]
    fn new_turn_clears_unseen_and_late_event_is_ignored() {
        let mut store = Store::open_in_memory().unwrap();
        store.ingest(&event("a", Status::Completed, 10)).unwrap();
        store.ingest(&event("b", Status::Running, 20)).unwrap();
        assert!(!only_session(&mut store).unseen);

        let late = store.ingest(&event("c", Status::Completed, 15)).unwrap();
        assert_eq!(
            late,
            Ingest::Accepted {
                revision: 2,
                change: None
            }
        );
        assert_eq!(only_session(&mut store).status, Status::Running);
        // A retry of the ignored event is still recognised.
        assert_eq!(
            store.ingest(&event("c", Status::Completed, 15)).unwrap(),
            Ingest::Duplicate { revision: 2 }
        );
    }

    #[test]
    fn source_turn_ids_drive_turns() {
        let mut store = Store::open_in_memory().unwrap();
        let with_turn = |id: &str, turn: &str, status, secs| Event {
            turn_id: Some(turn.into()),
            ..event(id, status, secs)
        };
        store
            .ingest(&with_turn("a", "t1", Status::Running, 1))
            .unwrap();
        store
            .ingest(&with_turn("b", "t1", Status::Completed, 2))
            .unwrap();
        store
            .ingest(&with_turn("c", "t2", Status::WaitingPermission, 3))
            .unwrap();
        let s = only_session(&mut store);
        assert_eq!(
            (s.turn_count, s.turn_id.as_deref(), s.unseen),
            (2, Some("t2"), false)
        );
    }

    #[test]
    fn application_notifications_do_not_create_sessions() {
        let mut store = Store::open_in_memory().unwrap();
        let toast = Event {
            scope: Scope::Application,
            source: Source::OsNotification,
            session_id: None,
            status: None,
            event_kind: Some(EventKind::Notification),
            ..event("toast", Status::Idle, 1)
        };
        store.ingest(&toast).unwrap();
        let snap = store.snapshot().unwrap();
        assert!(snap.sessions.is_empty());
        assert_eq!(snap.notifications.len(), 1);
    }

    #[test]
    fn mark_seen_and_snooze_apply_only_to_the_current_turn() {
        let mut store = Store::open_in_memory().unwrap();
        let key = SessionKey {
            host_id: "h".into(),
            agent_type: "claude-code".into(),
            session_id: "s1".into(),
        };
        store.ingest(&event("a", Status::Running, 1)).unwrap();
        store.ingest(&event("b", Status::Completed, 2)).unwrap();
        assert!(only_session(&mut store).unseen);

        let until = DateTime::from_timestamp(100, 0).unwrap();
        let snoozed = store
            .set_attention(&key, 1, Attention::SnoozeUntil(until))
            .unwrap()
            .unwrap();
        assert_eq!(snoozed.revision, 3);
        assert_eq!(only_session(&mut store).snoozed_until, Some(until));
        assert_eq!(store.changes_since(2).unwrap(), vec![snoozed]);

        // A click on an old turn, or one that changes nothing, writes nothing.
        assert_eq!(store.set_attention(&key, 7, Attention::Seen).unwrap(), None);
        store
            .set_attention(&key, 1, Attention::Seen)
            .unwrap()
            .unwrap();
        assert_eq!(store.set_attention(&key, 1, Attention::Seen).unwrap(), None);
        let s = only_session(&mut store);
        assert_eq!((s.unseen, s.snoozed_until, s.revision), (false, None, 4));

        // A new turn starts clean, and a snooze does not carry over.
        store
            .set_attention(&key, 1, Attention::SnoozeUntil(until))
            .unwrap();
        store.ingest(&event("c", Status::Running, 3)).unwrap();
        assert_eq!(only_session(&mut store).snoozed_until, None);
        let missing = SessionKey {
            session_id: "nope".into(),
            ..key
        };
        assert_eq!(
            store.set_attention(&missing, 1, Attention::Seen).unwrap(),
            None
        );
    }

    #[test]
    fn prune_keeps_the_newest_change_and_recent_receipts() {
        let mut store = Store::open_in_memory().unwrap();
        for (i, status) in [Status::Running, Status::Completed, Status::Running]
            .into_iter()
            .enumerate()
        {
            store
                .ingest(&event(&format!("e{i}"), status, i as i64))
                .unwrap();
        }
        let toast = Event {
            scope: Scope::Application,
            source: crate::event::Source::OsNotification,
            session_id: None,
            status: None,
            event_kind: Some(crate::event::EventKind::Notification),
            ..event("toast", Status::Idle, 0)
        };
        store.ingest(&toast).unwrap();
        assert_eq!(store.oldest_change().unwrap(), Some(1));

        // Nothing is old yet.
        assert_eq!(store.prune(Utc::now()).unwrap(), 0);

        // 8 days on: changes 1..3 go, 4 (newest) stays; receipts stay (30 days), and so does the
        // dedup they provide; the notification at revision 4 is still covered.
        let removed = store.prune(Utc::now() + chrono::Duration::days(8)).unwrap();
        assert_eq!(removed, 3);
        assert_eq!(store.oldest_change().unwrap(), Some(4));
        assert_eq!(store.revision().unwrap(), 4);
        assert_eq!(
            store.ingest(&event("e0", Status::Running, 0)).unwrap(),
            Ingest::Duplicate { revision: 1 }
        );
        assert_eq!(store.snapshot().unwrap().notifications.len(), 1);
        assert_eq!(only_session(&mut store).status, Status::Running);

        // 31 days on: receipts go too.
        assert_eq!(
            store
                .prune(Utc::now() + chrono::Duration::days(31))
                .unwrap(),
            4
        );
        // A new change still gets the next revision.
        assert!(matches!(
            store.ingest(&event("e9", Status::Completed, 9)).unwrap(),
            Ingest::Accepted { revision: 5, .. }
        ));
    }

    #[test]
    fn upgrades_a_v1_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA_V1).unwrap();
            conn.execute("INSERT INTO changes (revision, data) VALUES (7, '{}')", [])
                .unwrap();
        }
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.revision().unwrap(), 7);
        let version: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 2);
        assert!(matches!(
            store.ingest(&event("a", Status::Running, 1)).unwrap(),
            Ingest::Accepted { revision: 8, .. }
        ));
        // Migrated rows count as created now, so they survive a prune today.
        assert_eq!(store.prune(Utc::now()).unwrap(), 0);
    }

    #[test]
    fn window_seen_at_the_prompt_survives_later_events() {
        let mut store = Store::open_in_memory().unwrap();
        let hint = WindowHint {
            app: "WindowsTerminal.exe".into(),
            title: Some("api".into()),
            pane_id: None,
            window_id: Some("1234".into()),
        };
        store
            .ingest(&Event {
                window_hint: Some(hint.clone()),
                ..event("a", Status::Running, 1)
            })
            .unwrap();
        store.ingest(&event("b", Status::Completed, 2)).unwrap();
        assert_eq!(only_session(&mut store).window_hint, Some(hint));
    }

    /// tests/fixtures/session.json is also type-checked as `Session` by the widget (src/contract.ts),
    /// so the Rust and TypeScript shapes cannot drift apart unnoticed.
    #[test]
    fn session_json_matches_the_shared_fixture() {
        let fixture = include_str!("../../../tests/fixtures/session.json");
        let session: Session = serde_json::from_str(fixture).expect("fixture parses as Session");
        let reserialized: serde_json::Value = serde_json::to_value(&session).unwrap();
        let original: serde_json::Value = serde_json::from_str(fixture).unwrap();
        assert_eq!(
            reserialized, original,
            "fixture keys must be exactly what Session serializes"
        );
    }

    #[test]
    fn changes_replay_and_restart_marks_needs_verify() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zd.db");
        {
            let mut store = Store::open(&path).unwrap();
            store.ingest(&event("a", Status::Running, 1)).unwrap();
            store.ingest(&event("b", Status::Completed, 2)).unwrap();
            let changes = store.changes_since(1).unwrap();
            assert_eq!(changes.len(), 1);
            assert_eq!(changes[0].revision, 2);
        }
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.revision().unwrap(), 2);
        assert!(only_session(&mut store).needs_verify);
        store.ingest(&event("c", Status::Running, 3)).unwrap();
        assert!(!only_session(&mut store).needs_verify);
        assert_eq!(
            store.ingest(&event("a", Status::Running, 1)).unwrap(),
            Ingest::Duplicate { revision: 1 }
        );
    }
}
