use serde_json::{json, Value};
use std::{
    io::Write,
    net::TcpListener,
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};

fn write_config(home: &Path, port: u16) {
    let cfg = json!({"port": port, "token": "t", "hostId": "test-host"});
    std::fs::write(home.join("config.json"), cfg.to_string()).unwrap();
}

/// Runs zondock-ctl with every config location inside `home`.
fn ctl(home: &Path, args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_zondock-ctl"))
        .args(args)
        .env("ZONDOCK_HOME", home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("CODEX_HOME", home.join(".codex"))
        .env("HOME", home)
        .env("USERPROFILE", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A command that never reads stdin (usage error, doctor) may exit first: a broken pipe is fine.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    child.wait_with_output().unwrap()
}

fn run_hook(home: &Path, agent: &str, payload: Value) {
    let out = ctl(home, &["hook", "--agent", agent], &payload.to_string());
    assert!(out.status.success());
    assert!(out.stdout.is_empty(), "hook must not print to stdout");
}

fn claude(home: &Path, event: &str) {
    let payload =
        json!({"session_id": "s1", "hook_event_name": event, "cwd": "C:\\work\\ZonEndpoint"});
    run_hook(home, "claude-code", payload);
}

fn serve(listener: TcpListener) {
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let store = hub_core::Store::open_in_memory().unwrap();
            hub_api::serve(listener, hub_api::Hub::new(store, "t".into(), port))
                .await
                .unwrap();
        })
    });
}

fn start_hub() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    serve(listener);
    port
}

fn sessions(port: u16) -> Vec<Value> {
    let snap: Value = ureq::get(&format!("http://127.0.0.1:{port}/v1/sessions"))
        .set("Authorization", "Bearer t")
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    snap["sessions"].as_array().unwrap().clone()
}

fn spool_lines(home: &Path) -> usize {
    std::fs::read_to_string(home.join("spool.jsonl"))
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

#[test]
fn hub_offline_does_not_fail_or_stall_the_agent() {
    let home = tempfile::tempdir().unwrap();
    let closed_port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    write_config(home.path(), closed_port);
    let started = Instant::now();
    claude(home.path(), "UserPromptSubmit");
    assert!(started.elapsed() < Duration::from_secs(3));
    assert_eq!(spool_lines(home.path()), 1);
    // No config at all (hub never installed) is also silent success.
    claude(tempfile::tempdir().unwrap().path(), "Stop");
}

#[test]
fn events_sent_while_the_hub_is_down_arrive_later_in_order() {
    let home = tempfile::tempdir().unwrap();
    // Bound but not yet serving: requests hang until the hook's timeout, like a stalled hub.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    write_config(home.path(), listener.local_addr().unwrap().port());
    claude(home.path(), "UserPromptSubmit");
    claude(home.path(), "Stop");
    assert_eq!(spool_lines(home.path()), 2);

    let port = listener.local_addr().unwrap().port();
    serve(listener);
    claude(home.path(), "UserPromptSubmit");
    assert_eq!(spool_lines(home.path()), 0);
    let s = &sessions(port)[0];
    // Spooled prompt + stop arrived before the live prompt, so this is turn 2, still running.
    assert_eq!(
        (&s["status"], &s["turnCount"]),
        (&json!("running"), &json!(2))
    );
}

#[test]
fn two_prompts_make_two_turns_on_one_card() {
    let port = start_hub();
    let home = tempfile::tempdir().unwrap();
    write_config(home.path(), port);
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "Stop",
        "UserPromptSubmit",
        "SubagentStop",
        "Stop",
    ] {
        claude(home.path(), event);
    }
    let sessions = sessions(port);
    assert_eq!(sessions.len(), 1);
    let s = &sessions[0];
    assert_eq!(
        (
            &s["hostId"],
            &s["status"],
            &s["turnCount"],
            &s["unseen"],
            &s["projectName"]
        ),
        (
            &json!("test-host"),
            &json!("completed"),
            &json!(2),
            &json!(true),
            &json!("ZonEndpoint")
        )
    );
}

