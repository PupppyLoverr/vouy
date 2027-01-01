use std::path::Path;

use serde_json::json;

use crate::app::{Cmd, CrewStyle, Cx, Event, How, Mode, Route, Screen, Source, Style, Theme, Wall};
use crate::kit::{self, Look, Tab};
use crate::ui::{Color, Drag, Fit, Node, Phase, Role, black, center, col, div, hex, icon, image, input, row, space, text, white};

use super::Seen;
use super::side::Crew;
use crate::screens::knows::sheets::Choose;

pub const DOTS: [(&str, u32); 4] = [("blue", 0x6f8cff), ("critic", 0xe4e8ff), ("scout", 0xff9a5c), ("tester", 0x7fe0a0)];
pub const ACCENTS: [(&str, u32); 6] = [("Blue", 0x7aa2ff), ("White", 0xffffff), ("Green", 0x5bd08a), ("Orange", 0xff9a4d), ("Pink", 0xff8fb8), ("Violet", 0xa78bfa)];
pub const BUBBLES: [(&str, u32); 6] = [("Grey", 0x3a3a3e), ("Blue", 0x2a45c4), ("Green", 0x174a33), ("Brown", 0x53331c), ("Plum", 0x4a2040), ("Violet", 0x352a66)];
const MODES: [(&str, &str); 3] = [("system", "Same as phone"), ("light", "Light"), ("dark", "Dark")];
const CREW: [&str; 6] = ["scout", "maker", "critic", "tester", "writer", "keeper"];

fn title_bar(cx: &Cx, right: Option<Node>) -> Node {
    let t = &cx.t;
    row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").child(kit::back(t)).child(space()).kids(right)
}

fn swatch(t: &Theme, color: Color, size: f32, on: bool, label: &str) -> Node {
    let base = div().size(size).round(size / 2.).shrink0().role(Role::Button).say(label).picked(on);
    let (ring, edge) = if t.dark { (white(1.), 0.) } else { (t.text, 1.) };
    let edged = |n: Node| n.when(edge > 0., |n| n.border(edge, black(0.1)));
    if on { base.bg(ring).child(div().abs().inset(2.).round(size / 2.).bg(t.fill)).child(edged(div().abs().inset(4.).round(size / 2.).bg(color))) } else { edged(base.bg(color)) }
}

fn wheel() -> String {
    const STOPS: [[f32; 3]; 6] = [[255., 102., 102.], [255., 221., 102.], [102., 221., 136.], [102., 204., 255.], [170., 119., 255.], [255., 102., 102.]];
    const STEPS: usize = 60;
    let spot = |i: f32| {
        let a = i / STEPS as f32 * std::f32::consts::TAU;
        format!("{:.3} {:.3}", 18. + 20. * a.sin(), 18. - 20. * a.cos())
    };
    let parts: String = (0..STEPS)
        .map(|i| {
            let at = (i as f32 + 0.5) / STEPS as f32 * 5.;
            let (n, f) = (at as usize, at.fract());
            let [r, g, b] = [0, 1, 2].map(|c| (STOPS[n][c] + (STOPS[n + 1][c] - STOPS[n][c]) * f).round() as u8);
            let end = if i + 1 == STEPS { STEPS as f32 } else { i as f32 + 1.6 };
            format!("<path fill=\"#{r:02x}{g:02x}{b:02x}\" d=\"M18 18L{}L{}Z\"/>", spot(i as f32), spot(end))
        })
        .collect();
    format!("<svg viewBox=\"0 0 36 36\">{parts}</svg>")
}

fn own(size: f32, on: bool) -> Node {
    let id = crate::ui::shape::made("swatch-own", wheel);
    div().size(size).shrink0().round(size / 2.).clip().role(Role::Button).say("Pick your own").picked(on).child(crate::ui::picture(id, size, size))
}

