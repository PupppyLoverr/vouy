use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vouy_mobile::app::{App, Cmd, Did, Event, Host, How, Room};
use vouy_mobile::ui::{Drag, Fill, Item, Kind, On, Phase, Role, shape};

const NAMES: [&str; 111] = [
    "XAbout", "XAdjust", "XAlerts", "XArchive", "XAsk", "XAttach", "XBack", "XBoard", "XBrowser", "XChanges", "XChatBg", "XColour", "XCommands",
    "XCommit", "XConfirm", "XControl", "XCrew", "XCrewChat", "XCrewL", "XCrewLook", "XCrewSimple", "XCritic", "XDesign", "XDictate", "XDoc",
    "XEmpty", "XExt", "XFile", "XFiles", "XFlock", "XGeneral", "XGrain", "XHelpers", "XHistory", "XHome", "XHomeL", "XHooks", "XImport",
    "XKeeper", "XLive", "XLock", "XMaker", "XMate", "XMcp", "XMemory", "XMention", "XModel", "XModel3", "XNeeds", "XNewMate", "XNewTeam",
    "XOffline", "XOwn", "XPages", "XPet", "XPhoto", "XPlaces", "XPlan", "XProfile", "XProject", "XProjects", "XProviders", "XQuestion",
    "XRuntime", "XScan", "XScout", "XSearch", "XSecurity", "XServers", "XSettings", "XSheet", "XSide", "XSideChat", "XSim", "XSkills",
    "XSteps", "XStudio", "XTablet", "XTalkAll", "XTalkTo", "XTalkWrite", "XTask", "XTaskL", "XTaskMenu", "XTasks", "XTasksLight", "XTeam",
    "XTeamAdmin", "XTester", "XText", "XTide", "XTides", "XUndo", "XUsage", "XVoice", "XVoice2", "XVoiceAsk", "XVoiceMini", "XVoiceMute",
    "XVoicePick", "XVoiceText", "XVoiceWork", "XVouy", "XWelcome", "XWho", "XWidgets", "XWorktrees", "XWrite", "XWriteFiles", "XWriteNew",
    "XWriter",
];

const GUARD: Duration = Duration::from_millis(650);

const UNBUILT: [&str; 5] = ["Not built yet", "Coming soon", "coming soon", "not built", "Not yet"];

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

#[derive(Clone, Debug)]
enum Try {
    Tap,
    Hold,
    Swipe(u8),
    Drag(f32),
    Pinch,
    Type,
    Submit,
    Toggle(bool),
    Pull,
}

impl Try {
    fn did(&self) -> Vec<Did> {
        let drag = |phase, dx: f32| Drag { phase, x: 150. + dx, y: 150. + dx, dx, dy: dx, w: 300., h: 300., zoom: 1. + dx / 200., turn: 0. };
        match self {
            Self::Tap => vec![Did::Tap],
            Self::Hold => vec![Did::Hold],
            Self::Swipe(n) => vec![Did::Swipe { n: *n }],
            Self::Drag(way) => vec![Did::Drag { drag: drag(Phase::Start, 0.) }, Did::Drag { drag: drag(Phase::Move, 90. * way) }, Did::Drag { drag: drag(Phase::End, 120. * way) }],
            Self::Pinch => vec![Did::Pinch { drag: drag(Phase::Start, 0.) }, Did::Pinch { drag: drag(Phase::Move, 90.) }, Did::Pinch { drag: drag(Phase::End, 120.) }],
            Self::Type => vec![Did::Focus { on: true }, Did::Text { text: "hello there".into() }],
            Self::Submit => vec![Did::Text { text: "hello there".into() }, Did::Submit],
            Self::Toggle(on) => vec![Did::Toggle { on: *on }],
            Self::Pull => vec![Did::Pull],
        }
    }
}

struct Seen {
    lines: Vec<String>,
    bad: Vec<String>,
    tries: usize,
}

fn size(name: &str) -> (f32, f32) {
    if name == "XTablet" { (1194., 834.) } else { (390., 844.) }
}

