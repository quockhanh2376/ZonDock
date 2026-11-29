use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;
const MAX_ID_LEN: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    Session,
    Application,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Source {
    Hook,
    FileWatcher,
    OsNotification,
    RemoteStream,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Running,
    WaitingPermission,
    Completed,
    Error,
    Idle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EventKind {
    Notification,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowHint {
    pub app: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pane_id: Option<String>,
    /// Native window handle seen when the user sent the prompt (hub-os).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_id: Option<String>,
}

/// One v1 event as posted to `/v1/events` (spec §3, §8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub schema_version: u32,
    pub event_id: String,
    pub host_id: String,
    pub agent_type: String,
    pub scope: Scope,
    pub source: Source,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_kind: Option<EventKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_hint: Option<WindowHint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_sequence: Option<u64>,
    pub timestamp: DateTime<Utc>,
}

/// The JSON field that failed validation, reported back as `error.field`.
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidField(pub &'static str);

impl Event {
    pub fn validate(&self) -> Result<(), InvalidField> {
        fn id(value: &str, field: &'static str) -> Result<(), InvalidField> {
            if value.is_empty() || value.chars().count() > MAX_ID_LEN {
                return Err(InvalidField(field));
            }
            Ok(())
        }
        fn absent<T>(value: &Option<T>, field: &'static str) -> Result<(), InvalidField> {
            value.as_ref().map_or(Ok(()), |_| Err(InvalidField(field)))
        }

        if self.schema_version != SCHEMA_VERSION {
            return Err(InvalidField("schemaVersion"));
        }
        id(&self.event_id, "eventId")?;
        id(&self.host_id, "hostId")?;
        id(&self.agent_type, "agentType")?;
        match self.scope {
            Scope::Session => {
                id(self.session_id.as_deref().unwrap_or(""), "sessionId")?;
                if let Some(turn) = &self.turn_id {
                    id(turn, "turnId")?;
                }
                if self.status.is_none() {
                    return Err(InvalidField("status"));
                }
                absent(&self.event_kind, "eventKind")
            }
            Scope::Application => {
                absent(&self.session_id, "sessionId")?;
                absent(&self.turn_id, "turnId")?;
                absent(&self.status, "status")?;
                self.event_kind.map(|_| ()).ok_or(InvalidField("eventKind"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(json: &str) -> Event {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn spec_examples_are_valid() {
        let session = parse(
            r#"{"schemaVersion":1,"eventId":"evt-1042","hostId":"zon-win11","agentType":"claude-code",
            "sessionId":"session-72","turnId":"turn-8","scope":"session","source":"hook",
            "status":"waiting-permission","projectName":"ZonEndpoint",
            "windowHint":{"app":"WindowsTerminal","title":"ZonEndpoint"},"timestamp":"2026-11-29T01:15:20Z"}"#,
        );
        assert_eq!(session.validate(), Ok(()));
        let toast = parse(
            r#"{"schemaVersion":1,"eventId":"toast-93","hostId":"zon-win11","agentType":"claude-desktop",
            "scope":"application","source":"os-notification","eventKind":"notification","timestamp":"2026-11-29T02:00:00Z"}"#,
        );
        assert_eq!(toast.validate(), Ok(()));
    }

    #[test]
    fn rejects_bad_events_with_field() {
        let mut e = parse(
            r#"{"schemaVersion":1,"eventId":"e","hostId":"h","agentType":"a","sessionId":"s",
            "scope":"session","source":"hook","status":"running","timestamp":"2026-11-29T01:15:20Z"}"#,
        );
        e.session_id = None;
        assert_eq!(e.validate(), Err(InvalidField("sessionId")));
        e.session_id = Some("s".into());
        e.event_id = "x".repeat(129);
        assert_eq!(e.validate(), Err(InvalidField("eventId")));
        e.event_id = "e".into();
        e.schema_version = 2;
        assert_eq!(e.validate(), Err(InvalidField("schemaVersion")));
        e.schema_version = 1;
        e.scope = Scope::Application;
        assert_eq!(e.validate(), Err(InvalidField("sessionId")));
    }
}
