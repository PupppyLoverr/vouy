//! Rows, sections, list rows, cards and chips (4.4). A panel never builds its own row or fold.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, App, ClickEvent, Div, ElementId, IntoElement, KeyBinding, ParentElement, Pixels, RenderOnce, SharedString, Window, actions, div, prelude::*, px, relative};

use super::{Item, Place, Shown, Why, frame_line, h, icon, item, key_focus, open_menu, outline, peak_dot, presses, switched_off, v};
use crate::theme::{BW_SEL, R_BTN, R_CLIP, R_SEL, Sizes, Theme, Type};

actions!(section, [SectionFold, SectionOpen]);

const SECTION: &str = "Section";

pub(super) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("left", SectionFold, Some(SECTION)), KeyBinding::new("right", SectionOpen, Some(SECTION))]);
}

type Run = Rc<dyn Fn(&mut Window, &mut App)>;
type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The only row for a setting: `h-row`, the label left in `dim`, the value right.
#[derive(IntoElement)]
pub struct PropertyRow {
    id: ElementId,
    label: SharedString,
    value: Option<AnyElement>,
    above: bool,
    keyframe: Option<bool>,
    on_keyframe: Option<Run>,
    on_reset: Option<Run>,
    menu: Vec<Item>,
    disabled: bool,
    why: Why,
}

/// A row for one setting. The row itself is no control: the pointer changes the control in it, not the row. Give it the control with [`PropertyRow::value`], usually a [`super::number`], a
/// [`super::select`] or a [`super::toggle`].
pub fn property_row(id: impl Into<ElementId>, label: impl Into<SharedString>) -> PropertyRow {
    PropertyRow { id: id.into(), label: label.into(), value: None, above: false, keyframe: None, on_keyframe: None, on_reset: None, menu: vec![], disabled: false, why: None }
}

impl PropertyRow {
    pub fn value(mut self, control: impl IntoElement) -> Self {
        self.value = Some(control.into_any_element());
        self
    }

    /// For a longer control (a segmented control, a fader): the control takes the row and the label stands above it
    /// in `label` size.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    /// The value is animated: a small diamond stands before the label, filled when the playhead is on a keyframe.
    pub fn keyframe(mut self, on_a_keyframe: bool) -> Self {
        self.keyframe = Some(on_a_keyframe);
        self
    }

    /// A click on the diamond adds or removes a keyframe.
    pub fn on_keyframe(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_keyframe = Some(Rc::new(f));
        self
    }

    /// Sets the value back to its default: a double click on the label, and "Set back" in the menu of the row.
    pub fn on_reset(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(f));
        self
    }

    /// More lines for the menu of the row (right click), after "Set back".
    pub fn menu(mut self, items: Vec<Item>) -> Self {
        self.menu = items;
        self
    }

    /// Off without a word. Give the reason with [`PropertyRow::off`].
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

}

impl RenderOnce for PropertyRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let PropertyRow { id, label, value, above, keyframe, on_keyframe, on_reset, menu, disabled, why } = self;
        let diamond = keyframe.map(|on| {
            let mark = icon(if on { "keyframe-filled" } else { "keyframe" }, 12., t.text);
            let hit = h().id("keyframe").flex_none().size(px(16.)).justify_center().rounded(R_SEL).child(mark);
            match on_keyframe {
                Some(f) => hit.hover(|s| s.bg(t.raise)).active(|s| s.bg(t.hover)).on_click(move |e, window, cx| {
                    cx.stop_propagation();
                    if presses(e) {
                        f(window, cx)
                    }
                }),
                None => hit,
            }
        });
        let reset = on_reset.clone();
        let said = label.clone();
        let ty = if above { s.label } else { s.body };
        let name = ty
            .on(div())
            .id("label")
            .min_w_0()
            .truncate()
            .text_color(t.dim)
            .when_some(reset, |d, f| {
                d.on_click(move |e, window, cx| {
                    if e.click_count() == 2 {
                        f(window, cx);
                    }
                })
            })
            .child(label);
        let lines: Vec<Item> = on_reset.map(|f| item("Set back", move |window, cx| f(window, cx)).into()).into_iter().chain(menu).collect();
        let row = if above {
            v().id(id).gap(px(4.)).py(px(4.)).child(h().gap(px(4.)).children(diamond).child(name)).children(value)
        } else {
            h().id(id)
                .h(s.h_row)
                .gap(px(8.))
                .child(h().flex_1().min_w_0().gap(px(4.)).children(diamond).child(name))
                .children(value.map(|c| h().flex_none().max_w(gpui::relative(0.7)).justify_end().child(c)))
        };
        // The control in the row says its value, the row what it is the value of.
        row.w_full()
            .role(gpui::Role::Group)
            .aria_label(said)
            .when(disabled, |d| switched_off(d, why, cx))
            .when(!lines.is_empty() && !disabled, |d| {
                d.on_mouse_down(gpui::MouseButton::Right, move |e, window, cx| {
                    cx.stop_propagation();
                    open_menu(Place::At(e.position), lines.clone(), window, cx);
                })
            })
    }
}

