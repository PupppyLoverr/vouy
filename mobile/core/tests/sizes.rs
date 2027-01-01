use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use vouy_mobile::app::{App, Did, Event, Host, Mode, Room};
use vouy_mobile::ui::{Axis, Fill, Item, Kind, act};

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

#[derive(Clone, Copy)]
struct Size {
    name: &'static str,
    w: f32,
    h: f32,
    top: f32,
    bottom: f32,
    tablet: bool,
    light: bool,
    big: bool,
}

const fn size(name: &'static str, w: f32, h: f32, top: f32, bottom: f32, tablet: bool, light: bool) -> Size {
    Size { name, w, h, top, bottom, tablet, light, big: false }
}

const SIZES: [Size; 9] = [
    size("se", 375., 667., 20., 0., false, true),
    size("mini", 375., 812., 50., 34., false, false),
    size("pro", 393., 852., 59., 34., false, true),
    size("air", 402., 874., 62., 34., false, false),
    size("max", 440., 956., 62., 34., false, true),
    size("pad", 820., 1180., 24., 20., true, false),
    size("pad-wide", 1180., 820., 24., 20., true, true),
    size("split", 507., 820., 24., 20., true, false),
    Size { name: "big-text", w: 390., h: 844., top: 47., bottom: 34., tablet: false, light: false, big: true },
];

const KEYBOARD: f32 = 336.;
const SMALLEST: f32 = 32.;
const ROOM: f32 = 44.;
const WIDEST: f32 = 760.;
const SHEET: f32 = 600.;

#[derive(Clone, Copy, Default)]
struct Rect {
    x: f32,
    y: f32,
    r: f32,
    b: f32,
}

impl Rect {
    fn cut(self, o: Rect) -> Rect {
        Rect { x: self.x.max(o.x), y: self.y.max(o.y), r: self.r.min(o.r), b: self.b.min(o.b) }
    }

    fn empty(self) -> bool {
        self.r - self.x < 0.5 || self.b - self.y < 0.5
    }

    fn area(self) -> f32 {
        if self.empty() { 0. } else { (self.r - self.x) * (self.b - self.y) }
    }

    fn w(self) -> f32 {
        self.r - self.x
    }

    fn h(self) -> f32 {
        self.b - self.y
    }

    fn holds(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.r && y >= self.y && y <= self.b
    }
}

struct Spot {
    item: Arc<Item>,
    at: Rect,
    seen: Rect,
    window: Rect,
    roll: Option<u64>,
    shift: f32,
    sideways: bool,
    line: Vec<u64>,
}

fn taps(i: &Item) -> bool {
    i.acts & (act::TAP | act::HOLD) != 0 && i.acts & (act::SCRIM | act::PANEL) == 0 || matches!(i.kind, Kind::Toggle { .. } | Kind::Input { .. })
}

fn is_control(i: &Item) -> bool {
    i.acts & (act::TAP | act::HOLD | act::DRAG) != 0 && i.acts & (act::SCRIM | act::PANEL) == 0 || matches!(i.kind, Kind::Toggle { .. } | Kind::Input { .. })
}

fn is_text(i: &Item) -> bool {
    matches!(&i.kind, Kind::Text { runs, .. } if runs.iter().any(|r| !r.text.trim().is_empty()))
}

fn cover(s: &Spot) -> Option<Rect> {
    let look = s.item.look.as_ref().filter(|l| l.opacity > 0.9)?;
    let solid = |c: vouy_mobile::ui::Color| c.a() > 0.9;
    let (y, b) = match &look.fill {
        Fill::Solid { color } if solid(*color) => (s.at.y, s.at.b),
        Fill::Glass { .. } => (s.at.y, s.at.b),
        Fill::Linear { angle, stops } if *angle == 0. || *angle == 180. => {
            let deep = stops.iter().take_while(|p| solid(p.color)).last()?.at;
            if stops.first().is_none_or(|p| p.at > 0.01) {
                return None;
            }
            let h = s.at.h() * deep;
            if *angle == 0. { (s.at.b - h, s.at.b) } else { (s.at.y, s.at.y + h) }
        }
        _ => return None,
    };
    let r = Rect { x: s.at.x, y, r: s.at.r, b }.cut(s.seen);
    (!r.empty()).then_some(r)
}

fn down(i: &Item) -> bool {
    matches!(i.kind, Kind::Scroll { axis: Axis::Down | Axis::Both, .. })
}

