//! Personal patch: a finished session keeps its mark after it was looked at. It calls for the
//! person until they answer in it (a new run starts) or mark it read. Kept globally under
//! `navigation.ownPending`: since when runs count, and when each session was marked read.

use std::collections::HashMap;

use opencode_kit::servers::ServerKey;
use serde_json::json;

use crate::App;

const KEY: &str = "navigation.ownPending";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    /// Runs that ended before this do not count (ms).
    pub since: i64,
    /// When a session was last marked read (ms), by its `navigation::nav_key`.
    pub done: HashMap<String, i64>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn restore(s: &mut App) {
    let stored = crate::storage::json(crate::restore::GLOBAL, KEY);
    let fresh = stored.is_none();
    let mut doc = Doc::default();
    if let Some(v) = &stored {
        doc.since = v["since"].as_i64().unwrap_or(0);
        doc.done = v["done"].as_object().into_iter().flatten().filter_map(|(k, x)| Some((k.clone(), x.as_i64()?))).collect();
    }
    if fresh {
        doc.since = now_ms();
    }
    super::state_mut(s).own_pending = doc;
    if fresh {
        save(s);
    }
}

fn save(s: &App) {
    if s.persists() {
        let doc = &super::state(s).own_pending;
        crate::storage::set_json(crate::restore::GLOBAL, KEY, &json!({ "since": doc.since, "done": doc.done }));
    }
}

/// Whether root session `id` ended a run the person has neither answered nor marked read.
pub fn pending(s: &App, server: &ServerKey, id: &str) -> bool {
    if server != crate::servers::runtime::active(s) {
        return false;
    }
    let Some(info) = s.session_untracked(id) else { return false };
    if !info.parent.is_none() {
        return false;
    }
    let Some(idle) = info.idle.get() else { return false };
    let doc = &super::state(s).own_pending;
    // Before the store loads nothing counts; `--pending-since MS` sets the time for a harness run.
    let since = if doc.since > 0 {
        doc.since
    } else {
        match crate::arg("--pending-since").and_then(|v| v.parse::<i64>().ok()) {
            Some(ms) => ms,
            None => return false,
        }
    };
    let read = doc.done.get(&super::nav_key(server, id)).copied().unwrap_or(0);
    idle > since.max(read)
}

/// Marks root session `id` read as of now.
pub fn done(s: &mut App, server: &ServerKey, id: &str) {
    let key = super::nav_key(server, id);
    super::state_mut(s).own_pending.done.insert(key, now_ms());
    save(s);
}
