//! Every shared control in every state on one page, to hold against section 4 of the design. The page opens with
//! the command `ui.gallery`, which only a program started with `--demo-ui` has.

use std::time::Duration;

use gpui::{AnyElement, App, AppContext, Context, Div, ElementId, Entity, FocusHandle, Focusable, Global, IntoElement, Render, Window, div, prelude::*, px};

use super::menu::menu_view;
use super::overlay::{has_page, sheet_view, show_page};
use super::*;
use crate::commands::{Commands, command};
use crate::theme::{BW, Sizes, Theme};

/// The command that opens and closes the page.
pub const COMMAND: &str = "ui.gallery";
/// Set to anything, this opens the page as soon as a program started with `--demo-ui` has its window.
pub const OPEN_AT_START: &str = "VOUY_VIDEO_CONTROLS";

struct Asked;

impl Global for Asked {}

/// Adds the command that opens the page. Only a program started with `--demo-ui` has it.
pub(super) fn add_command(cx: &mut App) {
    if !std::env::args().any(|a| a == "--demo-ui") || !cx.has_global::<Commands>() {
        return;
    }
    cx.global_mut::<Commands>().add([command(COMMAND, "Show every control", "View", "", toggle_page)]);
    if std::env::var_os(OPEN_AT_START).is_none() || cx.has_global::<Asked>() {
        return;
    }
    cx.set_global(Asked);
    cx.spawn(async move |cx| {
        for _ in 0..40 {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let opened = cx.update(|cx| {
                let Some(window) = cx.windows().first().copied() else { return false };
                window
                    .update(cx, |_, window, cx| {
                        if !has_page(cx) {
                            toggle_page(window, cx);
                        }
                    })
                    .is_ok()
            });
            if opened {
                break;
            }
        }
    })
    .detach();
}

/// Opens the page over the whole window, or closes it.
pub fn toggle_page(window: &mut Window, cx: &mut App) {
    if has_page(cx) {
        return show_page(None, cx);
    }
    let view = cx.new(|cx| Gallery::new(window, cx));
    let focus = view.read(cx).focus.clone();
    show_page(Some(view.into()), cx);
    window.focus(&focus, cx);
}

/// The names of the states, as the table of section 4 has them.
const STATES: [(&str, Shown); 4] = [("Rest", Shown::Rest), ("Under the pointer", Shown::Hover), ("Pressed", Shown::Pressed), ("Focus by key", Shown::Focus)];
const OFF: &str = "Off";

/// Gives every sample a name of its own, the same in every frame.
#[derive(Default)]
struct Ids(u64);

impl Ids {
    fn next(&mut self) -> ElementId {
        self.0 += 1;
        nth("sample", self.0)
    }
}

pub struct Gallery {
    focus: FocusHandle,
    page: Scroller,
    list: Scroller,
    empty: Entity<TextInput>,
    filled: Entity<TextInput>,
    wrong: Entity<TextInput>,
    side: Entity<TextInput>,
    lines: Entity<TextInput>,
    search: Entity<TextInput>,
    found: Entity<TextInput>,
    menu: Entity<Menu>,
    sheet: Entity<Dialog>,
    delete: Entity<Dialog>,
    on: bool,
    picked: bool,
    choice: usize,
    tab: Option<usize>,
    level: f64,
    amount: f64,
    open: bool,
    colour: Rgb,
    blend: usize,
}

