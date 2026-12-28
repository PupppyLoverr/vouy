use super::common::{canvas_called, folder_name, grouped, move_menu, open_outside, reference, shown_title, when};
use super::history;
use super::page::{Open, PageView};
use crate::icons;
use crate::kit::{Item, RING, Txt, checkbox, menu, row_ring, scroll, touch};
use crate::parts::{ago, named, toggle_done};
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::markdown::{self, Heading};
use core_model::pages::Page;
use core_model::tasks::Task;
use core_model::{Id, Ref, RefKind, search};
use eframe::egui;
use egui::{CornerRadius, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use std::time::Duration;

/// The most pages that are listed as linking here.
const MOST: usize = 60;
/// While a page is being written its links are looked up this often.
const REST: f64 = 0.8;
/// Shorter titles stand in too many texts to be looked for.
const SHORTEST: usize = 3;

struct Mention {
    target: Ref,
    title: String,
    line: String,
}

/// What the inspector shows about a page, kept until something changes.
#[derive(Default)]
pub struct Facts {
    of: Option<Id>,
    seen: u64,
    read_at: f64,
    text: Option<(Id, u64)>,
    headings: Vec<Heading>,
    here: Vec<Mention>,
    more: usize,
    out: Vec<(Ref, String)>,
    missing: Vec<String>,
    linked: Vec<Ref>,
    /// Pages that name this one without a link, and when they were looked for.
    named: Vec<Mention>,
    named_at: Option<(Id, u64)>,
}

/// The parts of the panel beside a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Page,
    Linked,
    History,
}

impl Facts {
    /// The heading that `at` stands under.
    pub fn heading_at(&self, at: usize) -> Option<usize> {
        self.headings.partition_point(|h| h.at <= at).checked_sub(1)
    }

    pub fn read_headings(&mut self, open: &Open) {
        let now = (open.id.clone(), open.editor.doc.version);
        if self.text.as_ref() != Some(&now) {
            self.headings = markdown::headings(open.editor.doc.text());
            self.text = Some(now);
        }
    }

    pub fn refresh(&mut self, ui: &Ui, shell: &mut Shell, open: &Open) {
        self.read_headings(open);
        let (id, text) = (&open.id, open.editor.doc.text());
        let fresh = self.of.as_ref() != Some(id);
        let now = ui.input(|i| i.time);
        if !fresh && self.seen == shell.ws.generation() {
            return;
        }
        if !fresh && now - self.read_at < REST {
            return ui.ctx().request_repaint_after(Duration::from_secs_f64(REST));
        }
        (self.of, self.seen, self.read_at) = (Some(id.clone()), shell.ws.generation(), now);
        self.look_up(shell, id, text);
    }

    fn look_up(&mut self, shell: &mut Shell, id: &Id, text: &str) {
        let Some(page) = shell.ws.pages.get(id) else { return };
        let (target, title) = (reference(page), page.title.clone());
        let here: Vec<(Ref, String)> =
            shell.ws.pages.backlinks(id).into_iter().map(|p| (reference(p), p.title.clone())).collect();
        self.more = here.len().saturating_sub(MOST);
        self.here = here
            .into_iter()
            .take(MOST)
            .map(|(target, from)| {
                let line = shell.ws.pages.body(&target.id).map(|body| mention(&body, &title)).unwrap_or_default();
                Mention { title: shell.name_of(&target).unwrap_or(from), target, line }
            })
            .collect();
        let (out, missing) = shell.ws.pages.outgoing(id);
        self.out = out.into_iter().map(|p| (reference(p), shown_title(shell, p))).collect();
        self.missing = missing;
        for title in std::mem::take(&mut self.missing) {
            match canvas_called(shell, &title) {
                Some((canvas, title)) => self.out.push((Ref::new(RefKind::Canvas, canvas), title)),
                None => self.missing.push(title),
            }
        }
        if !self.missing.is_empty() {
            let written = markdown::wiki_links(text);
            for title in &mut self.missing {
                if let Some(link) = written.iter().find(|link| markdown::same_title(&link.target, title)) {
                    title.clone_from(&link.target);
                }
            }
        }
        self.linked = shell.ws.linked_from(&target);
    }

