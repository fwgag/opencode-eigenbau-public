//! Memoized composer toolbar rows (`composer-toolbar-items` and `composer-toolbar-trailing`) and
//! narrow fold layout.
//!
//! Cached in their own `rune::region_with` regions so plain typing (characters 2..N, backspace,
//! cursor moves, multiline auto-grow) hits cache and reuses the flattened toolbar slices without
//! re-cloning model selections, re-measuring labels via `narrow::text_w`, or rebuilding pickers.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use opencode_i18n::t;

use super::super::narrow::{self, Agent};
use super::super::*;
use super::picker_trigger;

/// Pre-resolved toolbar model/agent metadata shared across `trailing()`, `items()`,
/// `fold_for_mic()`, and `items_inner()` within one composer build so `s.selection()`,
/// `SharedModels::find_key`, and `narrow::text_w` shaping run once instead of twice.
struct ToolbarModelMeta {
    selected: crate::pickers::Selection,
    presets: bool,
    show_agent: bool,
    has_effort: bool,
    badge_stamp: Option<(bool, Option<u64>)>,
    measured: OnceCell<ToolbarMeasured>,
}

struct ToolbarMeasured {
    agent: Option<String>,
    model_name: String,
    current: String,
    model_w: f32,
    preset_effort: Option<String>,
    inline_fast: bool,
    agent_w: Option<f32>,
}

const GAP: f32 = 6.0;
const BOLT: f32 = 13.0;

fn fast_speed(speed: &str) -> bool {
    speed.eq_ignore_ascii_case("fast") || speed.eq_ignore_ascii_case("ultrafast")
}

fn active_fast(id: &str, speed: Option<&str>) -> bool {
    speed.map_or_else(|| id.ends_with("-fast") || id.ends_with("-ultrafast"), fast_speed)
}

fn short_name(name: &str, fast: bool) -> String {
    let name = name.trim();
    let name = if fast && let Some((base, suffix)) = name.rsplit_once([' ', '-']) && fast_speed(suffix) {
        base
    } else {
        name
    };
    if let Some((prefix, rest)) = name.split_once([' ', '-'])
        && (prefix.eq_ignore_ascii_case("gpt") || prefix.eq_ignore_ascii_case("claude"))
        && !rest.trim().is_empty()
    {
        return rest.split([' ', '-']).filter(|s| !s.is_empty()).map(model::capitalize).collect::<Vec<_>>().join(" ");
    }
    name.to_owned()
}

fn bolt(p: &Pal) -> El {
    icon(&session_view::activity::tiles::BOLT_SF_F_14, BOLT).color(p.muted).a11y_hidden()
}

struct PendingToolbarMeta {
    app: usize,
    scope: Cow<'static, str>,
    meta: Rc<ToolbarModelMeta>,
}

thread_local! {
    /// One-shot handoff from `trailing()` to `items()` inside the same synchronous
    /// `session_view::composer::view` build (same `&App`, same `scope`, same `ReadScope`).
    static PENDING_META: RefCell<Option<PendingToolbarMeta>> = const { RefCell::new(None) };
}

/// Caches whether `catalog.models` contains any duplicate `provider:id` keys (including colon
/// collisions like `("a:b", "c")` vs `("a", "b:c")`) per `(Tracked::id, Tracked::version)` so
/// `has_effort` uses O(log N) exact-pair lookup when keys are unique and preserves exact
/// first-match linear scan semantics whenever duplicate keys exist.
fn catalog_has_duplicate_keys(s: &App, models: &[opencode_kit::model::Model]) -> bool {
    const CAP: usize = 4;
    thread_local! {
        static CACHE: RefCell<std::collections::VecDeque<(u64, u64, bool)>> =
            const { RefCell::new(std::collections::VecDeque::new()) };
    }
    let cid = rune::Tracked::id(&s.composer_ext.pickers.catalog);
    let ver = rune::Tracked::version(&s.composer_ext.pickers.catalog);
    CACHE.with_borrow_mut(|entries| {
        if let Some((_, _, has_dups)) = entries.iter().find(|(id, v, _)| *id == cid && *v == ver) {
            return *has_dups;
        }
        let mut seen = rustc_hash::FxHashSet::with_capacity_and_hasher(models.len(), Default::default());
        let has_dups = models.iter().any(|m| !seen.insert(m.key.as_ref()));
        if let Some(pos) = entries.iter().position(|(id, _, _)| *id == cid) {
            entries[pos] = (cid, ver, has_dups);
        } else {
            if entries.len() >= CAP {
                entries.pop_front();
            }
            entries.push_back((cid, ver, has_dups));
        }
        has_dups
    })
}

