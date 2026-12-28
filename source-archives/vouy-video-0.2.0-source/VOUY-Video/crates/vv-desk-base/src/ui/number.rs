//! A value in a row of settings (4.3). At rest it is plain text; a drag changes it, a click or Enter turns it into
//! a field.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, CursorStyle, ElementId, Entity, IntoElement, KeyBinding, Pixels, RenderOnce, SharedString, Subscription, Window, actions, div, prelude::*, px,
};
use vv_core::Rate;

use super::{InputEvent, Phase, Place, Shown, TextInput, Track, Why, bind, h, item, key_focus, open_menu, outline, pointer_area, switched_off, tip, tip_delay};
use crate::theme::{R_BTN, Sizes, Theme};

/// A digit or a sign on a value that has the focus: it opens for typing with this in it.
#[derive(Clone, PartialEq, Debug, gpui::Action)]
#[action(namespace = number, no_json)]
struct Begin(SharedString);

/// Whether a letter begins a value: what a number or a sum of 4.3 starts with.
fn begins_value(typed: &str) -> bool {
    matches!(typed.as_bytes(), [b'0'..=b'9' | b'+' | b'-' | b'*' | b'.' | b','])
}

/// Digits are commands in the timeline. While a value has the focus they are typed into it.
pub(super) fn take_digits(cx: &mut App) {
    struct Taken;
    impl gpui::Global for Taken {}
    if cx.has_global::<Taken>() {
        return;
    }
    cx.set_global(Taken);
    cx.intercept_keystrokes(|e, window, cx| {
        let m = &e.keystroke.modifiers;
        let Some(typed) = e.keystroke.key_char.as_ref().filter(|c| begins_value(c) && !m.control && !m.alt && !m.platform) else { return };
        // The last context is the element that has the focus: inside an open value that is its text field.
        if window.context_stack().last().is_some_and(|c| c.contains("Number")) {
            window.dispatch_action(Box::new(Begin(typed.clone().into())), cx);
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Says that a value was brought to its end, for the message: "The most is 100 %." `None` when it was inside.
fn past(typed: f64, min: f64, max: f64, name: impl Fn(f64) -> String) -> Option<String> {
    if typed > max {
        Some(format!("The most is {}.", name(max)))
    } else if typed < min {
        Some(format!("The least is {}.", name(min)))
    } else {
        None
    }
}

actions!(number, [StepUp, StepDown, StepUpCoarse, StepDownCoarse, StepUpFine, StepDownFine, TypeValue, ResetValue]);

pub(super) fn bind_keys(cx: &mut App) {
    // The last one is a value that is open for typing: there Up and Down change it too, and do not move the caret.
    for (context, up, down) in [("Number", "up", "down"), ("Slider", "up", "down"), ("Slider", "right", "left"), ("Number > TextInput", "up", "down")] {
        let on = Some(context);
        cx.bind_keys([
            KeyBinding::new(up, StepUp, on),
            KeyBinding::new(down, StepDown, on),
            bind(&format!("shift-{up}"), StepUpCoarse, on, cx),
            bind(&format!("shift-{down}"), StepDownCoarse, on, cx),
            bind(&format!("ctrl-{up}"), StepUpFine, on, cx),
            bind(&format!("ctrl-{down}"), StepDownFine, on, cx),
            bind(&format!("alt-{up}"), StepUpFine, on, cx),
            bind(&format!("alt-{down}"), StepDownFine, on, cx),
        ]);
    }
    cx.bind_keys([
        KeyBinding::new("enter", TypeValue, Some("Number")),
        KeyBinding::new("backspace", ResetValue, Some("Number")),
        KeyBinding::new("backspace", ResetValue, Some("Slider")),
    ]);
}

type OnEnter = Rc<dyn Fn(&mut Window, &mut App)>;
type OnChange = Rc<dyn Fn(f64, Phase, &mut Window, &mut App)>;

/// How far one step goes with the keys held. Shift means larger steps everywhere: ten times as far. Ctrl is a tenth,
/// and so is Alt, which version 0.1.0 used.
pub fn stride(m: &gpui::Modifiers) -> f64 {
    match (m.shift, m.control || m.alt) {
        (true, false) => 10.,
        (false, true) => 0.1,
        _ => 1.,
    }
}

/// Works out what was typed: a plain number, a sum such as `12 + 4 / 2`, or a change such as `+10`, `*2` or `/3`.
/// A change starts from `now`. A lone `-5` is minus five here; the field reads it with [`typed_number`].
pub fn parse_number(text: &str, now: f64) -> Option<f64> {
    let clean: String = text.trim().trim_start_matches('=').chars().filter(|c| !c.is_whitespace()).map(|c| if c == ',' { '.' } else { c }).collect();
    let clean = clean.trim_end_matches(|c: char| c.is_alphabetic() || c == '%' || c == '\u{b0}');
    let relative = !text.trim_start().starts_with('=') && clean.starts_with(['+', '*', '/']);
    let source = if relative { format!("{now}{clean}") } else { clean.to_string() };
    let mut p = Sum { s: source.as_bytes(), i: 0 };
    let v = p.sum()?;
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}

/// What a number field makes of its text when Enter or Tab keeps it. `shown` is the text the field opened with.
///
/// "+10", "-5", "*2" and "/2" change the present value. Text that was not touched changes nothing. Where the field
/// opened on a negative value, a text that starts with a minus is that value edited, so it is taken as it stands;
/// "+-5" lowers such a value by five, and "=-5" always means minus five.
pub fn typed_number(text: &str, now: f64, shown: &str) -> Option<f64> {
    let (text, shown) = (text.trim(), shown.trim());
    if text == shown {
        return None;
    }
    if text.starts_with('-') && !shown.starts_with('-') { parse_number(&format!("+0{text}"), now) } else { parse_number(text, now) }
}

/// What a timecode field makes of its text. "12" and "1.5" are seconds and "1:00" is a minute, as on the ruler. Three
/// parts are minutes, seconds and frames ("12:42:09"), and in a film of an hour or more, whose ruler has hours, they are
/// hours, minutes and seconds. Four parts are the whole timecode. "+18" and "-6" are frames from `now`, "+1.5s" and
/// "+1:00" that much later. `long` is the length of the film in frames.
pub fn typed_timecode(text: &str, now: i64, rate: Rate, long: i64) -> Option<i64> {
    let text = text.trim();
    let (sign, rest) = match text.chars().next()? {
        '+' => (Some(1), text[1..].trim()),
        '-' => (Some(-1), text[1..].trim()),
        _ => (None, text),
    };
    if rest.is_empty() || rest.starts_with(['+', '-']) {
        return None;
    }
    let seconds = |t: &str| Some(rate.frames(t.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())?));
    let amount = match (rest.strip_suffix('s'), rest.matches([':', ';']).count()) {
        (Some(t), _) => seconds(t)?,
        (None, 0) if sign.is_some() => rate.parse_timecode(rest)?,
        (None, 0) => seconds(rest)?,
        (None, 2) if rest.contains(';') || rate.seconds(long) < 3600. => rate.parse_timecode(rest)?,
        (None, 1 | 2) => rate.parse_timecode(&format!("{rest}:00"))?,
        (None, _) => rate.parse_timecode(rest)?,
    };
    Some(sign.map_or(amount, |s| now + s * amount))
}

/// True for a unit that has a space before it: every one but the sign of degrees and the sign of times.
pub fn spaced(unit: &str) -> bool {
    let u = unit.trim();
    !(u.is_empty() || u.starts_with('\u{b0}') || u == "x" || u == "\u{d7}")
}

/// A unit as it follows a number: a space stands before it, but none before the sign of degrees.
pub fn with_unit(number: &str, unit: &str) -> String {
    let u = unit.trim();
    if spaced(u) { format!("{number} {u}") } else { format!("{number}{u}") }
}

/// "frame" beside a one: the only unit in the window that is a word.
fn singular(unit: SharedString, number: &str) -> SharedString {
    if unit.as_ref() == "frames" && number.trim_start_matches(['-', '\u{2212}', '+']) == "1" { "frame".into() } else { unit }
}

/// The value at rest: the number in mono `text`, right aligned, then its unit as the weakest text. `weak` is
/// `faint`, or `dim` where the field lies on `hover`. "Mixed" stands in `dim` and has no unit.
fn rest_value(number: String, unit: &str, mixed: bool, weak: gpui::Hsla, cx: &App) -> gpui::Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    let unit = if mixed { "" } else { unit.trim() };
    h().flex_1()
        .min_w_0()
        .justify_end()
        .items_baseline()
        .gap(px(if spaced(unit) { 3. } else { 0. }))
        .child(div().min_w_0().truncate().when(mixed, |d| d.text_color(t.dim)).child(if mixed { "Mixed".to_string() } else { number }))
        .when(!unit.is_empty(), |d| d.child(s.label.number().on(div()).flex_none().text_color(weak).child(unit.to_string())))
}

fn plus(signed: bool, value: f64) -> String {
    if signed && value > 0. { "+".into() } else { String::new() }
}

/// The range, the rounding and the default of a value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    pub min: f64,
    pub max: f64,
    pub decimals: usize,
    pub default: Option<f64>,
}

impl Limits {
    /// The nearest value the field allows.
    pub fn nearest(&self, v: f64) -> f64 {
        let p = 10f64.powi(self.decimals as i32);
        ((v * p).round() / p).clamp(self.min, self.max)
    }

    /// What Enter keeps: the value, and whether what was typed lay outside the range and was brought to its nearest
    /// end. `None` when the text is no number or was not touched.
    pub fn entered(&self, text: &str, now: f64, shown: &str) -> Option<(f64, bool)> {
        let typed = typed_number(text, now, shown)?;
        Some((self.nearest(typed), typed < self.min || typed > self.max))
    }

    /// What a double click on the label, "Set back" and Backspace set: the default, if the value has one.
    pub fn set_back(&self) -> Option<f64> {
        self.default.map(|d| self.nearest(d))
    }

    /// The value after `steps` of `step`: Up and Down are one step, with Shift ten, with Ctrl a tenth. A step is never
    /// smaller than what the field can show, so a key always does something.
    pub fn stepped(&self, now: f64, steps: f64, step: f64) -> f64 {
        let (by, least) = (steps * step, 10f64.powi(-(self.decimals as i32)));
        self.nearest(now + if by.abs() < least { least.copysign(by) } else { by })
    }
}

/// What the field reads at rest: the number with its unit, or "Mixed" where several selected things differ.
pub fn rest_text(value: f64, decimals: usize, unit: &str, mixed: bool) -> String {
    if mixed { "Mixed".into() } else { with_unit(&show_number(value, decimals), unit) }
}

struct Sum<'a> {
    s: &'a [u8],
    i: usize,
}