fn fresh(name: &str, n: usize) -> App {
    let (w, h) = size(name);
    let dir = std::env::temp_dir().join(format!("vouy-buttons-{}-{name}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    let phone = w < 500.;
    let room = Room { w, h, top: if phone { 47. } else { 24. }, bottom: if phone { 34. } else { 20. }, ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: !phone, zone: 0, screen: Some(name.into()) });
    calm(&mut app, 300);
    app.core.calls();
    app
}

fn calm(app: &mut App, most: u64) -> Vec<Cmd> {
    let end = Instant::now() + Duration::from_millis(most);
    let mut out = Vec::new();
    let mut still = 0;
    while Instant::now() < end && still < 3 {
        let got = app.settle(Duration::from_millis(2));
        still = if got.iter().all(|c| matches!(c, Cmd::Haptic { .. } | Cmd::Draw { .. } | Cmd::Bars { .. })) && app.waiting() == 0 { still + 1 } else { 0 };
        out.extend(got);
    }
    out
}

fn items(app: &App) -> Vec<Arc<Item>> {
    app.top_canvas().map(|c| c.list()).unwrap_or_default()
}

fn picture(app: &App) -> u64 {
    let mut h = DefaultHasher::new();
    app.depth().hash(&mut h);
    for i in items(app) {
        format!("{:?}{:?}{}{}{}{}{}{}{}", i.kind, i.look, i.x as i32, i.y as i32, i.w as i32, i.h as i32, i.label, i.value, i.on).hash(&mut h);
    }
    h.finish()
}

fn words(app: &App) -> String {
    app.top_canvas().map(|c| c.words()).unwrap_or_default()
}

fn ons(item: &Item) -> Vec<On> {
    let mut all = vec![On::Tap, On::Hold, On::Drag, On::Pinch, On::Text, On::Submit, On::Toggle, On::Pull, On::Link, On::Focus];
    all.extend((0..item.swipes.len() as u8).map(On::Swipe));
    all
}

fn acts(app: &App, item: &Item) -> Vec<On> {
    let Some(c) = app.top_canvas() else { return Vec::new() };
    ons(item).into_iter().filter(|on| c.act(item.id, *on).is_some()).collect()
}

fn tries(app: &App, item: &Item) -> Vec<Try> {
    let mut out = Vec::new();
    for on in acts(app, item) {
        match on {
            On::Tap => out.push(Try::Tap),
            On::Hold => out.push(Try::Hold),
            On::Swipe(n) => out.push(Try::Swipe(n)),
            On::Drag => out.push(Try::Drag(1.)),
            On::Pinch => out.push(Try::Pinch),
            On::Text => out.push(Try::Type),
            On::Submit => out.push(Try::Submit),
            On::Pull => out.push(Try::Pull),
            _ => {}
        }
    }
    if let Kind::Toggle { on, .. } = item.kind
        && app.top_canvas().is_some_and(|c| c.act_up(item.id, On::Toggle).is_some())
    {
        out.push(Try::Toggle(!on));
    }
    out
}

fn name_of(item: &Item, all: &HashMap<u64, Arc<Item>>) -> String {
    if !item.label.is_empty() {
        return item.label.clone();
    }
    let mut kids: Vec<&Arc<Item>> = all.values().filter(|i| i.parent == item.id).collect();
    let mut seen = 0;
    while let Some(k) = kids.pop() {
        if let Kind::Text { runs, .. } = &k.kind {
            let s: String = runs.iter().map(|r| r.text.as_str()).collect();
            if !s.trim().is_empty() {
                return s.chars().take(40).collect();
            }
        }
        if !k.label.is_empty() {
            return k.label.clone();
        }
        seen += 1;
        if seen > 40 {
            break;
        }
        kids.extend(all.values().filter(|i| i.parent == k.id));
    }
    if let Kind::Text { runs, .. } = &item.kind {
        return runs.iter().map(|r| r.text.as_str()).collect::<String>().chars().take(40).collect();
    }
    format!("#{} at {:.0},{:.0}", item.id, item.x, item.y)
}

fn looks_like_control(item: &Item, all: &HashMap<u64, Arc<Item>>, chevrons: &HashSet<u32>) -> Option<&'static str> {
    if matches!(item.role, Role::Button | Role::Link | Role::Switch) {
        return Some("reads as a control");
    }
    if let Kind::Shape { shape, .. } = item.kind {
        if chevrons.contains(&shape) {
            return Some("has a chevron");
        }
        let pill = all.get(&item.parent).and_then(|p| p.look.as_ref().map(|l| (p, l)));
        if let Some((p, l)) = pill
            && matches!(l.fill, Fill::Glass { .. })
            && p.h <= 56.
            && p.w <= 200.
            && !all.values().any(|i| i.parent == p.id && matches!(i.kind, Kind::Text { .. } | Kind::Input { .. }))
        {
            return Some("is an icon in a glass pill");
        }
    }
    None
}

