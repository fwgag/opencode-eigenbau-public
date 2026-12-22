//! Window-local filters. Project selections narrow the Sessions list and dim other tabs.
//! Manual membership is independent of the project resolved by OpenCode.

use std::borrow::Cow;
use std::collections::HashMap;

use opencode_kit::{path, servers::ServerKey};
use rune::{PopupAnchor, Tx};

use super::{own_projects, view_model};
use super::model::NavSession;
use crate::popup::{self, Item, Menu};
use crate::tabs::Tab;
use crate::{App, TabStatus};

/// Element keys of the two titlebar buttons, which anchor their menus.
pub const PROJECTS_KEY: &str = "tab-filter-projects";
pub const GROUPS_KEY: &str = "tab-filter-groups";

const ALL: &str = "tabfilter:all";
const WAITING: &str = "tabfilter:waiting";
const PROJECT: &str = "tabfilter:project:";
const OWN: &str = "tabfilter:own:";
const GROUP: &str = "tabfilter:group:";
const NEW: &str = "tabfilter:new:";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabFilter {
    /// Tabs whose session waits for an answer or a permission.
    Waiting,
    Project(ProjectFilter),
    /// Tabs of one manual group (its id).
    Group(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProjectFilter {
    Detected(String),
    Own(String),
}

pub(super) fn project_filter(s: &App) -> Option<&ProjectFilter> {
    match active(s) {
        Some(TabFilter::Project(filter)) => Some(filter),
        _ => None,
    }
}

impl ProjectFilter {
    pub(super) fn matches_detected(&self, key: Option<&str>) -> bool {
        matches!(self, Self::Detected(id) if Some(id.as_str()) == key)
    }

    pub(super) fn matches_session(&self, session: &NavSession, own: &own_projects::Doc) -> bool {
        match self {
            Self::Detected(id) => session_project(session).is_some_and(|p| p.key == *id),
            Self::Own(name) => own.of(&session.key) == Some(name.as_str()),
        }
    }
}

pub(super) struct Detected<'a> {
    pub(super) key: String,
    name: Cow<'a, str>,
    directory: &'a str,
    server: &'a ServerKey,
}

fn detected<'a>(server: &'a ServerKey, id: Option<&str>, name: &'a str, directory: &'a str) -> Option<Detected<'a>> {
    let directory = path::trim(directory.trim());
    if path::is_scratch(directory) || id.is_some_and(|id| id.starts_with("scratch-")) {
        return None;
    }
    // Length-prefix the server: URLs and Windows paths can themselves contain colons.
    let scope = server.as_str();
    let (key, name) = match id {
        Some(id) if !id.is_empty() && id != "global" => (format!("{}:{scope}:id:{id}", scope.len()), name),
        _ if directory.is_empty() => return None,
        _ => {
            let mut key = format!("{}:{scope}:dir:", scope.len());
            if path::windows(directory) {
                key.push_str(&directory.replace('\\', "/").to_ascii_lowercase());
            } else {
                key.push_str(directory);
            }
            (key, path::basename(directory))
        }
    };
    let name = if name.is_empty() { path::basename(directory) } else { name };
    Some(Detected { key, name: Cow::Borrowed(name), directory, server })
}

fn session_project(session: &NavSession) -> Option<Detected<'_>> {
    detected(&session.server, session.project_id.as_deref(), &session.project_name, &session.directory)
}

pub(super) fn tab_project<'a>(s: &'a App, t: &'a Tab) -> Option<Detected<'a>> {
    let local = t.server == *s.checkout.active_untracked();
    let info = (local && !t.is_draft()).then(|| s.session_untracked(&t.id)).flatten();
    if info.is_some_and(|i| i.is_projectless()) {
        return None;
    }
    let dir = info.map_or(t.directory.as_str(), |i| i.directory.as_str());
    let project = if local {
        info.and_then(|i| s.project_for_session(i)).or_else(|| s.project_at(dir))
    } else {
        s.checkout.project(&t.server, &t.id)
    };
    if let Some(p) = project {
        return detected(&t.server, Some(&p.id), &p.name, dir);
    }
    if !local && let Some(p) = s.checkout.parked_project_for_dir(&t.server, None, dir) {
        let mut result = detected(&t.server, Some(&p.id), path::basename(dir), dir)?;
        if p.id != "global" && !p.name.is_empty() {
            result.name = Cow::Owned(p.name);
        }
        return Some(result);
    }
    detected(&t.server, info.map(|i| i.project.as_str()), path::basename(dir), dir)
}

pub fn active(s: &App) -> Option<&TabFilter> {
    super::state(s).tab_filter.as_ref()
}

/// Whether the strips draw `t` faint: a filter is on, `t` is outside it and is not the open tab.
pub fn dims(s: &App, t: &Tab) -> bool {
    if s.current_tab_str() == Some(t.uid_str()) {
        return false;
    }
    outside(s, t)
}

/// Whether a filter is on and `t` is outside it, the open tab included.
pub fn outside(s: &App, t: &Tab) -> bool {
    active(s).is_some_and(|filter| !matches(s, filter, t))
}