#[test]
fn codex_turn_ids_and_kiro_sessions_share_the_hub() {
    let port = start_hub();
    let home = tempfile::tempdir().unwrap();
    write_config(home.path(), port);
    let codex = |event: &str, turn: &str| {
        let payload =
            json!({"session_id": "c1", "turn_id": turn, "hook_event_name": event, "cwd": "/w/api"});
        run_hook(home.path(), "codex", payload);
    };
    codex("UserPromptSubmit", "t1");
    codex("PermissionRequest", "t1");
    codex("PostToolUse", "t1");
    codex("Stop", "t1");
    codex("UserPromptSubmit", "t2");
    run_hook(
        home.path(),
        "kiro",
        json!({"session_id": "k1", "hook_event_name": "UserPromptSubmit", "cwd": "/w/web"}),
    );

    let all = sessions(port);
    let by_agent = |a: &str| all.iter().find(|s| s["agentType"] == a).unwrap().clone();
    let c = by_agent("codex");
    assert_eq!(
        (&c["status"], &c["turnId"], &c["turnCount"]),
        (&json!("running"), &json!("t2"), &json!(2))
    );
    assert_eq!(by_agent("kiro")["status"], "running");
}

#[test]
fn install_then_doctor() {
    let home = tempfile::tempdir().unwrap();
    let port = start_hub();
    write_config(home.path(), port);

    let doctor = || ctl(home.path(), &["doctor"], "");
    let out = doctor();
    assert_eq!(out.status.code(), Some(1), "no hooks installed yet");
    assert!(String::from_utf8_lossy(&out.stdout).contains("FAIL no agent hooks installed"));

    for agent in ["claude-code", "codex", "kiro"] {
        let out = ctl(home.path(), &["hooks", "install", "--agent", agent], "");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(home.path().join(".claude/settings.json").exists());
    assert!(home.path().join(".codex/hooks.json").exists());
    assert!(home.path().join(".kiro/hooks/zondock.json").exists());

    let out = doctor();
    let report = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{report}");
    assert!(report.contains("OK   claude-code: 8/8"), "{report}");

    write_config(
        home.path(),
        TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port(),
    );
    assert_eq!(doctor().status.code(), Some(1), "hub down");

    for agent in ["claude-code", "codex", "kiro"] {
        assert!(
            ctl(home.path(), &["hooks", "uninstall", "--agent", agent], "")
                .status
                .success()
        );
    }
    assert!(!home.path().join(".kiro/hooks/zondock.json").exists());
}

#[test]
fn usage_errors_avoid_exit_codes_agents_act_on() {
    let home = tempfile::tempdir().unwrap();
    assert_eq!(
        ctl(home.path(), &["hook", "--agent", "gemini"], "{}")
            .status
            .code(),
        Some(64)
    );
}

#[test]
fn antigravity_reads_the_event_from_the_command_line_and_always_answers_on_stdout() {
    let port = start_hub();
    let home = tempfile::tempdir().unwrap();
    write_config(home.path(), port);
    let payload = json!({"conversationId": "ag-1", "workspacePaths": ["/w/proj"], "modelName": "gemini",
        "terminationReason": "model_stop", "error": "", "fullyIdle": true});
    let run = |event: &str| {
        ctl(
            home.path(),
            &["hook", "--agent", "antigravity", "--event", event],
            &payload.to_string(),
        )
    };
    assert_eq!(
        String::from_utf8_lossy(&run("PreInvocation").stdout).trim(),
        "{}"
    );
    let stop = run("Stop");
    assert!(stop.status.success());
    assert_eq!(
        String::from_utf8_lossy(&stop.stdout).trim(),
        r#"{"decision":"stop"}"#
    );
    let s = sessions(port)
        .into_iter()
        .find(|s| s["agentType"] == "antigravity")
        .unwrap();
    assert_eq!(
        (&s["status"], &s["projectName"]),
        (&json!("completed"), &json!("proj"))
    );

    // Hub down: the reply still goes out, so Antigravity is never left waiting or pushed to continue.
    let offline = tempfile::tempdir().unwrap();
    let out = ctl(
        offline.path(),
        &["hook", "--agent", "antigravity", "--event", "Stop"],
        "{}",
    );
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        r#"{"decision":"stop"}"#
    );
}
