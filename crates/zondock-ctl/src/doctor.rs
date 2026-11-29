//! `zondock-ctl doctor`: one line per check, exit 1 if any check fails (spec §10).

use crate::{agents::AGENTS, deliver, install};
use hub_core::config;
use serde_json::Value;
use std::time::Duration;

pub fn run() -> i32 {
    let mut failed = false;
    let mut line = |ok: Option<bool>, text: String| {
        failed |= ok == Some(false);
        let tag = match ok {
            Some(true) => "OK  ",
            Some(false) => "FAIL",
            None => "--  ",
        };
        println!("{tag} {text}");
    };

    let dir = config::dir();
    let cfg = match config::load() {
        Ok(cfg) => {
            line(
                Some(true),
                format!("config {}", dir.join("config.json").display()),
            );
            Some(cfg)
        }
        Err(e) => {
            line(
                Some(false),
                format!("no config in {} ({e}); start ZonDock once", dir.display()),
            );
            None
        }
    };

    if let Some(cfg) = &cfg {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(2))
            .build();
        let base = format!("http://127.0.0.1:{}", cfg.port);
        match agent.get(&format!("{base}/v1/health")).call() {
            Ok(r) => {
                let v: Value = r.into_json().unwrap_or_default();
                line(
                    Some(true),
                    format!("hub on 127.0.0.1:{} (API v{})", cfg.port, v["apiVersion"]),
                );
                let auth = format!("Bearer {}", cfg.token);
                match agent
                    .get(&format!("{base}/v1/sessions"))
                    .set("Authorization", &auth)
                    .call()
                {
                    Ok(r) => {
                        line(Some(true), "token accepted".into());
                        let snap: Value = r.into_json().unwrap_or_default();
                        let last = snap["sessions"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|s| s["hostId"] == cfg.host_id.as_str())
                            .filter_map(|s| s["updatedAt"].as_str())
                            .max();
                        line(
                            None,
                            format!("last event from this host: {}", last.unwrap_or("none yet")),
                        );
                    }
                    Err(e) => line(Some(false), format!("hub rejected the token ({e})")),
                }
            }
            Err(e) => line(
                Some(false),
                format!(
                    "hub not reachable on 127.0.0.1:{} ({e}); is ZonDock running?",
                    cfg.port
                ),
            ),
        }
    }

    let mut any_hooks = false;
    for agent in AGENTS {
        let target = install::target(agent).expect("known agent");
        let (install::Target::Merge {
            path,
            events: expected,
        }
        | install::Target::Own {
            path,
            triggers: expected,
        }) = &target;
        match install::installed_events(&target, agent) {
            Ok(0) => line(
                None,
                format!("{agent}: hooks not installed ({})", path.display()),
            ),
            Ok(n) => {
                any_hooks = true;
                let note = if agent == "codex" {
                    "; Codex runs them only after you trust them in Codex"
                } else {
                    ""
                };
                line(
                    Some(n == expected.len()),
                    format!(
                        "{agent}: {n}/{} hook events in {}{note}",
                        expected.len(),
                        path.display()
                    ),
                );
            }
            Err(e) => line(
                Some(false),
                format!("{agent}: cannot read {} ({e})", path.display()),
            ),
        }
    }
    if !any_hooks {
        line(
            Some(false),
            "no agent hooks installed; run `zondock-ctl hooks install --agent claude-code`".into(),
        );
    }

    let spooled = deliver::read_events(&deliver::spool_path(&dir)).len();
    line(None, format!("{spooled} event(s) waiting to be resent"));

    i32::from(failed)
}
