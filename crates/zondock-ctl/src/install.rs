//! `hooks install|uninstall`: register `zondock-ctl hook` with each agent, touching only ZonDock's entries.

use serde_json::{json, Map, Value};
use std::{
    env, fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

const CLAUDE_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PermissionRequest",
    "Notification",
    "PostToolUse",
    "Stop",
    "StopFailure",
    "SessionEnd",
];
const CODEX_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PermissionRequest",
    "PostToolUse",
    "Stop",
    "SessionEnd",
];
const KIRO_TRIGGERS: &[&str] = CODEX_EVENTS;
const ANTIGRAVITY_EVENTS: &[&str] = &["SessionStart", "PreInvocation", "Stop"];
const NAMED_ENTRY: &str = "zondock";
const TIMEOUT_SECS: u64 = 5;

/// Where an agent reads hooks from.
pub enum Target {
    /// A shared settings file, `{"hooks": {"<Event>": [{"hooks": [handler]}]}}` (Claude Code, Codex).
    Merge {
        path: PathBuf,
        events: &'static [&'static str],
    },
    /// A hook file ZonDock owns outright (Kiro CLI V3 `~/.kiro/hooks/*.json`).
    Own {
        path: PathBuf,
        triggers: &'static [&'static str],
    },
    /// One entry named "zondock" in a shared file of named hooks, each event a list of handlers
    /// (Antigravity `~/.gemini/config/hooks.json`). The event is passed on the command line,
    /// because Antigravity's payload does not name it.
    Named {
        path: PathBuf,
        events: &'static [&'static str],
    },
}

impl Target {
    pub fn path(&self) -> &Path {
        match self {
            Target::Merge { path, .. } | Target::Own { path, .. } | Target::Named { path, .. } => {
                path
            }
        }
    }

    pub fn events(&self) -> &'static [&'static str] {
        match self {
            Target::Merge { events, .. } | Target::Named { events, .. } => events,
            Target::Own { triggers, .. } => triggers,
        }
    }
}

fn home() -> PathBuf {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(var).map(PathBuf::from).unwrap_or_default()
}

pub fn target(agent: &str) -> Option<Target> {
    let dir = |var: &str, default: &str| {
        env::var_os(var)
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(default))
    };
    Some(match agent {
        "claude-code" => Target::Merge {
            path: dir("CLAUDE_CONFIG_DIR", ".claude").join("settings.json"),
            events: CLAUDE_EVENTS,
        },
        "codex" => Target::Merge {
            path: dir("CODEX_HOME", ".codex").join("hooks.json"),
            events: CODEX_EVENTS,
        },
        "kiro" => Target::Own {
            path: home().join(".kiro").join("hooks").join("zondock.json"),
            triggers: KIRO_TRIGGERS,
        },
        "antigravity" => Target::Named {
            path: home().join(".gemini").join("config").join("hooks.json"),
            events: ANTIGRAVITY_EVENTS,
        },
        _ => return None,
    })
}

/// The hook command that runs `ctl` (a zondock-ctl binary): the native path in double quotes.
/// Native separators matter: Codex runs Windows hooks through `cmd.exe /C`, which rejects
/// `C:/...` paths (exit 1), while bash (Claude Code) keeps `\` inside double quotes.
pub fn hook_command(ctl: &Path, agent: &str) -> String {
    command_for(ctl, agent, cfg!(windows))
}

/// Codex on Windows runs hooks through PowerShell, where a quoted path alone is a string, not a
/// command (exit 1): the call operator `&` makes it run.
fn command_for(ctl: &Path, agent: &str, windows: bool) -> String {
    let call = if windows && agent == "codex" {
        "& "
    } else {
        ""
    };
    format!("{call}\"{}\" hook --agent {agent}", ctl.display())
}

/// Adds `name` = our entry to a file of named hooks, keeping every other entry (backup first).
pub fn install_named(path: &Path, events: &[&str], command: &str) -> io::Result<()> {
    let existing = read_json(path)?;
    let mut root = existing.clone().unwrap_or_else(|| json!({}));
    let obj = root
        .as_object_mut()
        .ok_or_else(|| invalid(path, "top level is not an object"))?;
    let entry: Map<String, Value> = events
        .iter()
        .map(|e| {
            let handler = json!({ "type": "command", "command": format!("{command} --event {e}"), "timeout": TIMEOUT_SECS });
            (e.to_string(), json!([handler]))
        })
        .collect();
    obj.insert(NAMED_ENTRY.into(), Value::Object(entry));
    if let Some(original) = existing {
        fs::write(
            path.with_extension("json.zondock-bak"),
            serde_json::to_string_pretty(&original)? + "\n",
        )?;
    }
    write_atomic(path, &root)
}

