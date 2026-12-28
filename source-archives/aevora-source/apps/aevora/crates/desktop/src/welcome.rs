use crate::chrome::{BUTTONS_WIDTH, drag_area, resize_edges, window_buttons};
use crate::files::{Ask, Pick};
use crate::icons;
use crate::kit::{Btn, Txt, ask, right, segmented};
use crate::samples;
use crate::shell::{Cmd, Shell};
use crate::theme::theme;
use core_model::config::{self, ThemeChoice};
use core_model::workspace::FORMAT;
use core_model::{Workspace, brand};
use eframe::egui;
use egui::{
    Align, Align2, CornerRadius, Frame, Id, Layout, Modal, Order, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, vec2,
};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub const THEMES: [(ThemeChoice, &str); 3] =
    [(ThemeChoice::System, "System"), (ThemeChoice::Light, "Light"), (ThemeChoice::Dark, "Dark")];

const COLUMN: f32 = 480.0;
/// Where the column begins when the window is high enough.
const TOP: f32 = 190.0;
const ROW: f32 = 44.0;

/// The first page a person sees. It asks where things are kept and how the
/// app looks, and comes only once.
#[derive(Default)]
pub struct Welcome {
    /// Another folder than the one that is open.
    folder: Rc<RefCell<Option<PathBuf>>>,
    /// What was chosen, while the other folder is being opened.
    waiting: Option<Start>,
}

#[derive(Clone, Copy, PartialEq)]
enum Start {
    Empty,
    Example,
}

impl Welcome {
    pub fn show(&mut self, shell: &mut Shell) {
        if shell.config.welcomed {
            return;
        }
        if let Some(start) = self.waiting.take() {
            let folder = self.folder.take().and_then(|f| f.canonicalize().ok());
            if folder.as_deref() == Some(shell.ws.root()) {
                begin(shell, start);
            }
        } else if is_empty(&shell.ws) {
            self.ask(shell);
        } else {
            done(shell);
        }
    }

    fn ask(&mut self, shell: &mut Shell) {
        let ctx = shell.ctx.clone();
        ask(&ctx);
        let mut start = None;
        let window = ctx.content_rect();
        let id = Id::unique("welcome");
        // Messages and the question about the folder come in front of it.
        let area = Modal::default_area(id).order(Order::Middle).anchor(Align2::LEFT_TOP, Vec2::ZERO);
        let shown = Modal::new(id).area(area).frame(Frame::NONE).show(&ctx, |ui| {
            let (all, _) = ui.allocate_exact_size(window.size(), Sense::hover());
            ui.painter().rect_filled(all, 0, theme().canvas);
            let mut page = ui.new_child(UiBuilder::new().id_salt("page").max_rect(all));
            start = page_column(&mut page, |ui| self.page(ui, shell));
            if !shell.config.system_frame {
                let bar = Rect::from_min_size(all.min, vec2(all.width() - BUTTONS_WIDTH, crate::sidebar::TOP));
                drag_area(ui, bar, "welcome bar");
                window_buttons(ui, all.right_top());
                resize_edges(ui);
            }
        });
        let closed = shown.should_close();
        let Some(start) = start.or(closed.then_some(Start::Empty)) else {
            return;
        };
        let another = self.folder.borrow().clone().filter(|f| !closed && !is_same(f, shell.ws.root()));
        match another {
            Some(folder) => {
                self.waiting = Some(start);
                shell.run(Cmd::Switch(folder));
            }
            None => begin(shell, start),
        }
    }

    fn page(&mut self, ui: &mut Ui, shell: &mut Shell) -> Option<Start> {
        ui.add_space(18.0);
        Txt::title(format!("Welcome to {}", brand::NAME)).show(ui);
        ui.add_space(8.0);
        let about = "Notes, tasks, your calendar and an endless canvas, together in one place. Everything is kept in a \
                     folder on this computer. There is no account.";
        Txt::new(about).size(15.5).line(25.0).soft().show(ui);
        ui.add_space(30.0);
        Txt::new("Where to keep it").medium().show(ui);
        ui.add_space(8.0);
        self.folder_row(ui, shell);
        ui.add_space(10.0);
        look_row(ui, shell);
        ui.add_space(28.0);
        let start = ways(ui);
        ui.add_space(12.0);
        Txt::new("The example is a small garden project. It can be removed in one step.").muted().show(ui);
        start
    }