fn spots(items: &[Arc<Item>], offset: &dyn Fn(u64) -> f32, w: f32, h: f32) -> Vec<Spot> {
    let screen = Rect { x: 0., y: 0., r: w, b: h };
    let mut done: HashMap<u64, usize> = HashMap::new();
    let mut out: Vec<Spot> = Vec::with_capacity(items.len());
    for item in items {
        let parent = done.get(&item.parent).map(|n| &out[*n]);
        let (ox, oy, seen, window, roll, sideways, mut line, gone) = match parent {
            None => (0., 0., screen, screen, None, false, Vec::new(), false),
            Some(p) => {
                let pi = &p.item;
                let clip = pi.look.as_ref().is_some_and(|l| l.clip) || matches!(pi.kind, Kind::Scroll { .. });
                let seen = if clip { p.seen.cut(p.at) } else { p.seen };
                let window = if clip { p.window.cut(p.at) } else { p.window };
                let shift = if down(pi) { offset(pi.id) } else { 0. };
                let across = matches!(pi.kind, Kind::Scroll { axis: Axis::Across | Axis::Both, .. }) || pi.acts & (act::DRAG | act::PINCH) != 0;
                let roll = if down(pi) { Some(pi.id) } else { p.roll };
                let faded = pi.look.as_ref().is_some_and(|l| l.opacity < 0.05) || p.seen.empty() && p.line.is_empty();
                (p.at.x, p.at.y - shift, seen, window, roll, p.sideways || across, p.line.clone(), faded || p.item.look.as_ref().is_some_and(|l| l.opacity < 0.05))
            }
        };
        if parent.is_some() {
            line.push(item.parent);
        }
        let at = Rect { x: ox + item.x, y: oy + item.y, r: ox + item.x + item.w, b: oy + item.y + item.h };
        let hidden = gone || item.look.as_ref().is_some_and(|l| l.opacity < 0.05);
        let seen = if hidden { Rect::default() } else { seen.cut(at) };
        done.insert(item.id, out.len());
        let shift = if down(item) { offset(item.id) } else { 0. };
        out.push(Spot { item: item.clone(), at, seen, window, roll, shift, sideways, line });
    }
    out
}

struct Check<'a> {
    screen: &'a str,
    size: &'a str,
    w: f32,
    h: f32,
    top: f32,
    home: f32,
    keyboard: f32,
    wrong: Vec<String>,
    small: Vec<String>,
}

fn words(i: &Item) -> String {
    let t = match &i.kind {
        Kind::Text { runs, .. } => runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" "),
        Kind::Input { hint, text, .. } => if text.is_empty() { hint.clone() } else { text.clone() },
        _ => i.label.clone(),
    };
    let t: String = t.chars().take(28).collect();
    if t.is_empty() { format!("#{:x}", i.id & 0xffff) } else { t }
}

