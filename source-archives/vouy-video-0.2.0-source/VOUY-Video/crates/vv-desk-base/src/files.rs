//! Opening, saving, importing and the small dialogs around them. File dialogs are those of the system; where there is
//! none, the app shows a simple one of its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, PathPromptOptions, Window, px};
use vv_core::edit::{ClipPatch, Edge};
use vv_core::model::{Speed, TrackKind};
use vv_core::persist::EXTENSION;
use vv_core::{Command, Id};
use vv_engine::interchange::{Format, Report, Target};

use crate::commands::complain;
use crate::file_dialog::{self, Want};
use crate::forms::{self, Fields};
use crate::state::{Page, app};
use crate::ui::{Item, Look, Place, Tone, answer, dialog, item, open_menu, submenu, toast, toast_with};
use crate::asks::new_project as form;
use crate::prefs;

/// The name of a film that has none yet. The first save gives it the name of its file.
pub const UNTITLED: &str = "Untitled film";

/// The files that hold a timeline of another editor.
const TIMELINES: [&str; 5] = ["fcpxml", "fcpxmld", "xml", "otio", "edl"];
const CAPTIONS: [&str; 4] = ["srt", "vtt", "ass", "txt"];

/// Asks about unsaved work, then goes on. Runs `then` at once when nothing would be lost.
pub fn guard(window: &mut Window, cx: &mut App, then: impl Fn(&mut Window, &mut App) + Clone + 'static) {
    let state = app(cx);
    let s = state.read(cx);
    if s.page != Page::Editor || !s.session.is_dirty() {
        return then(window, cx);
    }
    let name = s.project.name.clone();
    let after = then.clone();
    let answers = vec![
        answer("Cancel", Look::Ghost, |_, _| {}),
        answer("Do not save", Look::Danger, move |window, cx| after(window, cx)),
        answer("Save", Look::Primary, move |window, cx| {
            let then = then.clone();
            save_first(window, cx, move |window, cx| then(window, cx));
        }),
    ];
    dialog("Save your changes?", format!("{name} has changes that are not saved. They are lost if you do not save them."), answers, window, cx);
}

/// Runs `work` away from the window and hands the result to `then`, with the window.
fn later<T: Send + 'static>(
    window: &mut Window,
    cx: &mut App,
    work: impl FnOnce(&vv_engine::Session) -> T + Send + 'static,
    then: impl FnOnce(T, &mut Window, &mut App) + 'static,
) {
    let handle = window.window_handle();
    app(cx).update(cx, |s, cx| {
        s.run(
            work,
            move |_, out, cx| {
                cx.defer(move |cx| {
                    handle.update(cx, |_, window, cx| then(out, window, cx)).ok();
                });
            },
            cx,
        );
    });
}

pub fn new_project(window: &mut Window, cx: &mut App) {
    form::open(window, cx);
}

pub fn open(window: &mut Window, cx: &mut App) {
    let extensions: Vec<&'static str> = std::iter::once(EXTENSION).chain(TIMELINES).collect();
    pick(Want::file("Open a film", extensions), window, cx, |paths, window, cx| {
        if let Some(p) = paths.first() {
            open_path(p, window, cx);
        }
    });
}