impl ToolbarModelMeta {
    fn resolve(s: &App) -> Self {
        let selected = s.selection();
        let presets = s.picker_model_presets();
        let show_agent = s.picker_show_agent();
        let (has_effort, badge_stamp) = if presets {
            (false, None)
        } else {
            let catalog = &*s.composer_ext.pickers.catalog;
            let provider = selected.model.provider.as_str();
            let model_id = selected.model.id.as_str();
            let has_dups = catalog_has_duplicate_keys(s, &catalog.models);
            super::super::header::plugins::with_colon_key(provider, model_id, |key| {
                let by_key = catalog.models.find_key(key);
                let exact_model = if has_dups {
                    catalog.models.iter().find(|m| m.id() == model_id && m.provider() == provider)
                } else {
                    by_key.filter(|m| m.id() == model_id && m.provider() == provider)
                };
                let has_effort = exact_model.is_some_and(|m| !m.variants.is_empty());
                let badge_stamp = (!model_id.is_empty())
                    .then(|| {
                        let model = by_key?;
                        let left = (!model.free())
                            .then(|| s.model_budget_left(key).map(f64::to_bits))
                            .flatten();
                        Some((model.free(), left))
                    })
                    .flatten();
                (has_effort, badge_stamp)
            })
        };
        Self {
            selected,
            presets,
            show_agent,
            has_effort,
            badge_stamp,
            measured: OnceCell::new(),
        }
    }

    /// Lazily resolves label strings and pre-measured widths once per toolbar build while keeping
    /// both `"composer-toolbar-trailing"` and `"composer-toolbar-items"` subscribed to `catalog`
    /// and `diag.knobs`.
    fn measured(&self, s: &App) -> &ToolbarMeasured {
        let _ = (&*s.composer_ext.pickers.catalog, &*s.diag.knobs);
        self.measured.get_or_init(|| {
            let model = &self.selected.model;
            let default_effort = model.variant.is_empty() || model.variant == "default";
            let agent = self.show_agent.then(|| model::capitalize(&self.selected.agent));
            let pk = &s.composer_ext.pickers;
            let name = pk.model_name(model);
            let mut current = pk.provider_label(model).map_or_else(|| name.clone(), |v| format!("{v} / {name}"));
            if let Some((label, _)) = resolve_badge(s, model, self.badge_stamp) {
                current.push_str(&format!(" {label}"));
            }
            // The plugin selects a sibling model. Never infer speed from offered options or a saved preference.
            let active = pk.speed_of(&model.key());
            let fast = active_fast(&model.id, active);
            let inline_fast = fast;
            let model_name = short_name(&name, fast);
            let preset_effort = (!default_effort).then(|| model::effort_label(&model.variant));
            let mut model_w = narrow::text_w(&model_name, UI);
            if !model.provider.is_empty() {
                model_w += 16.0 + GAP;
            }
            if let Some(label) = &preset_effort {
                current.push_str(&format!(" {label}"));
                model_w += GAP + narrow::text_w(label, UI);
            }
            if inline_fast {
                if !name.to_ascii_lowercase().ends_with("fast") {
                    current.push_str(if model.id.ends_with("-ultrafast") { " Ultrafast" } else { " Fast" });
                }
                model_w += GAP + BOLT;
            }
            let agent_w = agent.as_deref().map(|name| narrow::text_w(name, UI));
            ToolbarMeasured {
                agent,
                model_name,
                current,
                model_w,
                preset_effort,
                inline_fast,
                agent_w,
            }
        })
    }
}

