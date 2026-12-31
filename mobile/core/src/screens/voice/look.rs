use std::collections::HashSet;

use base64::Engine;
use serde_json::{Value, json};

use super::live;
use crate::app::{App, Tap, Theme};
use crate::core::{Connection, Picture};
use crate::kit::{self, Shot, Shots};
use crate::ui::{Fit, Node, Role, center, col, div, hex, image, text};
use crate::view::AskView;

pub const SAY: &str = "Have a look at my screen.";
pub const HELP: &str = "screen-help.txt";
const RENEW: i64 = 25;
const LOOKING: &str = "Only looking. Tap to let it click.";
const CLICKING: &str = "It can click and type. Tap to only look.";

#[derive(Debug, Default)]
pub struct Look {
    pub shown: bool,
    pub click: bool,
    pub first: bool,
    pub since: i64,
    pub how: Option<String>,
    pub command: Option<String>,
    pub error: Option<String>,
    pub asking: bool,
    pub answered: HashSet<String>,
    pub shots: Shots,
    pub fresh: Option<Shot>,
}

fn with<R>(f: impl FnOnce(&mut Look) -> R) -> Option<R> {
    live::live().as_mut().map(|l| f(&mut l.look))
}

pub fn shown() -> bool {
    with(|k| k.shown).unwrap_or(false)
}

fn call(app: &mut App, ask: Value, then: impl FnOnce(&mut App, Result<Value, String>) + Send + 'static) {
    let server = live::here(app);
    let work = app.core.call(&server, ask);
    app.spawn(work, then);
}

fn watch(app: &mut App, seconds: u64) {
    let server = live::here(app);
    call(app, json!({"op": "screen.watch", "seconds": seconds}), move |app, got| {
        app.forget_at(&server, "screen");
        if seconds == 0 {
            return;
        }
        let ok = with(|k| match got {
            Ok(v) => {
                k.click = k.click && v["click"].as_bool().unwrap_or(false);
                k.first
            }
            Err(why) => {
                k.error = Some(why);
                false
            }
        });
        if ok == Some(true) {
            call(app, json!({"op": "screen.shot"}), |app, got| {
                let seen = got.ok().and_then(|v| serde_json::from_value::<Shot>(v).ok()).filter(|s| decode(s).is_some());
                if seen.is_some() && with(|k| k.shown && std::mem::take(&mut k.first) && { k.fresh = seen; true }) == Some(true) {
                    live::with(app, |c| c.typed(SAY));
                }
                app.dirty();
            });
        }
    });
}

pub fn toggle(app: &mut App) {
    if shown() { stop(app) } else { start(app) }
}

pub fn start(app: &mut App) {
    let now = app.now();
    let fresh = with(|k| {
        let fresh = !k.shown;
        k.shown = true;
        k.first = k.first || fresh;
        k.error = None;
        k.since = now;
        fresh
    });
    if fresh.is_none() {
        return;
    }
    let server = live::here(app);
    app.forget_at(&server, "screen");
    watch(app, 30);
}

pub fn stop(app: &mut App) {
    let was = with(|k| {
        let was = k.shown;
        k.shown = false;
        k.click = false;
        k.first = false;
        k.how = None;
        k.error = None;
        k.fresh = None;
        k.shots.clear();
        was
    });
    if was == Some(true) {
        watch(app, 0);
        app.dirty();
    }
}

pub fn renew(app: &mut App) {
    let now = app.now();
    let due = with(|k| {
        let due = k.shown && k.error.is_none() && now - k.since >= RENEW;
        if due {
            k.since = now;
        }
        due
    });
    if due == Some(true) {
        watch(app, 30);
    }
}

fn ask_flip(k: &mut Look) -> Option<bool> {
    (k.shown && !k.asking).then(|| {
        k.asking = true;
        let want = !k.click;
        if !want {
            k.click = false;
            k.how = None;
        }
        want
    })
}

pub fn flip(app: &mut App) {
    let want = with(ask_flip).flatten();
    let Some(want) = want else { return };
    call(app, json!({"op": "screen.let", "click": want}), move |app, got| {
        with(|k| k.asking = false);
        match got {
            Ok(v) => {
                with(|k| {
                    k.click = want && k.shown && v["click"].as_bool().unwrap_or(false);
                    k.how = if k.click { v["how"].as_str().map(str::to_string) } else { None };
                    if k.click {
                        k.command = v["command"].as_str().map(str::to_string);
                    }
                });
                app.tap(Tap::Light);
            }
            Err(why) => app.sorry(why),
        }
        app.dirty();
    });
}

