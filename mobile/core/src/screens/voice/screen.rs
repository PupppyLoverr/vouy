use super::look;
use super::say::Say;
use super::call::{Call, Line, Phase, To};
use super::live::{self, end, on, same, start, target, with};
use crate::app::{App, Cx, DARK, How, Route, Screen, Theme};
use crate::kit;
use crate::ui::{
    Color, Mood, Move, Node, Role, center, col, div, eyes, hex, icon, one, picture, rich, row, shape, span, spinner, stack, text, tile,
};

const RED: Color = hex(0xe5433a);
const AMBER: Color = hex(0xffc766);

pub struct Voice {
    pub want: Option<String>,
}

impl Screen for Voice {
    fn open(&mut self, cx: &mut Cx) {
        let wanted = self.want.as_deref();
        let resume = live::live().as_mut().filter(|l| l.call.phase != Phase::Ended && same(&l.call.to, wanted)).map(|l| l.call.small = false).is_some();
        if !resume {
            start(cx, target(wanted));
        }
    }

    fn close(&mut self, cx: &mut Cx) {
        if let Some(l) = live::live().as_mut()
            && l.call.phase != Phase::Ended
        {
            l.call.small = true;
        }
        look::stop(cx);
        cx.dirty();
    }

    fn dark(&self, _: &App) -> bool {
        true
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        cx.again(1000);
        let t = DARK;
        let (call, name) = match live::live().as_ref() {
            Some(l) => (l.call.clone(), l.name.clone()),
            None => (Call::new(To::Vouy(None), cx.now()).0, "Vouy".into()),
        };
        let picking = matches!(cx.top_route(), Some(Route::VoicePick));
        let showing = look::shown() && !call.words && !picking;
        let mut kids = if picking { vec![] } else { vec![backdrop(&call, look::shown())] };
        if picking {
            kids.push(row().abs().left(0.).right(0.).top(cx.room.top + 160.).middle().child(face(cx, &call)));
        } else if showing {
            kids.push(look::card(cx, &t));
            kids.push(looking(cx, &t, &call));
        } else if call.words {
            let room = cx.room.h - 216.;
            kids.push(words(&t, &call, room));
            kids.push(kit::top_fade(cx));
        } else {
            kids.push(middle(cx, &t, &call));
        }
        kids.push(head(cx, &t, &call, &name));
        if !picking {
            kids.push(controls(cx, &t, &call));
        }
        div().bg(t.bg).color(t.text).kids(kids)
    }
}

fn clock(cx: &App, call: &Call) -> String {
    kit::clock(cx.now() - call.started)
}

fn crew(to: &To) -> bool {
    !matches!(to, To::Vouy(_))
}

fn speaker(call: &Call) -> Option<String> {
    match &call.to {
        To::Mate(id) => Some(id.strip_prefix("crew:").unwrap_or(id).to_string()),
        To::Everyone => call.who.as_ref().map(|w| w.to_lowercase()),
        To::Vouy(_) => None,
    }
}

fn waves(name: &str, h: f32, a: f32, b: Option<f32>, lift: f32, speed: f32) -> Node {
    let strip = |side: &str, drift: f32, o: f32| {
        tile(format!("asset:wave-{name}-{side}"), 390., h, drift).abs().left(0.).right(0.).bottom(-56. + lift).h(h).opacity(o)
    };
    let mut n = div().abs().left(0.).right(0.).bottom(0.).h(h - 56.).key("wave").child(strip("a", 390. / speed, a));
    if let Some(b) = b {
        n = n.child(strip("b", -390. / (speed * 1.5), b));
    }
    n
}