    fn folder_row(&mut self, ui: &mut Ui, shell: &mut Shell) {
        let folder = self.folder.borrow().clone().unwrap_or_else(|| shell.ws.root().into());
        let t = theme();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let line = Stroke::new(1.0, t.line_strong);
        ui.painter().rect_stroke(rect, CornerRadius::same(8), line, StrokeKind::Inside);
        let inner = Rect::from_min_max(rect.min + vec2(14.0, 0.0), rect.max - vec2(8.0, 0.0));
        let mut inside = row(ui, "folder", inner);
        let (sign, _) = inside.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
        icons::paint(inside.painter(), "folder", sign.center(), 17.0, t.muted, false);
        inside.add_space(10.0);
        let change = right(&mut inside, |ui| {
            let change = Btn::secondary("Change").show(ui).clicked();
            ui.add_space(12.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                Txt::new(short_path(&folder)).one_line().show(ui)
            });
            change
        });
        if change {
            let picked = self.folder.clone();
            shell.files.ask(&ui.ctx().clone(), ask_folder("Choose a folder"), move |_, paths| {
                if let Some(folder) = paths.first() {
                    *picked.borrow_mut() = Some(place_in(folder));
                }
            });
        }
    }
}

/// The one column of a window without a sidebar, under the mark: at a third of
/// the height, and in the middle of a lower window.
pub fn page_column<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = ui.max_rect().size();
    let width = COLUMN.min(size.x - if size.x < 480.0 { 32.0 } else { 48.0 });
    let known = Id::unique("height of the column");
    let height = ui.data(|d| d.get_temp::<f32>(known)).unwrap_or(460.0);
    let top = ((size.y - height) / 2.0).clamp(crate::sidebar::TOP + 8.0, TOP).round();
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    let shown = ScrollArea::vertical().id_salt("column").auto_shrink(false).show(ui, |ui| {
        let left = ui.cursor().min + vec2(((size.x - width) / 2.0).round(), top);
        let room = Rect::from_min_size(left, vec2(width, f32::INFINITY));
        let mut column = ui.new_child(UiBuilder::new().id_salt("column").max_rect(room));
        column.set_width(width);
        let (mark, _) = column.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
        // The mark has room around it, and stands on the line of the words.
        crate::brand::paint(column.painter(), mark.translate(vec2(-7.0, 0.0)));
        let done = add(&mut column);
        let now = column.min_rect().height();
        ui.allocate_exact_size(vec2(size.x, top + now + 24.0), Sense::hover());
        (done, now)
    });
    let (done, now) = shown.inner;
    if (now - height).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(known, now));
        ui.ctx().request_discard("the column has another height");
    }
    done
}

/// A line whose parts stand on its middle.
fn row(ui: &mut Ui, id: &str, rect: Rect) -> Ui {
    let layout = Layout::left_to_right(Align::Center);
    ui.new_child(UiBuilder::new().id_salt(id).max_rect(rect).layout(layout))
}

fn look_row(ui: &mut Ui, shell: &mut Shell) {
    let mut theme = shell.config.theme;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
    let mut inside = row(ui, "look", rect);
    Txt::new("Look").medium().show(&mut inside);
    right(&mut inside, |ui| segmented(ui, &mut theme, &THEMES));
    if theme != shell.config.theme {
        (shell.config.theme, shell.restyle) = (theme, true);
        shell.save_config();
    }
}

/// The two ways on, side by side when there is room.
fn ways(ui: &mut Ui) -> Option<Start> {
    let empty = Btn::primary("Start empty").large();
    let example = Btn::secondary("Look at an example").large();
    let (gap, room) = (8.0, ui.available_width());
    let width = empty.width(ui) + gap + example.width(ui);
    let mut start = None;
    let mut add = |ui: &mut Ui, button: Btn, way: Start| {
        if button.show(ui).clicked() {
            start = Some(way);
        }
    };
    if width <= room {
        ui.horizontal(|ui| {
            add(ui, empty, Start::Empty);
            ui.add_space(gap);
            add(ui, example, Start::Example);
        });
    } else {
        add(ui, empty.wide(), Start::Empty);
        ui.add_space(8.0);
        add(ui, example.wide(), Start::Example);
    }
    start
}