/// A group of rows under a label line that folds. No box, no line.
#[derive(IntoElement)]
pub struct Section {
    id: ElementId,
    label: SharedString,
    fact: Option<SharedString>,
    open: Option<bool>,
    on_toggle: Option<Rc<dyn Fn(bool, &mut Window, &mut App)>>,
    first: bool,
    shown: Shown,
    children: Vec<AnyElement>,
}

/// A section that keeps by itself whether it is open. Use [`Section::open`] and [`Section::on_toggle`] to keep
/// that elsewhere. Its rows are its children.
pub fn section(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Section {
    Section { id: id.into(), label: label.into(), fact: None, open: None, on_toggle: None, first: false, shown: Shown::Rest, children: vec![] }
}

impl Section {
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }

    /// One fact at the right end of the label line, in mono `faint`: a count.
    pub fn fact(mut self, text: impl Into<SharedString>) -> Self {
        self.fact = Some(text.into());
        self
    }

    /// The first section of a place has no room above it.
    pub fn first(mut self) -> Self {
        self.first = true;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }
}

impl ParentElement for Section {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Section {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Section { id, label, fact, open, on_toggle, first, shown, children } = self;
        let own = window.use_keyed_state((id.clone(), "open"), cx, |_, _| true);
        let is_open = open.unwrap_or(*own.read(cx));
        let (focus, by_key) = key_focus(&id, window, cx);
        let set: Rc<dyn Fn(bool, &mut Window, &mut App)> = Rc::new(move |to, window, cx| {
            own.update(cx, |o, cx| {
                *o = to;
                cx.notify();
            });
            if let Some(f) = &on_toggle {
                f(to, window, cx);
            }
        });
        let (click, fold, unfold) = (set.clone(), set.clone(), set);
        let head = s
            .body
            .medium()
            .on(h())
            .id("head")
            .relative()
            .h(s.h_row)
            .gap(px(4.))
            .rounded(R_BTN)
            .text_color(t.dim)
            .when(shown == Shown::Hover, |d| d.bg(t.raise))
            .when(shown == Shown::Pressed, |d| d.bg(t.hover).pt(px(2.)))
            .hover(|s| s.bg(t.raise))
            .active(|s| s.bg(t.hover).pt(px(2.)))
            .key_context(SECTION)
            .track_focus(&focus)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .aria_expanded(is_open)
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |e, window, cx| {
                if presses(e) {
                    click(!is_open, window, cx)
                }
            })
            .on_action(move |_: &SectionFold, window, cx| fold(false, window, cx))
            .on_action(move |_: &SectionOpen, window, cx| unfold(true, window, cx))
            .child(icon(if is_open { "chevron-down" } else { "chevron-right" }, 14., t.dim))
            .child(div().flex_1().min_w_0().truncate().child(label))
            .children(fact.map(|f| s.label.number().on(div()).flex_none().text_color(t.faint).child(f)))
            .when(by_key || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)));
        v().id(id).w_full().when(!first, |d| d.pt(s.gap_rows)).child(head).when(is_open, |d| d.children(children))
    }
}

