#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

macro_rules! key {
    ($k:literal) => {
        if cfg!(target_os = "macos") { concat!("cmd-", $k) } else { concat!("ctrl-", $k) }
    };
}

mod ai;
mod assets;
mod canvas;
mod commands;
mod documents;
mod extra;
mod figma;
mod keymap;
mod memory;
mod modes;
mod motion;
mod overlays;
mod panels;
mod shell;
mod site;
#[cfg(test)]
mod tests;
mod theme;
mod thumbs;
mod ui;
mod workspace;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt;
use gpui::{App, Bounds, Focusable, TaskExt, TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions, point, prelude::*, px, size};
use vouy_design_core::bridge::{self, OpenRequest};
use vouy_design_core::cli::{self, Command};
use vouy_design_core::prefs::Prefs;

use commands::{Cmd, Run};
use documents::FileState;
use panels::left::LeftTab;
use workspace::Workspace;

static STARTED: AtomicBool = AtomicBool::new(false);

fn main() {
    #[cfg(windows)]
    use_terminal();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    // Agents that work here reach the tools of the open design through this program.
    if args.first().is_some_and(|a| a == vouy_design_agents::link::COMMAND) {
        let code = match vouy_design_agents::link::pump() {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
        std::process::exit(code);
    }
    let request = match cli::parse(&args) {
        Ok(Command::Window(request)) => request,
        Ok(command) => std::process::exit(cli::run(command)),
        Err(e) => {
            eprintln!("vouy-design: {e}");
            std::process::exit(2);
        }
    };
    // Without a display the window library would wait for ever and show nothing.
    if cfg!(target_os = "linux") && !has_display(|name| std::env::var_os(name)) {
        stop("There is no desktop to open a window on. The commands export, check and mcp work without one.");
    }
    explain_early_panics();
    memory::prepare();
    let app = gpui_platform::application().with_assets(assets::Assets);
    // macOS hands over files that are opened in Finder this way.
    let (send, mut opened) = futures::channel::mpsc::unbounded();
    app.on_open_urls(move |urls| {
        let _ = send.unbounded_send(urls);
    });
    app.run(move |cx: &mut App| {
        STARTED.store(true, Ordering::Relaxed);
        start(cx);
        if let Err(e) = bridge::publish_install() {
            eprintln!("vouy-design: vo.uy will not find this app: {e}");
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        open_first(request, cx);
        cx.activate(true);
        cx.spawn(async move |cx| {
            while let Some(urls) = opened.next().await {
                cx.update(|cx| urls.iter().filter_map(|url| file_of(url)).for_each(|path| open_file(path, cx)));
            }
        })
        .detach();
    });
}

fn has_display(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// Until the first window can open, a panic is a desktop or driver that could not be reached. It gets a message instead of a trace.
fn explain_early_panics() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if STARTED.load(Ordering::Relaxed) {
            usual(info);
        } else {
            let text = info.payload_as_str().unwrap_or("no reason was given").lines().next().unwrap_or_default();
            stop(&format!("The desktop could not be reached. {text}"));
        }
    }));
}

/// Without a window nobody could see or close the app, so it says why and ends.
fn stop(reason: &str) -> ! {
    eprintln!("vouy-design: {reason}");
    #[cfg(windows)]
    show_error(&format!("{reason}\n\nvo.uy Design needs a graphics driver with Direct3D 11."));
    std::process::exit(1);
}

#[cfg(windows)]
fn show_error(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: *mut std::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    const ERROR_ICON: u32 = 0x10;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide("vo.uy Design"));
    // SAFETY: both texts end in zero and live until the call returns, and no owner is allowed.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), ERROR_ICON) };
}

/// The path of a `file://` address. Every other kind of address is ignored.
fn file_of(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let bytes = rest.strip_prefix("localhost").unwrap_or(rest).as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(out).ok()?;
    // The path of `file:///C:/a` starts behind the third slash.
    let path = PathBuf::from(if cfg!(windows) { text.strip_prefix('/')? } else { &text });
    path.is_absolute().then_some(path)
}

/// Uses a window that is still empty, else a new one.
fn open_file(path: PathBuf, cx: &mut App) {
    let empty = cx.windows().into_iter().filter_map(|w| w.downcast::<Workspace>()).find(|w| w.read(cx).is_ok_and(|this| this.is_untouched()));
    match empty {
        Some(window) => {
            let _ = window.update(cx, |this, window, cx| {
                this.load(&path, cx);
                window.activate_window();
            });
        }
        None => open_window(OpenRequest { path: Some(path), ..Default::default() }, cx),
    }
}

/// A program with windows has no output of its own, so that of the terminal it was started from is used.
#[cfg(windows)]
fn use_terminal() {
    use std::os::windows::io::AsRawHandle;
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    if std::io::stdout().as_raw_handle().is_null() {
        // SAFETY: the call takes a number and only changes which console this process uses.
        unsafe { AttachConsole(u32::MAX) };
    }
}

