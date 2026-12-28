//! The program V-O-U-Y VIDEO: the frame, the regions of the window, and what the command line asks for.
//!
//! The window is cut into crates that build apart. [`vv_desk_base`] holds what all share, `vv-desk-frame` the window
//! itself, and every region has a crate of its own that is a feature here, on by default. [`register`] is the one
//! list of them. `docs/architecture.md` tells where to look when you add something.

pub mod demo;

pub use vv_desk_base::*;
pub use vv_desk_frame::shell;

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, px, size};
use vv_engine::Folders;

use crate::registry::Registry;

/// Every region of the window. A new region is a line here and a feature in `Cargo.toml`.
pub fn register(r: &mut Registry) {
    vv_desk_frame::register(r);
    #[cfg(feature = "ai")]
    vv_desk_ai::register(r);
    #[cfg(feature = "bottom")]
    vv_desk_bottom::register(r);
    #[cfg(feature = "cameras")]
    vv_desk_cameras::register(r);
    #[cfg(feature = "colour")]
    vv_desk_colour::register(r);
    #[cfg(feature = "details")]
    vv_desk_details::register(r);
    #[cfg(feature = "effects")]
    vv_desk_effects::register(r);
    #[cfg(feature = "export")]
    vv_desk_export::register(r);
    #[cfg(feature = "lists")]
    vv_desk_lists::register(r);
    #[cfg(feature = "masks")]
    vv_desk_masks::register(r);
    #[cfg(feature = "motion")]
    vv_desk_motion::register(r);
    #[cfg(feature = "picture")]
    vv_desk_picture::register(r);
    #[cfg(feature = "settings")]
    vv_desk_settings::register(r);
    #[cfg(feature = "sound")]
    vv_desk_sound::register(r);
    #[cfg(feature = "start")]
    vv_desk_start::register(r);
    #[cfg(feature = "strip")]
    vv_desk_strip::register(r);
    #[cfg(feature = "timeline")]
    vv_desk_timeline::register(r);
    #[cfg(feature = "words")]
    vv_desk_words::register(r);
    let _ = r;
}

const HELP: &str = "\
V-O-U-Y VIDEO, a video editor

vouy-video [PROJECT or MEDIA FILES]
  --demo-ui [FOLDER]  open an example project, made from the media in FOLDER if you name one
  --demo-clips N      open a project with N clips, to measure speed
  --state NAME        with --demo-ui: open it at a place, such as colour or 17-colour; a wrong name lists them
  --window WxH        open the window at this size, such as 1440x900
  --light, --dark     use these colours this time
  --version           show the version
";

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Args {
    files: Vec<PathBuf>,
    demo: Option<Option<PathBuf>>,
    clips: Option<i64>,
    light: Option<bool>,
    state: Option<String>,
    window: Option<(f32, f32)>,
    say: Option<String>,
}

fn window_size(text: &str) -> Option<(f32, f32)> {
    let (w, h) = text.split_once('x')?;
    let side = |n: &str| n.parse::<u16>().ok().filter(|n| *n > 0).map(f32::from);
    Some((side(w)?, side(h)?))
}

fn read_args(args: impl Iterator<Item = String>) -> Args {
    let mut a = Args::default();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo-ui" => a.demo = Some(args.next_if(|n| !n.starts_with('-')).map(PathBuf::from)),
            "--demo-clips" => a.clips = args.next().and_then(|n| n.parse().ok()),
            "--state" => match args.next().filter(|n| demo::state(n).is_some()) {
                Some(name) => a.state = Some(name),
                None => a.say = Some(format!("--state needs one of: {}.\n", demo::names().collect::<Vec<_>>().join(", "))),
            },
            "--window" => match args.next().as_deref().and_then(window_size) {
                Some(size) => a.window = Some(size),
                None => a.say = Some("--window needs a size such as 1440x900.\n".into()),
            },
            "--light" => a.light = Some(true),
            "--dark" => a.light = Some(false),
            "--version" | "-V" => a.say = Some(concat!("V-O-U-Y VIDEO ", env!("CARGO_PKG_VERSION"), "\n").into()),
            "--help" | "-h" => a.say = Some(HELP.into()),
            flag if flag.starts_with("--") => a.say = Some(format!("Unknown option {flag}.\n\n{HELP}")),
            file => a.files.push(PathBuf::from(file)),
        }
    }
    a
}

/// Starts the app and returns when its window is closed.
pub fn run() -> std::process::ExitCode {
    // `vouy-video export`, `vouy-video mcp` and the like need no window.
    let words: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = vv_cli::run(&words, "vouy-video") {
        return code;
    }
    let args = read_args(words.into_iter());
    if let Some(text) = args.say {
        print!("{text}");
        return std::process::ExitCode::SUCCESS;
    }
    // A demo never touches the user's own settings and projects.
    let scratch = (args.demo.is_some() || args.clips.is_some()).then(|| std::env::temp_dir().join(format!("vouy-video-demo-{}", std::process::id())));
    let folders = scratch.as_ref().map_or_else(Folders::standard, |d| Folders::inside(d));
    let clean = scratch.clone();
    gpui_platform::application().with_assets(assets::Assets).run(move |cx| start(args, folders, scratch, cx));
    if let Some(d) = clean {
        std::fs::remove_dir_all(d).ok();
    }
    std::process::ExitCode::SUCCESS
}

