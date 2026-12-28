use crate::kit::Txt;
use crate::theme::theme;
use eframe::egui;
use egui::text::{CCursor, LayoutJob, TextFormat, TextWrapping};
use egui::{Color32, CursorIcon, Frame, Id, Key, Margin, Modifiers, OpenUrl, Response, TextBuffer, TextEdit, Ui};
use std::ops::Range;

/// Seconds without typing after which text goes into the workspace.
pub const PAUSE: f64 = 1.2;

struct Draft<K> {
    key: K,
    text: String,
    typed_at: f64,
    /// Not in the workspace yet.
    open: bool,
    /// What the workspace had after the last write.
    stored: Option<String>,
}

/// Text that is being typed. It is written after a short rest and when the
/// field is left, so that undo takes back phrases and not letters.
pub struct Drafts<K> {
    now: Option<Draft<K>>,
}

impl<K> Default for Drafts<K> {
    fn default() -> Self {
        Self { now: None }
    }
}

impl<K: PartialEq + Clone> Drafts<K> {
    /// What a field shows: the typed text, or else what is stored.
    pub fn text(&mut self, key: &K, stored: &str) -> String {
        let Some(draft) = self.now.as_mut().filter(|d| d.key == *key) else {
            return stored.into();
        };
        if !draft.open {
            if draft.stored.as_ref().is_some_and(|s| s != stored) {
                self.now = None;
                return stored.into();
            }
            draft.stored.get_or_insert_with(|| stored.into());
        }
        draft.text.clone()
    }

    /// Notes new text of a field. Returns the text of another field when that
    /// was not written yet.
    #[must_use]
    pub fn typed(&mut self, key: K, text: String, now: f64) -> Option<(K, String)> {
        let other = if self.now.as_ref().is_some_and(|d| d.key != key) { self.take() } else { None };
        self.now = Some(Draft { key, text, typed_at: now, open: true, stored: None });
        other
    }

    /// The text to write now, and ends the draft.
    #[must_use]
    pub fn take(&mut self) -> Option<(K, String)> {
        self.now.take().filter(|d| d.open).map(|d| (d.key, d.text))
    }

    /// The text to write after a rest. The field keeps what was typed. Fields
    /// that `may` says no to wait until they are left.
    #[must_use]
    pub fn rested(&mut self, ctx: &egui::Context, may: impl Fn(&K) -> bool) -> Option<(K, String)> {
        let draft = self.now.as_ref().filter(|d| d.open && may(&d.key))?;
        let wait = draft.typed_at + PAUSE - ctx.input(|i| i.time);
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return None;
        }
        self.unwritten(may)
    }

    /// Like `rested`, without the rest.
    #[must_use]
    pub fn unwritten(&mut self, may: impl Fn(&K) -> bool) -> Option<(K, String)> {
        let draft = self.now.as_mut().filter(|d| d.open && may(&d.key))?;
        draft.open = false;
        Some((draft.key.clone(), draft.text.clone()))
    }

    /// Forgets the text of a field that is gone.
    pub fn forget(&mut self, key: &K) {
        if self.now.as_ref().is_some_and(|d| d.key == *key) {
            self.now = None;
        }
    }
}

/// What happened to a field.
pub struct Edited {
    pub response: Response,
    /// Enter was pressed in a field of one paragraph.
    pub entered: bool,
}

impl Edited {
    /// The person is done with this field.
    pub fn is_left(&self) -> bool {
        self.entered || self.response.lost_focus()
    }
}

/// Text that is edited where it stands. It wraps and grows.
pub struct InPlace<'a> {
    id: Id,
    name: &'a str,
    hint: &'a str,
    look: Txt,
    rows: usize,
    lines: bool,
}

impl<'a> InPlace<'a> {
    /// `look` gives the size, weight, line height and color. Its text is not used.
    pub fn new(id: impl std::hash::Hash, name: &'a str, hint: &'a str, look: Txt) -> Self {
        Self { id: Self::id_of(id), name, hint, look, rows: 1, lines: false }
    }

    pub fn id_of(id: impl std::hash::Hash) -> Id {
        Id::unique(("in place", egui::util::hash(id)))
    }

    /// Enter starts a new line, and web addresses can be clicked.
    pub fn lines(mut self, rows: usize) -> Self {
        (self.lines, self.rows) = (true, rows);
        self
    }

