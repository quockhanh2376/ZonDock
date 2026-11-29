//! Send events to the hub; while it is down, keep them in `spool.jsonl` and resend for 24 h (spec §9).

use chrono::{Duration as Age, Utc};
use hub_core::{config::Config, Event};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    time::Duration,
};

const MAX_SPOOLED: usize = 1000;

pub fn spool_path(dir: &Path) -> PathBuf {
    dir.join("spool.jsonl")
}

enum Sent {
    /// Stored, or rejected for good (bad payload, conflict): never resend.
    Done,
    /// Hub unreachable or busy: keep for later.
    Retry,
}

fn send(agent: &ureq::Agent, cfg: &Config, event: &Event) -> Sent {
    let result = agent
        .post(&format!("http://127.0.0.1:{}/v1/events", cfg.port))
        .set("Authorization", &format!("Bearer {}", cfg.token))
        .send_json(event);
    match result {
        Ok(_) => Sent::Done,
        Err(ureq::Error::Status(code, _)) if code != 503 => Sent::Done,
        Err(_) => Sent::Retry,
    }
}

/// Sends spooled events oldest first, then `event`, so the hub never sees a newer state before an older one.
pub fn deliver(cfg: &Config, dir: &Path, event: Event) {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(300))
        .timeout(Duration::from_millis(1500))
        .build();
    let cutoff = Utc::now() - Age::hours(24);
    let mut queue: Vec<Event> = take_spool(dir)
        .into_iter()
        .filter(|e| e.timestamp > cutoff)
        .collect();
    queue.push(event);

    let mut keep = Vec::new();
    for event in queue {
        // After one failure, skip the rest instead of waiting out a timeout per event.
        if !keep.is_empty() || matches!(send(&agent, cfg, &event), Sent::Retry) {
            keep.push(event);
        }
    }
    if !keep.is_empty() {
        let _ = append_spool(dir, &keep);
    }
}

/// Exclusive lock shared by every hook process touching the spool; released when dropped
/// (also if the process dies).
fn lock_spool(dir: &Path) -> std::io::Result<fs::File> {
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("spool.lock"))?;
    lock.lock()?;
    Ok(lock)
}

/// Claims the spool by renaming it, so two hook processes never resend the same file.
fn take_spool(dir: &Path) -> Vec<Event> {
    if !spool_path(dir).exists() {
        return Vec::new();
    }
    let Ok(_lock) = lock_spool(dir) else {
        return Vec::new();
    };
    let Ok(suffix) = hub_core::config::random_hex(4) else {
        return Vec::new();
    };
    let claimed = dir.join(format!("spool.{suffix}.sending"));
    if fs::rename(spool_path(dir), &claimed).is_err() {
        return Vec::new();
    }
    let events = read_events(&claimed);
    let _ = fs::remove_file(&claimed);
    events
}

pub fn read_events(path: &Path) -> Vec<Event> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| serde_json::from_str(&line).ok())
        .collect()
}

fn append_spool(dir: &Path, events: &[Event]) -> std::io::Result<()> {
    let _lock = lock_spool(dir)?;
    let path = spool_path(dir);
    let mut all = read_events(&path);
    all.extend_from_slice(events);
    let start = all.len().saturating_sub(MAX_SPOOLED);
    let mut out = Vec::new();
    for event in &all[start..] {
        serde_json::to_writer(&mut out, event)?;
        out.push(b'\n');
    }
    fs::File::create(&path)?.write_all(&out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hub_core::{Scope, Source, Status};

    fn event(id: &str) -> Event {
        Event {
            schema_version: 1,
            event_id: id.into(),
            host_id: "h".into(),
            agent_type: "claude-code".into(),
            scope: Scope::Session,
            source: Source::Hook,
            session_id: Some("s".into()),
            turn_id: None,
            status: Some(Status::Running),
            event_kind: None,
            project_name: None,
            message: None,
            window_hint: None,
            source_sequence: None,
            timestamp: Utc::now(),
        }
    }

    #[test]
    fn concurrent_appends_lose_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_owned();
        let writers: Vec<_> = (0..8)
            .map(|t| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for i in 0..20 {
                        append_spool(&path, &[event(&format!("{t}-{i}"))]).unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        assert_eq!(read_events(&spool_path(&path)).len(), 160);
        assert_eq!(take_spool(&path).len(), 160);
        assert!(take_spool(&path).is_empty());
    }
}