impl Sum<'_> {
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(&op @ (b'+' | b'-')) = self.s.get(self.i) {
            self.i += 1;
            let r = self.product()?;
            v = if op == b'+' { v + r } else { v - r };
        }
        Some(v)
    }

    fn product(&mut self) -> Option<f64> {
        let mut v = self.unit()?;
        while let Some(&op @ (b'*' | b'/')) = self.s.get(self.i) {
            self.i += 1;
            let r = self.unit()?;
            v = if op == b'*' { v * r } else { v / r };
        }
        Some(v)
    }

    fn unit(&mut self) -> Option<f64> {
        match self.s.get(self.i)? {
            b'-' => {
                self.i += 1;
                self.unit().map(|v| -v)
            }
            b'(' => {
                self.i += 1;
                let v = self.sum()?;
                (self.s.get(self.i) == Some(&b')')).then(|| self.i += 1)?;
                Some(v)
            }
            _ => {
                let from = self.i;
                while self.s.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == b'.') {
                    self.i += 1;
                }
                std::str::from_utf8(&self.s[from..self.i]).ok()?.parse().ok()
            }
        }
    }
}

/// A number with at most `decimals` places and no trailing zeros.
pub fn show_number(v: f64, decimals: usize) -> String {
    let mut s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    if s == "-0" { "0".into() } else { s }
}

