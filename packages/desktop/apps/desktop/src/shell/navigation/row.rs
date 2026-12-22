//! Session and draft row views, inline row actions, and session context menu for New navigation
//! (`packages/app/src/shell/navigation/{row,row-actions}.tsx`, `opencode#67793`).

use opencode_feature_settings::new_navigation::RowAction;
use opencode_i18n::t;
use opencode_ui::focus::FocusExt;
use opencode_ui::palette::Pal;
use opencode_ui::virtual_key::{format_u64, with_prefixed_key, with_stack_key_parts};
use rune::{Color, El, GrowthSpec, Tx, col, el, icon, row, text};
use rune_theme_opencode::icons as ic;

use super::row_actions::{ActionRow, ArchiveAction, ROW_END_PAD, STATUS_OVERHANG, actions_clear, inline_actions, open_session_menu, visible_action_count};
use super::view_model::{DraftRow, NavServer, Row, Section, SectionHeading, SessionRow, Status, SubagentMore, SubagentView};
use crate::App;
use crate::session_menu::{Spot, Target};
use crate::view::sidebar::row_motion::{self, GLIDE};
use crate::view::sidebar::section_head::{self, fade};
use crate::view::UI_MED;

// Personal patch: Recent's rows draw their own design below, so the upstream row designs,
// their nesting rails and stems stay for the side tabs only.
#[allow(dead_code)]
pub(crate) mod design;
#[allow(dead_code)]
mod items;
mod marks;
#[allow(dead_code)]
mod nesting;
mod pinned;

pub(crate) use design::{Design, LINE_GAP, Shown, TWO_LINE_H, slot_age_el, slot_age_width};
pub(crate) use pinned::{PinActions, PinDetails, PinTitle};
use items::{SUB_META, status_mark};
use nesting::{tree_guides, tree_start};

/// Side tabs' rows sit 3 pt apart (`SLOT_H`, `sections/model.rs`); Recent's match.
pub(super) const ROW_GAP: f32 = 3.0;
/// Personal patch: a top-level row's height, one line like a nested row's.
pub(super) const HEAD_HEIGHT: f32 = 28.0;

/// Personal patch: a folder's two letters, its words' initials or one word's start.
fn folder_initials(name: &str) -> String {
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let picked: String = match words.as_slice() {
        [] => String::new(),
        [one] => one.chars().take(2).collect(),
        [a, b, ..] => a.chars().take(1).chain(b.chars().take(1)).collect(),
    };
    picked.to_uppercase()
}

/// Use the same outlines as the model picker.
pub(crate) fn own_logo(p: &Pal, id: &str) -> El {
    match id.strip_prefix("console-").unwrap_or(id) {
        "anthropic" | "claude" | "claude-agent" =>
            icon(&marks::CLAUDE, 16.0).color(hex_ink(if p.dark { 0xD97757 } else { 0xC15F3C })),
        "openai" | "azure" | "github-copilot-openai" | "openai-codex" =>
            icon(&marks::OPENAI, 16.0).color(p.muted),
        "google" | "google-vertex" | "gemini" | "google-ai-plan" =>
            icon(&marks::GEMINI, 16.0).color(hex_ink(0x3186FF)),
        _ => opencode_ui::widgets::provider_mark(id, p.muted),
    }
}

/// Personal patch: the mark `own_logo` draws for a provider; two providers with one mark are one.
fn logo_kind(id: &str) -> &str {
    match id.strip_prefix("console-").unwrap_or(id) {
        "anthropic" | "claude" | "claude-agent" => "claude",
        "openai" | "azure" | "github-copilot-openai" | "openai-codex" => "openai",
        "google" | "google-vertex" | "gemini" | "google-ai-plan" => "gemini",
        other => other,
    }
}