fn acted(app: &App, item: &Item, all: &HashMap<u64, Arc<Item>>) -> bool {
    let mut at = Some(item.id);
    let mut steps = 0;
    while let Some(id) = at {
        let Some(i) = all.get(&id) else { break };
        let own = acts(app, i);
        if if id == item.id { !own.is_empty() } else { own.iter().any(|on| matches!(on, On::Tap | On::Hold | On::Toggle | On::Link | On::Text | On::Swipe(_))) } {
            return true;
        }
        at = (i.parent != 0 && i.parent != id).then_some(i.parent);
        steps += 1;
        if steps > 64 {
            break;
        }
    }
    false
}

fn effects(cmds: &[Cmd], calls: &[String], asks: &[String], moved: bool) -> Vec<String> {
    let mut out = Vec::new();
    for c in cmds {
        let line = match c {
            Cmd::Haptic { .. } | Cmd::Draw { .. } | Cmd::Bars { .. } | Cmd::Blur => continue,
            Cmd::Open { how, .. } => format!("opens a {how:?}"),
            Cmd::Close { .. } => "closes".into(),
            Cmd::Root { .. } => "goes to a tab".into(),
            Cmd::Toast { text, bad } => format!("{} {text}", if *bad { "sorry" } else { "toast" }),
            other => {
                let s = format!("{other:?}");
                format!("phone {}", s.split([' ', '{', '(']).next().unwrap_or_default())
            }
        };
        if !out.contains(&line) {
            out.push(line);
        }
    }
    if !calls.is_empty() {
        out.push(format!("server {}", calls.join(",")));
    }
    if !asks.is_empty() {
        out.push(format!("asks {}", asks.join(",")));
    }
    if moved {
        out.push("changes the picture".into());
    }
    out
}

struct Opened {
    app: App,
    surface: u32,
    ok: bool,
}

fn act_on(app: &mut App, surface: u32, item: u64, t: &Try) -> Result<Vec<Cmd>, String> {
    let mut cmds = Vec::new();
    for what in t.did() {
        let got = catch_unwind(AssertUnwindSafe(|| app.event(Event::Did { surface, item, what })));
        match got {
            Ok(c) => cmds.extend(c),
            Err(e) => return Err(why(e)),
        }
    }
    match catch_unwind(AssertUnwindSafe(|| calm(app, 150))) {
        Ok(c) => cmds.extend(c),
        Err(_) => return Err("while settling".into()),
    }
    Ok(cmds)
}

fn open(name: &str, n: usize, path: Option<&(u64, Try)>) -> Opened {
    let mut app = fresh(name, n);
    let surface = app.at_top().unwrap_or_default();
    let Some((item, t)) = path else { return Opened { app, surface, ok: true } };
    let ok = act_on(&mut app, surface, *item, t).is_ok();
    let surface = app.at_top().unwrap_or_default();
    Opened { app, surface, ok }
}