fn backdrop(call: &Call, shown: bool) -> Node {
    let t = DARK;
    let base = div().abs().left(0.).right(0.).top(0.).bottom(0.);
    if call.ask.is_some() && !call.muted {
        return base;
    }
    let wave = if call.muted {
        waves("still", 380., 0.5, None, 0., 31.)
    } else if call.phase == Phase::Listening && !call.words && !shown {
        waves("voice", 380., 0.9, Some(0.4), 0., 9.)
    } else {
        let name = speaker(call).filter(|s| kit::known_crew(s) && !shown).unwrap_or_else(|| "blue".into());
        waves(&name, 260., 0.8, Some(0.42), 4., 31.)
    };
    let fade = div().abs().left(0.).right(0.).bottom(0.).h(120.).gradient(0., &[(0., t.bg), (0.2, t.bg), (1., t.bg.alpha(0.))]);
    base.child(wave).child(fade)
}

fn face(cx: &mut App, call: &Call) -> Node {
    if let Some(who) = speaker(call) {
        let id = if kit::known_crew(&who) { who } else { "keeper".into() };
        return kit::big_head(cx, &id, 186.).motion(Move::Bob);
    }
    let white = hex(0xffffff);
    if call.muted {
        return eyes(Mood::Idle, 112.).color(DARK.muted).motion(Move::None);
    }
    match call.phase {
        Phase::Asking => eyes(Mood::Need, 88.).color(AMBER),
        Phase::Speaking => talking(112.).color(white),
        Phase::Working => eyes(Mood::Work, 112.).color(white).motion(Move::Look),
        _ => eyes(Mood::Work, 112.).color(white),
    }
}

pub fn talking(w: f32) -> Node {
    let id = shape::made("voice-talking", || {
        r#"<svg viewBox="0 0 80 32"><path fill="currentColor" d="M2 7Q1 3 7 5L33 11C36 24 4 23 2 7M78 7Q79 3 73 5L47 11C44 24 76 23 78 7M29 20.5Q40 25 51 20.5C52 36 28 36 29 20.5"/></svg>"#.into()
    });
    picture(id, w, (w * 0.4).round()).motion(Move::Talk).say("Vouy is talking").role(Role::Image)
}

fn tail(words: &str, most: usize) -> String {
    let (parts, _) = super::speech::sentences(words, 0, true);
    let mut kept: Vec<String> = Vec::new();
    let mut n = 0;
    for p in parts.into_iter().rev() {
        n += p.chars().count() + 1;
        if n > most && !kept.is_empty() {
            break;
        }
        kept.insert(0, p);
    }
    kept.join("\n")
}

fn big(words: impl Into<String>) -> Node {
    let words = words.into();
    if !words.contains('\n') {
        return text(words).font(21., 30.).weight(500).track(-0.294).balance().text_center();
    }
    col().items_center().kids(words.lines().map(|l| text(l.to_string()).font(21., 30.).weight(500).track(-0.294).balance().text_center()))
}