impl Focusable for Gallery {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn nothing(_: &mut Window, _: &mut App) {}

/// The rows of the sample menu: every kind of row once.
fn menu_rows() -> Vec<Item> {
    vec![
        item("Cut", nothing).keys("Ctrl X").into(),
        item("Copy", nothing).keys("Ctrl C").into(),
        item("Paste", nothing).keys("Ctrl V").disabled(true).into(),
        Item::Line,
        item("Snap", nothing).checked(true).keys("N").into(),
        item("Ripple", nothing).checked(false).into(),
        submenu("Speed", None, vec![item("Half", nothing).into(), item("Double", nothing).into()]),
        Item::Heading("For good".into()),
        item("Delete the file", nothing).danger().into(),
    ]
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = |placeholder: &'static str, text: &'static str, cx: &mut Context<Self>| cx.new(|cx| TextInput::new(placeholder, cx).with_text(text));
        let menu = menu_view(menu_rows(), Some(1), window, cx);
        let sheet = sheet_view(
            "Export the film",
            "Harbour, 5:02, 1920 by 1080 at 24 fps. About 310 MB.",
            None,
            px(380.),
            vec![answer("Cancel", Look::Soft, nothing), answer("Export", Look::Primary, nothing)],
            cx,
        );
        let delete = sheet_view(
            "Delete 3 files for good?",
            "They are removed from the disk and cannot be brought back.",
            None,
            px(380.),
            vec![answer("Cancel", Look::Soft, nothing), answer("Delete", Look::Danger, nothing)],
            cx,
        );
        Self {
            focus: cx.focus_handle(),
            page: Scroller::new(),
            list: Scroller::new(),
            empty: text("Name of the film", "", cx),
            filled: text("Name of the film", "Harbour at dawn", cx),
            wrong: text("Width", "0", cx),
            side: text("Name", "Spices, bowl", cx),
            lines: cx.new(|cx| TextInput::new("What the scene is about", cx).multiline().rows(3).with_text("A boat leaves the harbour.\nGulls follow it out.")),
            search: text("Search footage", "", cx),
            found: text("Search footage", "gull", cx),
            menu,
            sheet,
            delete,
            on: true,
            picked: true,
            choice: 0,
            tab: Some(0),
            level: 0.6,
            amount: 100.,
            open: true,
            colour: [0.86, 0.42, 0.2, 1.],
            blend: 1,
        }
    }
}

/// A group of samples under its name.
fn part(title: &'static str, about: &'static str, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    v().gap(px(12.))
        .child(h().gap(px(12.)).items_end().child(s.title.on(div()).text_color(t.text).child(title)).child(s.label.on(div()).pb(px(3.)).text_color(t.dim).child(about)))
        .child(div().h(px(1.)).bg(t.line))
}

/// One line of samples: what they show at the left, then each sample.
fn line(name: &'static str, samples: Vec<Div>, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    h().items_start()
        .gap(px(16.))
        .child(s.body.on(div()).flex_none().w(px(128.)).pt(px(26.)).text_color(t.dim).child(name))
        .child(h().flex_1().min_w_0().flex_wrap().items_start().gap_x(px(24.)).gap_y(px(12.)).children(samples))
}

/// One control with the name of its state above it.
fn sample(state: &'static str, el: impl IntoElement, cx: &App) -> Div {
    let (t, s) = (Theme::get(cx), Sizes::get(cx));
    v().flex_none().gap(px(4.)).child(s.label.on(div()).text_color(t.faint).child(state)).child(h().min_h(s.h_btn_lg).child(el))
}

/// A sample that needs a width, such as a field or a row.
fn wide(state: &'static str, width: f32, el: impl IntoElement, cx: &App) -> Div {
    sample(state, div().w(px(width)).child(el), cx)
}

/// The four states that can be drawn without the pointer, then what `off` makes.
fn states<E: IntoElement>(n: &mut Ids, cx: &App, make: impl Fn(ElementId, Shown, bool) -> E) -> Vec<Div> {
    let mut all: Vec<Div> = STATES.iter().map(|(name, state)| sample(name, make(n.next(), *state, false), cx)).collect();
    all.push(sample(OFF, make(n.next(), Shown::Rest, true), cx));
    all
}

/// The same with a width.
fn wide_states<E: IntoElement>(n: &mut Ids, width: f32, cx: &App, make: impl Fn(ElementId, Shown, bool) -> E) -> Vec<Div> {
    let mut all: Vec<Div> = STATES.iter().map(|(name, state)| wide(name, width, make(n.next(), *state, false), cx)).collect();
    all.push(wide(OFF, width, make(n.next(), Shown::Rest, true), cx));
    all
}

/// A grey box where a picture would be.
fn picture(cx: &App) -> Div {
    div().size_full().bg(Theme::get(cx).blk)
}

