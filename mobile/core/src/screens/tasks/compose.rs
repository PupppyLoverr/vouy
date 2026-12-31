use crate::app::{Cx, Draft, Route, Screen};
use crate::kit;
use crate::screens::write::{self, Ask};
use crate::ui::{Node, center, div, icon, input, row, text};

#[derive(Default)]
pub struct Writing {
    pub on: bool,
    pub fresh: bool,
}

impl Writing {
    pub fn settle(&mut self, cx: &mut Cx, key: &str) {
        let back = cx.uncovered();
        if std::mem::take(&mut cx.draft(key).added) || (self.on && back) {
            self.on = true;
            self.fresh = cx.keyboard <= 0.;
        } else if cx.keyboard > 0. {
            self.fresh = false;
        } else if self.on && !self.fresh && !cx.covered() && !cx.draft(key).ready() {
            self.on = false;
        }
    }
}

pub trait Writes: Screen {
    fn writing(&mut self) -> &mut Writing;
    fn send(&mut self, cx: &mut Cx, d: Draft);
    fn stop(&mut self, _cx: &mut Cx) {}
}

pub struct Bar<'a> {
    pub hint: &'a str,
    pub key: &'a str,
    pub running: bool,
    pub voice: Option<String>,
}

fn start<S: Writes>(s: &mut S, cx: &mut Cx) {
    let w = s.writing();
    w.on = true;
    w.fresh = true;
    cx.dirty();
}

fn take(cx: &mut Cx, key: &str) -> Option<Draft> {
    let d = cx.draft(key);
    if !d.ready() {
        return None;
    }
    let out = d.clone();
    d.text.clear();
    d.files.clear();
    Some(out)
}

pub fn put_back(cx: &mut Cx, key: &str, d: &Draft) {
    let now = cx.draft(key);
    if now.text.is_empty() {
        now.text = d.text.clone();
    }
    if now.files.is_empty() {
        now.files = d.files.clone();
    }
    now.plan |= d.plan;
}

pub fn pill<S: Writes>(cx: &mut Cx, w: &Writing, b: Bar) -> Node {
    let t = cx.t;
    let d = cx.draft(b.key).clone();
    let add = center().wh(44., 46.).say("Add").child(icon("plus", 25.)).go(Route::Attach(b.key.into()));
    let files = (!d.files.is_empty()).then(|| {
        let n = d.files.len();
        text(if n == 1 { "1 file added".to_string() } else { format!("{n} files added") }).font(14., 20.).color(t.muted).px(16.).pb(6.)
    });
    if w.on {
        let key = b.key.to_string();
        let field = input(d.text.clone(), b.hint)
            .multi(6)
            .focus_now(cx.keyboard > 0. || (w.fresh && !cx.covered()))
            .hint_color(t.soft)
            .flex1()
            .text_size(17.)
            .leading(24.)
            .py(11.)
            .typed(move |_: &mut S, cx, words| cx.draft(&key).text = words.to_string())
            .submit(send_pill::<S>(b.key))
            .focused({
                let key = b.key.to_string();
                move |s: &mut S, cx, on| {
                    if !on && !cx.covered() && !cx.draft(&key).ready() {
                        s.writing().on = false;
                        cx.dirty();
                    }
                }
            });
        let go = kit::round_button(&t, "arrow-up", "Send", true, !d.ready()).mr(4.).tap(send_pill::<S>(b.key));
        let bar = kit::tinted(row().min_h(48.).px(4.).items_end().pb(0.), &t, kit::pill_tint(&t), 10., 24.).child(add).child(field).child(go.mb(4.));
        return div().kids(files).child(bar);
    }
    let pad = if b.running { 40. } else { 0. };
    let shown = d.text.lines().next().filter(|l| !l.trim().is_empty()).map(str::to_string);
    let words = text(shown.clone().unwrap_or_else(|| b.hint.to_string()))
        .font(17., 24.)
        .color(if shown.is_some() { t.text } else { t.soft })
        .text_center()
        .one_line()
        .flex1()
        .pl(pad)
        .role(crate::ui::Role::Button)
        .tap(start::<S>);
    let mic = center().wh(44., 46.).say("Talk").color(t.text).child(icon("mic", 23.)).go(Route::Voice(b.voice));
    let stop = b.running.then(|| {
        center().size(40.).shrink0().bg(t.text).round(20.).color(t.bg).say("Stop").role(crate::ui::Role::Button).child(kit::stop_mark().bg(t.bg)).tap(|s: &mut S, cx| s.stop(cx))
    });
    let bar = kit::tinted(row().h(48.).px(4.), &t, kit::pill_tint(&t), 10., 24.).child(add).child(words).child(mic).kids(stop);
    div().kids(files).child(bar)
}

fn send_pill<S: Writes>(key: &str) -> impl Fn(&mut S, &mut Cx) + Send + Sync + 'static {
    let key = key.to_string();
    move |s: &mut S, cx: &mut Cx| {
        let Some(d) = take(cx, &key) else { return };
        s.writing().on = false;
        cx.blur();
        s.send(cx, d);
    }
}

pub fn composer<S: Writes>(cx: &mut Cx, w: &Writing, b: Bar, tab: kit::Tab, wall: bool) -> Node {
    if w.on {
        let ask = Ask::new(|s: &mut S, cx, d| {
            s.writing().on = false;
            cx.blur();
            s.send(cx, d);
        })
        .busy(b.running)
        .focus(w.fresh && !cx.covered())
        .stop(|s: &mut S, cx| s.stop(cx));
        return write::composer::<S>(cx, b.key, b.hint, ask);
    }
    let t = cx.t;
    let top = crate::screens::call_bar(cx).unwrap_or_else(|| pill::<S>(cx, w, b));
    let inside = div().child(top).child(kit::tab_row(&t, tab));
    let side = ((cx.room.w - 760.) / 2.).max(kit::edge(cx));
    let back = if wall { kit::foot_soft(206., crate::ui::rgba(10, 10, 12, 1.)) } else { kit::foot_fade(cx, 232.) };
    div()
        .abs()
        .left(0.)
        .right(0.)
        .bottom(0.)
        .h(260.)
        .key("foot")
        .child(back)
        .child(kit::wave(cx, "blue"))
        .child(div().abs().left(side).right(side).bottom(kit::low(cx)).child(inside))
}
