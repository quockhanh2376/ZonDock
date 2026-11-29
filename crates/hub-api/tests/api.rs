use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader},
    time::Duration,
};

const TOKEN: &str = "secret";

fn start_hub() -> u16 {
    start_hub_with_handle().0
}

fn start_hub_with_handle() -> (u16, std::sync::Arc<hub_api::Hub>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let hub = hub_api::Hub::new(
        hub_core::Store::open_in_memory().unwrap(),
        TOKEN.into(),
        port,
    );
    let served = hub.clone();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            hub_api::serve(listener, served).await.unwrap();
        })
    });
    (port, hub)
}

fn event(id: &str, status: &str) -> Value {
    json!({"schemaVersion":1,"eventId":id,"hostId":"h","agentType":"claude-code","scope":"session",
           "source":"hook","sessionId":"s1","status":status,"timestamp":chrono::Utc::now().to_rfc3339()})
}

fn call(req: ureq::Request, body: Option<&str>) -> (u16, Value) {
    let result = match body {
        Some(b) => req.set("Content-Type", "application/json").send_string(b),
        None => req.call(),
    };
    match result {
        Ok(r) => (r.status(), r.into_json().unwrap()),
        Err(ureq::Error::Status(code, r)) => (code, r.into_json().unwrap_or(Value::Null)),
        Err(e) => panic!("{e}"),
    }
}

fn post(port: u16, body: &str) -> (u16, Value) {
    let req = ureq::post(&format!("http://127.0.0.1:{port}/v1/events"))
        .set("Authorization", &format!("Bearer {TOKEN}"));
    call(req, Some(body))
}

#[test]
fn write_contract() {
    let port = start_hub();
    let e = event("e1", "running").to_string();
    assert_eq!(
        post(port, &e),
        (201, json!({"result":"accepted","revision":1}))
    );
    assert_eq!(
        post(port, &e),
        (200, json!({"result":"duplicate","revision":1}))
    );

    let mut conflict = serde_json::from_str::<Value>(&e).unwrap();
    conflict["status"] = json!("completed");
    let (code, body) = post(port, &conflict.to_string());
    assert_eq!(
        (code, body["error"]["code"].clone()),
        (409, json!("event_id_conflict"))
    );

    let mut missing = event("e2", "running");
    missing.as_object_mut().unwrap().remove("sessionId");
    let (code, body) = post(port, &missing.to_string());
    assert_eq!(
        (code, body["error"].clone()),
        (400, json!({"code":"invalid_event","field":"sessionId"}))
    );
    assert_eq!(post(port, "not json").0, 400);

    let big = event(&"x".repeat(40 * 1024), "running").to_string();
    let (code, body) = post(port, &big);
    assert_eq!(
        (code, body["error"]["code"].clone()),
        (413, json!("payload_too_large"))
    );

    let unauth = ureq::post(&format!("http://127.0.0.1:{port}/v1/events"));
    assert_eq!(call(unauth, Some(&e)).0, 401);
    let web_page = ureq::post(&format!("http://127.0.0.1:{port}/v1/events"))
        .set("Authorization", &format!("Bearer {TOKEN}"))
        .set("Origin", "https://evil.example");
    assert_eq!(call(web_page, Some(&e)).0, 403);

    let (code, snap) = call(
        ureq::get(&format!("http://127.0.0.1:{port}/v1/sessions"))
            .set("Authorization", &format!("Bearer {TOKEN}")),
        None,
    );
    assert_eq!(
        (
            code,
            snap["revision"].clone(),
            snap["sessions"][0]["status"].clone()
        ),
        (200, json!(1), json!("running"))
    );
}

#[test]
fn health_needs_no_token_and_leaks_nothing() {
    let port = start_hub();
    let (code, body) = call(
        ureq::get(&format!("http://127.0.0.1:{port}/v1/health")),
        None,
    );
    assert_eq!((code, body), (200, json!({"apiVersion":1,"status":"ok"})));
    assert_eq!(
        call(
            ureq::get(&format!("http://127.0.0.1:{port}/v1/sessions")),
            None
        )
        .0,
        401
    );
}

#[test]
fn stream_replays_from_last_event_id_then_goes_live() {
    let port = start_hub();
    post(port, &event("a", "running").to_string());
    post(port, &event("b", "waiting-permission").to_string());

    let agent = ureq::AgentBuilder::new()
        .timeout_read(Duration::from_secs(5))
        .build();
    let stream = |cursor: &str| {
        agent
            .get(&format!("http://127.0.0.1:{port}/v1/stream"))
            .set("Authorization", &format!("Bearer {TOKEN}"))
            .set("Last-Event-ID", cursor)
    };
    let response = stream("1").call().unwrap();
    let mut lines = BufReader::new(response.into_reader())
        .lines()
        .map(Result::unwrap);
    let mut next_id = || {
        lines
            .find_map(|l| l.strip_prefix("id: ").map(str::to_owned))
            .unwrap()
    };
    let mut ids = vec![next_id()];
    post(port, &event("c", "completed").to_string());
    ids.push(next_id());
    assert_eq!(ids, ["2", "3"]);

    match stream("99").call() {
        Err(ureq::Error::Status(409, r)) => {
            assert_eq!(
                r.into_json::<Value>().unwrap()["error"]["code"],
                "snapshot_required"
            )
        }
        other => panic!("expected 409, got {other:?}"),
    }
}

#[test]
fn stream_asks_for_a_snapshot_when_the_cursor_was_pruned() {
    let (port, hub) = start_hub_with_handle();
    for id in ["a", "b", "c"] {
        post(port, &event(id, "running").to_string());
    }
    hub.prune(chrono::Utc::now() + chrono::Duration::days(8))
        .unwrap();
    let stream = |cursor: &str| {
        ureq::get(&format!("http://127.0.0.1:{port}/v1/stream"))
            .set("Authorization", &format!("Bearer {TOKEN}"))
            .set("Last-Event-ID", cursor)
            .timeout(Duration::from_secs(2))
    };
    // Only revision 3 is left: cursor 2 can still replay it, cursor 1 cannot.
    match stream("1").call() {
        Err(ureq::Error::Status(409, r)) => {
            assert_eq!(
                r.into_json::<Value>().unwrap()["error"]["code"],
                "snapshot_required"
            )
        }
        other => panic!("expected 409, got {other:?}"),
    }
    let ok = stream("2").call().unwrap();
    let mut lines = BufReader::new(ok.into_reader()).lines().map(Result::unwrap);
    assert_eq!(
        lines
            .find_map(|l| l.strip_prefix("id: ").map(str::to_owned))
            .unwrap(),
        "3"
    );
}
