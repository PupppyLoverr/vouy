//! What the shelf, the page and its inspector share.

use crate::kit::{Field, Item, Txt, clock_text, focus_ring, menu_line, menu_title, submitted, touch, warmth};
use crate::parts::{named, read_tags};
use crate::route::Route;
use crate::shell::Shell;
use crate::theme::{mix, theme};
use core_model::fsx::plain_path;
use core_model::pages::{Page, Shelf};
use core_model::search::Hit;
use core_model::{Id, Ref, markdown, time};
use eframe::egui;
use egui::{Response, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use jiff::Timestamp;
use jiff::civil::{Date, Weekday};
use std::collections::HashSet;
use std::ops::Range;

pub fn reference(page: &Page) -> Ref {
    Ref::new(page.shelf.kind(), page.id.clone())
}

pub fn shelf_name(shelf: Shelf) -> &'static str {
    if shelf == Shelf::Notes { "Notes" } else { "Documents" }
}

/// What a page is called. The page of a day has the name of the day.
pub fn shown_title(shell: &Shell, page: &Page) -> String {
    match page.journal {
        Some(day) => long_day(day, shell.today),
        None => named(&page.title).to_string(),
    }
}

/// "Wednesday, 18 November", with the year when it is another one.
pub fn long_day(day: Date, today: Date) -> String {
    let form = if day.year() == today.year() { "%A, %-d %B" } else { "%A, %-d %B %Y" };
    day.strftime(form).to_string()
}

impl Shell {
    /// The title of a thing as a person reads it.
    pub fn name_of(&self, target: &Ref) -> Option<String> {
        match self.ws.pages.get(&target.id) {
            Some(page) if page.journal.is_some() => Some(shown_title(self, page)),
            _ => self.ws.title_of(target),
        }
    }

    /// The title of what a search found, with the letters that were looked for.
    pub fn shown(&self, hit: &Hit) -> (String, Vec<Range<usize>>) {
        match self.name_of(&hit.target).filter(|name| *name != hit.title) {
            Some(name) => (name, Vec::new()),
            None => (hit.title.clone(), hit.title_marks.clone()),
        }
    }

    /// Where a thing opens. The page of a day opens in the journal.
    pub fn route_to(&self, target: &Ref) -> Option<Route> {
        let day = self.ws.pages.get(&target.id).and_then(|page| page.journal);
        match day.filter(|day| self.ws.pages.journal(*day).is_some_and(|page| page.id == target.id)) {
            Some(day) => Some(Route::Journal((day != self.today).then_some(day))),
            None => Route::of(target),
        }
    }
}

/// When something was changed: "10:38", "Yesterday", "Mon" or "13 Nov".
pub fn when(shell: &Shell, at: Timestamp) -> String {
    let then = time::local(at);
    let day = then.date();
    if day >= shell.today {
        clock_text(then.time(), shell.config.twelve_hour)
    } else if day == time::add_days(shell.today, -1) {
        "Yesterday".into()
    } else if day >= time::add_days(shell.today, -6) {
        day.strftime("%a").to_string()
    } else {
        short_date(day, shell.today)
    }
}

pub fn short_date(day: Date, today: Date) -> String {
    let form = if day.year() == today.year() { "%-d %b" } else { "%-d %b %Y" };
    day.strftime(form).to_string()
}

/// The name of the days that a day belongs to, for the head of a group.
pub fn group_of(day: Date, today: Date, first: Weekday) -> String {
    let week = time::week_start(today, first);
    if day >= today {
        "Today".into()
    } else if day == time::add_days(today, -1) {
        "Yesterday".into()
    } else if day >= week {
        "This week".into()
    } else if day >= time::add_days(week, -7) {
        "Last week".into()
    } else if day.year() == today.year() {
        day.strftime("%B").to_string()
    } else {
        day.strftime("%B %Y").to_string()
    }
}

/// Where a filter was found in a page.
#[derive(Default)]
pub struct Found {
    pub title: Vec<Range<usize>>,
    pub line: String,
    pub in_line: Vec<Range<usize>>,
}

/// The folder a page is in, starting with its shelf.
pub fn folder_name(shelf: Shelf, folder: &str) -> String {
    if folder.is_empty() {
        shelf_name(shelf).into()
    } else {
        format!("{} / {}", shelf_name(shelf), folder.replace('/', " / "))
    }
}

