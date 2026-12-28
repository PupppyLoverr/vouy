//! Everything that floats above the window: popovers, menus, sheets and messages (4.9, 4.12). The window shows
//! [`Overlays`] once, on top; any code can open a layer with [`popover`], [`dialog`] or [`toast`].

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Anchor, AnyElement, AnyView, App, Bounds, Context, Div, Entity, FocusHandle, Focusable as _, Global, IntoElement, KeyBinding, Pixels, Point, Render,
    SharedString, Window, actions, anchored, deferred, div, point, prelude::*, px,
};

use super::{Button, Look, button, h, icon_button, peak_dot, spacer, v};
use crate::theme::{self, BW, R_POP, Sizes, Theme};

actions!(overlay, [CloseLayer]);

/// Where a layer goes. Layers next to something flip to the other side when they do not fit.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    At(Point<Pixels>),
    /// Under an element, lined up with its left edge.
    Below(Bounds<Pixels>),
    /// Under an element, lined up with its right edge.
    BelowEnd(Bounds<Pixels>),
    Above(Bounds<Pixels>),
    /// To the right of an element.
    Beside(Bounds<Pixels>),
    Centre,
    /// Centred from side to side, in the upper third of the window. A sheet that no control opened goes here.
    Upper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Closes on a click elsewhere, which still does what it does.
    Popover,
    /// Takes the next click for itself.
    Menu,
    /// A sheet: it keeps the keyboard until it is answered. The window behind stays as it is.
    Dialog,
}

struct Layer {
    id: u64,
    kind: Kind,
    name: Option<SharedString>,
    /// What Enter does in a sheet, in the words of its main answer.
    act: Option<SharedString>,
    place: Place,
    view: AnyView,
    focus: FocusHandle,
    back: Option<FocusHandle>,
}

/// What a message is about. Only `Bad` looks different: something failed, so it has the `peak` dot and stays until
/// it is closed. The others leave by themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Info,
    Good,
    Warn,
    Bad,
}

/// How long a message stays. One about something that failed stays until it is closed.
pub fn stays(tone: Tone) -> Option<Duration> {
    (tone != Tone::Bad).then_some(Duration::from_secs(5))
}

type Action = Rc<dyn Fn(&mut Window, &mut App)>;

struct Toast {
    id: u64,
    since: Instant,
    tone: Tone,
    text: SharedString,
    action: Option<(SharedString, Action)>,
}

#[derive(Default)]
pub struct Overlays {
    layers: Vec<Layer>,
    toasts: Vec<Toast>,
    /// How far messages stand above the bottom line, while the list of its field is open.
    lift: Pixels,
    next: u64,
    /// Where the pointer was when the newest layer opened.
    opened_at: Point<Pixels>,
    /// A page over the whole window, under every layer: the gallery of controls.
    page: Option<AnyView>,
}

struct Host(Entity<Overlays>);

impl Global for Host {}

pub(super) fn init(cx: &mut App) {
    let host = cx.new(|_| Overlays::default());
    cx.set_global(Host(host));
}

pub fn bind_close(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseLayer, Some("Overlay"))]);
}

/// Shows a page over the whole window, under every layer, or takes it away. Only the gallery of controls uses it.
pub(super) fn show_page(view: Option<AnyView>, cx: &mut App) {
    overlays(cx).update(cx, |o, cx| {
        o.page = view;
        cx.notify();
    });
}

pub(super) fn has_page(cx: &App) -> bool {
    overlays(cx).read(cx).page.is_some()
}

/// The one view that shows all layers. The window puts it on top of everything else.
pub fn overlays(cx: &App) -> Entity<Overlays> {
    cx.global::<Host>().0.clone()
}

/// Opens `view` above the window and gives `focus` the keyboard. Returns the number to close it with.
pub fn open_layer(kind: Kind, place: Place, view: impl Into<AnyView>, focus: FocusHandle, window: &mut Window, cx: &mut App) -> u64 {
    let (back, at) = (window.focused(cx), window.mouse_position());
    let id = overlays(cx).update(cx, |o, cx| {
        o.next += 1;
        o.opened_at = at;
        o.layers.push(Layer { id: o.next, kind, name: None, act: None, place, view: view.into(), focus: focus.clone(), back });
        cx.notify();
        o.next
    });
    window.focus(&focus, cx);
    id
}

/// Opens a popover made from a view that can take the keyboard. The line at the bottom says its name.
pub fn popover<V: Render + gpui::Focusable>(name: impl Into<SharedString>, place: Place, view: Entity<V>, window: &mut Window, cx: &mut App) -> u64 {
    let focus = view.focus_handle(cx);
    let id = open_layer(Kind::Popover, place, view, focus, window, cx);
    name_top(name, cx);
    id
}

