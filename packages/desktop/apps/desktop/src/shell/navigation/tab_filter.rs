//! Personal patch: the two filters „Projekte“ and „Gruppen“, one of them on at a time. The
//! Sessions list shows only what the filter keeps, top tabs draw the rest faint. A project is the
//! folder OpenCode found a session in, a group is one a person made (`tabs::sections`).

use std::borrow::Cow;
use std::collections::HashMap;

use opencode_kit::{path, servers::ServerKey};
use opencode_ui::focus::FocusExt as _;
use opencode_ui::palette::Pal;
use rune::{Color, El, Icon, PopupAnchor, Tx, el, icon, row, text};
use rune_theme_opencode::icons as ic;

use super::model::{NavSession, ViewInput};
use super::view_model;
use crate::popup::{self, Item, Menu};
use crate::tabs::Tab;
use crate::tabs::sections::sessions as groups;
use crate::view::UI;
use crate::view::sidebar::section_head;
use crate::{App, TabStatus};

/// Element keys of the two buttons, which anchor their menus.
pub const PROJECTS_KEY: &str = "tab-filter-projects";
pub const GROUPS_KEY: &str = "tab-filter-groups";

const ALL: &str = "tabfilter:all";
const WAITING: &str = "tabfilter:waiting";
const PROJECT: &str = "tabfilter:project:";
const GROUP: &str = "tabfilter:group:";
/// A new group; a typed name follows.
const NEW: &str = "tabfilter:new:";
const NONE: &str = "tabfilter:none";

const WAITING_NAME: &str = "Wartet auf dich";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabFilter {
    /// Sessions that wait for an answer or a permission, failed or finished unread.
    Waiting,
    /// One project (`Detected::key`) and the name its button shows.
    Project { key: String, name: String },
    /// One group (its id).
    Group(String),
}

/// A project as the filter knows it. `key` is its folder on its server, so a folder the server
/// lists as two projects (a repo whose id changed) is one here.
pub(super) struct Detected<'a> {
    pub(super) key: String,
    name: Cow<'a, str>,
    directory: Cow<'a, str>,
    server: &'a ServerKey,
}

/// `root` is the folder of project `id`, `directory` the session's own.
fn detected<'a>(server: &'a ServerKey, id: Option<&str>, name: &'a str, root: Option<&'a str>, directory: &'a str) -> Option<Detected<'a>> {
    let directory = path::trim(directory.trim());
    if path::is_scratch(directory) || id.is_some_and(|id| id.starts_with("scratch-")) {
        return None;
    }
    // Length-prefix the server: URLs and Windows paths can themselves contain colons.
    let scope = server.as_str();
    let folder = |dir: &str| {
        let dir = if path::windows(dir) { dir.replace('\\', "/").to_ascii_lowercase() } else { dir.to_owned() };
        format!("{}:{scope}:dir:{dir}", scope.len())
    };
    let id = id.filter(|id| !id.is_empty() && *id != "global");
    let root = root.map(path::trim).filter(|root| id.is_some() && !root.is_empty());
    let (key, name, directory) = match (root, id) {
        (Some(root), _) => (folder(root), name, root),
        (None, Some(id)) => (format!("{}:{scope}:id:{id}", scope.len()), name, directory),
        (None, None) if directory.is_empty() => return None,
        (None, None) => (folder(directory), path::basename(directory), directory),
    };
    let name = if name.is_empty() { path::basename(directory) } else { name };
    Some(Detected { key, name: Cow::Borrowed(name), directory: Cow::Borrowed(directory), server })
}

pub(super) fn session_project<'a>(input: &'a ViewInput, session: &'a NavSession) -> Option<Detected<'a>> {
    let id = session.project_id.as_deref();
    let root = id.and_then(|id| input.projects.iter().find(|p| p.server == session.server && *p.id == *id)).map(|p| &*p.directory);
    detected(&session.server, id, &session.project_name, root, &session.directory)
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
        return detected(&t.server, Some(&p.id), &p.name, Some(&p.directory), dir);
    }
    if !local && let Some(p) = s.checkout.parked_project_for_dir(&t.server, None, dir) {
        let found = detected(&t.server, Some(&p.id), &p.name, Some(&p.directory), dir)?;
        let (name, directory) = (found.name.into_owned(), found.directory.into_owned());
        return Some(Detected { key: found.key, name: Cow::Owned(name), directory: Cow::Owned(directory), server: &t.server });
    }
    detected(&t.server, info.map(|i| i.project.as_str()), path::basename(dir), None, dir)
}

