//! Desktop host adapter for `opencode-feature-history::fork` (`features/history`).

pub use opencode_feature_history::fork::*;

use opencode_feature_history::rewind::SavedDraft;
use opencode_kit::client::Write;
use opencode_kit::model::{SessionInfo, Transcript};
use opencode_kit::wire_error::WireError;
use rune::{KeyEvent, Tx};

use crate::pickers::PickerHost as _;
use crate::{App, Route, Source};

pub(crate) static FORK: opencode_kernel::Slot<ForkState> = opencode_kernel::Slot::new();

pub(crate) fn reply_actions(app: &App, p: &session_view::palette::Pal, session: &str, id: &str) -> rune::El {
    use opencode_kit::model::{Message, Part, TextPhase};
    use opencode_ui::focus::FocusExt as _;
    use rune::{icon, row};
    use rune_theme_opencode::icons as ic;
    use session_view::style::INSTANT;
    use session_view::working::{COPY, COPY_GLYPH};

    let button = |key: &'static str, label: &'static str, glyph| {
        row().key(key).role("button").label_static(label).help(label).help_above()
            .size(COPY, COPY).center().radius(4.0)
            .focus_inset(p).hover(p.hover).press(p.pressed).hover_motion(INSTANT, INSTANT)
            .child(icon(glyph, COPY_GLYPH).color(p.icon_muted).a11y_hidden())
    };
    let mut actions = row().key("reply-actions").h(COPY).gap(4.0).center_y();
    if app.session_untracked(session).is_some_and(|info| info.parent.is_none()) {
        let (session, id) = (session.to_owned(), id.to_owned());
        actions = actions.child(button("fork", opencode_i18n::t!("ui.message.forkMessage"), &ic::FORK)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.unpack_all_cold(&session);
                fork_after_reply(s, &session, &id, tx);
            }));
    }
    let (session, id) = (session.to_owned(), id.to_owned());
    actions.child(button("sidechat", "Seitenchat", &ic::LAYOUT_RIGHT)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let Some(t) = s.transcripts.get(session.as_str()) else { return };
            let Some(index) = t.hot_index_of(&id) else { return };
            let Message::Assistant(a) = &t.messages[index] else { return };
            let last_tool = a.parts.iter().rposition(|part| matches!(part, Part::Tool(_)));
            let text = a.parts.iter().enumerate().filter_map(|(i, part)| match part {
                Part::Text { text } if !text.is_blank() => match a.text_phase(i) {
                    Some(TextPhase::Commentary) => None,
                    None if last_tool.is_some_and(|tool| i < tool) => None,
                    _ => Some(text.as_cow()),
                },
                _ => None,
            }).collect::<Vec<_>>().join("\n\n");
            if text.is_empty() { return; }
            let payload = serde_json::json!({"session": session, "message": id, "text": text}).to_string();
            crate::plugin_host::run_slash(s, "modellwahl.sidechat", &payload, tx);
        }))
}

impl ForkHost for App {
    fn fork(&self) -> &ForkState {
        self.kernel.slots.get(&FORK)
    }

    fn fork_mut(&mut self) -> &mut ForkState {
        self.kernel.slots.get_mut(&FORK)
    }

    fn is_session_open(&self, session: &str) -> bool {
        *self.route == Route::here(session.to_owned())
    }

    fn session(&self, session: &str) -> Option<&SessionInfo> {
        App::session(self, session)
    }

    fn upsert_session_front(&mut self, session: SessionInfo) {
        match self.sessions.iter_mut().find(|x| x.id == session.id) {
            Some(slot) => *slot = session,
            None => self.sessions.insert(0, session),
        }
    }

    fn transcript(&self, session: &str) -> Option<&Transcript> {
        self.transcripts.get(session)
    }

    fn transcript_summary_version(&self, session: &str) -> Option<u64> {
        Some(self.own_transcript_summary_version(session))
    }

    fn insert_transcript(&mut self, session: String, transcript: Transcript) {
        self.transcript_edits.edit_or_insert(&mut self.transcripts, &session, |t, _| {
            *t = transcript;
            (Some(0), ())
        });
    }

    fn open_session(&mut self, session: &str, tx: &mut Tx) {
        self.open(session, tx);
    }

    fn apply_draft(&mut self, session: &str, draft: SavedDraft) {
        App::apply_draft(self, session, draft);
    }

    fn mention_title(&self, session_id: &str) -> Option<String> {
        App::mention_title(self, session_id)
    }

    fn resolve_skill_id(&self, name_or_id: &str) -> Option<&str> {
        crate::mentions::resolve_skill_id(self, name_or_id)
    }

    fn is_simulated(&self) -> bool {
        self.fixture_run.stage.is_some() || matches!(*self.source, Source::Fixture)
    }

    fn send_write(&mut self, write: Write) -> bool {
        App::write(self, write)
    }

    fn status_text(&self) -> &str {
        &self.diag.status
    }

    fn format_wire_error(&self, err: &WireError) -> String {
        crate::errors::said(self, "", err)
    }

    fn before_fork_open(&mut self) -> bool {
        // Replacing an open or dispatching palette inherits its focus-return origin
        // (`packages/ui/src/context/dialog-machine.ts:5-8,166-181`,
        // `packages/app/src/session/commands/use-session-commands.tsx:286-292`).
        let restore = self.composer.focused || self.kernel.slots.get(&crate::switcher::SWITCHER).restore_composer();
        self.close_jump_dialog(false);
        self.close_picker(false);
        self.close_switcher(false);
        self.close_project_switcher(false);
        self.close_message_menu();
        self.composer.focused = false;
        restore
    }

    fn restore_composer_focus(&mut self, focused: bool) {
        self.composer.focused = focused && self.has_composer();
    }

    fn handle_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        self.shortcut(ev, tx)
    }
}

impl App {
    pub fn can_fork_session(&self) -> bool {
        can_fork_session(self)
    }

    pub fn fork_from(&mut self, session: &str, message_id: &str, tx: &mut Tx) -> bool {
        self.unpack_all_cold(session);
        fork_from(self, session, message_id, tx)
    }

    pub fn open_fork_dialog(&mut self, tx: &mut Tx) -> bool {
        if let Some(id) = self.active_session_id().map(str::to_owned) {
            self.unpack_all_cold(&id);
        }
        open(self, tx)
    }

    pub fn close_fork_dialog(&mut self, restore_focus: bool) {
        close(self, restore_focus);
    }

    pub fn fork_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        key(self, ev, tx)
    }
}
