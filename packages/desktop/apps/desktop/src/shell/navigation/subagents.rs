//! The launch index contains roots only. Remember which parents have children, not
//! the child rows themselves: the server supplies those on open or disclosure.

use opencode_kit::servers::ServerKey;
use serde::Deserialize;

use super::nav_key;
use super::model::SubagentView;
use super::{state, state_mut};
use crate::App;

const KEY: &str = "navigation.subagents";
const LIMIT: usize = 128;
const WARM: usize = 8;

pub(crate) fn restore(s: &mut App) {
    let ns = opencode_storage::window_namespace(&s.window.id);
    let Some(value) = crate::storage::json(&ns, KEY) else { return };
    let Ok(mut rows) = Vec::<(String, SubagentView)>::deserialize(&value) else { return };
    rows.truncate(LIMIT);
    state_mut(s).subagents = rows;
}

fn save(s: &App) {
    if s.persists() {
        crate::windows::store::save_owned(&s.window, KEY, serde_json::json!(state(s).subagents));
    }
}

fn remember(s: &mut App, key: String, view: SubagentView) -> bool {
    let rows = &mut state_mut(s).subagents;
    rows.retain(|(k, _)| *k != key);
    if rows.len() == LIMIT {
        // Preview is the automatic "has children" hint. Only another explicit
        // choice can displace a fold or View all, even during a burst of creates.
        let hint = rows.iter().rposition(|(_, v)| *v == SubagentView::Preview);
        if hint.is_none() && view == SubagentView::Preview {
            return false;
        }
        rows.remove(hint.unwrap_or(LIMIT - 1));
    }
    rows.insert(0, (key, view));
    save(s);
    true
}

pub(crate) fn enabled(s: &App) -> bool {
    let settings = rune::Tracked::untracked(&s.settings);
    settings.new_navigation.recent_list()
}

/// An empty list from the server retires a stale disclosure. A new child must
/// not reset a previous choice, even when it arrives before the initial list.
pub(crate) fn note(s: &mut App, parent: &str, has_children: bool) -> bool {
    if !enabled(s) {
        return false;
    }
    let key = nav_key(crate::servers::runtime::active(s), parent);
    let index = state(s).subagents.iter().position(|(k, _)| *k == key);
    match (index, has_children) {
        (None, true) => remember(s, key, SubagentView::Preview),
        (Some(i), false) => {
            state_mut(s).subagents.remove(i);
            save(s);
            true
        }
        _ => false,
    }
}

pub(super) fn set(s: &mut App, key: &str, view: SubagentView) {
    remember(s, key.to_owned(), view);
    if view == SubagentView::All && let Some((server, parent)) = key.split_once('\0') {
        crate::servers::runtime::with_server_no_snap(s, &ServerKey::new(server), |s| s.list_children(parent));
    }
}

/// Personal patch: whether the list shows a row of subagents under the session `key`, and
/// whether that row stands unfolded.
fn subagents_row(s: &App, key: &str) -> Option<bool> {
    let (_, view) = super::cached_view(s);
    view.sections.iter().flat_map(|sec| sec.rows.iter()).find_map(|row| match row {
        super::model::Row::Session(sr) => sr.more.iter().find(|m| m.parent_key == key).map(|m| m.expanded),
        super::model::Row::Draft(_) => None,
    })
}

fn family_open(s: &App, key: &str) -> bool {
    state(s).collapsed.contains(&super::folds::family_id(key))
}

/// Personal patch: unfolds or folds the rows under the session `key`. Unfolded, a session known
/// to have subagents asks the server for them, so their row can count them.
pub(crate) fn set_family(s: &mut App, key: &str, open: bool) {
    super::folds::set_open(s, super::folds::family_id(key), open);
    let saved = state(s).subagents.iter().find(|(k, _)| k == key).map(|(_, view)| *view);
    match (open, saved) {
        (true, Some(view)) if view != SubagentView::All => set(s, key, SubagentView::All),
        (false, Some(SubagentView::All)) => set(s, key, SubagentView::Preview),
        _ => {}
    }
}

/// Personal patch: unfolds or folds the row of subagents under the session `key`.
pub(crate) fn set_subagents(s: &mut App, key: &str, open: bool) {
    super::folds::set_open(s, super::folds::subagents_id(key), open);
}

/// Personal patch: one step further open for the session `key`: the rows under it, then its row
/// of subagents. Whether there was a step to take.
pub(crate) fn unfold(s: &mut App, key: &str) -> bool {
    if !family_open(s, key) {
        set_family(s, key, true);
        return true;
    }
    if subagents_row(s, key) == Some(false) {
        set_subagents(s, key, true);
        return true;
    }
    false
}

/// Personal patch: one step back for the session `key`: its row of subagents folds, then the
/// rows under it. Whether there was a step to take.
pub(crate) fn fold(s: &mut App, key: &str) -> bool {
    if !family_open(s, key) {
        return false;
    }
    if subagents_row(s, key) == Some(true) {
        set_subagents(s, key, false);
    } else {
        set_family(s, key, false);
    }
    true
}

/// Personal patch: a session that opens unfolds the rows above it, up to its top session: each
/// session it forked from or runs under, and the row of subagents it stands in. That stays, as
/// any unfolding does, until a person folds it.
pub(crate) fn reveal(s: &mut App, id: &str) {
    if !enabled(s) {
        return;
    }
    let input = super::cached_or_collect_input(s);
    let mut key = nav_key(crate::servers::runtime::active(s), id);
    // A chain no longer than any real one: a loop among the links ends here.
    for _ in 0..16 {
        let Some(session) = input.sessions.iter().find(|n| *n.key == *key) else { return };
        let above = match session.parent_id.as_deref() {
            Some(parent) => {
                let above = nav_key(&session.server, parent);
                set_subagents(s, &above, true);
                if !state(s).subagents.iter().any(|(k, view)| *k == above && *view == SubagentView::All) {
                    set(s, &above, SubagentView::All);
                }
                above
            }
            None => match input.forks.get(&key) {
                Some(source) => source.clone(),
                None => return,
            },
        };
        set_family(s, &above, true);
        key = above;
    }
}

pub(crate) fn expanded<'a>(s: &'a App, server: &'a ServerKey) -> impl Iterator<Item = &'a str> {
    let nav = s.kernel.slots.try_untracked(&super::NEW_NAV).filter(|_| enabled(s));
    nav.into_iter().flat_map(|n| &n.subagents).filter_map(move |(key, view)| {
        let (owner, id) = key.split_once('\0')?;
        (*view == SubagentView::All && owner == server.as_str()).then_some(id)
    })
}

/// The foreground session already lists its children. Only warm recent explicit
/// expansions on this server; the remaining parents can be fetched on demand.
pub(crate) fn resume(s: &App, server: &ServerKey) {
    let parents = expanded(s, server).filter(|&id| {
        !matches!(&*s.route, crate::Route::Session { id: open, server: on } if on == server && open == id)
    });
    for parent in parents.take(WARM) {
        s.list_children(parent);
    }
}
