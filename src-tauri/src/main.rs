// No console window behind the widget in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::{Duration, Utc};
use hub_api::Hub;
use hub_core::{config, Attention, SessionKey, Snapshot, Store};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};
use tokio::sync::broadcast::error::RecvError;

#[tauri::command]
fn get_snapshot(hub: State<'_, Arc<Hub>>) -> Result<Snapshot, String> {
    hub.snapshot().map_err(|e| e.to_string())
}

/// The user opened a finished turn: drop its "new" flag. `turn_count` guards against a newer turn.
#[tauri::command]
fn mark_seen(hub: State<'_, Arc<Hub>>, key: SessionKey, turn_count: u32) -> Result<(), String> {
    hub.set_attention(&key, turn_count, Attention::Seen)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn snooze_turn(
    hub: State<'_, Arc<Hub>>,
    key: SessionKey,
    turn_count: u32,
    minutes: u16,
) -> Result<(), String> {
    let until = Utc::now() + Duration::minutes(minutes.into());
    hub.set_attention(&key, turn_count, Attention::SnoozeUntil(until))
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let cfg = config::load_or_create()?;
            let store = Store::open(&config::dir().join("zondock.db"))?;
            // Bind here so a busy port fails startup with a clear message instead of a silent widget.
            let listener = std::net::TcpListener::bind(("127.0.0.1", cfg.port)).map_err(|e| {
                format!(
                    "cannot listen on 127.0.0.1:{} ({e}); is another hub running?",
                    cfg.port
                )
            })?;
            listener.set_nonblocking(true)?;
            let hub = Hub::new(store, cfg.token, cfg.port);
            app.manage(hub.clone());

            let mut changes = hub.subscribe();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match changes.recv().await {
                        Ok(change) => {
                            let _ = handle.emit("hub_changed", &change);
                        }
                        // The UI sees the revision gap and reloads the snapshot.
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });
            tauri::async_runtime::spawn(async move {
                let result = match tokio::net::TcpListener::from_std(listener) {
                    Ok(listener) => hub_api::serve(listener, hub).await,
                    Err(e) => Err(e),
                };
                if let Err(e) = result {
                    eprintln!("zondock: hub API stopped: {e}");
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            mark_seen,
            snooze_turn
        ])
        .run(tauri::generate_context!())
        .expect("error while running ZonDock");
}