/// Most recent first, each drawn mark once. A reasoning change alone is not a model change.
fn recent_marks(s: &App, id: &str) -> Vec<String> {
    let mut models: Vec<(&str, &str)> = Vec::new();
    if let Some(t) = rune::Tracked::untracked(&s.transcripts).get(id) {
        for msg in t.messages.iter().rev() {
            let opencode_kit::model::Message::Assistant(a) = msg else { continue };
            let Some(m) = a.model.as_ref() else { continue };
            let base = m.id.strip_suffix("-fast").or_else(|| m.id.strip_suffix("-ultrafast")).unwrap_or(&m.id);
            let key = (m.provider.as_str(), base);
            if !key.0.is_empty() && !models.iter().any(|seen| logo_kind(seen.0) == logo_kind(key.0)) {
                models.push(key);
                if models.len() == 3 { break; }
            }
        }
    }
    if models.is_empty() && let Some(m) = s.session_untracked(id).and_then(|x| x.model.as_ref())
        && !m.provider.is_empty() {
        return vec![m.provider.clone()];
    }
    models.into_iter().map(|(provider, _)| provider.to_owned()).collect()
}

fn logo_stack(p: &Pal, ids: &[String]) -> Option<El> {
    if ids.is_empty() { return None; }
    // The current model's mark stands free. Earlier ones show their left half beside it,
    // pale and fading toward it, with no fill behind any mark.
    const STEP: f32 = 10.0;
    const CUT: f32 = 8.0;
    let width = 16.0 + STEP * (ids.len() - 1) as f32;
    let mut stack = el().key("own-provider").size(width, 16.0);
    for (i, id) in ids.iter().enumerate().rev() {
        let x = width - 16.0 - i as f32 * STEP;
        let mut mark = el().key(format!("own-logo-{i}")).absolute(x, 0.0).size(16.0, 16.0);
        if i == 0 {
            mark = mark.child(own_logo(p, id));
        } else {
            // A steady pale half plus one that fades out: about 0.57 at the left edge, 0.27 at the cut.
            mark = mark
                .child(el().absolute(0.0, 0.0).size(CUT, 16.0).clip_x().child(own_logo(p, id).opacity(0.27)))
                .child(el().absolute(0.0, 0.0).size(CUT, 16.0).clip_fade_x_linear(0.0, CUT).child(own_logo(p, id).opacity(0.41)));
        }
        stack = stack.child(mark);
    }
    Some(stack)
}

/// Personal patch: an sRGB hex colour.
fn hex_ink(hex: u32) -> Color {
    Color {
        r: rune::color::srgb_decode(((hex >> 16) & 0xff) as f32 / 255.0),
        g: rune::color::srgb_decode(((hex >> 8) & 0xff) as f32 / 255.0),
        b: rune::color::srgb_decode((hex & 0xff) as f32 / 255.0),
        a: 1.0,
    }
}

/// Personal patch: a small tag on a row's head line.
fn head_tag(p: &Pal, key: &'static str, label: &str, ink: Color) -> El {
    row().key(key).h(14.0).px(4.0).radius(4.0).center_y().fill(p.hover)
        .child(text(label.to_owned()).font(rune::TextStyle::new(10.0, 560.0).lh(14.0)).color(ink))
}

/// Dual-layer zero-rebuild hover swap: `rest` stays in flow at full width to drive row height;
/// `hovered` overlays inset by `end_clear` so truncation shifts left of the action bar without
/// rebuilds or layout shifts. The actions pin to its end, centred on its height.
fn hover_swap(key: &'static str, rest_el: El, hovered_el: El, end_clear: f32) -> El {
    let hovered = row().key("hovered").pin(Some(0.0), Some(0.0), Some(end_clear), Some(0.0)).center_y().a11y_hidden().group_opacity(0.0, 1.0).child(hovered_el);
    el().key(key).grow(1.0).shrink().min_w(0.0).child(row().key("rest").w_full().center_y().group_opacity(1.0, 0.0).child(rest_el)).child(hovered)
}


