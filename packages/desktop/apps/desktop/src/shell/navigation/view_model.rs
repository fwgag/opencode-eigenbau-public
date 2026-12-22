//! Pure projection engine for New navigation's Sessions list
//! (`packages/app/src/shell/navigation/view.ts`, `opencode#67793`).

pub(crate) mod dates;
mod family;
mod sections;

use std::cmp::Ordering;
use std::rc::Rc;

use opencode_feature_settings::new_navigation::{GroupBy, NavigationSettings};
use rustc_hash::{FxHashMap, FxHashSet, FxHasher};

use opencode_kit::path;

use super::nav_key_in;
use super::tab_filter::{self, TabFilter};
pub use super::model::*;
pub use super::source::collect_input;

use dates::date_sectioner;
use family::{family_requests, resolve_ancestors};
use sections::finish;

/// Group by Project's group of sessions in no project.
pub(crate) const NO_PROJECT: &str = "project:none";

/// The Hidden section's id. It starts folded, so in `ViewInput::collapsed` it means opened.
pub(crate) const HIDDEN: &str = "hidden";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Zone { Pinned, Hidden, Active }

#[derive(Clone)]
struct SessionEntry {
    idx: usize,
    depth: usize,
    subagents: Option<SubagentView>,
    /// Personal patch: the state the row shows in place of its session's own.
    status: Option<Status>,
    more: Vec<SubagentMore>,
    rails: u32,
}

enum SpecEntries {
    Drafts(Vec<DraftRow>),
    Sessions(Vec<SessionEntry>),
}

impl SpecEntries {
    fn is_empty(&self) -> bool {
        match self { Self::Drafts(v) => v.is_empty(), Self::Sessions(v) => v.is_empty() }
    }
}

struct Spec {
    id: String,
    kind: SectionKind,
    heading: Option<SectionHeading>,
    entries: SpecEntries,
}

impl Spec {
    fn sessions(id: impl Into<String>, kind: SectionKind, heading: Option<SectionHeading>, entries: Vec<SessionEntry>) -> Self {
        Self { id: id.into(), kind, heading, entries: SpecEntries::Sessions(entries) }
    }
}

struct FlattenCtx<'a> {
    input: &'a ViewInput,
    children: &'a FxHashMap<usize, Vec<usize>>,
    must_show: &'a [bool],
    /// Personal patch: the open session and the sessions above it.
    open_path: &'a [bool],
    limit_preview: bool,
    cmp_recent: &'a dyn Fn(&usize, &usize) -> Ordering,
}

impl FlattenCtx<'_> {
    /// Personal patch: how urgent a state is: a request, a failure, work, then all else.
    fn rank(status: Status) -> u8 {
        match status {
            Status::Approval | Status::Question => 0,
            Status::Failed => 1,
            Status::Working => 2,
            _ => 3,
        }
    }

    /// Personal patch: the most urgent state among the sessions under `cur`, down every level,
    /// where one asks, failed or works.
    fn below(&self, cur: usize, level: usize) -> Option<Status> {
        if level > 16 {
            return None;
        }
        let kids = self.children.get(&cur)?;
        kids.iter()
            .flat_map(|&kid| [Some(self.input.sessions[kid].status), self.below(kid, level + 1)])
            .flatten()
            .filter(|&status| Self::rank(status) < 3)
            .min_by_key(|&status| Self::rank(status))
    }

    fn push_node(&self, cur: usize, depth: usize, out: &mut Vec<SessionEntry>) {
        let pos = out.len();
        out.push(SessionEntry { idx: cur, depth, subagents: None, status: None, more: Vec::new(), rails: 0 });
        let sessions = &self.input.sessions;
        let parent = &sessions[cur];
        // Personal patch: a folded session shows no row under it, and speaks for the sessions
        // there where one of them is in a more urgent state than its own. Unfolded, its forks
        // follow it one level in, each with rows of its own, and last one row that counts its
        // subagents and unfolds them a level further in. Both start folded.
        let _ = (self.limit_preview, self.must_show, self.open_path);
        let open = self.input.collapsed.contains(&super::folds::family_id(&parent.key));
        let fold = if open { SubagentView::All } else { SubagentView::FoldedAll };
        let Some(kids) = self.children.get(&cur) else {
            // Children the server has yet to list: the row's toggle asks for them.
            if self.input.subagents.contains_key(&*parent.key) {
                out[pos].subagents = Some(fold);
            }
            return;
        };
        out[pos].subagents = Some(fold);
        if !open {
            out[pos].status = self.below(cur, 0).filter(|&status| Self::rank(status) < Self::rank(parent.status));
            return;
        }
        let (mut forks, mut subs): (Vec<usize>, Vec<usize>) = kids.iter().copied().partition(|&c| sessions[c].parent_id.is_none());
        forks.sort_unstable_by(self.cmp_recent);
        // A subagent keeps its place while it works: the order follows when a run or request began.
        let rank = |c: usize| Self::rank(sessions[c].status);
        let since = |c: usize| sessions[c].request_since.or(sessions[c].run_since).unwrap_or(i64::MAX);
        subs.sort_unstable_by(|a, b| {
            let (ra, rb) = (rank(*a), rank(*b));
            if ra < 3 || rb < 3 {
                (ra, since(*a)).cmp(&(rb, since(*b))).then_with(|| sessions[*a].key.cmp(&sessions[*b].key))
            } else {
                (self.cmp_recent)(a, b)
            }
        });
        for fork in forks {
            self.push_node(fork, depth + 1, out);
        }
        if subs.is_empty() {
            return;
        }
        let expanded = self.input.collapsed.contains(&super::folds::subagents_id(&parent.key));
        // Unfolded, each subagent shows its own state.
        let status = if expanded {
            None
        } else {
            subs.iter()
                .flat_map(|&sub| [Some(sessions[sub].status), self.below(sub, 0)])
                .flatten()
                .filter(|&status| Self::rank(status) < 3)
                .min_by_key(|&status| Self::rank(status))
        };
        let head = SubagentMore {
            parent_key: parent.key.to_string(),
            parent_uid: parent.uid.to_string(),
            count: subs.len(),
            status: status.unwrap_or(Status::Idle),
            depth: depth + 1,
            expanded,
            rails: 0,
        };
        // The row follows whatever stands last so far: the session itself, or the last row
        // under its forks.
        if let Some(last) = out.last_mut() {
            last.more.push(head);
        }
        if expanded {
            for sub in subs {
                self.push_node(sub, depth + 2, out);
            }
        }
    }

    fn flatten_roots(&self, roots: Vec<usize>) -> Vec<SessionEntry> {
        if self.children.is_empty() && self.input.subagents.is_empty() {
            return roots.into_iter().map(|idx| SessionEntry { idx, depth: 0, subagents: None, status: None, more: Vec::new(), rails: 0 }).collect();
        }
        let mut out = Vec::with_capacity(roots.len());
        for root in roots { self.push_node(root, 0, &mut out); }
        // Personal patch: walking up from the end, a level's line runs on below a row while a
        // later row sits on that level before the list returns to a shallower one.
        let mut open = 0u32;
        let mark = |depth: usize, open: &mut u32| -> u32 {
            let d = depth.min(30) as u32;
            let rails = *open & ((1u32 << (d + 1)) - 1);
            *open = (*open & ((1u32 << d) - 1)) | (1u32 << d);
            rails
        };
        for entry in out.iter_mut().rev() {
            for more in entry.more.iter_mut().rev() {
                more.rails = mark(more.depth, &mut open);
            }
            entry.rails = mark(entry.depth, &mut open);
        }
        out
    }
}

