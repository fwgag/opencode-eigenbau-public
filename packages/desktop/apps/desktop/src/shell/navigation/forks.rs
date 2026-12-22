//! Personal patch: a fork stands beside the session it was forked from and carries a mark.
//! The relation is the server's own (`SessionInfo::fork_source`); nothing is saved here.

use opencode_kit::model::SessionInfo;

use crate::tabs::Tab;
use crate::App;

/// Leads a fork's title in the strips and lists.
pub const MARK: &str = "↳ ";

/// The session tab `t`'s session was forked from, on the server the window works against.
pub fn source_of<'a>(s: &'a App, t: &Tab) -> Option<&'a str> {
    if t.is_draft() || t.server != *crate::servers::runtime::active(s) {
        return None;
    }
    let info = s.session(&t.id)?;
    if !is_fork(info) {
        return None;
    }
    info.fork_source()
}

/// The order that puts each row behind its parent, a row's own children behind it; `None`
/// when no row has a parent among the rows.
fn order_by_parent(parent: &[Option<usize>]) -> Option<Vec<usize>> {
    if parent.iter().all(Option::is_none) {
        return None;
    }
    let n = parent.len();
    let mut out = Vec::with_capacity(n);
    let mut done = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    for root in 0..n {
        if parent[root].is_some() || done[root] {
            continue;
        }
        stack.push(root);
        while let Some(k) = stack.pop() {
            if done[k] {
                continue;
            }
            done[k] = true;
            out.push(k);
            for c in (0..n).rev() {
                if parent[c] == Some(k) && !done[c] {
                    stack.push(c);
                }
            }
        }
    }
    for k in 0..n {
        if !done[k] {
            out.push(k);
        }
    }
    Some(out)
}

fn family_order(s: &App, tabs: &[&Tab]) -> Option<Vec<usize>> {
    let parent: Vec<Option<usize>> = tabs
        .iter()
        .enumerate()
        .map(|(k, t)| {
            let src = source_of(s, t)?;
            tabs.iter().position(|o| !o.is_draft() && o.server == t.server && o.id.as_str() == src).filter(|&p| p != k)
        })
        .collect();
    order_by_parent(&parent)
}

/// Whether `info` is a fork: a root session with a source.
pub fn is_fork(info: &SessionInfo) -> bool {
    info.parent.is_none() && info.fork_source().is_some_and(|src| src != info.id.as_str())
}

/// A session's title as the lists show it: a fork's leads with [`MARK`].
pub fn list_title(info: &SessionInfo) -> Box<str> {
    if is_fork(info) { [MARK, &*info.title].concat().into_boxed_str() } else { info.title.clone() }
}

/// Whether `shown` is [`list_title`] of `info`, without building it.
pub fn list_title_is(shown: &str, info: &SessionInfo) -> bool {
    if is_fork(info) { shown.strip_prefix(MARK) == Some(&*info.title) } else { shown == &*info.title }
}

/// Home's rows with each fork moved behind its source.
pub fn infos_beside_source(rows: &mut Vec<&SessionInfo>) {
    let parent: Vec<Option<usize>> = rows
        .iter()
        .enumerate()
        .map(|(k, ses)| {
            if !is_fork(ses) {
                return None;
            }
            let src = ses.fork_source()?;
            rows.iter().position(|o| o.id.as_str() == src).filter(|&p| p != k)
        })
        .collect();
    if let Some(order) = order_by_parent(&parent) {
        *rows = order.into_iter().map(|k| rows[k]).collect();
    }
}

/// The Sessions list's rows (`list`, indices into `sessions`) with each fork moved behind its
/// source; `forks` maps a fork's key to its source's.
pub fn list_beside_source(sessions: &[std::rc::Rc<super::model::NavSession>], forks: &std::collections::HashMap<String, String>, list: Vec<usize>) -> Vec<usize> {
    if forks.is_empty() {
        return list;
    }
    let parent: Vec<Option<usize>> = list
        .iter()
        .enumerate()
        .map(|(k, &idx)| {
            let src = forks.get(&*sessions[idx].key)?;
            list.iter().position(|&o| &*sessions[o].key == src.as_str()).filter(|&p| p != k)
        })
        .collect();
    match order_by_parent(&parent) {
        Some(order) => order.into_iter().map(|k| list[k]).collect(),
        None => list,
    }
}

/// `tabs` with each fork moved behind its source.
pub fn tabs_beside_source<'t>(s: &App, tabs: Vec<&'t Tab>) -> Vec<&'t Tab> {
    match family_order(s, &tabs) {
        Some(order) => order.into_iter().map(|k| tabs[k]).collect(),
        None => tabs,
    }
}

/// `indices` into `s.tabs` with each fork moved behind its source.
pub fn beside_source(s: &App, indices: Vec<usize>) -> Vec<usize> {
    let tabs: Vec<&Tab> = indices.iter().filter_map(|&i| s.tabs.get(i)).collect();
    if tabs.len() != indices.len() {
        return indices;
    }
    match family_order(s, &tabs) {
        Some(order) => order.into_iter().map(|k| indices[k]).collect(),
        None => indices,
    }
}