#[allow(clippy::too_many_arguments)]
pub(super) fn render_row(
    s: &App,
    p: &Pal,
    r: &Row,
    selected: bool,
    next_depth: Option<usize>,
    pos: usize,
    size: usize,
    shown: Shown,
    servers: &[NavServer],
    under_project: bool,
    under_server: bool,
    actions: &[RowAction],
    virtual_band: bool,
) -> El {
    let el = match r {
        Row::Draft(d) => render_draft_row(s, p, d, selected, pos, size),
        Row::Session(sr) => {
            let row_el = render_session_row(s, p, sr, selected, next_depth, pos, size, shown, servers, under_project, under_server, actions);
            let row_el = if sr.more.is_empty() {
                row_el
            } else {
                let mut stack = col().w_full().gap(ROW_GAP).child(row_el);
                // push_node appends these as it returns from each subtree, deepest first.
                for more in sr.more.iter() {
                    stack = stack.child(render_subagent_more(p, more));
                }
                stack
            };
            // Personal patch: while a row drags among the sections, it and the rows under it
            // follow the pointer and the rows it passes step aside.
            if !sr.pinned && super::section_drag::on(s) {
                let (offset, lifted) = s.kernel.slots.get(&super::section_drag::SECTION_DRAG).state_for(sr.uid());
                super::section_drag::placed(row_el, offset, lifted)
            } else {
                row_el
            }
        }
    };
    // Every move, between sections, to or from the pins, or a jump within a section, mounts the
    // row under a new key: it fades out where it was and in where it lands, as Manual's rows do
    // (`row_motion`), while its slots fold.
    el.transition(if virtual_band { rune::Transition::none() } else { row_motion::fade(*s.appearance_state.reduced_motion) })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_section_rows(
    s: &App,
    p: &Pal,
    sec: &Section,
    selected: Option<&str>,
    shown: Shown,
    servers: &[NavServer],
    actions: &[RowAction],
) -> El {
    let under_project = matches!(sec.heading, Some(SectionHeading::Project { .. }));
    let under_server = matches!(sec.heading, Some(SectionHeading::Server { .. }));
    let size = sec.rows.len();
    let mut list = col().w_full().gap(ROW_GAP).growth(GrowthSpec { spring: GLIDE, ..GrowthSpec::default() });
    for (idx, r) in sec.rows.iter().enumerate() {
        let next_depth = sec.rows.get(idx + 1).and_then(|n| match n {
            Row::Session(sr) => Some(sr.depth),
            Row::Draft(_) => None,
        });
        let row_el = render_row(s, p, r, selected == Some(r.selection_key()), next_depth, idx + 1, size, shown, servers, under_project, under_server, actions, false);
        list = list.child(slot(s, el().key(r.vkey(&sec.id)).w_full().child(row_el)));
    }
    list
}

/// A row's place in a growth stack (the list's virtual rows, the Running shelf). The row inside
/// keeps its full height, so a row fading in arrives whole rather than cropped to a place that is
/// still opening. The place folds open and shut on `GLIDE` with no hold, so the place a row
/// leaves closes as the one it lands in opens, and the rows between glide. A folding section's
/// rows wipe shut or open as Manual's do (`row_motion::fold`).
pub(super) fn slot(s: &App, wrap: El) -> El {
    wrap.fold_glide(GLIDE).transition(row_motion::fold(*s.appearance_state.reduced_motion))
}

fn render_draft_row(s: &App, p: &Pal, d: &DraftRow, selected: bool, pos: usize, size: usize) -> El {
    // Keep the fixed-height wrapper on both selected and inactive rows so `nav-draft-{id}` keeps one path.
    let wrap = col().key(format!("nav-draft-wrap-{}", d.draft.id)).w_full().h(28.0);
    if selected
        && !s.settings_open()
        && let Some(slot) = s.kernel.slots.try_untracked(&crate::view::COMPOSER_EDITOR_REGION)
    {
        let uid = d.uid.as_str().to_owned();
        let id = d.draft.id.as_ref().to_owned();
        return wrap.retained(&slot.sidebar_draft_region, move |s: &App, cx: &mut rune::Cx<App>| {
            let p = &crate::view::WindowPalette::sync_retained(s, cx);
            let title = crate::tabs::draft_title(super::drafts::draft_text_untracked(s, &id));
            crate::view::note_draft_title_rendered(s, &id);
            render_draft_row_inner(p, &uid, &id, title, true, pos, size)
        });
    }
    let title = crate::tabs::draft_title(Some(&d.draft.preview));
    wrap.child(render_draft_row_inner(p, d.uid.as_str(), d.draft.id.as_ref(), title, selected, pos, size))
}

fn render_draft_row_inner(p: &Pal, uid: &str, id: &str, title: String, selected: bool, pos: usize, size: usize) -> El {
    let ver = {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (
            (p.theme, p.generation, p.dark, p.forced, p.readable, opencode_ui::readability::stamp()),
            opencode_i18n::locale().id(),
            session_view::scroller::device_scale().to_bits(),
            (uid, id, title.as_str(), selected, pos, size),
        )
            .hash(&mut h);
        h.finish()
    };
    with_prefixed_key("nav-draft-", id, |draft_key| {
        rune::memo(draft_key, ver, || {
            let uid = uid.to_owned();
            row()
                .key(draft_key)
                .role("button")
                .label(title.clone())
                .focus_selected(selected)
                .position_in_set(pos, size)
                .w_full()
                .h(28.0)
                .px(8.0)
                .gap(8.0)
                .center_y()
                .radius(6.0)
                .clip_x()
                .fill(if selected { p.pressed } else { Color::TRANSPARENT })
                .hover(if selected { p.pressed } else { p.hover })
                .focus_inset(p)
                .on_press(move |s: &mut App, tx: &mut Tx| s.select_tab(&uid, tx))
                .child(icon(&ic::EDIT, 14.0).color(p.icon_muted))
                .child(
                    // Draft rows match session rows: muted idle and text selected.
                    { let font = section_head::row_font(p, selected); let t = text(title).font(font).color(section_head::row_ink(p, selected)); let t = if !selected { t.group_color(p.text) } else { t }; fade(t.grow(1.0).shrink().min_w(0.0), font) }
                        .dir(rune::Direction::Auto),
                )
        })
    })
}

fn family_toggle(p: &Pal, sr: &SessionRow, view: SubagentView) -> El {
    let key = sr.session.key.clone();
    let action = if view.folded() { "Unterhaltungen ausklappen" } else { "Unterhaltungen einklappen" };
    let label = action.to_owned();
    let open = !view.folded();
    row().key(format!("nav-sub-toggle-{}", sr.uid()))
        .role("button")
        .label(label.clone())
        .help(label)
        .expanded(!view.folded())
        .focusable(true)
        .focus_inset(p)
        .size(16.0, 16.0).center()
        .radius(4.0)
        .hover(p.layer2)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            tx.instant();
            super::subagents::set_family(s, &key, !open);
        })
        .child(icon(&ic::CHEVRON_DOWN, 14.0).color(p.icon_muted)
            .icon_rotation(if view.folded() { -std::f32::consts::FRAC_PI_2 } else { 0.0 })
            .mirror_in_rtl())
}