/// The leading items and spacer (`room`) before the trailing cluster in the bar under the editor,
/// cached inside its own `region_with`.
pub(super) fn items(s: &App, p: &Pal, scope: &str, queues: bool) -> Vec<El> {
    let editing_ready = super::ComposerHost::composer_editing(s) && session_view::composer::ready(s);
    let app_ptr = std::ptr::from_ref(s) as usize;
    let meta = PENDING_META
        .with_borrow_mut(|slot| {
            slot.take()
                .filter(|p| p.app == app_ptr && p.scope.as_ref() == scope)
                .map(|p| p.meta)
        })
        .unwrap_or_else(|| Rc::new(ToolbarModelMeta::resolve(s)));
    let has_queue = queues
        && !editing_ready
        && matches!(
            rune::Tracked::untracked(&s.route),
            Route::Session { id, .. } if !crate::queue::rows(s, id).is_empty()
        );
    let toolbar_slots_ver = crate::plugin_host::ui::slots::slot_surfaces_version(
        s,
        opencode_plugin_spec::SlotName::ComposerToolbar,
    );
    let key = super::super::header::scoped(scope, "composer-toolbar-items");
    let inputs = (
        (p.theme, p.generation, p.dark, p.forced, p.readable, opencode_ui::readability::stamp()),
        opencode_i18n::locale().id(),
        session_view::style::dock_w().to_bits(),
        session_view::scroller::device_scale().to_bits(),
        (session_view::style::hover_none(), session_view::style::touch_controls()),
        (s.narrow(), s.layout.narrow.sm()),
        crate::keymap::overrides::version(),
        crate::speech::listening(s),
        (
            queues,
            editing_ready,
            has_queue,
            meta.has_effort,
            toolbar_slots_ver,
            (toolbar_slots_ver != 0).then(|| crate::plugin_host::composer_surfaces_version(s)),
        ),
        (
            &meta.selected.model,
            &meta.selected.agent,
            meta.show_agent,
            meta.presets,
            meta.badge_stamp,
        ),
    );
    vec![rune::region_with(key.clone(), inputs, || {
        row()
            .key(key)
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .h(28.0)
            .gap(2.0)
            .center_y()
            .children(items_inner(s, p, scope, queues, editing_ready, has_queue, &meta))
    })]
}

/// Trailing toolbar controls placed immediately before `submit-slot` (`exit-shell` and the
/// dictation mic), cached in their own `region_with` and grouped inside `toolbar-trailing` so
/// wide-to-dock launches glide them together with `submit-slot` along the shrinking right edge.
pub(super) fn trailing(s: &App, p: &Pal, scope: &str) -> Vec<El> {
    let meta = Rc::new(ToolbarModelMeta::resolve(s));
    let scope_key = if scope.is_empty() { Cow::Borrowed("") } else { Cow::Owned(scope.to_owned()) };
    PENDING_META.with_borrow_mut(|slot| {
        *slot = Some(PendingToolbarMeta {
            app: std::ptr::from_ref(s) as usize,
            scope: scope_key,
            meta: Rc::clone(&meta),
        });
    });
    let key = super::super::header::scoped(scope, "composer-toolbar-trailing");
    let inputs = (
        (p.theme, p.generation, p.dark, p.forced, p.readable, opencode_ui::readability::stamp()),
        opencode_i18n::locale().id(),
        session_view::style::dock_w().to_bits(),
        session_view::scroller::device_scale().to_bits(),
        (session_view::style::hover_none(), session_view::style::touch_controls()),
        (s.narrow(), s.layout.narrow.sm()),
        crate::keymap::overrides::version(),
        crate::speech::listening(s),
        (
            &meta.selected.model,
            &meta.selected.agent,
            meta.show_agent,
            meta.has_effort,
            meta.presets,
            meta.badge_stamp,
        ),
    );
    vec![rune::region_with(key.clone(), inputs, || {
        row()
            .key(key)
            .h(28.0)
            .center_y()
            .shrink()
            .children(trailing_inner(s, p, scope, &meta))
    })]
}

fn resolve_badge(
    s: &App,
    model: &opencode_kit::model::ModelRef,
    badge_stamp: Option<(bool, Option<u64>)>,
) -> Option<(String, bool)> {
    match badge_stamp {
        Some((true, _)) => Some((t!("model.tag.free").into(), false)),
        Some((false, Some(_))) => super::super::header::plugins::with_colon_key(&model.provider, &model.id, |key| {
            opencode_pickers::view::model_trigger_badge(s, key)
        }),
        _ => None,
    }
}