pub fn slider<S: Screen>(t: &Theme, label: &str, at: f32, key: &str, set: impl Fn(&mut Cx, f32) + Send + Sync + 'static) -> Node {
    let at = at.clamp(0., 1.);
    div()
        .h(28.)
        .key(key)
        .role(Role::Slider)
        .say(label)
        .value(format!("{}%", (at * 100.).round()))
        .child(div().abs().left(0.).right(0.).top(11.).h(6.).round(3.).bg(if t.dark { white(0.18) } else { crate::ui::black(0.12) }))
        .child(div().abs().left(0.).top(11.).h(6.).w(17.).round(3.).bg(t.text))
        .child(
            div()
                .abs()
                .left(14.)
                .right(14.)
                .top(0.)
                .h(28.)
                .child(div().abs().left(0.).top(11.).h(6.).w_pct(at).bg(t.text))
                .child(div().abs().left_pct(at).top(0.).size(28.).ml(-14.).round(14.).bg(white(1.)).shadow(0., 2., 6., 0., crate::ui::black(0.25))),
        )
        .drag(move |_: &mut S, cx, d: Drag| {
            if d.w > 0. && d.phase != Phase::Cancel {
                set(cx, ((d.x - 14.) / (d.w - 28.).max(1.)).clamp(0., 1.));
            }
        })
}

fn style_set(cx: &mut Cx, f: impl FnOnce(&mut Style)) {
    cx.set_style(f);
}

fn thumb(cx: &Cx, src: Option<String>, label: &str, on: bool, w: f32) -> Node {
    let t = &cx.t;
    let h = (w * 152. / 110.).round();
    let pic = match &src {
        Some(s) => div().h(h).round(16.).clip().bg(t.fill).child(image(s.clone()).inset(0.).fit(Fit::Cover, 0.5, 0.)),
        None => div().h(h).round(16.).bg(if t.dark { hex(0x000000) } else { white(1.) }),
    };
    let ring = div().abs().inset(0.).round(16.);
    let ring = if on { ring.inner(0., 0., 0., 2., t.text) } else { ring.inner(0., 0., 0., 1., if t.dark { white(0.14) } else { crate::ui::black(0.1) }) };
    col().w(w).track(0.).role(Role::Button).say(label).picked(on).child(pic.child(ring)).child(text(label).font(15., 20.).mt(7.).color(if on { t.text } else { t.muted }).text_center().one_line())
}

fn source(name: &str, dark: bool) -> Option<String> {
    match name {
        "plain" => None,
        "vouy" if !dark => Some("asset:wall-vouy-light".into()),
        n => Some(format!("asset:wall-{n}")),
    }
}

pub fn picked_photo(cx: &mut Cx) -> Option<String> {
    let mine = cx.parts.get::<Seen>().clone();
    mine.photo.or_else(|| cx.demo().then(|| "asset:demo-photo".to_string()))
}

pub struct Backdrop;