impl Check<'_> {
    fn backdrop(&self, s: &Spot) -> bool {
        s.at.w() >= self.w * 0.5 && s.at.h() >= self.h * 0.5
    }

    fn bad(&mut self, what: String) {
        self.wrong.push(format!("{} {}: {what}", self.screen, self.size));
    }

    fn run(&mut self, spots: &[Spot]) {
        let at_rest = |s: &Spot| s.roll.is_none();
        for s in spots.iter() {
            let i = &s.item;
            let (text, control) = (is_text(i), is_control(i));
            if (!text && !control) || s.seen.empty() {
                continue;
            }
            if (self.keyboard == 0. || matches!(i.kind, Kind::Input { .. })) && !s.sideways {
                let window = s.window.cut(Rect { x: 0., y: -1e9, r: self.w, b: 1e9 });
                if let Kind::Text { runs, inks, .. } = &i.kind {
                    for r in runs.iter().filter(|r| !r.text.trim().is_empty()) {
                        let (a, b) = (s.at.x + r.x, s.at.x + r.x + r.w);
                        let y = s.at.y + r.y;
                        let size = inks.get(usize::from(r.ink)).map_or(16., |k| k.size);
                        let (high, low) = (y - size * 0.7, y + size * 0.2);
                        let cut = |edge: f32| high < edge - 0.6 && low > edge + 0.6;
                        if s.roll.is_none() && (cut(s.window.y) || cut(s.window.b)) {
                            self.bad(format!("text \"{}\" is cut by the box around it ({high:.0} to {low:.0}, room {:.0} to {:.0})", words(i), s.window.y, s.window.b));
                            break;
                        }
                        if y < s.seen.y || y - 4. > s.seen.b {
                            continue;
                        }
                        if a < window.x - 0.6 || b > window.r + 0.6 {
                            let end = if r.text.ends_with('\u{2026}') { " (dots)" } else { "" };
                            self.bad(format!("text \"{}\" runs from {a:.0} to {b:.0}, its room is {:.0} to {:.0}{end}", words(i), window.x, window.r));
                            break;
                        }
                        if r.x + r.w > i.w + 0.6 && !r.text.ends_with('\u{2026}') {
                            self.bad(format!("text \"{}\" is wider than its box ({:.0} > {:.0}) and has no dots", words(i), r.x + r.w, i.w));
                            break;
                        }
                    }
                } else if control && (s.at.x < -0.6 || s.at.r > self.w + 0.6) && s.seen.w() < s.at.w() - 0.6 {
                    self.bad(format!("control \"{}\" reaches past the side ({:.0} to {:.0})", words(i), s.at.x, s.at.r));
                }
            }
            if self.keyboard > 0. {
                continue;
            }
            if at_rest(s) && !s.sideways && !self.backdrop(s) {
                if s.at.y < self.top - 0.6 && s.seen.y < self.top - 0.6 {
                    self.bad(format!("\"{}\" sits under the status bar (top {:.0}, bar {:.0})", words(i), s.seen.y, self.top));
                } else if s.seen.b > self.h - self.home + 0.6 {
                    self.bad(format!("\"{}\" sits under the home bar (bottom {:.0} of {:.0})", words(i), s.seen.b, self.h - self.home));
                }
                if s.at.b < -0.5 || s.at.y > self.h + 0.5 {
                    self.bad(format!("\"{}\" is off the screen at {:.0}", words(i), s.at.y));
                }
            }
        }
        if self.keyboard > 0. {
            self.typing(spots);
            return;
        }
        self.hidden(spots);
        self.overlaps(spots);
        self.spills(spots);
        self.wide(spots);
    }

    fn wide(&mut self, spots: &[Spot]) {
        if self.w <= WIDEST {
            return;
        }
        for s in spots.iter().filter(|s| !s.seen.empty() && !s.sideways) {
            let i = &s.item;
            if i.acts & act::PANEL != 0 && s.at.w() > SHEET + 0.6 {
                self.bad(format!("a sheet is {:.0} wide, more than {SHEET:.0}", s.at.w()));
            }
            if is_control(i) && s.roll.is_some() && i.acts & act::DRAG == 0 && s.at.w() > WIDEST + 0.6 && !self.backdrop(s) {
                self.bad(format!("the control \"{}\" is {:.0} wide, wider than a page should be", words(i), s.at.w()));
            }
            if let Kind::Text { runs, .. } = &i.kind
                && let Some(r) = runs.iter().find(|r| r.w > WIDEST + 0.6)
            {
                self.bad(format!("the line \"{}\" is {:.0} wide, too long to read", words(i), r.w));
            }
        }
    }

    fn scroll(&mut self, spots: &[Spot], id: u64) {
        for (n, s) in spots.iter().enumerate() {
            let Kind::Scroll { ch, axis: Axis::Down | Axis::Both, .. } = s.item.kind else { continue };
            if s.seen.empty() || s.item.id != id {
                continue;
            }
            if s.at.y < -0.6 || s.at.b > self.h + 0.6 {
                self.bad(format!("a scroll from {:.0} to {:.0} does not fit the screen", s.at.y, s.at.b));
            }
            let inner: Vec<&Spot> = spots.iter().filter(|o| o.line.contains(&s.item.id) && o.roll == Some(s.item.id) && (is_text(&o.item) || is_control(&o.item)) && (!o.seen.empty() || o.at.cut(s.seen).empty())).collect();
            let Some(last) = inner.iter().max_by(|a, b| a.at.b.total_cmp(&b.at.b)) else { continue };
            let most = (ch - s.item.h).max(0.);
            let end = last.at.b + s.shift - most;
            let mut floor = (self.h - self.home).min(s.at.b);
            for o in &spots[n + 1..] {
                if o.line.contains(&s.item.id) || o.seen.empty() {
                    continue;
                }
                let over = if is_control(&o.item) || is_text(&o.item) { Some(o.seen) } else { cover(o) };
                let Some(r) = over else { continue };
                if r.r <= last.at.x || r.x >= last.at.r || r.y >= s.at.b || r.y <= s.at.y + s.item.h * 0.5 {
                    continue;
                }
                floor = floor.min(r.y);
            }
            if std::env::var("VOUY_SIZES_SAY").is_ok() {
                println!("SAY {} {}: scroll {:.0}..{:.0} last \"{}\" ends {end:.0} floor {floor:.0}", self.screen, self.size, s.at.y, s.at.b, words(&last.item));
            }
            if end > floor + 1. {
                self.bad(format!("the last row \"{}\" of a scroll stops at {end:.0}, under a bar at {floor:.0}", words(&last.item)));
            }
        }
    }

    fn hidden(&mut self, spots: &[Spot]) {
        let covers: Vec<(usize, Rect)> = spots.iter().enumerate().filter(|(_, o)| o.item.acts & act::PANEL == 0 && !o.line.iter().any(|p| spots.iter().any(|q| q.item.id == *p && q.item.acts & act::PANEL != 0))).filter_map(|(n, o)| Some((n, cover(o)?))).collect();
        for (n, s) in spots.iter().enumerate() {
            let i = &s.item;
            if s.roll.is_some() || s.sideways || s.seen.empty() || self.backdrop(s) || !(is_text(i) || is_control(i)) {
                continue;
            }
            for (k, r) in &covers {
                let o = &spots[*k];
                if *k <= n || o.line.contains(&i.id) || s.line.contains(&o.item.id) {
                    continue;
                }
                if s.seen.cut(*r).area() > s.seen.area() * 0.5 {
                    self.bad(format!("\"{}\" is hidden under something drawn on top of it", words(i)));
                    break;
                }
            }
        }
    }

    fn overlaps(&mut self, spots: &[Spot]) {
        let controls: Vec<&Spot> = spots.iter().filter(|s| taps(&s.item) && !s.seen.empty() && !s.sideways && !self.backdrop(s)).collect();
        let apart = |a: &Spot, b: &Spot| a.item.id != b.item.id && b.roll == a.roll && !b.line.contains(&a.item.id) && !a.line.contains(&b.item.id);
        for (n, a) in controls.iter().enumerate() {
            let (w, h) = (a.at.w(), a.at.h());
            let (short, long) = (w.min(h), w.max(h));
            let (mx, my) = ((a.at.x + a.at.r) / 2., (a.at.y + a.at.b) / 2.);
            let around = Rect { x: mx - ROOM / 2., y: my - ROOM / 2., r: mx + ROOM / 2., b: my + ROOM / 2. };
            let crowd = controls.iter().find(|b| apart(a, b) && !b.at.cut(around).empty());
            let fine = short >= SMALLEST || matches!(a.item.kind, Kind::Toggle { .. }) || short >= 24. && long >= 120. || short >= 20. && crowd.is_none();
            if !fine {
                let by = crowd.map(|b| format!(", crowded by \"{}\"", words(&b.item))).unwrap_or_default();
                self.bad(format!("\"{}\" is {w:.0}x{h:.0}, too small to tap{by}", words(&a.item)));
            }
            if short < SMALLEST {
                self.small.push(format!("{} {}: \"{}\" {w:.0}x{h:.0} {}", self.screen, self.size, words(&a.item), if crowd.is_some() { "crowded" } else { "room around" }));
            }
            for b in &controls[n + 1..] {
                if !apart(a, b) {
                    continue;
                }
                let both = a.seen.cut(b.seen);
                let (cx, cy) = ((a.seen.x + a.seen.r) / 2., (a.seen.y + a.seen.b) / 2.);
                if both.area() > a.seen.area() * 0.5 && b.seen.holds(cx, cy) {
                    self.bad(format!("\"{}\" is covered by \"{}\"", words(&a.item), words(&b.item)));
                }
            }
        }
    }

    fn spills(&mut self, spots: &[Spot]) {
        let ink = |s: &Spot| -> Option<Rect> {
            let Kind::Text { runs, inks, .. } = &s.item.kind else { return None };
            let mut out: Option<Rect> = None;
            for r in runs.iter().filter(|r| !r.text.trim().is_empty()) {
                let size = inks.get(usize::from(r.ink)).map_or(16., |k| k.size);
                let y = s.at.y + r.y;
                let one = Rect { x: s.at.x + r.x, y: y - size * 0.7, r: s.at.x + r.x + r.w, b: y + size * 0.2 };
                out = Some(out.map_or(one, |o| Rect { x: o.x.min(one.x), y: o.y.min(one.y), r: o.r.max(one.r), b: o.b.max(one.b) }));
            }
            out.map(|o| o.cut(s.seen)).filter(|o| !o.empty())
        };
        let texts: Vec<(&Spot, Rect)> = spots.iter().filter(|s| !s.sideways && !s.seen.empty()).filter_map(|s| Some((s, ink(s)?))).collect();
        for (n, (a, ra)) in texts.iter().enumerate() {
            let boxed = a.line.iter().rev().find_map(|p| spots.iter().find(|q| q.item.id == *p)).filter(|p| {
                let l = p.item.look.as_ref();
                taps(&p.item) || l.is_some_and(|l| !matches!(l.fill, Fill::None) || l.edge.is_some())
            });
            if let Some(p) = boxed
                && !self.backdrop(p)
                && (ra.y < p.at.y - 1. || ra.b > p.at.b + 1.)
            {
                self.bad(format!("text \"{}\" spills out of its box ({:.0} to {:.0}, box {:.0} to {:.0})", words(&a.item), ra.y, ra.b, p.at.y, p.at.b));
            }
            for (b, rb) in &texts[n + 1..] {
                if a.roll != b.roll || a.line.contains(&b.item.id) || b.line.contains(&a.item.id) {
                    continue;
                }
                let both = ra.cut(*rb);
                if both.w() > 2. && both.h() > 2. {
                    self.bad(format!("text \"{}\" runs into \"{}\"", words(&a.item), words(&b.item)));
                }
            }
        }
    }

    fn typing(&mut self, spots: &[Spot]) {
        let floor = self.h - self.keyboard;
        let inputs: Vec<&Spot> = spots.iter().filter(|s| matches!(s.item.kind, Kind::Input { .. }) && !s.seen.empty()).collect();
        let focused: Vec<&&Spot> = inputs.iter().filter(|s| matches!(s.item.kind, Kind::Input { focus: true, .. })).collect();
        let pick: Vec<&Spot> = if focused.is_empty() { inputs.iter().filter(|s| s.roll.is_none()).copied().collect() } else { focused.into_iter().copied().collect() };
        for s in pick {
            if s.at.b > floor + 0.6 {
                self.bad(format!("the field \"{}\" ends at {:.0}, under the keyboard at {floor:.0}", words(&s.item), s.at.b));
            }
        }
    }
}

