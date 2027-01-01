use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::Arc;

use taffy::prelude::*;
use taffy::{TaffyTree, compute_leaf_layout};

use super::node::{Act, Font, InputSpec, Inside, Later, Node, On, ScrollSpec, Stack};
use super::out::{Axis, Chip, Color, Face, Ink, Item, Kind, Look, Role, Run, Shape, SwipeView, act, white};
use super::shape;
use super::text::{Align, Para, Piece, Shaper, Wrap};

const AHEAD: f32 = 900.;
const TALL: f32 = 1200.;
const BAND: f32 = 600.;
const GUESS: f32 = 64.;

#[derive(Default, Clone, Copy)]
struct Mix(u64);

impl Mix {
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
}

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..part.len()].copy_from_slice(part);
            self.add(u64::from_le_bytes(word));
        }
    }

    fn write_u8(&mut self, n: u8) {
        self.add(n.into());
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}

fn unsaid(label: &str, says: &[String]) -> String {
    says.iter().map(|s| s.trim()).filter(|s| !s.is_empty() && !label.contains(s)).collect::<Vec<_>>().join(", ")
}

type Ids<T> = HashMap<u64, T, BuildHasherDefault<Mix>>;

#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Enum)]
pub enum Ease {
    #[default]
    None,
    Quick,
    Spring,
    Keyboard,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Nudge {
    pub id: u64,
    pub by: f32,
}

#[derive(Clone, Debug, Default, uniffi::Record)]
pub struct Patch {
    pub order: Option<Vec<u64>>,
    pub put: Vec<Item>,
    pub gone: Vec<u64>,
    pub shapes: Vec<Shape>,
    pub nudges: Vec<Nudge>,
    pub ease: Ease,
}

type Acts = Vec<(On, Act)>;

struct Kept {
    rev: u64,
    wide: f32,
    high: f32,
    items: Vec<Arc<Item>>,
    acts: Vec<(u64, Acts)>,
    says: Vec<String>,
    bands: Vec<(usize, f32, f32)>,
    whole: HashMap<u64, Arc<str>>,
    used: bool,
}

impl Kept {
    fn pour(&self, view: View, y: f32, out: &mut Sheet) {
        out.acts.extend(self.acts.iter().cloned());
        out.says.extend(self.says.iter().cloned());
        let Some((from, high, more)) = view.window.filter(|_| !self.bands.is_empty()) else {
            out.whole.extend(self.whole.iter().map(|(id, words)| (*id, words.clone())));
            return out.items.extend(self.items.iter().cloned());
        };
        let far = |top: f32, h: f32| y + top + h < from - more || y + top > from + high + more;
        let mut bands = self.bands.iter().peekable();
        for (n, item) in self.items.iter().enumerate() {
            if let Some((_, top, h)) = bands.next_if(|b| b.0 == n)
                && far(*top, *h)
            {
                continue;
            }
            let mut item = item.clone();
            if let Some(words) = self.whole.get(&item.parent)
                && let Kind::Text { copy, .. } = &mut Arc::make_mut(&mut item).kind
            {
                copy.push_str(words);
            }
            out.items.push(item);
        }
    }
}

fn banded(items: &[Arc<Item>]) -> Vec<(usize, f32, f32)> {
    let mut tops: HashMap<u64, Option<f32>> = HashMap::new();
    let (mut out, mut last, mut n) = (Vec::new(), 0, 0u32);
    for (i, item) in items.iter().enumerate() {
        let top = tops.get(&item.parent).copied().unwrap_or(Some(0.)).map(|t| t + item.y);
        let down = matches!(item.kind, Kind::Scroll { axis, .. } if axis != Axis::Across);
        tops.insert(item.id, top.filter(|_| !down));
        n = if item.parent == last { n + 1 } else { 0 };
        last = item.parent;
        if matches!(item.kind, Kind::Text { .. })
            && item.id == step(item.parent, (2u8, n))
            && let Some(top) = top
        {
            out.push((i, top, item.h));
        }
    }
    out
}

#[derive(Default)]
struct Rolled {
    at: f32,
    drawn: f32,
    ch: f32,
    h: f32,
    moved: bool,
    follow: bool,
    anchor: Option<(u64, f32)>,
}

#[derive(Default)]
pub struct Canvas {
    items: Ids<Arc<Item>>,
    order: Vec<u64>,
    acts: Ids<Acts>,
    kept: Ids<Kept>,
    rolls: Ids<Rolled>,
    guesses: Ids<f32>,
    epoch: u64,
}

enum Leaf {
    Text(Box<Para>),
    Later(u64, Later, Font),
    Stack(u64, Stack, Font),
    Fixed,
}

struct Plan<'a> {
    node: &'a Node,
    id: NodeId,
    path: u64,
    font: Font,
    kids: Vec<Plan<'a>>,
    words: bool,
}

