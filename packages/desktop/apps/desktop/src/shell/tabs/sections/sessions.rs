//! Sections from the Recent sidebar, which lists every session, open as a tab or not: a session
//! goes into a section, a new one or out of its own by its uid (`tabs::session_uid`, its tab's).
//! A section folds there under the list's own collapse state (`section:<id>`).
//!
//! Personal patch: a session takes its forks along, and one started from another (a fork, a new
//! session, one an agent opens) joins that one's section.

use opencode_i18n::t;
use opencode_kit::servers::ServerKey;
use rune::Tx;
use serde_json::Value;

use super::{Section, naming, naming_step, ops, state, update};
use crate::shell::navigation::{self, tab_filter};
use crate::tabs::session_uid;
use crate::{App, Route};

/// Sessions the server said it made, kept until their first message says where it came from.
const FRESH: usize = 64;

/// Session `uid` and the forks listed under it in its section, theirs in turn.
pub(crate) fn family(s: &App, uid: &str) -> Vec<String> {
    let mut out = vec![uid.to_owned()];
    let input = navigation::cached_or_collect_input(s);
    if input.forks.is_empty() {
        return out;
    }
    let doc = &state(s).doc;
    let section = |uid: &str| doc.section_of(uid).map(|x| x.id.as_str());
    let own = section(uid);
    let mut at = 0;
    while at < out.len() {
        if let Some(source) = input.sessions.iter().find(|x| *x.uid == *out[at]).map(|x| &*x.key) {
            for x in input.sessions.iter().filter(|x| input.forks.get(&*x.key).is_some_and(|src| src == source)) {
                if section(&x.uid) == own && !out.iter().any(|u| **u == *x.uid) {
                    out.push(x.uid.to_string());
                }
            }
        }
        at += 1;
    }
    out
}

/// `uids` to the top of section `id`, in their order.
fn put(s: &mut App, uids: Vec<String>, id: &str) {
    update(s, |d| {
        d.pull(&uids);
        if let Some(sec) = d.get_mut(id) {
            sec.members.splice(0..0, uids);
        }
    });
    ops::settle(s);
}

/// Session `uid` with its forks to the top of section `id`.
pub fn add(s: &mut App, uid: &str, id: &str) {
    let doc = &state(s).doc;
    if doc.get(id).is_none() || doc.section_of(uid).is_some_and(|x| x.id == id) {
        return;
    }
    let uids = family(s, uid);
    put(s, uids, id);
}

/// A new section of sessions `uids`, after the others: its name field opens in its header where
/// the Recent sidebar shows, else a small menu asks for the name first.
pub fn create(s: &mut App, uids: &[String], tx: &mut Tx) {
    if !super::in_recent(s) {
        return tab_filter::name_group(s, uids.to_vec(), tx);
    }
    let id = create_named(s, t!("rune.sections.new"), uids, tx);
    let Some(name) = state(s).doc.get(&id).map(|x| x.name.clone()) else { return };
    naming_step(s, naming::Event::Start { section: &id, text: "", before: &name, created: true }, tx);
}

/// A new section `name` of sessions `uids` with their forks, after the others. A filter that is
/// on would hide it, so it goes off. The section's id.
pub fn create_named(s: &mut App, name: &str, uids: &[String], tx: &mut Tx) -> String {
    let id = crate::windows::store::new_id();
    let name = state(s).doc.unique_name(name.trim(), &id);
    let mut members: Vec<String> = Vec::new();
    for uid in uids {
        for one in family(s, uid) {
            if !members.contains(&one) {
                members.push(one);
            }
        }
    }
    tab_filter::clear(s);
    tx.animated();
    let section = Section { id: id.clone(), name, collapsed: false, members };
    update(s, |d| {
        d.pull(&section.members);
        d.sections.push(section);
    });
    ops::settle(s);
    if super::in_recent(s) {
        tx.scroll_into_view_in(navigation::list::SCROLL_KEY, format!("nav-vhdr-{}", list_id(&id)));
    }
    id
}

/// Session `uid` with its forks out of its section.
pub fn remove(s: &mut App, uid: &str) {
    if state(s).doc.section_of(uid).is_some() {
        let gone = family(s, uid);
        update(s, |d| d.pull(&gone));
        ops::settle(s);
    }
}