fn names() -> Vec<String> {
    include_str!("names.txt").lines().map(str::to_string).collect()
}

fn wanted(name: &str) -> bool {
    std::env::var("VOUY_SIZES_ONLY").map_or(true, |only| only.split(',').any(|n| n == name))
}

fn open(name: &str, size: &Size, tag: &str) -> (App, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("vouy-sizes-{}-{tag}-{name}-{}", std::process::id(), size.name));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.display().to_string();
    let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
    if size.light {
        app.set_style(|s| s.mode = Mode::Light);
    }
    let text = if size.big { 1.3 } else { 0. };
    let room = Room { w: size.w, h: size.h, top: size.top, bottom: size.bottom, text, bold: size.big, ..Default::default() };
    app.event(Event::Start { room, dark: true, still: true, tablet: size.tablet, zone: 0, screen: Some(name.into()) });
    app.settle(Duration::from_millis(300));
    (app, dir)
}

fn look(app: &mut App, name: &str, size: &Size, keyboard: f32) -> (Vec<String>, Vec<String>, bool) {
    let tag = if keyboard > 0. { format!("{}+keys", size.name) } else { size.name.to_string() };
    let mut check = Check { screen: name, size: &tag, w: size.w, h: size.h, top: size.top, home: (size.bottom - 13.).max(0.), keyboard, wrong: Vec::new(), small: Vec::new() };
    let all = |app: &App| app.top_canvas().map(|c| spots(&c.list(), &|id| c.offset(id), size.w, size.h)).unwrap_or_default();
    let first = all(app);
    if first.is_empty() {
        return (vec![format!("{name} {}: nothing drawn", size.name)], Vec::new(), false);
    }
    let typing = first.iter().any(|s| matches!(s.item.kind, Kind::Input { .. }));
    check.run(&first);
    if keyboard == 0. {
        let rolls: Vec<(u64, f32)> = first
            .iter()
            .filter(|s| !s.seen.empty() && down(&s.item))
            .filter_map(|s| if let Kind::Scroll { ch, .. } = s.item.kind { Some((s.item.id, (ch - s.item.h).max(0.))) } else { None })
            .collect();
        let surface = app.at_top().unwrap_or_default();
        for (id, most) in rolls {
            let was = app.top_canvas().map_or(0., |c| c.offset(id));
            app.event(Event::Did { surface, item: id, what: Did::Roll { at: most, hand: true } });
            app.settle(Duration::from_millis(120));
            check.scroll(&all(app), id);
            app.event(Event::Did { surface, item: id, what: Did::Roll { at: was, hand: true } });
            app.settle(Duration::ZERO);
        }
    }
    (check.wrong, check.small, typing)
}

