//! `zondock-ctl hook --agent claude-code`: reads the agent's hook payload on stdin and posts a v1 event.

use chrono::Utc;
use hub_core::{config, Event, Scope, Source, Status, SCHEMA_VERSION};
use serde_json::Value;
use std::{io::Read, time::Duration};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["hook", "--agent", "claude-code"] => hook("claude-code", claude_code),
        _ => {
            eprintln!("usage: zondock-ctl hook --agent claude-code");
            // Exit 1, not 2: Claude Code treats a hook's exit 2 as "block this action".
            std::process::exit(1);
        }
    }
}

/// Never fails or slows the agent: hub down, no config or an odd payload all exit 0 silently.
fn hook(agent: &str, map: fn(&Value) -> Option<(String, Status)>) {
    let mut input = String::new();
    if std::io::stdin()
        .take(1 << 20)
        .read_to_string(&mut input)
        .is_err()
    {
        return;
    }
    let Ok(payload) = serde_json::from_str::<Value>(&input) else {
        return;
    };
    let Some((session_id, status)) = map(&payload) else {
        return;
    };
    let Ok(cfg) = config::load() else { return };
    let Ok(event_id) = config::random_hex(16) else {
        return;
    };
    let event = Event {
        schema_version: SCHEMA_VERSION,
        event_id,
        host_id: cfg.host_id,
        agent_type: agent.into(),
        scope: Scope::Session,
        source: Source::Hook,
        session_id: Some(session_id),
        turn_id: None,
        status: Some(status),
        event_kind: None,
        project_name: payload["cwd"].as_str().and_then(project_name),
        message: None,
        window_hint: None,
        source_sequence: None,
        timestamp: Utc::now(),
    };
    // shortcut: no retry spool; an event sent while the hub is down is dropped. Add the 24 h retry (spec §9) in W3.
    let _ = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(300))
        .timeout(Duration::from_millis(1500))
        .build()
        .post(&format!("http://127.0.0.1:{}/v1/events", cfg.port))
        .set("Authorization", &format!("Bearer {}", cfg.token))
        .send_json(&event);
}

/// Last path segment of the working directory, for both `C:\a\b` and `/a/b`.
fn project_name(cwd: &str) -> Option<String> {
    let name = cwd
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

/// Claude Code hook payload -> (sessionId, status). None for events that change no state.
fn claude_code(p: &Value) -> Option<(String, Status)> {
    let session = p["session_id"]
        .as_str()
        .filter(|s| !s.is_empty())?
        .to_owned();
    let permission_notice = p["notification_type"] == "permission_prompt"
        || (p.get("notification_type").is_none()
            && p["message"]
                .as_str()
                .is_some_and(|m| m.contains("permission")));
    let status = match p["hook_event_name"].as_str()? {
        "SessionStart" | "SessionEnd" => Status::Idle,
        "UserPromptSubmit" | "PostToolUse" => Status::Running,
        "PermissionRequest" => Status::WaitingPermission,
        "Notification" if permission_notice => Status::WaitingPermission,
        "Stop" => Status::Completed,
        "StopFailure" => Status::Error,
        // SubagentStop must not end the parent turn; the rest carry no state.
        _ => return None,
    };
    Some((session, status))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(event: &str, extra: Value) -> Option<Status> {
        let mut p = json!({"session_id": "s1", "hook_event_name": event, "cwd": "/w/ZonEndpoint"});
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        claude_code(&p).map(|(_, s)| s)
    }

    #[test]
    fn maps_claude_code_events() {
        assert_eq!(map("UserPromptSubmit", json!({})), Some(Status::Running));
        assert_eq!(
            map("PermissionRequest", json!({})),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            map(
                "Notification",
                json!({"notification_type": "permission_prompt"})
            ),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            map(
                "Notification",
                json!({"message": "Claude needs your permission to use Bash"})
            ),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            map(
                "Notification",
                json!({"notification_type": "idle_prompt", "message": "permission"})
            ),
            None
        );
        assert_eq!(map("PostToolUse", json!({})), Some(Status::Running));
        assert_eq!(map("Stop", json!({})), Some(Status::Completed));
        assert_eq!(map("SubagentStop", json!({})), None);
        assert_eq!(claude_code(&json!({"hook_event_name": "Stop"})), None);
    }

    #[test]
    fn project_name_handles_both_separators() {
        assert_eq!(project_name(r"F:\ZonDock\"), Some("ZonDock".into()));
        assert_eq!(
            project_name("/home/u/ZonEndpoint"),
            Some("ZonEndpoint".into())
        );
        assert_eq!(project_name("/"), None);
    }
}
