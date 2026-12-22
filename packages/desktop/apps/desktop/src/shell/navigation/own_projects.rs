//! Personal patch: own projects, a named set of sessions chosen by hand and independent of
//! their folders. Kept globally under `navigation.ownProjects`, beside the manual groups.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::popup::{Item, Menu};
use crate::session_menu::Line;
use crate::tabs::Tab;
use crate::App;

const KEY: &str = "navigation.ownProjects";
const IN: &str = "ownproj:in:";
const OUT: &str = "ownproj:out";
/// The submenu's own id in the menu that holds it.
pub const SUB: &str = "ownproj:sub";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Doc {
    /// The projects' names, in the order they were made.
    pub names: Vec<String>,
    /// A session's project, by its `navigation::nav_key`.
    pub membership: HashMap<String, String>,
}

impl Doc {
    fn to_json(&self) -> Value {
        json!({ "names": self.names, "membership": self.membership })
    }

    fn from_json(v: &Value) -> Self {
        let names = v["names"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect();
        let membership = v["membership"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, val)| Some((k.clone(), val.as_str()?.to_owned())))
            .collect();
        Self { names, membership }
    }

    /// The project of the session with `key`.
    pub fn of(&self, key: &str) -> Option<&str> {
        self.membership.get(key).map(String::as_str)
    }

    /// An order-free digest of who is in which project.
    pub fn stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        self.membership.iter().fold(self.names.len() as u64, |acc, entry| {
            let mut h = rustc_hash::FxHasher::default();
            entry.hash(&mut h);
            acc ^ h.finish()
        })
    }

    /// A project's place among the projects, for sorting; sessions without one come last.
    pub fn rank(&self, key: &str) -> usize {
        self.of(key).and_then(|name| self.names.iter().position(|n| n == name)).unwrap_or(usize::MAX)
    }

    /// Puts the session into project `name`, or takes it out of its project. A project
    /// without sessions goes.
    fn assign(&mut self, key: &str, name: Option<&str>) -> bool {
        let name = name.map(str::trim).filter(|n| !n.is_empty());
        if self.of(key) == name {
            return false;
        }
        match name {
            Some(name) => {
                if !self.names.iter().any(|n| n == name) {
                    self.names.push(name.to_owned());
                }
                self.membership.insert(key.to_owned(), name.to_owned());
            }
            None => {
                self.membership.remove(key);
            }
        }
        let membership = &self.membership;
        self.names.retain(|n| membership.values().any(|m| m == n));
        true
    }
}

pub fn restore(s: &mut App) {
    let doc = crate::storage::json(crate::restore::GLOBAL, KEY).map(|v| Doc::from_json(&v)).unwrap_or_default();
    super::state_mut(s).own_projects = doc;
}

/// Changes the session's project and saves the projects.
pub fn assign(s: &mut App, key: &str, name: Option<&str>) {
    if !super::state_mut(s).own_projects.assign(key, name) {
        return;
    }
    if s.persists() {
        let val = super::state(s).own_projects.to_json();
        crate::storage::set_json(crate::restore::GLOBAL, KEY, &val);
    }
}

/// The project of tab `t`'s session.
pub fn of_tab<'a>(s: &'a App, t: &Tab) -> Option<&'a str> {
    if t.is_draft() {
        return None;
    }
    super::state(s).own_projects.of(&super::nav_key(&t.server, &t.id))
}

/// The "Projekt" submenu of a tab's or a session row's menu.
pub fn menu_lines(s: &App, key: &str) -> Vec<Line> {
    vec![Line::Sub { id: SUB.into(), title: "Eigenes Projekt".into(), enabled: true, menu: submenu(s, key) }]
}

/// The "Projekt" submenu itself, for the session with `key`.
pub fn submenu(s: &App, key: &str) -> Menu {
    let doc = &super::state(s).own_projects;
    let current = doc.of(key);
    let mut sub = Menu::new("Eigenes Projekt").min_width(164.0);
    if doc.names.is_empty() {
        sub = sub.item(Item::new("ownproj:none", "Anlegen über „Projekte“").enabled(false));
    }
    for name in &doc.names {
        sub = sub.item(Item::new(format!("{IN}{name}"), name.clone()).checked(current == Some(name.as_str())));
    }
    if current.is_some() {
        sub = sub.separator().item(Item::new(OUT, "Aus Projekt entfernen"));
    }
    sub
}

/// Runs an item picked from [`menu_lines`]; false when the item is not one of them.
pub fn run_menu(s: &mut App, key: &str, menu_id: &str) -> bool {
    if menu_id == OUT {
        assign(s, key, None);
        return true;
    }
    let Some(name) = menu_id.strip_prefix(IN) else { return false };
    let already = super::state(s).own_projects.of(key) == Some(name);
    assign(s, key, if already { None } else { Some(name) });
    true
}