fn lively(name: &str, n: usize, path: Option<&(u64, Try)>) -> bool {
    let mut r = open(name, n, path);
    let a = picture(&r.app);
    std::thread::sleep(Duration::from_millis(40));
    calm(&mut r.app, 150);
    a != picture(&r.app)
}

fn why(e: Box<dyn std::any::Any + Send>) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
}

fn screen(name: &str, chevrons: &HashSet<u32>, path: Option<(u64, Try, String)>, out: &mut Seen, deep: &mut Vec<(u64, Try, String)>) {
    let step = path.as_ref().map(|(i, t, _)| (*i, t.clone()));
    let at = path.as_ref().map_or(name.to_string(), |(_, t, l)| format!("{name} > {l} ({t:?})"));
    let n = out.tries * 10 + 1;
    let first = match catch_unwind(AssertUnwindSafe(|| open(name, n, step.as_ref()))) {
        Ok(r) if r.ok => r,
        Ok(_) => return,
        Err(e) => {
            out.bad.push(format!("{at}: panics while opening: {}", why(e)));
            return;
        }
    };
    let list = items(&first.app);
    let all: HashMap<u64, Arc<Item>> = list.iter().map(|i| (i.id, i.clone())).collect();
    let words0 = words(&first.app);
    for u in UNBUILT {
        if words0.contains(u) {
            out.bad.push(format!("{at}: shows \"{u}\""));
        }
    }
    let mut todo = Vec::new();
    let mut groups: HashMap<String, Vec<Found>> = HashMap::new();
    for i in &list {
        let label = name_of(i, &all);
        if let Some(why) = looks_like_control(i, &all, chevrons)
            && !acted(&first.app, i, &all)
        {
            out.bad.push(format!("{at}: \"{label}\" {why} but does nothing"));
        }
        if matches!(i.kind, Kind::Input { .. }) && !acts(&first.app, i).contains(&On::Text) {
            out.bad.push(format!("{at}: field \"{label}\" ignores typing"));
        }
        let ts = tries(&first.app, i);
        if !ts.is_empty() {
            let kind = format!("{}{:?}{}{}{ts:?}", i.parent, i.role, i.w as i32, i.h as i32);
            let calm = i.on || i.look.as_ref().is_some_and(|l| l.opacity < 0.6);
            groups.entry(kind).or_default().push((i.id, ts, label.clone(), i.role, calm));
        }
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by_key(|g| g.first().map(|f| f.0));
    for g in groups {
        let n = g.len();
        for (k, (id, ts, label, role, picked)) in g.into_iter().enumerate() {
            if k == 0 || k + 1 == n {
                todo.extend(ts.into_iter().map(|t| (id, t, label.clone(), role, picked)));
            }
        }
    }
    drop(first);
    let busy = catch_unwind(AssertUnwindSafe(|| lively(name, n + 1, step.as_ref()))).unwrap_or(true);
    for (item, t, label, role, picked) in todo {
        out.tries += 1;
        let n = out.tries * 10 + 2;
        let case = Case { name, n, step: step.as_ref(), item, busy, words0: &words0 };
        let one = catch_unwind(AssertUnwindSafe(|| attempt(&case, &t)));
        match one {
            Ok(Attempt::Gone) => out.lines.push(format!("{at} | {label} | {t:?} | moved away")),
            Ok(Attempt::Panic(w)) => out.bad.push(format!("{at}: \"{label}\" ({t:?}) panics: {w}")),
            Err(e) => out.bad.push(format!("{at}: \"{label}\" ({t:?}) panics: {}", why(e))),
            Ok(Attempt::Done { did, unbuilt, opened }) => {
                for u in unbuilt {
                    out.bad.push(format!("{at}: \"{label}\" ({t:?}) leads to \"{u}\""));
                }
                if did.is_empty() && !picked && !matches!(t, Try::Submit | Try::Pinch) && !(busy && matches!(t, Try::Drag(_) | Try::Type)) {
                    out.bad.push(format!("{at}: \"{label}\" ({t:?}) changes nothing"));
                }
                out.lines.push(format!("{at} | {label} | {t:?} | {}", did.join("; ")));
                if path.is_none() && opened && matches!(role, Role::Button | Role::Link | Role::None | Role::Tab) {
                    deep.push((item, t.clone(), label.clone()));
                }
            }
        }
    }
}

enum Attempt {
    Gone,
    Panic(String),
    Done { did: Vec<String>, unbuilt: Vec<String>, opened: bool },
}

type Found = (u64, Vec<Try>, String, Role, bool);

struct Case<'a> {
    name: &'a str,
    n: usize,
    step: Option<&'a (u64, Try)>,
    item: u64,
    busy: bool,
    words0: &'a str,
}