/// Personal patch: the row that gathers a session's subagents: how many, a chevron, and at the
/// row's end the most urgent state among them.
fn render_subagent_more(p: &Pal, more: &SubagentMore) -> El {
    let mut depth_buf = [0u8; 20];
    let depth = format_u64(more.depth as u64, &mut depth_buf);
    let ver = {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        (
            (p.theme, p.generation, p.dark, p.forced, p.readable, opencode_ui::readability::stamp()),
            opencode_i18n::locale().id(),
            session_view::scroller::device_scale().to_bits(),
            (more.parent_key.as_str(), more.parent_uid.as_str(), more.count, more.status, more.depth, more.expanded, more.rails),
        )
            .hash(&mut h);
        h.finish()
    };
    with_stack_key_parts(&["nav-sub-more-wrap-", more.parent_uid.as_str(), "-", depth], |wrap_key| {
        rune::memo(wrap_key, ver, || {
            let start = tree_start(more.depth);
            let label = match more.count {
                1 => "1 Unteragent".to_owned(),
                n => format!("{n} Unteragenten"),
            };
            let state = match more.status {
                Status::Working => Some("Arbeitet"),
                Status::Approval => Some("Genehmigung"),
                Status::Question => Some("Eingabe"),
                Status::Failed => Some("Fehlgeschlagen"),
                _ => None,
            };
            let btn_key = more.element_key();
            let parent_key = more.parent_key.clone();
            let open = !more.expanded;
            el().key(wrap_key).w_full()
                .child(
                    row().key(btn_key).role("button").label(label.clone()).expanded(more.expanded)
                        .w_full().h(28.0).pl(start).pr(8.0).center_y().radius(6.0).hover(p.hover).focus_inset(p)
                        .on_press(move |s: &mut App, tx: &mut Tx| {
                            tx.instant();
                            super::subagents::set_subagents(s, &parent_key, open);
                        })
                        .gap(4.0)
                        // Smaller and weaker than any title above it.
                        .child(text(label).font(SUB_META).color(p.faint).opacity(0.75).shrink().min_w(0.0).truncate())
                        .child(el().size(16.0, 16.0).center().child(icon(&ic::CHEVRON_DOWN, 14.0).color(p.icon_muted)
                            .icon_rotation(if more.expanded { 0.0 } else { -std::f32::consts::FRAC_PI_2 })
                            .mirror_in_rtl()))
                        .child(el().grow(1.0).min_w(0.0))
                        .children(status_mark(p, more.status).zip(state).map(|(mark, word)| items::end_mark(mark).key("own-status").help(word.to_owned()))),
                )
                .children(tree_guides(p, more.depth, more.rails, 14.0))
        })
    })
}

