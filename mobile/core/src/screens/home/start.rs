use crate::app::{Cmd, Cx, Event, Here, How, Need, Route, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, On, Role, act, camera, center, col, div, hex, input, row, space, span, rich, spinner, text, tile, white};

use super::words;

fn big_wave(cx: &Cx, zoom: f32) -> Node {
    let (a, b) = if cx.t.dark { (0.8, 0.42) } else { (0.5, 0.28) };
    let w = cx.room.w;
    let strip = |side: &str, drift: f32, o: f32| {
        tile(format!("asset:wave-{}-{side}", cx.t.wave), 390. * zoom, 260. * zoom, drift * zoom)
            .abs()
            .left(-(zoom - 1.) * w / 2.)
            .w(w * zoom)
            .bottom(-56. * zoom)
            .h(260. * zoom)
            .opacity(o)
    };
    div().inset(0.).clip().child(strip("a", 390. / 31., a)).child(strip("b", -390. / 47., b))
}

fn side(cx: &Cx) -> f32 {
    ((cx.room.w - 480.) / 2.).max(20.)
}

fn wide(n: Node) -> Node {
    row().child(n)
}

fn demo(cx: &mut Cx) {
    cx.core.start_demo();
    cx.go_to_server(crate::demo::ID);
    cx.parts.set::<Here>(|h| h.welcomed = true);
    cx.app.open(Route::Home);
}

pub struct Welcome;

