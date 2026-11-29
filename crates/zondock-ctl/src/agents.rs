//! Hook payload -> session state, one function per agent. Only signals the agent's docs confirm.

use hub_core::Status;
use serde_json::Value;

pub const AGENTS: [&str; 3] = ["claude-code", "codex", "kiro"];

#[derive(Debug, PartialEq)]
pub struct Mapped {
    pub session_id: String,
    pub status: Status,
    pub turn_id: Option<String>,
    /// The user just acted in this agent's window (prompt sent, session opened), so the
    /// foreground window is the agent's own.
    pub user_present: bool,
}

pub fn map(agent: &str, payload: &Value) -> Option<Mapped> {
    match agent {
        "claude-code" => claude_code(payload),
        "codex" => codex(payload),
        "kiro" => kiro(payload),
        _ => None,
    }
}

fn text(p: &Value, key: &str) -> Option<String> {
    p[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Claude Code hooks (code.claude.com/docs/en/hooks). No turn IDs: the hub counts turns.
fn claude_code(p: &Value) -> Option<Mapped> {
    let permission_notice = p["notification_type"] == "permission_prompt"
        || (p.get("notification_type").is_none()
            && p["message"]
                .as_str()
                .is_some_and(|m| m.contains("permission")));
    let event = p["hook_event_name"].as_str()?;
    let status = match event {
        "SessionStart" | "SessionEnd" => Status::Idle,
        "UserPromptSubmit" | "PostToolUse" => Status::Running,
        "PermissionRequest" => Status::WaitingPermission,
        "Notification" if permission_notice => Status::WaitingPermission,
        "Stop" => Status::Completed,
        "StopFailure" => Status::Error,
        // SubagentStop must not end the parent turn; the rest carry no state.
        _ => return None,
    };
    Some(Mapped {
        session_id: text(p, "session_id")?,
        status,
        turn_id: None,
        user_present: matches!(event, "UserPromptSubmit" | "SessionStart"),
    })
}

/// Codex CLI hooks (codex-rs/hooks/schema/generated/*.command.input.schema.json): carries turn_id.
fn codex(p: &Value) -> Option<Mapped> {
    // Events from a subagent carry agent_id; they must not move the parent session.
    if text(p, "agent_id").is_some() {
        return None;
    }
    let event = p["hook_event_name"].as_str()?;
    let status = match event {
        "SessionStart" | "SessionEnd" => Status::Idle,
        "UserPromptSubmit" | "PostToolUse" => Status::Running,
        "PermissionRequest" => Status::WaitingPermission,
        "Stop" => Status::Completed,
        _ => return None,
    };
    Some(Mapped {
        session_id: text(p, "session_id")?,
        status,
        turn_id: text(p, "turn_id"),
        user_present: matches!(event, "UserPromptSubmit" | "SessionStart"),
    })
}

/// Kiro CLI V3 hooks (kiro.dev/docs/hooks/types). Accepts the 2.x camelCase spellings too.
fn kiro(p: &Value) -> Option<Mapped> {
    let event = p["hook_event_name"].as_str()?.to_ascii_lowercase();
    let status = match event.as_str() {
        "sessionstart" | "agentspawn" | "sessionend" => Status::Idle,
        "userpromptsubmit" | "posttooluse" => Status::Running,
        "permissionrequest" => Status::WaitingPermission,
        "stop" => Status::Completed,
        // SubagentStop must not end the parent turn.
        _ => return None,
    };
    Some(Mapped {
        session_id: text(p, "session_id")?,
        status,
        turn_id: None,
        user_present: matches!(
            event.as_str(),
            "userpromptsubmit" | "sessionstart" | "agentspawn"
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status(agent: &str, event: &str, extra: Value) -> Option<Status> {
        let mut p = json!({"session_id": "s1", "hook_event_name": event, "cwd": "/w/ZonEndpoint"});
        p.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        map(agent, &p).map(|m| m.status)
    }

    #[test]
    fn maps_claude_code_events() {
        let s = |e, x| status("claude-code", e, x);
        assert_eq!(s("UserPromptSubmit", json!({})), Some(Status::Running));
        assert_eq!(
            s("PermissionRequest", json!({})),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            s(
                "Notification",
                json!({"notification_type": "permission_prompt"})
            ),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            s(
                "Notification",
                json!({"message": "Claude needs your permission to use Bash"})
            ),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            s(
                "Notification",
                json!({"notification_type": "idle_prompt", "message": "permission"})
            ),
            None
        );
        assert_eq!(s("Stop", json!({})), Some(Status::Completed));
        assert_eq!(s("StopFailure", json!({})), Some(Status::Error));
        assert_eq!(s("SubagentStop", json!({})), None);
        assert_eq!(
            map("claude-code", &json!({"hook_event_name": "Stop"})),
            None
        );
    }

    #[test]
    fn maps_codex_events_with_turn_ids() {
        let prompt = json!({"session_id": "s1", "turn_id": "t7", "hook_event_name": "UserPromptSubmit",
            "cwd": "/w", "model": "m", "permission_mode": "default", "prompt": "hi", "transcript_path": null});
        assert_eq!(
            map("codex", &prompt),
            Some(Mapped {
                session_id: "s1".into(),
                status: Status::Running,
                turn_id: Some("t7".into()),
                user_present: true,
            })
        );
        let stop = json!({"session_id": "s1", "turn_id": "t7", "hook_event_name": "Stop"});
        assert!(
            !map("codex", &stop).unwrap().user_present,
            "Stop may fire while the user is elsewhere"
        );
        let s = |e, x| status("codex", e, x);
        assert_eq!(
            s("PermissionRequest", json!({"turn_id": "t7"})),
            Some(Status::WaitingPermission)
        );
        assert_eq!(
            s("Stop", json!({"turn_id": "t7", "stop_hook_active": false})),
            Some(Status::Completed)
        );
        assert_eq!(
            s("SessionEnd", json!({"reason": "other"})),
            Some(Status::Idle)
        );
        assert_eq!(s("UserPromptSubmit", json!({"agent_id": "sub-1"})), None);
        assert_eq!(s("PreToolUse", json!({})), None);
    }

    #[test]
    fn maps_kiro_v3_and_legacy_names() {
        let s = |e| status("kiro", e, json!({}));
        assert_eq!(s("SessionStart"), Some(Status::Idle));
        assert_eq!(s("agentSpawn"), Some(Status::Idle));
        assert_eq!(s("userPromptSubmit"), Some(Status::Running));
        assert_eq!(s("PermissionRequest"), Some(Status::WaitingPermission));
        assert_eq!(s("Stop"), Some(Status::Completed));
        assert_eq!(s("SubagentStop"), None);
    }
}