fn sections(s: &App) -> &crate::tabs::sections::Doc {
    &crate::tabs::sections::state(s).doc
}

/// The filter that is on. A removed group's filter is off.
pub fn active(s: &App) -> Option<&TabFilter> {
    super::state(s).tab_filter.as_ref().filter(|filter| match filter {
        TabFilter::Group(id) => sections(s).get(id).is_some(),
        TabFilter::Waiting | TabFilter::Project { .. } => true,
    })
}

/// The group whose sessions alone show, if a group's filter is on.
pub(crate) fn active_group(s: &App) -> Option<&str> {
    match active(s) {
        Some(TabFilter::Group(id)) => Some(id),
        _ => None,
    }
}

/// The folder of the project whose filter is on, when it is on the server the window works against.
pub(crate) fn project_directory(s: &App) -> Option<String> {
    let Some(TabFilter::Project { key, .. }) = active(s) else { return None };
    let row = project_rows(s).into_iter().find(|row| row.key == *key)?;
    (row.server == *crate::servers::runtime::active(s) && !row.directory.is_empty()).then_some(row.directory)
}

/// Lifts the filter.
pub(crate) fn clear(s: &mut App) {
    if super::state(s).tab_filter.is_some() {
        super::state_mut(s).tab_filter = None;
    }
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

/// What the projects' and the groups' button show in place of their own name: the filter that is
/// on, by its name.
pub type Faces = (Option<String>, Option<String>);

pub fn faces(s: &App) -> Faces {
    match active(s) {
        None => (None, None),
        Some(TabFilter::Project { name, .. }) => (Some(name.clone()), None),
        Some(TabFilter::Waiting) => (None, Some(WAITING_NAME.to_owned())),
        Some(TabFilter::Group(id)) => (None, sections(s).get(id).map(|group| group.name.clone())),
    }
}

/// A digest of [`faces`], for what caches the buttons.
pub fn faces_stamp(faces: &Faces) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    faces.hash(&mut h);
    h.finish()
}

/// The two filters as rows among the sidebar's actions, in both its sorts.
pub(crate) fn rows(p: &Pal, faces: &Faces) -> [El; 2] {
    [
        filter_row(p, PROJECTS_KEY, &ic::FOLDER, "Projekte", faces.0.as_deref()).on_press(open_projects),
        filter_row(p, GROUPS_KEY, &crate::view::sidebar::TAB_GROUPS, "Gruppen", faces.1.as_deref()).on_press(open_groups),
    ]
}

/// One of them: its own name, or pressed the filter's with an ✕ that lifts it.
fn filter_row(p: &Pal, key: &'static str, glyph: &'static Icon, label: &str, on: Option<&str>) -> El {
    let (ink, shown) = (if on.is_some() { p.text } else { p.faint }, on.unwrap_or(label));
    let name = match on {
        Some(on) => format!("{label}: {on}"),
        None => label.to_owned(),
    };
    let clear = on.map(|_| {
        row()
            .key("clear")
            .role("button")
            .label_static("Filter aufheben")
            .help("Filter aufheben")
            .size(20.0, 20.0)
            .center()
            .radius(4.0)
            .focus_inset(p)
            .hover(p.hover)
            .press(p.pressed)
            .on_press(|s: &mut App, tx: &mut Tx| {
                tx.instant();
                clear(s);
            })
            .child(icon(&ic::XMARK_SMALL, 14.0).color(p.icon_muted))
    });
    row()
        .key(key)
        .role("button")
        .label(name)
        .h(28.0)
        .w_full()
        .pl(8.0)
        .pr(if on.is_some() { 4.0 } else { 8.0 })
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .focus_inset(p)
        .hover_group_focus()
        .fill(if on.is_some() { p.pressed } else { Color::TRANSPARENT })
        .hover(if on.is_some() { Color::TRANSPARENT } else { p.hover })
        .press(if on.is_some() { Color::TRANSPARENT } else { p.pressed })
        .child(icon(glyph, 16.0).color(ink).group_color(p.text))
        .child(section_head::fade(text(shown.to_owned()).font(UI).color(ink).group_color(p.text), UI))
        .child(el().grow(1.0))
        .children(clear)
}