/// A length or a count with its unit is mono. A key, a word or a sentence that begins with a number is not.
pub fn fact_type(fact: &str, label: Type) -> Type {
    let words: Vec<&str> = fact.split(' ').filter(|w| w.contains(char::is_alphabetic)).collect();
    let unit = |w: &str| w.chars().filter(|c| c.is_alphabetic()).count() <= 3 || (w.len() <= 4 && !w.contains(char::is_lowercase));
    let number = fact.starts_with(|c: char| c.is_ascii_digit() || "-\u{2212}+".contains(c));
    if number && words.len() <= 1 && words.iter().all(|w| unit(w)) { label.number() } else { label }
}

/// One row of a list: the name left, one fact right in mono `faint`. With a small picture it is `h-list` high.
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    name: SharedString,
    /// A few dim words right after the name.
    about: Option<SharedString>,
    fact: Option<SharedString>,
    icon: Option<SharedString>,
    picture: Option<AnyElement>,
    trailing: Option<AnyElement>,
    chosen: bool,
    missing: bool,
    disabled: bool,
    why: Why,
    cursor: bool,
    control: bool,
    shown: Shown,
    on_click: Option<OnClick>,
    on_open: Option<Run>,
}

/// A row of a list. The list itself has the focus and takes Up, Down, Enter and letters ([`TypeAhead`]); the row
/// takes the pointer.
pub fn list_row(id: impl Into<ElementId>, name: impl Into<SharedString>) -> ListRow {
    ListRow {
        id: id.into(),
        name: name.into(),
        about: None,
        fact: None,
        icon: None,
        picture: None,
        trailing: None,
        chosen: false,
        missing: false,
        disabled: false,
        why: None,
        cursor: false,
        control: false,
        shown: Shown::Rest,
        on_click: None,
        on_open: None,
    }
}

impl ListRow {
    /// The row is a button of its own and not a line of a list: Tab reaches it and Enter presses it.
    pub fn control(mut self) -> Self {
        self.control = true;
        self
    }

    /// A few dim words right after the name. They give way before the name does.
    pub fn about(mut self, text: impl Into<SharedString>) -> Self {
        self.about = Some(text.into());
        self
    }

    /// One fact at the right end: a length, a count, a key.
    pub fn fact(mut self, text: impl Into<SharedString>) -> Self {
        self.fact = Some(text.into());
        self
    }

    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A small picture before the name. The row becomes `h-list` high.
    pub fn picture(mut self, picture: impl IntoElement) -> Self {
        self.picture = Some(picture.into_any_element());
        self
    }

    pub fn trailing(mut self, el: impl IntoElement) -> Self {
        self.trailing = Some(el.into_any_element());
        self
    }

    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// The file is missing: the `peak` dot stands before the name.
    pub fn missing(mut self, missing: bool) -> Self {
        self.missing = missing;
        self
    }

    /// Off without a word. Give the reason with [`ListRow::off`].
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

