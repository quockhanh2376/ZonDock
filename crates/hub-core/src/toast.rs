//! Which session changes deserve a Windows toast (the widget is often hidden in the tray).

use crate::{Session, Status};

/// Toast text when `s` just entered a state that needs the user, given its previous status.
/// Re-sends of the same state (mark seen, snooze, duplicate hooks) stay silent.
pub fn message(prev: Option<Status>, s: &Session) -> Option<(String, String)> {
    if prev == Some(s.status) {
        return None;
    }
    let what = match s.status {
        Status::Completed => "đã xong",
        Status::Error => "gặp lỗi",
        Status::WaitingPermission => "đang chờ duyệt",
        _ => return None,
    };
    let agent = match s.agent_type.as_str() {
        "claude-code" => "Claude Code",
        "codex" => "Codex CLI",
        "antigravity" => "Antigravity CLI",
        other => other,
    };
    let project = s.project_name.as_deref().unwrap_or(&s.session_id);
    Some((format!("{project} {what}"), agent.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(status: Status) -> Session {
        let mut s: Session =
            serde_json::from_str(include_str!("../../../tests/fixtures/session.json")).unwrap();
        s.status = status;
        s.agent_type = "codex".into();
        s.project_name = Some("api".into());
        s
    }

    #[test]
    fn only_new_attention_states_toast() {
        let done = session(Status::Completed);
        assert_eq!(
            message(Some(Status::Running), &done),
            Some(("api đã xong".into(), "Codex CLI".into()))
        );
        assert!(message(None, &session(Status::WaitingPermission)).is_some());
        assert_eq!(message(Some(Status::Completed), &done), None, "mark seen");
        assert_eq!(
            message(Some(Status::Completed), &session(Status::Running)),
            None
        );
        assert_eq!(message(None, &session(Status::Idle)), None);
    }
}