impl Screen for Welcome {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let lift = ((cx.room.h - 568.) / 276. * 85.).clamp(16., 85.);
        let words = div()
            .px(4.)
            .child(kit::mark(64.).color(t.text))
            .child(
                col()
                    .mt(37.)
                    .font(32., 38.)
                    .weight(600)
                    .track(-0.8)
                    .role(Role::Header)
                    .child(text("Use Vouy from"))
                    .child(text("your phone")),
            )
            .child(
                text("Connect to the computer where Vouy runs. Start tasks, check on them and approve commands while you're away.")
                    .font(17., 26.)
                    .color(t.muted)
                    .mt(14.),
            );
        let around = center().h(44.).child(text("Look around first").text_size(16.).color(t.soft).py(5.).px(14.).bg(t.bg).round(14.)).role(Role::Button).does(demo);
        let buttons = col()
            .gap(10.)
            .child(wide(kit::bt(&t, "Scan the code", Look::Main).go(Route::Scan)))
            .child(wide(kit::bt(&t, "Paste a link", Look::Fill).bg(if t.dark { hex(0x242426) } else { t.fill2 }).does(|cx| cx.present(Paste::default(), How::Sheet))))
            .child(around);
        let body = col().min_h(cx.room.h).px(side(cx)).pt(cx.room.top + lift).pb(cx.room.bottom).child(words).child(space().min_h(24.)).child(buttons);
        div().bg(t.bg).child(big_wave(cx, 1.75)).child(crate::ui::scroll().inset(0.).key("welcome").child(body))
    }

    fn swipes(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct Scan {
    light: bool,
    denied: bool,
    wrong: Option<String>,
    last: String,
}

impl Scan {
    fn got(&mut self, cx: &mut Cx, link: &str) {
        let link = link.trim();
        if link == self.last {
            return;
        }
        self.last = link.into();
        match cx.core.read_link(link.into()) {
            Ok(_) => {
                self.wrong = None;
                cx.tap(crate::app::Tap::Good);
                cx.swap(Route::Confirm(link.into()));
            }
            Err(why) => self.wrong = Some(why.to_string()),
        }
    }
}

fn corner(left: bool, top: bool) -> Node {
    let w = white(1.);
    let (t, r, b, l) = (if top { 4. } else { 0. }, if left { 0. } else { 4. }, if top { 0. } else { 4. }, if left { 4. } else { 0. });
    let (tl, tr, br, bl) = match (left, top) {
        (true, true) => (26., 0., 0., 0.),
        (false, true) => (0., 26., 0., 0.),
        (false, false) => (0., 0., 26., 0.),
        (true, false) => (0., 0., 0., 26.),
    };
    let n = div().abs().size(46.).edge(t, r, b, l, w).corners(tl, tr, br, bl);
    let n = if left { n.left(0.) } else { n.right(0.) };
    if top { n.top(0.) } else { n.bottom(0.) }
}

impl Screen for Scan {
    fn open(&mut self, cx: &mut Cx) {
        cx.cmd(Cmd::Ask { need: Need::Camera });
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        match event {
            Event::Allowed { need: Need::Camera, yes } => self.denied = !yes,
            Event::Front if self.denied => cx.cmd(Cmd::Ask { need: Need::Camera }),
            _ => {}
        }
    }

    fn dark(&self, _cx: &crate::app::App) -> bool {
        true
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = crate::app::DARK;
        let mid = cx.room.h / 2.;
        let feed = camera(true, true, self.light).inset(0.).key("camera").act(
            On::Scan,
            act(|s: &mut Scan, cx, said| {
                let text = said.text.clone();
                s.got(cx, &text);
            }),
        );
        let shade = div().abs().left(0.).right(0.).top(0.).h(260.).gradient(180., &[(0., crate::ui::black(0.45)), (1., crate::ui::black(0.))]);
        let frame = div()
            .abs()
            .left((cx.room.w - 266.) / 2.)
            .top(mid - 120.)
            .size(266.)
            .kids([corner(true, true), corner(false, true), corner(true, false), corner(false, false)]);
        let sub = match (&self.wrong, self.denied) {
            (_, true) => text("Vouy can't use the camera. Allow it in the Settings app, or paste the link.").color(hex(0xcfcfd2)),
            (Some(why), _) => text(why.clone()).color(t.bad),
            _ => col().color(hex(0xcfcfd2)).child(text("On your computer, open Vouy,")).child(text("then Settings, then Your servers.")),
        };
        let head = col()
            .abs()
            .left(32.)
            .right(32.)
            .top(cx.room.top + 81.)
            .items_center()
            .text_center()
            .child(kit::title("Scan the code").text_center())
            .child(sub.font(17., 25.).mt(10.).text_center());
        let light = kit::circ(&t, "bolt", if self.light { "Light off" } else { "Light on" })
            .when(self.light, |n| n.bg(white(0.9)).color(hex(0x0d0d0d)))
            .tap(|s: &mut Scan, _cx| s.light = !s.light);
        let top = row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).child(kit::close(&t)).child(space()).child(light);
        let paste = kit::glass(center().h(52.).px(18.).text_size(17.).weight(500).color(t.text).role(Role::Button), &t, 14.)
            .child(text("Paste a link instead"))
            .does(|cx| {
                cx.back();
                cx.present(Paste::default(), How::Sheet);
            });
        let allow = kit::bt(&t, "Open Settings", kit::Look::Main).grow(0.).does(|cx| cx.cmd(Cmd::Settings));
        let bottom = col().abs().left(20.).right(20.).bottom(cx.room.bottom).gap(10.).when(self.denied, |n| n.child(allow)).child(paste);
        div().bg(hex(0x0b0b0c)).color(t.text).child(feed).child(shade).when(!self.denied, |n| n.child(frame)).child(head).child(top).child(bottom)
    }
}

#[derive(Default)]
pub struct Paste {
    link: String,
    wrong: Option<String>,
}

impl Paste {
    fn go(&mut self, cx: &mut Cx) {
        let link = self.link.trim().to_string();
        if link.is_empty() {
            self.wrong = Some("Paste the link from your server first.".into());
            return;
        }
        match cx.core.read_link(link.clone()) {
            Ok(_) => {
                cx.back();
                cx.app.open(Route::Confirm(link));
                cx.under::<Confirm>(|s, _| s.pasted = true);
            }
            Err(why) => self.wrong = Some(why.to_string()),
        }
    }
}

impl Screen for Paste {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.link.clone(), "vouy://...")
            .h(52.)
            .px(16.)
            .bg(t.fill2)
            .round(14.)
            .text_size(17.)
            .key("link")
            .focus_now(true)
            .typed(|s: &mut Paste, _cx, text| {
                s.link = text.into();
                s.wrong = None;
            })
            .submit(|s: &mut Paste, cx| s.go(cx));
        let note = match &self.wrong {
            Some(why) => text(why.clone()).color(t.bad),
            None => text("Your server shows it next to the code, in Settings, Your servers.").color(t.muted),
        };
        let cancel = kit::bt(&t, "Cancel", Look::Fill).basis(140.).grow(0.).does(|cx| cx.back());
        let go = kit::bt(&t, "Connect", Look::Main).tap(|s: &mut Paste, cx| s.go(cx));
        kit::sheet(
            cx,
            "Paste a link",
            None,
            [
                div().px(18.).child(field),
                note.font(15., 21.).px(18.).pt(10.),
                row().gap(8.).px(18.).pt(18.).child(cancel).child(go),
            ],
        )
    }
}

