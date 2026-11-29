//! Loopback HTTP API v1 (spec §3, §9): POST /v1/events, GET /v1/sessions, /v1/stream, /v1/health.

use axum::{
    body::Bytes,
    extract::{rejection::BytesRejection, DefaultBodyLimit, State},
    http::{header, HeaderMap, StatusCode},
    response::{
        sse::{Event as SseEvent, KeepAlive, Sse},
        IntoResponse, Response,
    },
    routing::{get, post},
    Json, Router,
};
use futures_util::{stream, StreamExt};
use hub_core::{Attention, ChangeRecord, DbError, Event, Ingest, SessionKey, Snapshot, Store};
use serde_json::json;
use std::{
    convert::Infallible,
    future::ready,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::{net::TcpListener, sync::broadcast};
use tokio_stream::wrappers::BroadcastStream;

pub const API_VERSION: u32 = 1;
const MAX_BODY: usize = 32 * 1024;

/// The hub state shared by the HTTP API and the in-process UI (Tauri commands).
pub struct Hub {
    store: Mutex<Store>,
    token: String,
    port: u16,
    changes: broadcast::Sender<ChangeRecord>,
}

type Shared = Arc<Hub>;

impl Hub {
    /// `port` is the loopback port the API listens on; requests must name it in Host.
    pub fn new(store: Store, token: String, port: u16) -> Arc<Hub> {
        let (changes, _) = broadcast::channel(1024);
        Arc::new(Hub {
            store: Mutex::new(store),
            token,
            port,
            changes,
        })
    }

    pub fn snapshot(&self) -> Result<Snapshot, DbError> {
        self.store().snapshot()
    }

    /// Widget actions (spec §9 mark_seen / snooze_turn); subscribers see the change like any other.
    pub fn set_attention(
        &self,
        key: &SessionKey,
        turn_count: u32,
        attention: Attention,
    ) -> Result<(), DbError> {
        let mut store = self.store();
        if let Some(change) = store.set_attention(key, turn_count, attention)? {
            let _ = self.changes.send(change);
        }
        Ok(())
    }

    /// Drops data past its retention (spec §9); see `Store::prune`.
    pub fn prune(&self, now: chrono::DateTime<chrono::Utc>) -> Result<usize, DbError> {
        self.store().prune(now)
    }

    /// Every committed change, in revision order. Subscribe before taking the snapshot.
    pub fn subscribe(&self) -> broadcast::Receiver<ChangeRecord> {
        self.changes.subscribe()
    }

    fn store(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub async fn serve(listener: TcpListener, hub: Arc<Hub>) -> std::io::Result<()> {
    let port = listener.local_addr()?.port();
    if port != hub.port {
        return Err(std::io::Error::other(format!(
            "hub expects port {}, listener is on {port}",
            hub.port
        )));
    }
    // Prune at start, then hourly (spec §9 retention).
    let pruner = hub.clone();
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            hourly.tick().await;
            if let Err(e) = pruner.prune(chrono::Utc::now()) {
                eprintln!("zondock: prune failed: {e}");
            }
        }
    });
    let app = Router::new()
        .route("/v1/events", post(post_event))
        .route("/v1/sessions", get(get_sessions))
        .route("/v1/stream", get(get_stream))
        .route("/v1/health", get(health))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(hub);
    axum::serve(listener, app).await
}

fn error(status: StatusCode, code: &str, field: Option<&str>) -> Response {
    let mut body = json!({ "code": code });
    if let Some(field) = field {
        body["field"] = json!(field);
    }
    (status, Json(json!({ "error": body }))).into_response()
}

fn unavailable() -> Response {
    error(StatusCode::SERVICE_UNAVAILABLE, "unavailable", None)
}