    /// Looks for pages that have the title of this one in their text.
    fn look_for_names(&mut self, shell: &mut Shell, page: &Page) {
        let now = (page.id.clone(), self.seen);
        if self.named_at.as_ref() == Some(&now) {
            return;
        }
        self.named_at = Some(now);
        self.named.clear();
        let title = page.title.trim();
        if title.chars().count() < SHORTEST || page.journal.is_some() || title == "Untitled" {
            return;
        }
        let found = search::search(&mut shell.ws, &format!("\"{}\"", title.replace('"', " ")), MOST);
        for hit in found {
            let known = self.here.iter().any(|from| from.target.id == hit.target.id) || hit.target.id == page.id;
            if known || !matches!(hit.target.kind, RefKind::Note | RefKind::Document) {
                continue;
            }
            let Some(body) = shell.ws.pages.body(&hit.target.id) else { continue };
            if let Some(line) = naming(&body, title) {
                self.named.push(Mention { title: shell.shown(&hit).0, target: hit.target, line });
            }
        }
    }
}

/// The line that has a title in it as whole words.
fn naming(body: &str, title: &str) -> Option<String> {
    let (low, title) = (body.to_lowercase(), title.to_lowercase());
    let is_word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let (at, _) = low
        .match_indices(&title)
        .find(|(at, _)| !is_word(low[..*at].chars().next_back()) && !is_word(low[at + title.len()..].chars().next()))?;
    let line = body.lines().nth(low[..at].matches('\n').count())?;
    Some(markdown::plain_line(line))
}

/// The line in which a page is linked, short enough to read at a glance.
fn mention(body: &str, title: &str) -> String {
    let found = markdown::wiki_links(body).into_iter().find(|link| markdown::same_title(&link.target, title));
    let Some(link) = found else { return String::new() };
    let start = body[..link.span.start].rfind('\n').map_or(0, |at| at + 1);
    let end = body[link.span.end..].find('\n').map_or(body.len(), |at| link.span.end + at);
    let before = markdown::plain_line(&body[start..link.span.start]);
    let chars = before.chars().count();
    let line = markdown::plain_line(&body[start..end]);
    if chars < 50 {
        return line;
    }
    let cut: String = line.chars().skip(chars.saturating_sub(40)).collect();
    // It begins with a whole word, unless the link stands in a very long one.
    let whole = cut.char_indices().take(40).find(|(_, c)| c.is_whitespace()).map_or(0, |(at, _)| at);
    format!("… {}", cut[whole..].trim_start())
}

/// What the panel beside a page shows.
pub(super) fn show(view: &mut PageView, ui: &mut Ui, shell: &mut Shell) {
    let crate::route::Route::Page(id) = shell.route.clone() else { return };
    let Some(page) = shell.ws.pages.get(&id).cloned() else { return };
    if view.tab == Tab::History {
        return versions(view, ui, shell, &id);
    }
    let mut facts = std::mem::take(&mut view.facts);
    let tab = view.tab;
    if let Some(open) = view.open().filter(|open| open.id == id) {
        facts.refresh(ui, shell, open);
        scroll(ui, ("page panel", tab as u8, id.as_str()), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(RING.topf());
            if tab == Tab::Page {
                outline(ui, &facts, open);
                short_links(ui, shell, &facts);
                tasks(ui, shell, &facts);
                events(ui, shell, &facts);
                about(ui, shell, &page);
            } else {
                facts.look_for_names(shell, &page);
                links(ui, shell, &facts, &page, open);
            }
            ui.add_space(24.0);
        });
    }
    view.facts = facts;
}

fn versions(view: &mut PageView, ui: &mut Ui, shell: &mut Shell, id: &Id) {
    let pick = view.versions.show(ui, shell, id, view.past.as_ref());
    match pick {
        None => return,
        Some(history::Pick::Now) => view.past = None,
        Some(history::Pick::Show(past)) => view.past = Some(*past),
        Some(history::Pick::Restore) => {
            if let Some(past) = view.past.take()
                && let Some(open) = view.open().filter(|open| open.id == *id)
            {
                open.restore(ui, shell, &past.text);
            }
        }
    }
    ui.ctx().request_repaint();
}