struct Pen<'c> {
    shaper: &'c mut Shaper,
    kept: &'c mut Ids<Kept>,
    rolls: &'c mut Ids<Rolled>,
    nudges: Vec<Nudge>,
    epoch: u64,
    guesses: &'c mut Ids<f32>,
    grew: bool,
}

#[derive(Default)]
struct Sheet {
    items: Vec<Arc<Item>>,
    acts: Vec<(u64, Acts)>,
    says: Vec<String>,
    whole: HashMap<u64, Arc<str>>,
}

#[derive(Clone, Copy)]
struct View {
    parent: u64,
    x: f32,
    y: f32,
    window: Option<(f32, f32, f32)>,
    roll: u64,
    down: f32,
}

fn step(parent: u64, by: impl Hash) -> u64 {
    let mut h = Mix::default();
    (parent, by).hash(&mut h);
    h.finish() | 1
}

fn neat(v: f32) -> f32 {
    (v * 64.).round() / 64.
}

pub fn base_font(color: Color) -> Font {
    Font {
        size: Some(16.),
        line: Some(24.),
        track: Some(-0.16),
        weight: Some(400),
        mono: Some(false),
        color: Some(color),
        align: Some(Align::Left),
        wrap: Some(Wrap::Pretty),
        tabular: Some(false),
        italic: Some(false),
        grow: None,
        bold: None,
    }
}

fn ink(f: &Font) -> Ink {
    Ink {
        face: f.face(),
        size: f.size.unwrap_or(16.),
        track: f.track.unwrap_or(0.),
        color: f.color.unwrap_or(white(1.)),
        italic: f.italic.unwrap_or(false),
        under: false,
        strike: false,
        tabular: f.tabular.unwrap_or(false),
    }
}

fn input_para(shaper: &mut Shaper, spec: &InputSpec, font: &Font) -> Para {
    let shown = if spec.text.is_empty() { &spec.hint } else { &spec.text };
    let mut words = if shown.is_empty() { "\u{200b}".to_string() } else { shown.clone() };
    if words.ends_with('\n') {
        words.push('\u{200b}');
    }
    let wrap = if spec.multi { Wrap::Plain } else { Wrap::Never };
    let most = if spec.multi { spec.most.max(1) } else { 1 };
    shaper.para(vec![Piece { text: words, ink: ink(font), back: None }], font.line.unwrap_or(24.), Align::Left, wrap, most)
}

fn roomy(style: &Style, font: &Font, words: bool) -> Style {
    let mut style = style.clone();
    if words
        && font.grow.is_some_and(|k| k > 1.)
        && style.overflow.y == taffy::style::Overflow::Visible
        && let Some(h) = style.size.height.into_option()
    {
        let least = match style.min_size.height.expand() {
            taffy::style::ExpandedLengthPercentageAuto::Length(m) => m,
            _ => 0.,
        };
        style.min_size.height = LengthPercentageAuto::length(h.max(least));
        style.size.height = Dimension::auto();
    }
    style
}

