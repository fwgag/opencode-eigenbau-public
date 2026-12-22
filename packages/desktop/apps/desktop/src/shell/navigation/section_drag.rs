//! Personal patch: dragging a session between a person's sections in the Recent sidebar, and to
//! a place within its own.
//!
//! Follows the pinned rows' drag (`pin_drag.rs`): a press on a top-level row lifts it after 4 pt
//! (8 pt on touch), with the forks and subagents listed under it. Within its section the rows it
//! passes step aside. Let go over another section's rows or header, it joins that section there;
//! over the list of sessions in no section, it leaves its own. Escape or a lost gesture puts it
//! back, and the click a drag ends with doesn't open the session.

use std::cell::RefCell;

use opencode_kernel::Slot;
use rune::{Drag, El, Phase, Tx};
use rustc_hash::FxHashMap;

use super::view_model::{Row, SectionKind};
use crate::App;

const MOUSE_SLOP: f32 = 4.0;
const TOUCH_SLOP: f32 = 8.0;
const GAP: f32 = super::row::ROW_GAP;
const LINE: f32 = 28.0;

pub(crate) static SECTION_DRAG: Slot<SectionDrag> = Slot::new();
pub(crate) static SECTION_LIVE: Slot<SectionLive> = Slot::new();

/// Where each row and section header last laid out, read when a drag lifts.
#[derive(Default)]
pub(crate) struct SectionLive {
    rects: RefCell<FxHashMap<String, [f32; 4]>>,
}

/// A place a dragged row can go: a section's header (`uid` none) or one of its top-level rows
/// with the rows listed under it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    section: String,
    uid: Option<String>,
    top: f32,
    height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Lift {
    uid: String,
    places: Vec<Place>,
    /// A row listed under a top-level one, to that one.
    owner: FxHashMap<String, String>,
    from: usize,
    dy: f32,
    /// The section it is over and its place among that section's other rows.
    section: String,
    index: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum SectionDrag {
    #[default]
    Idle,
    Pressed { uid: String, touch: bool },
    Lifted(Box<Lift>),
    /// Let go after a drag: the press the release sends to row `uid` doesn't open it.
    Dropped { uid: String },
}

impl Lift {
    /// Row `at`'s place among its section's rows.
    fn rank(&self, at: usize) -> usize {
        let section = &self.places[at].section;
        self.places[..at].iter().filter(|p| p.uid.is_some() && p.section == *section).count()
    }

    fn aim(&mut self, dy: f32) {
        let own = &self.places[self.from];
        let (first, last) = (&self.places[0], &self.places[self.places.len() - 1]);
        let min = first.top - own.top;
        let max = (last.top + last.height - own.top - own.height).max(min);
        let dy = if dy.is_finite() { dy.clamp(min, max) } else { 0.0 };
        let center = own.top + own.height / 2.0 + dy;
        let over = self
            .places
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                let far = |p: &Place| if center < p.top { p.top - center } else { (center - p.top - p.height).max(0.0) };
                far(*a).total_cmp(&far(*b))
            })
            .map_or(self.from, |(i, _)| i);
        let home = self.rank(self.from);
        let place = &self.places[over];
        let (section, index) = if over == self.from {
            (place.section.clone(), home)
        } else if place.uid.is_none() {
            (place.section.clone(), 0)
        } else {
            let mut rank = self.rank(over);
            if place.section == own.section && over > self.from {
                rank -= 1;
            }
            let after = center > place.top + place.height / 2.0;
            (place.section.clone(), rank + usize::from(after))
        };
        (self.dy, self.section, self.index) = (dy, section, index);
    }

    fn offset(&self, uid: &str) -> f32 {
        let root = self.owner.get(uid).map_or(uid, String::as_str);
        if root == self.uid {
            return self.dy;
        }
        let own = &self.places[self.from];
        if self.section != own.section {
            return 0.0;
        }
        let Some(at) = self.places.iter().position(|p| p.uid.as_deref() == Some(root)) else { return 0.0 };
        if self.places[at].section != own.section {
            return 0.0;
        }
        let (home, rank, step) = (self.rank(self.from), self.rank(at), own.height + GAP);
        if home < rank && rank <= self.index {
            -step
        } else if self.index <= rank && rank < home {
            step
        } else {
            0.0
        }
    }
}