fn begin(shell: &mut Shell, start: Start) {
    if start == Start::Example && is_empty(&shell.ws) {
        samples::add(&mut shell.ws);
    }
    done(shell);
}

fn done(shell: &mut Shell) {
    if is_same(&shell.config.workspace_dir(), shell.ws.root()) {
        shell.config.workspace = Some(shell.ws.root().into());
    }
    shell.config.welcomed = true;
    shell.save_config();
}

pub fn is_empty(ws: &Workspace) -> bool {
    ws.pages.is_empty()
        && ws.tasks.items().is_empty()
        && ws.events.items().is_empty()
        && ws.projects.items().is_empty()
        && ws.boards.list().is_empty()
}

pub fn ask_folder(title: &str) -> Ask {
    Ask { pick: Pick::Folder, title: title.into(), types: None, name: String::new() }
}

/// Whether both paths lead to the same folder, and it is there.
pub fn is_same(a: &Path, b: &Path) -> bool {
    a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

/// Other programs have a file of this name too, but not with our mark in it.
pub fn is_workspace(folder: &Path) -> bool {
    let marker = std::fs::read(folder.join("workspace.json"));
    marker.is_ok_and(|bytes| match serde_json::from_slice(&bytes) {
        Ok(serde_json::Value::Object(marks)) => marks.is_empty() || marks.get("format").is_some_and(|f| f == FORMAT),
        _ => true,
    })
}

/// The workspace that `folder` is or belongs to, also when the folder itself
/// is not there yet.
pub fn workspace_around(folder: &Path) -> Option<PathBuf> {
    let there = folder.ancestors().find_map(|f| f.canonicalize().ok())?;
    there.ancestors().find(|f| is_workspace(f)).map(Path::to_path_buf)
}

/// Where a workspace goes when a person picks `folder`: the one that it
/// belongs to, right there when it is empty, and in a folder of its own next
/// to other files.
pub fn place_in(folder: &Path) -> PathBuf {
    let used = || std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_some());
    match workspace_around(folder) {
        Some(workspace) => workspace,
        None if used() => folder.join(brand::NAME),
        None => folder.into(),
    }
}

/// A path without the mark that Windows puts before a resolved one.
pub fn whole_path(path: &Path) -> String {
    core_model::fsx::plain_path(path).display().to_string()
}

/// A path the way people write it, with `~` for their own folder.
pub fn short_path(path: &Path) -> String {
    let home = config::home();
    let real = home.canonicalize().unwrap_or_else(|_| home.clone());
    match path.strip_prefix(&home).or_else(|_| path.strip_prefix(&real)) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => Path::new("~").join(rest).display().to_string(),
        Err(_) => whole_path(path),
    }
}

#[cfg(test)]
mod tests {
    use super::{is_empty, place_in, short_path};
    use crate::App;
    use crate::testing::{open, shot};
    use core_model::config::{self, Config, ThemeChoice};
    use core_model::pages::Shelf;
    use core_model::{Workspace, fsx};
    use eframe::egui::accesskit::Role;
    use eframe::egui::{Key, Modifiers};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use std::path::Path;

    const SIZE: [f32; 2] = [1180.0, 760.0];