fn tabs_of_a_side() -> Vec<SideTab> {
    vec![
        side_tab("photo-video", "Footage"),
        side_tab("typography", "Titles"),
        side_tab("effects", "Effects"),
        side_tab("waveform", "Sound"),
        side_tab("subtitles", "Captions"),
        side_tab("color-swatch", "Looks"),
        side_tab("flag", "Markers"),
    ]
}

impl Gallery {
    fn buttons(&self, n: &mut Ids, cx: &App) -> Div {
        let look = |name: &'static str, look: Look, label: &'static str, n: &mut Ids| {
            let mut all = states(n, cx, |id, state, off| {
                let b = button(id, label).look(look).shown(state);
                if off { b.off_because("Nothing is selected") } else { b }
            });
            all.push(sample("Busy", button(n.next(), label).look(look).busy(true), cx));
            all.push(sample("With an icon", button(n.next(), label).look(look).icon("scissors"), cx));
            all.push(sample("With its key", button(n.next(), label).look(look).key("Enter"), cx));
            line(name, all, cx)
        };
        let mut icons = states(n, cx, |id, state, off| icon_button(id, "scissors").tip("Split").shown(state).disabled(off));
        icons.push(sample("On", icon_button(n.next(), "magnet").tip("Snap").active(true), cx));
        icons.push(sample("Menu button", menu_button(n.next()), cx));
        icons.push(sample("Large", icon_button(n.next(), "player-play").tip("Play").large(), cx));
        part("Button", "4.1", cx)
            .child(look("Primary", Look::Primary, "Export", n))
            .child(look("Soft", Look::Soft, "Add a track", n))
            .child(look("Ghost", Look::Ghost, "Show all", n))
            .child(look("Danger", Look::Danger, "Delete", n))
            .child(line(
                "Sizes",
                vec![
                    sample("In a bar", button(n.next(), "Export").large(), cx),
                    sample("Everywhere else", button(n.next(), "Export"), cx),
                    sample("Wide", div().w(px(200.)).child(button(n.next(), "Reach the target").wide()), cx),
                ],
                cx,
            ))
            .child(line("Icon button", icons, cx))
    }

    fn keys(&self, cx: &App) -> Div {
        let t = Theme::get(cx);
        let s = Sizes::get(cx);
        let hint = h().gap(px(6.)).child(key_hint("Enter", cx)).child(s.label.on(div()).text_color(t.dim).child("do it"));
        part("Key and tip", "4.11", cx).child(line(
            "Keys",
            vec![
                sample("In a row or a field", key_cap("Ctrl K", cx), cx),
                sample("One letter", key_cap("S", cx), cx),
                sample("In a hint", hint, cx),
                sample("Tip", tip_box("Cut at the playhead", Some("Ctrl B".into()), None, cx), cx),
                sample("Tip of a control that is off", tip_box("Export", Some("Ctrl E".into()), Some("The film has no clips yet.".into()), cx), cx),
            ],
            cx,
        ))
    }

    fn segments(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let words = || vec![choice("Fit"), choice("Fill"), choice("Stretch")];
        let mut all = states(n, cx, |id, state, off| segmented(id, words(), 0, |_, _, _| {}).shown(state).disabled(off));
        all.remove(2);
        all.push(sample(
            "With icons",
            segmented(n.next(), vec![icon_choice("list", "List"), icon_choice("layout-grid", "Cards")], 1, |_, _, _| {}),
            cx,
        ));
        all.push(sample(
            "Live",
            segmented(n.next(), words(), self.choice, move |i, _, cx| {
                me.update(cx, |g, cx| {
                    g.choice = i;
                    cx.notify();
                })
            }),
            cx,
        ));
        part("Segmented control", "4.6", cx).child(line("Two to four choices", all, cx))
    }