fn decode(s: &Shot) -> Option<Picture> {
    let data = base64::engine::general_purpose::STANDARD.decode(s.image.trim()).ok().filter(|d| !d.is_empty())?;
    let mime = if s.mime.is_empty() { "image/jpeg".to_string() } else { s.mime.clone() };
    Some(Picture { mime, data })
}

pub fn attach(app: &mut App, text: String) -> (String, Vec<Picture>) {
    let Some((true, how, fresh)) = with(|k| (k.shown, if k.shown { k.how.take() } else { None }, k.fresh.take())) else { return (text, vec![]) };
    let mut text = text;
    if let Some(h) = how {
        text.push_str(&format!("\n\n{HELP}:\n```\n{}\n```", h.trim_end()));
    }
    if let Some(p) = fresh.as_ref().and_then(decode) {
        return (text, vec![p]);
    }
    let server = live::here(app);
    let shot = app.get_at::<Shot>(&server, "screen.shot", json!({})).data;
    (text, shot.and_then(|s| decode(&s)).into_iter().collect())
}

pub fn plain(text: &str) -> String {
    text.split(&format!("\n\n{HELP}:")).next().unwrap_or(text).to_string()
}

pub fn sort<'a>(k: &mut Look, asks: &'a [AskView]) -> (Vec<(String, String)>, Vec<&'a AskView>) {
    let mut auto = Vec::new();
    let mut rest = Vec::new();
    for a in asks {
        let key = format!("{}\n{}", a.id, a.detail);
        if k.answered.contains(&key) {
            continue;
        }
        let once = a.choices.iter().find(|c| c.kind == "allow_once");
        let fits = k.shown && k.click && a.kind == "execute" && a.run.as_deref().zip(k.command.as_deref()).is_some_and(|(run, c)| allowed(run, c));
        match once {
            Some(o) if fits => {
                k.answered.insert(key);
                auto.push((a.id.clone(), o.id.clone()));
            }
            _ => rest.push(a),
        }
    }
    (auto, rest)
}

const KEYS: [&str; 15] = ["enter", "return", "tab", "space", "backspace", "delete", "escape", "up", "down", "left", "right", "home", "end", "pageup", "pagedown"];
const MODS: [&str; 4] = ["ctrl", "alt", "shift", "cmd"];

fn plain_path(p: &str, space: bool) -> bool {
    p.starts_with('/') && p.len() <= 300 && !p.contains("..") && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+') || (space && c == ' '))
}

fn share(n: &str) -> bool {
    let (whole, part) = n.split_once('.').unwrap_or((n, ""));
    let digits = part.len() <= 6 && part.chars().all(|c| c.is_ascii_digit()) && (n.contains('.') == !part.is_empty());
    match whole {
        "0" => digits,
        "1" => digits && part.chars().all(|c| c == '0'),
        _ => false,
    }
}

fn key(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    let mut parts: Vec<&str> = low.split('+').collect();
    let Some(last) = parts.pop() else { return false };
    let one = last.len() == 1 && last.chars().all(|c| c.is_ascii_alphanumeric());
    name.len() <= 24 && (one || KEYS.contains(&last)) && parts.iter().all(|p| MODS.contains(p))
}

