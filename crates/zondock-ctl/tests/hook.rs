use serde_json::{json, Value};
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn write_config(home: &Path, port: u16) {
    let cfg = json!({"port": port, "token": "t", "hostId": "test-host"});
    std::fs::write(home.join("config.json"), cfg.to_string()).unwrap();
}

fn run_hook(home: &Path, event: &str) -> bool {
    let mut child = Command::new(env!("CARGO_BIN_EXE_zondock-ctl"))
        .args(["hook", "--agent", "claude-code"])
        .env("ZONDOCK_HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let payload =
        json!({"session_id": "s1", "hook_event_name": event, "cwd": "C:\\work\\ZonEndpoint"});
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.stdout.is_empty(), "hook must not print to stdout");
    out.status.success()
}

#[test]
fn hub_offline_does_not_fail_or_stall_the_agent() {
    let home = tempfile::tempdir().unwrap();
    let closed_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    write_config(home.path(), closed_port);
    let started = Instant::now();
    assert!(run_hook(home.path(), "UserPromptSubmit"));
    assert!(started.elapsed() < Duration::from_secs(3));
    // No config at all (hub never installed) is also silent success.
    assert!(run_hook(tempfile::tempdir().unwrap().path(), "Stop"));
}

#[test]
fn two_prompts_make_two_turns_on_one_card() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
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
        assert!(run_hook(home.path(), event));
    }

    let snap: Value = ureq::get(&format!("http://127.0.0.1:{port}/v1/sessions"))
        .set("Authorization", "Bearer t")
        .call()
        .unwrap()
        .into_json()
        .unwrap();
    let sessions = snap["sessions"].as_array().unwrap();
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