/// Loopback Host only and no Origin (blocks DNS rebinding and web pages), then the bearer token.
#[allow(clippy::result_large_err)] // the Err is the ready HTTP response
fn guard(hub: &Hub, headers: &HeaderMap, need_token: bool) -> Result<(), Response> {
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok());
    let loopback = [
        format!("127.0.0.1:{}", hub.port),
        format!("localhost:{}", hub.port),
    ];
    if !host.is_some_and(|h| loopback.iter().any(|ok| ok == h))
        || headers.contains_key(header::ORIGIN)
    {
        return Err(error(StatusCode::FORBIDDEN, "forbidden", None));
    }
    let expected = format!("Bearer {}", hub.token);
    let given = headers
        .get(header::AUTHORIZATION)
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    if need_token && !constant_time_eq(given, expected.as_bytes()) {
        return Err(error(StatusCode::UNAUTHORIZED, "unauthorized", None));
    }
    Ok(())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn post_event(
    State(hub): State<Shared>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(denied) = guard(&hub, &headers, true) {
        return denied;
    }
    let body = match body {
        Ok(body) => body,
        Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large", None)
        }
        Err(_) => return error(StatusCode::BAD_REQUEST, "invalid_event", None),
    };
    let Ok(event) = serde_json::from_slice::<Event>(&body) else {
        return error(StatusCode::BAD_REQUEST, "invalid_event", None);
    };
    if let Err(invalid) = event.validate() {
        return error(StatusCode::BAD_REQUEST, "invalid_event", Some(invalid.0));
    }
    // Broadcast under the store lock so subscribers see revisions in commit order.
    let mut store = hub.store();
    match store.ingest(&event) {
        Ok(Ingest::Accepted { revision, change }) => {
            if let Some(change) = change {
                let _ = hub.changes.send(change);
            }
            let body = json!({ "result": "accepted", "revision": revision });
            (StatusCode::CREATED, Json(body)).into_response()
        }
        Ok(Ingest::Duplicate { revision }) => {
            let body = json!({ "result": "duplicate", "revision": revision });
            (StatusCode::OK, Json(body)).into_response()
        }
        Ok(Ingest::Conflict) => error(StatusCode::CONFLICT, "event_id_conflict", None),
        Err(_) => unavailable(),
    }
}

async fn get_sessions(State(hub): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(denied) = guard(&hub, &headers, true) {
        return denied;
    }
    let snapshot = hub.store().snapshot();
    snapshot.map_or_else(|_| unavailable(), |s| Json(s).into_response())
}

async fn health(State(hub): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(denied) = guard(&hub, &headers, false) {
        return denied;
    }
    Json(json!({ "apiVersion": API_VERSION, "status": "ok" })).into_response()
}

/// SSE of change batches. With Last-Event-ID the stream first replays what the client missed.
async fn get_stream(State(hub): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(denied) = guard(&hub, &headers, true) {
        return denied;
    }
    let after: Option<i64> = match headers.get("last-event-id") {
        None => None,
        Some(v) => match v.to_str().ok().and_then(|s| s.trim().parse().ok()) {
            Some(n) => Some(n),
            None => return error(StatusCode::BAD_REQUEST, "invalid_cursor", None),
        },
    };
    // Subscribe before reading the backlog so no change falls between the two.
    let live = hub.changes.subscribe();
    let backlog = {
        let store = hub.store();
        let (Ok(current), Ok(oldest)) = (store.revision(), store.oldest_change()) else {
            return unavailable();
        };
        // A cursor from another database, or older than the pruned change log, cannot be replayed.
        let replayable = |a: i64| a <= current && oldest.is_none_or(|o| a >= o - 1);
        match after {
            Some(a) if !replayable(a) => {
                return error(StatusCode::CONFLICT, "snapshot_required", None)
            }
            Some(a) => match store.changes_since(a) {
                Ok(changes) => changes,
                Err(_) => return unavailable(),
            },
            None => Vec::new(),
        }
    };
    // A lagging subscriber is dropped; it reconnects with Last-Event-ID and replays.
    let live = BroadcastStream::new(live)
        .take_while(|r| ready(r.is_ok()))
        .filter_map(|r| ready(r.ok()));
    let mut last = after.unwrap_or(0);
    let events = stream::iter(backlog).chain(live).filter_map(move |change| {
        let fresh = change.revision > last;
        last = last.max(change.revision);
        ready(fresh.then(|| {
            let event = SseEvent::default().id(change.revision.to_string());
            Ok::<_, Infallible>(event.json_data(&change).expect("plain data serializes"))
        }))
    });
    Sse::new(events)
        .keep_alive(KeepAlive::default())
        .into_response()
}