    fn side(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let s = *Sizes::get(cx);
        let row = |el: SideTabs, cx: &App| h().gap(px(12.)).child(el).child(side_title("Footage", Some(64), cx));
        let narrow = v().w(px(240.)).gap(px(4.)).child(side_tabs(n.next(), tabs_of_a_side(), Some(0), |_, _, _| {})).child(side_title("Footage", Some(64), cx).h(s.h_note));
        part("Tabs of a side", "3.6 and 4.18", cx).child(line(
            "Seven lists",
            vec![
                sample("Rest, the first is open", row(side_tabs(n.next(), tabs_of_a_side(), Some(0), |_, _, _| {}), cx), cx),
                sample("Under the pointer", side_tabs(n.next(), tabs_of_a_side(), Some(0), |_, _, _| {}).shown(Shown::Hover), cx),
                sample("Focus by key", side_tabs(n.next(), tabs_of_a_side(), Some(2), |_, _, _| {}).shown(Shown::Focus), cx),
                sample("The side is closed", side_tabs(n.next(), tabs_of_a_side(), None, |_, _, _| {}), cx),
                sample("A side under 300", narrow, cx),
                sample(
                    "Live",
                    side_tabs(n.next(), tabs_of_a_side(), self.tab, move |i, _, cx| {
                        me.update(cx, |g, cx| {
                            g.tab = if g.tab == Some(i) { None } else { Some(i) };
                            cx.notify();
                        })
                    }),
                    cx,
                ),
            ],
            cx,
        ))
    }

    fn menus(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let names = || vec![Choose::from("Normal"), Choose::from("Multiply"), Choose::from("Screen"), Choose::from("Overlay")];
        let mut selects = wide_states(n, 150., cx, |id, state, off| select(id, names(), Some(1), |_, _, _| {}).shown(state).disabled(off));
        selects.push(wide("Mixed", 150., select(n.next(), names(), None, |_, _, _| {}).mixed(true), cx));
        selects.push(wide("Nothing chosen", 150., select(n.next(), names(), None, |_, _, _| {}), cx));
        selects.push(wide("On a surface of its own", 150., select(n.next(), names(), Some(2), |_, _, _| {}).wide(), cx));
        selects.push(wide(
            "Live",
            150.,
            select(n.next(), names(), Some(self.blend), move |i, _, cx| {
                me.update(cx, |g, cx| {
                    g.blend = i;
                    cx.notify();
                })
            }),
            cx,
        ));
        let opens = menu_button(n.next()).on_open(|at, window, cx| {
            open_menu(Place::BelowEnd(at), menu_rows(), window, cx);
        });
        part("Menu and select", "4.8", cx)
            .child(line(
                "Menu",
                vec![
                    sample("Open, the second row under the pointer", self.menu.clone(), cx),
                    sample("Opens on the press", opens, cx),
                ],
                cx,
            ))
            .child(line("Select", selects, cx))
    }

    fn fields(&self, cx: &App) -> Div {
        let w = 240.;
        part("Field", "4.2", cx)
            .child(line(
                "Field",
                vec![
                    wide("Rest, empty", w, field(&self.empty), cx),
                    wide("Filled", w, field(&self.filled), cx),
                    wide("Under the pointer", w, field(&self.filled).shown(Shown::Hover), cx),
                    wide("With the caret", w, field(&self.filled).shown(Shown::Focus), cx),
                    wide(OFF, w, field(&self.filled).disabled(true), cx),
                    wide("Error", w, field(&self.wrong).wrong("A width is at least 16 px."), cx),
                    wide("In a side", 180., field(&self.side).side(), cx),
                    wide("A few lines", w, field(&self.lines), cx),
                ],
                cx,
            ))
            .child(line(
                "Search field",
                vec![
                    wide("Empty, with its key", w, search_field(&self.search).key("Ctrl F"), cx),
                    wide("Filled", w, search_field(&self.found).key("Ctrl F"), cx),
                    wide("With the caret", w, search_field(&self.found).shown(Shown::Focus), cx),
                ],
                cx,
            ))
    }