/// A digest of what the filter reads beyond a tab's own face and status, for the tab strip's
/// cached data (`view::tab_strip::cache`).
pub fn stamp(s: &App) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = rustc_hash::FxHasher::default();
    match active(s) {
        None => 0u8.hash(&mut h),
        Some(TabFilter::Waiting) => 1u8.hash(&mut h),
        Some(TabFilter::Project { key, .. }) => (2u8, key).hash(&mut h),
        Some(TabFilter::Group(id)) => {
            (3u8, id).hash(&mut h);
            if let Some(sec) = sections(s).get(id) {
                sec.members.hash(&mut h);
            }
        }
    }
    h.finish()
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
        TabFilter::Project { key, .. } => tab_project(s, t).is_some_and(|p| p.key == *key),
        TabFilter::Group(id) => group_of(s, t).is_some_and(|g| g == id.as_str()),
    }
}

fn waiting(s: &App, t: &Tab) -> bool {
    // A waiting request, an unanswered finished run or a failed one: something to do.
    !t.is_draft() && matches!(s.tab_status_of(t), Some(TabStatus::Attention | TabStatus::Unread | TabStatus::Failed))
}

fn group_of<'a>(s: &'a App, t: &Tab) -> Option<&'a str> {
    sections(s).section_of(t.uid_str()).map(|sec| sec.id.as_str())
}

/// Whether the filters work on the Sessions list, not on tabs.
fn in_list(s: &App) -> bool {
    s.nav_surface() == crate::tabs::actions::NavSurface::Sessions
}

fn all_name(s: &App) -> &'static str {
    if in_list(s) { "Alle Sitzungen" } else { "Alle Tabs" }
}

struct ProjectRow {
    key: String,
    name: String,
    directory: String,
    server: ServerKey,
    count: usize,
}

/// The projects with main sessions in the list, or with tabs, by name.
fn project_rows(s: &App) -> Vec<ProjectRow> {
    let mut by_key: HashMap<String, ProjectRow> = HashMap::new();
    let mut add = |project: Option<Detected<'_>>| {
        let Some(p) = project else { return };
        by_key
            .entry(p.key.clone())
            .or_insert_with(|| ProjectRow { key: p.key, name: p.name.into_owned(), directory: p.directory.into_owned(), server: p.server.clone(), count: 0 })
            .count += 1;
    };
    if in_list(s) {
        let input = super::cached_or_collect_input(s);
        for main in view_model::main_sessions(&input) {
            add(session_project(&input, main.session));
        }
    } else {
        for t in s.tabs.iter().filter(|t| s.tab_in_strip(t)) {
            add(tab_project(s, t));
        }
    }
    let mut rows: Vec<ProjectRow> = by_key.into_values().collect();
    rows.sort_unstable_by(|a, b| rune::text::compare_names(&a.name, &b.name).then_with(|| a.name.cmp(&b.name)).then_with(|| a.key.cmp(&b.key)));
    rows
}

fn projects_menu(s: &App, query: &str) -> Menu {
    let now = active(s);
    let needle = query.trim().to_lowercase();
    let mut menu = Menu::new("Projekte").width(360.0);
    if needle.is_empty() {
        menu = menu.item(Item::new(ALL, all_name(s)).checked(now.is_none())).separator();
    }
    let rows = project_rows(s);
    let mut found = false;
    for (i, row) in rows.iter().enumerate() {
        let twin = |j: usize| rows.get(j).is_some_and(|other| other.name == row.name);
        let label = if (i > 0 && twin(i - 1)) || twin(i + 1) {
            format!("{} · {} · {}", row.name, crate::servers::runtime::label(&row.server), path::parent(&row.directory))
        } else {
            row.name.clone()
        };
        if !needle.is_empty() && !label.to_lowercase().contains(&needle) && !row.directory.to_lowercase().contains(&needle) {
            continue;
        }
        found = true;
        let on = matches!(now, Some(TabFilter::Project { key, .. }) if *key == row.key);
        menu = menu.item(Item::new(format!("{PROJECT}{}", row.key), label).note(row.count.to_string()).checked(on));
    }
    if found { menu } else { menu.item(Item::new(NONE, "Kein Projekt gefunden").enabled(false)) }
}