fn middle(cx: &mut App, t: &Theme, call: &Call) -> Node {
    let mates = crew(&call.to);
    let everyone = call.to == To::Everyone;
    let ask = call.ask.is_some() && !call.muted;
    let top = if everyone {
        180.
    } else if mates {
        228.
    } else if ask {
        281.
    } else {
        276.
    };
    let gap = if everyone {
        24.
    } else if mates {
        30.
    } else if ask {
        41.
    } else {
        36.
    };
    let short = (cx.room.h - 844.).min(0.);
    let tight = ask && cx.room.h < 760.;
    let lift = if tight { 0.35 * top } else { 0. };
    let mut c = col().items_center().text_center().when(!tight, |n| n.child(face(cx, call)));
    let mut words = col().mt(gap).items_center();
    if everyone && let Some(who) = &call.who {
        let id = who.to_lowercase();
        let tone = if id == "tester" { hex(0xb6cf45) } else { kit::crew_color(&id) };
        words = words.child(text(who.clone()).font(16., 22.).weight(500).track(0.).color(tone).mb(6.));
    }
    let sub: Option<Node> = if call.muted {
        words = words.child(big("You're muted"));
        let who = if mates { "The crew" } else { "Vouy" };
        Some(text(format!("{who} keeps working")))
    } else {
        match call.phase {
            Phase::Listening if call.waits() => {
                let sure = call.sure.clone();
                let rest = call.heard.strip_prefix(sure.as_str()).unwrap_or(&call.heard).trim_start().to_string();
                let lead = if sure.is_empty() || rest.is_empty() { sure } else { format!("{sure} ") };
                words = words.child(big_rich(vec![span(lead), span(rest).color(t.faint)]));
                None
            }
            Phase::Listening if call.said.is_empty() => {
                words = words.child(big("I'm listening"));
                Some(text("Say what you need"))
            }
            Phase::Asking => {
                words = words.child(big(tail(&call.said, 150)));
                call.ask.as_ref().map(|a| text(a.note.clone()))
            }
            Phase::Working => {
                words = words.child(big(tail(&call.said, 150)));
                call.doing.clone().map(|d| {
                    row().gap(9.).child(spinner(15., t.info, 15. / 18. * 2.)).child(text(d).mono().text_size(15.).track(0.).one_line().shrink(1.))
                })
            }
            _ => {
                words = words.child(big(tail(&call.said, 150)));
                None
            }
        }
    };
    if let Some(s) = sub {
        words = words.child(row().middle().mt(16.).font(16., 23.).color(t.muted).child(s));
    }
    c = c.child(words);
    let mut place = col().abs().left(36.).right(36.).top(top + cx.room.top - 47. + short * 0.5 - lift).items_center();
    if everyone {
        let who = speaker(call).unwrap_or_default();
        let others: Vec<&str> = ["scout", "maker", "critic", "tester", "writer", "keeper"].into_iter().filter(|m| *m != who).take(5).collect();
        let heads: Vec<Node> = others.into_iter().map(|m| kit::head(cx, m, 42., false).opacity(0.5)).collect();
        c = c.min_h(528. - top + short * 0.3 + lift);
        place = place.child(c).child(row().middle().gap(16.).mt(12.).kids(heads));
    } else {
        place = place.child(c);
    }
    div().abs().inset(0.).child(place)
}

fn small_face(call: &Call) -> Node {
    let white = hex(0xffffff);
    if call.muted {
        return eyes(Mood::Idle, 76.).color(DARK.muted).motion(Move::None);
    }
    match call.phase {
        Phase::Asking => eyes(Mood::Need, 60.).color(AMBER),
        Phase::Speaking => talking(76.).color(white),
        Phase::Working => eyes(Mood::Work, 76.).color(white).motion(Move::Look),
        _ => eyes(Mood::Work, 76.).color(white),
    }
}

fn looking(cx: &mut App, t: &Theme, call: &Call) -> Node {
    let words = if call.muted {
        big("You're muted")
    } else if call.phase == Phase::Listening && call.waits() {
        let sure = call.sure.clone();
        let rest = call.heard.strip_prefix(sure.as_str()).unwrap_or(&call.heard).trim_start().to_string();
        let lead = if sure.is_empty() || rest.is_empty() { sure } else { format!("{sure} ") };
        big_rich(vec![span(lead), span(rest).color(t.faint)])
    } else if call.said.is_empty() {
        big("I'm looking")
    } else {
        big(tail(&call.said, 90).replace('\n', " "))
    };
    let bar = cx.room.h - cx.room.bottom - 64.;
    let floor = look::below(cx) + 24.;
    let top = (cx.room.top + 397.).min(bar - 24. - 30. - 24. - 90.).max(floor);
    let room = (bar - 16. - top - 54.).max(30.);
    let place = col().abs().left(36.).right(36.).top(top).items_center().text_center().child(small_face(call)).child(col().mt(24.).max_h(room).clip().items_center().child(words));
    div().abs().inset(0.).key("looking").child(place)
}

fn big_rich(spans: Vec<crate::ui::Span>) -> Node {
    rich(spans).font(21., 30.).weight(500).track(-0.294).balance().text_center()
}

fn said(w: &str) -> Node {
    let line = |l: &str| text(l.to_string()).font(17., 26.).balance();
    if !w.contains('\n') {
        return line(w).can_pick();
    }
    col().can_pick().kids(w.lines().map(line))
}

fn rev(line: &Line) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    line.hash(&mut h);
    h.finish()
}