    pub fn show(self, ui: &mut Ui, text: &mut String) -> Edited {
        let t = theme();
        let links = if self.lines { web_links(text) } else { Vec::new() };
        let format = self.look.format();
        let hint =
            egui::RichText::new(self.hint).font(format.font_id.clone()).color(t.faint).line_height(format.line_height);
        let mut layout = |ui: &Ui, buffer: &dyn TextBuffer, width: f32| {
            let links = if self.lines { web_links(buffer.as_str()) } else { Vec::new() };
            let job = job(buffer.as_str(), &format, &links, t.link, width);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let reading = self.is_read(ui);
        let mut edit = TextEdit::multiline(text)
            .id(self.id)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .desired_rows(self.rows)
            .frame(Frame::NONE.inner_margin(Margin::ZERO))
            .layouter(&mut layout);
        if !self.lines {
            edit = edit.return_key(None);
        }
        let output = ui
            .scope(|ui| {
                ui.spacing_mut().interact_size.y = 0.0;
                edit.show(ui)
            })
            .inner;
        let response = output.response.response;
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(self.name);
            if !self.lines {
                node.set_role(egui::accesskit::Role::TextInput);
            }
        });
        if !self.lines && text.contains(['\n', '\r']) {
            *text = text.lines().collect::<Vec<_>>().join(" ");
        }
        if !links.is_empty() {
            let follow = reading || ui.input(|i| i.modifiers.command);
            let over = response.hover_pos().filter(|_| follow).and_then(|at| {
                let cursor = output.galley.cursor_from_pos(at - output.galley_pos);
                let inside = output.galley.pos_from_cursor(cursor).expand2(egui::vec2(8.0, 2.0));
                let hit = inside.contains(at - output.galley_pos.to_vec2());
                hit.then(|| byte_of(text, cursor)).and_then(|byte| links.iter().find(|l| l.contains(&byte)))
            });
            if let Some(link) = over {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if response.clicked()
                    && let Some(url) = text.get(link.clone())
                {
                    ui.ctx().open_url(OpenUrl::new_tab(url));
                    ui.memory_mut(|m| m.surrender_focus(self.id));
                }
            }
        }
        let entered =
            !self.lines && response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        if entered {
            ui.memory_mut(|m| m.surrender_focus(self.id));
        }
        Edited { response, entered }
    }

    /// Nobody writes in the field, also not since the button went down.
    fn is_read(&self, ui: &Ui) -> bool {
        let id = self.id.with("written");
        let writing = ui.memory(|m| m.has_focus(self.id));
        let (pressed, held) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
        let released = ui.input(|i| i.pointer.primary_released());
        if (pressed || !held) && !released {
            ui.data_mut(|d| d.insert_temp(id, writing));
        }
        !ui.data(|d| d.get_temp(id)).unwrap_or(writing)
    }
}

fn byte_of(text: &str, cursor: CCursor) -> usize {
    text.char_indices().nth(cursor.index.0).map_or(text.len(), |(at, _)| at)
}

fn job(text: &str, plain: &TextFormat, links: &[Range<usize>], color: Color32, width: f32) -> LayoutJob {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(width.max(1.0)), ..Default::default() };
    let mut at = 0;
    for link in links {
        job.append(&text[at..link.start], 0.0, plain.clone());
        job.append(&text[link.clone()], 0.0, TextFormat { color, ..plain.clone() });
        at = link.end;
    }
    job.append(&text[at..], 0.0, plain.clone());
    job
}

/// Where the web addresses in a text are.
fn web_links(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let start = ["https://", "http://", "mailto:"].iter().filter_map(|p| word.find(p)).min();
        if let Some(start) = start {
            let address = word[start..].trim_end().trim_end_matches(|c: char| ".,;:!?)]}>'\"".contains(c));
            let rest = address.split_once(':').map_or("", |(_, rest)| rest.trim_start_matches('/'));
            if !rest.is_empty() && core_model::canvas::board::is_web_link(address) {
                found.push(from + start..from + start + address.len());
            }
        }
        from += word.len();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_addresses_are_found_without_the_punctuation_around_them() {
        let text = "See (https://example.org/a?b=1), or http://x.example. Not https:// alone.\nmailto:ada@example.org";
        let found: Vec<&str> = web_links(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["https://example.org/a?b=1", "http://x.example", "mailto:ada@example.org"]);
        assert!(web_links("äöü ß").is_empty());
    }

    #[test]
    fn a_draft_is_kept_until_it_is_written_and_then_follows_the_store() {
        let mut drafts = Drafts::default();
        assert_eq!(drafts.text(&1, "stored"), "stored");
        assert_eq!(drafts.typed(1, "typed ".into(), 0.0), None);
        assert_eq!(drafts.text(&1, "stored"), "typed ");
        assert_eq!(drafts.text(&2, "other"), "other");
        assert_eq!(drafts.typed(2, "next".into(), 0.0), Some((1, "typed ".into())));
        assert_eq!(drafts.take(), Some((2, "next".into())));
        assert_eq!(drafts.take(), None);
    }

    #[test]
    fn after_a_rest_the_field_keeps_its_text_until_the_store_changes_again() {
        let ctx = egui::Context::default();
        let mut drafts = Drafts::default();
        let _ = drafts.typed(1, "typed ".into(), -10.0);
        assert_eq!(drafts.rested(&ctx, |key| *key != 1), None);
        assert_eq!(drafts.rested(&ctx, |_| true), Some((1, "typed ".into())));
        assert_eq!(drafts.rested(&ctx, |_| true), None);
        assert_eq!(drafts.text(&1, "typed"), "typed ");
        assert_eq!(drafts.text(&1, "typed"), "typed ");
        assert_eq!(drafts.text(&1, "undone"), "undone");
        assert_eq!(drafts.take(), None);
    }
}
