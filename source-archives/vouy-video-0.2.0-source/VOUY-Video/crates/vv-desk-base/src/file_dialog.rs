//! A plain file dialog for systems that have none, such as a bare window manager on Linux.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Instant, SystemTime};

use gpui::{
    App, AppContext, Context, Entity, FocusHandle, IntoElement, KeyDownEvent, Priority, Render, SharedString, Task, UniformListScrollHandle, Window, div,
    prelude::*, px,
};

use crate::prefs;
use crate::theme::{BW, R_FIELD, R_POP, Sizes, Theme};
use crate::ui::{InputEvent, Kind, Place, TextInput, TypeAhead, act_top, button, close_top, field, h, icon_button, jump_to, list_row, name_top, nth, open_layer, placeholder, spacer, v, virtual_list};

/// What may be chosen.
#[derive(Clone)]
pub struct Want {
    pub title: SharedString,
    pub folders: bool,
    pub many: bool,
    /// Lower case, without the dot. Empty allows everything, and shows media first when several files may be chosen.
    pub extensions: Vec<&'static str>,
}

impl Want {
    /// One file with one of these extensions.
    pub fn file(title: impl Into<SharedString>, extensions: Vec<&'static str>) -> Self {
        Self { title: title.into(), folders: false, many: false, extensions }
    }

    /// Any files. Those that are no known kind of media are hidden until they are asked for.
    pub fn media(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), folders: false, many: true, extensions: vec![] }
    }

    pub fn folder(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), folders: true, many: false, extensions: vec![] }
    }

    fn is_media(&self) -> bool {
        self.many && !self.folders && self.extensions.is_empty()
    }

    fn takes(&self, p: &Path) -> bool {
        if self.is_media() {
            return vv_engine::media::is_media(p);
        }
        self.extensions.is_empty() || p.extension().is_some_and(|e| self.extensions.iter().any(|x| e.eq_ignore_ascii_case(x)))
    }
}

struct Row {
    path: PathBuf,
    name: SharedString,
    folder: bool,
    size: u64,
}

type Then = Rc<dyn Fn(Vec<PathBuf>, &mut Window, &mut App)>;

struct Files {
    want: Want,
    /// True when a new file is named rather than an old one chosen.
    new: bool,
    folder: PathBuf,
    rows: Rc<Vec<Row>>,
    /// Files that the filter left out, and whether they are shown all the same.
    hidden: usize,
    every: bool,
    /// Holds the read of a folder that is on its way. A newer one takes its place.
    reading: Option<Task<()>>,
    error: Option<SharedString>,
    chosen: Vec<usize>,
    at: Entity<TextInput>,
    /// The file whose whole path stands in the path field.
    whole: Option<PathBuf>,
    name: Option<Entity<TextInput>>,
    focus: FocusHandle,
    letters: TypeAhead,
    scroll: UniformListScrollHandle,
    then: Then,
}

/// Asks for files. Used when the system has no dialog of its own.
pub fn open(want: Want, window: &mut Window, cx: &mut App, then: impl Fn(Vec<PathBuf>, &mut Window, &mut App) + 'static) {
    let folder = prefs::get(cx).last_folder.clone().filter(|p| p.is_dir()).or_else(std::env::home_dir).unwrap_or_else(|| PathBuf::from("/"));
    show(want, folder, None, window, cx, Rc::new(then));
}

/// Asks where to write a new file.
pub fn open_new(title: String, folder: PathBuf, name: String, window: &mut Window, cx: &mut App, then: impl Fn(PathBuf, &mut Window, &mut App) + 'static) {
    let want = Want { title: title.into(), folders: false, many: false, extensions: vec![] };
    let then: Then = Rc::new(move |paths, window, cx| {
        if let Some(p) = paths.into_iter().next() {
            then(p, window, cx);
        }
    });
    show(want, folder, Some(name), window, cx, then);
}