fn head(ui: &mut Ui, label: &str, count: usize) {
    ui.add_space(14.0);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let note = if count > 0 { count.to_string() } else { String::new() };
    let spoken = if count > 0 { format!("{label}, {count}") } else { label.to_string() };
    response.widget_info(|| WidgetInfo::labeled(Role::Heading, true, &spoken));
    let word = Txt::control(label).galley(ui, rect.width());
    let y = rect.center().y;
    let right = rect.min.x + word.size().x + 8.0;
    ui.painter().galley(pos2(rect.min.x, y - word.size().y / 2.0), word, theme().text);
    Txt::detail(note).paint_in(ui, rect.with_min_x(right));
    ui.add_space(2.0);
}

fn outline(ui: &mut Ui, facts: &Facts, open: &mut Open) {
    if facts.headings.is_empty() {
        return;
    }
    let t = theme();
    head(ui, "On this page", 0);
    let top = facts.headings.iter().map(|h| h.level).min().unwrap_or(1);
    let now = facts.heading_at(open.editor.first_visible()).or(Some(0));
    for (i, heading) in facts.headings.iter().enumerate() {
        let twins = facts.headings[..i].iter().filter(|h| h.text == heading.text).count();
        let label = if heading.text.is_empty() { "Empty heading" } else { &heading.text };
        let indent = f32::from((heading.level - top).min(4)) * 12.0;
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 28.0));
        let id = egui::Id::unique(("outline", open.id.as_str(), &heading.text, twins));
        let response = ui.interact(rect, id, Sense::click());
        let on = now == Some(i);
        response.widget_info(|| WidgetInfo::selected(Role::Link, true, on, label));
        let (width, high) = if on { (2.0, 14.0) } else { (1.0, 14.0) };
        let mark = Rect::from_center_size(pos2(rect.min.x + 1.0, rect.center().y), vec2(width, high));
        ui.painter().rect_filled(mark, 0, if on { t.text } else { t.line_strong });
        let text = Txt::new(label).size(13.0).line(20.0).one_line();
        let text = if on {
            text.medium()
        } else if response.hovered() {
            text
        } else {
            text.muted()
        };
        text.paint_in(ui, rect.with_min_x(rect.min.x + 12.0 + indent));
        row_ring(ui, &response, rect, 5);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            open.editor.go_to(heading.at);
        }
    }
}

/// Something this page is connected with. The line under it says how.
fn link_row(ui: &mut Ui, shell: &Shell, key: &str, target: &Ref, title: &str, line: &str) -> bool {
    let t = theme();
    let title = match shell.ws.pages.get(&target.id) {
        Some(page) => super::common::shown_title(shell, page),
        None => named(title).to_string(),
    };
    let below = Txt::new(line).size(12.0).line(17.0).muted().lines(2);
    let below = (!line.is_empty()).then(|| below.galley(ui, ui.available_width() - 24.0));
    let height = 30.0 + below.as_ref().map_or(0.0, |below| below.size().y + 7.0);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
    let id = egui::Id::unique((key, target.kind, target.id.as_str()));
    let response = ui.interact(rect.expand2(vec2(8.0, 0.0)), id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, &title));
    if !ui.is_rect_visible(rect) && !response.has_focus() {
        return response.clicked();
    }
    ui.painter().rect_filled(response.rect, CornerRadius::same(7), touch(&response));
    row_ring(ui, &response, response.rect, 7);
    let y = rect.min.y + 15.0;
    let icon = shell.ws.pages.get(&target.id).filter(|page| page.journal.is_some()).map(|_| "journal");
    let (own, tint) = shell.ws.pages.get(&target.id).and_then(Page::icon).unwrap_or(("", None));
    let own = Some(own).filter(|name| crate::kit::ICONS.contains(name));
    let ink = tint.map_or(t.muted, |tint| t.tint(tint).solid);
    let icon = icon.or(own).unwrap_or(icon_of(target.kind));
    icons::paint(ui.painter(), icon, pos2(rect.min.x + 8.0, y), 16.0, ink, false);
    let room = Rect::from_min_max(pos2(rect.min.x + 24.0, y - 10.0), pos2(rect.max.x, y + 10.0));
    Txt::new(title.as_str()).size(13.0).line(20.0).one_line().paint_in(ui, room);
    if let Some(below) = below {
        ui.painter().galley(pos2(room.min.x, rect.min.y + 28.0), below, t.muted);
    }
    response.clicked()
}