fn is_hidden(s: &NavSession) -> bool {
    s.hidden || super::hide::is_hidden_until_reply(s, s.hidden_at)
}

fn eff_archived(s: &NavSession, ancestor: family::AncestorState) -> bool {
    if s.parent_id.is_none() { s.archived } else { ancestor.archived || (ancestor.missing && s.archived) }
}

// Menu counts and the list share eligibility before applying a filter or folding families.
fn candidates(input: &ViewInput) -> Candidates<'_> {
    let by_key: FxHashMap<&str, usize> = input.sessions.iter().enumerate().map(|(i, s)| (&*s.key, i)).collect();
    let ancestors = resolve_ancestors(&input.sessions, &by_key, &is_hidden);
    let requests = family_requests(&input.sessions);
    let roots = family::roots(&input.sessions, &by_key);

    let pin_set: FxHashSet<&str> = input.pins.iter().map(String::as_str).collect();
    let selected_key = input.selected.as_deref();

    let mut zones: Vec<Option<Zone>> = Vec::with_capacity(input.sessions.len());
    let mut base_count = 0usize;
    for (idx, s) in input.sessions.iter().enumerate() {
        let archived = eff_archived(s, ancestors[idx]);
        let hidden = is_hidden(s) || (s.parent_id.is_some() && ancestors[idx].hidden);
        let is_active = requests.contains_key(&idx) || (!archived && !hidden);
        let is_sel = selected_key == Some(s.key.as_ref());
        // Hidden for any while (an hour to forever, or until reply): listed only in Hidden, at the
        // bottom. Server-archived sessions aren't read into the list, so they stay out.
        let in_hidden = !is_active && hidden && !archived;
        if by_key.get(&*s.key) != Some(&idx) || (!is_sel && !is_active && !in_hidden) {
            zones.push(None);
            continue;
        }
        base_count += 1;
        let z = if in_hidden {
            Zone::Hidden
        } else if pin_set.contains(&*s.key) && (is_active || is_sel) {
            Zone::Pinned
        } else {
            Zone::Active
        };
        zones.push(Some(z));
    }

    Candidates { by_key, ancestors, requests, roots, zones, base_count, pin_set }
}

struct Candidates<'a> {
    pin_set: FxHashSet<&'a str>,
    by_key: FxHashMap<&'a str, usize>,
    ancestors: Vec<family::AncestorState>,
    requests: FxHashMap<usize, FamilyRequest>,
    /// Personal patch: each session's main session, a main one's own index.
    roots: Vec<usize>,
    zones: Vec<Option<Zone>>,
    base_count: usize,
}

/// Personal patch: a main session the filter menus count, hidden ones aside.
pub(super) struct Main<'a> {
    pub(super) session: &'a NavSession,
    /// Whether it, or a subagent of its, waits for the person.
    pub(super) waits: bool,
}

pub(super) fn main_sessions(input: &ViewInput) -> Vec<Main<'_>> {
    let Candidates { zones, roots, .. } = candidates(input);
    let waiting = family::waiting(&input.sessions, &roots);
    let shown = |idx: usize| roots[idx] == idx && matches!(zones[idx], Some(Zone::Pinned | Zone::Active));
    input.sessions.iter().enumerate().filter(|(idx, _)| shown(*idx)).map(|(idx, session)| Main { session, waits: waiting[idx] }).collect()
}