impl Pen<'_> {
    fn plan<'a>(&mut self, tree: &mut TaffyTree<Leaf>, node: &'a Node, was: &Font, path: u64) -> Plan<'a> {
        let font = node.font.over(was);
        let mut kids = Vec::with_capacity(node.kids.len());
        for (i, kid) in node.kids.iter().enumerate() {
            let at = match kid.key {
                Some(k) => step(path, (1u8, k)),
                None => step(path, (0u8, i)),
            };
            kids.push(self.plan(tree, kid, &font, at));
        }
        let leaf = match &node.inside {
            Inside::Text { spans, most, .. } => {
                let pieces = spans
                    .iter()
                    .filter(|s| !s.text.is_empty())
                    .map(|s| {
                        let f = s.font.over(&font).shown();
                        Piece { text: s.text.clone(), ink: Ink { under: s.under, strike: s.strike, ..ink(&f) }, back: s.back.clone() }
                    })
                    .collect();
                let wrap = font.wrap.unwrap_or_default();
                let para = self.shaper.para(pieces, font.shown().line.unwrap_or(24.), font.align.unwrap_or_default(), wrap, *most);
                Some(Leaf::Text(Box::new(para)))
            }
            Inside::Input(spec) => Some(Leaf::Text(Box::new(input_para(self.shaper, spec, &font.shown())))),
            Inside::Later(l) => Some(Leaf::Later(path, l.clone(), font.clone())),
            Inside::Stack(s) => Some(Leaf::Stack(path, s.clone(), font.clone())),
            Inside::Box | Inside::Scroll(_) if !kids.is_empty() => None,
            _ => Some(Leaf::Fixed),
        };
        let words = matches!(leaf, Some(Leaf::Text(_))) || kids.iter().any(|k| k.words);
        let style = roomy(&node.style, &font, words);
        let id = match leaf {
            Some(leaf) => tree.new_leaf_with_context(style, leaf),
            None => tree.new_with_children(style, &kids.iter().map(|k| k.id).collect::<Vec<_>>()),
        }
        .expect("a new node always fits");
        Plan { node, id, path, font, kids, words }
    }

    fn solve(&mut self, tree: &mut TaffyTree<Leaf>, id: NodeId, space: taffy::Size<AvailableSpace>) {
        let _ = tree.compute_layout_with_measure(id, space, |inputs, _, leaf, style| {
            let mut first = None;
            let mut out = compute_leaf_layout(
                inputs,
                style,
                |_, _| 0.,
                |known, avail| match leaf {
                    Some(Leaf::Text(para)) => {
                        let most = match style.max_size.width.expand() {
                            taffy::style::ExpandedLengthPercentageAuto::Length(m) if para.wrap == Wrap::Hug => Some(m),
                            _ => None,
                        };
                        let width = known.width.or(match avail.width {
                            AvailableSpace::Definite(w) => Some(most.map_or(w, |m| m.min(w))),
                            AvailableSpace::MinContent => Some(para.longest),
                            AvailableSpace::MaxContent => most,
                        });
                        first = Some(para.baseline());
                        let (w, h) = para.size(width);
                        taffy::Size { width: known.width.unwrap_or(w), height: known.height.unwrap_or(h) }
                    }
                    Some(Leaf::Later(path, later, font)) => {
                        let width = known.width.or(match avail.width {
                            AvailableSpace::Definite(w) => Some(w),
                            _ => None,
                        });
                        let Some(w) = width else { return taffy::Size::ZERO };
                        taffy::Size { width: w, height: self.row(*path, later, font, w) }
                    }
                    Some(Leaf::Stack(path, stack, font)) => {
                        let width = known.width.or(match avail.width {
                            AvailableSpace::Definite(w) => Some(w),
                            _ => None,
                        });
                        let Some(w) = width else { return taffy::Size::ZERO };
                        let gaps = stack.gap * stack.rows.len().saturating_sub(1) as f32;
                        let paths: Vec<u64> = stack.rows.iter().map(|(key, _)| step(*path, key)).collect();
                        let guess = match self.guesses.get(path) {
                            Some(g) => *g,
                            None => {
                                let (sum, known) = paths.iter().filter_map(|p| self.kept.get(p)).fold((0., 0.), |(s, n), k| (s + k.high, n + 1.));
                                if known > 0. {
                                    self.guesses.insert(*path, sum / known);
                                    sum / known
                                } else {
                                    GUESS
                                }
                            }
                        };
                        let high: f32 = stack.rows.iter().zip(&paths).map(|((_, later), p)| if self.kept.contains_key(p) { self.row(*p, later, font, w) } else { guess }).sum();
                        taffy::Size { width: w, height: high + gaps }
                    }
                    _ => taffy::Size { width: known.width.unwrap_or(0.), height: known.height.unwrap_or(0.) },
                },
            );
            if let Some(y) = first {
                out.baselines.first = Some(y);
            }
            out
        });
    }

    fn row(&mut self, path: u64, later: &Later, font: &Font, wide: f32) -> f32 {
        let rev = later.rev ^ self.epoch;
        if let Some(k) = self.kept.get_mut(&path)
            && k.rev == rev
            && (k.wide - wide).abs() < 0.01
        {
            k.used = true;
            return k.high;
        }
        let node = (later.make)();
        let mut tree = TaffyTree::new();
        tree.disable_rounding();
        let plan = self.plan(&mut tree, &node, font, step(path, "row"));
        let mut style = roomy(&node.style, &plan.font, plan.words);
        style.size.width = Dimension::length(wide);
        let _ = tree.set_style(plan.id, style);
        let space = taffy::Size { width: AvailableSpace::Definite(wide), height: AvailableSpace::MaxContent };
        self.solve(&mut tree, plan.id, space);
        let high = tree.layout(plan.id).map_or(0., |l| l.size.height);
        let mut sheet = Sheet::default();
        self.lay(&tree, &plan, View { parent: path, x: 0., y: 0., window: None, roll: 0, down: 0. }, &mut sheet);
        self.kept.insert(path, Kept { rev, wide, high, bands: banded(&sheet.items), whole: sheet.whole, items: sheet.items, acts: sheet.acts, says: sheet.says, used: true });
        high
    }

    fn lay(&mut self, tree: &TaffyTree<Leaf>, plan: &Plan, view: View, out: &mut Sheet) {
        let node = plan.node;
        let Ok(spot) = tree.layout(plan.id) else { return };
        let (w, h) = (spot.size.width, spot.size.height);
        let (x, y) = (view.x + spot.location.x + node.shift.0, view.y + spot.location.y + node.shift.1);
        if matches!(node.style.display, Display::None) {
            return;
        }
        let plain = matches!(node.inside, Inside::Box)
            && node.look.is_none()
            && node.on.is_empty()
            && node.flags == 0
            && node.label.is_empty()
            && node.swipes.is_empty();
        if plain {
            let inner = View { x, y, ..view };
            for kid in &plan.kids {
                self.lay(tree, kid, inner, out);
            }
            return;
        }
        if let Inside::Later(_) = node.inside {
            self.lay_later(plan, view, (x, y, w, h), out);
            return;
        }
        if let Inside::Stack(stack) = &node.inside {
            let guess = self.guesses.get(&plan.path).copied().unwrap_or(GUESS);
            let inner = w - spot.padding.left - spot.padding.right;
            let mut top = y + spot.padding.top;
            for (key, later) in stack.rows.iter() {
                let path = step(plan.path, key);
                let known = self.kept.get(&path).map(|k| k.high);
                let high = match known {
                    Some(high) => high,
                    None if self.near(path, view, top, guess) => {
                        self.grew = true;
                        let real = self.row(path, later, &plan.font, inner);
                        if let Some((from, ..)) = view.window
                            && top + guess <= from
                            && let Some(roll) = self.rolls.get_mut(&view.roll).filter(|r| !r.follow)
                        {
                            roll.at += real - guess;
                            self.nudges.push(Nudge { id: view.roll, by: real - guess });
                        }
                        real
                    }
                    None => guess,
                };
                self.lay_row(path, view, (x, top, w, high), out);
                top += high + stack.gap;
            }
            return;
        }
        let (left, top) = (spot.padding.left, spot.padding.top);
        let wide = w - left - spot.padding.right;
        let mut look = node.look.as_deref().cloned();
        let color = plan.font.color.unwrap_or(white(1.));
        let mut says = Vec::new();
        let kind = match &node.inside {
            Inside::Box => Kind::Box,
            Inside::Text { spans, copy, .. } => match tree.get_node_context(plan.id) {
                Some(Leaf::Text(para)) => {
                    let mut set = para.place(wide, self.shaper);
                    for r in &mut set.runs {
                        (r.x, r.y, r.w) = (neat(r.x + left), neat(r.y + top), neat(r.w));
                    }
                    for c in &mut set.chips {
                        (c.x, c.y, c.w) = (neat(c.x + left), neat(c.y + top), neat(c.w));
                    }
                    let whole: String = spans.iter().map(|s| s.text.as_str()).collect();
                    let copy = copy.clone().map(|c| if c.is_empty() { whole.clone() } else { c }).unwrap_or_default();
                    says.push(whole);
                    Kind::Text { runs: set.runs, chips: set.chips, inks: para.inks(), copy }
                }
                _ => Kind::Box,
            },
            Inside::Leaf(kind) => kind.clone(),
            Inside::Tinted(shape, motion) => Kind::Shape { shape: *shape, color, motion: *motion },
            Inside::Drawn(shape) => Kind::Drawing { shape: shape.clone(), color },
            Inside::Mood(mood, motion) => Kind::Eyes { mood: *mood, color, motion: *motion },
            Inside::Input(spec) => Kind::Input {
                text: spec.text.clone(),
                hint: spec.hint.clone(),
                ink: ink(&plan.font.shown()),
                hint_color: spec.hint_color.unwrap_or(color.alpha(0.5)),
                tint: spec.tint.unwrap_or(color),
                line: plan.font.shown().line.unwrap_or(24.),
                multi: spec.multi,
                secure: spec.secure,
                center: plan.font.align == Some(Align::Center),
                keys: spec.keys,
                ret: spec.ret,
                focus: spec.focus,
                dark: color.parts().0 > 128,
            },
            Inside::Scroll(spec) => self.scroll(tree, plan, spec),
            Inside::Later(_) | Inside::Stack(_) => return,
        };
        if matches!(kind, Kind::Scroll { .. })
            && let Some(l) = &mut look
        {
            l.clip = true;
        }
        let mut acts = node.flags;
        for (on, _) in &node.on {
            acts |= match on {
                On::Tap => act::TAP,
                On::Hold => act::HOLD,
                On::Drag => act::DRAG,
                On::Pinch => act::PINCH,
                On::Swipe(_) => act::SWIPE,
                _ => 0,
            };
        }
        let item = Item {
            id: plan.path,
            parent: view.parent,
            x: neat(x),
            y: neat(y),
            w: neat(w),
            h: neat(h),
            look,
            kind,
            acts,
            role: node.role,
            label: node.label.clone(),
            value: node.value.clone(),
            on: node.picked,
            swipes: node
                .swipes
                .iter()
                .map(|s| SwipeView { label: s.label.clone(), color: s.color, shape: s.icon })
                .collect(),
            more: node.more.clone(),
        };
        if h > TALL
            && let Kind::Text { .. } = &item.kind
            && let Some(Leaf::Text(para)) = tree.get_node_context(plan.id)
        {
            out.says.append(&mut says);
            return self.bands(plan, view, item, top, para.line, out);
        }
        if !node.on.is_empty() {
            out.acts.push((plan.path, node.on.clone()));
        }
        let place = out.items.len();
        let scrolls = matches!(item.kind, Kind::Scroll { axis, .. } if axis != Axis::Across);
        let labelled = !item.label.is_empty();
        let speaks = acts & (act::TAP | act::HOLD) != 0 && !labelled;
        out.items.push(Arc::new(item));
        let mut inner = View { parent: plan.path, x: 0., y: 0., ..view };
        if scrolls {
            let roll = self.rolls.entry(plan.path).or_default();
            roll.drawn = roll.at;
            inner.window = Some((roll.at, h, AHEAD));
            inner.roll = plan.path;
            inner.down = 0.;
        } else {
            inner.down = view.down + y;
            if let Some((from, high, more)) = view.window {
                inner.window = Some((from - y, high, more));
            }
        }
        let mut below = Sheet::default();
        for kid in &plan.kids {
            self.lay(tree, kid, inner, &mut below);
        }
        says.append(&mut below.says);
        out.items.append(&mut below.items);
        out.acts.append(&mut below.acts);
        if labelled && acts & act::TAP != 0 && node.value.is_empty() {
            let value = unsaid(&node.label, &says);
            if !value.is_empty() {
                let mut full = (*out.items[place]).clone();
                full.value = value;
                out.items[place] = Arc::new(full);
            }
        }
        if speaks && !says.is_empty() {
            let mut full = (*out.items[place]).clone();
            full.label = says.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            out.items[place] = Arc::new(full);
        }
        if labelled {
            out.says.push(node.label.clone());
        } else {
            out.says.append(&mut says);
        }
    }

    fn bands(&mut self, plan: &Plan, view: View, item: Item, pad: f32, line: f32, out: &mut Sheet) {
        let Kind::Text { runs, chips, inks, copy } = &item.kind else { return };
        let bare = Item { look: None, on: false, swipes: Vec::new(), parent: item.id, x: 0., ..item.clone() };
        let named = !item.label.is_empty() && item.acts & (act::TAP | act::HOLD) == 0;
        let holder = Item { kind: Kind::Box, acts: 0, role: if named { item.role } else { Role::default() }, label: if named { item.label.clone() } else { String::new() }, value: String::new(), more: Vec::new(), ..item.clone() };
        out.items.push(Arc::new(holder));
        let inner = View { parent: item.id, x: 0., y: 0., window: view.window.map(|(from, high, more)| (from - item.y, high, more)), down: view.down + item.y, ..view };
        let lines = (BAND / line).floor().max(1.);
        let of = |y: f32| ((y - pad) / line / lines).floor().max(0.) as u32;
        let count = of(item.h - pad - 0.5) + 1;
        let mut split = vec![(Vec::new(), Vec::new()); count as usize];
        for r in runs {
            split[of(r.y - line * 0.5).min(count - 1) as usize].0.push(r);
        }
        for c in chips {
            split[of(c.y + c.h * 0.5).min(count - 1) as usize].1.push(c);
        }
        let kept = view.window.is_none() && !copy.is_empty();
        if kept {
            out.whole.insert(item.id, copy.as_str().into());
        }
        for n in 0..count {
            let y = if n == 0 { 0. } else { neat(pad + n as f32 * lines * line) };
            let end = if n + 1 == count { item.h } else { pad + (n + 1) as f32 * lines * line };
            let id = step(item.id, (2u8, n));
            if !self.near(id, inner, y, end - y) {
                continue;
            }
            let (runs, chips) = std::mem::take(&mut split[n as usize]);
            let runs = runs.into_iter().map(|r| Run { y: neat(r.y - y), ..r.clone() }).collect();
            let chips = chips.into_iter().map(|c| Chip { y: neat(c.y - y), ..*c }).collect();
            let kind = Kind::Text { runs, chips, inks: inks.clone(), copy: if kept { String::new() } else { copy.clone() } };
            if !plan.node.on.is_empty() {
                out.acts.push((id, plan.node.on.clone()));
            }
            out.items.push(Arc::new(Item { id, y, h: neat(end - y), kind, ..bare.clone() }));
        }
    }

    fn near(&mut self, path: u64, view: View, y: f32, h: f32) -> bool {
        let Some((from, high, more)) = view.window else { return true };
        if y + h >= from
            && view.roll != 0
            && let Some(roll) = self.rolls.get_mut(&view.roll)
            && roll.anchor.is_none()
        {
            roll.anchor = Some((path, y + view.down));
        }
        y + h >= from - more && y <= from + high + more
    }

    fn lay_row(&mut self, path: u64, view: View, (x, y, w, h): (f32, f32, f32, f32), out: &mut Sheet) {
        if !self.near(path, view, y, h) {
            return;
        }
        let Some(kept) = self.kept.get(&path) else { return };
        out.items.push(Arc::new(Item {
            id: path,
            parent: view.parent,
            x: neat(x),
            y: neat(y),
            w: neat(w),
            h: neat(h),
            look: None,
            kind: Kind::Box,
            acts: 0,
            role: Role::default(),
            label: String::new(),
            value: String::new(),
            on: false,
            swipes: Vec::new(),
            more: Vec::new(),
        }));
        kept.pour(view, y, out);
    }

    fn lay_later(&mut self, plan: &Plan, view: View, (x, y, w, h): (f32, f32, f32, f32), out: &mut Sheet) {
        let node = plan.node;
        if node.look.is_none() && node.on.is_empty() && node.flags == 0 && node.label.is_empty() {
            return self.lay_row(plan.path, view, (x, y, w, h), out);
        }
        if !self.near(plan.path, view, y, h) {
            return;
        }
        let Some(kept) = self.kept.get(&plan.path) else { return };
        let mut item = Item {
            id: plan.path,
            parent: view.parent,
            x: neat(x),
            y: neat(y),
            w: neat(w),
            h: neat(h),
            look: node.look.as_deref().cloned(),
            kind: Kind::Box,
            acts: node.flags | if node.on.is_empty() { 0 } else { act::TAP },
            role: node.role,
            label: node.label.clone(),
            value: node.value.clone(),
            on: node.picked,
            swipes: Vec::new(),
            more: node.more.clone(),
        };
        if !node.on.is_empty() {
            out.acts.push((plan.path, node.on.clone()));
            if item.label.is_empty() {
                item.label = kept.says.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            } else if item.value.is_empty() {
                item.value = unsaid(&item.label, &kept.says);
            }
        }
        out.items.push(Arc::new(item));
        kept.pour(view, y, out);
    }

    fn find_rows(&self, tree: &TaffyTree<Leaf>, kids: &[Plan], y: f32, out: &mut Vec<(u64, f32)>) {
        for kid in kids {
            let Ok(spot) = tree.layout(kid.id) else { continue };
            let at = y + spot.location.y;
            match &kid.node.inside {
                Inside::Later(_) => out.push((kid.path, at)),
                Inside::Box => self.find_rows(tree, &kid.kids, at, out),
                Inside::Stack(stack) => {
                    let guess = self.guesses.get(&kid.path).copied().unwrap_or(GUESS);
                    let mut top = at + spot.padding.top;
                    for (key, _) in stack.rows.iter() {
                        let path = step(kid.path, key);
                        out.push((path, top));
                        top += self.kept.get(&path).map_or(guess, |k| k.high) + stack.gap;
                    }
                }
                _ => {}
            }
        }
    }

    fn scroll(&mut self, tree: &TaffyTree<Leaf>, plan: &Plan, spec: &ScrollSpec) -> Kind {
        let Ok(spot) = tree.layout(plan.id) else { return Kind::Box };
        let (w, h) = (spot.size.width, spot.size.height);
        let (mut cw, mut ch) = (0f32, 0f32);
        for kid in &plan.kids {
            if let Ok(k) = tree.layout(kid.id) {
                cw = cw.max(k.location.x + k.size.width + k.margin.right);
                ch = ch.max(k.location.y + k.size.height + k.margin.bottom);
            }
        }
        (cw, ch) = (cw + spot.padding.right, ch + spot.padding.bottom);
        if spec.axis == Axis::Down {
            cw = w;
        }
        if spec.axis == Axis::Across {
            ch = h;
        }
        let (cw, ch) = (neat(cw.max(w)), neat(ch.max(h)));
        let mut places = Vec::new();
        self.find_rows(tree, &plan.kids, 0., &mut places);
        let roll = self.rolls.entry(plan.path).or_default();
        let fresh = roll.ch == 0.;
        if fresh {
            roll.at = spec.to.unwrap_or(if spec.end { ch - h } else { 0. });
        } else if spec.end && !roll.moved {
            roll.at = ch - h;
        } else if let Some((path, was)) = roll.anchor
            && let Some((_, now)) = places.iter().find(|(p, _)| *p == path)
            && (now - was).abs() > 0.5
        {
            roll.at += now - was;
            self.nudges.push(Nudge { id: plan.path, by: now - was });
        }
        roll.at = roll.at.clamp(0., (ch - h).max(0.));
        roll.anchor = None;
        roll.follow = spec.end && !roll.moved;
        (roll.ch, roll.h) = (ch, h);
        Kind::Scroll {
            cw,
            ch,
            axis: spec.axis,
            to: spec.to,
            end: spec.end,
            pages: spec.pages,
            bars: spec.bars,
            pull: plan.node.on.iter().any(|(on, _)| *on == On::Pull),
            zoom: spec.zoom,
        }
    }
}

