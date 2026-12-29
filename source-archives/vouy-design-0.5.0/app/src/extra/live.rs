//! Editing one design together on the local network: start, join, stop.

use std::time::Duration;

use gpui::{AnyElement, ClipboardItem, Context, Window, div, prelude::*, px};
use vouy_design_core::doc::Document;
use vouy_design_core::live::{Event, Guest, Host, local_address};
use vouy_design_core::{Editor, file, paths};

use crate::extra::ExtraSheet;
use crate::overlays::dialogs::Dialog;
use crate::panels::right::Key;
use crate::theme::Theme;
use crate::ui;
use crate::workspace::Workspace;

const EVERY: Duration = Duration::from_millis(150);

pub enum Line {
    Host(Host),
    Guest(Box<Guest>),
}

/// A running session. Dropping it closes the connections.
pub struct Session {
    pub line: Line,
    /// Of the document that is shared. Another one in this window ends the session.
    key: String,
}

#[derive(Default)]
pub struct Live {
    pub session: Option<Session>,
    joining: bool,
}

impl Workspace {
    pub fn show_live(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        self.dialog = Some(Dialog::Extra(ExtraSheet::Live));
        if self.extra.live.session.is_none() {
            self.fields.remove(&Key::LiveCode);
            self.edit_field(Key::LiveCode, "", window, cx);
        }
        cx.notify();
    }

    pub(crate) fn start_sharing(&mut self, cx: &mut Context<Self>) {
        match Host::start(local_address(), &mut self.ed) {
            Ok(host) => self.begin_live(Line::Host(host), cx),
            Err(why) => self.say(why, true, cx),
        }
        cx.notify();
    }

