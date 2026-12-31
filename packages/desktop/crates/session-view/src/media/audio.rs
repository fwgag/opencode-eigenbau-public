//! Click-to-load inline audio players for reply and turn media galleries
//! (`opencode#68464`). No audio file ever loads into OS decoders without a user click:
//! the control exposes the sanitized path through its tooltip and accessible label;
//! clicking Play verifies the target through `TimelineHost::load_reply_media` and starts
//! `rune::Player`.

use std::cell::Cell;

use opencode_kit::path::basename;
use rune::{El, Player, TextStyle, Tx, WakeKey, el, icon, row, text};

use super::{ClipFace, ClipKey, ClipSlots, PAUSE_ICON, PLAY_ICON, ReplyMediaLoad, format_clock, toggle_player};
use crate::TimelineHost;
use crate::focus::FocusExt as _;
use crate::palette::Pal;
use crate::style::UI_SMALL;

const MAX_BAR_W: f32 = 576.0;
const BAR_H: f32 = 36.0;
const TIME_W: f32 = 100.0;
const TIME_FONT: TextStyle = TextStyle::new(11.0, 440.0).lh(16.0);
/// Replaceable, cancellable per-window wake key (`b"aud_pll0"`, LSB `0`) for 4 Hz active
/// audio-clip playback polls.
const AUDIO_POLL_WAKE_KEY: WakeKey = WakeKey::new(0x6175_645f_706c_6c30);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Presentation {
    face: ClipFace,
    second: u64,
    total: Option<u64>,
}

struct AudioClip {
    player: Player,
    reported: Cell<Option<Presentation>>,
}

impl AudioClip {
    fn presentation(&self) -> Presentation {
        Presentation {
            face: ClipFace::of(&self.player),
            second: self.player.time().max(0.0) as u64,
            total: self.player.duration().filter(|d| d.is_finite() && *d > 0.0).map(|d| d as u64),
        }
    }

    fn presentation_changed(&self) -> bool {
        let next = self.presentation();
        self.reported.replace(Some(next)) != Some(next)
    }
}

#[derive(Default)]
pub(crate) struct AudioClips {
    slots: ClipSlots<AudioClip>,
    poll_wake_armed: Cell<bool>,
}

impl AudioClips {
    pub(crate) fn slots_bytes(&self) -> usize {
        self.slots.estimated_bytes()
    }

    pub(crate) fn version(&self) -> u64 {
        self.slots.version()
    }

    /// Pauses any playing audio clips owned by galleries whose key starts with `key_prefix`.
    pub(crate) fn pause_prefix(&self, session: Option<&str>, key_prefix: &str) {
        self.slots.pause_prefix(session, key_prefix, |c| &c.player);
    }

    pub(crate) fn finish_loading(&self, key: &super::ClipKey, token: u64, href: String, source: Option<String>) -> bool {
        self.slots.finish_loading(key, token, href, source)
    }

    pub(crate) fn has_active_work(&self) -> bool {
        self.poll_wake_armed.get() || self.slots.any_active(|c| c.player.is_playing())
    }

    pub(crate) fn poll(&self, active: Option<&str>, tx: &mut Tx) -> bool {
        let mut any_playing = false;
        let changed = self.slots.poll_slots(active, |c| &c.player, |is_active, c| {
            if is_active && c.player.is_playing() {
                any_playing = true;
            }
            c.presentation_changed()
        });
        match any_playing.then(|| tx.clock() + 0.25).filter(|d| d.is_finite()) {
            Some(due) => {
                self.poll_wake_armed.set(true);
                tx.wake_at_key(AUDIO_POLL_WAKE_KEY, due);
            }
            None if self.poll_wake_armed.replace(false) => tx.cancel_wake(AUDIO_POLL_WAKE_KEY),
            None => {}
        }
        changed
    }

    fn cancel_wake_if_idle(&self, tx: &mut Tx) {
        if !self.slots.any_active(|c| c.player.is_playing()) && self.poll_wake_armed.replace(false) {
            tx.cancel_wake(AUDIO_POLL_WAKE_KEY);
        }
    }