impl Canvas {
    pub fn draw(&mut self, root: &Node, w: f32, h: f32, font: &Font, epoch: u64, shaper: &mut Shaper) -> Patch {
        self.epoch = epoch;
        for k in self.kept.values_mut() {
            k.used = false;
        }
        let mut pen = Pen { shaper, kept: &mut self.kept, rolls: &mut self.rolls, nudges: Vec::new(), epoch, guesses: &mut self.guesses, grew: false };
        let mut sheet = Sheet::default();
        for _ in 0..4 {
            pen.grew = false;
            let mut tree = TaffyTree::with_capacity(256);
            tree.disable_rounding();
            let plan = pen.plan(&mut tree, root, font, 1);
            let mut style = (*root.style).clone();
            style.size = taffy::Size { width: Dimension::length(w), height: Dimension::length(h) };
            let _ = tree.set_style(plan.id, style);
            let space = taffy::Size { width: AvailableSpace::Definite(w), height: AvailableSpace::Definite(h) };
            pen.solve(&mut tree, plan.id, space);
            sheet = Sheet::default();
            pen.lay(&tree, &plan, View { parent: 0, x: 0., y: 0., window: None, roll: 0, down: 0. }, &mut sheet);
            if !pen.grew {
                break;
            }
        }
        let nudges = pen.nudges;
        self.kept.retain(|_, k| k.used);
        self.settle(sheet, nudges)
    }

