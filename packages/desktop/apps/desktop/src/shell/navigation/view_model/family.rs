//! Requests and visibility inherited along a session's parent and child links.

use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};

use super::{FamilyRequest, NavSession, Status, ViewInput, nav_key_in};

pub(super) fn family_requests(sessions: &[Rc<NavSession>]) -> FxHashMap<usize, FamilyRequest> {
    sessions.iter().enumerate()
        .filter(|(_, s)| matches!(s.status, Status::Approval | Status::Question))
        .map(|(idx, s)| (idx, FamilyRequest { kind: s.status, since: s.request_since.unwrap_or(s.activity) }))
        .collect()
}

/// Personal patch: each session's main session, by the chain of parents the list has.
pub(super) fn roots(sessions: &[Rc<NavSession>], by_key: &FxHashMap<&str, usize>) -> Vec<usize> {
    let mut pkey = String::new();
    let root_of = |start: usize| {
        let mut cur = start;
        for _ in 0..32 {
            let Some(pid) = sessions[cur].parent_id.as_deref() else { break };
            let Some(&parent) = by_key.get(nav_key_in(&mut pkey, &sessions[cur].server, pid)) else { break };
            cur = parent;
        }
        cur
    };
    (0..sessions.len()).map(root_of).collect()
}

/// Personal patch: which main sessions wait for the person: a request in the family, or a run of
/// the main one that failed or ended unread.
pub(super) fn waiting(sessions: &[Rc<NavSession>], roots: &[usize]) -> Vec<bool> {
    let mut out = vec![false; sessions.len()];
    for (idx, s) in sessions.iter().enumerate() {
        out[roots[idx]] |= match s.status {
            Status::Approval | Status::Question => true,
            Status::Failed | Status::Unread => roots[idx] == idx,
            Status::Working | Status::Idle => false,
        };
    }
    out
}

/// A malformed loop has no root and would disappear entirely. Cut one edge per loop.
pub(super) fn break_cycles(parents: &mut [Option<usize>]) {
    let mut visited = vec![None; parents.len()];
    for start in 0..parents.len() {
        let mut cur = start;
        while let Some(parent) = parents[cur] {
            if let Some(origin) = visited[cur] {
                if origin == start {
                    parents[cur] = None;
                }
                break;
            }
            visited[cur] = Some(start);
            cur = parent;
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct AncestorState {
    pub(super) archived: bool,
    pub(super) hidden: bool,
    pub(super) missing: bool,
}

pub(super) fn resolve_ancestors(
    sessions: &[Rc<NavSession>],
    by_key: &FxHashMap<&str, usize>,
    is_hidden: &dyn Fn(&NavSession) -> bool,
) -> Vec<AncestorState> {
    let n = sessions.len();
    let mut out = vec![AncestorState::default(); n];
    let mut seen: FxHashSet<usize> = FxHashSet::with_capacity_and_hasher(8, Default::default());
    let mut pkey = String::new();
    for (idx, slot) in out.iter_mut().enumerate() {
        if sessions[idx].parent_id.is_none() {
            continue;
        }
        seen.clear();
        seen.insert(idx);
        let mut cur = idx;
        let mut state = AncestorState::default();
        while let Some(pid) = sessions[cur].parent_id.as_deref() {
            let Some(&pidx) = by_key.get(nav_key_in(&mut pkey, &sessions[cur].server, pid)) else {
                state.missing = true;
                break;
            };
            if !seen.insert(pidx) {
                state.missing = true;
                break;
            }
            let anc: &NavSession = &sessions[pidx];
            if anc.archived {
                state.archived = true;
            }
            if is_hidden(anc) {
                state.hidden = true;
            }
            cur = pidx;
        }
        *slot = state;
    }
    out
}

pub(super) fn must_show(
    input: &ViewInput,
    requests: &FxHashMap<usize, FamilyRequest>,
    children: &FxHashMap<usize, Vec<usize>>,
) -> Vec<bool> {
    let n = input.sessions.len();
    // Keep the entire path to a selection or request visible through folded branches.
    let mut must_show_cache: Vec<Option<bool>> = vec![None; n];
    fn compute_must_show(
        idx: usize,
        input: &ViewInput,
        requests: &FxHashMap<usize, FamilyRequest>,
        children: &FxHashMap<usize, Vec<usize>>,
        cache: &mut [Option<bool>],
    ) -> bool {
        if let Some(v) = cache[idx] {
            return v;
        }
        // Break cycles defensively before recursing.
        cache[idx] = Some(false);
        let direct = requests.contains_key(&idx) || input.selected.as_deref() == Some(input.sessions[idx].key.as_ref());
        let v = direct
            || children
                .get(&idx)
                .is_some_and(|kids| kids.iter().any(|&c| compute_must_show(c, input, requests, children, cache)));
        cache[idx] = Some(v);
        v
    }
    let mut must_show = vec![false; n];
    if !children.is_empty() {
        for idx in 0..n {
            must_show[idx] = compute_must_show(idx, input, requests, children, &mut must_show_cache);
        }
    }
    must_show
}