impl SectionDrag {
    /// How far row `uid` sits from its place, and whether it is the lifted row or under it.
    pub(crate) fn state_for(&self, uid: &str) -> (f32, bool) {
        let Self::Lifted(lift) = self else { return (0.0, false) };
        let root = lift.owner.get(uid).map_or(uid, String::as_str);
        (lift.offset(uid), root == lift.uid)
    }
}

/// Whether the list shows a person's sections, so its rows can be dragged among them.
pub(crate) fn on(s: &App) -> bool {
    !crate::tabs::sections::state(s).doc.sections.is_empty()
}

fn is_target(sec: &super::view_model::Section) -> bool {
    sec.kind == SectionKind::User || sec.id == super::folds::REST
}

/// The sections' headers and top-level rows with their tops and heights, from their last layout.
fn places(s: &App) -> (Vec<Place>, FxHashMap<String, String>) {
    let (_, list) = super::cached_view(s);
    let live = s.kernel.slots.untracked(&SECTION_LIVE);
    let rects = live.rects.borrow();
    let (mut out, mut owner) = (Vec::new(), FxHashMap::default());
    for sec in list.sections.iter().filter(|sec| is_target(sec)) {
        if let Some(r) = rects.get(&format!("head:{}", sec.id)) {
            out.push(Place { section: sec.id.clone(), uid: None, top: r[1], height: r[3] });
        }
        let mut root: Option<usize> = None;
        for row in &sec.rows {
            let Row::Session(sr) = row else { continue };
            let height = LINE + sr.more.len() as f32 * (GAP + LINE);
            if sr.depth == 0 {
                root = rects.get(sr.uid()).map(|r| {
                    out.push(Place { section: sec.id.clone(), uid: Some(sr.uid().to_owned()), top: r[1], height });
                    out.len() - 1
                });
            } else if let Some(at) = root {
                out[at].height += GAP + height;
                if let Some(uid) = out[at].uid.clone() {
                    owner.insert(sr.uid().to_owned(), uid);
                }
            }
        }
    }
    (out, owner)
}

/// Records where row `uid` or a section's header (`head:<id>`) laid out, for the next lift.
pub(crate) fn note_rect(s: &App, key: &str, rect: [f32; 4]) {
    if !rect.iter().all(|v| v.is_finite()) || matches!(s.kernel.slots.untracked(&SECTION_DRAG), SectionDrag::Lifted(_)) {
        return;
    }
    let live = s.kernel.slots.untracked(&SECTION_LIVE);
    let mut rects = live.rects.borrow_mut();
    if rects.len() > 4096 {
        rects.clear();
    }
    if rects.get(key) != Some(&rect) {
        rects.insert(key.to_owned(), rect);
    }
}

/// Swallows the press that ends a drag on row `uid`.
pub(crate) fn take_press(s: &mut App, uid: &str) -> bool {
    if !matches!(s.kernel.slots.untracked(&SECTION_DRAG), SectionDrag::Dropped { uid: dropped } if dropped == uid) {
        return false;
    }
    *s.kernel.slots.get_mut(&SECTION_DRAG) = SectionDrag::Idle;
    true
}

/// Clears an unconsumed drop on the next tick, so a later key press on the row isn't swallowed.
pub(crate) fn poll(s: &mut App) -> bool {
    if !matches!(s.kernel.slots.untracked(&SECTION_DRAG), SectionDrag::Dropped { .. }) {
        return false;
    }
    *s.kernel.slots.get_mut(&SECTION_DRAG) = SectionDrag::Idle;
    true
}

/// Wires the drag onto a top-level row.
pub(crate) fn attach(row_el: El, uid: &str) -> El {
    let (rect_uid, drag_uid) = (uid.to_owned(), uid.to_owned());
    row_el
        .on_layout_tx(move |s: &mut App, rect: [f32; 4], tx: &mut Tx| {
            tx.live_only();
            note_rect(s, &rect_uid, rect);
        })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| on_drag(s, &drag_uid, d, tx))
}