/// Closes a layer and everything opened from it.
pub fn close_layer(id: u64, window: &mut Window, cx: &mut App) {
    let host = overlays(cx);
    let closed = host.update(cx, |o, cx| {
        let at = o.layers.iter().position(|l| l.id == id)?;
        cx.notify();
        Some(o.layers.split_off(at))
    });
    let Some(first) = closed.and_then(|mut l| (!l.is_empty()).then(|| l.remove(0))) else { return };
    if first.focus.contains_focused(window, cx) || window.focused(cx).is_none() {
        match first.back {
            Some(back) => window.focus(&back, cx),
            None => window.blur(cx),
        }
    }
}

/// Closes the layer opened last. False when there is none.
pub fn close_top(window: &mut Window, cx: &mut App) -> bool {
    let top = overlays(cx).read(cx).layers.last().map(|l| l.id);
    if let Some(id) = top {
        close_layer(id, window, cx);
    }
    top.is_some()
}

pub fn close_all(window: &mut Window, cx: &mut App) {
    while close_top(window, cx) {}
}

/// Names the layer opened last, for the sentence in the bottom line: "Tools" for a menu.
pub fn name_top(name: impl Into<SharedString>, cx: &mut App) {
    overlays(cx).update(cx, |o, _| {
        if let Some(l) = o.layers.last_mut() {
            l.name = Some(name.into());
        }
    });
}

/// Says what Enter does in the layer opened last, in the words of its main answer.
pub fn act_top(act: impl Into<SharedString>, cx: &mut App) {
    overlays(cx).update(cx, |o, _| {
        if let Some(l) = o.layers.last_mut() {
            l.act = Some(act.into());
        }
    });
}

/// The kind and the name of the layer opened last.
pub fn top_layer(cx: &App) -> Option<(Kind, Option<SharedString>)> {
    cx.try_global::<Host>()?.0.read(cx).layers.last().map(|l| (l.kind, l.name.clone()))
}

/// What Enter does in the sheet opened last: the words of its main answer.
pub fn top_act(cx: &App) -> Option<SharedString> {
    overlays(cx).read(cx).layers.last()?.act.clone()
}

/// The keyboard focus of the layer opened last.
pub fn top_focus(cx: &App) -> Option<FocusHandle> {
    overlays(cx).read(cx).layers.last().map(|l| l.focus.clone())
}

/// True while a layer is open and the pointer still rests where it was when that opened.
pub(super) fn just_opened(window: &Window, cx: &App) -> bool {
    let o = overlays(cx).read(cx);
    !o.layers.is_empty() && (window.mouse_position() - o.opened_at).magnitude() < 4.
}

/// True while a menu or dialog waits for an answer.
pub fn blocked(cx: &App) -> bool {
    overlays(cx).read(cx).layers.iter().any(|l| l.kind != Kind::Popover)
}

/// Says in one line what happened, above the field in the bottom line. One message shows at a time: this one
/// replaces the one that is there.
pub fn toast(tone: Tone, text: impl Into<SharedString>, cx: &mut App) {
    push_toast(tone, text.into(), None, cx);
}

/// A message with the one act that belongs to it, such as "Undo", "Show" or "Open".
pub fn toast_with(tone: Tone, text: impl Into<SharedString>, label: impl Into<SharedString>, action: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) {
    push_toast(tone, text.into(), Some((label.into(), Rc::new(action))), cx);
}

/// A message that is younger than this speaks of the act that is still going on.
const SAME_ACT: Duration = Duration::from_millis(300);

/// Whether the next act of the person makes a message stale. One about something that failed stays: only the person
/// closes it.
fn goes_stale(tone: Tone, age: Duration) -> bool {
    stays(tone).is_some() && age >= SAME_ACT
}

/// Moves the messages up by this, so that they do not lie on the list that opens there.
pub fn lift_messages(by: Pixels, cx: &mut App) {
    overlays(cx).update(cx, |o, cx| {
        if o.lift != by {
            o.lift = by;
            cx.notify();
        }
    });
}

/// Takes away the message that is there, because the person has done something else to the film since. The edits of
/// [`crate::state::AppState`] and [`crate::commands::run`] call it, so a region has to only where it changes the film
/// by another way.
pub fn stale_message(cx: &mut App) {
    if !cx.has_global::<Host>() {
        return;
    }
    overlays(cx).update(cx, |o, cx| {
        let before = o.toasts.len();
        o.toasts.retain(|t| !goes_stale(t.tone, t.since.elapsed()));
        if o.toasts.len() != before {
            cx.notify();
        }
    });
}