/// How many main sessions of the list, or tabs, wait for the person, and how many each group has.
fn group_counts(s: &App) -> (usize, HashMap<&str, usize>) {
    let doc = sections(s);
    let (mut pending, mut counts) = (0, HashMap::new());
    let mut add = |uid: &str, waits: bool| {
        pending += usize::from(waits);
        if let Some(group) = doc.section_of(uid) {
            *counts.entry(group.id.as_str()).or_default() += 1;
        }
    };
    if in_list(s) {
        let input = super::cached_or_collect_input(s);
        for main in view_model::main_sessions(&input) {
            add(&main.session.uid, main.waits);
        }
    } else {
        for t in s.tabs.iter().filter(|t| s.tab_in_strip(t)) {
            add(t.uid_str(), waiting(s, t));
        }
    }
    (pending, counts)
}

fn groups_menu(s: &App, query: &str) -> Menu {
    let now = active(s);
    let (typed, needle) = (query.trim(), query.trim().to_lowercase());
    let (pending, counts) = group_counts(s);
    let mut menu = Menu::new("Gruppen").width(300.0);
    if needle.is_empty() {
        menu = menu
            .item(Item::new(ALL, all_name(s)).checked(now.is_none()))
            .item(Item::new(WAITING, WAITING_NAME).note(pending.to_string()).checked(now == Some(&TabFilter::Waiting)))
            .separator();
    }
    let (mut found, mut taken) = (false, false);
    for group in &sections(s).sections {
        let name = group.name.to_lowercase();
        taken |= name == needle;
        if !name.contains(&needle) {
            continue;
        }
        found = true;
        let on = matches!(now, Some(TabFilter::Group(id)) if *id == group.id);
        let count = counts.get(group.id.as_str()).copied().unwrap_or_default();
        menu = menu.item(Item::new(format!("{GROUP}{}", group.id), group.name.clone()).note(count.to_string()).checked(on));
    }
    if taken {
        return menu;
    }
    if found {
        menu = menu.separator();
    }
    menu.item(new_item(typed))
}

fn new_item(typed: &str) -> Item {
    let title = if typed.is_empty() { "Neue Gruppe".to_owned() } else { format!("„{typed}“ anlegen") };
    Item::new(format!("{NEW}{typed}"), title).icon(&ic::PLUS)
}

/// Applies an item picked from either menu.
fn picked(s: &mut App, id: &str, tx: &mut Tx) {
    let filter = if id == ALL {
        None
    } else if id == WAITING {
        Some(TabFilter::Waiting)
    } else if let Some(key) = id.strip_prefix(PROJECT) {
        let Some(name) = project_rows(s).into_iter().find(|row| row.key == key).map(|row| row.name) else { return };
        Some(TabFilter::Project { key: key.to_owned(), name })
    } else if let Some(group) = id.strip_prefix(GROUP) {
        Some(TabFilter::Group(group.to_owned()))
    } else if let Some(name) = id.strip_prefix(NEW) {
        if name.is_empty() {
            groups::create(s, &[], tx);
        } else {
            groups::create_named(s, name, &[], tx);
        }
        return;
    } else {
        return;
    };
    super::state_mut(s).tab_filter = filter;
}

pub fn open_projects(s: &mut App, tx: &mut Tx) {
    open(s, PROJECTS_KEY, "Projekt suchen", projects_menu, tx);
}

pub fn open_groups(s: &mut App, tx: &mut Tx) {
    open(s, GROUPS_KEY, "Gruppe suchen oder anlegen", groups_menu, tx);
}

fn open(s: &mut App, key: &str, placeholder: &str, rows: fn(&App, &str) -> Menu, tx: &mut Tx) {
    tx.instant();
    popup::open_searchable(s, placeholder, rows, PopupAnchor::Key(key.to_owned()), tx, |s: &mut App, id, tx| {
        let Some(id) = id else { return };
        tx.instant();
        picked(s, id, tx);
    });
}

/// Asks for a new group's name under the groups' button, where no header can take it, and makes
/// the group of `uids`.
pub(crate) fn name_group(s: &mut App, uids: Vec<String>, tx: &mut Tx) {
    let rows = |_: &App, query: &str| {
        let typed = query.trim();
        let item = if typed.is_empty() { Item::new(NONE, "Anlegen").enabled(false) } else { new_item(typed) };
        Menu::new("Neue Gruppe").width(300.0).item(item)
    };
    tx.instant();
    popup::open_searchable(s, "Name der neuen Gruppe", rows, PopupAnchor::Key(GROUPS_KEY.to_owned()), tx, move |s: &mut App, id, tx| {
        tx.instant();
        if let Some(name) = id.and_then(|id| id.strip_prefix(NEW)).filter(|name| !name.is_empty()) {
            groups::create_named(s, name, &uids, tx);
        }
    });
}