/// A row's or its family's place while a drag goes on: where the pointer has it, or stepped aside.
pub(crate) fn placed(row_el: El, offset: f32, lifted: bool) -> El {
    let row_el = row_el.offset(0.0, offset);
    if lifted {
        row_el.raise().offset_motion(rune::Anim::INSTANT)
    } else {
        row_el.offset_motion(crate::view::sidebar::row_motion::GLIDE)
    }
}

fn on_drag(s: &mut App, uid: &str, d: &mut Drag, tx: &mut Tx) {
    if tx.button() != rune::PointerButton::Primary {
        return;
    }
    match d.phase {
        Phase::Down => {
            let mods = tx.mods();
            *s.kernel.slots.get_mut(&SECTION_DRAG) = if mods.cmd || mods.shift {
                SectionDrag::Idle
            } else {
                SectionDrag::Pressed { uid: uid.to_owned(), touch: session_view::style::touch_controls() }
            };
        }
        Phase::Move => match s.kernel.slots.untracked(&SECTION_DRAG) {
            SectionDrag::Idle | SectionDrag::Dropped { .. } => {}
            SectionDrag::Pressed { uid: pressed, touch } => {
                let slop = if *touch { TOUCH_SLOP } else { MOUSE_SLOP };
                if !(d.dx.is_finite() && d.dy.is_finite() && d.dx.hypot(d.dy) >= slop) {
                    return;
                }
                let (places, owner) = places(s);
                let Some(from) = places.iter().position(|p| p.uid.as_deref() == Some(pressed.as_str())) else { return };
                let section = places[from].section.clone();
                let mut lift = Lift { uid: pressed.clone(), places, owner, from, dy: 0.0, section, index: 0 };
                lift.aim(d.dy);
                *s.kernel.slots.get_mut(&SECTION_DRAG) = SectionDrag::Lifted(Box::new(lift));
                tx.animated();
            }
            SectionDrag::Lifted(_) => {
                if let SectionDrag::Lifted(lift) = s.kernel.slots.get_mut(&SECTION_DRAG) {
                    lift.aim(d.dy);
                }
                tx.animated();
            }
        },
        Phase::Up => {
            let SectionDrag::Lifted(lift) = std::mem::take(s.kernel.slots.get_mut(&SECTION_DRAG)) else { return };
            tx.animated();
            if d.cancelled() {
                return;
            }
            *s.kernel.slots.get_mut(&SECTION_DRAG) = SectionDrag::Dropped { uid: lift.uid.clone() };
            land(s, &lift);
            // Wake the next poll tick to clear the drop once a trailing press had its chance.
            tx.wake_after(std::time::Duration::ZERO);
        }
    }
}

/// Writes the lifted row's new place into the sections.
fn land(s: &mut App, lift: &Lift) {
    let own = &lift.places[lift.from];
    if lift.section == own.section && lift.index == lift.rank(lift.from) {
        return;
    }
    let others: Vec<String> = lift
        .places
        .iter()
        .filter(|p| p.section == lift.section)
        .filter_map(|p| p.uid.clone())
        .filter(|uid| *uid != lift.uid)
        .collect();
    let (uid, index) = (lift.uid.clone(), lift.index);
    let target = lift.section.strip_prefix("section:").map(str::to_owned);
    crate::tabs::sections::update(s, |doc| {
        // Leaving its section empty would dissolve it before the row lands there again.
        let Some(id) = target else { return doc.pull(std::slice::from_ref(&uid)) };
        if doc.get(&id).is_none() {
            return;
        }
        for sec in &mut doc.sections {
            if sec.id != id {
                sec.members.retain(|m| *m != uid);
            }
        }
        doc.sections.retain(|sec| sec.id == id || !sec.members.is_empty());
        let Some(sec) = doc.get_mut(&id) else { return };
        sec.members.retain(|m| *m != uid);
        let at = match others.get(index) {
            Some(before) => sec.members.iter().position(|m| m == before),
            None => others.last().and_then(|last| sec.members.iter().position(|m| m == last)).map(|i| i + 1),
        };
        let at = at.unwrap_or(if index == 0 { 0 } else { sec.members.len() }).min(sec.members.len());
        sec.members.insert(at, uid);
    });
}
