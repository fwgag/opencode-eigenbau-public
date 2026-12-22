//! Sections from the Recent sidebar, which lists every session, open as a tab or not: a session
//! goes into a section, a new one or out of its own by its uid (`tabs::session_uid`, its tab's).
//! A section folds there under the list's own collapse state (`section:<id>`).

use opencode_i18n::t;
use rune::Tx;

use super::{Section, naming, naming_step, state, update};
use crate::App;

/// Session `uid` to the end of section `id`.
pub fn add(s: &mut App, uid: &str, id: &str) {
    let doc = &state(s).doc;
    if doc.get(id).is_none() || doc.section_of(uid).is_some_and(|x| x.id == id) {
        return;
    }
    let uid = uid.to_owned();
    update(s, |d| {
        d.pull(std::slice::from_ref(&uid));
        if let Some(sec) = d.get_mut(id) {
            sec.members.push(uid);
        }
    });
}

/// A new section of session `uid`, after the others, its name field open in its header.
pub fn create(s: &mut App, uid: &str, tx: &mut Tx) {
    let id = crate::windows::store::new_id();
    let name = state(s).doc.unique_name(t!("rune.sections.new"), &id);
    let section = Section { id: id.clone(), name: name.clone(), collapsed: false, members: vec![uid.to_owned()] };
    update(s, |d| {
        d.pull(&section.members);
        d.sections.push(section);
    });
    naming_step(s, naming::Event::Start { section: &id, text: "", before: &name, created: true }, tx);
    tx.scroll_into_view_in(crate::shell::navigation::list::SCROLL_KEY, format!("nav-vhdr-{}", list_id(&id)));
}

/// Session `uid` out of its section.
pub fn remove(s: &mut App, uid: &str) {
    if state(s).doc.section_of(uid).is_some() {
        let gone = [uid.to_owned()];
        update(s, |d| d.pull(&gone));
    }
}

/// Folds or unfolds section `id` in the Recent sidebar.
pub fn fold(s: &mut App, id: &str) {
    let key = list_id(id);
    let c = &mut crate::shell::navigation::state_mut(s).collapsed;
    if !c.remove(&key) {
        c.insert(key.clone());
    }
    crate::shell::navigation::folds::save(s, &key);
}

/// Personal patch: a new session's draft that joins section `id` once it starts.
pub fn new_in(s: &mut App, id: &str, tx: &mut Tx) {
    s.new_session(tx);
    let crate::Route::Draft(draft) = (*s.route).clone() else { return };
    let drafts = &mut crate::shell::navigation::state_mut(s).section_drafts;
    drafts.retain(|(d, _)| *d != draft);
    drafts.push((draft, id.to_owned()));
    if drafts.len() > 32 {
        drafts.remove(0);
    }
}

/// Draft `draft` became the session of tab `uid`: it joins the section its + started it from.
pub fn started(s: &mut App, draft: &str, uid: &str) {
    let drafts = &mut crate::shell::navigation::state_mut(s).section_drafts;
    let Some(at) = drafts.iter().position(|(d, _)| d == draft) else { return };
    let (_, id) = drafts.remove(at);
    add(s, uid, &id);
}

/// Section `id`'s own id among the Recent sidebar's sections.
pub fn list_id(id: &str) -> String {
    format!("section:{id}")
}