/// Personal patch: which sessions stay out of the list, the filter that is on being `filter`. A
/// family goes by its main session. The open one stays while the filter is on what waits: it
/// would leave the list at the click that reads it.
fn outside(filter: &TabFilter, input: &ViewInput, found: &Candidates<'_>) -> Vec<bool> {
    let sessions = &input.sessions;
    let n = sessions.len();
    let mut kept = match filter {
        TabFilter::Waiting => family::waiting(sessions, &found.roots),
        TabFilter::Project { key, .. } => {
            let within = |idx: usize| found.roots[idx] == idx && tab_filter::session_project(input, &sessions[idx]).is_some_and(|p| p.key == *key);
            (0..n).map(within).collect()
        }
        TabFilter::Group(id) => {
            let members: FxHashSet<&str> = input.user_sections.iter().filter(|u| u.id == *id).flat_map(|u| &u.members).map(String::as_str).collect();
            sessions.iter().map(|s| members.contains(&*s.uid)).collect()
        }
    };
    let waiting = *filter == TabFilter::Waiting;
    if waiting && let Some(&open) = input.selected.as_deref().and_then(|key| found.by_key.get(key)) {
        kept[found.roots[open]] = true;
    }
    (0..n).map(|idx| !kept[found.roots[idx]] || (waiting && found.zones[idx] == Some(Zone::Hidden))).collect()
}