/// A value that is open for typing.
struct Typing {
    input: Entity<TextInput>,
    _sub: Subscription,
    at: Rc<RefCell<At>>,
}

/// Where an open value stands: Up and Down move it on, and what is typed next starts from there.
struct At {
    /// The value the field opened with, which Esc gives back.
    first: f64,
    now: f64,
    /// The text that stands for `now`. While it is untouched there is nothing typed.
    shown: SharedString,
    /// Up or Down changed the value, so the change is on its way until the field closes.
    stepped: bool,
}

/// What a field makes of its text when it closes: the value to keep and whether it lay outside the range, or
/// nothing when nothing was changed. `typed` is what was read from the text.
fn on_leaving(at: &At, typed: Option<(f64, bool)>) -> Option<(f64, bool)> {
    typed.or(at.stepped.then_some((at.now, false)))
}

#[derive(Default)]
struct State {
    typing: Option<Typing>,
    /// The value when the drag began, and where it is now before rounding.
    drag: Option<(f64, f64)>,
    /// It was opened for typing by itself, see [`NumberField::open`].
    opened: bool,
}

#[derive(IntoElement)]
pub struct NumberField {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    unit: SharedString,
    prefix: Option<SharedString>,
    default: Option<f64>,
    width: Option<Pixels>,
    mixed: bool,
    signed: bool,
    disabled: bool,
    why: Why,
    timecode: Option<Rate>,
    shown: Shown,
    on_change: Option<OnChange>,
    on_enter: Option<OnEnter>,
    open: bool,
}

/// A value of a setting. `id` must be the same in every frame.
pub fn number(id: impl Into<ElementId>, value: f64) -> NumberField {
    NumberField {
        id: id.into(),
        value,
        min: f64::NEG_INFINITY,
        max: f64::INFINITY,
        step: 1.,
        decimals: 1,
        unit: "".into(),
        prefix: None,
        default: None,
        width: None,
        mixed: false,
        signed: false,
        disabled: false,
        why: None,
        timecode: None,
        shown: Shown::Rest,
        on_change: None,
        on_enter: None,
        open: false,
    }
}

impl NumberField {
    pub fn range(mut self, min: f64, max: f64) -> Self {
        (self.min, self.max) = (min, max);
        self
    }

    /// How far one pixel of dragging or one arrow key goes.
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    /// Picks a step and a number of decimals that suit a range.
    pub fn fit(mut self) -> Self {
        let span = self.max - self.min;
        (self.step, self.decimals) = match span {
            s if s <= 2. => (0.01, 2),
            s if s <= 20. => (0.05, 2),
            s if s <= 400. => (0.5, 1),
            _ => (1., 1),
        };
        self
    }

    pub fn decimals(mut self, decimals: usize) -> Self {
        self.decimals = decimals;
        self
    }

    /// Shown after the number: "%", "px", "dB". The space before it is added here.
    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    /// Shown before the number: "X", "Y".
    pub fn prefix(mut self, text: impl Into<SharedString>) -> Self {
        self.prefix = Some(text.into());
        self
    }