/// What every window needs once: fonts, colours, keys and the menu bar of macOS.
pub fn start(cx: &mut App) {
    assets::load_fonts(cx);
    let prefs = Prefs::load();
    theme::Theme::apply(prefs.theme, cx);
    ui::recall(&prefs, cx);
    ui::field::bind_keys(cx);
    commands::set_keymap(prefs.figma_keys, &prefs.shortcuts);
    commands::bind_keys(cx);
    use gpui::{Menu, MenuItem};
    let item = |cmd: Cmd| MenuItem::action(cmd.label(), Run(cmd));
    let menu = |name: &'static str, items| Menu { name: name.into(), items, disabled: false };
    cx.set_menus(vec![
        menu("vo.uy Design", vec![item(Cmd::About), MenuItem::separator(), item(Cmd::Quit)]),
        menu(
            "File",
            vec![
                item(Cmd::New),
                item(Cmd::Open),
                MenuItem::separator(),
                item(Cmd::Save),
                item(Cmd::SaveAs),
                MenuItem::separator(),
                item(Cmd::Import),
                item(Cmd::Extra(crate::extra::ExtraCmd::Recreate(crate::extra::recreate::Source::File))),
                item(Cmd::ImportFolder),
                item(Cmd::Export),
                item(Cmd::ExportAll),
                item(Cmd::ExportWeb),
                item(Cmd::ExportSite),
                item(Cmd::ExportGif),
                item(Cmd::Motion(crate::motion::MotionCmd::Video)),
            ],
        ),
        menu("Edit", [Cmd::Undo, Cmd::Redo, Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::Duplicate, Cmd::Delete, Cmd::SelectAll].map(item).into()),
        menu(
            "View",
            [Cmd::ZoomIn, Cmd::ZoomOut, Cmd::ZoomFit, Cmd::ZoomActual, Cmd::Panels, Cmd::Palette, Cmd::Tab(LeftTab::Review), Cmd::Preview].map(item).into(),
        ),
        menu("Help", vec![item(Cmd::Shortcuts)]),
    ]);
}

fn window_options(cx: &App) -> WindowOptions {
    let linux = cfg!(target_os = "linux");
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(820.)), cx))),
        titlebar: Some(TitlebarOptions {
            title: Some("vo.uy Design".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(18.), px(22.))),
        }),
        window_min_size: Some(size(px(720.), px(480.))),
        window_decorations: linux.then_some(gpui::WindowDecorations::Client),
        window_background: if linux { WindowBackgroundAppearance::Transparent } else { WindowBackgroundAppearance::Opaque },
        app_id: Some(bridge::APP_ID.into()),
        ..Default::default()
    }
}

pub fn open_window(request: OpenRequest, cx: &mut App) {
    let options = window_options(cx);
    cx.open_window(options, move |window, cx| build(request, window, cx)).detach_and_log_err(cx);
}

/// Opens a design in a window of its own, with the AI bar.
pub fn open_beside(request: OpenRequest, cx: &mut App) {
    let options = window_options(cx);
    let opened = cx.open_window(options, move |window, cx| {
        let view = build(request, window, cx);
        view.update(cx, |this, cx| this.ai_open(window, cx));
        view
    });
    opened.detach_and_log_err(cx);
}

/// Opens a copy that was left behind by a crash.
pub fn open_recovered(entry: vouy_design_core::recovery::Entry, cx: &mut App) {
    let options = window_options(cx);
    let opened = cx.open_window(options, move |window, cx| {
        let view = build(OpenRequest::default(), window, cx);
        view.update(cx, |this, cx| this.recover(&entry, cx));
        view
    });
    opened.detach_and_log_err(cx);
}

/// The first window offers work that was left behind by a crash, and shows the start screen when it was given nothing to open.
fn open_first(request: OpenRequest, cx: &mut App) {
    let options = window_options(cx);
    let home = request.path.is_none() && request.project.is_none() && request.task.is_none();
    let opened = cx.open_window(options, move |window, cx| {
        let view = build(request, window, cx);
        if home {
            view.update(cx, |this, cx| this.show_home(cx));
        }
        let pending = FileState::pending();
        if !pending.is_empty() {
            view.update(cx, |this, _| this.dialog = Some(overlays::dialogs::Dialog::Recover(pending, None)));
        }
        view
    });
    cx.spawn(async move |_| {
        if let Err(e) = opened.await {
            stop(&format!("The window could not be opened: {e:#}"));
        }
    })
    .detach();
}

pub fn build(request: OpenRequest, window: &mut gpui::Window, cx: &mut App) -> gpui::Entity<Workspace> {
    let view = cx.new(|cx| Workspace::new(request, window, cx));
    let focus = view.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
    view
}

/// Closes every window that has nothing to lose. The others ask, and keep the app open.
pub fn quit(cx: &mut App) {
    cx.defer(|cx| {
        for window in cx.windows() {
            let Some(window) = window.downcast::<Workspace>() else { continue };
            let _ = window.update(cx, |this, window, cx| {
                if this.may_close(window, cx) {
                    window.remove_window();
                }
            });
        }
    });
}

#[cfg(test)]
mod start_tests {
    use super::*;

    #[test]
    fn a_window_needs_a_display() {
        let with = |set: &'static str, value: &'static str| has_display(move |name| (name == set).then(|| value.into()));
        assert!(with("DISPLAY", ":0") && with("WAYLAND_DISPLAY", "wayland-0"));
        assert!(!with("DISPLAY", "") && !with("HOME", "/"));
    }

    #[test]
    fn only_file_addresses_open() {
        let root = if cfg!(windows) { "C:/" } else { "/" };
        let slash = if cfg!(windows) { "/" } else { "" };
        assert_eq!(file_of(&format!("file://{slash}{root}a/My%20poster%C3%A9.vouydesign")), Some(format!("{root}a/My poster\u{e9}.vouydesign").into()));
        assert_eq!(file_of(&format!("file://localhost{slash}{root}a.svg")), Some(format!("{root}a.svg").into()));
        for bad in ["https://example.com/a.svg", "file://other/a.svg", "file:///a%2", "file:///a%zz", "/a.svg"] {
            assert_eq!(file_of(bad), None, "{bad}");
        }
    }
}