    fn settle(&mut self, mut sheet: Sheet, nudges: Vec<Nudge>) -> Patch {
        for item in &mut sheet.items {
            if let Some(words) = sheet.whole.get(&item.parent)
                && let Kind::Text { copy, .. } = &mut Arc::make_mut(item).kind
            {
                copy.push_str(words);
            }
        }
        let order: Vec<u64> = sheet.items.iter().map(|i| i.id).collect();
        let mut patch = Patch { nudges, ..Default::default() };
        let mut next = Ids::with_capacity_and_hasher(sheet.items.len(), BuildHasherDefault::default());
        for item in sheet.items {
            let same = self.items.get(&item.id).is_some_and(|was| Arc::ptr_eq(was, &item) || **was == *item);
            if !same {
                patch.put.push((*item).clone());
            }
            let twin = next.insert(item.id, item);
            debug_assert!(twin.is_none(), "two items share a key");
        }
        patch.gone = self.items.keys().filter(|id| !next.contains_key(id)).copied().collect();
        if order != self.order {
            patch.order = Some(order.clone());
        }
        self.items = next;
        self.order = order;
        self.acts = sheet.acts.into_iter().collect();
        self.rolls.retain(|id, _| self.items.contains_key(id));
        patch
    }

    pub fn shapes(&self, patch: &Patch, sent: &mut HashSet<u32>) -> Vec<Shape> {
        let mut out = Vec::new();
        let mut add = |id: u32| {
            if sent.insert(id) {
                out.extend(shape::get(id));
            }
        };
        for item in &patch.put {
            if let Kind::Shape { shape, .. } = item.kind {
                add(shape);
            }
            item.swipes.iter().for_each(|s| add(s.shape));
        }
        out
    }

