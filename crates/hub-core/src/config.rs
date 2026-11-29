//! Per-user config shared by the hub and `zondock-ctl`: port, token and stable host ID.

use serde::{Deserialize, Serialize};
use std::{env, fs, io, io::Write, path::PathBuf};

pub const DEFAULT_PORT: u16 = 4789;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub port: u16,
    pub token: String,
    pub host_id: String,
}

/// `ZONDOCK_HOME`, else `%APPDATA%\ZonDock` on Windows or `~/.config/zondock` elsewhere.
pub fn dir() -> PathBuf {
    if let Some(home) = env::var_os("ZONDOCK_HOME") {
        return home.into();
    }
    let (base, name) = if cfg!(windows) {
        (env::var_os("APPDATA").map(PathBuf::from), "ZonDock")
    } else {
        let xdg = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
        let home = || env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"));
        (xdg.or_else(home), "zondock")
    };
    base.unwrap_or_else(|| PathBuf::from(".")).join(name)
}

fn path() -> PathBuf {
    dir().join("config.json")
}

pub fn load() -> io::Result<Config> {
    Ok(serde_json::from_str(&fs::read_to_string(path())?)?)
}

pub fn load_or_create() -> io::Result<Config> {
    match load() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        other => return other,
    }
    let config = Config {
        port: DEFAULT_PORT,
        token: random_hex(32)?,
        host_id: format!("local-{}", random_hex(4)?),
    };
    save(&config)?;
    Ok(config)
}

pub fn save(config: &Config) -> io::Result<()> {
    fs::create_dir_all(dir())?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // shortcut: token sits in a user-only file; move it to the OS credential store (spec §9) before v1.
    options
        .open(path())?
        .write_all(serde_json::to_string_pretty(config)?.as_bytes())
}

pub fn random_hex(bytes: usize) -> io::Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}
