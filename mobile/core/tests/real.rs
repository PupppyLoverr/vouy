use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vouy_mobile::app::{App, Did, Event, Host, Room, Route};
use vouy_mobile::demo::{self, Fed};
use vouy_mobile::ui::{Kind, html};

struct Quiet;

impl Host for Quiet {
    fn wake(&self) {}

    fn measure(&self, text: String, _: bool, size: f32) -> f32 {
        text.chars().map(|c| if c as u32 >= 0x2e80 { 1. } else { 0.6 }).sum::<f32>() * size
    }

    fn key_get(&self, _: String) -> Option<String> {
        None
    }

    fn key_set(&self, _: String, _: String) -> bool {
        true
    }

    fn key_remove(&self, _: String) {}
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Plain,
    Messy,
    Empty,
    Fail,
    Old,
    Slow,
    Big,
    Member,
    Binary,
    Hang,
}

static MODE: Mutex<Mode> = Mutex::new(Mode::Plain);
static ONE: Mutex<()> = Mutex::new(());

fn mode() -> Mode {
    *MODE.lock().unwrap_or_else(|e| e.into_inner())
}

const LONG_WHY: &str = "The server could not read the folder because the disk is full and the last three writes failed, so nothing was changed. Free some space on the server and try again.";

pub const WORDS: [&str; 9] = [
    "Thisisatasktitlewithnospacesatallthatgoesonandonforeverandeverwithoutstoppingonceeventoletyoubreatheandkeepsgoingpastanyreasonablewidththatascreencouldhopetoshowinonelineandthenitkeepsgoingstillsoyoucanseewhathappenswhenitistoolongforthescreenandeveryotherscreenatallanywhere",
    "إصلاح خطأ تسجيل الدخول في صفحة الإعدادات بعد التحديث الأخير للخادم",
    "תקן את ההפניה אחרי הכניסה לחשבון ובדוק שהכול עובד",
    "ログイン後のリダイレクトを修正して、テストを追加してください",
    "लॉगिन के बाद पुनर्निर्देशन ठीक करें और परीक्षण जोड़ें",
    "👨‍👩‍👧‍👦 Family photos 🏳️‍🌈 album for 👩🏽‍💻 Noor",
    "Fix the مرحبا بكم redirect for שלום users before Friday",
    "Sam \"the <b>boss</b>\" O'Neil & <script>alert(1)</script>",
    "/work/clients/northwind-traders/very-long-project-name-for-the-yearly-report/src/components/dashboard/widgets/charts/time-series/stacked-area/with-a-legend/and-tooltips/final.tsx",
];

const TEXT_KEYS: [&str; 14] = ["title", "name", "what", "text", "label", "summary", "desc", "description", "message", "note", "doing", "subject", "why", "body"];
const ID_KEYS: [&str; 12] = ["id", "session", "key", "run", "path", "file", "mate", "slug", "seq", "pid", "tide", "month"];