fn jobs() -> Vec<(String, Size)> {
    let plain = Size { name: "phone", w: 390., h: 844., top: 47., bottom: 34., tablet: false, light: false, big: false };
    names().into_iter().flat_map(|n| SIZES.iter().chain([&plain]).map(move |s| (n.clone(), *s))).filter(|(n, _)| wanted(n)).collect()
}

fn part(k: usize, of: usize) -> (Vec<String>, Vec<String>, usize) {
    let mut wrong = Vec::new();
    let mut small = Vec::new();
    let mut done = 0;
    for (name, size) in jobs().into_iter().skip(k).step_by(of) {
        done += 1;
        let (mut app, dir) = open(&name, &size, &k.to_string());
        let kb = app.keyboard;
        let (w, s, typing) = look(&mut app, &name, &size, kb);
        wrong.extend(w);
        small.extend(s);
        if size.name == "phone" && typing && kb == 0. {
            app.event(Event::Keyboard { h: KEYBOARD });
            app.settle(Duration::from_millis(200));
            let (w, _, _) = look(&mut app, &name, &size, KEYBOARD);
            wrong.extend(w);
        }
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
    (wrong, small, done)
}

#[test]
fn every_screen_fits_every_phone_and_tablet() {
    let names = names();
    assert_eq!(names.len(), 111);
    if let Ok(k) = std::env::var("VOUY_SIZES_PART") {
        let (k, of) = k.split_once('/').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).expect("a part like 1/4");
        let (wrong, small, done) = part(k, of);
        println!();
        println!("DONE {done}");
        for w in wrong {
            println!("WRONG {w}");
        }
        for s in small {
            println!("SMALL {s}");
        }
        return;
    }
    let me = std::env::current_exe().expect("the test binary");
    let of = 4;
    let kids: Vec<_> = (0..of)
        .map(|k| {
            Command::new(&me)
                .args(["--exact", "every_screen_fits_every_phone_and_tablet", "--nocapture", "--test-threads", "1"])
                .env("VOUY_SIZES_PART", format!("{k}/{of}"))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .expect("a part starts")
        })
        .collect();
    let kids: Vec<_> = kids.into_iter().map(|k| k.wait_with_output().expect("a part ends")).collect();
    let mut wrong = Vec::new();
    let mut small = Vec::new();
    let mut done = 0;
    for out in kids {
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "a part failed: {}", String::from_utf8_lossy(&out.stderr));
        wrong.extend(text.lines().filter_map(|l| l.strip_prefix("WRONG ")).map(str::to_string));
        small.extend(text.lines().filter_map(|l| l.strip_prefix("SMALL ")).map(str::to_string));
        done += text.lines().filter_map(|l| l.strip_prefix("DONE ")?.parse::<usize>().ok()).sum::<usize>();
        text.lines().filter(|l| l.starts_with("SAY ")).for_each(|l| println!("{l}"));
    }
    assert_eq!(done, jobs().len(), "every screen at every size was opened");
    wrong.sort();
    small.sort();
    if std::env::var("VOUY_SIZES_SMALL").is_ok() {
        println!("{}", small.join("\n"));
    }
    assert!(wrong.is_empty(), "{} problems:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn home_on_a_dark_wall_stays_readable_in_light_mode() {
    let light = Size { name: "light-wall", w: 393., h: 852., top: 59., bottom: 34., tablet: false, light: true, big: false };
    let (app, dir) = open("XPhoto", &light, "ink");
    let canvas = app.top_canvas().expect("home is drawn");
    let mut seen = 0;
    for item in canvas.list().iter() {
        let Kind::Text { runs, inks, .. } = &item.kind else { continue };
        for r in runs.iter().filter(|r| !r.text.trim().is_empty()) {
            let Some(ink) = inks.get(usize::from(r.ink)) else { continue };
            let (red, green, blue) = ink.color.parts();
            let light = red.min(green).min(blue);
            if ink.color.a() > 0.3 {
                seen += 1;
                assert!(light >= 150, "\"{}\" is drawn dark ({red},{green},{blue}) on a dark wall", r.text);
            }
        }
    }
    drop(app);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(seen >= 3, "home shows its words");
}