fn start(args: Args, folders: Folders, scratch: Option<PathBuf>, cx: &mut App) {
    prefs::load(Some(folders.config.join("desktop.json")), cx);
    if let Some(light) = args.light {
        prefs::set(cx, |p| p.appearance = if light { theme::Appearance::Light } else { theme::Appearance::Dark });
    }
    theme::Theme::apply(prefs::get(cx).appearance, cx);
    assets::load_fonts(cx);
    ui::init(cx);
    let session = match agents::start(folders, cx) {
        Ok(app) => app.session.clone(),
        Err(e) => {
            eprintln!("V-O-U-Y VIDEO could not start: {e}");
            return cx.quit();
        }
    };
    session.set_auto_analyse(prefs::get(cx).auto_analyse);
    session.set_auto_light(prefs::get(cx).auto_light);
    if let Some(room) = prefs::get(cx).note::<f64>(prefs::LIGHT_ROOM) {
        session.set_light_limit((room * (1u64 << 30) as f64) as u64);
    }
    session.player().set_scrub_sound(prefs::get(cx).scrub_sound);
    state::start(session, cx);
    registry::init(register, cx);
    #[cfg(feature = "export")]
    vv_desk_export::begin(cx);
    let (preset, own) = (prefs::get(cx).shortcuts.clone(), prefs::get(cx).keys.clone());
    keymap::apply(&preset, &own, cx);
    #[cfg(target_os = "macos")]
    shell::native_menus(cx);

    let least = size(px(1024.), px(640.));
    let bounds = match (args.window, prefs::get(cx).window) {
        (Some((w, h)), _) => WindowBounds::Windowed(Bounds::new(point(px(0.), px(0.)), size(px(w), px(h)))),
        (None, Some((x, y, w, h, full))) => {
            let b = Bounds::new(point(px(x), px(y)), size(px(w).max(least.width), px(h).max(least.height)));
            // A screen that is gone must not take the window with it.
            let seen = cx.displays().iter().any(|d| d.bounds().intersects(&b)) || cx.displays().is_empty();
            let b = if seen { b } else { Bounds::centered(None, b.size, cx) };
            if full { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }
        }
        (None, None) => {
            let screen = cx.primary_display().map_or(size(px(1440.), px(900.)), |d| d.bounds().size);
            WindowBounds::Windowed(Bounds::centered(None, size((screen.width * 0.9).min(px(1680.)), (screen.height * 0.9).min(px(1050.))), cx))
        }
    };
    let options = WindowOptions {
        window_bounds: Some(bounds),
        window_min_size: Some(least),
        titlebar: Some(TitlebarOptions {
            title: Some("V-O-U-Y VIDEO".into()),
            appears_transparent: true,
            traffic_light_position: Some(point(px(14.), px(13.))),
        }),
        window_decorations: cfg!(target_os = "linux").then_some(gpui::WindowDecorations::Client),
        app_id: Some("vouy-video".into()),
        ..Default::default()
    };
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            window::quit(cx);
        }
    })
    .detach();
    let opened = cx.open_window(options, |window, cx| cx.new(|cx| shell::Shell::new(window, cx)));
    cx.spawn(async move |cx| {
        let window = match opened.await {
            Ok(w) => w,
            Err(e) => {
                eprintln!("The window could not be opened: {e}. The graphics driver may be missing. On Linux, install Mesa with Vulkan support.");
                return cx.update(|cx| cx.quit());
            }
        };
        window
            .update(cx, |_, window, cx| {
                window.on_window_should_close(cx, |window, cx| {
                    // Unsaved work is asked about first. The answer closes the window.
                    files::guard(window, cx, |_, cx| window::quit(cx));
                    false
                });
                asks::assistant::start(window, cx);
                open_first(args, scratch, window, cx);
                cx.activate(true);
            })
            .ok();
    })
    .detach();
}

/// Opens what the command line names.
fn open_first(args: Args, scratch: Option<PathBuf>, window: &mut gpui::Window, cx: &mut App) {
    let state = state::app(cx);
    if let Some(dir) = scratch {
        let (clips, footage, place) = (args.clips, args.demo.flatten(), args.state.as_deref().and_then(demo::state));
        let handle = window.window_handle();
        return state.update(cx, |s, cx| {
            s.run(
                move |s| match clips {
                    Some(n) => demo::heavy(s, n),
                    None => demo::build(s, place, footage.as_deref(), &dir),
                },
                move |s, r, cx| match r {
                    Ok(()) => {
                        demo::enter(place, handle, s, cx);
                        if clips.is_some() {
                            say_speed(cx);
                        }
                    }
                    Err(e) => commands::complain(e, cx),
                },
                cx,
            )
        });
    }
    if !args.files.is_empty() {
        asks::dashboard::drop_files(args.files, window, cx);
    }
}