fn tag(v: &mut Value, k: usize) {
    match v {
        Value::Object(o) => {
            for (key, val) in o.iter_mut() {
                match val {
                    Value::String(s) if ID_KEYS.contains(&key.as_str()) => s.push_str(&format!("-{k}")),
                    Value::Number(n) if ID_KEYS.contains(&key.as_str()) => *n = (n.as_i64().unwrap_or(0) + k as i64 * 100_000).into(),
                    _ => tag(val, k),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|i| tag(i, k)),
        _ => {}
    }
}

fn messy(v: &mut Value, depth: usize, salt: &mut usize) {
    grow(v, depth, salt, 400, 60);
}

fn grow(v: &mut Value, depth: usize, salt: &mut usize, top: usize, inner: usize) {
    match v {
        Value::Array(items) => {
            if depth <= 2 && items.first().is_some_and(Value::is_object) {
                let base = items.clone();
                let want = if depth == 0 { top } else { inner };
                let mut k = 1;
                while items.len() < want {
                    for b in &base {
                        let mut c = b.clone();
                        tag(&mut c, k);
                        items.push(c);
                    }
                    k += 1;
                }
                items.truncate(want);
            }
            for i in items {
                grow(i, depth + 1, salt, top, inner);
            }
        }
        Value::Object(o) => {
            for (key, val) in o.iter_mut() {
                if let Value::String(s) = val
                    && TEXT_KEYS.contains(&key.as_str())
                    && !s.is_empty()
                {
                    *salt += 1;
                    *s = WORDS[*salt % WORDS.len()].to_string();
                    if key == "name" {
                        s.push_str(&format!(" {salt}"));
                    }
                    continue;
                }
                grow(val, depth + 1, salt, top, inner);
            }
        }
        _ => {}
    }
}

fn emptied(v: &mut Value) {
    match v {
        Value::Array(items) => items.clear(),
        Value::Object(o) => o.values_mut().for_each(emptied),
        _ => {}
    }
}

fn plain(op: &str, ask: &Value) -> Option<Result<Value, String>> {
    vouy_mobile::screens::demo(op, ask)
}

pub fn huge_answer() -> String {
    let mut md = String::from("# This heading is far too long for a phone screen and keeps going because the person asked for a title that explains every single thing\n\n");
    let mut cell = 0;
    while md.len() < 200_000 {
        md.push_str("Here is a paragraph with a footnote[^1], some maths $e^{i\\pi} + 1 = 0$ and <b>html</b> <div style=\"color:red\">inside</div>.\n\n");
        md.push('|');
        for c in 0..12 {
            md.push_str(&format!(" Column {c} |"));
        }
        md.push_str("\n|");
        md.push_str(&" --- |".repeat(12));
        md.push('\n');
        for _ in 0..6 {
            md.push('|');
            for _ in 0..12 {
                cell += 1;
                md.push_str(&format!(" {cell} |"));
            }
            md.push('\n');
        }
        md.push_str("\n```rust\n");
        md.push_str(&format!("let line = \"{}\";\n", "x".repeat(500)));
        md.push_str("```\n\n");
        for d in 0..8 {
            md.push_str(&format!("{}- level {d} of a list that goes deep\n", "  ".repeat(d)));
        }
        md.push_str("\n$$\\sum_{k=1}^{n} k = \\frac{n(n+1)}{2}$$\n\n");
    }
    md.push_str("\n[^1]: A footnote at the very end.\n");
    md
}

fn big_diff(binary: bool) -> Value {
    if binary {
        return json!({"file": "logo.png", "rows": [], "cut": false, "binary": true});
    }
    let rows: Vec<Value> = (0..5000).map(|i| {
        let kind = ["same", "add", "del"][i % 3];
        json!({"kind": kind, "old": i, "new": i, "text": format!("    let value_{i} = \"{}\";", "y".repeat(480))})
    }).collect();
    json!({"file": "src/big.rs", "rows": rows, "cut": false, "binary": false})
}

fn open_huge(ask: &Value) -> Option<Fed> {
    if ask["run"].as_str().or(ask["session"].as_str()) != Some("huge") {
        return None;
    }
    let updates = vec![
        json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": WORDS[0]}}),
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": huge_answer()}}),
    ];
    Some(Fed::Now(Ok(json!({"run": "huge", "session": "huge", "cwd": WORDS[8], "title": WORDS[1], "reset": true, "state": "idle", "options": [], "commands": [], "cursor": null, "upto": 2, "updates": updates}))))
}

const CORE: [&str; 9] = ["open", "prompt", "answer", "stop", "option", "rename", "new", "history", "folders"];

fn feed(op: &str, ask: &Value) -> Option<Fed> {
    if op == "open" && mode() == Mode::Big {
        return open_huge(ask);
    }
    if CORE.contains(&op) {
        return None;
    }
    match mode() {
        Mode::Plain => None,
        Mode::Fail => Some(Fed::Now(Err(LONG_WHY.into()))),
        Mode::Old => Some(Fed::Now(Err("This server is older or newer than your app. Update both.".into()))),
        Mode::Hang => Some(Fed::Never),
        Mode::Slow => Some(Fed::After(1500, Err("Your server is taking too long to answer.".into()))),
        Mode::Messy => {
            let mut v = match op {
                "list" => json!({"sessions": tasks(2000), "next": null}),
                _ => plain(op, ask)?.ok()?,
            };
            if op != "list" {
                messy(&mut v, 0, &mut 0);
            }
            Some(Fed::Now(Ok(v)))
        }
        Mode::Big => {
            let mut v = match op {
                "list" => {
                    let mut all = tasks(2000);
                    all.insert(0, json!({"session": "huge", "run": "huge", "cwd": "/work/aurora", "title": WORDS[1], "state": "idle", "epoch": demo::NOW}));
                    json!({"sessions": all, "next": null})
                }
                "git.diff" => return Some(Fed::Now(Ok(big_diff(ask["file"].as_str().is_some_and(|f| f.ends_with(".png")))))),
                _ => plain(op, ask)?.ok()?,
            };
            let n = match op {
                "files.list" | "files.find" => 500,
                "tides.list" => 300,
                "crew.list" | "team.get" | "team.members" => 60,
                "knows.hooks" | "knows.helpers" | "usage.get" | "git.worktrees" => 30,
                "git.changes" => 200,
                _ => 100,
            };
            if op != "list" {
                grow(&mut v, 0, &mut 0, n, n);
            }
            Some(Fed::Now(Ok(v)))
        }
        Mode::Binary => match op {
            "git.changes" => {
                let mut v = plain(op, ask)?.ok()?;
                let png = json!({"file": "assets/logo.png", "name": "logo.png", "dir": "assets", "adds": 0, "dels": 0, "kind": "binary"});
                v["files"].as_array_mut()?.insert(0, png);
                Some(Fed::Now(Ok(v)))
            }
            "git.diff" if ask["file"].as_str().is_some_and(|f| f.ends_with(".png")) => Some(Fed::Now(Ok(big_diff(true)))),
            _ => None,
        },
        Mode::Member => {
            let mut v = plain(op, ask)?.ok()?;
            if op == "team.get" || op == "team.me" {
                v["admin"] = json!(false);
                v["role"] = json!("member");
            }
            Some(Fed::Now(Ok(v)))
        }
        Mode::Empty => {
            let mut v = match op {
                "list" => json!({"sessions": [], "next": null}),
                _ => plain(op, ask)?.ok()?,
            };
            emptied(&mut v);
            Some(Fed::Now(Ok(v)))
        }
    }
}

fn tasks(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| {
            let state = ["idle", "working", "waiting", "failed"][i % 4];
            json!({"session": format!("t{i}"), "run": format!("t{i}"), "cwd": WORDS[8], "title": WORDS[i % 8], "state": state,
                "epoch": demo::NOW - (i as i64) * 4000 + if i == 3 { 400_000 } else { 0 }, "files": i % 3})
        })
        .collect()
}

fn lock() -> MutexGuard<'static, ()> {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    demo::feed(Some(feed));
    one
}