    fn numbers(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let w = 88.;
        let mut all = wide_states(n, w, cx, |id, state, off| number(id, 100.).range(0., 400.).unit("%").default(100.).shown(state).disabled(off));
        all.push(wide("Mixed", w, number(n.next(), 0.).range(0., 400.).unit("%").mixed(true), cx));
        let units = vec![
            wide("A level", w, number(n.next(), -6.5).range(-60., 12.).decimals(1).unit("dB"), cx),
            wide("An angle", w, number(n.next(), 90.).range(-360., 360.).unit("°"), cx),
            wide("A length", w, number(n.next(), 1920.).range(16., 8192.).decimals(0).unit("px"), cx),
            wide("A time", 104., number(n.next(), 1183.).range(0., 100000.).timecode(vv_core::Rate::new(24, 1)), cx),
            wide("With a name before it", w, number(n.next(), 240.).prefix("X").decimals(0), cx),
            wide(
                "Live: drag, type, +10, *2",
                120.,
                number(n.next(), self.amount).range(0., 400.).unit("%").default(100.).on_change(move |v, _, _, cx| {
                    me.update(cx, |g, cx| {
                        g.amount = v;
                        cx.notify();
                    })
                }),
                cx,
            ),
        ];
        part("Number field", "4.3", cx).child(line("States", all, cx)).child(line("Units", units, cx))
    }

    fn rows(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let me = cx.entity();
        let s = *Sizes::get(cx);
        let w = 280.;
        let opacity = |n: &mut Ids| number(n.next(), 100.).range(0., 100.).unit("%").default(100.);
        let property = vec![
            wide("Rest", w, property_row(n.next(), "Opacity").value(opacity(n)), cx),
            wide("With a keyframe here", w, property_row(n.next(), "Opacity").value(opacity(n)).keyframe(true), cx),
            wide("Keyframes, none here", w, property_row(n.next(), "Opacity").value(opacity(n)).keyframe(false), cx),
            wide(OFF, w, property_row(n.next(), "Opacity").value(opacity(n).disabled(true)).disabled(true), cx),
            wide(
                "A longer control, label above",
                w,
                property_row(n.next(), "Fit").above().value(segmented(n.next(), vec![choice("Fit"), choice("Fill"), choice("Stretch")], 0, |_, _, _| {}).wide()),
                cx,
            ),
        ];
        let inside = |n: &mut Ids| {
            v().child(property_row(n.next(), "Opacity").value(opacity(n)))
                .child(property_row(n.next(), "Blend").value(select(n.next(), vec![Choose::from("Normal"), Choose::from("Multiply")], Some(0), |_, _, _| {})))
        };
        let sections = vec![
            wide(
                "Open, live",
                w,
                section(n.next(), "Picture").first().open(self.open).fact("2").child(inside(n)).on_toggle(move |open, _, cx| {
                    me.update(cx, |g, cx| {
                        g.open = open;
                        cx.notify();
                    })
                }),
                cx,
            ),
            wide("Folded", w, section(n.next(), "Sound").first().open(false), cx),
            wide("Under the pointer", w, section(n.next(), "Sound").first().open(false).shown(Shown::Hover), cx),
            wide("Focus by key", w, section(n.next(), "Sound").first().open(false).shown(Shown::Focus), cx),
        ];
        let thumb = |cx: &App| div().w(s.w_list_thumb).h(s.h_list_thumb).rounded(px(2.)).overflow_hidden().child(picture(cx));
        let mut list = wide_states(n, w, cx, |id, state, off| list_row(id, "Gulls over the pier").fact("0:14").shown(state).disabled(off));
        list.push(wide("Chosen", w, list_row(n.next(), "Gulls over the pier").fact("0:14").chosen(true), cx));
        list.push(wide("Chosen, under the pointer", w, list_row(n.next(), "Gulls over the pier").fact("0:14").chosen(true).shown(Shown::Hover), cx));
        list.push(wide("The file is missing", w, list_row(n.next(), "Gulls over the pier").fact("0:14").missing(true), cx));
        list.push(wide("With an icon", w, list_row(n.next(), "Rain on the roof").icon("music").fact("1:02"), cx));
        list.push(wide("With a small picture", w, list_row(n.next(), "Boat, wide").picture(thumb(cx)).fact("0:31"), cx));
        let cards = vec![
            wide("Rest", 148., card(n.next(), picture(cx), "Boat, wide").fact("0:31"), cx),
            wide("Under the pointer", 148., card(n.next(), picture(cx), "Boat, wide").fact("0:31").shown(Shown::Hover), cx),
            wide("Chosen", 148., card(n.next(), picture(cx), "Boat, wide").fact("0:31").chosen(true), cx),
            wide("Focus by key", 148., card(n.next(), picture(cx), "Boat, wide").fact("0:31").shown(Shown::Focus), cx),
            wide("The file is missing", 148., card(n.next(), picture(cx), "Boat, wide").fact("0:31").missing(true), cx),
            wide("A name of two lines", 148., card(n.next(), picture(cx), "Harbour at dawn, the long take from the pier").two_lines(), cx),
        ];
        let chips = vec![sample("Chip", chip("Note at 00:19:47:00", cx), cx), sample("Chip", chip("Spices, bowl", cx), cx)];
        part("Rows, sections, lists, cards, chips", "4.4", cx)
            .child(line("Property row", property, cx))
            .child(line("Section", sections, cx))
            .child(line("List row", list, cx))
            .child(line("Card", cards, cx))
            .child(line("Chip", chips, cx))
    }