pub fn uninstall_named(path: &Path) -> io::Result<()> {
    let Some(mut root) = read_json(path)? else {
        return Ok(());
    };
    let obj = root
        .as_object_mut()
        .ok_or_else(|| invalid(path, "top level is not an object"))?;
    if obj.remove(NAMED_ENTRY).is_some() {
        write_atomic(path, &root)?;
    }
    Ok(())
}

/// Registers `ctl` as `agent`'s hook. Returns the file it changed.
pub fn install(agent: &str, ctl: &Path) -> io::Result<PathBuf> {
    let target = target(agent).ok_or_else(|| io::Error::other(format!("unknown agent {agent}")))?;
    let command = hook_command(ctl, agent);
    match &target {
        Target::Merge { path, events } => install_merge(path, events, agent, &command)?,
        Target::Own { path, triggers } => install_own(path, triggers, &command)?,
        Target::Named { path, events } => install_named(path, events, &command)?,
    }
    Ok(target.path().to_owned())
}

/// Removes ZonDock's hooks for `agent`. Returns the file it changed.
pub fn uninstall(agent: &str) -> io::Result<PathBuf> {
    let target = target(agent).ok_or_else(|| io::Error::other(format!("unknown agent {agent}")))?;
    match &target {
        Target::Merge { path, .. } => uninstall_merge(path, agent)?,
        Target::Own { path, .. } => uninstall_own(path)?,
        Target::Named { path, .. } => uninstall_named(path)?,
    }
    Ok(target.path().to_owned())
}

/// Hook status of one agent, for doctor and the widget's Integrations screen.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookStatus {
    pub agent: String,
    pub installed: usize,
    pub expected: usize,
    pub path: PathBuf,
}

pub fn status(agent: &str) -> io::Result<HookStatus> {
    let target = target(agent).ok_or_else(|| io::Error::other(format!("unknown agent {agent}")))?;
    let installed = installed_events(&target, agent)?;
    Ok(HookStatus {
        agent: agent.into(),
        installed,
        expected: target.events().len(),
        path: target.path().to_owned(),
    })
}

fn is_ours(handler: &Value, agent: &str) -> bool {
    handler
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| c.contains("zondock-ctl") && c.contains(&format!("hook --agent {agent}")))
}

fn invalid(path: &Path, why: &str) -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        format!("{}: {why}; left unchanged", path.display()),
    )
}

fn read_json(path: &Path) -> io::Result<Option<Value>> {
    match fs::read_to_string(path) {
        // Notepad and PowerShell 5.1 save UTF-8 with a BOM, which serde_json rejects.
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map(Some)
            .map_err(|_| invalid(path, "not valid JSON")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Write via a temp file and rename, so an agent never reads a half-written config.
fn write_atomic(path: &Path, value: &Value) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("zondock-tmp");
    fs::write(&tmp, serde_json::to_string_pretty(value)? + "\n")?;
    fs::rename(&tmp, path)
}

fn hooks_map<'a>(path: &Path, root: &'a mut Value) -> io::Result<&'a mut Map<String, Value>> {
    root.as_object_mut()
        .ok_or_else(|| invalid(path, "top level is not an object"))?
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| invalid(path, "\"hooks\" is not an object"))
}

/// Drops ZonDock handlers for `agent`, and any group or event list that held only them.
fn remove_ours(hooks: &mut Map<String, Value>, agent: &str) {
    hooks.retain(|_, groups| {
        let Some(groups) = groups.as_array_mut() else {
            return true;
        };
        let before = groups.len();
        groups.retain_mut(|group| {
            let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) else {
                return true;
            };
            let had = handlers.len();
            handlers.retain(|h| !is_ours(h, agent));
            !(handlers.is_empty() && had > 0)
        });
        !(groups.is_empty() && before > 0)
    });
}