fn push_toast(tone: Tone, text: SharedString, action: Option<(SharedString, Action)>, cx: &mut App) {
    let host = overlays(cx);
    let id = host.update(cx, |o, cx| {
        o.next += 1;
        o.toasts = vec![Toast { id: o.next, since: Instant::now(), tone, text, action }];
        cx.notify();
        o.next
    });
    let Some(stay) = stays(tone) else { return };
    let host = host.downgrade();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(stay).await;
        host.update(cx, |o, cx| {
            o.toasts.retain(|t| t.id != id);
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// True while a message is there. One that can wait lets it be read first.
pub fn has_message(cx: &App) -> bool {
    !overlays(cx).read(cx).toasts.is_empty()
}

/// Takes a message away that is no longer true.
pub fn untoast(text: &str, cx: &mut App) {
    overlays(cx).update(cx, |o, cx| {
        let n = o.toasts.len();
        o.toasts.retain(|t| t.text.as_ref() != text);
        if o.toasts.len() != n {
            cx.notify();
        }
    });
}

/// The look of a message: the line, then its act and, for one that stays, a way to close it.
pub fn toast_box(text: impl Into<SharedString>, failed: bool, act: Option<AnyElement>, close: Option<AnyElement>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.body
        .on(h())
        .occlude()
        .max_w(s.w_field)
        .min_h(px(36.))
        .pl(px(12.))
        .pr(px(6.))
        .py(px(4.))
        .gap(px(10.))
        .rounded(R_POP)
        .bg(t.pop)
        .border(BW)
        .border_color(t.line2)
        .shadow(t.shadow_float.boxes())
        .text_color(t.text)
        .when(failed, |d| d.child(peak_dot(cx)))
        .child(div().flex_1().min_w_0().pr(px(6.)).child(text.into()))
        .children(act)
        .children(close)
}

/// Where the top edge of a sheet stands, as a share of the height of the window: its middle is in the upper third.
const UPPER: f32 = 0.14;

impl Overlays {
    fn dismiss(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|t| t.id != id);
        cx.notify();
    }

    fn layer(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let upper = |body: gpui::Div| div().absolute().inset_0().pt(gpui::relative(UPPER)).flex().items_start().justify_center().child(body).into_any_element();
        let l = &self.layers[index];
        let (id, kind) = (l.id, l.kind);
        let last = index + 1 == self.layers.len();
        let mut context = gpui::KeyContext::default();
        context.add("Overlay");
        if kind != Kind::Popover {
            context.add("Modal");
        }
        let body = div()
            .key_context(context)
            .track_focus(&l.focus)
            .occlude()
            .on_action(cx.listener(move |_, _: &CloseLayer, window, cx| window.defer(cx, move |window, cx| close_layer(id, window, cx))))
            .when(kind == Kind::Popover && last, |d| {
                d.on_mouse_down_out(cx.listener(move |_, _, window, cx| window.defer(cx, move |window, cx| close_layer(id, window, cx))))
            })
            .child(l.view.clone());
        let gap = px(4.);
        let margin = gpui::Edges::all(px(8.));
        let at = anchored().snap_to_window_with_margin(margin);
        let placed = match l.place {
            Place::At(p) => at.position(p).child(body).into_any_element(),
            Place::Below(b) => at.attach(b, Anchor::BottomLeft).anchor(Anchor::TopLeft).offset(point(px(0.), gap)).child(body).into_any_element(),
            Place::BelowEnd(b) => at.attach(b, Anchor::BottomRight).anchor(Anchor::TopRight).offset(point(px(0.), gap)).child(body).into_any_element(),
            Place::Above(b) => at.attach(b, Anchor::TopLeft).anchor(Anchor::BottomLeft).offset(point(px(0.), -gap)).child(body).into_any_element(),
            Place::Beside(b) => at.attach(b, Anchor::TopRight).anchor(Anchor::TopLeft).offset(point(gap, px(0.))).child(body).into_any_element(),
            // A sheet that no control opened stands in the upper third, whatever place it was given.
            Place::Centre if kind == Kind::Dialog => upper(body),
            Place::Centre => div().absolute().inset_0().flex().items_center().justify_center().child(body).into_any_element(),
            Place::Upper => upper(body),
        };
        // The window behind a sheet is not dimmed. A press there is taken, so that nothing behind acts on it.
        let sheet = kind == Kind::Dialog;
        let el = div()
            .absolute()
            .inset_0()
            .when(kind != Kind::Popover, |d| {
                d.occlude().child(div().id(super::nth("behind", id)).absolute().inset_0().on_any_mouse_down(cx.listener(move |_, _, window, cx| {
                    cx.stop_propagation();
                    if !sheet {
                        window.defer(cx, move |window, cx| close_layer(id, window, cx));
                    }
                })))
            })
            .child(placed);
        deferred(el).with_priority(10 + index).into_any_element()
    }
}

/// The row above the bottom line that a message may not lie on: play and its neighbours in a film taller than wide, and
/// "Export now" in Export.
fn kept_free(cx: &App) -> Pixels {
    let (s, a) = (Sizes::get(cx), crate::state::app(cx).read(cx));
    match a.frame.tool.as_deref() {
        _ if a.page != crate::state::Page::Editor => px(0.),
        Some("export") => s.h_btn + px(4.),
        _ if a.shape() < 1. => s.h_transport,
        _ => px(0.),
    }
}

impl Render for Overlays {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        let layers: Vec<_> = (0..self.layers.len()).map(|i| self.layer(i, cx)).collect();
        let toasts: Vec<_> = self
            .toasts
            .iter()
            .map(|toast| {
                let id = toast.id;
                let failed = toast.tone == Tone::Bad;
                let act = toast.action.clone().map(|(label, run)| {
                    button("act", label)
                        .on_click(cx.listener(move |o, _, window, cx| {
                            o.dismiss(id, cx);
                            let run = run.clone();
                            window.defer(cx, move |window, cx| run(window, cx));
                        }))
                        .into_any_element()
                });
                let close = failed.then(|| icon_button("close", "x").tip("Close").on_click(cx.listener(move |o, _, _, cx| o.dismiss(id, cx))).into_any_element());
                toast_box(toast.text.clone(), failed, act, close, cx).id(super::nth("toast", id))
            })
            .collect();
        // Above the field in the bottom line, in the middle of the window.
        let page = self.page.clone().map(|p| deferred(div().absolute().inset_0().occlude().child(p)).with_priority(5));
        div().absolute().inset_0().font_family(theme::SANS).children(page).children(layers).when(!toasts.is_empty(), |d| {
            let lift = self.lift.max(kept_free(cx));
            d.child(deferred(h().absolute().left_0().right_0().bottom(s.h_bar + px(8.) + lift).justify_center().children(toasts)).with_priority(200))
        })
    }
}

/// One answer of a [`dialog`].
pub struct Answer {
    label: SharedString,
    look: Look,
    run: Action,
}

pub fn answer(label: impl Into<SharedString>, look: Look, run: impl Fn(&mut Window, &mut App) + 'static) -> Answer {
    Answer { label: label.into(), look, run: Rc::new(run) }
}

/// A sheet: a surface for one decision.
pub struct Dialog {
    focus: FocusHandle,
    title: SharedString,
    note: SharedString,
    body: Option<AnyView>,
    answers: Vec<Answer>,
    width: Pixels,
}

actions!(dialog, [Accept]);

pub(super) fn bind_dialog_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("enter", Accept, Some("Dialog")), super::bind("secondary-enter", Accept, Some("Dialog"), cx)]);
}