/// Projects `input` into the list, carrying each row's `epoch` over from `prev`, the list shown
/// before it. `dropped`: a pinned row was just let go after a drag, and lands where it was dropped.
pub fn project(input: &ViewInput, settings: &NavigationSettings, prev: Option<&ListView>, dropped: bool) -> ListView {
    let n = input.sessions.len();
    let found = candidates(input);
    let outside = input.filter.as_ref().map(|filter| outside(filter, input, &found));
    let Candidates { by_key, ancestors, requests, roots, mut zones, mut base_count, pin_set } = found;
    let status_of = |idx: usize, s: &NavSession| requests.get(&idx).map_or(s.status, |r| r.kind);
    let selected_key = input.selected.as_deref();
    if let Some(outside) = &outside {
        for (zone, _) in zones.iter_mut().zip(outside).filter(|(zone, outside)| **outside && zone.is_some()) {
            *zone = None;
            base_count -= 1;
        }
    }
    // Personal patch: the section each family is in, by its main session.
    let in_user: FxHashMap<&str, usize> =
        input.user_sections.iter().enumerate().flat_map(|(i, u)| u.members.iter().map(move |m| (m.as_str(), i))).collect();
    let section_at = |idx: usize| in_user.get(&*input.sessions[roots[idx]].uid).copied();

    let mut parent_idx: Vec<Option<usize>> = vec![None; n];
    let mut children: FxHashMap<usize, Vec<usize>> = FxHashMap::default();
    // Resolve both link types before bucketing. Only roots choose a project, group or shelf.
    let mut pkey = String::new();
    for (idx, s) in input.sessions.iter().enumerate() {
        let Some(zone) = zones[idx] else { continue };
        let parent_key = match s.parent_id.as_deref() {
            Some(pid) => nav_key_in(&mut pkey, &s.server, pid),
            None => {
                let Some(src) = input.forks.get(&*s.key) else { continue };
                src.as_str()
            }
        };
        let Some(&parent) = by_key.get(parent_key) else { continue };
        let Some(parent_zone) = zones[parent] else { continue };
        // Personal patch: a fork moved to another section than its source's is a row of its own there.
        let apart = s.parent_id.is_none() && section_at(idx) != section_at(parent);
        if !apart && (zone == parent_zone || (zone == Zone::Active && parent_zone == Zone::Pinned)) {
            parent_idx[idx] = Some(parent);
        }
    }
    family::break_cycles(&mut parent_idx);
    for (idx, &parent) in parent_idx.iter().enumerate() {
        if let Some(parent) = parent {
            children.entry(parent).or_default().push(idx);
        }
    }

    let cmp_recent = |&a: &usize, &b: &usize| {
        let (sa, sb) = (&input.sessions[a], &input.sessions[b]);
        sb.activity.cmp(&sa.activity).then_with(|| sa.key.cmp(&sb.key))
    };
    let cmp_started = |&a: &usize, &b: &usize| {
        let (sa, sb) = (&input.sessions[a], &input.sessions[b]);
        sa.run_since.unwrap_or(i64::MAX).cmp(&sb.run_since.unwrap_or(i64::MAX)).then_with(|| sa.key.cmp(&sb.key))
    };

    let must_show = family::must_show(input, &requests, &children);
    let mut open_path = vec![false; n];
    let mut at = selected_key.and_then(|key| by_key.get(key).copied());
    while let Some(idx) = at.filter(|&idx| !open_path[idx]) {
        open_path[idx] = true;
        at = parent_idx[idx];
    }
    let flatten = FlattenCtx { input, children: &children, must_show: &must_show, open_path: &open_path, limit_preview: settings.subagents, cmp_recent: &cmp_recent };
    let build_entries = |mut list: Vec<usize>, sort: &dyn Fn(&usize, &usize) -> Ordering| -> Vec<SessionEntry> {
        list.sort_unstable_by(sort);
        flatten.flatten_roots(list)
    };

    let mut placed: Vec<usize> = Vec::new();
    let mut hidden_list: Vec<usize> = Vec::new();
    for idx in 0..n {
        if parent_idx[idx].is_some() {
            continue;
        }
        match zones[idx] {
            Some(Zone::Active) => placed.push(idx),
            Some(Zone::Hidden) => hidden_list.push(idx),
            _ => {}
        }
    }

    let mut pinned_roots: Vec<usize> = Vec::new();
    let mut hidden_pins = Vec::new();
    let mut seen_pins = FxHashSet::default();
    for k in &input.pins {
        if let Some(&idx) = by_key.get(k.as_str()) {
            match zones[idx] {
                Some(Zone::Pinned) if parent_idx[idx].is_none() && seen_pins.insert(idx) => pinned_roots.push(idx),
                Some(Zone::Hidden) => {
                    let s = &input.sessions[idx];
                    hidden_pins.push((s.server.clone(), s.id.clone()));
                }
                None if outside.as_ref().is_some_and(|outside| outside[idx]) => {
                    let s = &input.sessions[idx];
                    hidden_pins.push((s.server.clone(), s.id.clone()));
                }
                _ => {}
            }
        }
    }
    let pinned_entries = flatten.flatten_roots(pinned_roots);
    let hidden_entries = build_entries(hidden_list, &cmp_recent);

    // Personal patch: a draft in a person's section leads that section, and a section shows while
    // it is empty, unless a filter leaves it out.
    let (draft_rows, mut section_drafts) = split_draft_rows(input);
    let stays = |u: &UserSection| match &input.filter {
        None => true,
        Some(TabFilter::Group(id)) => *id == u.id,
        Some(TabFilter::Waiting | TabFilter::Project { .. }) => section_drafts.contains_key(u.id.as_str()),
    };
    let staying: Vec<bool> = input.user_sections.iter().map(stays).collect();
    let empty = base_count == 0 && draft_rows.is_empty() && !staying.contains(&true);

    let mut body_sessions: Vec<usize> = Vec::with_capacity(placed.len());
    let mut shelf_list: Vec<usize> = Vec::new();
    for &idx in &placed {
        if settings.running_tray() && status_of(idx, &input.sessions[idx]) == Status::Working {
            shelf_list.push(idx);
        } else {
            body_sessions.push(idx);
        }
    }
    let shelf_entries = build_entries(shelf_list, &cmp_started);

    let mut specs = vec![
        Spec { id: "drafts".into(), kind: SectionKind::Drafts, heading: None, entries: SpecEntries::Drafts(draft_rows) },
        Spec::sessions("pinned", SectionKind::Pinned, None, pinned_entries),
    ];

    // A person's own sections sit right under the pins, above the automatic ones; a session in one
    // shows only there.
    if !input.user_sections.is_empty() {
        let mut lists: Vec<Vec<usize>> = vec![Vec::new(); input.user_sections.len()];
        body_sessions.retain(|&idx| match in_user.get(&*input.sessions[idx].uid) {
            Some(&i) => {
                lists[i].push(idx);
                false
            }
            None => true,
        });
        for ((u, list), stays) in input.user_sections.iter().zip(lists).zip(staying) {
            if list.is_empty() && !stays {
                continue;
            }
            let heading = SectionHeading::User { id: u.id.clone(), name: u.name.clone() };
            // Personal patch: a section lists its sessions in its own order, the one a drag leaves.
            let place: FxHashMap<&str, usize> = u.members.iter().enumerate().map(|(at, m)| (m.as_str(), at)).collect();
            let cmp_place = |&a: &usize, &b: &usize| {
                let at = |idx: usize| place.get(&*input.sessions[idx].uid).copied().unwrap_or(usize::MAX);
                at(a).cmp(&at(b)).then_with(|| cmp_recent(&a, &b))
            };
            specs.push(Spec::sessions(crate::tabs::sections::sessions::list_id(&u.id), SectionKind::User, Some(heading), build_entries(list, &cmp_place)));
        }
    }

    match settings.group_by.effective(input.servers.len()) {
        GroupBy::None => specs.push(Spec::sessions(
            "main",
            SectionKind::Main,
            Some(SectionHeading::Status(StatusBucket::Idle)),
            build_entries(body_sessions, &cmp_recent),
        )),
        GroupBy::Status => {
            // Unread: waiting on an approval or answer, failed, or finished and not looked at yet.
            let (mut needs, mut run, mut idle) = (Vec::new(), Vec::new(), Vec::new());
            for idx in body_sessions {
                match status_of(idx, &input.sessions[idx]) {
                    Status::Approval | Status::Question | Status::Failed | Status::Unread => needs.push(idx),
                    Status::Working => run.push(idx),
                    Status::Idle => idle.push(idx),
                }
            }
            // Questions, then approvals, then failed and unread, each newest first.
            let tier = |k: Status| if k == Status::Question { 0 } else { 1 };
            needs.sort_unstable_by(|&a, &b| match (requests.get(&a), requests.get(&b)) {
                (Some(ra), Some(rb)) => tier(ra.kind)
                    .cmp(&tier(rb.kind))
                    .then(rb.since.cmp(&ra.since))
                    .then_with(|| input.sessions[a].key.cmp(&input.sessions[b].key)),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => cmp_recent(&a, &b),
            });
            specs.push(Spec::sessions("status:needs-you", SectionKind::Group, Some(SectionHeading::Status(StatusBucket::NeedsYou)), flatten.flatten_roots(needs)));
            specs.push(Spec::sessions("status:running", SectionKind::Group, Some(SectionHeading::Status(StatusBucket::Running)), build_entries(run, &cmp_started)));
            specs.push(Spec::sessions("status:idle", SectionKind::Group, Some(SectionHeading::Status(StatusBucket::Idle)), build_entries(idle, &cmp_recent)));
        }
        GroupBy::Project => {
            struct ProjectBucket {
                rank: usize,
                server: Option<opencode_kit::servers::ServerKey>,
                project_id: Option<String>,
                name: String,
                list: Vec<usize>,
                shelf: Option<RunningLink>,
            }
            // Buckets borrow `(server, project)`: the section id, server key, owned project id and
            // name are built once per bucket (its first session) instead of once per session.
            let mut buckets: FxHashMap<Option<(&str, &str)>, ProjectBucket> = FxHashMap::default();
            // packages/app/src/shell/navigation/view.ts buckets only unshelved sessions. That
            // loses the project (and its menu) as soon as its last visible session starts.
            // Count shelved roots in tray order, but keep each row in just one place.
            let shelved = shelf_entries.iter().filter(|e| e.depth == 0 && input.sessions[e.idx].project_id.is_some());
            // Personal patch: two projects of one folder share the first one's group.
            let mut firsts: FxHashMap<(&str, &str), &str> = FxHashMap::default();
            for (idx, on_shelf) in body_sessions.into_iter().map(|i| (i, false)).chain(shelved.map(|e| (e.idx, true))) {
                let s = &input.sessions[idx];
                let pid = s.project_id.as_deref().map(|pid| {
                    *firsts.entry((s.server.as_str(), pid)).or_insert_with(|| first_of_folder(&input.projects, &s.server, pid))
                });
                let bucket = buckets
                    .entry(pid.map(|pid| (s.server.as_str(), pid)))
                    .or_insert_with(|| match pid {
                        Some(pid) => {
                            let name = input.projects.iter().find(|p| p.server == s.server && &*p.id == pid)
                                .map_or_else(|| s.project_name.to_string(), |p| p.name.to_string());
                            ProjectBucket { rank: 0, server: Some(s.server.clone()), project_id: Some(pid.to_owned()), name, list: Vec::new(), shelf: None }
                        }
                        None => ProjectBucket { rank: 1, server: None, project_id: None, name: String::new(), list: Vec::new(), shelf: None },
                    });
                if on_shelf {
                    bucket.shelf.get_or_insert_with(|| RunningLink { first_uid: s.uid.clone(), count: 0 }).count += 1;
                } else {
                    bucket.list.push(idx);
                }
            }
            let mut ordered: Vec<(String, ProjectBucket)> = buckets
                .into_iter()
                .map(|(key, bucket)| {
                    let id = match key {
                        Some((server, pid)) => format!("project:{server}\0{pid}"),
                        None => NO_PROJECT.to_owned(),
                    };
                    (id, bucket)
                })
                .collect();
            // Where they were dragged to (`group_drag`), then by name, no project last: a group
            // keeps its place as its sessions update. Manual's groups share the order, and its
            // no-project group is `GROUP` alone.
            let dragged: FxHashMap<&str, usize> = input.group_order.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
            let at = |id: &str| {
                let id = if id == NO_PROJECT { crate::tabs::sections::model::GROUP } else { id };
                dragged.get(id).copied().unwrap_or(usize::MAX)
            };
            ordered.sort_unstable_by(|a, b| {
                at(&a.0)
                    .cmp(&at(&b.0))
                    .then_with(|| a.1.rank.cmp(&b.1.rank))
                    .then_with(|| rune::text::compare_names(&a.1.name, &b.1.name))
                    .then_with(|| a.0.cmp(&b.0))
            });
            for (id, b) in ordered {
                let heading = SectionHeading::Project { server: b.server, project_id: b.project_id, name: b.name, shelf: b.shelf };
                specs.push(Spec::sessions(id, SectionKind::Group, Some(heading), build_entries(b.list, &cmp_recent)));
            }
        }
        GroupBy::Server => {
            // Buckets borrow the server key: rank, name and section id are resolved once per server.
            let mut buckets: FxHashMap<&str, (usize, String, Vec<usize>)> = FxHashMap::default();
            for idx in body_sessions {
                let s = &input.sessions[idx];
                buckets
                    .entry(s.server.as_str())
                    .or_insert_with(|| {
                        let rank = input.servers.iter().position(|srv| srv.key == s.server).unwrap_or(input.servers.len());
                        let name = input.servers.get(rank).map_or_else(|| s.server.as_str().to_owned(), |srv| srv.name.clone());
                        (rank, name, Vec::new())
                    })
                    .2
                    .push(idx);
            }
            let mut ordered: Vec<(String, _)> =
                buckets.into_iter().map(|(server, bucket)| (format!("server:{server}"), bucket)).collect();
            ordered.sort_unstable_by(|a, b| a.1.0.cmp(&b.1.0).then_with(|| rune::text::compare_names(&a.1.1, &b.1.1)).then_with(|| a.0.cmp(&b.0)));
            for (id, (_, name, list)) in ordered {
                specs.push(Spec::sessions(id, SectionKind::Group, Some(SectionHeading::Server { name }), build_entries(list, &cmp_recent)));
            }
        }
        GroupBy::Date => {
            let section_of = date_sectioner(input.now, opencode_i18n::date::week_start());
            let mut lists: [Vec<usize>; 6] = Default::default();
            for idx in body_sessions {
                lists[section_of(input.sessions[idx].activity) as usize].push(idx);
            }
            for (date, list) in DateSection::ALL.into_iter().zip(lists) {
                let heading = Some(SectionHeading::Date(date));
                specs.push(Spec::sessions(format!("date:{}", date.id()), SectionKind::Group, heading, build_entries(list, &cmp_recent)));
            }
        }
    }

    specs.push(Spec::sessions(HIDDEN, SectionKind::Hidden, Some(SectionHeading::Hidden), hidden_entries));
    specs.push(Spec::sessions("working", SectionKind::Working, Some(SectionHeading::Running), shelf_entries));

    let make_session_row = |entry: SessionEntry| -> Row {
        let idx = entry.idx;
        let s = &input.sessions[idx];
        Row::Session(SessionRow {
            session: Rc::clone(s),
            status: entry.status.unwrap_or_else(|| status_of(idx, s)),
            depth: entry.depth,
            subagents: entry.subagents,
            pinned: pin_set.contains(&*s.key),
            archived: zones[idx] == Some(Zone::Hidden),
            hidden_until_reply: !eff_archived(s, ancestors[idx]) && super::hide::is_hidden_until_reply(s, s.hidden_at),
            more: entry.more,
            epoch: 0,
            rails: entry.rails,
        })
    };

    let mut sections: Vec<Rc<Section>> = specs
        .into_iter()
        .filter_map(|item| {
            let empty = item.entries.is_empty();
            if empty && item.kind != SectionKind::User && !matches!(item.heading, Some(SectionHeading::Project { shelf: Some(_), .. })) {
                return None;
            }
            let mut sec = finish(item, input, &requests, &status_of, &make_session_row);
            if let Some(SectionHeading::User { id, .. }) = &sec.heading
                && let Some(drafts) = section_drafts.remove(id.as_str())
            {
                let shown = drafts.into_iter().filter(|d| !sec.collapsed || selected_key == Some(d.draft.key.as_ref())).map(Row::Draft);
                sec.rows.splice(0..0, shown);
            }
            // An ordinary, even collapsed, section wins over the shortcut.
            if !empty && let Some(SectionHeading::Project { shelf, .. }) = &mut sec.heading {
                *shelf = None;
            }
            Some(Rc::new(sec))
        })
        .collect();
    if let Some(prev) = prev {
        carry_epochs(prev, &mut sections, dropped);
    }
    let total_rows: usize = sections.iter().map(|sec| sec.rows.len()).sum();
    let mut order = Vec::with_capacity(total_rows);
    for sec in &sections {
        for r in &sec.rows {
            order.push(r.uid().to_owned());
        }
    }
    let shelf_idx = (!empty).then(|| sections.iter().position(|sec| sec.kind == SectionKind::Working)).flatten();
    let (lines_inline, lines_shelf) = if empty {
        let empty_lines: Rc<[NavLine]> = Rc::from([]);
        ((Rc::clone(&empty_lines), 0), (empty_lines, 0))
    } else {
        let inline = build_lines(&sections, false);
        let shelf = if shelf_idx.is_some() { build_lines(&sections, true) } else { (Rc::clone(&inline.0), inline.1) };
        (inline, shelf)
    };
    ListView { sections, order: Rc::from(order), empty, lines_inline, lines_shelf, shelf_idx, hidden_pins: Rc::from(hidden_pins) }
}