pub fn install_merge(path: &Path, events: &[&str], agent: &str, command: &str) -> io::Result<()> {
    let existing = read_json(path)?;
    let mut root = existing.clone().unwrap_or_else(|| json!({}));
    let hooks = hooks_map(path, &mut root)?;
    remove_ours(hooks, agent);
    for event in events {
        let groups = hooks.entry(*event).or_insert_with(|| json!([]));
        let groups = groups
            .as_array_mut()
            .ok_or_else(|| invalid(path, "an event entry is not a list"))?;
        groups.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": TIMEOUT_SECS }] }));
    }
    if let Some(original) = existing {
        fs::write(
            path.with_extension("json.zondock-bak"),
            serde_json::to_string_pretty(&original)? + "\n",
        )?;
    }
    write_atomic(path, &root)
}

pub fn uninstall_merge(path: &Path, agent: &str) -> io::Result<()> {
    let Some(mut root) = read_json(path)? else {
        return Ok(());
    };
    let before = root.clone();
    remove_ours(hooks_map(path, &mut root)?, agent);
    if root
        .get("hooks")
        .and_then(Value::as_object)
        .is_some_and(Map::is_empty)
        && before
            .get("hooks")
            .and_then(Value::as_object)
            .is_some_and(|h| !h.is_empty())
    {
        root.as_object_mut()
            .expect("checked by hooks_map")
            .remove("hooks");
    }
    if root != before {
        write_atomic(path, &root)?;
    }
    Ok(())
}

pub fn install_own(path: &Path, triggers: &[&str], command: &str) -> io::Result<()> {
    let hooks: Vec<Value> = triggers
        .iter()
        .map(|t| json!({ "name": format!("zondock-{t}"), "trigger": t,
                         "action": { "type": "command", "command": command }, "timeout": TIMEOUT_SECS }))
        .collect();
    write_atomic(
        path,
        &json!({ "version": "v1", "description": "ZonDock: report session state to the widget", "hooks": hooks }),
    )
}