    pub fn piece_at(&self, id: u64, x: f32, y: f32) -> Option<usize> {
        match &self.items.get(&id)?.kind {
            Kind::Text { runs, inks, .. } => super::text::piece_at(runs, inks, x, y),
            _ => None,
        }
    }

    pub fn act(&self, id: u64, on: On) -> Option<Act> {
        self.acts.get(&id)?.iter().find(|(o, _)| *o == on).map(|(_, a)| a.clone())
    }

    pub fn act_up(&self, mut id: u64, on: On) -> Option<Act> {
        for _ in 0..8 {
            if let Some(a) = self.act(id, on) {
                return Some(a);
            }
            id = self.items.get(&id)?.parent;
        }
        None
    }

    pub fn rolled(&mut self, id: u64, at: f32, by_hand: bool) -> bool {
        let Some(roll) = self.rolls.get_mut(&id) else { return false };
        let far = (roll.at - at).abs() > AHEAD / 3.;
        let was = roll.moved;
        if by_hand || far {
            roll.moved = at < roll.ch - roll.h - 24.;
        }
        roll.at = at;
        let again = (at - roll.drawn).abs() > AHEAD / 3. || roll.moved != was;
        if again {
            roll.anchor = None;
        }
        again
    }

    pub fn at_end(&self, id: u64) -> bool {
        self.rolls.get(&id).is_none_or(|r| !r.moved)
    }