fn short_links(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    if facts.here.is_empty() {
        return;
    }
    head(ui, "Linked from", facts.here.len() + facts.more);
    for from in facts.here.iter().take(5) {
        if link_row(ui, shell, "short", &from.target, &from.title, "") {
            shell.open(&from.target);
        }
    }
}

fn events(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    let events: Vec<&Ref> = facts.linked.iter().filter(|target| target.kind == RefKind::Event).collect();
    if events.is_empty() {
        return;
    }
    head(ui, "Events from here", events.len());
    for target in events {
        let title = shell.ws.title_of(target).unwrap_or_default();
        if link_row(ui, shell, "linked", target, &title, "") {
            shell.open(target);
        }
    }
}

fn tasks(ui: &mut Ui, shell: &mut Shell, facts: &Facts) {
    let tasks: Vec<&Ref> = facts.linked.iter().filter(|target| target.kind == RefKind::Task).collect();
    if tasks.is_empty() {
        return;
    }
    head(ui, "Tasks from here", tasks.len());
    for target in tasks {
        let Some(task) = shell.ws.get::<Task>(&target.id).cloned() else { continue };
        let title = named(&task.title);
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 30.0));
        let id = egui::Id::unique(("task from here", task.id.as_str()));
        let row = ui.interact(rect.expand2(vec2(8.0, 0.0)), id, Sense::click());
        row.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, title));
        ui.painter().rect_filled(row.rect, CornerRadius::same(7), touch(&row));
        row_ring(ui, &row, row.rect, 7);
        let place = Rect::from_min_size(pos2(rect.min.x - 2.0, rect.center().y - 10.5), vec2(21.0, 21.0));
        let mut inside = ui.new_child(egui::UiBuilder::new().id_salt(("box", &task.id)).max_rect(place));
        if checkbox(&mut inside, task.is_done(), &format!("Done: {title}"), theme().accent).clicked() {
            toggle_done(shell, &task.id);
        }
        let text = Txt::new(title).size(13.0).line(20.0).one_line();
        let text = if task.is_done() { text.muted().strike(true) } else { text };
        text.paint_in(ui, rect.with_min_x(rect.min.x + 27.0));
        if row.clicked() {
            shell.open(target);
        }
    }
}

/// The width of the names in the part "About".
const NAMES: f32 = 84.0;

fn fact_line(ui: &mut Ui, name: &str, value: &str, does: &str) -> Response {
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 26.0));
    let acts = !does.is_empty();
    let sense = if acts { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect.expand2(vec2(8.0, 0.0)), ui.scope_id().with(("about", name)), sense);
    let role = if acts { Role::Button } else { Role::Label };
    response.widget_info(|| WidgetInfo::labeled(role, true, format!("{name}, {value}")));
    if acts {
        ui.painter().rect_filled(response.rect, CornerRadius::same(6), touch(&response));
        row_ring(ui, &response, response.rect, 6);
    }
    Txt::new(name).size(12.5).line(18.0).muted().one_line().paint_in(ui, rect.with_max_x(rect.min.x + NAMES));
    let text = Txt::new(value).size(12.5).line(18.0).color(t.text).one_line();
    text.paint_in(ui, rect.with_min_x(rect.min.x + NAMES));
    if acts { response.on_hover_text(does) } else { response }
}

fn about(ui: &mut Ui, shell: &mut Shell, page: &Page) {
    head(ui, "About", 0);
    let now = jiff::Timestamp::now();
    let recent = now.duration_since(page.updated).as_hours() < 1;
    let changed = if recent { ago(page.updated, now) } else { when(shell, page.updated) };
    fact_line(ui, "Changed", &changed, "");
    fact_line(ui, "Made", &when(shell, page.created), "");
    fact_line(ui, "Words", &grouped(page.words), "");
    let ids = [page.id.clone()];
    let place = fact_line(ui, "Place", &folder_name(page.shelf, &page.folder), "Move to another folder");
    menu(&place, 230.0, |ui| move_menu(ui, shell, &ids));
    let path = page.path().to_path_buf();
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    let file = fact_line(ui, "File", &name, &path.display().to_string());
    menu(&file, 200.0, |ui| {
        if Item::new("Show in folder").icon("folder-open").show(ui)
            && let Some(folder) = path.parent()
        {
            open_outside(shell, folder);
        }
        if Item::new("Copy path").icon("copy").show(ui) {
            ui.ctx().copy_text(path.display().to_string());
            shell.toasts.info("Copied the path.");
        }
    });
}