fn show(want: Want, folder: PathBuf, name: Option<String>, window: &mut Window, cx: &mut App, then: Then) {
    let title = want.title.clone();
    let view = cx.new(|cx| {
        let at = cx.new(|cx| TextInput::new("Folder", cx));
        let name = name.map(|n| cx.new(|cx| TextInput::new("File name", cx).with_text(n)));
        cx.subscribe_in(&at, window, |s: &mut Files, _, e: &InputEvent, window, cx| {
            if let InputEvent::Submit(text) = e {
                return s.typed(PathBuf::from(text), window, cx);
            }
            let path = PathBuf::from(s.at.read(cx).text().trim());
            s.whole = (!s.new && !s.want.folders && path.is_absolute() && path.is_file()).then_some(path);
            cx.notify();
        })
        .detach();
        if let Some(n) = &name {
            cx.subscribe_in(n, window, |s: &mut Files, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Submit(_)) {
                    s.accept(window, cx);
                }
            })
            .detach();
        }
        let mut f = Files {
            want,
            new: name.is_some(),
            folder: PathBuf::new(),
            rows: Rc::default(),
            hidden: 0,
            every: false,
            reading: None,
            error: None,
            chosen: vec![],
            at,
            whole: None,
            name,
            focus: cx.focus_handle(),
            letters: TypeAhead::default(),
            scroll: UniformListScrollHandle::new(),
            then,
        };
        f.go(folder, cx);
        f
    });
    let focus = view.read(cx).focus.clone();
    let name = view.read(cx).name.clone();
    let act = view.read(cx).yes();
    open_layer(Kind::Dialog, Place::Upper, view, focus, window, cx);
    name_top(title, cx);
    act_top(act, cx);
    if let Some(n) = name {
        n.update(cx, |n, cx| n.focus_all(window, cx));
    }
}