    /// The value that "Set back" and Backspace go back to. Give the same to the row: [`super::PropertyRow::on_reset`].
    pub fn default(mut self, value: f64) -> Self {
        self.default = Some(value);
        self
    }

    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// Shows a plus before a value above zero, for a value that is a step from another.
    pub fn signed(mut self) -> Self {
        self.signed = true;
        self
    }

    /// Reads "Mixed": several selected things do not share the value. What is typed sets it for all.
    pub fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// Off without a word. Give the reason with [`NumberField::off`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Off for this reason, which the tip says, or on when there is none.
    pub fn off(mut self, why: Why) -> Self {
        self.disabled = why.is_some();
        self.why = why;
        self
    }

    /// The value is a frame and is written as a timecode. "+18" is taken as frames, "1.5s" as seconds.
    pub fn timecode(mut self, rate: Rate) -> Self {
        self.timecode = Some(rate);
        (self.step, self.decimals) = (1., 0);
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }

    pub fn on_change(mut self, f: impl Fn(f64, Phase, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// What Enter does after it has kept what was typed: the main answer of a sheet.
    pub fn on_enter(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_enter = Some(Rc::new(f));
        self
    }

    /// Open for typing when it first appears: the first value of a sheet.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

/// How long a field shows a value that was brought into its range before it closes.
const SHOW_NEAREST: Duration = Duration::from_millis(700);

impl RenderOnce for NumberField {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| State::default());
        let (focus, by_key) = key_focus(&self.id, window, cx);
        let NumberField { id, value, min, max, step, decimals, unit, prefix, default, width, mixed, signed, disabled, why, timecode, shown, on_change, on_enter, open: opens } = self;
        let change: OnChange = on_change.unwrap_or_else(|| Rc::new(|_, _, _, _| {}));
        let limits = Limits { min, max, decimals, default };
        let unit = singular(unit, &show_number(value, decimals));
        let typing = state.read(cx).typing.as_ref().map(|t| (t.input.clone(), t.at.clone()));
        let live = state.read(cx).drag.is_some();
        // The text a field opens with, and what it makes of the text it is left with.
        let opens_with: SharedString = match (mixed, timecode) {
            (true, _) => "".into(),
            (false, Some(rate)) => rate.timecode(value as i64).into(),
            (false, None) => show_number(value, decimals.max(3)).into(),
        };
        let long = timecode.map_or(0, |_| crate::state::app(cx).read(cx).sequence().duration());
        let read: Rc<dyn Fn(&str, &At) -> Option<(f64, bool)>> = Rc::new(move |text: &str, at: &At| match timecode {
            Some(_) if text.trim() == at.shown.trim() => None,
            Some(rate) => typed_timecode(text, at.now as i64, rate, long).map(|f| (limits.nearest(f as f64), (f as f64) < min || (f as f64) > max)),
            None => limits.entered(text, at.now, &at.shown),
        });
        let write: Rc<dyn Fn(f64) -> String> = Rc::new(move |v| match timecode {
            Some(rate) => rate.timecode(v as i64),
            None => show_number(v, decimals),
        });

        // Says in a message at which end of its range a value was held.
        let tell: Rc<dyn Fn(f64, &mut App)> = {
            let unit = unit.clone();
            Rc::new(move |kept, cx| {
                let end = if kept >= max { f64::INFINITY } else { f64::NEG_INFINITY };
                let name = |v: f64| timecode.map_or_else(|| rest_text(v, decimals, &unit, false), |rate| rate.timecode(v as i64));
                if let Some(text) = past(end, min, max, name) {
                    super::toast(super::Tone::Info, text, cx);
                }
            })
        };
        let type_in: Rc<dyn Fn(&mut Window, &mut App)> = {
            let (state, change, focus, read, write, opens_with, tell) = (state.clone(), change.clone(), focus.clone(), read.clone(), write.clone(), opens_with.clone(), tell.clone());
            Rc::new(move |window, cx| {
                let input = cx.new(|cx| TextInput::new(if mixed { "Mixed" } else { "" }, cx).mono().with_text(opens_with.clone()));
                let at = Rc::new(RefCell::new(At { first: value, now: value, shown: opens_with.clone(), stepped: false }));
                let close = {
                    let (state, focus) = (state.clone(), focus.clone());
                    move |input: &Entity<TextInput>, window: &mut Window, cx: &mut App| {
                        let had = gpui::Focusable::focus_handle(input.read(cx), cx).is_focused(window);
                        let open = state.update(cx, |s, cx| {
                            cx.notify();
                            s.typing.take_if(|t| t.input == *input).is_some()
                        });
                        if open && had {
                            window.focus(&focus, cx);
                        }
                    }
                };
                let sub = {
                    let (change, read, write, close, at, tell) = (change.clone(), read.clone(), write.clone(), close.clone(), at.clone(), tell.clone());
                    let on_enter = on_enter.clone();
                    window.subscribe(&input, cx, move |input, event: &InputEvent, window, cx| {
                        let entered = match event {
                            InputEvent::Submit(text) => on_leaving(&at.borrow(), read(text, &at.borrow())),
                            InputEvent::Cancel => {
                                close(&input, window, cx);
                                let (first, stepped) = (at.borrow().first, at.borrow().stepped);
                                if stepped {
                                    change(first, Phase::Cancel, window, cx);
                                }
                                return;
                            }
                            InputEvent::Changed => return,
                        };
                        let next = |window: &mut Window, cx: &mut App| {
                            if let Some(f) = on_enter.clone() {
                                window.defer(cx, move |window, cx| f(window, cx));
                            }
                        };
                        let Some((v, outside)) = entered else {
                            close(&input, window, cx);
                            return next(window, cx);
                        };
                        if !outside {
                            close(&input, window, cx);
                            change(v, Phase::Done, window, cx);
                            return next(window, cx);
                        }
                        // Brought to the nearest allowed value: the field shows it for a moment, then closes.
                        input.update(cx, |i, cx| i.set_text(write(v), cx));
                        change(v, Phase::Done, window, cx);
                        tell(v, cx);
                        let (close, input) = (close.clone(), input.downgrade());
                        window
                            .spawn(cx, async move |cx| {
                                cx.background_executor().timer(SHOW_NEAREST).await;
                                let Some(input) = input.upgrade() else { return };
                                cx.update(|window, cx| close(&input, window, cx)).ok();
                            })
                            .detach();
                    })
                };
                // Tab, or a click elsewhere, keeps what was typed.
                window
                    .on_focus_out(&gpui::Focusable::focus_handle(input.read(cx), cx), cx, {
                        let (state, change, read, input, at, tell) = (state.clone(), change.clone(), read.clone(), input.downgrade(), at.clone(), tell.clone());
                        move |_, window, cx| {
                            let Some(input) = input.upgrade() else { return };
                            let open = state.update(cx, |s, cx| {
                                cx.notify();
                                s.typing.take_if(|t| t.input == input).is_some()
                            });
                            let kept = on_leaving(&at.borrow(), read(input.read(cx).text(), &at.borrow()));
                            if open && let Some((v, outside)) = kept {
                                change(v, Phase::Done, window, cx);
                                if outside {
                                    tell(v, cx);
                                }
                            }
                        }
                    })
                    .detach();
                input.update(cx, |i, cx| i.focus_over(window, cx));
                state.update(cx, |s, cx| {
                    s.typing = Some(Typing { input, _sub: sub, at });
                    cx.notify();
                });
            })
        };

        if opens && !state.read(cx).opened {
            state.update(cx, |s, _| s.opened = true);
            let begin = type_in.clone();
            window.defer(cx, move |window, cx| begin(window, cx));
        }
        let near = matches!(shown, Shown::Hover);
        let high = if s.small { px(22.) } else { px(24.) };
        let base = s
            .body
            .number()
            .on(h())
            .id(id)
            .children(super::ids::watch())
            .relative()
            .key_context("Number")
            .h(high)
            .min_w_0()
            .px(px(6.))
            .gap(px(6.))
            .rounded(R_BTN)
            .text_color(t.text)
            .map(|d| match width {
                Some(w) => d.w(w).flex_none(),
                None => d.flex_1(),
            })
            .children(prefix.map(|p| s.label.on(div()).flex_none().text_color(t.faint).child(p)));
        macro_rules! steps {
            ($d:expr, $step:ident) => {{
                let d = $d;
                let d = steps!(d, $step, StepUp, 1.);
                let d = steps!(d, $step, StepDown, -1.);
                let d = steps!(d, $step, StepUpCoarse, 10.);
                let d = steps!(d, $step, StepDownCoarse, -10.);
                let d = steps!(d, $step, StepUpFine, 0.1);
                steps!(d, $step, StepDownFine, -0.1)
            }};
            ($d:expr, $step:ident, $action:ty, $by:expr) => {{
                let step = $step.clone();
                $d.on_action(move |_: &$action, window, cx| step($by, window, cx))
            }};
        }
        if let Some((input, at)) = typing {
            let (change, read, write, field) = (change.clone(), read.clone(), write.clone(), input.clone());
            // What stands in the field is taken first, then the step. The film follows at once; Enter or Tab keeps it.
            let step_open = move |by: f64, window: &mut Window, cx: &mut App| {
                let from = read(field.read(cx).text(), &at.borrow()).map_or(at.borrow().now, |v| v.0);
                let to = limits.stepped(from, by, step);
                let text = SharedString::from(write(to));
                let mut now = at.borrow_mut();
                (now.now, now.shown, now.stepped) = (to, text.clone(), true);
                drop(now);
                field.update(cx, |i, cx| {
                    i.set_text(text, cx);
                    i.focus_over(window, cx);
                });
                change(to, Phase::Live, window, cx);
            };
            // In a row that is as wide as its value the field grows with what is typed.
            // It never gets narrower than it was, or the second press of a double click would land beside it.
            let closed = rest_text(value, decimals, &unit, mixed).chars().count() + usize::from(signed);
            let wide = 14. + input.read(cx).text().chars().count().max(5).max(closed) as f32 * f32::from(s.body.size) * 0.6;
            let open = steps!(base, step_open).when(width.is_none(), |d| d.min_w(px(wide.ceil())));
            // Esc gives the old value back and does nothing else.
            let open = open.on_action(|_: &super::text_input::Leave, _, _| {});
            // A press beside the digits stays in the field. Otherwise the next digit would be a shortcut.
            let keep = input.clone();
            let open = open.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                if !gpui::Focusable::focus_handle(keep.read(cx), cx).is_focused(window) || !window.default_prevented() {
                    keep.update(cx, |i, cx| i.focus_over(window, cx));
                }
                window.prevent_default();
                cx.stop_propagation();
            });
            return open.bg(t.raise).child(div().flex_1().min_w_0().child(input)).child(outline(R_BTN, window, cx));
        }
        if disabled {
            let number = timecode.map_or_else(|| plus(signed, value) + &show_number(value, decimals), |rate| rate.timecode(value as i64));
            return switched_off(base, why, cx).child(rest_value(number, if timecode.is_some() { "" } else { &unit }, mixed, t.faint, cx));
        }