/// Personal patch: Recent's session row. A top-level row has a head line (the folder's letters,
/// then the session's section, else its own project, else the folder, tags for a fork and a
/// worktree, and its state in words) above its title, with the marks of its recent models at the
/// title's end. A nested row is one line and hangs on a tree line.
#[allow(clippy::too_many_arguments)]
fn render_session_row(
    s: &App,
    p: &Pal,
    sr: &SessionRow,
    selected: bool,
    _next_depth: Option<usize>,
    pos: usize,
    size: usize,
    _shown: Shown,
    _servers: &[NavServer],
    under_project: bool,
    under_server: bool,
    actions: &[RowAction],
) -> El {
    let info = &sr.session;
    let target_mark = Target::on(&info.server, &info.id, Spot::Row);
    let marked = s.kernel.slots.get(&crate::session_menu::MENUS).on.as_ref() == Some(&target_mark);
    let muted = crate::session_menu::preferences::muted(&info.server, &info.id);
    let has_draft = crate::view::sidebar::pins::session_has_draft(s, &info.server, &info.id, selected);
    let multi_selected = with_prefixed_key("nav:", &sr.session.key, |sel_key| {
        crate::view::sidebar::selection::is_selected(s, sel_key)
    });
    let hover_none = session_view::style::hover_none();
    let head = sr.depth == 0;
    let head_label: Option<String> = head.then(|| {
        let nav = super::state(s);
        crate::tabs::sections::state(s).doc.section_of(&info.uid).map(|sec| sec.name.clone())
            .or_else(|| nav.own_projects.of(&info.key).map(str::to_owned))
            .unwrap_or_else(|| info.project_name.to_string())
    });
    let head_provider = (head && info.server == *crate::servers::runtime::active(s))
        .then(|| recent_marks(s, &info.id));
    let fork = info.title.starts_with(super::forks::MARK);
    // Personal patch: the list is in groups under projects, a person's sections or own projects.
    let grouped = under_project
        || !crate::tabs::sections::state(s).doc.sections.is_empty()
        || super::state(s).own_projects.of(&info.key).is_some();
    let head_fork = head && fork;
    let head_age = (sr.status == Status::Idle).then(|| AgeBucket::of(s.now_minute_ms(), info.shown_at));
    // Read `PIN_DRAG` outside the row's `rune::memo` so the sidebar region subscribes to it; the
    // row's drag offset and lifted flag join `row_ver` so only rows whose place changes rebuild.
    let draggable = sr.pinned && sr.depth == 0 && !sr.archived;
    let (drag_offset, drag_lifted) = if draggable {
        let drag = s.kernel.slots.get(&super::pin_drag::PIN_DRAG);
        (drag.offset(sr.uid()), drag.lifted(sr.uid()))
    } else {
        (0.0, false)
    };
    // Personal patch: beside a person's sections, a top-level row drags among them.
    let section_drag = !sr.pinned && sr.depth == 0 && !sr.archived && super::section_drag::on(s);
    let heard = s.session_browser_heard(&info.server, &info.id);
    let row_ver = {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (
            (p.theme, p.generation, p.dark, p.forced, p.readable, opencode_ui::readability::stamp()),
            opencode_i18n::locale().id(),
            session_view::scroller::device_scale().to_bits(),
            hover_none,
            (&*info.key, &*info.uid, info.server.as_str(), info.id.as_str(), info.parent_id.as_deref(), &*info.title),
            (&*info.directory, info.project_id.as_deref(), &*info.project_name, info.worktree.as_deref()),
            (info.running_children, info.status, info.activity, info.archived, info.hidden),
            (sr.status, sr.depth, sr.subagents, sr.pinned, selected, sr.archived, sr.hidden_until_reply, ArchiveAction::for_row(sr)),
            (drag_offset.to_bits(), drag_lifted),
            (pos, size, under_project, under_server, marked, muted, has_draft, multi_selected, heard),
            (actions, head, head_label.as_deref(), head_provider.as_deref(), head_fork, head_age, grouped, section_drag),
        )
            .hash(&mut h);
        h.finish()
    };

    let h = if head { HEAD_HEIGHT } else { 28.0 };
    let row_el = with_prefixed_key("nav-row-", sr.uid(), |row_key| {
        rune::memo(row_key, row_ver, || {
            let title = crate::tabs::tab_title(&info.title);
            let (srv_open, id_open) = (info.server.clone(), info.id.clone());
            let (srv_hover, id_hover) = (info.server.clone(), info.id.clone());
            let (srv_menu, id_menu, archived, pinned, archive_action) = (
                info.server.clone(),
                info.id.clone(),
                sr.archived,
                sr.pinned,
                ArchiveAction::for_row(sr),
            );
            let uid_menu = sr.uid().to_owned();
            let act_menu = info.activity;
            let act_count = visible_action_count(&ActionRow::of(sr), actions);
            let end_clear = (actions_clear(act_count) - STATUS_OVERHANG).max(0.0);
            let always_show_actions = act_count > 0 && (marked || hover_none);
            let hover_actions = act_count > 0 && !always_show_actions;
            // The actions end on the row's last column and sit centred on the row's content.
            let lane_h = 16.0;
            let inline = inline_actions(p, sr, actions, always_show_actions, lane_h);
            // Like the old sidebar: the title is in the text colour while current, faint otherwise.
            let highlighted = selected || multi_selected;
            // Personal patch: three strengths. In full while open or waiting for the person,
            // weaker while working, weakest at rest.
            let title_ink = match sr.status {
                _ if sr.archived => p.faint,
                _ if highlighted => p.text,
                Status::Approval | Status::Question | Status::Failed | Status::Unread => p.text,
                Status::Working => p.muted,
                Status::Idle => p.faint,
            };
            let head_help = {
                let mut words = head_label.clone().unwrap_or_default();
                if head_fork { words.push_str(" · Fork"); }
                if info.worktree.is_some() { words.push_str(" · Worktree"); }
                words
            };
            let make_title = || {
                text(if fork { title.trim_start_matches(super::forks::MARK).to_owned() } else { title.clone() })
                    .font(UI_MED)
                    .color(title_ink)
                    .shrink()
                    .min_w(0.0)
                    .truncate()
                    .dir(rune::Direction::Auto)
            };
            let with_draft = |extra: Option<El>| match (has_draft, extra) {
                (true, Some(e)) => Some(row().gap(4.0).center_y().child(el().key("nav-row-draft").size(16.0, 16.0).center().child(crate::view::sidebar::pins::draft_mark(p))).child(e)),
                (true, None) => Some(el().key("nav-row-draft").size(16.0, 16.0).center().child(crate::view::sidebar::pins::draft_mark(p))),
                (false, e) => e,
            };
            let has_status = sr.status != Status::Idle;
            let show_muted = !has_status && muted;
            let age_label = head_age.map(AgeBucket::format);
            let build = || -> El {
                let trailing_mark = with_draft(show_muted.then(|| crate::view::sidebar::pins::muted_mark(p)));
                let (word, ink) = match sr.status {
                    Status::Working => ("Arbeitet", hex_ink(if p.dark { 0xB8936A } else { 0x8B5E3C })),
                    Status::Approval => ("Genehmigung", p.warning),
                    Status::Question => ("Eingabe", p.warning),
                    Status::Failed => ("Fehlgeschlagen", p.danger),
                    Status::Unread => ("Fertig", p.success),
                    Status::Idle => (age_label.as_deref().unwrap_or(""), p.faint),
                };
                // Personal patch: one line. A row shows its state as the mark alone, its word as
                // the mark's help; at rest, its age. Mark and age end on one edge. The folder's
                // letters lead a row only in a list without groups.
                let state = match status_mark(p, sr.status) {
                    Some(mark) => items::end_mark(mark).key("own-status").help(word.to_owned()),
                    None => row().key("own-status").h(16.0).center_y().child(text(word.to_owned()).font(SUB_META).color(ink)),
                };
                let lead = (head && !grouped).then(|| head_tag(p, "own-folder", &folder_initials(&info.project_name), p.muted).help(head_help.clone()));
                // The title and what follows it share one group that takes the room left of the
                // state: the title alone gives way, and no gap stands empty beside the free room.
                let gap = if head { 6.0 } else { 4.0 };
                let named = row().key("own-named").grow(1.0).shrink().min_w(0.0).gap(gap).center_y()
                    .children(lead)
                    .child(if head && grouped { make_title().help(head_help.clone()) } else { make_title() })
                    .children(sr.subagents.map(|v| family_toggle(p, sr, v)))
                    .children(head_provider.as_deref().and_then(|ids| logo_stack(p, ids)));
                row().key(if head { "own-title" } else { "own-child" }).grow(1.0).shrink().min_w(0.0).gap(gap).center_y()
                    .child(named)
                    .children(trailing_mark).child(state)
            };
            let body = if hover_actions {
                hover_swap("body", build(), build(), end_clear)
            } else {
                el().key("body").grow(1.0).shrink().min_w(0.0).child(row().key("rest").w_full().center_y().child(build()))
            };
            let body = body.children(inline);

            let sel_press = format!("nav:{}", sr.session.key);
            let sel_ctx = sel_press.clone();
            let uid_press = sr.uid().to_owned();
            let row_el = row()
                .key(row_key.to_owned())
                .role("button")
                .label(title.clone())
                .focus_selected(selected)
                .position_in_set(pos, size)
                .w_full()
                .min_h(h)
                .pl(tree_start(sr.depth))
                .pr(ROW_END_PAD + if always_show_actions { end_clear } else { 0.0 })
                .center_y()
                .radius(6.0)
                .focus_inset(p)
                .hover_group_focus()
                .fill(if highlighted || marked { p.pressed } else { Color::TRANSPARENT })
                .hover(if highlighted { p.pressed } else { p.hover })
                .press(p.pressed)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if draggable && super::pin_drag::take_press(s, &uid_press) {
                        return;
                    }
                    if section_drag && super::section_drag::take_press(s, &uid_press) {
                        return;
                    }
                    if crate::view::sidebar::selection::handle_press(s, &sel_press, tx) {
                        return;
                    }
                    // Opening a hidden session shows it again, as opening it from search does.
                    if archive_action == ArchiveAction::ShowAgain {
                        super::hide::unhide(s, &srv_open, &id_open);
                    }
                    use crate::session_menu::SessionMenuHost as _;
                    s.open_session(&srv_open, &id_open, tx);
                })
                .on_hover_change(move |s: &mut App, inside, tx: &mut Tx| {
                    tx.live_only();
                    if srv_hover == *crate::servers::runtime::active(s) {
                        s.hover_prefetch(&id_hover, inside, tx);
                    }
                })
                .on_secondary_press(move |s: &mut App, press, tx| {
                    if crate::view::sidebar::selection::handle_context_menu(s, &sel_ctx, press, tx) {
                        return;
                    }
                    open_session_menu(s, &srv_menu, &id_menu, &uid_menu, act_menu, pinned, archived, archive_action, press, tx);
                })
                .child(body)
                .children(heard.map(|tab| crate::view::sidebar::pins::speaker_mark(p, tab)));
            let row_el = if draggable { pinned_drag(row_el, sr.uid(), drag_offset, drag_lifted) } else { row_el };
            let row_el = if section_drag { super::section_drag::attach(row_el, sr.uid()) } else { row_el };
            if muted || has_draft {
                let tab_status = match sr.status {
                    Status::Working => Some(rune_kit::shell::TabItemStatus::Busy),
                    Status::Approval | Status::Question => Some(rune_kit::shell::TabItemStatus::Attention),
                    Status::Failed => Some(rune_kit::shell::TabItemStatus::Failed),
                    Status::Unread => Some(rune_kit::shell::TabItemStatus::Unread),
                    Status::Idle => None,
                };
                row_el.description(crate::view::sidebar::pins::row_description(tab_status, muted, has_draft))
            } else {
                row_el
            }
        })
    });

    // Personal patch: nested rows hang on tree lines; a stem would cross the parent's title.
    if sr.depth == 0 {
        return row_el;
    }
    el().w_full().child(row_el).children(tree_guides(p, sr.depth, sr.rails, 14.0))
}