    /// The app as it starts for the first time.
    fn first_start(dir: &Path, size: [f32; 2], config: Config, fill: fn(&mut Workspace)) -> Harness<'static, App> {
        let mut harness = open(dir, size, config, fill);
        harness.state_mut().shell.config.welcomed = false;
        harness.run_steps(4);
        harness
    }

    fn click(harness: &mut Harness<'static, App>, label: &str) {
        harness.get_by_label(label).click();
        harness.run_steps(5);
    }

    fn is_open(harness: &Harness<'static, App>) -> bool {
        harness.query_by_label("Start empty").is_some()
    }

    fn change_folder(harness: &mut Harness<'static, App>, to: &Path) {
        click(harness, "Change");
        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness.run_steps(2);
        harness.get_by_role_and_label(Role::TextInput, "Path").type_text(&to.display().to_string());
        harness.run_steps(2);
        harness.key_press(Key::Enter);
        harness.run_steps(5);
    }

    #[test]
    fn starting_empty_adds_nothing_and_the_sheet_never_comes_back() {
        let dir = fsx::scratch("welcome-empty");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        shot(&mut harness, "welcome-dark");
        click(&mut harness, "Start empty");
        assert!(!is_open(&harness));
        assert!(is_empty(&harness.state().shell.ws));
        assert!(Config::load(&dir.join("config.json")).welcomed);
    }

    #[test]
    fn the_example_is_there_at_once_and_goes_away_from_home() {
        let dir = fsx::scratch("welcome-example");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        click(&mut harness, "Look at an example");
        assert!(!is_open(&harness));
        assert!(crate::samples::present(&harness.state().shell.ws));
        shot(&mut harness, "welcome-example");
        harness.get_by_label("Remove it").scroll_to_me();
        harness.run_steps(3);
        shot(&mut harness, "welcome-example-end");
        click(&mut harness, "Remove it");
        assert!(is_empty(&harness.state().shell.ws));
        assert!(harness.query_by_label("Remove it").is_none());
    }

    #[test]
    fn the_look_changes_behind_the_sheet() {
        let dir = fsx::scratch("welcome-look");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        click(&mut harness, "Light");
        assert!(!harness.ctx.global_style().visuals.dark_mode);
        assert!(is_open(&harness));
        assert_eq!(Config::load(&dir.join("config.json")).theme, ThemeChoice::Light);
        shot(&mut harness, "welcome-light");
    }

    #[test]
    fn escape_starts_with_what_is_there() {
        let dir = fsx::scratch("welcome-escape");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        harness.key_press(Key::Escape);
        harness.run_steps(4);
        assert!(!is_open(&harness));
        assert!(harness.state().shell.config.welcomed);
    }

    #[test]
    fn a_workspace_with_content_opens_without_the_sheet() {
        let dir = fsx::scratch("welcome-content");
        let harness = first_start(&dir, SIZE, Config::default(), |ws| {
            ws.pages.create(Shelf::Notes, "", "Compost", "Leaves.\n");
        });
        assert!(!is_open(&harness));
        assert!(harness.state().shell.config.welcomed);
        assert_eq!(harness.state().shell.ws.pages.len(), 1);
    }

    #[test]
    fn another_folder_gets_the_example_and_the_first_stays_empty() {
        let dir = fsx::scratch("welcome-folder");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        let papers = dir.join("Papers");
        std::fs::create_dir(&papers).unwrap();
        std::fs::write(papers.join("letter.txt"), "Dear all").unwrap();
        change_folder(&mut harness, &papers);
        assert!(is_open(&harness), "the question about the folder does not close the sheet");
        shot(&mut harness, "welcome-folder");
        click(&mut harness, "Look at an example");
        let shell = &harness.state().shell;
        assert_eq!(shell.ws.root(), papers.join("Aevora").canonicalize().unwrap());
        assert!(crate::samples::present(&shell.ws));
        assert!(!is_open(&harness));
        let config = Config::load(&dir.join("config.json"));
        assert!(config.welcomed);
        assert_eq!(config.workspace.as_deref(), Some(shell.ws.root()));
        drop(harness);
        let first = open(&dir, SIZE, Config::default(), |_| {});
        assert!(is_empty(&first.state().shell.ws));
    }

    #[test]
    fn picking_the_folder_that_is_open_just_starts() {
        let dir = fsx::scratch("welcome-same");
        for (i, pick) in ["workspace", "workspace/notes"].into_iter().enumerate() {
            let dir = dir.join(i.to_string());
            std::fs::create_dir(&dir).unwrap();
            let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
            change_folder(&mut harness, &dir.join(pick));
            click(&mut harness, "Look at an example");
            assert!(!is_open(&harness), "{:?}", harness.state().shell.toasts.texts());
            let shell = &harness.state().shell;
            assert_eq!(shell.ws.root(), dir.join("workspace").canonicalize().unwrap());
            assert!(crate::samples::present(&shell.ws));
        }
    }

    #[test]
    fn shortcuts_wait_until_the_sheet_is_answered() {
        let dir = fsx::scratch("welcome-shortcuts");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        for key in [Key::N, Key::K, Key::T] {
            harness.key_press_modifiers(Modifiers::COMMAND, key);
            harness.run_steps(3);
        }
        assert!(is_open(&harness));
        assert!(is_empty(&harness.state().shell.ws));
        click(&mut harness, "Start empty");
        harness.key_press_modifiers(Modifiers::COMMAND, Key::N);
        harness.run_steps(3);
        assert_eq!(harness.state().shell.ws.pages.len(), 1);
    }

    #[test]
    fn a_folder_that_has_a_workspace_opens_as_it_is() {
        let dir = fsx::scratch("welcome-known");
        let known = fsx::scratch("welcome-known-other");
        drop(open(&known, SIZE, Config::default(), |ws| {
            ws.pages.create(Shelf::Notes, "", "Compost", "Leaves.\n");
        }));
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        change_folder(&mut harness, &known.join("workspace"));
        click(&mut harness, "Look at an example");
        let ws = &harness.state().shell.ws;
        assert_eq!(ws.pages.len(), 1, "the example is not mixed with what is there");
        assert!(!is_open(&harness));
    }

    #[test]
    fn a_folder_that_cannot_be_used_keeps_the_sheet_open_and_says_why() {
        let dir = fsx::scratch("welcome-broken");
        let mut harness = first_start(&dir, SIZE, Config::default(), |_| {});
        let file = dir.join("a file");
        std::fs::write(&file, "text").unwrap();
        change_folder(&mut harness, &file);
        click(&mut harness, "Start empty");
        assert!(is_open(&harness));
        assert!(!harness.state().shell.config.welcomed);
        assert!(harness.state().shell.toasts.texts().iter().any(|t| t.starts_with("Could not open")));
        click(&mut harness, "Start empty");
        assert!(!is_open(&harness));
    }

    #[test]
    fn it_fits_a_small_window() {
        let dir = fsx::scratch("welcome-narrow");
        let mut harness = first_start(&dir, [480.0, 700.0], Config::default(), |_| {});
        shot(&mut harness, "welcome-narrow");
        let dir = fsx::scratch("welcome-tight");
        let zoomed = Config { zoom: 1.5, ..Config::default() };
        let mut harness = first_start(&dir, [480.0, 700.0], zoomed, |_| {});
        shot(&mut harness, "welcome-tight");
        let [one, other] = ["Start empty", "Look at an example"].map(|label| harness.get_by_label(label).rect());
        assert!(!one.intersects(other), "{one:?} {other:?}");
        let dir = fsx::scratch("welcome-low");
        let mut harness = first_start(&dir, [480.0, 360.0], Config::default(), |_| {});
        harness.get_by_label("Start empty").scroll_to_me();
        harness.run_steps(3);
        shot(&mut harness, "welcome-low");
        click(&mut harness, "Start empty");
        assert!(!is_open(&harness));
    }

    #[test]
    fn a_workspace_goes_into_an_empty_folder_or_next_to_other_files() {
        let dir = fsx::scratch("welcome-place");
        assert_eq!(place_in(&dir), dir);
        assert_eq!(place_in(&dir.join("new")), dir.join("new"));
        std::fs::write(dir.join("letter.txt"), "Dear all").unwrap();
        assert_eq!(place_in(&dir), dir.join("Aevora"));
        std::fs::write(dir.join("workspace.json"), "{}").unwrap();
        assert_eq!(place_in(&dir), dir);
        assert_eq!(short_path(&config::home().join("Aevora")), format!("~{}Aevora", std::path::MAIN_SEPARATOR));
        assert_eq!(short_path(&config::home()), "~");
    }

    #[test]
    #[ignore = "draws pictures to look at"]
    fn looks_of_the_welcome() {
        for (theme, look) in [(ThemeChoice::Light, "light"), (ThemeChoice::Dark, "dark")] {
            for size in
                [[1440.0, 900.0], [900.0, 700.0], [760.0, 900.0], [480.0, 800.0], [900.0, 560.0], [320.0, 240.0]]
            {
                let name = format!("welcome-{}x{}-{look}", size[0], size[1]);
                let dir = fsx::scratch(&name);
                shot(&mut first_start(&dir, size, Config { theme, ..Config::default() }, |_| {}), &name);
            }
        }
    }
}