/// Folds or unfolds section `id` in the Recent sidebar.
pub fn fold(s: &mut App, id: &str) {
    let key = list_id(id);
    let c = &mut navigation::state_mut(s).collapsed;
    if !c.remove(&key) {
        c.insert(key.clone());
    }
    navigation::folds::save(s, &key);
}

/// A new session's draft in section `id`.
pub fn new_in(s: &mut App, id: &str, tx: &mut Tx) {
    start(s, Some(id.to_owned()), tx);
}

/// New session from wherever the person is: in the section whose filter is on, else in the open
/// session's or draft's.
pub fn new_here(s: &mut App, tx: &mut Tx) {
    let id = tab_filter::active_group(s).map(str::to_owned).or_else(|| open_section(s));
    start(s, id, tx);
}

fn open_section(s: &App) -> Option<String> {
    if s.settings_open() {
        return None;
    }
    let uid = match &*s.route {
        Route::Session { server, id } => session_uid(server, s.root_of(id)),
        Route::Draft(id) => id.clone(),
        Route::Home | Route::Automations => return None,
    };
    state(s).doc.section_of(&uid).map(|x| x.id.clone())
}

/// The draft can open later, once the server has made its folder, so where it goes waits with
/// the page it was asked for on.
fn start(s: &mut App, id: Option<String>, tx: &mut Tx) {
    let route = rune::Tracked::version(&s.route);
    navigation::state(s).joining.replace(id.map(|id| (id, route)));
    s.start_new_session(tx);
}

/// The section the draft about to open joins, if one was asked for on this page.
pub(crate) fn take_joining(s: &App) -> Option<String> {
    let (id, route) = s.kernel.slots.untracked(&navigation::NEW_NAV).joining.take()?;
    (route == rune::Tracked::version(&s.route)).then_some(id)
}

/// The open draft goes into section `id`.
pub(crate) fn join_open_draft(s: &mut App, id: &str) {
    if let Route::Draft(draft) = (*s.route).clone() {
        add(s, &draft, id);
    }
}

/// Tab `from` goes on as `to`, in the same place of its section: a draft that became a session,
/// or one that failed to start and is a draft again.
pub(crate) fn renamed(s: &mut App, from: &str, to: &str) {
    if from == to || state(s).doc.section_of(from).is_none() {
        return;
    }
    let to = [to.to_owned()];
    update(s, |d| {
        d.pull(&to);
        for m in d.sections.iter_mut().flat_map(|sec| &mut sec.members).filter(|m| *m == from) {
            m.clone_from(&to[0]);
        }
    });
}

/// Session `new` was started from session `source`: it joins its section, unless it is in one.
pub(crate) fn inherit(s: &mut App, server: &ServerKey, source: &str, new: &str) {
    let (from, to) = (session_uid(server, s.root_of(source)), session_uid(server, new));
    let doc = &state(s).doc;
    if from == to || doc.section_of(&to).is_some() {
        return;
    }
    if let Some(id) = doc.section_of(&from).map(|x| x.id.clone()) {
        put(s, vec![to], &id);
    }
}

/// Server news about session `sid`: a fork joins its source's section, and a session just made
/// that of the session its first message comes from.
pub(crate) fn event(s: &mut App, ty: &str, data: &Value, sid: &str) {
    if sid.is_empty() || state(s).doc.sections.is_empty() {
        return;
    }
    let source = match ty {
        "session.forked" => data["parentID"].as_str(),
        "session.created" if data["parentID"].is_null() => {
            let mut fresh = s.kernel.slots.untracked(&navigation::NEW_NAV).fresh.borrow_mut();
            if fresh.len() >= FRESH {
                fresh.remove(0);
            }
            fresh.push(sid.to_owned());
            return;
        }
        "session.inbox.enqueued" => {
            let mut fresh = s.kernel.slots.untracked(&navigation::NEW_NAV).fresh.borrow_mut();
            let Some(at) = fresh.iter().position(|id| id == sid) else { return };
            fresh.remove(at);
            data["item"]["payload"]["metadata"]["sessionOrigin"]["sessionID"].as_str()
        }
        _ => return,
    };
    if let Some(source) = source {
        let server = crate::servers::runtime::active(s).clone();
        inherit(s, &server, source, sid);
    }
}

/// Section `id`'s own id among the Recent sidebar's sections.
pub fn list_id(id: &str) -> String {
    format!("section:{id}")
}
