//! Personal patch: which of a person's sections are folded in the Recent sidebar, and the list
//! of sessions in none. Kept globally under `navigation.sectionFolds`, as the sections are.

use serde_json::json;

use crate::App;

const KEY: &str = "navigation.sectionFolds";
/// The list's own section, of the sessions in no section.
pub(crate) const REST: &str = "main";

/// The rows under a session stand unfolded while this id is among the folds, and its row of
/// subagents while that one is: both start folded.
const FAMILY: &str = "forks:";
const SUBAGENTS: &str = "subagents:";

pub(crate) fn family_id(key: &str) -> String {
    [FAMILY, key].concat()
}

pub(crate) fn subagents_id(key: &str) -> String {
    [SUBAGENTS, key].concat()
}

fn kept(id: &str) -> bool {
    id == REST || id.starts_with("section:") || id.starts_with(FAMILY) || id.starts_with(SUBAGENTS)
}

/// Marks the rows `id` names unfolded or folded; whether that changed anything.
pub(crate) fn set_open(s: &mut App, id: String, open: bool) -> bool {
    let c = &mut super::state_mut(s).collapsed;
    let changed = if open { c.insert(id.clone()) } else { c.remove(&id) };
    if changed {
        save(s, &id);
    }
    changed
}

pub fn restore(s: &mut App) {
    let Some(value) = crate::storage::json(crate::restore::GLOBAL, KEY) else { return };
    let folded: Vec<String> = value.as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|id| kept(id)).map(str::to_owned).collect();
    let c = &mut super::state_mut(s).collapsed;
    c.retain(|id| !kept(id));
    c.extend(folded);
}

/// `--sections FILE` gives a harness run its sections, as `sidebar.sections` saves them, with
/// `folded` the ids folded in the list, with `running` the sessions at work, and with
/// `familyOpen` and `subagentsOpen` the sessions whose rows or subagents stand unfolded. Such a run
/// keeps no store to restore them from, and a scene clears the fixture's running sessions.
pub(crate) fn harness(s: &mut App) -> bool {
    if super::state(s).sections_arg {
        return false;
    }
    super::state_mut(s).sections_arg = true;
    let Some(value) = crate::arg("--sections").and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok()) else {
        return false;
    };
    crate::tabs::sections::state_mut(s).doc = crate::tabs::sections::Doc::from_json(&value);
    let folded: Vec<String> = value["folded"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|id| kept(id)).map(str::to_owned).collect();
    super::state_mut(s).collapsed.extend(folded);
    for id in value["running"].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
        s.running.insert(id.to_owned());
    }
    let server = crate::servers::runtime::active(s).clone();
    for (name, fold) in [("familyOpen", family_id as fn(&str) -> String), ("subagentsOpen", subagents_id as fn(&str) -> String)] {
        for id in value[name].as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
            let fold = fold(&super::nav_key(&server, id));
            super::state_mut(s).collapsed.insert(fold);
        }
    }
    true
}

/// Saves the folds after section `id` changed; another section's fold is not kept.
pub(crate) fn save(s: &App, id: &str) {
    if kept(id) && s.persists() {
        let mut folded: Vec<&str> = super::state(s).collapsed.iter().map(String::as_str).filter(|id| kept(id)).collect();
        folded.sort_unstable();
        crate::storage::set_json(crate::restore::GLOBAL, KEY, &json!(folded));
    }
}