impl Screen for Backdrop {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let style = cx.style();
        let wall = style.wall.clone();
        let w = ((cx.room.w.min(600.) - 32. - 28.) / 3.).floor();
        let on_named = |n: &str| wall.photo.is_none() && wall.name == n;
        let named = |cx: &Cx, n: &str, label: &str, dim: f32| {
            let name = n.to_string();
            thumb(cx, source(n, cx.t.dark), label, on_named(n), w).does(move |cx| {
                let name = name.clone();
                style_set(cx, |s| {
                    s.wall = Wall { name, dim, ..Wall::default() };
                    if s.chat_wall.is_some() {
                        s.chat_wall = Some(s.wall.clone());
                    }
                });
            })
        };
        let mut tiles = vec![named(cx, "plain", "Plain", 0.), named(cx, "vouy", "Vouy", 0.)];
        if let Some(photo) = picked_photo(cx) {
            let p = photo.clone();
            tiles.push(thumb(cx, Some(photo), "Your photo", wall.photo.is_some(), w).does(move |cx| {
                let p = p.clone();
                if cx.style().wall.photo.as_deref() != Some(&p) {
                    style_set(cx, |s| s.wall = Wall { name: "photo".into(), photo: Some(p.clone()), dim: 0.22, ..Wall::default() });
                    tint_later(cx, p);
                }
                cx.open(Route::Adjust);
            }));
        }
        tiles.push(named(cx, "peaks", "Peaks", 0.44));
        tiles.push(named(cx, "arches", "Arches", 0.44));
        let add = col()
            .w(w)
            .track(0.)
            .role(Role::Button)
            .say("Add a photo")
            .child(center().h((w * 152. / 110.).round()).round(16.).bg(t.fill).child(icon("plus", 24.).color(t.soft)))
            .child(text("Add a photo").font(15., 20.).mt(7.).color(t.muted).text_center().one_line())
            .go(Route::Photo);
        tiles.push(add);
        let grid = row().wrap_kids().gap(14.).px(16.).mt(8.).kids(tiles);
        let chats = style.chat_wall.is_some();
        let dots: Vec<Node> = DOTS
            .iter()
            .map(|(name, c)| {
                let n = name.to_string();
                swatch(&t, hex(*c), 28., style.dots == *name, name).does(move |cx| {
                    let n = n.clone();
                    style_set(cx, |s| s.dots = n);
                })
            })
            .collect();
        let mode = match style.mode {
            Mode::System => 0,
            Mode::Light => 1,
            Mode::Dark => 2,
        };
        let group = kit::grp(
            &t,
            [
                kit::line("Show in chats", "")
                    .right(kit::tog(&t, chats))
                    .node(&t)
                    .switched(|_: &mut Backdrop, cx, on| style_set(cx, |s| s.chat_wall = on.then(|| s.wall.clone()))),
                kit::line("Drifting letters", "").right(kit::tog(&t, style.letters)).node(&t).switched(|_: &mut Backdrop, cx, on| style_set(cx, |s| s.letters = on)),
                kit::line("Colour of the dots", "").right(row().gap(10.).kids(dots)).node(&t),
                kit::line("Light or dark", "").right(kit::val(&t, MODES[mode].1)).node(&t).role(Role::Button).does(move |cx| {
                    let items = MODES.iter().map(|(id, name)| (id.to_string(), name.to_string(), String::new())).collect();
                    let then = |cx: &mut Cx, id: &str| {
                        let mode = match id {
                            "light" => Mode::Light,
                            "dark" => Mode::Dark,
                            _ => Mode::System,
                        };
                        style_set(cx, |s| s.mode = mode);
                    };
                    cx.present(Choose::new("Light or dark", items, MODES[mode].0, then), How::Sheet);
                }),
            ],
        )
        .mt(14.);
        let list = kit::list(cx, "Background", 140., [grid, group]);
        kit::page(cx, list, [title_bar(cx, None), kit::tabs_only(cx, Tab::More)])
    }
}

#[derive(Default)]
pub struct Adjust {
    was: Option<(Wall, Option<Wall>)>,
}

fn blur_words(px: f32) -> String {
    if px < 0.5 { "Off".into() } else { format!("{} px", px.round()) }
}

fn pct(v: f32) -> String {
    if v < 0.005 { "Off".into() } else { format!("{}%", (v * 100.).round()) }
}

impl Screen for Adjust {
    fn open(&mut self, cx: &mut Cx) {
        let s = cx.style();
        self.was = Some((s.wall.clone(), s.chat_wall.clone()));
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Files { files } = event {
            took(cx, files);
        }
    }