    fn switches(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let (me, also) = (cx.entity(), cx.entity());
        let mut off = states(n, cx, |id, state, off| toggle(id, false).shown(state).disabled(off));
        off.remove(2);
        let mut on = states(n, cx, |id, state, off| toggle(id, true).shown(state).disabled(off));
        on.remove(2);
        on.push(sample(
            "Live",
            toggle(n.next(), self.on).label("Snap").on_change(move |v, _, cx| {
                me.update(cx, |g, cx| {
                    g.on = v;
                    cx.notify();
                })
            }),
            cx,
        ));
        let mut clear = states(n, cx, |id, state, off| checkbox(id, false, "Boat, wide", |_, _, _| {}, cx).shown(state).disabled(off));
        clear.remove(2);
        let mut checked = states(n, cx, |id, state, off| checkbox(id, true, "Boat, wide", |_, _, _| {}, cx).shown(state).disabled(off));
        checked.remove(2);
        checked.push(sample(
            "Live",
            checkbox(
                n.next(),
                self.picked,
                "Gulls over the pier",
                move |v, _, cx| {
                    also.update(cx, |g, cx| {
                        g.picked = v;
                        cx.notify();
                    })
                },
                cx,
            ),
            cx,
        ));
        part("Switch and checkbox", "4.7", cx)
            .child(line("Switch, off", off, cx))
            .child(line("Switch, on", on, cx))
            .child(line("Checkbox", clear, cx))
            .child(line("Checkbox, checked", checked, cx))
    }

    fn sliders(&self, n: &mut Ids, cx: &mut Context<Self>) -> Div {
        let (me, also) = (cx.entity(), cx.entity());
        let mut all = wide_states(n, 160., cx, |id, state, off| slider(id, 0.4, 0., 1.).shown(state).disabled(off));
        all.remove(2);
        all.push(wide(
            "Live",
            160.,
            slider(n.next(), self.level, 0., 1.).default(0.6).on_change(move |v, _, _, cx| {
                me.update(cx, |g, cx| {
                    g.level = v;
                    cx.notify();
                })
            }),
            cx,
        ));
        let colour = self.colour;
        let mut colours = wide_states(n, 132., cx, |id, state, off| color_field(id, colour, |_, _, _, _| {}).solid().shown(state).disabled(off));
        colours.push(wide("See-through", 132., color_field(n.next(), [0.2, 0.5, 0.9, 0.5], |_, _, _, _| {}), cx));
        colours.push(wide(
            "Live: opens the popover",
            132.,
            color_field(n.next(), colour, move |c, _, _, cx| {
                also.update(cx, |g, cx| {
                    g.colour = c;
                    cx.notify();
                })
            }),
            cx,
        ));
        part("Slider and colour field", "4.16 and 4.17", cx).child(line("Slider", all, cx)).child(line("Colour field", colours, cx))
    }