/// Carries each session row's `epoch` over from `prev` and bumps it on the rows that jumped
/// within their section (`row_motion::jumped`), as a row does when a reply sends it to the top.
/// A row changing section already mounts under a new key; a row that jumps gets one too, so
/// every move fades out of its old slot and into its new one while the rows it passed glide on
/// their slots. A pinned row let go after a drag (`dropped`) lands where it was dropped.
fn carry_epochs(prev: &ListView, sections: &mut [Rc<Section>], dropped: bool) {
    for sec in sections.iter_mut() {
        let Some(was) = prev.sections.iter().find(|p| p.id == sec.id) else { continue };
        // UIDs are unique per section, so an unchanged sequence has no jumps.
        if was.rows.len() == sec.rows.len() && was.rows.iter().zip(&sec.rows).all(|(a, b)| a.uid() == b.uid()) {
            if was.rows.iter().any(|r| matches!(r, Row::Session(sr) if sr.epoch != 0)) && let Some(sec) = Rc::get_mut(sec) {
                for (old, row) in was.rows.iter().zip(&mut sec.rows) {
                    let Row::Session(sr) = row else { continue };
                    let epoch = match old { Row::Session(o) => o.epoch, Row::Draft(_) => 0 };
                    if sr.epoch != epoch { sr.epoch = epoch; }
                }
            }
            continue;
        }
        let epochs: FxHashMap<&str, u32> =
            was.rows.iter().filter_map(|r| match r { Row::Session(sr) if sr.epoch != 0 => Some((sr.uid(), sr.epoch)), _ => None }).collect();
        let jumped: FxHashSet<&str> = if dropped && sec.kind == SectionKind::Pinned {
            FxHashSet::default()
        } else {
            let before: Vec<&str> = was.rows.iter().map(Row::uid).collect();
            let after: Vec<&str> = sec.rows.iter().map(Row::uid).collect();
            crate::view::sidebar::row_motion::jumped(&before, &after).into_iter().collect()
        };
        if epochs.is_empty() && jumped.is_empty() { continue; }
        let Some(sec) = Rc::get_mut(sec) else { continue };
        for row in &mut sec.rows {
            let Row::Session(sr) = row else { continue };
            let epoch = epochs.get(sr.uid()).copied().unwrap_or(0);
            sr.epoch = if jumped.contains(sr.uid()) { epoch.wrapping_add(1).max(1) } else { epoch };
        }
    }
}

