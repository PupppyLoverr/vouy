use crate::app::{Cx, Route, Screen, Theme};
use crate::kit;
use crate::ui::{Node, Role, center, div, icon, input, row, text};

#[derive(Default)]
pub struct Writing {
    pub on: bool,
    pub text: String,
}

pub trait Writes: Screen {
    fn writing(&mut self) -> &mut Writing;
    fn send(&mut self, cx: &mut Cx, text: String);
    fn stop(&mut self, _cx: &mut Cx) {}
}

pub struct Bar<'a> {
    pub hint: &'a str,
    pub key: &'a str,
    pub running: bool,
    pub voice: Option<String>,
}

fn start<S: Writes>(s: &mut S, cx: &mut Cx) {
    s.writing().on = true;
    cx.dirty();
}

fn send<S: Writes>(s: &mut S, cx: &mut Cx) {
    let words = std::mem::take(&mut s.writing().text);
    if words.trim().is_empty() {
        return;
    }
    s.writing().on = false;
    cx.blur();
    s.send(cx, words.trim().to_string());
}

pub fn pill<S: Writes>(t: &Theme, w: &Writing, b: Bar) -> Node {
    let add = center().wh(44., 46.).say("Add").child(icon("plus", 25.)).go(Route::Attach(b.key.into()));
    if w.on {
        let field = input(w.text.clone(), b.hint)
            .multi(6)
            .focus_now(true)
            .hint_color(t.soft)
            .flex1()
            .text_size(17.)
            .leading(24.)
            .py(11.)
            .typed(|s: &mut S, _, words| s.writing().text = words.to_string())
            .submit(send::<S>)
            .focused(|s: &mut S, cx, on| {
                if !on && s.writing().text.trim().is_empty() {
                    s.writing().on = false;
                    cx.dirty();
                }
            });
        let ready = !w.text.trim().is_empty();
        let go = kit::round_button(t, "arrow-up", "Send", true, !ready).mr(4.).tap(send::<S>);
        return kit::tinted(row().min_h(48.).px(4.).items_end().pb(0.), t, kit::pill_tint(t), 10., 24.).child(add).child(field).child(go.mb(4.));
    }
    let pad = if b.running { 40. } else { 0. };
    let words = text(b.hint).font(17., 24.).color(t.soft).text_center().one_line().flex1().pl(pad).role(Role::Button).tap(start::<S>);
    let mic = center().wh(44., 46.).say("Dictate").color(t.text).child(icon("mic", 23.)).go(Route::Voice(b.voice));
    let stop = b.running.then(|| {
        center().size(40.).shrink0().bg(t.text).round(20.).color(t.bg).say("Stop").role(Role::Button).child(kit::stop_mark().bg(t.bg)).tap(|s: &mut S, cx| s.stop(cx))
    });
    kit::tinted(row().h(48.).px(4.), t, kit::pill_tint(t), 10., 24.).child(add).child(words).child(mic).kids(stop)
}

pub fn composer<S: Writes>(cx: &Cx, w: &Writing, b: Bar, tab: kit::Tab, wall: bool) -> Node {
    let t = &cx.t;
    let inside = div().child(pill::<S>(t, w, b)).when(!w.on, |n| n.child(kit::tab_row(t, tab)));
    if !wall {
        return kit::foot(cx, "blue", inside);
    }
    div()
        .abs()
        .left(0.)
        .right(0.)
        .bottom(0.)
        .h(260.)
        .key("foot")
        .child(kit::foot_soft(206., rgb(10, 10, 12)))
        .child(kit::wave(cx, "blue"))
        .child(div().abs().left(kit::EDGE).right(kit::EDGE).bottom(kit::low(cx)).child(inside))
}

fn rgb(r: u8, g: u8, b: u8) -> crate::ui::Color {
    crate::ui::rgba(r, g, b, 1.)
}