        let nudge = {
            let change = change.clone();
            move |by: f64, window: &mut Window, cx: &mut App| change(limits.stepped(value, by, step), Phase::Done, window, cx)
        };
        let base = steps!(base, nudge);
        let (open, begin, click) = (type_in.clone(), type_in.clone(), type_in);
        let begun = state.clone();
        let (reset, back) = (change.clone(), change.clone());
        let hold = focus.clone();
        let number = timecode.map_or_else(|| plus(signed, value) + &show_number(value, decimals), |rate| rate.timecode(value as i64));
        let pressed = live || shown == Shown::Pressed;
        // Weak text never lies on `hover`.
        let rest = rest_value(number, if timecode.is_some() { "" } else { &unit }, mixed, if pressed { t.dim } else { t.faint }, cx);
        base.track_focus(&focus)
            .role(gpui::Role::SpinButton)
            .aria_numeric_value(value)
            .aria_label(rest_text(value, decimals, &unit, mixed))
            .when(pressed, |d| d.bg(t.hover))
            .when(near, |d| d.bg(t.raise))
            .when(!live, |d| d.hover(|s| s.bg(t.raise)))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)))
            .on_action(move |_: &TypeValue, window, cx| open(window, cx))
            .on_action(move |b: &Begin, window, cx| {
                begin(window, cx);
                if let Some(input) = begun.read(cx).typing.as_ref().map(|t| t.input.clone()) {
                    input.update(cx, |i, cx| i.set_text(b.0.clone(), cx));
                }
            })
            .on_action(move |_: &ResetValue, window, cx| {
                if let Some(d) = limits.set_back() {
                    reset(d, Phase::Done, window, cx);
                }
            })
            .when_some(limits.set_back(), |d, to| {
                d.on_mouse_down(gpui::MouseButton::Right, move |e, window, cx| {
                    cx.stop_propagation();
                    let back = back.clone();
                    open_menu(Place::At(e.position), vec![item("Set back", move |window, cx| back(to, Phase::Done, window, cx)).into()], window, cx);
                })
            })
            .child(rest)
            .child(pointer_area("drag", CursorStyle::ResizeLeftRight, move |track, window, cx| match track {
                Track::Down(_) => {
                    // A press takes the keyboard, or the next keys would still go into the text field used before.
                    window.focus(&hold, cx);
                    state.update(cx, |s, cx| {
                        s.drag = Some((value, value));
                        cx.notify();
                    })
                }
                Track::Move(p) => {
                    let Some((from, at)) = state.read(cx).drag else { return };
                    let next = at + f64::from(f32::from(p.step.x)) * step * stride(&p.modifiers);
                    // The raw value may run a little past the end, so that turning back takes effect soon.
                    let next = next.clamp(min - step * 20., max + step * 20.);
                    state.update(cx, |s, _| s.drag = Some((from, next)));
                    if p.moved() || (at - from).abs() > 0. {
                        change(limits.nearest(next), Phase::Live, window, cx);
                    }
                }
                Track::Up(p) => {
                    let drag = state.update(cx, |s, cx| {
                        cx.notify();
                        s.drag.take()
                    });
                    match drag {
                        Some((from, at)) if p.moved() || from != at => change(limits.nearest(at), Phase::Done, window, cx),
                        // A click that did not drag turns the value into a field.
                        Some(_) => click(window, cx),
                        None => {}
                    }
                }
                Track::Cancel => {
                    let drag = state.update(cx, |s, cx| {
                        cx.notify();
                        s.drag.take()
                    });
                    if let Some((from, _)) = drag {
                        change(from, Phase::Cancel, window, cx);
                    }
                }
            }))
    }
}