fn set(m: Mode) {
    *MODE.lock().unwrap_or_else(|e| e.into_inner()) = m;
}

fn start(name: &str, w: f32, h: f32) -> App {
    let dir = std::env::temp_dir().join(format!("vouy-real-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let room = Room { w, h, top: 47., bottom: 34., ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: w > 700., zone: 0, screen: Some("XHome".into()) });
    app.settle(Duration::from_millis(500));
    app
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn shot(app: &App, name: &str) {
    let Some(out) = std::env::var_os("REAL_OUT") else { return };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let assets = root.join("../assets/pictures").display().to_string();
    let fonts = root.join("../../app/assets/fonts").display().to_string();
    let page = html::page(&app.layers(&assets), 390., 844., &fonts);
    let _ = std::fs::create_dir_all(&out);
    let _ = std::fs::write(std::path::Path::new(&out).join(format!("{name}.html")), page);
}

fn areas() -> Vec<(&'static str, Route)> {
    let aurora = || "/work/aurora".to_string();
    vec![
        ("home", Route::Home),
        ("tasks", Route::Tasks),
        ("needs", Route::Needs),
        ("history", Route::History),
        ("pages", Route::Pages),
        ("search", Route::Search),
        ("write", Route::Write),
        ("projects", Route::Projects),
        ("project", Route::Project(aurora())),
        ("files", Route::Files(aurora(), String::new())),
        ("file", Route::File(aurora(), "src/ui/card.rs".into())),
        ("changes", Route::Changes(aurora())),
        ("commit", Route::Commit(aurora())),
        ("undo", Route::Undo(aurora())),
        ("worktrees", Route::Worktrees(aurora())),
        ("browser", Route::Browser(None)),
        ("sim", Route::Sim),
        ("studio", Route::Studio),
        ("crew", Route::Crew),
        ("chat", Route::Chat("crew:scout".into())),
        ("everyone", Route::Everyone),
        ("flock", Route::Flock(None)),
        ("tides", Route::Tides),
        ("voice", Route::Voice(None)),
        ("memory", Route::Memory),
        ("connectors", Route::Connectors),
        ("skills", Route::Skills),
        ("usage", Route::Usage),
        ("today", Route::Today),
        ("settings", Route::Settings),
        ("team", Route::TeamAdmin),
        ("servers", Route::Servers),
        ("archive", Route::Archive),
        ("extensions", Route::Extensions),
        ("helpers", Route::Helpers),
        ("hooks", Route::Hooks),
    ]
}

fn scroller(app: &App) -> Option<(u64, f32)> {
    app.top_canvas()?.list().into_iter().filter_map(|i| match i.kind {
        Kind::Scroll { ch, .. } => Some((i.id, ch)),
        _ => None,
    }).max_by(|a, b| a.1.total_cmp(&b.1))
}

fn cpu() -> Duration {
    let ns = std::fs::read_to_string("/proc/thread-self/schedstat").ok().and_then(|s| s.split_whitespace().next()?.parse::<u64>().ok());
    match ns {
        Some(ns) => Duration::from_nanos(ns),
        None => Instant::now().duration_since(*START.get_or_init(Instant::now)),
    }
}

static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

fn scroll_steps(app: &mut App) -> (Duration, Duration) {
    let Some((item, ch)) = scroller(app) else { return (Duration::ZERO, Duration::ZERO) };
    let Some(surface) = app.at_top() else { return (Duration::ZERO, Duration::ZERO) };
    let mut steps = Vec::new();
    let mut at: f32 = 0.;
    for _ in 0..240 {
        at = (at + 120.).min(ch);
        let began = cpu();
        app.event(Event::Did { surface, item, what: Did::Roll { at, hand: true } });
        app.settle(Duration::ZERO);
        steps.push(cpu().saturating_sub(began));
    }
    steps.sort_unstable();
    (steps[steps.len() * 9 / 10], steps[steps.len() - 1])
}

fn scroll_worst(app: &mut App) -> Duration {
    scroll_steps(app).1
}

fn visit(app: &mut App, route: &Route) -> (Duration, String) {
    app.open(Route::Home);
    app.settle(Duration::from_millis(50));
    let began = cpu();
    app.open(route.clone());
    let first = cpu().saturating_sub(began);
    app.settle(Duration::from_millis(600));
    (first, words(app))
}

#[test]
fn every_area_holds_messy_content() {
    let _one = lock();
    set(Mode::Messy);
    let mut app = start("messy", 390., 844.);
    let mut slow = Vec::new();
    for (name, route) in areas() {
        let (first, said) = visit(&mut app, &route);
        shot(&app, &format!("messy-{name}"));
        assert!(app.top_canvas().is_some_and(|c| !c.list().is_empty()), "{name} draws nothing");
        assert!(!said.contains("Something went wrong"), "{name} broke");
        let bad = app.faults();
        assert!(bad.is_empty(), "{name} can't read messy answers: {bad:?}");
        let rolled = scroll_worst(&mut app);
        println!("{name}: first {:.1} ms, worst scroll step {:.1} ms", first.as_secs_f32() * 1000., rolled.as_secs_f32() * 1000.);
        if first > Duration::from_millis(400) || rolled > Duration::from_millis(400) {
            slow.push(format!("{name}: {first:?} {rolled:?}"));
        }
    }
    set(Mode::Plain);
    assert!(slow.is_empty(), "too slow in debug: {slow:?}");
}

const LOCAL: [&str; 8] = ["home", "search", "write", "voice", "settings", "servers", "undo", "memory"];

fn check_state(m: Mode, wants: &str, wait: u64) {
    let _one = lock();
    set(m);
    let mut app = start(&format!("{m:?}"), 390., 844.);
    let mut bare = Vec::new();
    for (name, route) in areas() {
        visit(&mut app, &route);
        app.settle(Duration::from_millis(wait));
        let said = words(&app);
        shot(&app, &format!("{m:?}-{name}"));
        assert!(app.top_canvas().is_some_and(|c| !c.list().is_empty()), "{name} draws nothing when {m:?}");
        if !LOCAL.contains(&name) && !said.contains(wants) {
            bare.push(name);
        }
        if name == "home" && m != Mode::Slow && !said.contains("Could not read your tasks") {
            bare.push(name);
        }
        app.faults();
    }
    set(Mode::Plain);
    assert!(bare.is_empty(), "these leave people stuck when {m:?}: {bare:?}");
}

#[test]
fn a_long_error_says_what_and_offers_a_retry() {
    check_state(Mode::Fail, "Try again", 0);
}

#[test]
fn a_task_list_that_does_not_load_says_why_and_can_be_asked_again() {
    let _one = lock();
    set(Mode::Fail);
    let mut app = start("lost", 390., 844.);
    assert!(words(&app).contains("Could not read your tasks"), "{}", words(&app));
    assert!(!words(&app).contains("Nothing needs you right now"));
    app.open(Route::Tasks);
    app.settle(Duration::from_millis(500));
    let said = words(&app);
    shot(&app, "Fail-lost");
    assert!(said.contains(LONG_WHY) && said.contains("Try again") && !said.contains("No tasks yet"), "{said}");
    set(Mode::Plain);
    assert!(app.press("Try again"));
    app.settle(Duration::from_millis(800));
    let said = words(&app);
    assert!(!said.contains(LONG_WHY) && !said.contains("Try again") && said.split_whitespace().count() > 20, "{said}");
    set(Mode::Empty);
    let mut app = start("none", 390., 844.);
    app.open(Route::Tasks);
    app.settle(Duration::from_millis(500));
    assert!(words(&app).contains("No tasks yet"), "{}", words(&app));
    set(Mode::Plain);
}

#[test]
fn an_old_server_says_so_and_offers_a_retry() {
    check_state(Mode::Old, "Update both", 0);
    check_state(Mode::Old, "Try again", 0);
}

#[test]
fn a_slow_server_ends_in_words_not_a_spinner() {
    check_state(Mode::Slow, "Try again", 1800);
}

#[test]
fn a_new_person_sees_words_on_every_screen() {
    let _one = lock();
    set(Mode::Empty);
    let mut app = start("empty", 390., 844.);
    let mut blank = Vec::new();
    for (name, route) in areas() {
        let (_, said) = visit(&mut app, &route);
        shot(&app, &format!("Empty-{name}"));
        if said.split_whitespace().count() < 4 {
            blank.push(name);
        }
        let bad = app.faults();
        assert!(bad.is_empty(), "{name} can't read empty answers: {bad:?}");
    }
    set(Mode::Plain);
    assert!(blank.is_empty(), "these are blank for a new person: {blank:?}");
}

#[test]
fn big_things_open_fast_and_scroll_smoothly() {
    let _one = lock();
    set(Mode::Big);
    let mut app = start("big", 390., 844.);
    let mut slow = Vec::new();
    let mut all = areas();
    all.insert(0, ("huge answer", Route::Task("demo/huge".into())));
    for (name, route) in all {
        let (mut first, _) = visit(&mut app, &route);
        app.settle(Duration::from_millis(400));
        for _ in 0..2 {
            first = first.min(visit(&mut app, &route).0);
        }
        shot(&app, &format!("Big-{name}"));
        assert!(app.top_canvas().is_some_and(|c| !c.list().is_empty()), "{name} draws nothing");
        let bad = app.faults();
        assert!(bad.is_empty(), "{name} can't read big answers: {bad:?}");
        let again = (0..3).map(|_| redraw(&mut app)).min().unwrap_or_default();
        let (rolled, worst) = scroll_steps(&mut app);
        let ms = |d: Duration| d.as_secs_f32() * 1000.;
        println!("{name}: open {:.1} ms, redraw {:.1} ms, scroll step {:.1} ms (worst {:.1})", ms(first), ms(again), ms(rolled), ms(worst));
        let slow_start = cfg!(debug_assertions) && again.max(first) > Duration::from_millis(100);
        let slow_scroll = !cfg!(debug_assertions) && rolled > Duration::from_millis(16);
        if slow_start || slow_scroll {
            slow.push(format!("{name}: open {first:?} redraw {again:?} scroll {rolled:?} worst {worst:?}"));
        }
    }
    set(Mode::Plain);
    assert!(slow.is_empty(), "too slow: {slow:#?}");
}

fn redraw(app: &mut App) -> Duration {
    let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
    let began = cpu();
    app.event(Event::Room { room });
    app.settle(Duration::ZERO);
    cpu().saturating_sub(began)
}

#[test]
fn a_long_diff_in_a_sideways_scroll_makes_only_rows_near_the_screen() {
    use vouy_mobile::ui::layout::base_font;
    use vouy_mobile::ui::text::Shaper;
    use vouy_mobile::ui::{Canvas, div, hex, one, scroll, stack, text};
    let rows = (0..2000).map(|i| one(i, 0, move || div().h(23.).child(text(format!("line {i} {}", "y".repeat(200))).nowrap())));
    let tree = div().child(scroll().inset(0.).key("page").child(div().pt(300.).child(scroll().across().child(stack(0., rows)))));
    let (mut canvas, mut shaper) = (Canvas::default(), Shaper::default());
    let patch = canvas.draw(&tree, 390., 844., &base_font(hex(0xffffff)), 0, &mut shaper);
    assert!(patch.put.len() < 300, "{} items", patch.put.len());
    assert!(canvas.words().contains("line 3 ") && !canvas.words().contains("line 1500 "));
}

#[test]
fn a_member_who_is_not_an_admin_is_told_why_things_are_missing() {
    let _one = lock();
    set(Mode::Member);
    let mut app = start("member", 390., 844.);
    let (_, said) = visit(&mut app, &Route::TeamAdmin);
    shot(&app, "Member-team");
    set(Mode::Plain);
    assert!(said.contains("Only an admin can change the team"), "{said}");
    assert!(!said.contains("Invite"), "{said}");
}

#[test]
fn dates_read_as_words_today_yesterday_last_year_and_ahead() {
    let app = start("dates", 390., 844.);
    let now = app.now();
    let day = 86_400;
    assert_eq!(vouy_mobile::kit::day_name(&app, now), "Today");
    assert_eq!(vouy_mobile::kit::day_name(&app, now - day), "Yesterday");
    assert_eq!(vouy_mobile::kit::day_name(&app, now + day), "Tomorrow");
    let last_year = vouy_mobile::kit::day_name(&app, now - 400 * day);
    assert!(last_year.chars().last().is_some_and(|c| c.is_ascii_digit()), "{last_year}");
    let ahead = vouy_mobile::kit::day_name(&app, now + 40 * day);
    assert!(!ahead.contains('-') && ahead.split(' ').count() >= 2, "{ahead}");
}

#[test]
fn a_binary_file_in_changes_says_it_is_not_text() {
    let _one = lock();
    set(Mode::Binary);
    let mut app = start("binary", 390., 844.);
    let (_, said) = visit(&mut app, &Route::Changes("/work/aurora".into()));
    shot(&app, "Binary-changes");
    let bad = app.faults();
    set(Mode::Plain);
    assert!(bad.is_empty(), "{bad:?}");
    assert!(said.contains("logo.png") && said.contains("Not a text file") && said.contains("4 files"), "{said}");
}

#[test]
fn a_server_that_never_answers_gets_words_after_ten_seconds() {
    let _one = lock();
    set(Mode::Hang);
    let mut app = start("hang", 390., 844.);
    for (_, route) in areas() {
        visit(&mut app, &route);
    }
    let files = Route::Files("/work/aurora".into(), "src/ui".into());
    let (_, before) = visit(&mut app, &files);
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(11_500) {
        app.settle(Duration::from_millis(250));
    }
    let left_open = words(&app);
    let mut stuck = Vec::new();
    for (name, route) in areas() {
        let (_, said) = visit(&mut app, &route);
        shot(&app, &format!("Hang-{name}"));
        if !LOCAL.contains(&name) && name != "tasks" && !said.contains("Try again") {
            stuck.push(name);
        }
    }
    set(Mode::Plain);
    assert!(!before.contains("slow to answer"), "{before}");
    assert!(left_open.contains("Your server is slow to answer.") && left_open.contains("Try again"), "{left_open}");
    assert!(stuck.is_empty(), "these spin with no words when the server never answers: {stuck:?}");
}
