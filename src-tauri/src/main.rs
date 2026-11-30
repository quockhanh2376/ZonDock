// No console window behind the widget in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use chrono::{Duration, Utc};
use hub_api::Hub;
use hub_core::{config, Attention, SessionKey, Snapshot, Store};
use std::{collections::HashMap, sync::Arc};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_window_state::StateFlags;
use tokio::sync::broadcast::error::RecvError;
use zondock_ctl::{agents::AGENTS, install};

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

/// Brings the session's window forward (spec §9 focus_session): "window", "unavailable",
/// "denied" or "unsupported". Only ever runs on a user click.
#[tauri::command]
fn focus_session(hub: State<'_, Arc<Hub>>, key: SessionKey) -> Result<String, String> {
    let snapshot = hub.snapshot().map_err(|e| e.to_string())?;
    let hint = snapshot
        .sessions
        .into_iter()
        .find(|s| {
            s.host_id == key.host_id
                && s.agent_type == key.agent_type
                && s.session_id == key.session_id
        })
        .and_then(|s| s.window_hint);
    let focus = match hint {
        Some(h) => match &h.window_id {
            Some(id) => hub_os::focus_window(id, &h.app),
            None => hub_os::Focus::Unavailable,
        },
        None => hub_os::Focus::Unavailable,
    };
    Ok(focus.as_str().into())
}

/// The zondock-ctl shipped next to this app (installer sidecar, or the same cargo target dir).
fn bundled_ctl() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = if cfg!(windows) {
        "zondock-ctl.exe"
    } else {
        "zondock-ctl"
    };
    let ctl = exe.with_file_name(name);
    if ctl.is_file() {
        Ok(ctl)
    } else {
        Err(format!("{} not found; reinstall ZonDock", ctl.display()))
    }
}

/// Hook status per agent for the Integrations screen (spec §10).
#[tauri::command]
fn integrations() -> Result<Vec<install::HookStatus>, String> {
    AGENTS
        .iter()
        .map(|agent| install::status(agent).map_err(|e| e.to_string()))
        .collect()
}

#[tauri::command]
fn set_integration(agent: String, enabled: bool) -> Result<(), String> {
    if !AGENTS.contains(&agent.as_str()) {
        return Err(format!("unknown agent {agent}"));
    }
    let result = if enabled {
        install::install(&agent, &bundled_ctl()?)
    } else {
        install::uninstall(&agent)
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Shows the widget, or hides it when it is already showing (tray click).
fn toggle_widget(app: &AppHandle, force_show: bool) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if !force_show && window.is_visible().unwrap_or(false) {
        let _ = window.hide();
    } else {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn main() {
    let result = tauri::Builder::default()
        // Must come first: a second launch hands over to the running widget and exits.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            toggle_widget(app, true)
        }))
        // Off until the user ticks it in the tray menu (spec W6: autostart is optional).
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        // Remember where the widget sat; visibility is ours (tray), not restored.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(StateFlags::SIZE | StateFlags::POSITION)
                .build(),
        )
        // Closing the widget keeps the hub running so hooks still land; Quit is in the tray menu.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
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

            let show = MenuItem::with_id(app, "show", "Hiện ZonDock", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Thoát ZonDock", true, None::<&str>)?;
            let autostart_on = app.autolaunch().is_enabled().unwrap_or(false);
            let autostart = CheckMenuItem::with_id(
                app,
                "autostart",
                "Khởi động cùng Windows",
                true,
                autostart_on,
                None::<&str>,
            )?;
            let autostart_item = autostart.clone();
            let mut tray = TrayIconBuilder::with_id("zondock")
                .tooltip("ZonDock")
                .menu(&Menu::with_items(app, &[&show, &autostart, &quit])?)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "show" => toggle_widget(app, true),
                    "autostart" => {
                        // The menu already flipped the tick; make the OS match, or undo the tick.
                        let want = autostart_item.is_checked().unwrap_or(false);
                        let launcher = app.autolaunch();
                        let result = if want {
                            launcher.enable()
                        } else {
                            launcher.disable()
                        };
                        if let Err(e) = result {
                            eprintln!("zondock: autostart: {e}");
                            let _ = autostart_item.set_checked(!want);
                        }
                    }
                    // Exiting stops the hub and frees the port (spec §10).
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_widget(tray.app_handle(), false);
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            let mut changes = hub.subscribe();
            let handle = app.handle().clone();
            let key = |s: &hub_core::Session| {
                (
                    s.host_id.clone(),
                    s.agent_type.clone(),
                    s.session_id.clone(),
                )
            };
            let mut last: HashMap<_, hub_core::Status> = hub
                .snapshot()?
                .sessions
                .iter()
                .map(|s| (key(s), s.status))
                .collect();
            tauri::async_runtime::spawn(async move {
                loop {
                    match changes.recv().await {
                        Ok(change) => {
                            let _ = handle.emit("hub_changed", &change);
                            if let hub_core::Change::Session(s) = &change.change {
                                let prev = last.insert(key(s), s.status);
                                // No toast while the user is looking at the widget.
                                let watching = handle
                                    .get_webview_window("main")
                                    .and_then(|w| w.is_focused().ok())
                                    .unwrap_or(false);
                                if let (false, Some((title, body))) =
                                    (watching, hub_core::toast::message(prev, s))
                                {
                                    let _ = handle
                                        .notification()
                                        .builder()
                                        .title(title)
                                        .body(body)
                                        .show();
                                }
                            }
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
            snooze_turn,
            integrations,
            set_integration,
            focus_session
        ])
        .run(tauri::generate_context!());
    // The app has no console, so a startup failure (busy port, unreadable config) needs a dialog.
    if let Err(e) = result {
        hub_os::alert("ZonDock", &format!("ZonDock không khởi động được:\n{e}"));
        std::process::exit(1);
    }
}