/// The name of a setting next to its value, for a row that a region builds itself. A double click sets the value
/// back to its default. New rows are a [`super::property_row`].
pub fn param_label(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    changed: bool,
    on_reset: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.body
        .on(div())
        .id(id)
        .flex_none()
        .min_w_0()
        .truncate()
        .text_color(if changed { t.text } else { t.dim })
        .tooltip(tip("Double click to set back", None))
        .tooltip_show_delay(tip_delay(cx))
        .on_click(move |e, window, cx| {
            if e.click_count() == 2 {
                on_reset(window, cx);
            }
        })
        .child(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_numbers_and_sums() {
        let p = |s| parse_number(s, 50.);
        assert_eq!(p("12"), Some(12.));
        assert_eq!(p(" 12,5 % "), Some(12.5));
        assert_eq!(p("-5"), Some(-5.));
        assert_eq!(p("1920/2"), Some(960.));
        assert_eq!(p("2 * (3 + 4)"), Some(14.));
        assert_eq!(p("+10"), Some(60.), "a change starts from the value now");
        assert_eq!(p("*2"), Some(100.));
        assert_eq!(p("/4"), Some(12.5));
        assert_eq!(p("=+3"), None);
        assert_eq!(p("1/0"), None);
        assert_eq!(p("abc"), None);
        assert_eq!(p("12 px"), Some(12.));
        assert_eq!(p(""), None);
    }

    #[test]
    fn numbers_are_shown_short() {
        assert_eq!(show_number(1.50, 2), "1.5");
        assert_eq!(show_number(100., 2), "100");
        assert_eq!(show_number(-0.001, 2), "0");
        assert_eq!(show_number(1.0 / 3.0, 3), "0.333");
    }

    #[test]
    fn a_digit_or_a_sign_begins_a_value() {
        assert!(["0", "9", "-", "+", "*", ".", ","].into_iter().all(begins_value));
        // A slash writes a note and the letters are commands, also while a value has the focus.
        assert!(["/", "a", "=", " ", "12", ""].into_iter().all(|c| !begins_value(c)));
        // What was typed first replaces what stood there, as the whole value was selected.
        assert_eq!(typed_number("7", 50., "50"), Some(7.));
    }

    #[test]
    fn a_value_past_its_end_says_the_end() {
        let name = |v: f64| rest_text(v, 1, "%", false);
        assert_eq!(past(f64::INFINITY, 0., 100., name).as_deref(), Some("The most is 100 %."));
        assert_eq!(past(f64::NEG_INFINITY, 0., 100., name).as_deref(), Some("The least is 0 %."));
        assert_eq!(past(50., 0., 100., name), None);
    }

    #[test]
    fn keys_change_the_stride() {
        let m = |shift, alt| gpui::Modifiers { shift, alt, ..Default::default() };
        assert_eq!(stride(&m(false, false)), 1.);
        assert_eq!(stride(&m(true, false)), 10.);
        assert_eq!(stride(&m(false, true)), 0.1);
        let ctrl = gpui::Modifiers { control: true, ..Default::default() };
        assert_eq!(stride(&ctrl), 0.1, "Ctrl is ten times finer");
    }

    #[test]
    fn sums_change_the_present_value() {
        let p = |s| typed_number(s, 50., "50");
        assert_eq!(p("+10"), Some(60.));
        assert_eq!(p("-5"), Some(45.), "a minus lowers the value");
        assert_eq!(p("*2"), Some(100.));
        assert_eq!(p("/2"), Some(25.));
        assert_eq!(p("12"), Some(12.), "a plain number is the value");
        assert_eq!(p("=-5"), Some(-5.), "the way to type minus five");
        assert_eq!(p("12 + 4 / 2"), Some(14.));
        assert_eq!(p("50"), None, "text that was not touched changes nothing");
        assert_eq!(p(" 50 "), None);
        assert_eq!(p("fast"), None);
        assert_eq!(p(""), None);
        // A field that opened on a negative value: the minus belongs to the value that is edited.
        let n = |s| typed_number(s, -12.5, "-12.5");
        assert_eq!(n("-12.6"), Some(-12.6));
        assert_eq!(n("-3"), Some(-3.));
        assert_eq!(n("+-3"), Some(-15.5));
        assert_eq!(n("+3"), Some(-9.5));
        assert_eq!(n("-12.5"), None);
    }

    #[test]
    fn a_value_outside_its_range_is_brought_to_the_nearest() {
        let l = Limits { min: 0., max: 100., decimals: 1, default: Some(100.) };
        assert_eq!(l.entered("120", 50., "50"), Some((100., true)));
        assert_eq!(l.entered("-80", 50., "50"), Some((0., true)), "50 less 80 is under the range");
        assert_eq!(l.entered("*3", 50., "50"), Some((100., true)));
        assert_eq!(l.entered("99.96", 50., "50"), Some((100., false)), "rounding is not leaving the range");
        assert_eq!(l.entered("42.44", 50., "50"), Some((42.4, false)));
        assert_eq!(l.entered("50", 50., "50"), None);
        assert_eq!(l.nearest(-3.), 0.);
        // Up and Down are one step, with Shift ten, and stop at the ends.
        assert_eq!(l.stepped(50., 1., 0.5), 50.5);
        assert_eq!(l.stepped(50., -10., 0.5), 45.);
        assert_eq!(l.stepped(99.8, 10., 0.5), 100.);
        assert_eq!(l.stepped(50., 0.1, 0.5), 50.1, "a tenth of a step is less than the field can show, so it is the least it can show");
        assert_eq!(l.stepped(50., -0.1, 0.5), 49.9);
        let open = Limits { min: f64::NEG_INFINITY, max: f64::INFINITY, decimals: 0, default: None };
        assert_eq!(open.entered("-80", 50., "50"), Some((-30., false)));
    }

    #[test]
    fn a_value_that_is_open_goes_on_from_where_up_and_down_left_it() {
        let l = Limits { min: -100., max: 100., decimals: 1, default: None };
        let mut at = At { first: 1., now: 1., shown: "1".into(), stepped: false };
        assert_eq!(on_leaving(&at, l.entered("1", at.now, &at.shown)), None, "opened and left: nothing was changed");
        // Down five times.
        (at.now, at.shown, at.stepped) = (-4., "-4".into(), true);
        assert_eq!(on_leaving(&at, l.entered("-4", at.now, &at.shown)), Some((-4., false)), "Enter keeps the step");
        assert_eq!(on_leaving(&at, l.entered("-6", at.now, &at.shown)), Some((-6., false)), "the minus belongs to the value that stands there");
        assert_eq!(on_leaving(&at, l.entered("+10", at.now, &at.shown)), Some((6., false)), "a sum starts from the step");
        assert_eq!(at.first, 1., "Esc gives back what was there before");
    }

    #[test]
    fn mixed_reads_mixed_and_typing_sets_it_for_all() {
        assert_eq!(rest_text(40., 1, "%", true), "Mixed");
        assert_eq!(rest_text(40., 1, "%", false), "40 %");
        let l = Limits { min: 0., max: 100., decimals: 0, default: None };
        // The field of a mixed value opens empty. Leaving it empty changes nothing.
        assert_eq!(l.entered("", 40., ""), None);
        assert_eq!(l.entered("40", 40., ""), Some((40., false)), "also the value of the first of them is set for all");
        assert_eq!(l.entered("+10", 40., ""), Some((50., false)));
    }

    #[test]
    fn set_back_goes_to_the_default() {
        let l = Limits { min: 0., max: 400., decimals: 0, default: Some(100.) };
        assert_eq!(l.set_back(), Some(100.));
        assert_eq!(Limits { default: None, ..l }.set_back(), None, "nothing to go back to");
        assert_eq!(Limits { default: Some(900.), ..l }.set_back(), Some(400.), "a default is held to the range too");
    }

    #[test]
    fn units_follow_the_number() {
        let frames = |v: f64| singular("frames".into(), &show_number(v, 1));
        assert_eq!([frames(1.), frames(-1.), frames(3.), frames(0.), frames(1.5)].map(|f| f.to_string()), ["frame", "frame", "frames", "frames", "frames"]);
        assert_eq!(with_unit("108", "%"), "108 %");
        assert_eq!(with_unit("-6", "dB"), "-6 dB");
        assert_eq!(with_unit("-14", "LUFS"), "-14 LUFS");
        assert_eq!(with_unit("24", "fps"), "24 fps");
        assert_eq!(with_unit("12", "px"), "12 px");
        assert_eq!(with_unit("90", "\u{b0}"), "90\u{b0}", "no space before the sign of degrees");
        assert_eq!(with_unit("7", ""), "7");
        assert!(spaced("%") && spaced(" dB") && !spaced("\u{b0}") && !spaced(""));
    }

    #[test]
    fn a_timecode_takes_frames_and_seconds() {
        let rate = Rate::new(24, 1);
        let (at, film) = (rate.parse_timecode("00:12:42:09").unwrap(), rate.frames(1446.));
        assert_eq!(typed_timecode("+18", at, rate, film), Some(at + 18));
        assert_eq!(typed_timecode("-6", at, rate, film), Some(at - 6));
        assert_eq!(typed_timecode("1.5s", at, rate, film), Some(36));
        assert_eq!(typed_timecode("+1.5s", at, rate, film), Some(at + 36));
        assert_eq!(typed_timecode("-2s", at, rate, film), Some(at - 48));
        assert_eq!(typed_timecode("00:00:02:00", at, rate, film), Some(48));
        assert_eq!((typed_timecode("1:00", at, rate, film), typed_timecode("1", at, rate, film)), (Some(60 * 24), Some(24)), "as on the ruler");
        assert_eq!(typed_timecode("1.5", at, rate, film), Some(36));
        assert_eq!(typed_timecode("+1:00", at, rate, film), Some(at + 60 * 24));
        assert_eq!(typed_timecode("12:42:09", at, rate, film), Some(at));
        assert_eq!(typed_timecode("1:02:03", at, rate, rate.frames(5400.)), Some(3723 * 24), "the ruler of a long film has hours");
        assert_eq!(typed_timecode("1:00", at, Rate::new(30000, 1001), film), Some(1798), "a minute, also where the timecode leaves numbers out");
        assert_eq!(typed_timecode("soon", at, rate, film), None);
        assert_eq!(typed_timecode("+", at, rate, film), None);
        assert_eq!(typed_timecode("", at, rate, film), None);
    }
}