    /// The row under the keyboard cursor of a list that has the focus by key: it gets the focus outline. A list is
    /// one stop for Tab; Up and Down move its cursor.
    pub fn cursor(mut self, on: bool) -> Self {
        self.cursor = on;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// The main act of the row: a double click. Enter on the chosen row is the list's to give.
    pub fn on_open(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for ListRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let ListRow { id, name, about, fact, icon: glyph, picture, trailing, chosen, missing, disabled, why, cursor, control, shown, on_click, on_open } = self;
        let keyboard = (control && !disabled).then(|| key_focus(&id, window, cx));
        let cursor = cursor || keyboard.as_ref().is_some_and(|k| k.1);
        let said: SharedString = [Some(&name), about.as_ref(), fact.as_ref()].into_iter().flatten().map(|s| s.as_ref()).collect::<Vec<_>>().join(", ").into();
        let high = if picture.is_some() { s.h_list } else { s.h_row };
        let near = matches!(shown, Shown::Hover | Shown::Pressed);
        let ty = if chosen { s.body.medium() } else { s.body };
        // A row has no surface at rest: `raise` under the pointer, `hover` while pressed. A chosen row is `raise`
        // already, so it becomes `hover` under the pointer.
        let under = if chosen { t.hover } else { t.raise };
        ty.on(h())
            .id(id)
            .group("list-row")
            .role(if control { gpui::Role::Button } else { gpui::Role::ListItem })
            .aria_label(said)
            .aria_selected(chosen)
            .when_some(keyboard, |d, k| d.track_focus(&k.0).key_context(super::control_context()))
            .relative()
            .w_full()
            .h(high)
            .px(px(8.))
            .gap(px(8.))
            .rounded(R_BTN)
            .text_color(t.text)
            .when(chosen, |d| d.bg(t.raise))
            .when(shown == Shown::Hover, |d| d.bg(under))
            .when(shown == Shown::Pressed, |d| d.bg(t.hover).pt(px(2.)))
            .when(disabled, |d| switched_off(d, why, cx))
            .when(!disabled, |d| d.hover(move |s| s.bg(under)).active(|s| s.bg(t.hover).pt(px(2.))))
            .when(cursor || shown == Shown::Focus, |d| d.child(outline(R_BTN, window, cx)))
            .children(picture.map(|p| div().flex_none().w(s.w_list_thumb).h(s.h_list_thumb).rounded(R_CLIP).overflow_hidden().bg(t.black).child(p)))
            .children(glyph.map(|n| icon(&n, f32::from(s.icon_sm), if chosen { t.text } else { t.dim })))
            .when(missing, |d| d.child(peak_dot(cx)))
            .map(|d| match about {
                Some(a) => d
                    .child(div().flex_none().max_w(relative(0.6)).truncate().child(name))
                    .child(s.body.on(div()).flex_1().min_w_0().truncate().text_color(t.dim).child(a)),
                None => d.child(div().flex_1().min_w_0().truncate().child(name)),
            })
            // Weak text never lies on `hover`.
            .children(fact.map(|f| {
                fact_type(&f, s.label).on(div()).flex_none().text_color(if near { t.dim } else { t.faint }).group_hover("list-row", move |s| s.text_color(t.dim)).child(f)
            }))
            .children(trailing)
            .when(!disabled, |d| {
                d.on_click(move |e, window, cx| {
                    if !presses(e) {
                        return;
                    }
                    if let (2, Some(f)) = (e.click_count(), &on_open) {
                        return f(window, cx);
                    }
                    if let Some(f) = &on_click {
                        f(e, window, cx);
                    }
                })
            })
    }
}

/// A small picture with a name line under it: the name left, one fact right.
#[derive(IntoElement)]
pub struct Card {
    id: ElementId,
    picture: AnyElement,
    ratio: f32,
    name: SharedString,
    fact: Option<SharedString>,
    two_lines: bool,
    chosen: bool,
    missing: bool,
    shown: Shown,
    on_click: Option<OnClick>,
    on_open: Option<Run>,
}

/// A card. `picture` fills a box that is as wide as the card and 16 to 9 unless [`Card::ratio`] says otherwise.
pub fn card(id: impl Into<ElementId>, picture: impl IntoElement, name: impl Into<SharedString>) -> Card {
    Card { id: id.into(), picture: picture.into_any_element(), ratio: 16. / 9., name: name.into(), fact: None, two_lines: false, chosen: false, missing: false, shown: Shown::Rest, on_click: None, on_open: None }
}

impl Card {
    /// Width by height of the picture.
    pub fn ratio(mut self, ratio: f32) -> Self {
        self.ratio = ratio;
        self
    }

    /// One fact at the right end of the name line: a length.
    pub fn fact(mut self, text: impl Into<SharedString>) -> Self {
        self.fact = Some(text.into());
        self
    }

    /// Lets a long name take two lines.
    pub fn two_lines(mut self) -> Self {
        self.two_lines = true;
        self
    }

    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }

    /// The file is missing: the `peak` dot stands before the name.
    pub fn missing(mut self, missing: bool) -> Self {
        self.missing = missing;
        self
    }