fn words(t: &Theme, call: &Call, room: f32) -> Node {
    let t = *t;
    let rows: Vec<_> = call
        .log
        .iter()
        .enumerate()
        .filter(|(_, l)| !matches!(l, Line::Said(w) if w.is_empty()))
        .map(|(i, l)| {
            let l = l.clone();
            let gap = if i == 0 { 0. } else { 18. };
            one(i, rev(&l), move || {
                let n = match &l {
                    Line::You(w) => kit::bubble(&t, w.clone()).pl(88.),
                    Line::Did(w) => kit::summary(&t, w.clone(), false),
                    Line::Said(w) => said(w),
                    Line::Failed(w) => row().gap(8.).items_start().child(icon("alert", 17.).color(t.bad).mt(3.)).child(text(w.clone()).font(16., 23.).color(t.muted).flex1().can_pick()),
                };
                div().pt(gap).child(n)
            })
        })
        .collect();
    let list = if rows.is_empty() { text("What you say and hear shows here.").font(17., 26.).color(t.muted) } else { stack(0., rows) };
    col()
        .abs()
        .left(20.)
        .right(20.)
        .top(0.)
        .bottom(216.)
        .clip()
        .key("words")
        .child(crate::ui::scroll().inset(0.).starts_at_end().child(col().min_h(room).child(div().flex1()).child(list)))
        .does(|cx| cx.present(typing(), How::Sheet))
}

fn head(cx: &App, t: &Theme, call: &Call, name: &str) -> Node {
    let label = if crew(&call.to) { "Back to the chat" } else { "Keep talking and use the app" };
    let down = kit::circ(t, "chevron-down", label).does(|cx| cx.back());
    let title = row()
        .gap(8.)
        .font(16., 21.)
        .weight(500)
        .child(text(name.to_string()).one_line().shrink(1.))
        .child(text(clock(cx, call)).weight(400).color(t.muted).tabular().nowrap());
    let pick = kit::circ(t, "sliders", "Voice and sound").go(Route::VoicePick);
    row().abs().left(16.).right(16.).top(cx.room.top).between().key("top").child(down).child(title).child(pick)
}

fn round(name: &str, label: &str, bg: Option<Color>, ink: Color) -> Node {
    center().size(52.).shrink0().round(26.).color(ink).say(label).role(Role::Button).maybe(bg, |n, c| n.bg(c)).child(icon(name, 24.))
}

fn buttons(call: &Call) -> Vec<Node> {
    let white = hex(0xffffff);
    let black = hex(0x000000);
    let mute = if call.muted {
        round("mic-off", "You're muted", Some(white), black)
    } else {
        round("mic", "Mute", None, white)
    };
    let mute = mute.does(|cx| {
        let on = live::live().as_ref().is_some_and(|l| !l.call.muted);
        with(cx, |c| c.mute(on));
    });
    let mut all = vec![mute];
    match &call.to {
        To::Vouy(_) => {
            let shown = look::shown();
            let (bg, ink, label) = if shown { (Some(white), black, "Stop showing the screen") } else { (None, white, "Look at my screen") };
            all.push(round("laptop", label, bg, ink).does(|cx| look::toggle(cx)));
            let (bg, ink, label) = if call.words { (Some(white), black, "Hide the words") } else { (None, white, "Show the words") };
            all.push(
                round("chat", label, bg, ink)
                    .does(|cx| {
                        if let Some(l) = live::live().as_mut() {
                            l.call.words = !l.call.words;
                        }
                        cx.dirty();
                    })
                    .hold(|_: &mut Voice, cx| cx.present(typing(), How::Sheet)),
            );
        }
        To::Mate(id) => {
            let to = Route::Chat(id.clone());
            all.push(round("chat", "Write instead", None, white).does(move |cx| {
                cx.back();
                cx.open(to.clone());
            }));
        }
        To::Everyone => {
            all.push(round("chat", "Write instead", None, white).does(|cx| {
                cx.back();
                cx.open(Route::Everyone);
            }));
        }
    }
    all.push(round("close", "End the call", Some(RED), white).does(|cx| {
        end(cx);
        cx.back();
    }));
    all
}

