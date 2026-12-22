//! One picture, one floating controller. The file viewer's visibility machine handles
//! motion over the movie; Rune's hover group keeps the controller up under the hand or
//! keyboard focus, without a timer or Tab stop for each individual button.
use std::rc::Rc;

use opencode_ui::video_overlay::{Event, speed};
use rune::{Align, Color, El, Icon, SurfaceFit, TextStyle, Tx, el, icon, row, text};

use super::{Clip, seek};
use crate::media::{format_clock, toggle_player};
use crate::{TimelineHost, palette::Pal, style::{INSTANT, UI_SMALL}};

/// Personal patch: the controls lie on the picture itself, over a soft shade along its lower
/// edge: a thin line to seek on, and under it one row of play, sound and the time, then the speed
/// and full screen.
const HUD_HEIGHT: f32 = 84.0;
const ROW: f32 = 30.0;
/// Auto-hide fade-out for the floating video transport once pointer activity settles.
const HUD_HIDE: rune::Anim = rune::Anim::new(rune::Curve::tween(0.15, rune::Easing::EASE));
const CLOCK: TextStyle = TextStyle::new(12.0, 550.0).lh(16.0);
const PLAY: Icon = Icon { name: "movie-play", view: 20.0, body: r#"<path d="M6 3.8v12.4c0 .8.9 1.3 1.6.9l9.6-6.2c.6-.4.6-1.4 0-1.8L7.6 2.9C6.9 2.5 6 3 6 3.8z" fill="currentColor"/>"# };
const PAUSE: Icon = Icon { name: "movie-pause", view: 20.0, body: r#"<rect x="4.6" y="3" width="3.9" height="14" rx="1.2" fill="currentColor"/><rect x="11.5" y="3" width="3.9" height="14" rx="1.2" fill="currentColor"/>"# };
const SOUND: Icon = Icon { name: "movie-sound", view: 20.0, body: r#"<path d="M3 7.5v5c0 .6.4 1 1 1h2.4l3.9 3.2c.6.5 1.7.1 1.7-.8V4.1c0-.9-1.1-1.3-1.7-.8L6.4 6.5H4c-.6 0-1 .4-1 1z" fill="currentColor"/><path d="M14.2 7a4.2 4.2 0 0 1 0 6M16.4 4.9a7.2 7.2 0 0 1 0 10.2" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linecap="round"/>"# };
const MUTED: Icon = Icon { name: "movie-muted", view: 20.0, body: r#"<path d="M3 7.5v5c0 .6.4 1 1 1h2.4l3.9 3.2c.6.5 1.7.1 1.7-.8V4.1c0-.9-1.1-1.3-1.7-.8L6.4 6.5H4c-.6 0-1 .4-1 1z" fill="currentColor"/><path d="M14.4 7.9l3.6 4.2M18 7.9l-3.6 4.2" stroke="currentColor" stroke-width="1.6" fill="none" stroke-linecap="round"/>"# };
const EXPAND: Icon = Icon { name: "movie-expand", view: 20.0, body: r#"<path d="M3.5 8V4.5a1 1 0 0 1 1-1H8M12 3.5h3.5a1 1 0 0 1 1 1V8M16.5 12v3.5a1 1 0 0 1-1 1H12M8 16.5H4.5a1 1 0 0 1-1-1V12" stroke="currentColor" stroke-width="1.7" fill="none" stroke-linecap="round"/>"# };

pub(super) fn material(e: El, radius: f32) -> El {
    e.radius(radius).continuous_corners().fill(Color::BLACK.alpha(0.78))
        .box_shadow(Pal::ring_in(Color::WHITE.alpha(0.15)))
}

/// One round control of the row: a white glyph that lights up under the pointer.
fn face(key: &'static str, label: String, glyph: &'static Icon, size: f32) -> El {
    el().key(key).size(ROW, ROW).center().role("button").label(label.clone()).help(label)
        .focusable(true).focus_ring(1.0, -2.0, Color::WHITE.alpha(0.9)).radius(ROW / 2.0)
        .hover(Color::WHITE.alpha(0.14)).press(Color::WHITE.alpha(0.22)).press_scale(0.96)
        .child(icon(glyph, size).color(Color::WHITE))
}

fn expand<S: TimelineHost>(c: &Rc<Clip>, name: &str) -> El {
    let clip = c.clone();
    let name = name.to_owned();
    face("clip-fullscreen", opencode_i18n::t!("plugin.file.view.fullscreen").to_owned(), &EXPAND, 16.0)
        .on_press(move |s: &mut S, tx: &mut Tx| s.fullscreen_reply_video(&name, clip.clone(), tx))
}

/// Sound off and on again. A movie without a sound track greys the button.
fn sound<S: TimelineHost>(c: &Rc<Clip>) -> El {
    let muted = c.player.muted();
    let label = if muted { opencode_i18n::t!("rune.video.unmute") } else { opencode_i18n::t!("rune.video.mute") };
    let clip = c.clone();
    let b = face("clip-sound", label.to_owned(), if muted { &MUTED } else { &SOUND }, 18.0);
    if c.player.has_sound() == Some(false) { return b.disabled(true).opacity(0.35); }
    b.on_press(move |s: &mut S, tx: &mut Tx| {
        clip.player.set_muted(!clip.player.muted());
        clip.refresh(s, tx);
    })
}

fn controls<S: TimelineHost>(c: &Rc<Clip>, name: &str) -> El {
    let playing = c.track.continuing(&c.player);
    let action = if playing { opencode_i18n::t!("lab.pause") } else { opencode_i18n::t!("lab.play") };
    let fit = c.track.fit(&c.player);
    let clip = c.clone();
    let speed = speed::control(c.speed.get(), c.player.rate(), move |s: &mut S, event, tx| {
        clip.speed_event(event);
        clip.observe(Event::Moved { now: tx.clock() }, tx);
        clip.refresh(s, tx);
    });
    let buttons = row().key("buttons").center_y();
    let buttons = if c.speed.get() == speed::State::Choosing {
        // The choices take the row's place, a little taller than it.
        buttons.pin(Some(12.0), None, Some(10.0), Some(3.0)).h(40.0).justify_center().child(speed)
    } else {
        let toggle = c.clone();
        let play = face("transport", format!("{action}: {name}"), if playing { &PAUSE } else { &PLAY }, 18.0)
            .on_press(move |s: &mut S, tx: &mut Tx| {
                toggle_player(&toggle.player);
                toggle.refresh(s, tx);
            });
        // One line, its figures all as wide: the time so far, then the length, dimmed. A narrow
        // picture drops the length first, then the speed.
        let length = c.player.duration().unwrap_or_default();
        let time_w = if length >= 3600.0 { 50.0 } else if length >= 600.0 { 38.0 } else { 30.0 };
        let mut clock = row().key("clock").pl(4.0).gap(4.0).center_y()
            .child(text("0:00").key("time").w(time_w).align(Align::End)
                .font(CLOCK.features("'tnum' 1")).color(Color::WHITE).live_text(&c.track.time));
        if fit == 0 && let Some(d) = c.player.duration() {
            clock.push_child(rune::el::text_fmt(format_args!("/ {}", format_clock(d as u64))).key("total")
                .font(UI_SMALL.features("'tnum' 1")).color(Color::WHITE.alpha(0.66)));
        }
        buttons.pin(Some(12.0), None, Some(10.0), Some(8.0)).h(ROW).gap(2.0)
            .child(play)
            .child(sound::<S>(c))
            .child(clock)
            .child(el().grow(1.0).min_w(0.0))
            .children((fit < 2).then(|| speed.h(ROW).w(34.0)))
            .child(expand::<S>(c, name))
    };
    let shown = c.shown();
    let press = c.clone();
    let hud = el().key("controls").w_full().h(HUD_HEIGHT)
        .group_opacity(if shown { 1.0 } else { 0.0 }, 1.0)
        .opacity_motion(if shown { INSTANT } else { HUD_HIDE })
        // Between the controls the picture is still the picture: a press plays or pauses.
        .on_background_press(move |s: &mut S, tx: &mut Tx| {
            if press.speed.get() == speed::State::Choosing { press.speed_event(speed::Event::Cancel); }
            else { toggle_player(&press.player); }
            press.refresh(s, tx);
        })
        .child(el().key("shade").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .gradient(Color::BLACK.alpha(0.0), Color::BLACK.alpha(0.62)).inert())
        .child(buttons)
        .child(seek::view::<S>(c, name).pin(Some(0.0), Some(22.0), Some(0.0), None));
    el().key("hud").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(HUD_HEIGHT)
        .hover_group_focus().hover_motion(INSTANT, HUD_HIDE).child(hud)
}

pub(super) fn stage<S: TimelineHost>(p: &Pal, c: Rc<Clip>, name: &str) -> El {
    // Bound the stage, not the movie: ordinary clips get their exact aspect; very thin
    // clips get centered letterboxing so their controls still have room.
    let ratio = c.player.natural_size().filter(|&(w, h)| w > 0 && h > 0)
        .map_or(16.0 / 9.0, |(w, h)| w as f32 / h as f32).clamp(9.0 / 16.0, 3.0);
    let press = c.clone();
    let moved = c.clone();
    let expand = c.clone();
    let title = name.to_owned();
    let leave = c.clone();
    let picture = el().key("picture").pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .video(&c.player, SurfaceFit::Fit).label(name.to_owned())
        .on_background_press(move |s: &mut S, tx: &mut Tx| {
            if press.speed.get() == speed::State::Choosing { press.speed_event(speed::Event::Cancel); }
            else { toggle_player(&press.player); }
            press.refresh(s, tx);
        })
        .on_double_press(move |s: &mut S, tx: &mut Tx| s.fullscreen_reply_video(&title, expand.clone(), tx));
    el().w_full().max_w(420.0 * ratio).aspect_ratio(ratio).self_center()
        .fill(Color::BLACK).radius(10.0).clip_rounded(10.0).continuous_corners()
        .box_shadow(Pal::ring_in(p.border_muted))
        .on_pointer_move_local(move |s: &mut S, _, tx| {
            if moved.observe(Event::Moved { now: tx.clock() }, tx) { moved.refresh(s, tx); }
            else { tx.live_only(); }
        })
        .on_hover_change(move |s: &mut S, inside, tx| {
            if !inside {
                leave.speed_event(speed::Event::Cancel);
                leave.observe(Event::Left, tx);
                leave.refresh(s, tx);
            } else { tx.live_only(); }
        })
        .child(picture)
        .child(controls::<S>(&c, name))
}