/// Asks for one decision. The last answer is the main one: it is drawn `Primary` with the key Enter, and Enter does
/// it. Give "Cancel" before it. Esc closes the sheet without an answer. Never ask about something that can be
/// undone: do it and say so in a [`toast`].
pub fn dialog(title: impl Into<SharedString>, note: impl Into<SharedString>, answers: Vec<Answer>, window: &mut Window, cx: &mut App) {
    form(title, note, None, px(420.), answers, window, cx);
}

/// A sheet with a view of its own between the text and the answers. It stands in the upper third of the window.
pub fn form(
    title: impl Into<SharedString>,
    note: impl Into<SharedString>,
    body: Option<AnyView>,
    width: Pixels,
    answers: Vec<Answer>,
    window: &mut Window,
    cx: &mut App,
) {
    sheet(Place::Upper, title, note, body, width, answers, window, cx);
}

/// A sheet at a place: `Place::Below` of the control that opened it lets it hang under that control.
#[allow(clippy::too_many_arguments)]
pub fn sheet(
    place: Place,
    title: impl Into<SharedString>,
    note: impl Into<SharedString>,
    body: Option<AnyView>,
    width: Pixels,
    answers: Vec<Answer>,
    window: &mut Window,
    cx: &mut App,
) {
    let act = answers.last().map(|a| a.label.clone());
    let view = sheet_view(title, note, body, width, answers, cx);
    let (focus, title) = (view.read(cx).focus.clone(), view.read(cx).title.clone());
    open_layer(Kind::Dialog, place, view, focus, window, cx);
    name_top(title, cx);
    overlays(cx).update(cx, |o, _| {
        if let Some(l) = o.layers.last_mut() {
            l.act = act;
        }
    });
}