    pub fn offset(&self, id: u64) -> f32 {
        self.rolls.get(&id).map_or(0., |r| r.at)
    }

    pub fn list(&self) -> Vec<Arc<Item>> {
        self.order.iter().filter_map(|id| self.items.get(id).cloned()).collect()
    }

    pub fn find(&self, words: &str) -> Option<u64> {
        let hits = |i: &&Arc<Item>| i.acts & (act::TAP | act::HOLD | act::SWIPE) != 0 || matches!(i.kind, Kind::Toggle { .. } | Kind::Input { .. });
        let all = self.list();
        all.iter().filter(hits).find(|i| i.label == words).or_else(|| all.iter().filter(hits).find(|i| i.label.contains(words))).map(|i| i.id)
    }

    pub fn words(&self) -> String {
        let mut out = String::new();
        for item in self.list() {
            if let Kind::Text { runs, .. } = &item.kind {
                out.push_str(&runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join(" "));
                out.push('\n');
            }
        }
        out
    }

    pub fn roles(&self, role: Role) -> usize {
        self.items.values().filter(|i| i.role == role).count()
    }

    pub fn forget(&mut self) {
        self.items.clear();
        self.order.clear();
    }
}

pub const FACES: usize = Face::MonoMedium as usize + 1;
pub type Plain = Look;

#[cfg(test)]
mod tests {
    #[test]
    fn a_labelled_row_still_says_what_it_shows() {
        let says = ["Aurora".to_string(), " 3 tasks ".into(), String::new(), "2 min ago".into()];
        assert_eq!(super::unsaid("Open Aurora", &says), "3 tasks, 2 min ago");
        assert_eq!(super::unsaid("Open Aurora", &says[..1]), "");
    }
}