    fn sheets(&self, n: &mut Ids, cx: &App) -> Div {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let pop = panel_box(cx)
            .w(px(220.))
            .border(BW)
            .border_color(t.line2)
            .child(s.body.medium().on(h()).h(s.h_row).px(px(8.)).child("History"))
            .child(list_row(n.next(), "Split a clip").chosen(true).fact("Now"))
            .child(list_row(n.next(), "Move 3 clips"))
            .child(list_row(n.next(), "Project opened"));
        let opens = vec![
            sample(
                "Opens a sheet",
                button(n.next(), "Ask").on_click(|_, window, cx| {
                    dialog("Export the film", "Harbour, 5:02. About 310 MB.", vec![answer("Cancel", Look::Soft, nothing), answer("Export", Look::Primary, nothing)], window, cx)
                }),
                cx,
            ),
            sample("Shows a message", button(n.next(), "Say").on_click(|_, _, cx| toast_with(Tone::Info, "3 clips moved to the track Voice.", "Undo", nothing, cx)), cx),
            sample("Shows a failure", button(n.next(), "Fail").on_click(|_, _, cx| toast(Tone::Bad, "The file could not be read: gulls.mov is on a disk that is gone.", cx)), cx),
        ];
        part("Popover and sheet", "4.9", cx)
            .child(line(
                "The window behind is not dimmed",
                vec![sample("Sheet: Cancel, then the main action with its key", self.sheet.clone(), cx), sample("Sheet that deletes for good", self.delete.clone(), cx), sample("Popover", pop, cx)],
                cx,
            ))
            .child(line("Live", opens, cx))
    }

    fn heads(&self, n: &mut Ids, cx: &App) -> Div {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let head = |state: Shown, n: &mut Ids| {
            div().w(px(620.)).border(BW).border_color(t.line).child(
                tool_head("Colour")
                    .about("Boat, wide")
                    .choices(segmented(n.next(), vec![choice("Wheels"), choice("Curves")], 0, |_, _, _| {}))
                    .fact(s.label.on(div()).text_color(t.faint).child("2 of 14"))
                    .on_back(nothing)
                    .shown(state),
            )
        };
        part("Tool head", "4.10", cx).child(line(
            "The first row of a tool",
            vec![sample("Rest", head(Shown::Rest, n), cx), sample("The way back under the pointer", head(Shown::Hover, n), cx), sample("The way back with the focus", head(Shown::Focus, n), cx)],
            cx,
        ))
    }

    fn messages(&self, n: &mut Ids, cx: &App) -> Div {
        let act = |n: &mut Ids| Some(button(n.next(), "Undo").into_any_element());
        let close = |n: &mut Ids| Some(icon_button(n.next(), "x").tip("Close").into_any_element());
        part("Message", "4.12", cx).child(line(
            "One line, one act",
            vec![
                sample("What happened", toast_box("Look saved as Dry gold.", false, None, None, cx), cx),
                sample("With its act", toast_box("3 clips moved to the track Voice.", false, act(n), None, cx), cx),
                sample("Something failed: it stays", toast_box("The file could not be read: gulls.mov is on a disk that is gone.", true, None, close(n), cx), cx),
            ],
            cx,
        ))
    }

    fn places(&self, n: &mut Ids, cx: &App) -> Div {
        let t = *Theme::get(cx);
        let boxed = |el: Div| div().w(px(300.)).h(px(120.)).border(BW).border_color(t.line).child(el);
        let fill = Some(button(n.next(), "Add footage").into_any_element());
        part("Empty place and busy mark", "4.13 and 4.14", cx)
            .child(line(
                "Empty place",
                vec![
                    sample("One line", boxed(placeholder("No looks of your own yet. Save one from Colour.", None, cx)), cx),
                    sample("With one button", boxed(placeholder("No footage yet.", fill, cx)), cx),
                    wide("A place to drop", 300., drop_place("Drop footage here", false, cx), cx),
                    wide("With something over it", 300., drop_place("Drop footage here", true, cx), cx),
                ],
                cx,
            ))
            .child(line(
                "Busy",
                vec![
                    sample("The mark", busy(cx), cx),
                    sample("With its name and share", busy_line("Finding scenes", Some(0.42), cx), cx),
                    sample("Share not known yet", busy_line("Reading the footage", None, cx), cx),
                    wide("A share as a line", 200., progress(Some(0.42), t.dim, cx), cx),
                    wide("Not known yet", 200., progress(None, t.dim, cx), cx),
                    sample("A button that is busy", button(n.next(), "Export").busy(true), cx),
                ],
                cx,
            ))
    }