/// A number with a comma after the thousands.
pub fn grouped(count: usize) -> String {
    let digits = count.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// How wide `crumb` is with the whole name.
pub fn crumb_width(ui: &Ui, name: &str) -> f32 {
    Txt::control(name).galley(ui, 240.0).size().x + 12.0
}

/// The room for a way up before the `title` of a page in the bar.
pub fn crumb_room(ui: &Ui, title: &str) -> f32 {
    let room = ui.available_width();
    if title.is_empty() {
        return room;
    }
    let title = Txt::control(title);
    (room - title.galley(ui, f32::INFINITY).size().x - 20.0).max(room * 0.4)
}

/// A way up, before the name of a page in the bar. Its name is cut to `room`,
/// and becomes three dots when hardly anything would be left.
pub fn crumb(ui: &mut Ui, name: &str, room: f32) -> Response {
    let wanted = crumb_width(ui, name);
    if wanted <= room {
        return crumb_word(ui, room, name);
    }
    let short = if room < 70.0 { "…" } else { name };
    let response = crumb_word(ui, room, short);
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(name));
    response.on_hover_text(name)
}

fn crumb_word(ui: &mut Ui, room: f32, word: &str) -> Response {
    let t = theme();
    let galley = Txt::control(word).galley(ui, (room - 12.0).clamp(24.0, 240.0));
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 12.0, 24.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, word));
    let ink = mix(t.muted, t.text, warmth(ui.ctx(), response.id, response.hovered()));
    ui.painter().rect_filled(rect, 6, touch(&response));
    let at = pos2(rect.min.x + 6.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley_with_override_text_color(at, galley, ink);
    focus_ring(ui, &response, rect, 6);
    response
}

/// What stands between the names in the bar.
pub fn slash(ui: &mut Ui) {
    Txt::control("/").weight(crate::fonts::REGULAR).faint().show(ui);
    ui.add_space(6.0);
}

fn has_tag(page: &Page, tag: &str) -> bool {
    page.tags.iter().any(|t| t.eq_ignore_ascii_case(tag))
}

pub fn add_tags(shell: &mut Shell, ids: &[Id], tags: &[String]) {
    for id in ids {
        let missing = |page: &Page| tags.iter().filter(|t| !has_tag(page, t)).cloned().collect::<Vec<_>>();
        let Some(new) = shell.ws.pages.get(id).map(missing).filter(|new| !new.is_empty()) else { continue };
        shell.ws.pages.edit(id, |p| p.tags.extend(new));
    }
}

pub fn remove_tag(shell: &mut Shell, ids: &[Id], tag: &str) {
    for id in ids {
        if shell.ws.pages.get(id).is_some_and(|p| has_tag(p, tag)) {
            shell.ws.pages.edit(id, |p| p.tags.retain(|t| !t.eq_ignore_ascii_case(tag)));
        }
    }
}

/// A field for a new tag, the tags the pages have, and others to choose from.
pub fn tag_menu(ui: &mut Ui, shell: &mut Shell, ids: &[Id], text: &mut String) {
    let Some(leading) = ids.first() else { return };
    let first = shell.ws.pages.get(leading).map(|p| p.tags.clone()).unwrap_or_default();
    let field = Field::new(("tags", leading.as_str()), "Add a tag").lined().icon("tag");
    let id = field.id();
    let response = field.show(ui, text);
    let tags = read_tags(text);
    if submitted(ui, &response) && !tags.is_empty() {
        add_tags(shell, ids, &tags);
        text.clear();
    } else if tags.is_empty() && !text.trim().trim_start_matches('#').is_empty() {
        ui.add_space(6.0);
        Txt::new("A tag has letters, numbers and dashes.").size(12.0).muted().show(ui);
    }
    if ui.is_sizing_pass() || ui.memory(|m| m.focused().is_none()) {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let typed = text.trim().trim_start_matches('#').to_lowercase();
    let others: Vec<String> = shell
        .ws
        .pages
        .tags(None)
        .into_iter()
        .map(|(tag, _)| tag)
        .filter(|tag| !first.iter().any(|f| f.eq_ignore_ascii_case(tag)) && tag.to_lowercase().contains(&typed))
        .take(8)
        .collect();
    if !first.is_empty() || !others.is_empty() {
        ui.add_space(6.0);
    }
    for tag in &first {
        if Item::new(tag).icon("tag").checked(true).show(ui) {
            remove_tag(shell, ids, tag);
        }
    }
    if !first.is_empty() && !others.is_empty() {
        menu_line(ui);
    }
    for tag in others {
        if Item::new(&tag).icon("tag").show(ui) {
            add_tags(shell, ids, &[tag]);
            text.clear();
        }
    }
}

/// Every open project and no project.
pub fn project_menu(ui: &mut Ui, shell: &mut Shell, ids: &[Id]) {
    let Some(leading) = ids.first() else { return };
    let now = shell.ws.pages.get(leading).and_then(|p| p.project.clone());
    let mut chosen = None;
    if Item::new("No project").icon("minus").checked(now.is_none()).show(ui) {
        chosen = Some(None);
    }
    let projects: Vec<_> = shell.ws.projects.items().iter().filter(|p| !p.archived).cloned().collect();
    long_menu(ui, |ui| {
        for project in projects {
            let color = theme().tint(project.color).solid;
            if Item::new(crate::parts::named(&project.name))
                .dot(color)
                .checked(now.as_ref() == Some(&project.id))
                .show(ui)
            {
                chosen = Some(Some(project.id));
            }
        }
    });
    if let Some(project) = chosen {
        set_project(shell, ids, project.as_ref());
    }
}

pub fn set_project(shell: &mut Shell, ids: &[Id], project: Option<&Id>) {
    for id in ids {
        if shell.ws.pages.get(id).is_some_and(|p| p.project.as_ref() != project) {
            shell.ws.pages.edit(id, |p| p.project = project.cloned());
        }
    }
}

/// The part of a menu that scrolls when it would be too high.
pub fn long_menu(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let most = (ui.ctx().content_rect().height() - 180.0).clamp(90.0, 320.0);
    let area = egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most);
    area.content_margin(crate::kit::RING).show(ui, add);
}