/// Prints how long the timeline takes to draw, each time that changes.
fn say_speed(cx: &App) {
    cx.spawn(async move |cx| {
        let mut last = 0.;
        #[cfg(feature = "strip")]
        let mut said = None;
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            #[cfg(feature = "strip")]
            if let Some(line) = cx.update(|cx| vv_desk_strip::speed(cx)).filter(|line| said.as_ref() != Some(line)) {
                println!("{line}");
                said = Some(line);
            }
            if let Some(ms) = cx.update(|cx| asks::timeline::draw_time(cx)).filter(|ms| *ms != last) {
                last = ms;
                println!("The timeline draws in {ms:.2} ms.");
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};

    use super::*;

    fn args(text: &str) -> Args {
        read_args(text.split_whitespace().map(str::to_string))
    }

    /// Every command of the program, in the order the palette lists them.
    fn all_commands() -> Vec<commands::CommandDef> {
        let mut r = Registry::default();
        register(&mut r);
        commands::built_in().into_iter().chain(r.commands()).collect()
    }

    #[test]
    fn the_command_line_is_read() {
        assert_eq!(args("a.mp4 b.vvproj").files, [PathBuf::from("a.mp4"), PathBuf::from("b.vvproj")]);
        assert_eq!(args("--demo-ui").demo, Some(None));
        assert_eq!(args("--demo-ui --light"), Args { demo: Some(None), light: Some(true), ..Default::default() });
        assert_eq!(args("--demo-ui /films").demo, Some(Some("/films".into())));
        assert_eq!(args("--demo-clips 5000").clips, Some(5000));
        assert!(args("--nonsense").say.unwrap().starts_with("Unknown option --nonsense."));
    }

    #[test]
    fn a_demo_can_open_at_a_place_and_a_size() {
        let a = args("--demo-ui --state colour --window 1440x900");
        assert_eq!(a, Args { demo: Some(None), state: Some("colour".into()), window: Some((1440., 900.)), ..Default::default() });
        let said = args("--state nowhere").say.unwrap();
        assert!(said.starts_with("--state needs one of: edit, colour, sound, motion, deliver, controls, 01-editing-trim, ") && said.ends_with(", 30-library.\n"), "{said}");
        assert_eq!(args("--demo-ui --state 17-colour").state.as_deref(), Some("17-colour"));
        assert!(args("--window wide").say.is_some() && args("--window 0x900").say.is_some() && args("--window").say.is_some());
    }

    #[test]
    fn every_preset_uses_known_commands_and_keys_once() {
        let ids: Vec<&str> = all_commands().iter().map(|c| c.id).collect();
        for (name, _) in keymap::PRESETS {
            let own = keymap::preset(name);
            assert!(!own.is_empty(), "{name} is missing");
            for id in own.keys() {
                assert!(ids.contains(&id.as_str()), "{name}: no command called {id}");
            }
            let mut seen: HashMap<Vec<keymap::Combo>, String> = HashMap::new();
            for (id, list) in keymap::merged(name, &BTreeMap::new()) {
                for k in list {
                    let steps: Vec<Option<keymap::Combo>> = k.split(' ').map(keymap::parse).collect();
                    assert!(steps.iter().all(Option::is_some), "{name}: '{k}' of {id} is not a key");
                    if let Some(other) = seen.insert(steps.into_iter().flatten().collect(), id.clone()) {
                        panic!("{name}: '{k}' is on both {other} and {id}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_command_that_can_be_off_says_why() {
        let mut r = Registry::default();
        register(&mut r);
        let silent: Vec<&str> = commands::listed(r.commands()).iter().filter(|c| !c.gives_reasons()).map(|c| c.id).collect();
        assert_eq!(silent, Vec::<&str>::new(), "use .needs(when, \"what is missing\") in the place of .when(when)");
    }

    #[cfg(feature = "default")]
    #[test]
    fn the_whole_program_has_every_panel_of_the_standard_layouts() {
        let mut r = Registry::default();
        register(&mut r);
        let have = r.panel_ids();
        for w in state::Workspace::ALL {
            for id in layout::defaults(w).panels() {
                assert!(have.contains(&id), "{id} is in a layout and in no region");
            }
        }
    }

    #[cfg(feature = "default")]
    #[test]
    fn the_whole_program_answers_every_ask() {
        register(&mut Registry::default());
        assert_eq!(asks::unanswered(), Vec::<&str>::new());
    }
}
