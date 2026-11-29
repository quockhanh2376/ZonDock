//! zondock-ctl: the bridge between coding agents and the ZonDock hub.
//!
//! - `hook --agent <a>`: read the agent's hook payload on stdin, post a v1 event
//! - `hooks install|uninstall --agent <a>`: register that hook with the agent
//! - `doctor`: check config, hub, token, installed hooks and the resend queue

use chrono::Utc;
use hub_core::{config, Event, Scope, Source, WindowHint, SCHEMA_VERSION};
use serde_json::Value;
use std::io::Read;
use zondock_ctl::{agents, deliver, doctor, install};

const USAGE: &str = "usage:
  zondock-ctl hook --agent <claude-code|codex|kiro|antigravity> [--event <name>]
  zondock-ctl hooks install|uninstall --agent <claude-code|codex|kiro|antigravity>
  zondock-ctl doctor";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let known = |a: &str| agents::AGENTS.contains(&a);
    let code = match args.as_slice() {
        ["hook", "--agent", agent] if known(agent) => {
            hook(agent, None);
            0
        }
        ["hook", "--agent", agent, "--event", event] if known(agent) => {
            hook(agent, Some(event));
            0
        }
        ["hooks", action @ ("install" | "uninstall"), "--agent", agent] if known(agent) => {
            hooks(action, agent)
        }
        ["doctor"] => doctor::run(),
        _ => {
            eprintln!("{USAGE}");
            // Not 1 or 2: Kiro reads exit 1 from a Stop hook as "keep working", Claude Code reads 2 as "block".
            64
        }
    };
    std::process::exit(code);
}

/// Never fails or slows the agent: hub down, no config or an odd payload all exit 0 silently.
fn hook(agent: &str, hook_event: Option<&str>) {
    // Agents that parse stdout get their reply first, whatever happens to the hub afterwards.
    if let Some(reply) = agents::stdout_reply(agent, hook_event) {
        println!("{reply}");
    }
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
    let Some(mapped) = agents::map(agent, hook_event, &payload) else {
        return;
    };
    let Ok(cfg) = config::load() else { return };
    let Ok(event_id) = config::random_hex(16) else {
        return;
    };
    let event = Event {
        schema_version: SCHEMA_VERSION,
        event_id,
        host_id: cfg.host_id.clone(),
        agent_type: agent.into(),
        scope: Scope::Session,
        source: Source::Hook,
        session_id: Some(mapped.session_id),
        turn_id: mapped.turn_id,
        status: Some(mapped.status),
        event_kind: None,
        project_name: agents::working_dir(&payload).and_then(project_name),
        message: None,
        // Only when the user just acted here; later events may fire while another window is in front.
        window_hint: mapped
            .user_present
            .then(hub_os::foreground_window)
            .flatten()
            .map(|w| WindowHint {
                app: w.app,
                title: Some(w.title),
                pane_id: None,
                window_id: Some(w.id),
            }),
        source_sequence: None,
        timestamp: Utc::now(),
    };
    deliver::deliver(&cfg, &config::dir(), event);
}

fn hooks(action: &str, agent: &str) -> i32 {
    let result = if action == "install" {
        std::env::current_exe().and_then(|ctl| install::install(agent, &ctl))
    } else {
        install::uninstall(agent)
    };
    match result {
        Ok(path) => {
            println!("{action}ed ZonDock hooks for {agent} in {}", path.display());
            if action == "install" && agent == "codex" {
                println!("Codex runs new hooks only after you trust them: open Codex and approve the ZonDock hooks.");
            }
            0
        }
        Err(e) => {
            eprintln!("zondock-ctl: {e}");
            1
        }
    }
}

/// Last path segment of the working directory, for both `C:\a\b` and `/a/b`.
fn project_name(cwd: &str) -> Option<String> {
    let name = cwd
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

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