/// Every place a page can be moved to.
pub fn move_menu(ui: &mut Ui, shell: &mut Shell, ids: &[Id]) {
    let Some(leading) = ids.first() else { return };
    let here = shell.ws.pages.get(leading).map(|p| (p.shelf, p.folder.clone()));
    let folders: Vec<(Shelf, String)> = Shelf::ALL
        .into_iter()
        .flat_map(|shelf| {
            std::iter::once((shelf, String::new())).chain(folders(shell, shelf).into_iter().map(move |f| (shelf, f)))
        })
        .collect();
    menu_title(ui, "Move to");
    long_menu(ui, |ui| {
        for (shelf, folder) in folders {
            let icon = match (folder.is_empty(), shelf) {
                (false, _) => "folder",
                (true, Shelf::Notes) => "notes",
                (true, Shelf::Documents) => "documents",
            };
            let label = if folder.is_empty() { shelf_name(shelf).to_string() } else { folder.replace('/', " / ") };
            let place = Some((shelf, folder.clone()));
            if Item::new(&label).icon(icon).checked(ids.len() == 1 && here == place).show(ui) {
                move_pages(shell, ids, shelf, &folder);
            }
        }
    });
}

pub fn move_pages(shell: &mut Shell, ids: &[Id], shelf: Shelf, folder: &str) {
    let mut moved = 0;
    for id in ids {
        if shell.ws.pages.get(id).is_some_and(|p| p.shelf != shelf || p.folder != folder) {
            shell.ws.pages.move_to(id, shelf, folder, &shell.ws.writer);
            moved += 1;
        }
    }
    if moved > 0 {
        let what = if moved == 1 { "Moved".to_string() } else { format!("Moved {moved} pages") };
        shell.toasts.info(format!("{what} to {}.", folder_name(shelf, folder)));
    }
}

/// The folders of a shelf. Reading them goes to the disk, so the answer is
/// kept until a page or folder changes.
pub fn folders(shell: &Shell, shelf: Shelf) -> Vec<String> {
    let key = folders_key(shelf);
    let now = (shell.ws.pages.generation(), shell.ws.root().to_path_buf());
    if let Some((then, list)) = shell.ctx.data(|d| d.get_temp::<((u64, std::path::PathBuf), Vec<String>)>(key))
        && then == now
    {
        return list;
    }
    // A page can be in a folder that is only made when the page is saved.
    let mut list = shell.ws.pages.folders(shelf);
    let mut known: HashSet<String> = list.iter().cloned().collect();
    for page in shell.ws.pages.iter().filter(|p| p.shelf == shelf) {
        let mut folder = page.folder.as_str();
        while !folder.is_empty() && known.insert(folder.to_string()) {
            list.push(folder.to_string());
            folder = super::folders::parent_of(folder);
        }
    }
    list.sort_by_key(|f| f.to_lowercase());
    shell.ctx.data_mut(|d| d.insert_temp(key, (now, list.clone())));
    list
}

fn folders_key(shelf: Shelf) -> egui::Id {
    egui::Id::unique(("folders", shelf.folder()))
}

/// Reads the folders from the disk again when they are needed next.
pub fn forget_folders(shell: &Shell, shelf: Shelf) {
    shell.ctx.data_mut(|d| d.remove::<((u64, std::path::PathBuf), Vec<String>)>(folders_key(shelf)));
}