#[derive(Clone)]
pub struct Found {
    pub id: String,
    pub name: String,
    pub place: String,
    pub provider: Option<String>,
    pub pinned: bool,
}

enum Step {
    Wait,
    Ready(Found),
    Failed(String),
}

pub struct Confirm {
    what: String,
    step: Step,
    pinned: bool,
    asked: bool,
    pasted: bool,
}

impl Confirm {
    pub fn new(what: &str) -> Self {
        Self { what: what.into(), step: Step::Wait, pinned: true, asked: true, pasted: false }
    }

    pub fn outside(what: &str) -> Self {
        Self { asked: false, pasted: true, ..Self::new(what) }
    }

    pub fn shown(found: Found) -> Self {
        Self { what: found.id.clone(), pinned: found.pinned, step: Step::Ready(found), asked: true, pasted: false }
    }

    fn start(&mut self, cx: &mut Cx) {
        self.asked = true;
        if let Some(s) = cx.servers().into_iter().find(|s| s.id == self.what) {
            let pinned = !s.place.ends_with(":443");
            self.step = Step::Ready(Found { id: s.id, name: s.name, place: s.place, provider: s.provider, pinned });
            return;
        }
        let link = self.what.clone();
        match cx.core.read_link(link.clone()) {
            Ok(v) => self.pinned = v.pinned,
            Err(why) => {
                self.step = Step::Failed(why.to_string());
                return;
            }
        }
        self.step = Step::Wait;
        let (core, device) = (cx.core.clone(), cx.device.clone());
        cx.wait(async move { core.connect(link, device).await }, |s: &mut Confirm, cx, got| match got {
            Ok(v) if v.agreed => {
                finish(cx, &v.id);
            }
            Ok(v) => s.step = Step::Ready(Found { id: v.id, name: v.name, place: v.place, provider: v.provider, pinned: s.pinned }),
            Err(why) => s.step = Step::Failed(why.to_string()),
        });
    }

    fn agree(&mut self, cx: &mut Cx) {
        if let Step::Ready(f) = &self.step {
            let id = f.id.clone();
            let older: Vec<String> = cx.servers().into_iter().filter(|s| s.id != id && s.place == f.place).map(|s| s.id).collect();
            let names = words::providers(f.provider.as_deref());
            cx.core.agree(id.clone());
            super::tell(cx, &id, names);
            for gone in older {
                cx.app.remove_server(&gone);
            }
            finish(cx, &id);
        }
    }

    fn cancel(&mut self, cx: &mut Cx) {
        let mut gone = None;
        if let Step::Ready(Found { id, .. }) = &self.step
            && cx.servers().iter().any(|s| s.id == *id && !s.agreed)
        {
            crate::screens::settings::leave(cx, id);
            gone = Some(id.clone());
        }
        if cx.servers().iter().all(|s| Some(&s.id) == gone.as_ref()) {
            cx.app.open(Route::Welcome);
        } else {
            cx.back();
        }
    }
}

fn finish(cx: &mut Cx, id: &str) {
    cx.go_to_server(id);
    cx.parts.set::<Here>(|h| h.welcomed = true);
    cx.app.open(Route::Home);
}

fn fact(t: &crate::app::Theme, label: &str, value: &str, last: bool) -> Node {
    row()
        .items_baseline()
        .gap(16.)
        .py(14.)
        .font(17., 24.)
        .when(!last, |n| n.pb(15.).edge(0., 0., 1., 0., t.line))
        .child(text(label).w(104.).shrink0().color(t.muted))
        .child(text(value).flex1())
}