    fn night(&self) -> bool {
        true
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = crate::app::DARK;
        let style = cx.style();
        let wall = style.wall.clone();
        let chats = style.chat_wall.is_some();
        let sample = col()
            .abs()
            .left(20.)
            .right(20.)
            .top(cx.room.top + 69.)
            .gap(16.)
            .color(t.text)
            .child(row().pl(76.).child(space()).child(text("can you do the cards too").font(17., 25.).py(11.).px(16.).round(22.).bg(crate::ui::rgba(40, 38, 46, 0.78))))
            .child(text("One change in card.rs does it. I'm on it.").font(17., 26.));
        let cancel = kit::circ(&t, "close", "Cancel").tap(|s: &mut Adjust, cx| {
            if let Some((w, c)) = s.was.take() {
                style_set(cx, |st| {
                    st.wall = w;
                    st.chat_wall = c;
                });
            }
            cx.back();
        });
        let done = kit::glass(center().h(44.).px(17.).text_size(16.).weight(500).color(t.text).role(Role::Button), &t, 22.).child(text("Done")).does(|cx| cx.back());
        let top = row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).child(cancel).child(space()).child(done);
        let bar = |label: &str, value: String, at: f32, key: &str, set: fn(&mut Wall, f32)| {
            col()
                .py(8.)
                .px(18.)
                .child(row().between().items_baseline().font(17., 24.).child(text(label)).child(text(value).text_size(15.).color(t.muted)))
                .child(div().mt(3.).child(slider::<Adjust>(&t, label, at, key, move |cx, v| {
                    style_set(cx, |s| {
                        set(&mut s.wall, v);
                        if s.chat_wall.is_some() {
                            s.chat_wall = Some(s.wall.clone());
                        }
                    })
                })))
        };
        let show_on = if chats { "Every screen" } else { "Home only" };
        let panel = kit::thick(col().abs().left(kit::sheet_side(cx)).right(kit::sheet_side(cx)).bottom(8.).pb(18.).color(t.text), &t, 34.)
            .key("panel")
            .child(div().h(18.))
            .child(bar("Darker", pct(wall.dim), wall.dim, "dim", |w, v| w.dim = (v * 100.).round() / 100.))
            .child(bar("Blur", blur_words(wall.blur), wall.blur / 30., "blur", |w, v| w.blur = (v * 30.).round()))
            .child(bar("Dots", pct(wall.grain), wall.grain, "grain", |w, v| w.grain = (v * 100.).round() / 100.))
            .child(kit::line("Show it on", "").right(kit::val(&t, show_on)).node(&t).role(Role::Button).does(|cx| {
                style_set(cx, |s| s.chat_wall = if s.chat_wall.is_some() { None } else { Some(s.wall.clone()) })
            }))
            .child(
                kit::line("Take colours from it", "Buttons and links match the photo")
                    .right(kit::tog(&t, wall.take))
                    .node(&t)
                    .switched(|_: &mut Adjust, cx, on| {
                        let missing = cx.style().wall.photo.filter(|p| p.starts_with('/') && cx.style().wall.tint.is_none());
                        style_set(cx, |s| {
                            s.wall.take = on;
                            if s.chat_wall.is_some() {
                                s.chat_wall = Some(s.wall.clone());
                            }
                        });
                        if let Some(p) = missing {
                            tint_later(cx, p);
                        }
                    }),
            )
            .child(
                row()
                    .pad(12., 18., 0., 18.)
                    .gap(8.)
                    .track(0.)
                    .child(kit::bt(&t, "Another photo", Look::Fill).bg(white(0.12)).does(|cx| cx.cmd(Cmd::Pick { source: Source::Photos, many: false })))
                    .child(kit::bt(&t, "Take a photo", Look::Fill).bg(white(0.12)).does(|cx| cx.cmd(Cmd::Pick { source: Source::Camera, many: false }))),
            );
        div().bg(t.bg).kids(kit::wall(cx, &wall)).kids(super::main::grain(&wall)).child(sample).child(top).child(panel)
    }
}

fn took(cx: &mut Cx, files: &[crate::app::Picked]) -> bool {
    let Some(f) = files.iter().find(|f| f.mime.starts_with("image/")) else {
        if !files.is_empty() {
            cx.sorry("That isn't a photo.");
        }
        return false;
    };
    let ext = Path::new(&f.name).extension().and_then(|e| e.to_str()).filter(|e| e.len() <= 5).unwrap_or("jpg").to_lowercase();
    let at = cx.now();
    let dir = cx.data.join("walls");
    let dest = dir.join(format!("wall-{at}.{ext}"));
    if let Err(why) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&f.path, &dest)) {
        cx.sorry(format!("Vouy couldn't keep that photo: {why}"));
        return false;
    }
    let path = dest.to_string_lossy().to_string();
    let old = cx.parts.get::<Seen>().photo.clone();
    cx.parts.set::<Seen>(|s| s.photo = Some(path.clone()));
    if let Some(old) = old.filter(|o| o.starts_with('/') && *o != path) {
        let _ = std::fs::remove_file(old);
    }
    style_set(cx, |s| {
        s.wall = Wall { name: "photo".into(), photo: Some(path.clone()), dim: 0.22, ..Wall::default() };
        if s.chat_wall.is_some() {
            s.chat_wall = Some(s.wall.clone());
        }
    });
    tint_later(cx, path);
    true
}