/// Whether opening a file would run what is in it. A page from someone else can
/// link to anything.
fn is_program(path: &std::path::Path) -> bool {
    const ENDINGS: &str = " app appimage application appref-ms bash bat chm cmd com command cpl csh deb desktop dmg \
        exe fileloc hta inetloc inf jar jnlp js jse ksh lnk msc msi msp pif pkg pl ps1 py pyw rb reg rpm run scf scpt \
        scr settingcontent-ms sh terminal url vb vbe vbs webloc workflow wsc wsf wsh zsh ";
    let runs = |path: &std::path::Path| {
        // Windows leaves out dots and spaces at the end of a name.
        let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        match name.trim_end_matches(['.', ' ']).rsplit_once('.') {
            Some((_, end)) => ENDINGS.contains(&format!(" {end} ")),
            None => may_run(path),
        }
    };
    runs(path) || path.canonicalize().is_ok_and(|real| runs(&real))
}

/// Whether the system lets people start a file that has no ending.
#[cfg(unix)]
fn may_run(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn may_run(_: &std::path::Path) -> bool {
    false
}

/// Opens a file or folder with the program the system has for it.
pub fn open_outside(shell: &mut Shell, path: &std::path::Path) {
    if !path.exists() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return shell.toasts.error(format!("{name} is no longer there."));
    }
    if is_program(path) {
        return shell.toasts.error("This file is a program. Start it from its folder when you trust it.");
    }
    if open::that_detached(plain_path(path)).is_err() {
        shell.toasts.error(format!("No program on this computer could open {}.", path.display()));
    }
}

/// The canvas a link in double brackets leads to. A page of the same name goes
/// first.
pub fn canvas_called(shell: &Shell, title: &str) -> Option<(Id, String)> {
    if shell.ws.pages.find_title(title).is_some() {
        return None;
    }
    let all = shell.ws.boards.list();
    let found = all.into_iter().find(|board| markdown::same_title(&board.info.title, title))?;
    Some((found.info.id.clone(), found.info.title.clone()))
}

/// A copy of a page next to it.
pub fn duplicate(shell: &mut Shell, id: &Id) -> Option<Ref> {
    let body = shell.ws.pages.body(id)?;
    let page = shell.ws.pages.get(id)?.clone();
    let copy = shell.ws.pages.create(page.shelf, &page.folder, &format!("{} copy", page.title), &body);
    if !page.tags.is_empty() || page.project.is_some() || page.icon.is_some() {
        shell.ws.pages.edit(&copy, |p| (p.tags, p.project, p.icon) = (page.tags, page.project, page.icon));
    }
    Some(Ref::new(page.shelf.kind(), copy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_not_opened_by_a_link() {
        for name in
            "a.EXE run.sh a.exe. a.pl a.rb a.run a.msc a.url a.workflow a.pkg a.deb a.jnlp a.scpt a.chm".split(' ')
        {
            assert!(is_program(std::path::Path::new(name)), "{name}");
        }
        for name in ["plan.pdf", "notes", "a.png", "a.md", "a.csv", "exe", "a.exe.txt"] {
            assert!(!is_program(std::path::Path::new(name)), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn programs_with_another_name_are_not_opened_either() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = core_model::fsx::scratch("programs");
        std::fs::write(dir.join("run.sh"), "").unwrap();
        symlink(dir.join("run.sh"), dir.join("report.pdf")).unwrap();
        assert!(is_program(&dir.join("report.pdf")), "it leads to a program");
        std::fs::write(dir.join("setup"), "").unwrap();
        assert!(!is_program(&dir.join("setup")));
        std::fs::set_permissions(dir.join("setup"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_program(&dir.join("setup")));
        assert!(!is_program(&dir), "a folder is not a program");
    }

    #[test]
    fn tags_are_read_the_way_people_type_them() {
        assert_eq!(read_tags("#one, two  work/deep; 42 no.t"), ["one", "two", "work/deep"]);
        assert_eq!(read_tags("one, two One"), ["one", "two"]);
    }

    #[test]
    fn pages_are_grouped_by_the_time_of_their_change() {
        let today = jiff::civil::date(2026, 11, 18);
        let of = |y, m, d| group_of(jiff::civil::date(y, m, d), today, Weekday::Monday);
        assert_eq!([of(2026, 11, 18), of(2026, 11, 19), of(2026, 11, 17)], ["Today", "Today", "Yesterday"]);
        assert_eq!([of(2026, 11, 16), of(2026, 11, 15), of(2026, 11, 9)], ["This week", "Last week", "Last week"]);
        assert_eq!([of(2026, 11, 8), of(2026, 3, 31), of(2025, 4, 16)], ["November", "March", "April 2025"]);
        let first = jiff::civil::date(2026, 4, 1);
        assert_eq!(group_of(jiff::civil::date(2026, 3, 31), first, Weekday::Monday), "Yesterday");
    }

    #[test]
    fn long_counts_are_grouped() {
        assert_eq!((grouped(1), grouped(999), grouped(1_234_567)), ("1".into(), "999".into(), "1,234,567".into()));
    }
}