fn extension(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Opens a film, or the timeline of another editor as a new film.
pub fn open_path(path: &Path, window: &mut Window, cx: &mut App) {
    let p = path.to_path_buf();
    if TIMELINES.contains(&extension(path).as_str()) {
        return open_timeline(p, window, cx);
    }
    later(
        window,
        cx,
        move |s| s.open(&p),
        |r, window, cx| match r {
            Ok(()) => app(cx).update(cx, |s, cx| s.set_page(Page::Editor, cx)),
            Err(e) => dialog("The film could not be opened", e.to_string(), vec![answer("Close", Look::Primary, |_, _| {})], window, cx),
        },
    );
}

fn open_timeline(path: PathBuf, window: &mut Window, cx: &mut App) {
    later(
        window,
        cx,
        move |s| s.open_timeline(&path),
        |r, window, cx| match r {
            Ok(report) => {
                app(cx).update(cx, |s, cx| s.set_page(Page::Editor, cx));
                show_report("The timeline is open", &report, window, cx);
            }
            Err(e) => dialog("The timeline could not be opened", e.to_string(), vec![answer("Close", Look::Primary, |_, _| {})], window, cx),
        },
    );
}

fn show_report(title: &str, r: &Report, window: &mut Window, cx: &mut App) {
    if r.changed.is_empty() && r.lost.is_empty() {
        return toast(Tone::Good, format!("{title}. Everything came along."), cx);
    }
    let list = |name: &str, v: &[String]| {
        if v.is_empty() {
            return String::new();
        }
        let more = if v.len() > 8 { format!("\nand {} more", v.len() - 8) } else { String::new() };
        format!("{name}\n{}{more}\n\n", v.iter().take(8).cloned().collect::<Vec<_>>().join("\n"))
    };
    let text = list("Different:", &r.changed) + &list("Left out:", &r.lost);
    dialog(title.to_string(), text.trim_end().to_string(), vec![answer("Close", Look::Primary, |_, _| {})], window, cx);
}

pub fn save(window: &mut Window, cx: &mut App) {
    save_first(window, cx, |_, cx| toast(Tone::Good, "Saved.", cx));
}

/// Saves the film, under a name the person gives when it has none, and then does the rest.
pub fn save_first(window: &mut Window, cx: &mut App, then: impl Fn(&mut Window, &mut App) + Clone + 'static) {
    if app(cx).read(cx).path.is_none() {
        return save_as_then(window, cx, then);
    }
    later(
        window,
        cx,
        |s| s.save(None),
        move |r, window, cx| match r {
            Ok(_) => then(window, cx),
            Err(e) => complain(e, cx),
        },
    );
}

pub fn save_as(window: &mut Window, cx: &mut App) {
    save_as_then(window, cx, |_, cx| toast(Tone::Good, "Saved.", cx));
}

fn save_as_then(window: &mut Window, cx: &mut App, then: impl Fn(&mut Window, &mut App) + Clone + 'static) {
    let name = app(cx).read(cx).project.name.clone();
    pick_new("Save the film", &format!("{name}.{EXTENSION}"), window, cx, move |path, window, cx| {
        let then = then.clone();
        later(
            window,
            cx,
            move |s| {
                if let Some(name) = path.file_stem().map(|n| n.to_string_lossy().into_owned()).filter(|n| s.project().name == UNTITLED && n != UNTITLED) {
                    s.apply("user", Command::RenameProject { name }).ok();
                }
                s.save(Some(&path))
            },
            move |r, window, cx| match r {
                Ok(_) => then(window, cx),
                Err(e) => complain(e, cx),
            },
        );
    });
}

pub fn import_media(window: &mut Window, cx: &mut App) {
    pick(Want::media("Add footage"), window, cx, add);
}

pub fn import_folder(window: &mut Window, cx: &mut App) {
    pick(Want::folder("Add a folder"), window, cx, add);
}

/// Footage for the film that is open, or for a new one while none is.
fn add(paths: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    if app(cx).read(cx).page == Page::Start {
        return crate::asks::dashboard::drop_files(paths, window, cx);
    }
    app(cx).update(cx, |s, cx| s.import(paths, None, |_, _, _| {}, cx));
}

pub fn import_timeline(window: &mut Window, cx: &mut App) {
    guard(window, cx, |window, cx| {
        pick(Want::file("Open a timeline from another editor", TIMELINES.to_vec()), window, cx, |paths, window, cx| {
            if let Some(p) = paths.into_iter().next() {
                open_timeline(p, window, cx);
            }
        })
    });
}

pub fn import_captions(window: &mut Window, cx: &mut App) {
    pick(Want::file("Add captions from a file", CAPTIONS.to_vec()), window, cx, |paths, window, cx| {
        let Some(p) = paths.into_iter().next() else { return };
        let sequence = app(cx).read(cx).project.active_sequence;
        later(
            window,
            cx,
            move |s| s.import_captions("user", sequence, &p),
            |r, _, cx| match r {
                Ok(_) => toast(Tone::Good, "The captions are on their own track.", cx),
                Err(e) => complain(e, cx),
            },
        );
    });
}

/// Writes a caption track to a file.
pub fn export_captions(track: Id, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let (sequence, name) = (s.project.active_sequence, s.project.name.clone());
    pick_new("Export captions", &format!("{name}.srt"), window, cx, move |path, window, cx| {
        let shown = path.clone();
        later(window, cx, move |s| s.export_captions(sequence, track, &path), move |r, _, cx| done(r, "The captions were exported.", shown, cx));
    });
}

/// Tells how writing a file went, with a way to see it.
fn done(r: Result<(), String>, text: &str, path: PathBuf, cx: &mut App) {
    match r {
        Ok(()) => toast_with(Tone::Good, text.to_string(), "Show file", move |_, cx| cx.reveal_path(&path), cx),
        Err(e) => complain(e, cx),
    }
}

/// Asks for the program first, then for one of its formats, the best one first.
pub fn export_timeline(window: &mut Window, cx: &mut App) {
    let items: Vec<Item> = Target::ALL
        .into_iter()
        .map(|target| {
            let mut formats: Vec<Item> =
                target.formats().iter().map(|f| item(f.name(), move |window, cx| export_timeline_as(*f, target, window, cx)).into()).collect();
            if target == Target::Resolve {
                formats.insert(0, Item::Heading("Not checked in the program itself".into()));
            }
            submenu(target.label(), None, formats)
        })
        .collect();
    open_menu(Place::Centre, items, window, cx);
}

fn export_timeline_as(format: Format, target: Target, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let (sequence, name) = (s.project.active_sequence, s.project.name.clone());
    pick_new("Export the timeline", &format!("{name}.{}", format.extension()), window, cx, move |path, window, cx| {
        later(
            window,
            cx,
            move |s| s.export_timeline_for(format, target, sequence, &path),
            |r, window, cx| match r {
                Ok(report) => show_report("The timeline was exported", &report, window, cx),
                Err(e) => complain(e, cx),
            },
        );
    });
}

pub fn save_still(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let (sequence, frame, name) = (s.project.active_sequence, s.playhead(), s.project.name.clone());
    let at = s.sequence().settings.rate.timecode(frame).replace([':', ';'], "-");
    pick_new("Save the current frame", &format!("{name} {at}.png"), window, cx, move |path, window, cx| {
        let shown = path.clone();
        later(window, cx, move |s| s.save_still(sequence, frame, &path), move |r, _, cx| done(r, "The frame was saved.", shown, cx));
    });
}

pub fn collect(window: &mut Window, cx: &mut App) {
    pick(Want::folder("Collect the files of the film in a folder"), window, cx, |paths, _, cx| {
        if let Some(p) = paths.into_iter().next() {
            app(cx).read(cx).session.collect(p);
            toast(Tone::Info, "The files are being copied. The top bar shows how far it is.", cx);
        }
    });
}

/// Lets the user find a file that moved. Others in the same folder are found with it.
pub fn relink(media: Id, window: &mut Window, cx: &mut App) {
    let Some(m) = app(cx).read(cx).project.media(media).cloned() else { return };
    let title = format!("Find {}", m.name);
    pick(Want::media(title), window, cx, move |paths, window, cx| {
        let Some(p) = paths.into_iter().next() else { return };
        later(
            window,
            cx,
            move |s| s.relink(Some(media), &p),
            |r, _, cx| match r {
                Ok(0) => toast(Tone::Info, "The file is linked.", cx),
                Ok(n) => toast(Tone::Good, found_again(n), cx),
                Err(e) => complain(e, cx),
            },
        );
    });
}

fn found_again(n: usize) -> String {
    if n == 1 { "One file is found again.".into() } else { format!("{n} files are found again.") }
}

/// The files of the open film that are not where they were. It asks the disk for each file, so not in every frame.
fn missing(session: &vv_engine::Session) -> usize {
    session.project().media.iter().filter(|m| session.is_offline(m.id)).count()
}

/// Whether a file of the film is missing. For what a menu or the field offers.
pub fn any_missing(cx: &App) -> bool {
    let s = &app(cx).read(cx);
    s.project.media.iter().any(|m| s.session.is_offline(m.id))
}

fn missing_line(n: usize) -> String {
    match n {
        1 => "One file of this film is not where it was.".into(),
        n => format!("{n} files of this film are not where they were."),
    }
}

/// A film was opened: says how many of its files are missing, with the way to find them. It stays until it is answered.
pub fn tell_missing(cx: &mut App) {
    let session = app(cx).read(cx).session.clone();
    cx.spawn(async move |cx| {
        let (look, film) = (session.clone(), session.seen().project);
        let n = cx.background_executor().spawn(async move { missing(&look) }).await;
        cx.update(|cx| {
            if n > 0 && session.seen().project == film {
                toast_with(Tone::Bad, missing_line(n), "Look in a folder", relink_folder, cx);
            }
        });
    })
    .detach();
}

/// Looks through a folder for every file that is missing.
pub fn relink_folder(window: &mut Window, cx: &mut App) {
    pick(Want::folder("Choose the folder of the missing files"), window, cx, |paths, window, cx| {
        let Some(p) = paths.into_iter().next() else { return };
        later(
            window,
            cx,
            move |s| s.relink(None, &p),
            |r, _, cx| match r {
                Ok(0) => toast(Tone::Warn, "None of the missing files are in this folder.", cx),
                Ok(n) => toast(Tone::Good, found_again(n), cx),
                Err(e) => complain(e, cx),
            },
        );
    });
}

// Dialogs of the system

/// Set when the system could not show its file dialog. Asking again would take seconds each time.
static NO_SYSTEM_DIALOG: AtomicBool = AtomicBool::new(false);

/// Linux shows its file dialog through the session bus, and without a bus the question only runs into a timeout.
fn system_dialog() -> bool {
    if NO_SYSTEM_DIALOG.load(Ordering::Relaxed) {
        return false;
    }
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    !cfg!(any(target_os = "linux", target_os = "freebsd"))
        || set("DBUS_SESSION_BUS_ADDRESS").is_some()
        || set("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("bus").exists())
}

/// Asks for files or a folder. `then` runs only when something was chosen.
pub fn pick(want: Want, window: &mut Window, cx: &mut App, then: impl Fn(Vec<PathBuf>, &mut Window, &mut App) + 'static) {
    if !system_dialog() {
        return file_dialog::open(want, window, cx, then);
    }
    let options = PathPromptOptions { files: !want.folders, directories: want.folders, multiple: want.many, prompt: Some(want.title.clone()) };
    let answer = cx.prompt_for_paths(options);
    window
        .spawn(cx, async move |cx| {
            let r = answer.await;
            cx.update(|window, cx| match r {
                Ok(Ok(Some(paths))) if !paths.is_empty() => then(paths, window, cx),
                Ok(Ok(_)) | Err(_) => {}
                Ok(Err(_)) => {
                    NO_SYSTEM_DIALOG.store(true, Ordering::Relaxed);
                    file_dialog::open(want, window, cx, then)
                }
            })
            .ok();
        })
        .detach();
}

/// Asks where to write a new file.
pub fn pick_new(title: &str, name: &str, window: &mut Window, cx: &mut App, then: impl Fn(PathBuf, &mut Window, &mut App) + 'static) {
    let folder = app(cx)
        .read(cx)
        .path
        .as_ref()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .or_else(|| prefs::get(cx).last_folder.clone())
        .filter(|p| p.is_dir())
        .or_else(std::env::home_dir)
        .unwrap_or_default();
    // Names come from the project and may hold signs that no file system takes.
    let name: String = name.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let title = title.to_string();
    if !system_dialog() {
        return file_dialog::open_new(title, folder, name, window, cx, then);
    }
    let answer = cx.prompt_for_new_path(&folder, Some(&name));
    window
        .spawn(cx, async move |cx| {
            let r = answer.await;
            cx.update(|window, cx| match r {
                Ok(Ok(Some(path))) => then(path, window, cx),
                Ok(Ok(None)) | Err(_) => {}
                Ok(Err(_)) => {
                    NO_SYSTEM_DIALOG.store(true, Ordering::Relaxed);
                    file_dialog::open_new(title, folder, name, window, cx, then)
                }
            })
            .ok();
        })
        .detach();
}

// Small forms

pub fn rename_project(window: &mut Window, cx: &mut App) {
    let name = app(cx).read(cx).project.name.clone();
    forms::ask("Rename the film", "Name", &name, "Rename", window, cx, |name, _, cx| {
        app(cx).update(cx, |s, cx| _ = s.edit(Command::RenameProject { name }, cx));
    });
}

pub fn rename_clip(window: &mut Window, cx: &mut App) {
    let Some((_, c)) = app(cx).read(cx).primary() else { return };
    let name = c.name.clone();
    forms::ask("Rename the clip", "Name", &name, "Rename", window, cx, |name, _, cx| {
        app(cx).update(cx, |s, cx| s.patch_clips(ClipPatch { name: Some(name), ..Default::default() }, cx));
    });
}

pub fn new_sequence(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let settings = s.sequence().settings.clone();
    let name = format!("Sequence {}", s.sequences().len() + 1);
    forms::ask("New sequence", "Name", &name, "Create", window, cx, move |name, _, cx| {
        let settings = settings.clone();
        app(cx).update(cx, |s, cx| {
            let id = s.project.next_id;
            s.edit_all("New sequence", vec![Command::AddSequence { name, settings: Some(settings) }, Command::SetActiveSequence { id }], cx);
            s.set_clips(vec![], cx);
        });
    });
}

pub fn edit_marker(window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let Some(m) = s.selection.marker.and_then(|id| s.sequence().markers.iter().find(|m| m.id == id)).cloned() else { return };
    let rate = s.sequence().settings.rate;
    let fields =
        Fields::new().text("Name", &m.name).lines("Note", &m.note).label("Label", m.color).number("Length", rate.seconds(m.duration), 0., 36000., "s");
    forms::open("Marker", "", fields, "Save", window, cx, move |v, _, cx| {
        let c = Command::UpdateMarker {
            id: m.id,
            frame: None,
            name: Some(v.text(0)),
            note: Some(v.text(1)),
            color: Some(v.number(2) as u8),
            duration: Some(rate.frames(v.number(3))),
        };
        app(cx).update(cx, |s, cx| _ = s.edit(c, cx));
    });
}

pub fn change_speed(window: &mut Window, cx: &mut App) {
    let Some((_, c)) = app(cx).read(cx).primary() else { return };
    let was = c.speed.clone();
    let fields = Fields::new()
        .number("Speed", was.rate * 100., 1., 10000., "%")
        .toggle("Play backwards", was.reverse)
        .toggle("Keep the pitch of the sound", was.keep_pitch)
        .choice("New frames", &["Repeated", "Blended", "Drawn"], was.fill as usize)
        .toggle("Move the clips after it", true);
    forms::open("Change speed", "", fields, "Change", window, cx, move |v, _, cx| {
        use vv_core::model::FrameFill::*;
        let speed = Speed {
            rate: v.number(0) / 100.,
            reverse: v.on(1),
            keep_pitch: v.on(2),
            fill: [Nearest, Blend, OpticalFlow][v.number(3) as usize],
            freeze: false,
            ramp: None,
        };
        app(cx).update(cx, |s, cx| s.set_speed(speed, v.on(4), cx));
    });
}

/// Size and frame rate of the open sequence.
pub fn project_settings(window: &mut Window, cx: &mut App) {
    form::open_settings(window, cx);
}

/// Trims one edge of a clip to a typed length.
pub fn set_length(clip: Id, window: &mut Window, cx: &mut App) {
    let s = app(cx).read(cx);
    let Some((_, c)) = s.sequence().find_clip(clip) else { return };
    let (start, now, rate, film) = (c.start, c.duration, s.sequence().settings.rate, s.sequence().duration());
    forms::ask("Change length", "Timecode, seconds such as 2.5, or +12 for frames more", &rate.timecode(c.duration), "Change", window, cx, move |text, _, cx| {
        match crate::ui::typed_timecode(&text, now, rate, film).filter(|n| *n > 0) {
            Some(n) => app(cx).update(cx, |s, cx| _ = s.edit(Command::Trim { id: clip, edge: Edge::End, to: start + n, ripple: true, linked: true }, cx)),
            None => toast(Tone::Warn, format!("\"{text}\" is not a length. Type 00:00:02:12, 2.5 or +12."), cx),
        }
    });
}

pub fn rename_track(track: Id, window: &mut Window, cx: &mut App) {
    let Some(t) = app(cx).read(cx).sequence().track(track).cloned() else { return };
    forms::ask("Rename the track", "Name", &t.name, "Rename", window, cx, move |name, _, cx| {
        let patch = vv_core::edit::TrackPatch { name: Some(name), ..Default::default() };
        app(cx).update(cx, |s, cx| _ = s.edit(Command::UpdateTrack { id: track, patch }, cx));
    });
}

/// The caption tracks of the open sequence, for the export menu.
pub fn caption_tracks(cx: &App) -> Vec<(Id, String)> {
    app(cx).read(cx).sequence().tracks_of(TrackKind::Caption).map(|t| (t.id, t.name.clone())).collect()
}

/// A plain window-sized dialog width for forms.
pub const FORM: gpui::Pixels = px(380.);