fn attempt(c: &Case, t: &Try) -> Attempt {
    let first = attempt_once(c, t, false);
    let again = Case { n: c.n + 5, ..*c };
    match first {
        Attempt::Done { ref did, .. } if did.is_empty() && matches!(t, Try::Drag(_)) => attempt_once(&again, &Try::Drag(-1.), false),
        Attempt::Done { ref did, .. } if did.is_empty() && matches!(t, Try::Tap) => match attempt_once(&again, t, true) {
            Attempt::Done { did, unbuilt, opened } if !did.is_empty() => {
                Attempt::Done { did: did.into_iter().map(|d| format!("{d} once typed into")).collect(), unbuilt, opened }
            }
            _ => first,
        },
        other => other,
    }
}

fn attempt_once(c: &Case, t: &Try, typed: bool) -> Attempt {
    let (name, n, step, item, busy, words0) = (c.name, c.n, c.step, c.item, c.busy, c.words0);
    let mut r = open(name, n, step);
    if !r.ok || !r.app.top_canvas().is_some_and(|c| c.list().iter().any(|i| i.id == item)) {
        return Attempt::Gone;
    }
    if typed {
        let fields: Vec<u64> = items(&r.app).iter().filter(|i| r.app.top_canvas().is_some_and(|c| c.act(i.id, On::Text).is_some())).map(|i| i.id).collect();
        if fields.is_empty() {
            return Attempt::Gone;
        }
        for f in fields {
            if act_on(&mut r.app, r.surface, f, &Try::Type).is_err() {
                return Attempt::Gone;
            }
        }
        r.app.core.calls();
    }
    let top = items(&r.app);
    if top.iter().any(|i| i.id == item && ["Allow", "Don't allow", "Keep it", "Merge it"].contains(&i.label.as_str()) || i.id == item && i.label.starts_with("Always allow")) {
        std::thread::sleep(GUARD);
    }
    let typing = top.iter().any(|i| matches!(i.kind, Kind::Input { focus: true, .. }));
    let hides = typing && top.iter().any(|i| i.id == item && i.label == "Hide the keyboard");
    let before = picture(&r.app);
    let route = r.app.top_route();
    let asking: HashSet<String> = r.app.asking().into_iter().collect();
    let cmds = match act_on(&mut r.app, r.surface, item, t) {
        Ok(c) => c,
        Err(w) => return Attempt::Panic(w),
    };
    let calls = r.app.core.calls();
    let asks: Vec<String> = r.app.asking().into_iter().filter(|a| !asking.contains(a)).map(|a| a.split(' ').nth(1).unwrap_or_default().to_string()).collect();
    let moved = (!busy && picture(&r.app) != before) || r.app.top_route() != route;
    let mut did = effects(&cmds, &calls, &asks, moved);
    if hides && cmds.iter().any(|c| matches!(c, Cmd::Blur)) {
        did.push("hides the keyboard".into());
    }
    let after = words(&r.app);
    let mut unbuilt: Vec<String> = UNBUILT.iter().filter(|u| after.contains(**u) && !words0.contains(**u)).map(|u| u.to_string()).collect();
    for c in &cmds {
        if let Cmd::Toast { text, .. } = c
            && UNBUILT.iter().any(|u| text.contains(u))
        {
            unbuilt.push(text.clone());
        }
    }
    let opened = cmds.iter().any(|c| matches!(c, Cmd::Open { how: How::Sheet | How::Menu | How::Side, .. }));
    Attempt::Done { did, unbuilt, opened }
}