    pub fn join_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = self.draft_text(Key::LiveCode, cx).trim().to_string();
        if code.is_empty() || self.extra.live.joining || self.extra.live.session.is_some() {
            return;
        }
        if !self.is_untouched() {
            return self.say("The shared design opens here. Open a new window first, then join from there.", true, cx);
        }
        self.extra.live.joining = true;
        self.close_dialog(window, cx);
        self.hint("Joining.", cx);
        let key = self.file.key.clone();
        cx.spawn(async move |this, cx| {
            let joined = cx.background_executor().spawn(async move { Guest::join(&code) }).await;
            let _ = this.update(cx, |this, cx| {
                this.extra.live.joining = false;
                match joined {
                    Ok(_) if this.file.key != key || !this.is_untouched() => this.say("Not joined, because this window is in use now.", true, cx),
                    Ok((guest, doc)) => this.joined(guest, doc, cx),
                    Err(why) => this.say(why, true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn joined(&mut self, guest: Guest, doc: Document, cx: &mut Context<Self>) {
        let mut ed = Editor::open(doc);
        ed.mark_unsaved();
        self.take(ed);
        self.begin_live(Line::Guest(Box::new(guest)), cx);
        self.say("Joined. This is the shared design.", false, cx);
    }

    fn begin_live(&mut self, line: Line, cx: &mut Context<Self>) {
        self.extra.live.session = Some(Session { line, key: self.file.key.clone() });
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                if !this.update(cx, |this, cx| this.live_tick(cx)).unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    pub fn stop_live(&mut self, cx: &mut Context<Self>) {
        if self.extra.live.session.take().is_some() {
            self.say("Editing together has stopped.", false, cx);
        }
        cx.notify();
    }

    /// Returns whether there is still a session.
    pub fn live_tick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(session) = &self.extra.live.session else { return false };
        if session.key != self.file.key || self.home {
            self.stop_live(cx);
            return false;
        }
        // What is half done here is not interrupted.
        if self.gesture.is_some() || self.text.is_some() || self.pen.is_some() || self.typed.is_some() {
            return true;
        }
        let page = self.ed.page();
        let Some(session) = &mut self.extra.live.session else { return false };
        let events = match &mut session.line {
            Line::Host(host) => host.poll(&mut self.ed),
            Line::Guest(guest) => guest.poll(&mut self.ed),
        };
        for event in events {
            match event {
                Event::Joined => self.say("Someone joined.", false, cx),
                Event::Left => self.say("Someone left.", false, cx),
                Event::Changed => {
                    self.precise = Default::default();
                    self.hover = None;
                    self.hits = None;
                    if self.ed.page() != page {
                        self.page_changed();
                    }
                }
                Event::Conflicts { what, mine } => self.tell_clash(what, mine.map(|d| *d), cx),
                Event::Ended(why) => {
                    self.extra.live.session = None;
                    self.say(why, true, cx);
                    cx.notify();
                    return false;
                }
            }
            cx.notify();
        }
        true
    }

    /// Nothing is lost without a word: the version of this side is written beside the app's data.
    fn tell_clash(&mut self, what: Vec<String>, mine: Option<Document>, cx: &mut Context<Self>) {
        let count = what.len();
        let first = what.into_iter().next().unwrap_or_default();
        let kept = mine.and_then(|doc| {
            let folder = paths::data_dir().join("live");
            std::fs::create_dir_all(&folder).ok()?;
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
            let path = folder.join(format!("mine-{at}.{}", file::EXTENSION));
            file::write_atomic(&path, &file::encode(&doc).ok()?, false).ok()?;
            Some(path)
        });
        let kept = kept.map_or(String::new(), |p| format!(" Your version is saved at {}.", p.display()));
        let more = if count > 1 { format!(" And {} more.", count - 1) } else { String::new() };
        self.say(format!("Changes clashed. The host's were kept. {first}{more}{kept}"), true, cx);
    }

    pub fn live_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let sheet = self.sheet(480., "Edit together", cx);
        let note = |text: &'static str| div().text_size(px(12.5)).text_color(t.muted).child(text);
        let stop = |label: &'static str, cx: &mut Context<Self>| {
            ui::button("live-stop", label, true, cx).debug_selector(|| "live-stop".into()).on_click(cx.listener(|this, _, window, cx| {
                this.close_dialog(window, cx);
                this.stop_live(cx);
            }))
        };
        match self.extra.live.session.as_ref().map(|s| &s.line) {
            Some(Line::Host(host)) => {
                let (code, guests) = (host.code.clone(), host.guests());
                let copy = ui::button("live-copy", "Copy code", false, cx)
                    .on_click(cx.listener(move |_, _, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(code.clone()))));
                let code = host.code.clone();
                sheet
                    .child(note("Send this invite code to people on the same network. Anyone who has it can see and change this design."))
                    .child(div().text_size(px(12.5)).child(code))
                    .child(note("Undo only reaches back to the last change by someone else."))
                    .child(div().text_size(px(12.5)).child(format!("{guests} joined")))
                    .child(div().flex().justify_end().gap(px(8.)).child(copy).child(stop("Stop sharing", cx)))
                    .into_any_element()
            }
            Some(Line::Guest(_)) => sheet
                .child(note("You are in a shared design. Save keeps your own copy of it."))
                .child(div().flex().justify_end().child(stop("Leave", cx)))
                .into_any_element(),
            None => {
                let field = self.draft(Key::LiveCode, "Invite code", window, cx);
                let start = ui::button("live-start", "Start sharing", false, cx)
                    .debug_selector(|| "live-start".into())
                    .on_click(cx.listener(|this, _, _, cx| this.start_sharing(cx)));
                let join = ui::button("live-join", "Join", true, cx).on_click(cx.listener(|this, _, window, cx| this.join_typed(window, cx)));
                sheet
                    .child(note("Work on one design with others on the same local network. There is no server, and it is off until you start it."))
                    .child(div().flex().child(start))
                    .child(note("Or join with a code. The shared design opens in this window, which has to be empty."))
                    .child(ui::field_box("live-code", cx).flex_none().w_full().h(px(32.)).child(field))
                    .child(div().flex().justify_end().child(join))
                    .into_any_element()
            }
        }
    }
}