/// The folders and wanted files in a folder, and how many other files it has.
fn read(folder: &Path, want: &Want, every: bool) -> std::io::Result<(Vec<Row>, usize)> {
    let mut hidden = 0;
    let mut rows: Vec<(Row, SystemTime)> = std::fs::read_dir(folder)?
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = std::fs::metadata(&path).ok()?;
            if name.starts_with('.') {
                return None;
            }
            let show = meta.is_dir() || (!want.folders && (every || want.takes(&path)));
            hidden += !show as usize;
            show.then(|| (Row { path, name: name.into(), folder: meta.is_dir(), size: meta.len() }, meta.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        })
        .collect();
    rows.sort_by(|(a, _), (b, _)| b.folder.cmp(&a.folder).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok((rows.into_iter().map(|r| r.0).collect(), hidden))
}

/// "12.4 MB".
pub fn size_name(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1000. && i + 1 < units.len() {
        v /= 1000.;
        i += 1;
    }
    if i == 0 || v >= 100. { format!("{v:.0} {}", units[i]) } else { format!("{v:.1} {}", units[i]) }
}

impl Files {
    fn go(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let want = self.want.clone();
        let (to, every) = (folder.clone(), self.every);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let r = cx.background_executor().spawn_with_priority(Priority::High, async move { read(&to, &want, every) }).await;
            this.update(cx, |s, cx| {
                (s.reading, s.whole) = (None, None);
                match r {
                    Ok((rows, hidden)) => {
                        s.hidden = hidden;
                        s.rows = Rc::new(rows);
                        s.error = None;
                        s.folder = folder;
                    }
                    // What was typed stays, so that it can be mended.
                    Err(e) => {
                        s.error = Some(cannot_open(&folder, &e).into());
                        cx.notify();
                        return;
                    }
                }
                s.chosen.clear();
                let text = s.folder.display().to_string();
                s.at.update(cx, |i, cx| i.set_text(text, cx));
                s.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                cx.notify();
            })
            .ok();
        }));
    }

    fn click(&mut self, i: usize, twice: bool, more: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(i) else { return };
        // Enter belongs to the list from here on, also when the caret was in the path.
        if self.name.is_none() {
            window.focus(&self.focus, cx);
        }
        if twice {
            if row.folder {
                let to = row.path.clone();
                self.go(to, cx);
            } else {
                self.chosen = vec![i];
                self.accept(window, cx);
            }
            return;
        }
        if let Some(name) = self.name.clone().filter(|_| !row.folder) {
            let text = row.name.clone();
            name.update(cx, |n, cx| n.set_text(text, cx));
        }
        match self.chosen.iter().position(|c| *c == i) {
            Some(at) if more => _ = self.chosen.remove(at),
            _ if more && self.want.many => self.chosen.push(i),
            _ => self.chosen = vec![i],
        }
        self.whole = None;
        cx.notify();
    }

    fn result(&self, cx: &App) -> Vec<PathBuf> {
        if let Some(file) = &self.whole {
            return vec![file.clone()];
        }
        if let Some(n) = &self.name {
            let name = n.read(cx).text().trim().to_string();
            return if name.is_empty() { vec![] } else { vec![self.folder.join(name)] };
        }
        let picked: Vec<PathBuf> =
            self.chosen.iter().filter_map(|i| self.rows.get(*i)).filter(|r| r.folder == self.want.folders).map(|r| r.path.clone()).collect();
        if picked.is_empty() && self.want.folders { vec![self.folder.clone()] } else { picked }
    }

    /// The path field takes a folder to look in, or the whole path of a file.
    fn typed(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        match path.parent() {
            Some(folder) if !self.new && !self.want.folders && path.is_file() => self.finish(folder.to_path_buf(), vec![path], window, cx),
            _ => {
                // The keyboard goes on to the list, or to the name of the new file.
                match &self.name {
                    Some(n) => n.clone().update(cx, |n, cx| n.focus_all(window, cx)),
                    None => window.focus(&self.focus, cx),
                }
                self.go(path, cx)
            }
        }
    }

    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = self.result(cx);
        if !paths.is_empty() {
            let folder = self.whole.as_deref().and_then(Path::parent).unwrap_or(&self.folder).to_path_buf();
            self.finish(folder, paths, window, cx);
        }
    }

    fn finish(&mut self, folder: PathBuf, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let then = self.then.clone();
        window.defer(cx, move |window, cx| {
            prefs::set(cx, |p| p.last_folder = Some(folder));
            close_top(window, cx);
            then(paths, window, cx);
        });
    }

    /// A key in the list: arrows move, Shift adds to what is chosen, letters jump to a name, "/" begins a path.
    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &e.keystroke.modifiers;
        match e.keystroke.key.as_str() {
            "down" => self.step(1, m.shift, cx),
            "up" => self.step(-1, m.shift, cx),
            "backspace" => self.up(cx),
            "a" if m.secondary(cx) && self.want.many => {
                self.chosen = (0..self.rows.len()).filter(|i| self.rows[*i].folder == self.want.folders).collect();
                cx.notify();
            }
            "enter" => match self.chosen.last().copied() {
                Some(i) if self.rows.get(i).is_some_and(|r| r.folder) && !self.want.folders => self.click(i, true, false, window, cx),
                _ => self.accept(window, cx),
            },
            _ => {
                let Some(letters) = TypeAhead::letters(&e.keystroke).filter(|_| self.focus.is_focused(window)) else { return };
                if letters == "/" || letters == "~" {
                    let home = std::env::home_dir().filter(|_| letters == "~").map(|h| h.display().to_string());
                    self.at.update(cx, |i, cx| {
                        i.focus_all(window, cx);
                        i.set_text(home.unwrap_or(letters), cx);
                    });
                    return;
                }
                let names: Vec<SharedString> = self.rows.iter().map(|r| r.name.clone()).collect();
                let typed = self.letters.push(&letters, Instant::now()).to_string();
                if let Some(i) = jump_to(&names, &typed, self.chosen.last().copied(), |_| true) {
                    self.chosen = vec![i];
                    self.scroll.scroll_to_item(i, gpui::ScrollStrategy::Nearest);
                    cx.notify();
                }
            }
        }
    }

    fn step(&mut self, by: isize, grow: bool, cx: &mut Context<Self>) {
        let n = self.rows.len() as isize;
        if n == 0 {
            return;
        }
        let at = self.chosen.last().map_or(if by > 0 { 0 } else { n - 1 }, |i| (*i as isize + by).clamp(0, n - 1));
        let at = at as usize;
        if grow && self.want.many && self.rows[at].folder == self.want.folders {
            self.chosen.retain(|c| *c != at);
            self.chosen.push(at);
        } else {
            self.chosen = vec![at];
        }
        self.scroll.scroll_to_item(at, gpui::ScrollStrategy::Nearest);
        cx.notify();
    }
}

impl Files {
    fn up(&mut self, cx: &mut Context<Self>) {
        if let Some(up) = self.folder.parent().map(Path::to_path_buf) {
            self.go(up, cx);
        }
    }
}