    #[inline(never)]
    fn view_inner(&self, s: &dyn ops::AudioOps, p: &Pal, a: AudioViewArgs<'_>) -> El {
        let (key, resolved) = s.resolve(self, &a);
        let name = basename(a.path).to_owned();
        // Personal patch: keep the same bar and focus target from the first click through playback.
        let (pres, play_btn) = if let Some(clip) = resolved {
            let pres = clip.presentation();
            if pres.face == ClipFace::Failed {
                return s.failed_button(p, format!("audio-failed-{}", a.index), a.path.to_owned(), &name, clip);
            }
            let action = if pres.face == ClipFace::Playing { Control::Pause } else { Control::Play };
            (pres, s.wire_toggle(toggle_button_face(p, &a, action), clip))
        } else {
            let action = if self.slots.is_loading(&key, a.path) { Control::Loading } else { Control::Play };
            let btn = toggle_button_face(p, &a, action);
            let pres = Presentation { face: ClipFace::Paused, second: 0, total: None };
            (pres, s.wire_load(btn, key, a.path.to_owned(), a.folder_hint.map(str::to_owned), a.lookup))
        };
        audio_bar(p, a.index, name, pres, play_btn)
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn view<S: TimelineHost>(
        &self, s: &S, p: &Pal, session: &str, gallery_key: &str, index: usize,
        display_path: &str, path: &str, folder_hint: Option<&str>, lookup: bool,
    ) -> El {
        self.view_inner(s, p, AudioViewArgs { session, gallery_key, index, display_path, path, folder_hint, lookup })
    }
}

struct AudioViewArgs<'a> {
    session: &'a str,
    gallery_key: &'a str,
    index: usize,
    display_path: &'a str,
    path: &'a str,
    folder_hint: Option<&'a str>,
    lookup: bool,
}

mod ops {
    use std::cell::Cell;
    use std::rc::Rc;

    use rune::{El, Tx};

    use super::{AudioClip, AudioClips, AudioViewArgs, on_load, on_toggle};
    use crate::TimelineHost;
    use crate::media::{ClipFace, ClipKey, ClipKind, ReplyMediaLoad, failed_clip_button};
    use crate::palette::Pal;

    pub(super) trait AudioOps: 'static {
        fn resolve(&self, clips: &AudioClips, a: &AudioViewArgs<'_>) -> (ClipKey, Option<Rc<AudioClip>>);
        fn failed_button(&self, p: &Pal, key: String, target: String, name: &str, clip: Rc<AudioClip>) -> El;
        fn wire_toggle(&self, btn: El, clip: Rc<AudioClip>) -> El;
        fn wire_load(&self, btn: El, key: ClipKey, path: String, folder: Option<String>, lookup: bool) -> El;
        fn invalidate_audio(&mut self);
        fn cancel_idle_audio_wake(&self, tx: &mut Tx);
        fn begin_loading(&mut self, key: ClipKey, path: String) -> Option<u64>;
        fn load_reply_media(&mut self, key: &ClipKey, token: u64, path: &str, folder: Option<&str>, lookup: bool, tx: &mut Tx) -> ReplyMediaLoad;
        fn finish_loading(&mut self, key: &ClipKey, token: u64, path: String, source: Option<String>);
    }

    const _: Option<&dyn AudioOps> = None;

    impl<S: TimelineHost> AudioOps for S {
        fn resolve(&self, clips: &AudioClips, a: &AudioViewArgs<'_>) -> (ClipKey, Option<Rc<AudioClip>>) {
            clips.slots.resolve_player(self, a.session, a.gallery_key, a.index, a.path, ClipKind::Audio, |player| AudioClip {
                player,
                reported: Cell::default(),
            })
        }
        fn failed_button(&self, p: &Pal, key: String, target: String, name: &str, clip: Rc<AudioClip>) -> El {
            failed_clip_button::<S>(p, key, target, name, true, move || ClipFace::of(&clip.player) == ClipFace::Failed)
        }
        fn wire_toggle(&self, btn: El, clip: Rc<AudioClip>) -> El {
            btn.on_press(move |s: &mut S, tx: &mut Tx| on_toggle(s, &clip, tx))
        }
        fn wire_load(&self, btn: El, key: ClipKey, path: String, folder: Option<String>, lookup: bool) -> El {
            btn.on_press(move |s: &mut S, tx: &mut Tx| on_load(s, &key, &path, folder.as_deref(), lookup, tx))
        }
        fn invalidate_audio(&mut self) { <S as TimelineHost>::media_store_mut(self).audio.slots.invalidate(); }
        fn cancel_idle_audio_wake(&self, tx: &mut Tx) {
            <S as TimelineHost>::media_store(self).audio.cancel_wake_if_idle(tx);
        }
        fn begin_loading(&mut self, key: ClipKey, path: String) -> Option<u64> {
            <S as TimelineHost>::media_store_mut(self).audio.slots.begin_loading(key, path)
        }
        fn load_reply_media(&mut self, key: &ClipKey, token: u64, path: &str, folder: Option<&str>, lookup: bool, tx: &mut Tx) -> ReplyMediaLoad {
            <S as TimelineHost>::load_reply_media(self, ClipKind::Audio, key, token, path, folder, lookup, tx)
        }
        fn finish_loading(&mut self, key: &ClipKey, token: u64, path: String, source: Option<String>) {
            <S as TimelineHost>::media_store_mut(self).audio.slots.finish_loading(key, token, path, source);
        }
    }
}