pub struct Photo;

impl Screen for Photo {
    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Files { files } = event
            && took(cx, files)
        {
            cx.swap(Route::Adjust);
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let body = col()
            .px(24.)
            .gap(10.)
            .child(text("Pick a photo for the background. It stays on this phone.").font(16., 23.).color(t.muted).pb(12.))
            .child(row().child(kit::bt(&t, "Choose from your photos", Look::Main).does(|cx| cx.cmd(Cmd::Pick { source: Source::Photos, many: false }))))
            .child(row().child(kit::bt(&t, "Take a photo", Look::Fill).does(|cx| cx.cmd(Cmd::Pick { source: Source::Camera, many: false }))));
        let list = kit::list(cx, "Add a photo", 140., [body]);
        kit::page(cx, list, [title_bar(cx, None)])
    }
}

pub struct Colour;

struct OwnColour {
    bubble: bool,
    text: String,
    wrong: bool,
}

fn read_hex(s: &str) -> Option<u32> {
    let s = s.trim().trim_start_matches('#');
    (s.len() == 6).then(|| u32::from_str_radix(s, 16).ok()).flatten()
}

impl Screen for OwnColour {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = input(self.text.clone(), "#7aa2ff")
            .h(52.)
            .px(16.)
            .bg(t.fill2)
            .round(14.)
            .text_size(17.)
            .key("hex")
            .focus_now(true)
            .typed(|s: &mut OwnColour, _cx, text| {
                s.text = text.into();
                s.wrong = false;
            })
            .submit(|s: &mut OwnColour, cx| s.save(cx));
        let note = if self.wrong { text("Use six hex digits, like #7aa2ff.").color(t.bad) } else { text("Six hex digits, like #7aa2ff.").color(t.muted) };
        let preview = read_hex(&self.text).map(|c| div().size(36.).round(18.).bg(hex(c)));
        kit::sheet(
            cx,
            if self.bubble { "Your own message colour" } else { "Your own accent" },
            None,
            [
                row().px(18.).gap(12.).child(field.flex1()).kids(preview),
                note.font(15., 21.).px(18.).pt(10.),
                row().px(18.).pt(18.).child(kit::bt(&t, "Use it", Look::Main).tap(|s: &mut OwnColour, cx| s.save(cx))),
            ],
        )
    }
}

impl OwnColour {
    fn save(&mut self, cx: &mut Cx) {
        let Some(c) = read_hex(&self.text) else {
            self.wrong = true;
            return;
        };
        let bubble = self.bubble;
        style_set(cx, |s| {
            if bubble {
                s.bubble = Some(c);
            } else {
                s.accent = Some(c);
            }
        });
        cx.back();
    }
}

fn swatches(t: &Theme, all: &[(&str, u32)], now: Option<u32>, bubble: bool) -> (String, Node) {
    let picked = now.unwrap_or(all[0].1);
    let mut name = "Your own".to_string();
    let mut kids: Vec<Node> = all
        .iter()
        .map(|(n, c)| {
            let on = *c == picked;
            if on {
                name = n.to_string();
            }
            let c = *c;
            let first = c == all[0].1;
            swatch(t, hex(c), 36., on, n).does(move |cx| {
                style_set(cx, |s| {
                    let v = if first { None } else { Some(c) };
                    if bubble { s.bubble = v } else { s.accent = v }
                })
            })
        })
        .collect();
    let mine = !all.iter().any(|(_, c)| *c == picked);
    kids.push(own(36., mine).does(move |cx| {
        let s = cx.style();
        let now = if bubble { s.bubble } else { s.accent };
        let text = now.map(|c| format!("#{c:06x}")).unwrap_or_default();
        cx.present(OwnColour { bubble, text, wrong: false }, crate::app::How::Sheet);
    }));
    (name, row().between().mt(12.).kids(kids))
}

