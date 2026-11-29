//! Per-user config shared by the hub and `zondock-ctl`: port, token and stable host ID.

use serde::{Deserialize, Serialize};
use std::{env, fs, io, io::Write, path::PathBuf};

pub const DEFAULT_PORT: u16 = 4789;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub port: u16,
    /// Empty on disk when the token lives in the OS credential store; filled in by `load`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    pub host_id: String,
}

/// Credential-store entry for this config's token; per host ID, so separate configs never clash.
fn secret_name(host_id: &str) -> String {
    format!("ZonDock/{host_id}")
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

fn read_file() -> io::Result<Config> {
    Ok(serde_json::from_str(&fs::read_to_string(path())?)?)
}

/// The token comes from the file if it is there (older installs, no credential store),
/// otherwise from the OS credential store.
pub fn load() -> io::Result<Config> {
    let mut config = read_file()?;
    if config.token.is_empty() {
        config.token = hub_os::secret::get(&secret_name(&config.host_id)).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "token missing from the credential store",
            )
        })?;
    }
    Ok(config)
}

/// Hub start: create the config, or move an existing token from the file into the credential
/// store when one is available (spec §9). The file keeps the token if the store write fails.
pub fn load_or_create() -> io::Result<Config> {
    let config = match load() {
        Ok(config) => config,
        // No config yet.
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path().exists() => Config {
            port: DEFAULT_PORT,
            token: random_hex(32)?,
            host_id: format!("local-{}", random_hex(4)?),
        },
        // Config without a token and nothing in the store (entry removed): issue a new token,
        // keep the port and host ID. Hooks read the token from the same place, so they follow.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Config {
            token: random_hex(32)?,
            ..read_file()?
        },
        Err(e) => return Err(e),
    };
    save(&config)?;
    Ok(config)
}

/// Writes the config; the token goes to the credential store when possible, else into the file.
pub fn save(config: &Config) -> io::Result<()> {
    let in_store = hub_os::secret::set(&secret_name(&config.host_id), &config.token);
    let on_disk = Config {
        token: if in_store {
            String::new()
        } else {
            config.token.clone()
        },
        ..config.clone()
    };
    fs::create_dir_all(dir())?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path())?
        .write_all(serde_json::to_string_pretty(&on_disk)?.as_bytes())
}

pub fn random_hex(bytes: usize) -> io::Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // ZONDOCK_HOME is process-wide, so the config cases run in one test.
    #[test]
    fn create_reload_and_recover_a_lost_token() {
        let dir = tempfile::tempdir().unwrap();
        env::set_var("ZONDOCK_HOME", dir.path());
        let created = load_or_create().unwrap();
        assert_eq!(created.token.len(), 64);
        assert_eq!(load().unwrap().token, created.token);
        assert_eq!(load_or_create().unwrap().host_id, created.host_id);

        // Simulate a store-only token whose entry is gone: hub issues a new one, keeps host ID.
        let mut stripped = created.clone();
        stripped.token.clear();
        fs::write(path(), serde_json::to_string(&stripped).unwrap()).unwrap();
        hub_os::secret::delete(&secret_name(&created.host_id));
        assert!(load().is_err());
        let recovered = load_or_create().unwrap();
        assert_eq!(
            (recovered.host_id.as_str(), recovered.port),
            (created.host_id.as_str(), created.port)
        );
        assert_ne!(recovered.token, created.token);
        assert_eq!(load().unwrap().token, recovered.token);
        env::remove_var("ZONDOCK_HOME");
    }
}