#[inline(never)]
fn on_toggle(s: &mut dyn ops::AudioOps, clip: &AudioClip, tx: &mut Tx) {
    toggle_player(&clip.player);
    if clip.presentation_changed() {
        s.invalidate_audio();
    }
    if !clip.player.is_playing() {
        s.cancel_idle_audio_wake(tx);
    }
    tx.instant();
}

#[inline(never)]
fn on_load(s: &mut dyn ops::AudioOps, key: &ClipKey, path: &str, folder: Option<&str>, lookup: bool, tx: &mut Tx) {
    let Some(token) = s.begin_loading(key.clone(), path.to_owned()) else {
        tx.live_only();
        return;
    };
    let source = match s.load_reply_media(key, token, path, folder, lookup, tx) {
        ReplyMediaLoad::Ready(verified) => Some(Some(verified)),
        ReplyMediaLoad::Pending => None,
        ReplyMediaLoad::Failed => Some(None),
    };
    if let Some(source) = source {
        s.finish_loading(key, token, path.to_owned(), source);
    }
    tx.instant();
}

enum Control {
    Play,
    Loading,
    Pause,
}

#[inline(never)]
fn toggle_button_face(p: &Pal, a: &AudioViewArgs<'_>, control: Control) -> El {
    let (action, glyph) = match control {
        Control::Play => (opencode_i18n::t!("lab.play"), icon(&PLAY_ICON, 14.0).color(p.text)),
        Control::Loading => (
            opencode_i18n::t!("lab.play"),
            rune_kit::Loader::new().size(14.0).color(p.text).build(&crate::palette::kit(p)),
        ),
        Control::Pause => (opencode_i18n::t!("lab.pause"), icon(&PAUSE_ICON, 14.0).color(p.text)),
    };
    el().key(format!("audio-play-{}", a.index))
        .size(26.0, 26.0)
        .center()
        .radius(6.0)
        .hover(p.hover)
        .press(p.pressed)
        .role("button")
        .focusable(true)
        .focus_default(p)
        .label(format!("{action}: {}", a.display_path))
        .help(a.display_path.to_owned())
        .child(glyph)
}

#[inline(never)]
fn audio_bar(p: &Pal, index: usize, name: String, pres: Presentation, play_btn: El) -> El {
    let time_label = match pres.total {
        Some(total) => format!("{} / {}", format_clock(pres.second), format_clock(total)),
        None => format_clock(pres.second),
    };
    let frac = pres
        .total
        .filter(|&d| d > 0)
        .map_or(0.0, |d| (pres.second as f32 / d as f32).clamp(0.0, 1.0));
    let track = el()
        .key("track")
        .w(0.0)
        .grow(1.0)
        .min_w(48.0)
        .h(4.0)
        .radius(2.0)
        .fill(p.border_muted)
        .child(el().key("fill").h(4.0).w_frac(frac).radius(2.0).fill(p.text));
    row()
        .key(format!("audio-bar-{index}"))
        .w_full()
        .max_w(MAX_BAR_W)
        .h(BAR_H)
        .px(8.0)
        .gap(8.0)
        .radius(8.0)
        .fill(p.layer2)
        .border(1.0, p.border_muted)
        .center_y()
        .label(name.clone())
        .child(play_btn)
        .child(
            text(name)
                .font(UI_SMALL)
                .color(p.text)
                .shrink()
                .min_w(0.0)
                .max_w(160.0)
                .truncate_fade(),
        )
        .child(track)
        .child(
            row().key("time-slot").w(TIME_W).justify_end().center_y()
                .child(text(time_label).font(TIME_FONT.features("'tnum' 1")).color(p.muted)),
        )
}