impl Screen for Colour {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let style = cx.style();
        let reading = cx.reading();
        let (accent, a_row) = swatches(&t, &ACCENTS, style.accent, false);
        let (bubble, b_row) = swatches(&t, &BUBBLES, style.bubble, true);
        let pick = |label: &str, value: String, sw: Node| {
            col().pad(12., 18., 16., 18.).child(row().between().items_baseline().font(17., 24.).child(text(label)).child(text(value).text_size(15.).color(t.muted))).child(sw)
        };
        let first = kit::grp(&t, [pick("Accent", accent, a_row), pick("Your messages", bubble, b_row)]).mt(8.);
        let size = row()
            .h(54.)
            .gap(16.)
            .px(18.)
            .child(text("A").text_size(14.))
            .child(div().flex1().child(slider::<Colour>(&t, "Text size", ((style.scale - 0.8) / 0.4).clamp(0., 1.), "size", |cx, v| {
                style_set(cx, |s| s.scale = 0.8 + (v * 8.).round() / 8. * 0.4)
            })))
            .child(text("A").text_size(23.));
        let second = kit::grp(
            &t,
            [
                text("The button now springs when you press it.").font(17. * reading, 26. * reading).keep_size().py(14.).px(18.),
                size,
                kit::line("Font", "").right(kit::val(&t, if style.mono { "Geist Mono" } else { "Geist" })).node(&t).role(Role::Button).does(move |cx| {
                    let fonts = vec![("geist".to_string(), "Geist".to_string()), ("mono".to_string(), "Geist Mono".to_string())];
                    let on = if cx.style().mono { "mono" } else { "geist" };
                    crate::screens::settings::choose(cx, "Font", fonts, on, |cx, id| style_set(cx, |s| s.mono = id == "mono"));
                }),
            ],
        )
        .mt(14.);
        let third = kit::grp(
            &t,
            [
                kit::line("Less motion", "").right(kit::tog(&t, style.less_motion)).node(&t).switched(|_: &mut Colour, cx, on| style_set(cx, |s| s.less_motion = on)),
                kit::line("Less glass", "Solid buttons, easier to read")
                    .right(kit::tog(&t, style.solid))
                    .node(&t)
                    .switched(|_: &mut Colour, cx, on| style_set(cx, |s| s.solid = on)),
            ],
        )
        .mt(14.);
        let list = kit::list(cx, "Colours and text", 140., [first, second, third]);
        kit::page(cx, list, [title_bar(cx, None), kit::tabs_only(cx, Tab::More)])
    }
}

pub struct CrewLook;

fn character(cx: &Cx, id: &str, size: f32) -> Node {
    image(format!("asset:crew-{id}")).size(size).shrink0().round(size / 2.).bg(kit::crew_back(id, cx.t.dark))
}