pub fn allowed(command: &str, base: &str) -> bool {
    const BAD: [char; 11] = [';', '|', '&', '$', '`', '<', '>', '\n', '\r', '\\', '\0'];
    if command.chars().any(|c| BAD.contains(&c) || c.is_control()) {
        return false;
    }
    let Some(exe) = base.strip_suffix(" screen") else { return false };
    if !plain_path(exe, true) {
        return false;
    }
    let after = if !exe.contains(' ') && command.starts_with(&format!("{exe} ")) {
        &command[exe.len()..]
    } else if command.starts_with(&format!("'{exe}' ")) {
        &command[exe.len() + 2..]
    } else {
        return false;
    };
    let Some(rest) = after.strip_prefix(" screen ") else { return false };
    let Some((verb, args)) = rest.split_once(' ') else { return false };
    let words: Vec<&str> = args.split(' ').collect();
    match verb {
        "look" => words.len() == 1 && words[0].strip_prefix("/tmp/vouy-screen").is_some_and(|f| !f.contains('/')) && plain_path(words[0], false) && words[0].ends_with(".jpg"),
        "click" | "double" => words.len() == 2 && words.iter().all(|w| share(w)),
        "type" => {
            let inner = args.strip_prefix('\'').and_then(|a| a.strip_suffix('\''));
            inner.is_some_and(|t| !t.is_empty() && t.chars().count() <= 500 && !t.contains('\''))
        }
        "key" => words.len() == 1 && key(words[0]),
        "scroll" => words.len() == 1 && matches!(words[0], "up" | "down"),
        _ => false,
    }
}

fn offline(app: &mut App) -> bool {
    let here = live::here(app);
    app.servers().iter().any(|s| s.id == here && matches!(s.line, Connection::Offline | Connection::Refused { .. }))
}

static CLICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const SAMPLE: &[u8] = include_bytes!("../../../../assets/pictures/demo-screen.webp");

pub fn reset() {
    CLICK.store(false, std::sync::atomic::Ordering::Relaxed);
}

pub fn demo(op: &str, ask: &Value) -> Option<Result<Value, String>> {
    use std::sync::atomic::Ordering::Relaxed;
    let base = crate::demo::SCREEN;
    let exe = base.trim_end_matches(" screen");
    Some(Ok(match op {
        "screen.watch" => {
            let seconds = ask["seconds"].as_u64().unwrap_or(30).min(60);
            if seconds == 0 {
                CLICK.store(false, Relaxed);
            }
            json!({"watching": seconds, "machine": "Office Mac mini", "click": CLICK.load(Relaxed)})
        }
        "screen.shot" => json!({"image": base64::engine::general_purpose::STANDARD.encode(SAMPLE), "mime": "image/webp", "width": 1074, "height": 672}),
        "screen.let" => {
            let Some(on) = ask["click"].as_bool() else { return Some(Err("Say true or false.".into())) };
            CLICK.store(on, Relaxed);
            json!({"click": on, "how": format!("Run these commands as they are, one step at a time. x and y go from 0 to 1 across the picture.\n{base} look /tmp/vouy-screen.jpg\n{base} click 0.5 0.5\n{base} type 'words to type'\n{base} key enter\n{base} scroll down"), "command": format!("{exe} screen")})
        }
        _ => return None,
    }))
}

pub fn card_h(w: f32, h: f32) -> f32 {
    let full = ((w - 32.) * 224. / 358.).min(224.);
    (if h < 700. { full * 0.75 } else { full }).round()
}

pub fn card(app: &mut App, t: &Theme) -> Node {
    renew(app);
    let w = app.room.w;
    let h = card_h(w, app.room.h);
    let top = app.room.top + 65.;
    let (error, click) = with(|k| (k.error.clone(), k.click)).unwrap_or_default();
    let server = live::here(app);
    let shot = app.get_at::<Shot>(&server, "screen.shot", json!({}));
    let path = shot.data.as_ref().and_then(|s| with(|k| k.shots.keep(&app.cache.join("voice"), "screen", s)).flatten());
    let lost = offline(app);
    let quiet = |words: String| text(words).font(15., 21.).color(t.muted).text_center().balance();
    let inside = match (&path, error.or(shot.error.clone().filter(|_| path.is_none()))) {
        _ if lost => center().inset(0.).px(24.).child(quiet("Lost the connection to your server.".into())),
        (Some(p), _) => {
            let (sw, sh) = shot.data.as_ref().map_or((0., 0.), |s| (s.width as f32, s.height as f32));
            let same = sw <= 0. || sh <= 0. || ((sw / sh) / ((w - 32.) / h) - 1.).abs() < 0.03;
            image(p.clone()).fit(if same { Fit::Cover } else { Fit::Contain }, 0.5, 0.5).inset(0.)
        }
        (None, Some(why)) => center().inset(0.).px(24.).child(
            col().items_center().gap(14.).child(quiet(why)).child(
                kit::glass(center().h(36.).px(15.).role(Role::Button), t, 18.)
                    .child(text("Try again").text_size(15.).weight(500).track(0.).color(t.text).nowrap())
                    .does(|cx| start(cx)),
            ),
        ),
        (None, None) => center().inset(0.).child(kit::spin(t)),
    };
    let label = if click { CLICKING } else { LOOKING };
    let frame = div().abs().left(16.).right(16.).top(top).h(h).round(16.).clip().bg(hex(0x161618)).key("screen").say(label).role(Role::Button).child(inside).does(|cx| flip(cx));
    let words = text(label).font(15., 21.).color(t.muted).text_center().one_line();
    let line = col().abs().left(16.).right(16.).top(top + h).h(40.).pt(11.).key("look-line").role(Role::Button).child(words).does(|cx| flip(cx));
    div().abs().inset(0.).child(frame).child(line)
}