fn build_lines(sections: &[Rc<Section>], skip_working: bool) -> (Rc<[NavLine]>, u64) {
    let cap: usize = sections.iter().filter(|s| !(skip_working && s.kind == SectionKind::Working)).map(|s| usize::from(s.heading.is_some()) + s.rows.len()).sum();
    let mut lines = Vec::with_capacity(cap);
    for (sec_idx, sec) in sections.iter().enumerate() {
        if skip_working && sec.kind == SectionKind::Working { continue; }
        if sec.heading.is_some() { lines.push(NavLine::Header { sec: sec_idx as u32 }); }
        let size = sec.rows.len() as u32;
        lines.extend((0..size).map(|row| NavLine::Row { sec: sec_idx as u32, row, pos: row + 1, size }));
    }
    let version = compute_lines_version(sections, &lines);
    (Rc::from(lines), version)
}

fn compute_lines_version(sections: &[Rc<Section>], lines: &[NavLine]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = FxHasher::default();
    lines.len().hash(&mut h);
    for &line in lines {
        match line {
            NavLine::Header { sec } => {
                0u8.hash(&mut h);
                sections[sec as usize].collapsed.hash(&mut h);
            }
            NavLine::Row { sec, row, .. } => {
                1u8.hash(&mut h);
                if let Row::Session(sr) = &sections[sec as usize].rows[row as usize] {
                    sr.subagents.hash(&mut h);
                    sr.depth.hash(&mut h);
                    sr.more.len().hash(&mut h);
                    for m in &sr.more {
                        m.expanded.hash(&mut h);
                        m.count.hash(&mut h);
                        m.status.hash(&mut h);
                        m.depth.hash(&mut h);
                    }
                }
            }
        }
        super::model::emit_section_line_vkey(sections, line, &mut |k| k.hash(&mut h));
    }
    h.finish()
}