pub fn uninstall_own(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// How many events have a ZonDock handler for `agent` (doctor).
pub fn installed_events(target: &Target, agent: &str) -> io::Result<usize> {
    if let Target::Named { path, .. } = target {
        let entry = read_json(path)?.and_then(|r| r.get(NAMED_ENTRY).cloned());
        return Ok(entry
            .and_then(|e| e.as_object().cloned())
            .map(|events| {
                events
                    .values()
                    .filter(|handlers| {
                        handlers
                            .as_array()
                            .into_iter()
                            .flatten()
                            .any(|h| is_ours(h, agent))
                    })
                    .count()
            })
            .unwrap_or(0));
    }
    let list = read_json(target.path())?.and_then(|r| r.get("hooks").cloned());
    Ok(match (target, list) {
        (Target::Merge { .. }, Some(Value::Object(events))) => events
            .values()
            .filter(|groups| {
                groups.as_array().into_iter().flatten().any(|g| {
                    g.get("hooks")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .any(|h| is_ours(h, agent))
                })
            })
            .count(),
        (Target::Own { .. }, Some(Value::Array(hooks))) => hooks
            .iter()
            .filter(|h| h.get("action").is_some_and(|a| is_ours(a, agent)))
            .count(),
        _ => 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = "\"C:/Program Files/ZonDock/zondock-ctl.exe\" hook --agent claude-code";

    fn user_settings() -> Value {
        json!({
            "model": "opus",
            "hooks": {
                "Stop": [{ "hooks": [{ "type": "command", "command": "notify-send done" }] }],
                "PreToolUse": [{ "matcher": "Bash", "hooks": [{ "type": "command", "command": "guard.sh" }] }]
            }
        })
    }

    fn read(path: &Path) -> Value {
        serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn install_twice_keeps_one_entry_and_user_hooks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, user_settings().to_string()).unwrap();
        install_merge(&path, CLAUDE_EVENTS, "claude-code", CMD).unwrap();
        install_merge(&path, CLAUDE_EVENTS, "claude-code", CMD).unwrap();

        let settings = read(&path);
        assert_eq!(settings["model"], "opus");
        assert_eq!(
            settings["hooks"]["PreToolUse"],
            user_settings()["hooks"]["PreToolUse"]
        );
        let stop = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2, "user's Stop hook plus ours");
        assert_eq!(stop[0]["hooks"][0]["command"], "notify-send done");
        assert_eq!(stop[1]["hooks"][0]["command"], CMD);
        let target = Target::Merge {
            path: path.clone(),
            events: CLAUDE_EVENTS,
        };
        assert_eq!(
            installed_events(&target, "claude-code").unwrap(),
            CLAUDE_EVENTS.len()
        );
        assert_eq!(installed_events(&target, "codex").unwrap(), 0);
        // The backup is the file as it was before the last install.
        assert_eq!(
            installed_events(
                &Target::Merge {
                    path: path.with_extension("json.zondock-bak"),
                    events: CLAUDE_EVENTS
                },
                "claude-code"
            )
            .unwrap(),
            CLAUDE_EVENTS.len()
        );
    }

    #[test]
    fn uninstall_restores_the_users_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, user_settings().to_string()).unwrap();
        install_merge(&path, CLAUDE_EVENTS, "claude-code", CMD).unwrap();
        uninstall_merge(&path, "claude-code").unwrap();
        assert_eq!(read(&path), user_settings());

        let fresh = dir.path().join("fresh.json");
        install_merge(
            &fresh,
            CODEX_EVENTS,
            "codex",
            "zondock-ctl hook --agent codex",
        )
        .unwrap();
        uninstall_merge(&fresh, "codex").unwrap();
        assert_eq!(read(&fresh), json!({}));
        uninstall_merge(&dir.path().join("missing.json"), "codex").unwrap();
    }

    #[test]
    fn broken_json_is_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ \"hooks\": ").unwrap();
        let err = install_merge(&path, CLAUDE_EVENTS, "claude-code", CMD).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData);
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ \"hooks\": ");
        fs::write(&path, "[]").unwrap();
        assert!(install_merge(&path, CLAUDE_EVENTS, "claude-code", CMD).is_err());
        fs::write(&path, "\u{feff}{}").unwrap();
        assert!(install_merge(&path, CLAUDE_EVENTS, "claude-code", CMD).is_ok());
    }

    #[test]
    fn kiro_gets_its_own_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".kiro/hooks/zondock.json");
        let command = "\"/opt/zon dock/zondock-ctl\" hook --agent kiro";
        install_own(&path, KIRO_TRIGGERS, command).unwrap();
        let file = read(&path);
        assert_eq!(file["version"], "v1");
        assert_eq!(file["hooks"][4]["trigger"], "Stop");
        assert_eq!(file["hooks"][4]["action"]["command"], command);
        let target = Target::Own {
            path: path.clone(),
            triggers: KIRO_TRIGGERS,
        };
        assert_eq!(
            installed_events(&target, "kiro").unwrap(),
            KIRO_TRIGGERS.len()
        );
        uninstall_own(&path).unwrap();
        uninstall_own(&path).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn antigravity_gets_one_named_entry_beside_the_users() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hooks.json");
        let user = json!({ "my-linter-hook": { "PostToolUse": [{ "matcher": "run_command", "hooks": [{ "command": "./lint.sh" }] }] } });
        fs::write(&path, user.to_string()).unwrap();
        let cmd = "\"/opt/zondock-ctl\" hook --agent antigravity";
        install_named(&path, ANTIGRAVITY_EVENTS, cmd).unwrap();
        install_named(&path, ANTIGRAVITY_EVENTS, cmd).unwrap();
        let file = read(&path);
        assert_eq!(file["my-linter-hook"], user["my-linter-hook"]);
        assert_eq!(
            file["zondock"]["Stop"][0]["command"],
            format!("{cmd} --event Stop")
        );
        let target = Target::Named {
            path: path.clone(),
            events: ANTIGRAVITY_EVENTS,
        };
        assert_eq!(installed_events(&target, "antigravity").unwrap(), 3);
        uninstall_named(&path).unwrap();
        assert_eq!(read(&path), user);
        assert_eq!(installed_events(&target, "antigravity").unwrap(), 0);
    }

    #[test]
    fn hook_command_is_quoted_with_native_separators() {
        let ctl = Path::new("/opt/zon dock/zondock-ctl");
        assert_eq!(
            command_for(ctl, "codex", false),
            "\"/opt/zon dock/zondock-ctl\" hook --agent codex"
        );
        let win = Path::new(r"C:\Zon Dock\zondock-ctl.exe");
        assert_eq!(
            command_for(win, "codex", true),
            r#"& "C:\Zon Dock\zondock-ctl.exe" hook --agent codex"#
        );
        assert_eq!(
            command_for(win, "claude-code", true),
            r#""C:\Zon Dock\zondock-ctl.exe" hook --agent claude-code"#
        );
    }
}