impl Screen for CrewLook {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let style = cx.style();
        let card = |cx: &Cx, on: bool, head: &str, sub: &str, heads: Vec<Node>, pick: CrewStyle| {
            col()
                .pad(16., 18., 18., 18.)
                .track(0.)
                .round(16.)
                .bg(t.fill)
                .when(on, |n| n.inner(0., 0., 0., 2., t.text))
                .role(Role::Button)
                .picked(on)
                .child(text(head).font(17., 23.).weight(600))
                .child(text(sub).font(15., 21.).color(cx.t.muted))
                .child(row().between().mt(16.).kids(heads))
                .does(move |cx| style_set(cx, |s| s.crew = pick))
        };
        let size = ((cx.room.w.min(600.) - 68. - 20.) / 6.).clamp(30., 46.).floor();
        let chars: Vec<Node> = CREW.iter().map(|id| character(cx, id, size)).collect();
        let flats: Vec<Node> = CREW.iter().map(|id| kit::flat_head(id, size)).collect();
        let cards = col()
            .mt(8.)
            .px(16.)
            .gap(14.)
            .child(card(cx, style.crew == CrewStyle::Characters, "Characters", "The same ones as on your computer", chars, CrewStyle::Characters))
            .child(card(cx, style.crew == CrewStyle::Simple, "Simple", "Flat faces, easier to tell apart when small", flats, CrewStyle::Simple));
        let mates = cx.get::<Crew>("crew.list", json!({})).data;
        let first = mates.as_ref().map(|c| c.mates.iter().all(|m| m.first));
        let ids: Vec<String> = mates.map(|c| c.mates.iter().map(|m| m.id.clone()).collect()).unwrap_or_default();
        let write_first = kit::line("Let them write to you first", "").right(kit::tog(&t, first.unwrap_or(true))).node(&t).switched(move |_: &mut CrewLook, cx, on| {
            cx.guess("crew.list", &json!({}), |v| {
                if let Some(all) = v.get_mut("mates").and_then(|m| m.as_array_mut()) {
                    all.iter_mut().for_each(|m| m["first"] = json!(on));
                }
            });
            for id in &ids {
                cx.save("crew.edit", json!({"mate": id, "first": on}));
            }
        });
        let group = kit::grp(
            &t,
            [
                kit::line("Move while they work", "").right(kit::tog(&t, style.crew_move)).node(&t).switched(|_: &mut CrewLook, cx, on| style_set(cx, |s| s.crew_move = on)),
                kit::line("Colour the dots in their chats", "").right(kit::tog(&t, style.crew_dots)).node(&t).switched(|_: &mut CrewLook, cx, on| style_set(cx, |s| s.crew_dots = on)),
                write_first,
            ],
        )
        .mt(14.);
        let list = kit::list(cx, "Crew", 140., [cards, group]);
        kit::page(cx, list, [title_bar(cx, None), kit::tabs_only(cx, Tab::More)])
    }
}

fn tint_later(app: &mut crate::app::App, path: String) {
    let file = path.clone();
    let work = async move { tokio::task::spawn_blocking(move || super::tint::of_file(Path::new(&file))).await.ok().flatten() };
    app.spawn(work, move |app, tint| {
        if tint.is_some() {
            app.set_style(|s| {
                for w in std::iter::once(&mut s.wall).chain(s.chat_wall.as_mut()) {
                    if w.photo.as_deref() == Some(path.as_str()) {
                        w.tint = tint;
                    }
                }
            });
        }
    });
}

fn moved(app: &crate::app::App, path: &str) -> Option<String> {
    let from = Path::new(path);
    if !from.starts_with(&app.cache) || !from.is_file() {
        return None;
    }
    let dir = app.data.join("walls");
    let to = dir.join(from.file_name()?);
    std::fs::create_dir_all(&dir).ok()?;
    if std::fs::rename(from, &to).is_err() {
        std::fs::copy(from, &to).ok()?;
        let _ = std::fs::remove_file(from);
    }
    Some(to.to_string_lossy().to_string())
}

pub fn keep_walls(app: &mut crate::app::App) {
    let Some(old) = app.parts.get::<Seen>().photo.clone() else { return };
    let Some(new) = moved(app, &old) else { return };
    app.parts.set::<Seen>(|s| s.photo = Some(new.clone()));
    app.set_style(|s| {
        for w in std::iter::once(&mut s.wall).chain(s.chat_wall.as_mut()) {
            if w.photo.as_deref() == Some(old.as_str()) {
                w.photo = Some(new.clone());
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_hex_colours() {
        assert_eq!(read_hex("#7aa2ff"), Some(0x7aa2ff));
        assert_eq!(read_hex(" 0A0B0C "), Some(0x0a0b0c));
        assert_eq!(read_hex("#fff"), None);
        assert_eq!(read_hex("zzzzzz"), None);
        assert_eq!(pct(0.22), "22%");
        assert_eq!(pct(0.), "Off");
        assert_eq!(blur_words(12.4), "12 px");
    }
}