impl Files {
    /// The words of the main answer.
    fn yes(&self) -> &'static str {
        if self.new {
            "Save"
        } else if self.want.folders {
            "Choose this folder"
        } else if self.want.is_media() {
            "Add"
        } else {
            "Open"
        }
    }
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let rows = self.rows.clone();
        let chosen = self.chosen.clone();
        let me = cx.entity();
        let list = virtual_list("files", rows.len(), &self.scroll, move |i, _, _| {
            let (r, me) = (&rows[i], me.clone());
            list_row(nth("file", i as u64), r.name.clone())
                .icon(if r.folder { "folder" } else { "file" })
                .chosen(chosen.contains(&i))
                .when(!r.folder, |d| d.fact(size_name(r.size)))
                .on_click(move |e, window, cx| {
                    me.update(cx, |s, cx| s.click(i, e.click_count() == 2, e.modifiers().secondary(cx) || e.modifiers().shift, window, cx))
                })
        });
        let body = match &self.error {
            Some(e) => placeholder(e.clone(), None, cx).into_any_element(),
            None if self.rows.is_empty() && self.reading.is_some() => div().into_any_element(),
            None if self.rows.is_empty() => {
                let text: SharedString = match self.hidden {
                    1 if self.want.folders => "One file, and no folder in it.".into(),
                    n if n > 0 && self.want.folders => format!("{n} files, and no folder among them.").into(),
                    _ if self.new || self.want.folders => "This folder is empty.".into(),
                    _ => "No file here can be used. Look in another folder.".into(),
                };
                placeholder(text, None, cx).into_any_element()
            }
            None => list,
        };
        let yes = self.yes();
        let ready = !self.result(cx).is_empty();
        // The sheet itself takes the focus of its layer, or no key reaches the list.
        v().track_focus(&self.focus).on_key_down(cx.listener(|s, e: &KeyDownEvent, window, cx| s.key(e, window, cx)))
        .w(px(640.))
        .h(px(480.))
        .p(px(20.))
        .gap(px(12.))
        .rounded(R_POP)
        .bg(t.pop)
        .border(BW)
        .border_color(t.line2)
        .shadow(t.shadow_pop.boxes())
        .text_color(t.text)
        .child(s.title.on(div()).child(self.want.title.clone()))
        .child(
            h().gap(px(4.))
                .child(icon_button("up", "arrow-up").tip("Folder above, Backspace").on_click(cx.listener(|s, _, _, cx| s.up(cx))))
                .child(icon_button("home", "home").tip("Home folder").on_click(cx.listener(|s, _, _, cx| {
                    if let Some(home) = std::env::home_dir() {
                        s.go(home, cx);
                    }
                })))
                .child(div().flex_1().child(field(&self.at))),
        )
        .child(div().flex_1().min_h_0().p(px(4.)).rounded(R_FIELD).bg(t.bg).child(body))
        .children(self.name.as_ref().map(|n| field(n)))
        .child(
            h().gap(px(8.))
                .when(self.want.many, |d| d.child(s.label.on(div()).text_color(t.dim).child("Hold Ctrl or Shift to choose several")))
                .child(spacer())
                .when(self.want.is_media() && (self.hidden > 0 || self.every), |d| {
                    d.child(button("every", if self.every { "Only footage" } else { "Show all files" }).ghost().on_click(cx.listener(|s, _, _, cx| {
                        s.every = !s.every;
                        s.go(s.folder.clone(), cx);
                    })))
                })
                .child(button("cancel", "Cancel").on_click(|_, window, cx| {
                    window.defer(cx, |window, cx| _ = close_top(window, cx));
                }))
                .child(
                    button("open", yes)
                        .primary()
                        .key("Enter")
                        .off((!ready).then(|| if self.new { "Give the file a name first" } else { "Choose a file first" }.into()))
                        .on_click(cx.listener(|s, _, window, cx| s.accept(window, cx))),
                ),
        )
    }
}

fn cannot_open(folder: &Path, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("There is no folder or file {}.", folder.display()),
        std::io::ErrorKind::PermissionDenied => "You may not open this folder.".into(),
        _ => "This folder could not be opened.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_name(512), "512 B");
        assert_eq!(size_name(1_240_000), "1.2 MB");
        assert_eq!(size_name(734_000_000), "734 MB");
    }

    #[test]
    fn only_wanted_files_are_listed() {
        let w = Want::file("Open", vec!["vvproj", "otio"]);
        assert!(w.takes(Path::new("a/film.OTIO")) && !w.takes(Path::new("a/film.mp4")) && !w.takes(Path::new("film")));
        let media = Want::media("Import");
        assert!(media.takes(Path::new("a/film.MOV")) && !media.takes(Path::new("a/notes.md")));
        let any = Want { title: "Save".into(), folders: false, many: false, extensions: vec![] };
        assert!(any.takes(Path::new("a/notes.md")));
    }
}