/// A pinned row reorders by dragging (`pin_drag.rs`): it reports where it lays out, follows the
/// pointer above its neighbours while lifted, and steps aside as another passes it.
fn pinned_drag(row_el: El, uid: &str, offset: f32, lifted: bool) -> El {
    let (rect_uid, drag_uid) = (uid.to_owned(), uid.to_owned());
    let row_el = row_el
        .on_layout_tx(move |s: &mut App, rect: [f32; 4], tx: &mut Tx| {
            tx.live_only();
            super::pin_drag::note_rect(s, &rect_uid, rect);
        })
        .on_drag(move |s: &mut App, d: &mut rune::Drag, tx: &mut Tx| super::pin_drag::on_drag(s, &drag_uid, d, tx))
        .offset(0.0, offset);
    if lifted {
        row_el.raise().offset_motion(rune::Anim::INSTANT)
    } else {
        row_el.offset_motion(GLIDE)
    }
}

/// Quantized age bucket for a row's relative timestamp ("now", "5m", "2h", "3d", "2w", "4mo",
/// "1y"). Depends solely on the floor-minute delta `(now - then).div_euclid(60_000)`; formatted with
/// the active locale inside `rune::memo` so memo hits allocate nothing and stay invariant across
/// minute ticks that format to the same label.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AgeBucket {
    Now,
    Minutes(i64),
    Hours(i64),
    Days(i64),
    Weeks(i64),
    Months(i64),
    Years(i64),
}