fn check(name: &str, chevrons: &HashSet<u32>) -> Seen {
    let mut out = Seen { lines: Vec::new(), bad: Vec::new(), tries: 0 };
    let mut deep = Vec::new();
    screen(name, chevrons, None, &mut out, &mut deep);
    let mut done = HashSet::new();
    for (item, t, label) in std::mem::take(&mut deep) {
        if !done.insert(label.clone()) {
            continue;
        }
        screen(name, chevrons, Some((item, t, label)), &mut out, &mut Vec::new());
    }
    out
}

fn chevrons() -> HashSet<u32> {
    ["chevron-right", "chevron-down", "chevron-left", "chevron-up", "chevrons-up-down"].iter().filter(|n| shape::has(n)).map(|n| shape::icon(n)).collect()
}

fn one(name: &str) -> Seen {
    let run = Command::new(std::env::current_exe().expect("the test binary"))
        .args(["--exact", "every_control_does_something", "--nocapture", "--test-threads", "1"])
        .env("VOUY_BUTTONS_SCREEN", name)
        .output();
    let mut seen = Seen { lines: Vec::new(), bad: Vec::new(), tries: 0 };
    let out = match run {
        Ok(o) => o,
        Err(e) => {
            seen.bad.push(format!("{name}: could not start: {e}"));
            return seen;
        }
    };
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        match line.split_once('\t') {
            Some(("LINE", l)) => seen.lines.push(l.to_string()),
            Some(("BAD", l)) => seen.bad.push(l.to_string()),
            Some(("TRIES", n)) => seen.tries = n.parse().unwrap_or(0),
            _ => {}
        }
    }
    if !out.status.success() {
        seen.bad.push(format!("{name}: the run stopped: {}", String::from_utf8_lossy(&out.stderr).lines().rev().take(3).collect::<Vec<_>>().join(" / ")));
    }
    seen
}

#[test]
fn every_control_does_something() {
    if let Ok(name) = std::env::var("VOUY_BUTTONS_SCREEN") {
        let seen = check(&name, &chevrons());
        seen.lines.iter().for_each(|l| println!("LINE\t{l}"));
        seen.bad.iter().for_each(|l| println!("BAD\t{l}"));
        println!("TRIES\t{}", seen.tries);
        return;
    }
    let began = Instant::now();
    let next = Arc::new(AtomicUsize::new(0));
    let found = Arc::new(Mutex::new(Vec::<(String, Seen)>::new()));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let (next, found) = (next.clone(), found.clone());
            std::thread::spawn(move || {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(name) = NAMES.get(k) else { break };
                    let seen = one(name);
                    found.lock().unwrap_or_else(|e| e.into_inner()).push((name.to_string(), seen));
                }
            })
        })
        .collect();
    for t in threads {
        t.join().expect("a worker");
    }
    let mut all = std::mem::take(&mut *found.lock().unwrap_or_else(|e| e.into_inner()));
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let tries: usize = all.iter().map(|(_, s)| s.tries).sum();
    let lines: Vec<String> = all.iter().flat_map(|(_, s)| s.lines.clone()).collect();
    let bad: Vec<String> = all.iter().flat_map(|(_, s)| s.bad.clone()).collect();
    if let Some(path) = std::env::var_os("VOUY_BUTTONS") {
        let _ = std::fs::write(path, format!("{}\n\nbad:\n{}\n", lines.join("\n"), bad.join("\n")));
    }
    println!("{} screens, {tries} tries, {:.1} s", all.len(), began.elapsed().as_secs_f32());
    assert_eq!(all.len(), NAMES.len());
    assert!(tries > 1000, "only {tries} tries");
    assert!(bad.is_empty(), "{} dead or broken controls:\n{}", bad.len(), bad.join("\n"));
}