/// The view of a sheet without a layer around it, for the gallery.
pub(super) fn sheet_view(
    title: impl Into<SharedString>,
    note: impl Into<SharedString>,
    body: Option<AnyView>,
    width: Pixels,
    answers: Vec<Answer>,
    cx: &mut App,
) -> Entity<Dialog> {
    let (title, note) = (title.into(), note.into());
    cx.new(|cx| Dialog { focus: cx.focus_handle(), title, note, body, answers, width })
}

/// The look of each answer of a sheet. The last one is the main one: `Primary`, or `Danger` where it deletes for
/// good. Every other one is `Soft`.
pub fn answer_looks(given: &[Look]) -> Vec<Look> {
    let last = given.len().saturating_sub(1);
    given.iter().enumerate().map(|(i, l)| if i < last { Look::Soft } else if *l == Look::Danger { Look::Danger } else { Look::Primary }).collect()
}

impl Dialog {
    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.answers.get(index).map(|a| a.run.clone()) else { return };
        window.defer(cx, move |window, cx| {
            close_top(window, cx);
            run(window, cx);
        });
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let last = self.answers.len().saturating_sub(1);
        let looks = answer_looks(&self.answers.iter().map(|a| a.look).collect::<Vec<_>>());
        let answers: Vec<Button> = self
            .answers
            .iter()
            .zip(looks)
            .enumerate()
            .map(|(i, (a, look))| {
                let b = button(super::nth("answer", i as u64), a.label.clone()).look(look).on_click(cx.listener(move |d, _, window, cx| d.pick(i, window, cx)));
                if i == last { b.key("Enter") } else { b }
            })
            .collect();
        // The sheet itself takes the focus of its layer: Enter is a key of "Dialog", which has to be on the way to it.
        v().key_context("Dialog")
            .track_focus(&self.focus)
            .on_action(cx.listener(move |d, _: &Accept, window, cx| d.pick(last, window, cx)))
            .w(self.width)
            .max_w(s.w_pop.max(self.width))
            .p(px(20.))
            .gap(px(8.))
            .rounded(R_POP)
            .bg(t.pop)
            .border(BW)
            .border_color(t.line2)
            .shadow(t.shadow_pop.boxes())
            .text_color(t.text)
            .child(s.title.on(div()).child(self.title.clone()))
            .when(!self.note.is_empty(), |d| d.child(s.body.on(div()).text_color(t.dim).child(self.note.clone())))
            .children(self.body.clone().map(|b| div().pt(px(8.)).child(b)))
            .when(!self.answers.is_empty(), |d| d.child(h().pt(px(12.)).gap(px(8.)).child(spacer()).children(answers)))
    }
}

/// The box around the content of a popover: `pop`, radius `r-pop`, `shadow-pop`. It has no title bar.
pub fn panel_box(cx: &App) -> gpui::Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.body.on(v()).p(px(4.)).rounded(R_POP).bg(t.pop).shadow(t.shadow_pop.boxes()).font_family(theme::SANS).text_color(t.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_answer_of_a_sheet_is_the_main_one() {
        use Look::*;
        assert_eq!(answer_looks(&[Ghost, Primary]), [Soft, Primary], "Cancel is Soft, before the main one");
        assert_eq!(answer_looks(&[Ghost, Soft]), [Soft, Primary], "the old call draws the new look");
        assert_eq!(answer_looks(&[Soft, Danger]), [Soft, Danger], "delete for good keeps its red edge");
        assert_eq!(answer_looks(&[Danger, Ghost, Primary]), [Soft, Soft, Primary], "only one answer is marked");
        assert_eq!(answer_looks(&[Soft]), [Primary]);
        assert!(answer_looks(&[]).is_empty());
    }

    #[test]
    fn only_a_message_about_a_failure_stays() {
        assert_eq!(stays(Tone::Bad), None);
        for tone in [Tone::Info, Tone::Good, Tone::Warn] {
            assert_eq!(stays(tone), Some(Duration::from_secs(5)));
        }
    }

    #[test]
    fn a_message_goes_with_the_next_act_but_not_with_its_own() {
        let old = Duration::from_secs(1);
        assert!(goes_stale(Tone::Info, old) && goes_stale(Tone::Good, old) && goes_stale(Tone::Warn, old));
        assert!(!goes_stale(Tone::Good, Duration::from_millis(20)), "the message of the act that is going on");
        assert!(!goes_stale(Tone::Bad, Duration::from_secs(600)), "what failed stays until it is closed");
    }
}