impl AgeBucket {
    #[inline]
    pub(crate) fn of(now: i64, then: i64) -> Self {
        let m = (now - then).div_euclid(60_000);
        let (h, d) = (m.div_euclid(60), m.div_euclid(1_440));
        if m < 1 {
            Self::Now
        } else if m < 60 {
            Self::Minutes(m)
        } else if h < 24 {
            Self::Hours(h)
        } else if d < 7 {
            Self::Days(d)
        } else if d < 35 {
            Self::Weeks(d / 7)
        } else if d / 30 < 12 {
            Self::Months(d / 30)
        } else {
            Self::Years((d / 365).max(1))
        }
    }

    /// Formats the bucket with no "ago": "now", then "5m", "2h", "3d", "2w", "4mo", "1y".
    pub(crate) fn format(self) -> String {
        match self {
            Self::Now => t!("rune.navigation.age.now").into(),
            Self::Minutes(count) => t!("rune.navigation.age.minutes", count = count),
            Self::Hours(count) => t!("rune.navigation.age.hours", count = count),
            Self::Days(count) => t!("rune.navigation.age.days", count = count),
            Self::Weeks(count) => t!("rune.navigation.age.weeks", count = count),
            Self::Months(count) => t!("rune.navigation.age.months", count = count),
            Self::Years(count) => t!("rune.navigation.age.years", count = count),
        }
    }
}