/// Fast-path selection update for [`ListView`] when only `selected` changed and neither the old
/// nor new selected row can alter section collapse reveal, archived/hidden visibility, or subagent
/// branch folding. Returns `None` to fall back cleanly to full [`project`].
pub(super) fn try_patch_selection(
    prev_list: &ListView,
    prev_input: &ViewInput,
    next_selected: Option<&str>,
) -> Option<ListView> {
    let prev_selected = prev_input.selected.as_deref();
    if prev_selected != next_selected {
        // Personal patch: this filter lists the open session whatever its state.
        if prev_input.filter == Some(TabFilter::Waiting) {
            return None;
        }
        let is_safe = |key: &str| -> bool {
            for sec in &prev_list.sections {
                for r in &sec.rows {
                    match r {
                        Row::Draft(d) if &*d.draft.key == key => return !sec.collapsed,
                        Row::Session(sr) if &*sr.session.key == key => {
                            return !(sec.collapsed
                                || sr.archived
                                || sr.session.archived
                                || sr.session.hidden
                                || sr.hidden_until_reply
                                || sr.session.parent_id.is_some()
                                || sr.depth > 0
                                || sr.subagents.is_some());
                        }
                        _ => {}
                    }
                }
            }
            false
        };
        if prev_selected.is_some_and(|k| !is_safe(k)) || next_selected.is_some_and(|k| !is_safe(k)) {
            return None;
        }
    }
    Some(ListView {
        sections: prev_list.sections.clone(),
        order: Rc::clone(&prev_list.order),
        empty: prev_list.empty,
        lines_inline: (Rc::clone(&prev_list.lines_inline.0), prev_list.lines_inline.1),
        lines_shelf: (Rc::clone(&prev_list.lines_shelf.0), prev_list.lines_shelf.1),
        shelf_idx: prev_list.shelf_idx,
        hidden_pins: Rc::clone(&prev_list.hidden_pins),
    })
}

fn build_draft_rows(input: &ViewInput) -> Vec<DraftRow> {
    // Personal patch: the filter narrows the drafts too.
    let within = |d: &NavDraft| match &input.filter {
        None => true,
        Some(TabFilter::Waiting) => input.selected.as_deref() == Some(&*d.key),
        Some(TabFilter::Project { key, .. }) => d.project_id.as_deref() == Some(key.as_str()),
        Some(TabFilter::Group(id)) => draft_section(input, &d.uid) == Some(id.as_str()),
    };
    let mut drafts_sorted: Vec<&NavDraft> = input.drafts.iter().filter(|d| within(d)).collect();
    drafts_sorted.sort_unstable_by_key(|&d| (std::cmp::Reverse(d.updated), std::ptr::from_ref(d).addr()));
    drafts_sorted
        .into_iter()
        .map(|d| DraftRow {
            uid: d.uid.to_string(),
            vkey: format!("nav-vdraft-{}", d.id),
            draft: d.clone(),
        })
        .collect()
}

/// Personal patch: the section of a person's draft `uid` is in.
fn draft_section<'a>(input: &'a ViewInput, uid: &str) -> Option<&'a str> {
    input.user_sections.iter().find(|u| u.members.iter().any(|m| m == uid)).map(|u| u.id.as_str())
}