/// Builds the leading toolbar items and `room` spacer. In a narrow window its pickers fold, a step
/// at a time (`narrow::Toolbar`), so Send never clips (p263).
fn items_inner(
    s: &App,
    p: &Pal,
    scope: &str,
    queues: bool,
    editing_ready: bool,
    has_queue: bool,
    meta: &ToolbarModelMeta,
) -> Vec<El> {
    let m = meta.measured(s);
    let model = &meta.selected.model;
    let has_mic = crate::dictation::toolbar(s, p).is_some();
    let dictating = crate::dictation::is_active(s) || crate::dictation::has_error(s);
    let shell_w = shell_exit_w(s);
    let fold = folds(scope, shell_w, m.agent_w, m.model_w, has_mic, dictating);
    let agent = m.agent.as_deref().and_then(|name| match fold.agent {
        Agent::Name => Some(picker_trigger(s, p, Kind::Agent, name, p.muted, fold.chevrons)),
        Agent::Icon => Some(agent_icon(s, p, name)),
        Agent::Gone => None,
    });
    let hidden = |el: El| crate::add_menu::shell_hidden(s, el);
    let mut out = vec![crate::add_menu::trigger(s, p)];
    out.extend(agent.map(hidden));
    let mut words = row().key("model-label").shrink().min_w(0.0).center_y().gap(GAP);
    if !model.provider.is_empty() {
        words = words.child(crate::shell::navigation::own_logo(p, &model.provider));
    }
    words = words.child(text(m.model_name.clone()).key("model-name").font(UI.lh(20.0)).color(p.text).shrink().truncate_fade());
    if let Some(label) = &m.preset_effort {
        let ink = if p.forced || p.readable { p.muted } else { p.faint };
        words = words.child(text(label.clone()).key("preset-variant").font(UI.lh(20.0)).color(ink));
    }
    if m.inline_fast {
        words = words.child(bolt(p));
    }
    let button = if meta.presets {
        opencode_pickers::presets::view::trigger_with_words(s, p, false, words, &m.current)
    } else {
        opencode_pickers::view::trigger_with_content(s, p, Kind::Model, &m.current, words)
    };
    out.push(hidden(button.shrink().min_w(0.0)));
    let actions = (!s.kernel.slots.get(&crate::add_menu::ADD_MENU).shell())
        .then(|| {
            // An open queued prompt's other delivery steers it, whether or not a turn runs
            // (`editor.tsx:1430-1440`).
            let editing = editing_ready;
            let steer = editing || s.settings.follow_up == crate::settings::FollowUp::Queue;
            (queues || editing)
                .then(|| crate::queue::alternate_hint_for_room::<App>(p, "room", s.layout.narrow.sm(), steer, has_queue))
                .flatten()
        })
        .flatten();
    if !s.kernel.slots.get(&crate::add_menu::ADD_MENU).shell() {
        out.extend(crate::plugin_host::composer_toolbar_slots(s, p, s.layout.narrow.sm()));
    }
    out.push(spacer().key("room").h(28.0).min_w(0.0).justify_end().center_y().children(actions));
    out
}

// The mic and Submit share one trailing cluster, outside the toolbar's 2 pt gaps.
const MIC_GAP: f32 = 6.0;

fn trailing_inner(s: &App, p: &Pal, scope: &str, meta: &ToolbarModelMeta) -> Vec<El> {
    let shell = s.kernel.slots.get(&crate::add_menu::ADD_MENU).shell();
    let mic = crate::dictation::toolbar(s, p);
    let dictating = crate::dictation::is_active(s) || crate::dictation::has_error(s);
    let mut out = Vec::new();
    // Shell mode keeps Exit 12 pt before Send (`me-3`: 10 pt + 2 pt toolbar gap), unless a
    // dictation also runs beside it (`editor.tsx:491-528`).
    if shell {
        out.push(crate::add_menu::exit_shell_button(p, s.layout.narrow.sm()).mr(12.0));
    }
    if let Some(m) = mic {
        let show_mic = dictating || (!shell && fold_for_mic(s, scope, dictating, meta).mic);
        if show_mic {
            out.push(m.mr(MIC_GAP));
        }
    }
    out
}