impl Screen for Confirm {
    fn open(&mut self, cx: &mut Cx) {
        if matches!(self.step, Step::Wait) && self.asked {
            self.start(cx);
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let back = kit::circ(&t, "back", "Back").tap(|s: &mut Confirm, cx| s.cancel(cx));
        let top = row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).child(back).child(space());
        let body = col().px(side(cx) + 4.).pt(cx.room.top + 69.).pb(cx.room.bottom + 140.);
        let (body, main) = match &self.step {
            Step::Wait if !self.asked => {
                let link = cx.core.read_link(self.what.clone()).ok();
                let place = link.as_ref().map(|v| v.place.clone()).unwrap_or_default();
                let cert = if link.is_some_and(|v| v.pinned) { "Must match the link" } else { "Checked by a trusted authority" };
                let body = body
                    .child(kit::title(format!("Connect to {place}?")))
                    .child(div().h(14.))
                    .child(fact(&t, "Address", &place, false))
                    .child(fact(&t, "Certificate", cert, true))
                    .child(text("Another app opened this link. Vouy contacts the server only after you continue.").font(16., 24.).color(t.muted).mt(18.));
                (body, Some(kit::bt(&t, "Continue", Look::Main).tap(|s: &mut Confirm, cx| s.start(cx))))
            }
            Step::Wait => {
                let place = cx.core.read_link(self.what.clone()).map(|v| v.place).unwrap_or_default();
                let body = body
                    .child(kit::title(format!("Connecting to {place}")))
                    .child(row().gap(10.).mt(18.).color(t.muted).font(16., 24.).child(spinner(16., t.muted, 2.)).child(text("This takes a few seconds.")));
                (body, None)
            }
            Step::Failed(why) => {
                let body = body
                    .child(kit::title("Vouy couldn't connect"))
                    .child(text(why.clone()).font(16., 24.).color(t.muted).mt(14.))
                    .child(text("Check that the server is on, and that this phone can reach it.").font(16., 24.).color(t.muted).mt(12.));
                (body, Some(kit::bt(&t, "Try again", Look::Main).tap(|s: &mut Confirm, cx| s.start(cx))))
            }
            Step::Ready(f) => {
                let names = words::providers(f.provider.as_deref());
                let outside: Vec<String> = names.iter().filter(|n| *n != "This server").cloned().collect();
                let all = words::and_list(&names);
                let who = (!names.is_empty()).then_some(all.as_str());
                let cert = match (f.pinned, self.pasted) {
                    (true, false) => "Matches the scanned code",
                    (true, true) => "Matches the link",
                    (false, _) => "Checked by a trusted authority",
                };
                let sent = match outside.as_slice() {
                    [] if who.is_some() => rich([span("What you type and the files you attach stay on this server.").color(t.soft)]),
                    [_, ..] => rich([
                        span(format!("What you type and the files you attach are sent to {} through this server.", words::and_list(&outside))).color(t.soft),
                        span(" You can pick another provider in the server settings."),
                    ]),
                    [] => rich([
                        span("What you type and the files you attach are sent to the AI provider set on this server.").color(t.soft),
                        span(" You can change it in the server settings."),
                    ]),
                };
                let body = body
                    .child(kit::title(format!("Connect to {}?", f.name)))
                    .child(div().h(14.))
                    .child(fact(&t, "Address", &f.place, false))
                    .child(fact(&t, "Certificate", cert, false))
                    .child(fact(&t, "AI provider", who.unwrap_or("Set on the server"), true))
                    .child(sent.font(16., 24.).color(t.muted).mt(18.))
                    .child(text("The key for this server stays on this phone and is deleted when you remove the server.").font(16., 24.).color(t.muted).mt(12.));
                (body, Some(kit::bt(&t, "Agree and connect", Look::Main).tap(|s: &mut Confirm, cx| s.agree(cx))))
            }
        };
        let cancel = kit::bt(&t, "Cancel", Look::Fill).tap(|s: &mut Confirm, cx| s.cancel(cx));
        let buttons = col().abs().left(0.).right(0.).bottom(0.).px(side(cx)).pt(12.).pb(cx.room.bottom).bg(t.bg).gap(10.).kids(main.map(wide)).child(wide(cancel));
        div().bg(t.bg).child(crate::ui::scroll().inset(0.).key("body").child(body)).child(top).child(buttons)
    }
}