/// Whether the projects' and the groups' titlebar buttons show as pressed.
pub fn buttons_on(s: &App) -> (bool, bool) {
    match active(s) {
        None => (false, false),
        Some(TabFilter::Waiting) => (true, true),
        Some(TabFilter::Project(_)) => (true, false),
        Some(TabFilter::Group(_)) => (false, true),
    }
}

/// A digest of what the filter reads beyond a tab's own face and status, for the tab strip's
/// cached data (`view::tab_strip::cache`).
pub fn stamp(s: &App) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    match active(s) {
        None => 0u8.hash(&mut h),
        Some(TabFilter::Waiting) => 1u8.hash(&mut h),
        Some(TabFilter::Project(key)) => (2u8, key, super::state(s).own_projects.stamp()).hash(&mut h),
        Some(TabFilter::Group(id)) => {
            (3u8, id).hash(&mut h);
            if let Some(sec) = sections(s).get(id) {
                sec.members.hash(&mut h);
            }
        }
    }
    h.finish()
}

fn sections(s: &App) -> &crate::tabs::sections::Doc {
    &crate::tabs::sections::state(s).doc
}

/// Personal patch: how strongly a tab at rest, and one that works, is drawn. One that waits
/// for the person or is open is drawn in full.
pub const REST: f32 = 0.62;
pub const BUSY: f32 = 0.8;

/// The strength of a tab's `dim_level`.
pub fn dim_opacity(level: u8) -> Option<f32> {
    match level {
        3 => Some(BUSY),
        2 => Some(0.4),
        1 => Some(REST),
        _ => None,
    }
}

/// How faint the strips draw `t`: 2 outside the active filter, with no filter on 3 while it
/// works and 1 with nothing for the person to do in it (not waiting, unread or failed), else 0.
/// The open tab is never faint.
pub fn dim_level(s: &App, t: &Tab) -> u8 {
    if dims(s, t) {
        return 2;
    }
    if active(s).is_some() || s.current_tab_str() == Some(t.uid_str()) {
        return 0;
    }
    if waiting(s, t) {
        0
    } else if !t.is_draft() && s.tab_status_of(t) == Some(TabStatus::Busy) {
        3
    } else {
        1
    }
}

fn matches(s: &App, filter: &TabFilter, t: &Tab) -> bool {
    match filter {
        TabFilter::Waiting => waiting(s, t),
        TabFilter::Project(ProjectFilter::Own(name)) => own_projects::of_tab(s, t) == Some(name.as_str()),
        TabFilter::Project(ProjectFilter::Detected(id)) => tab_project(s, t).is_some_and(|p| p.key == *id),
        TabFilter::Group(id) => group_of(s, t).is_some_and(|g| g == id.as_str()),
    }
}

fn waiting(s: &App, t: &Tab) -> bool {
    // A waiting request, an unanswered finished run or a failed one: something to do.
    !t.is_draft() && matches!(s.tab_status_of(t), Some(TabStatus::Attention | TabStatus::Unread | TabStatus::Failed))
}

fn group_of<'a>(s: &'a App, t: &Tab) -> Option<&'a str> {
    if t.is_draft() {
        return None;
    }
    sections(s).section_of(t.uid_str()).map(|sec| sec.id.as_str())
}

fn count(n: usize) -> String {
    n.to_string()
}

fn head(s: &App, label: &str, all: &str) -> Menu {
    let now = active(s);
    let pending = s.tabs.iter().filter(|t| s.tab_in_strip(t) && waiting(s, t)).count();
    Menu::new(label.to_owned())
        .width(300.0)
        .item(Item::new(ALL, all.to_owned()).checked(now.is_none()))
        .item(Item::new(WAITING, "Wartet auf dich").note(count(pending)).checked(now == Some(&TabFilter::Waiting)))
        .separator()
}

#[derive(Default)]
struct Projects {
    detected: HashMap<String, (String, String, ServerKey, usize)>,
    own: HashMap<String, usize>,
}

impl Projects {
    fn add(&mut self, project: Option<Detected<'_>>, own: Option<&str>) {
        if let Some(p) = project {
            self.detected.entry(p.key).or_insert_with(|| (p.name.into_owned(), p.directory.to_owned(), p.server.clone(), 0)).3 += 1;
        }
        if let Some(name) = own {
            *self.own.entry(name.to_owned()).or_default() += 1;
        }
    }
}