fn controls(cx: &mut App, t: &Theme, call: &Call) -> Node {
    let bottom = cx.room.bottom;
    if let Some(ask) = call.ask.as_ref().filter(|_| !call.muted) {
        let line = row()
            .gap(10.)
            .pad(8., 8., 16., 8.)
            .child(text(ask.detail.clone()).mono().text_size(15.).track(0.).one_line().flex1())
            .when(!ask.more.is_empty(), |n| n.child(text(ask.more.clone()).text_size(15.).color(t.muted).nowrap()));
        let pair = row()
            .gap(8.)
            .child(kit::bt(t, "Don't allow", kit::Look::Fill).does(|cx| with(cx, |c| c.choose(false))))
            .child(kit::bt(t, "Allow", kit::Look::Main).does(|cx| with(cx, |c| c.choose(true))));
        let bar = row().middle().gap(14.).pt(10.).kids(buttons(call));
        let panel = kit::thick(col().pad(10., 10., 6., 10.).child(line).child(pair).child(bar), t, 36.);
        return div().abs().left(12. + kit::read_side(cx)).right(12. + kit::read_side(cx)).bottom(bottom).key("ask").child(kit::crest(cx, "amber", 12.)).child(panel);
    }
    let bar = kit::tinted(row().gap(14.).p(6.), t, kit::pill_tint(t), 10., 32.).kids(buttons(call));
    row().abs().left(0.).right(0.).bottom(bottom).middle().key("bar").child(bar)
}

pub fn bar(app: &App) -> Option<Node> {
    let g = live::live();
    let l = g.as_ref().filter(|l| l.call.small && l.call.phase != Phase::Ended)?;
    let call = &l.call;
    let t = &app.t;
    let white = t.text;
    let mark = if call.muted {
        eyes(Mood::Idle, 32.).color(t.muted).motion(Move::None)
    } else if call.ask.is_some() {
        eyes(Mood::Need, 32.).color(kit::mood_color(t, Mood::Need))
    } else if call.phase == Phase::Speaking {
        talking(32.).color(white)
    } else {
        eyes(Mood::Work, 32.).color(white)
    };
    let back = row()
        .gap(12.)
        .flex1()
        .font(17., 24.)
        .weight(500)
        .say("Back to the call")
        .role(Role::Button)
        .child(mark)
        .child(text(call.label()).one_line().shrink(1.))
        .child(text(kit::clock(app.now() - call.started)).weight(400).color(t.muted).tabular().nowrap())
        .go(Route::Voice(None));
    let mic = center()
        .wh(48., 46.)
        .color(white)
        .say(if call.muted { "Unmute" } else { "Mute" })
        .role(Role::Button)
        .child(icon(if call.muted { "mic-off" } else { "mic" }, 23.))
        .does(|cx| {
            let on = live::live().as_ref().is_some_and(|l| !l.call.muted);
            with(cx, |c| c.mute(on));
        });
    let stop = center().size(40.).round(20.).bg(RED).color(hex(0xffffff)).say("End the call").role(Role::Button).child(icon("close", 21.)).does(|cx| end(cx));
    Some(kit::tinted(row().h(48.).pad(0., 4., 0., 16.), t, kit::pill_tint(t), 10., 24.).key("call").child(back).child(mic).child(stop))
}

pub fn ticking(app: &mut App) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static ON: AtomicBool = AtomicBool::new(false);
    let small = live::live().as_ref().is_some_and(|l| l.call.small && l.call.phase != Phase::Ended);
    if small && on() && !ON.swap(true, Ordering::AcqRel) {
        app.soon(1000, |app| {
            ON.store(false, Ordering::Release);
            app.dirty();
        });
    }
}

fn typing() -> Say {
    Say::new("Tell Vouy", "Type to Vouy", "Send", |cx, words| with(cx, |c| c.typed(&words)))
}