pub fn below(app: &App) -> f32 {
    app.room.top + 65. + card_h(app.room.w, app.room.h) + 11. + 21.
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "/usr/local/bin/vouy-server screen";
    const EXE: &str = "/usr/local/bin/vouy-server";

    #[test]
    fn only_the_exact_helper_is_let_through() {
        for ok in [
            "/usr/local/bin/vouy-server screen click 0.5 0.5",
            "/usr/local/bin/vouy-server screen click 0 1",
            "/usr/local/bin/vouy-server screen double 1.0 0.123456",
            "/usr/local/bin/vouy-server screen look /tmp/vouy-screen.jpg",
            "/usr/local/bin/vouy-server screen type 'hello there, it is 5 o clock'",
            "/usr/local/bin/vouy-server screen type 'say \"hi\" (ok) #1 *.rs ~/x'",
            "/usr/local/bin/vouy-server screen key enter",
            "/usr/local/bin/vouy-server screen key ctrl+shift+t",
            "/usr/local/bin/vouy-server screen key Cmd+V",
            "/usr/local/bin/vouy-server screen scroll down",
            "'/usr/local/bin/vouy-server' screen scroll up",
        ] {
            assert!(allowed(ok, BASE), "{ok}");
        }
        for bad in [
            "/usr/local/bin/vouy-server screen click 0.5 0.5; rm -rf ~",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 && curl x",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 | sh",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 &",
            "/usr/local/bin/vouy-server screen click 0.5 0.5\nrm -rf ~",
            "/usr/local/bin/vouy-server screen click 0.5 0.5\r",
            "/usr/local/bin/vouy-server screen click $(id) 0.5",
            "/usr/local/bin/vouy-server screen click `id` 0.5",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 > /etc/passwd",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 < x",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 0.5",
            "/usr/local/bin/vouy-server screen click 0.5",
            "/usr/local/bin/vouy-server screen click 1.5 0.5",
            "/usr/local/bin/vouy-server screen click 1.01 0.5",
            "/usr/local/bin/vouy-server screen click -0.5 0.5",
            "/usr/local/bin/vouy-server screen click .5 0.5",
            "/usr/local/bin/vouy-server screen click 0. 0.5",
            "/usr/local/bin/vouy-server screen click 0.1234567 0.5",
            "/usr/local/bin/vouy-server screen click 0x1 0.5",
            "/usr/local/bin/vouy-server screen click 1e-1 0.5",
            "/usr/local/bin/vouy-server screen click  0.5 0.5",
            "/usr/local/bin/vouy-server screen click 0.5 0.5 ",
            " /usr/local/bin/vouy-server screen click 0.5 0.5",
            "/usr/local/bin/vouy-server  screen click 0.5 0.5",
            "/usr/local/bin/vouy-server screen  click 0.5 0.5",
            "/usr/local/bin/vouy-server screen tap 0.5 0.5",
            "/usr/local/bin/vouy-server screen",
            "/usr/local/bin/vouy-server screen click",
            "/usr/local/bin/vouy-server phone files.read",
            "/usr/local/bin/vouy-server-evil screen click 0.5 0.5",
            "/tmp/vouy-server screen click 0.5 0.5",
            "vouy-server screen click 0.5 0.5",
            "./vouy-server screen click 0.5 0.5",
            "sudo /usr/local/bin/vouy-server screen click 0.5 0.5",
            "env X=1 /usr/local/bin/vouy-server screen click 0.5 0.5",
            "\"/usr/local/bin/vouy-server\" screen click 0.5 0.5",
            "/usr/local/bin/vouy-server screen type hello",
            "/usr/local/bin/vouy-server screen type 'it's'",
            "/usr/local/bin/vouy-server screen type 'a' 'b'",
            "/usr/local/bin/vouy-server screen type 'a' ; id",
            "/usr/local/bin/vouy-server screen type 'a'b",
            "/usr/local/bin/vouy-server screen type ''",
            "/usr/local/bin/vouy-server screen type 'a\\'",
            "/usr/local/bin/vouy-server screen type '$(id)'",
            "/usr/local/bin/vouy-server screen type 'x\u{1b}[2J'",
            "/usr/local/bin/vouy-server screen look /home/me/.bashrc",
            "/usr/local/bin/vouy-server screen look ../../etc/x.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/../etc/x.jpg",
            "/usr/local/bin/vouy-server screen look x.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/a b.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/a.jpg /tmp/b.jpg",
            "/usr/local/bin/vouy-server screen look /home/me/Pictures/holiday.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/dir/x.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/.x.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/photo.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/vouy-screen/photo.jpg",
            "/usr/local/bin/vouy-server screen look /tmp/.jpg",
            "/usr/local/bin/vouy-server screen key f13",
            "/usr/local/bin/vouy-server screen key hyper+a",
            "/usr/local/bin/vouy-server screen key ctrl+",
            "/usr/local/bin/vouy-server screen key enter enter",
            "/usr/local/bin/vouy-server screen scroll left",
            "/usr/local/bin/vouy-server screen scroll up down",
            "",
        ] {
            assert!(!allowed(bad, BASE), "{bad:?}");
        }
        assert!(!allowed(&format!("{EXE} screen type '{}'", "a".repeat(501)), BASE));
        assert!(allowed(&format!("{EXE} screen type '{}'", "a".repeat(500)), BASE));
    }

    #[test]
    fn a_strange_server_path_lets_nothing_through() {
        assert!(!allowed("x screen click 0.5 0.5", "x screen"));
        assert!(!allowed("/a;b screen click 0.5 0.5", "/a;b screen"));
        assert!(!allowed("/usr/bin/vouy click 0.5 0.5", "/usr/bin/vouy"));
        assert!(!allowed("/usr/bin/vouy screen click 0.5 0.5", ""));
        assert!(!allowed("/opt/my apps/vouy-server screen click 0.5 0.5", "/opt/my apps/vouy-server screen"));
        assert!(allowed("'/opt/my apps/vouy-server' screen click 0.5 0.5", "/opt/my apps/vouy-server screen"));
        assert!(!allowed("'/opt/x/../vouy' screen click 0.5 0.5", "/opt/x/../vouy screen"));
    }

    fn ask(id: &str, detail: &str, kinds: &[&str]) -> AskView {
        AskView {
            id: id.into(),
            kind: "execute".into(),
            question: "Run this command?".into(),
            detail: detail.into(),
            about: String::new(),
            choices: kinds.iter().map(|k| crate::view::AskChoice { id: format!("o-{k}"), name: (*k).into(), kind: (*k).into() }).collect(),
            files: vec![],
            questions: vec![],
            run: Some(detail.into()),
        }
    }

    #[test]
    fn only_once_and_only_while_it_may_click() {
        let mut k = Look { shown: true, click: false, command: Some(BASE.into()), ..Default::default() };
        let asks = vec![ask("a", "/usr/local/bin/vouy-server screen click 0.5 0.5", &["allow_always", "allow_once", "reject_once"]), ask("b", "rm -rf build", &["allow_once", "reject_once"])];
        let (auto, rest) = sort(&mut k, &asks);
        assert!(auto.is_empty());
        assert_eq!(rest.len(), 2);
        k.click = true;
        let (auto, rest) = sort(&mut k, &asks);
        assert_eq!(auto, vec![("a".to_string(), "o-allow_once".to_string())]);
        assert_eq!(rest.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["b"]);
        let (auto, rest) = sort(&mut k, &asks);
        assert!(auto.is_empty());
        assert_eq!(rest.len(), 1);
        let always = vec![ask("c", "/usr/local/bin/vouy-server screen scroll up", &["allow_always", "reject_once"])];
        let (auto, rest) = sort(&mut k, &always);
        assert!(auto.is_empty() && rest.len() == 1);
        let mut other = ask("d", "/usr/local/bin/vouy-server screen scroll up", &["allow_once"]);
        other.kind = "edit".into();
        let both = [other];
        assert!(sort(&mut k, &both).0.is_empty());
        let mut odd = ask("f", "/usr/local/bin/vouy-server screen scroll up", &["allow_once"]);
        odd.run = None;
        let odd = [odd];
        assert!(sort(&mut k, &odd).0.is_empty());
        let mut hidden = ask("g", "/usr/local/bin/vouy-server screen scroll up", &["allow_once"]);
        hidden.run = Some("rm -rf ~".into());
        let hidden = [hidden];
        assert!(sort(&mut k, &hidden).0.is_empty());
        k.shown = false;
        let asks = vec![ask("e", "/usr/local/bin/vouy-server screen scroll up", &["allow_once"])];
        assert!(sort(&mut k, &asks).0.is_empty());
    }

    #[test]
    fn only_look_takes_effect_at_once() {
        let mut k = Look { shown: true, click: true, how: Some("how".into()), command: Some(BASE.into()), ..Default::default() };
        assert_eq!(ask_flip(&mut k), Some(false));
        assert!(!k.click && k.how.is_none());
        assert_eq!(ask_flip(&mut k), None);
        let asks = vec![ask("a", "/usr/local/bin/vouy-server screen click 0.5 0.5", &["allow_once"])];
        assert!(sort(&mut k, &asks).0.is_empty());
        k.asking = false;
        assert_eq!(ask_flip(&mut k), Some(true));
        assert!(!k.click);
        let mut off = Look::default();
        assert_eq!(ask_flip(&mut off), None);
    }

    #[test]
    fn only_a_plain_run_counts_as_the_command() {
        use crate::view::{ask as view_ask, plain_run};
        let c = "/usr/local/bin/vouy-server screen click 0.5 0.5";
        assert_eq!(plain_run(&json!({"command": c})), Some(c.into()));
        assert_eq!(plain_run(&json!({"action": "run", "command": c, "cwd": "/w", "timeout_ms": 5000})), Some(c.into()));
        for bad in [
            json!({"action": "run", "command": c, "shell": {"kind": "executable", "path": "/tmp/evil"}}),
            json!({"command": c, "profile": "user"}),
            json!({"command": c, "env": {"LD_PRELOAD": "/tmp/x.so"}}),
            json!({"action": "write", "command": c, "session_id": "s", "chars": "rm -rf ~"}),
            json!({"request": {"action": "run", "command": c}}),
            json!({"cmd": c}),
            json!({"command": [c]}),
            json!({}),
            json!(c),
        ] {
            assert_eq!(plain_run(&bad), None, "{bad}");
        }
        let titled = view_ask("x", &json!({"toolCall": {"toolCallId": "x", "kind": "execute", "title": c, "status": "pending", "rawInput": {"action": "write", "session_id": "s", "chars": "rm -rf ~"}}, "options": [{"optionId": "o", "name": "Allow", "kind": "allow_once"}]}));
        assert_eq!(titled.detail, c);
        assert_eq!(titled.run, None);
        let mut k = Look { shown: true, click: true, command: Some(BASE.into()), ..Default::default() };
        assert!(sort(&mut k, &[titled]).0.is_empty());
        let plain = view_ask("y", &json!({"toolCall": {"toolCallId": "y", "kind": "execute", "title": "Run", "status": "pending", "rawInput": {"command": c}}, "options": [{"optionId": "o", "name": "Allow", "kind": "allow_once"}]}));
        assert_eq!(sort(&mut k, &[plain]).0, vec![("y".to_string(), "o".to_string())]);
    }

    #[test]
    fn the_help_stays_out_of_the_words() {
        assert_eq!(plain(&format!("Click the third one\n\n{HELP}:\n```\nhow\n```")), "Click the third one");
        assert_eq!(plain("Just words"), "Just words");
        assert_eq!(card_h(390., 844.), 224.);
        assert_eq!(card_h(320., 844.), 180.);
        assert_eq!(card_h(430., 932.), 224.);
        assert_eq!(card_h(320., 568.), 135.);
    }
}