fn projects_menu(s: &App, query: &str) -> Menu {
    let now = project_filter(s);
    let typed = query.trim();
    let needle = typed.to_lowercase();
    let doc = &super::state(s).own_projects;
    let mut projects = Projects::default();
    let sessions = s.nav_surface() == crate::tabs::actions::NavSurface::Sessions;
    if sessions {
        let input = super::cached_or_collect_input(s);
        for session in view_model::project_sessions(&input, &s.settings.new_navigation) {
            projects.add(session_project(session), doc.of(&session.key));
        }
        for draft in input.drafts.iter() {
            if let Some(tab) = s.tab(&draft.uid) {
                projects.add(tab_project(s, tab), None);
            }
        }
    } else {
        for t in s.tabs.iter().filter(|t| s.tab_in_strip(t)) {
            projects.add(tab_project(s, t), own_projects::of_tab(s, t));
        }
    }
    let mut menu = head(s, "Projekte", if sessions { "Alle Sitzungen" } else { "Alle Tabs" }).width(360.0);
    let mut rows: Vec<_> = projects.detected.into_iter().collect();
    rows.sort_unstable_by(|a, b| rune::text::compare_names(&a.1.0, &b.1.0).then_with(|| a.1.0.cmp(&b.1.0)).then_with(|| a.0.cmp(&b.0)));
    let mut first = true;
    for (i, (key, (name, dir, server, n))) in rows.iter().enumerate() {
        let duplicate = |j: usize| rows.get(j).is_some_and(|other| other.1.0 == *name);
        let label = if (i > 0 && duplicate(i - 1)) || duplicate(i + 1) {
            format!("{name} · {} · {}", crate::servers::runtime::label(server), path::parent(dir))
        } else {
            name.clone()
        };
        if !needle.is_empty() && !label.to_lowercase().contains(&needle) && !dir.to_lowercase().contains(&needle) {
            continue;
        }
        if first {
            menu = menu.group("OpenCode");
            first = false;
        }
        let on = matches!(now, Some(ProjectFilter::Detected(id)) if id == key);
        menu = menu.item(Item::new(format!("{PROJECT}{key}"), label).note(count(*n)).checked(on));
    }
    let mut own = Vec::new();
    let mut exact = false;
    for name in &doc.names {
        let lower = name.to_lowercase();
        exact |= lower == needle;
        if !needle.is_empty() && !lower.contains(&needle) {
            continue;
        }
        let n = projects.own.get(name).copied().unwrap_or_default();
        let on = matches!(now, Some(ProjectFilter::Own(k)) if k == name);
        own.push(Item::new(format!("{OWN}{name}"), name.clone()).note(count(n)).checked(on));
    }
    if typed.is_empty() {
        if doc.names.is_empty() {
            own.push(Item::new("tabfilter:none", "Namen für ein eigenes Projekt eingeben").enabled(false));
        }
    } else if !exact {
        let can_assign = s.current_tab_str().and_then(|uid| s.tab(uid)).is_some_and(|t| !t.is_draft());
        own.push(Item::new(format!("{NEW}{typed}"), format!("„{typed}“ mit offenem Tab anlegen")).enabled(can_assign).icon(&rune_theme_opencode::icons::PLUS));
    }
    if !own.is_empty() {
        menu = menu.group("Eigene Projekte").items(own);
    }
    menu
}

fn groups_menu(s: &App) -> Menu {
    let now = active(s);
    let mut menu = head(s, "Gruppen", "Alle Tabs");
    let doc = sections(s);
    if doc.sections.is_empty() {
        return menu.item(Item::new("tabfilter:none", "Keine Gruppen").enabled(false));
    }
    for g in &doc.sections {
        let n = s.tabs.iter().filter(|t| s.tab_in_strip(t) && group_of(s, t) == Some(g.id.as_str())).count();
        let on = matches!(now, Some(TabFilter::Group(id)) if *id == g.id);
        menu = menu.item(Item::new(format!("{GROUP}{}", g.id), g.name.clone()).note(count(n)).checked(on));
    }
    menu
}

/// Applies an item picked from either menu.
fn picked(s: &mut App, id: &str) {
    let filter = if id == ALL {
        None
    } else if id == WAITING {
        Some(TabFilter::Waiting)
    } else if let Some(key) = id.strip_prefix(PROJECT) {
        Some(TabFilter::Project(ProjectFilter::Detected(key.to_owned())))
    } else if let Some(name) = id.strip_prefix(OWN) {
        Some(TabFilter::Project(ProjectFilter::Own(name.to_owned())))
    } else if let Some(gid) = id.strip_prefix(GROUP) {
        Some(TabFilter::Group(gid.to_owned()))
    } else if let Some(name) = id.strip_prefix(NEW) {
        let key = s.current_tab_str().and_then(|uid| s.tab(uid)).filter(|t| !t.is_draft()).map(|t| super::nav_key(&t.server, &t.id));
        let Some(key) = key else { return };
        own_projects::assign(s, &key, Some(name));
        Some(TabFilter::Project(ProjectFilter::Own(name.trim().to_owned())))
    } else {
        return;
    };
    super::state_mut(s).tab_filter = filter;
}

pub fn open_projects(s: &mut App, tx: &mut Tx) {
    tx.instant();
    popup::open_searchable(s, "Projekt suchen oder anlegen", projects_menu, PopupAnchor::Key(PROJECTS_KEY.to_owned()), tx, |s: &mut App, id, tx| {
        let Some(id) = id else { return };
        tx.instant();
        picked(s, id);
    });
}

pub fn open_groups(s: &mut App, tx: &mut Tx) {
    let menu = groups_menu(s);
    tx.instant();
    popup::open(s, menu, PopupAnchor::Key(GROUPS_KEY.to_owned()), tx, |s: &mut App, id, tx| {
        let Some(id) = id else { return };
        tx.instant();
        picked(s, id);
    });
}