fn fold_for_mic(s: &App, scope: &str, dictating: bool, meta: &ToolbarModelMeta) -> narrow::Toolbar {
    let m = meta.measured(s);
    let shell_w = shell_exit_w(s);
    folds(scope, shell_w, m.agent_w, m.model_w, true, dictating)
}

fn shell_exit_w(s: &App) -> Option<f32> {
    s.kernel.slots.get(&crate::add_menu::ADD_MENU).shell().then(|| {
        // Exit and its keys (from 640 wide), 6 in and 6 apart, and 10 before Send.
        let keys = if s.layout.narrow.sm() { 6.0 + narrow::text_w(t!("common.key.esc"), UI_SMALL) + 8.0 } else { 0.0 };
        narrow::text_w(t!("ui.promptInput.exitShell"), UI_MED) + keys + 12.0 + 10.0
    })
}

/// How far the toolbar folds to fit the width the composer had at the last layout.
#[allow(clippy::too_many_arguments)]
fn folds(
    scope: &str,
    shell_w: Option<f32>,
    agent_w: Option<f32>,
    model_w: f32,
    mic: bool,
    dictating: bool,
) -> narrow::Toolbar {
    // A ghost button: 11 in, then the chevron 4 after the label and 7 from the end, or 11.
    let chip = |text_w: f32, chevron: bool| 11.0 + text_w + if chevron { 27.0 } else { 11.0 };
    let need = |k: usize| {
        let t = narrow::Toolbar::after(k);
        let picker_chev = t.chevrons;
        // The add button and its 2 pt margin, the room, and Send.
        let (mut sum, mut count) = (30.0 + 0.0 + 28.0_f32, 3usize);
        if mic && (dictating || (shell_w.is_none() && t.mic)) {
            sum += 28.0 + MIC_GAP;
        }
        let mut push = |w: f32| {
            sum += w;
            count += 1;
        };
        if let Some(w) = shell_w {
            push(w);
        }
        match (agent_w, t.agent) {
            (Some(w), Agent::Name) => push(chip(w, picker_chev)),
            (Some(_), Agent::Icon) => push(28.0),
            _ => {}
        }
        let whole = chip(model_w, false);
        push(if t.model_whole { whole } else { whole.min(narrow::MODEL_FLOOR) });
        sum + 2.0 * (count - 1) as f32
    };
    // Compare against the 7 fold thresholds inside `layout_with` so continuous pane-resize drags
    // return an unchanged step `0..=6` instead of a raw width, avoiding per-pixel `composer-dock`
    // invalidations and extra Rune layout-convergence view passes (`PASSES = 2`).
    let needs: [f32; narrow::Toolbar::FOLDS + 1] = std::array::from_fn(need);
    let step = rune::memo::layout_with(&super::super::header::scoped(scope, "composer"), move |r| {
        narrow::steps(Some(r[2] - 16.0), narrow::Toolbar::FOLDS, |k| needs[k])
    })
    .unwrap_or(0);
    narrow::Toolbar::after(step)
}

fn agent_icon(s: &App, p: &Pal, name: &str) -> El {
    opencode_pickers::view::agent_icon(s, p, name)
}

#[cfg(test)]
mod tests {
    use super::{active_fast, short_name};

    #[test]
    fn compact_model_names() {
        assert_eq!(short_name("GPT-6.3-Astra", false), "6.3 Astra");
        assert_eq!(short_name("GPT-6.3 Astra Fast", true), "6.3 Astra");
        assert_eq!(short_name("Claude Sonnet 5.5", false), "Sonnet 5.5");
        assert_eq!(short_name("Other Fast", false), "Other Fast");
    }

    #[test]
    fn only_selected_speed_lights_the_bolt() {
        assert!(!active_fast("gpt-6.3-astra", None));
        assert!(active_fast("gpt-6.3-astra-fast", None));
        assert!(active_fast("gpt-6.2-astra-ultrafast", None));
        assert!(active_fast("alias", Some("fast")));
        assert!(!active_fast("alias-fast", Some("standard")));
    }
}