    /// Draws a state without the pointer, for the gallery.
    pub fn shown(mut self, state: Shown) -> Self {
        self.shown = state;
        self
    }

    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }

    /// The main act: a double click.
    pub fn on_open(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Card {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let Card { id, picture, ratio, name, fact, two_lines, chosen, missing, shown, on_click, on_open } = self;
        let near = shown == Shown::Hover;
        let said: SharedString = fact.as_ref().map_or(name.clone(), |f| format!("{name}, {f}").into());
        let frame = div()
            .relative()
            .w_full()
            .aspect_ratio(ratio)
            .rounded(R_CLIP)
            .bg(t.black)
            .child(div().size_full().rounded(R_CLIP).overflow_hidden().child(picture))
            // The selection: 2 px in `hand`, 1 outside the picture.
            .when(chosen, |d| d.child(frame_line(R_CLIP, px(1.), BW_SEL, t.hand)))
            .when(shown == Shown::Focus, |d| d.child(outline(R_CLIP, window, cx)));
        let line = s
            .label
            .on(h())
            .min_h(s.h_name)
            .gap(px(6.))
            .when(two_lines, |d| d.items_start())
            .when(missing, |d| d.child(peak_dot(cx)))
            .child(div().flex_1().min_w_0().text_color(if chosen || near { t.text } else { t.dim }).map(|d| if two_lines { d.line_clamp(2) } else { d.truncate() }).child(name))
            .children(fact.map(|f| s.label.number().on(div()).flex_none().text_color(t.faint).child(f)));
        v().id(id).role(gpui::Role::ListItem).aria_label(said).aria_selected(chosen).w_full().gap(px(4.)).child(frame).child(line).on_click(move |e, window, cx| {
            if !presses(e) {
                return;
            }
            if let (2, Some(f)) = (e.click_count(), &on_open) {
                return f(window, cx);
            }
            if let Some(f) = &on_click {
                f(e, window, cx);
            }
        })
    }
}

/// A chip: it names the thing a field speaks about ("Note at 00:19:47:00", "Spices, bowl").
pub fn chip(text: impl Into<SharedString>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    s.label.medium().on(h()).flex_none().h(s.h_note).px(px(8.)).rounded(R_SEL).bg(t.hover).text_color(t.text).whitespace_nowrap().child(text.into())
}

/// The width of one of `columns` cards that share `width` with `gap` between them.
pub fn card_width(width: Pixels, columns: usize, gap: Pixels) -> Pixels {
    let n = columns.max(1) as f32;
    ((width - gap * (n - 1.)) / n).max(px(0.)).floor()
}

/// Letters typed while a list or a menu has the focus. Letters that follow each other closely make one word.
#[derive(Default)]
pub struct TypeAhead {
    typed: String,
    last: Option<Instant>,
}

/// After this long without a letter the next one starts a new word.
const TYPE_AHEAD: Duration = Duration::from_millis(800);

impl TypeAhead {
    /// Adds what a key typed and gives the word so far.
    pub fn push(&mut self, letters: &str, now: Instant) -> &str {
        if self.last.is_none_or(|l| now.duration_since(l) > TYPE_AHEAD) {
            self.typed.clear();
        }
        self.typed.push_str(letters);
        self.last = Some(now);
        &self.typed
    }

    /// What a key types into a list: a letter, a digit or a sign, alone or with Shift. Keys with Ctrl, Alt or the
    /// platform key are commands, and so is Space.
    pub fn letters(key: &gpui::Keystroke) -> Option<String> {
        let m = &key.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return None;
        }
        let typed = key.key_char.clone().or_else(|| (key.key.chars().count() == 1).then(|| key.key.clone()))?;
        (!typed.trim().is_empty() && typed.chars().all(|c| !c.is_control())).then_some(typed)
    }
}