/// Personal patch: the drafts in no section, and those of each section.
fn split_draft_rows(input: &ViewInput) -> (Vec<DraftRow>, FxHashMap<&str, Vec<DraftRow>>) {
    let (mut loose, mut placed) = (Vec::new(), FxHashMap::<&str, Vec<DraftRow>>::default());
    for row in build_draft_rows(input) {
        match draft_section(input, &row.uid) {
            Some(id) => placed.entry(id).or_default().push(row),
            None => loose.push(row),
        }
    }
    (loose, placed)
}

/// Personal patch: the first project listed with the folder of project `pid`, itself by default.
fn first_of_folder<'a>(projects: &'a [NavProject], server: &opencode_kit::servers::ServerKey, pid: &'a str) -> &'a str {
    let listed = || projects.iter().filter(|p| p.server == *server && &*p.id != "global");
    let Some(dir) = listed().find(|p| &*p.id == pid).map(|p| path::trim(&p.directory)).filter(|dir| !dir.is_empty()) else { return pid };
    listed().find(|p| path::same(path::trim(&p.directory), dir)).map_or(pid, |p| &*p.id)
}

/// Fast-path draft update for [`ListView`] when only `ViewInput.drafts` changed. Replaces section 0
/// (`SectionKind::Drafts`) while sharing `sections[1..]`, and reuses `order`, `lines_inline`, and
/// `lines_shelf` in O(1) whenever draft row UIDs and virtual keys stay identical (e.g. typing on
/// line 1 of an active draft). Returns `None` when the `Drafts` section appears, disappears, or
/// breaks layout invariants so callers fall back cleanly to full [`project`].
pub(super) fn try_patch_drafts(prev_list: &ListView, next_input: &ViewInput) -> Option<ListView> {
    if prev_list.empty || next_input.drafts.is_empty() {
        return None;
    }
    // Personal patch: a draft in a person's section shows there.
    let placed = |sec: &Rc<Section>| sec.kind == SectionKind::User && matches!(sec.rows.first(), Some(Row::Draft(_)));
    if prev_list.sections.iter().any(placed) || next_input.drafts.iter().any(|d| draft_section(next_input, &d.uid).is_some()) {
        return None;
    }
    let prev_sec = prev_list.sections.first()?;
    if prev_sec.kind != SectionKind::Drafts
        || prev_sec.id != "drafts"
        || prev_sec.heading.is_some()
        || prev_sec.collapsed
        || prev_sec.rows.is_empty()
        || !prev_sec.hidden_sessions.is_empty()
        || !prev_sec.unread.is_empty()
        || !prev_sec.read.is_empty()
    {
        return None;
    }
    let next_rows = build_draft_rows(next_input);
    if next_rows.is_empty() {
        return None;
    }
    let same_slots = prev_sec.rows.len() == next_rows.len()
        && prev_sec
            .rows
            .iter()
            .zip(&next_rows)
            .all(|(old, new)| matches!(old, Row::Draft(d) if d.uid == new.uid && d.vkey == new.vkey));
    let tail = if same_slots { None } else { Some(prev_list.order.get(prev_sec.rows.len()..)?) };
    let mut sections = prev_list.sections.clone();
    sections[0] = Rc::new(Section {
        id: prev_sec.id.clone(),
        vhdr_key: prev_sec.vhdr_key.clone(),
        kind: SectionKind::Drafts,
        heading: None,
        collapsible: false,
        collapsed: false,
        rows: next_rows.into_iter().map(Row::Draft).collect(),
        hidden_mark: None,
        hidden_sessions: Rc::clone(&prev_sec.hidden_sessions),
        unread: Rc::clone(&prev_sec.unread),
        read: Rc::clone(&prev_sec.read),
        running: 0,
    });
    let (order, lines_inline, lines_shelf) = if let Some(tail) = tail {
        let mut next_order = Vec::with_capacity(sections[0].rows.len() + tail.len());
        next_order.extend(sections[0].rows.iter().map(|r| r.uid().to_owned()));
        next_order.extend(tail.iter().cloned());
        let inline = build_lines(&sections, false);
        let shelf = if prev_list.shelf_idx.is_some() {
            build_lines(&sections, true)
        } else {
            (Rc::clone(&inline.0), inline.1)
        };
        (Rc::from(next_order), inline, shelf)
    } else {
        (
            Rc::clone(&prev_list.order),
            (Rc::clone(&prev_list.lines_inline.0), prev_list.lines_inline.1),
            (Rc::clone(&prev_list.lines_shelf.0), prev_list.lines_shelf.1),
        )
    };
    Some(ListView {
        sections,
        order,
        empty: false,
        lines_inline,
        lines_shelf,
        shelf_idx: prev_list.shelf_idx,
        hidden_pins: Rc::clone(&prev_list.hidden_pins),
    })
}

/// The newest `SUBAGENT_LIMIT` children, plus any that must show, preserving order
/// (`capChildren`, `packages/app/src/shell/navigation/view.ts`, `opencode#68891`).
#[allow(dead_code)]
fn cap_children(children: &[usize], must: impl Fn(usize) -> bool) -> Vec<usize> {
    if children.len() <= SUBAGENT_LIMIT {
        return children.to_vec();
    }
    let forced_count = children.iter().copied().filter(|&c| must(c)).count();
    let mut rest_budget = SUBAGENT_LIMIT.saturating_sub(forced_count);
    let mut out = Vec::with_capacity(children.len().min(SUBAGENT_LIMIT.max(forced_count)));
    for &c in children {
        if must(c) {
            out.push(c);
        } else if rest_budget > 0 {
            rest_budget -= 1;
            out.push(c);
        }
    }
    out
}