fn links(ui: &mut Ui, shell: &mut Shell, facts: &Facts, page: &Page, open: &mut Open) {
    let nothing = facts.here.is_empty() && facts.out.is_empty() && facts.missing.is_empty() && facts.named.is_empty();
    if nothing {
        ui.add_space(14.0);
        Txt::control("Nothing is linked yet").show(ui);
        ui.add_space(4.0);
        Txt::detail("Type [[ in the text to link another page.").lines(3).muted().show(ui);
        return;
    }
    if !facts.here.is_empty() {
        head(ui, "Linked from", facts.here.len() + facts.more);
        for from in &facts.here {
            if link_row(ui, shell, "from", &from.target, &from.title, &from.line) {
                shell.open(&from.target);
            }
        }
        if facts.more > 0 {
            Txt::detail(format!("and {} more", facts.more)).show(ui);
        }
    }
    if !facts.out.is_empty() || !facts.missing.is_empty() {
        head(ui, "Links to", facts.out.len() + facts.missing.len());
        for (target, title) in &facts.out {
            if link_row(ui, shell, "to", target, title, "") {
                shell.open(target);
            }
        }
        for title in &facts.missing {
            missing_row(ui, shell, page, title);
        }
    }
    if !facts.named.is_empty() {
        head(ui, "Not linked yet", facts.named.len());
        for from in &facts.named {
            if link_row(ui, shell, "named", &from.target, &from.title, &from.line) {
                open.hand_over(shell);
                shell.open(&from.target);
            }
        }
    }
}

fn missing_row(ui: &mut Ui, shell: &mut Shell, page: &Page, title: &str) {
    let t = theme();
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 30.0));
    let id = egui::Id::unique(("missing", title));
    let response = ui.interact(rect.expand2(vec2(8.0, 0.0)), id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::ListItem, true, title));
    ui.painter().rect_filled(response.rect, CornerRadius::same(7), touch(&response));
    row_ring(ui, &response, response.rect, 7);
    let y = rect.center().y;
    icons::paint(ui.painter(), icon_of(page.shelf.kind()), pos2(rect.min.x + 8.0, y), 16.0, t.faint, false);
    let word = Txt::detail("Create").muted().galley(ui, 80.0);
    let left = rect.max.x - word.size().x;
    ui.painter().galley(pos2(left, y - word.size().y / 2.0), word, t.muted);
    let room = Rect::from_min_max(pos2(rect.min.x + 24.0, rect.min.y), pos2(left - 8.0, rect.max.y));
    Txt::new(title).size(13.0).line(20.0).faint().one_line().paint_in(ui, room);
    if response.clicked() {
        super::page::create_linked(shell, &page.id, title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mention_is_the_line_around_the_link() {
        let body = "# Top\n- see **the** [[Plan|plan]] first\nend";
        assert_eq!(mention(body, "plan"), "see the plan first");
        let long = format!("{} [[Plan]] after", "word ".repeat(40));
        let line = mention(&long, "Plan");
        assert!(line.starts_with("… word") && line.contains("Plan") && line.len() < 70, "{line}");
        let long = format!("{}hinterland {} [[Plan]] after", "word ".repeat(9), "abcd ".repeat(7));
        assert!(mention(&long, "Plan").starts_with("… abcd"), "{}", mention(&long, "Plan"));
        assert_eq!(mention("nothing", "Plan"), "");
    }

    #[test]
    fn a_title_is_found_only_as_whole_words() {
        assert_eq!(naming("one\n- the **bed plan** is new", "Bed plan").as_deref(), Some("the bed plan is new"));
        assert_eq!(naming("the bed plans", "Bed plan"), None);
        assert_eq!(naming("bed plans, and the Bed Plan", "bed plan").as_deref(), Some("bed plans, and the Bed Plan"));
    }
}