    fn scrolling(&self, n: &mut Ids, cx: &App) -> Div {
        let t = *Theme::get(cx);
        let names = ["Boat, wide", "Gulls over the pier", "Rain on the roof", "Harbour at dawn", "Nets, close", "Fish market", "Lighthouse", "Ropes"];
        let rows: Vec<AnyElement> = (0..24).map(|i| list_row(n.next(), names[i % names.len()]).fact(format!("0:{:02}", 7 + i * 3)).into_any_element()).collect();
        let area = div().w(px(280.)).h(px(180.)).border(BW).border_color(t.line).child(scroll_area("gallery-list").track(&self.list).on(t.bg).child(v().px(px(4.)).children(rows)));
        part("Scrolling", "4.15", cx).child(line("A list", vec![sample("The bar shows while it scrolls or the pointer is over it; content fades under an edge", area, cx)], cx))
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let mut n = Ids::default();
        let parts: Vec<Div> = vec![
            self.buttons(&mut n, cx),
            self.keys(cx),
            self.segments(&mut n, cx),
            self.side(&mut n, cx),
            self.menus(&mut n, cx),
            self.fields(cx),
            self.numbers(&mut n, cx),
            self.rows(&mut n, cx),
            self.switches(&mut n, cx),
            self.sliders(&mut n, cx),
            self.sheets(&mut n, cx),
            self.heads(&mut n, cx),
            self.messages(&mut n, cx),
            self.places(&mut n, cx),
            self.scrolling(&mut n, cx),
        ];
        let head = h()
            .flex_none()
            .h(s.h_bar)
            .px(px(24.))
            .gap(px(12.))
            .border_b(BW)
            .border_color(t.line)
            .child(s.title.on(div()).child("Controls"))
            .child(s.label.on(div()).text_color(t.dim).child(if s.small { "Every shared control in every state, small set" } else { "Every shared control in every state" }))
            .child(spacer())
            .child(button("close-gallery", "Close").key("Esc").on_click(|_, _, cx| show_page(None, cx)));
        let focus = self.focus.clone();
        s.body
            .on(v())
            .track_focus(&self.focus)
            .on_key_down(move |e: &gpui::KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" && focus.is_focused(window) {
                    show_page(None, cx);
                }
            })
            .size_full()
            .bg(t.bg)
            .text_color(t.text)
            .child(head)
            .child(div().flex_1().min_h_0().child(scroll_area("gallery").track(&self.page).on(t.bg).child(v().p(px(24.)).gap(px(36.)).children(parts))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sample_menu_has_every_kind_of_row() {
        let rows = menu_rows();
        assert!(rows.iter().any(|r| matches!(r, Item::Line)));
        assert!(rows.iter().any(|r| matches!(r, Item::Heading(_))));
        assert!(rows.iter().any(|r| matches!(r, Item::Submenu { .. })));
        assert!(rows.iter().any(|r| matches!(r, Item::Action(_))));
    }

    #[test]
    fn a_side_has_seven_tabs_with_icons_that_exist() {
        let tabs = ["photo-video", "typography", "effects", "waveform", "subtitles", "color-swatch", "flag"];
        assert_eq!(tabs_of_a_side().len(), tabs.len());
        for name in tabs.iter().chain(&["menu", "busy-ring", "busy-arc", "scissors", "magnet", "player-play", "list", "layout-grid", "music", "x"]) {
            assert!(crate::assets::Assets::get(&format!("icons/{name}.svg")).is_some(), "no icon called {name}");
        }
    }
}