/// The row that typed letters jump to: the first name that starts with them, capitals or not. One letter typed
/// again goes on to the next name that starts with it. Rows that `can` refuses are passed over.
pub fn jump_to<S: AsRef<str>>(names: &[S], typed: &str, at: Option<usize>, can: impl Fn(usize) -> bool) -> Option<usize> {
    let typed = typed.to_lowercase();
    let mut letters = typed.chars();
    let first = letters.next()?;
    let same = letters.all(|c| c == first);
    let starts = |i: usize, with: &str| can(i) && names[i].as_ref().trim_start().to_lowercase().starts_with(with);
    if same {
        // "a", "aa", "aaa": step through the names that start with the letter, after the row that has the cursor.
        let one = first.to_string();
        let n = names.len();
        let from = at.map_or(0, |a| a + 1);
        if let Some(i) = (0..n).map(|k| (from + k) % n.max(1)).find(|&i| starts(i, &one)) {
            return Some(i);
        }
    }
    (0..names.len()).find(|&i| starts(i, &typed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_is_mono_and_a_key_is_not() {
        let label = Sizes::NORMAL.label;
        assert!(["0:42", "13", "\u{2212}3 dB", "24 fps", "\u{2212}14 LUFS", "1080 x 1920"].iter().all(|f| fact_type(f, label).mono));
        assert!(["Shift F4", "picture", "H.264", "26 in 7 groups", "3 lines, 0:06", "1 line", "2 keyframes"].iter().all(|f| !fact_type(f, label).mono));
    }

    #[test]
    fn letters_jump_to_the_first_name_that_starts_with_them() {
        let names = ["Cut", "Copy", "Paste", "Paste settings", "Delete", "Select all"];
        let all = |_: usize| true;
        assert_eq!(jump_to(&names, "p", None, all), Some(2));
        assert_eq!(jump_to(&names, "P", None, all), Some(2), "capitals or not");
        assert_eq!(jump_to(&names, "co", None, all), Some(1));
        assert_eq!(jump_to(&names, "paste s", None, all), Some(3));
        assert_eq!(jump_to(&names, "x", None, all), None);
        assert_eq!(jump_to(&names, "", None, all), None);
        // The same letter again goes on, and comes round.
        assert_eq!(jump_to(&names, "p", Some(2), all), Some(3));
        assert_eq!(jump_to(&names, "pp", Some(3), all), Some(2));
        assert_eq!(jump_to(&names, "c", Some(0), all), Some(1));
        assert_eq!(jump_to(&names, "d", Some(4), all), Some(4), "the only one stays");
        // A row that cannot be used is passed over.
        assert_eq!(jump_to(&names, "p", None, |i| i != 2), Some(3));
        assert_eq!(jump_to::<&str>(&[], "a", None, all), None);
    }

    #[test]
    fn letters_typed_closely_make_one_word() {
        let mut t = TypeAhead::default();
        let start = Instant::now();
        assert_eq!(t.push("p", start), "p");
        assert_eq!(t.push("a", start + Duration::from_millis(300)), "pa");
        assert_eq!(t.push("s", start + Duration::from_millis(2000)), "s", "a pause starts a new word");
    }

    #[test]
    fn only_keys_that_type_are_letters() {
        let key = |text: &'static str| gpui::Keystroke::parse(text).unwrap();
        assert_eq!(TypeAhead::letters(&key("p")), Some("p".into()));
        assert_eq!(TypeAhead::letters(&key("shift-p")), Some("p".into()));
        assert_eq!(TypeAhead::letters(&key("ctrl-p")), None);
        assert_eq!(TypeAhead::letters(&key("alt-p")), None);
        assert_eq!(TypeAhead::letters(&key("space")), None);
        assert_eq!(TypeAhead::letters(&key("enter")), None);
        assert_eq!(TypeAhead::letters(&key("f4")), None);
        assert_eq!(TypeAhead::letters(&key("2")), Some("2".into()));
    }

    #[test]
    fn cards_share_the_width_of_a_side() {
        // The left side at its least width holds two columns, the tall layout four.
        assert_eq!(card_width(px(224.), 2, px(8.)), px(108.));
        assert_eq!(card_width(px(200.), 2, px(8.)), px(96.));
        assert_eq!(card_width(px(320.), 4, px(8.)), px(74.));
        assert_eq!(card_width(px(100.), 0, px(8.)), px(100.));
    }
}
