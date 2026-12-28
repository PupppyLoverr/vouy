//! What can be done with a graph, and where its steps, ports and lines are. Nothing here needs a window.

use std::collections::{HashMap, HashSet};

use vv_core::edit::Target;
use vv_core::model::{Clip, Graph, Node, NodeKind};
use vv_core::registry::{self, Def};
use vv_core::{Command, Id, ParamMap};

/// The size of the picture of a step. Heights and the places of steps are in the units of the view: see [`TALL`].
pub const WIDE: f32 = 150.;
pub const HIGH: f32 = 63.;
/// The line with the name under a picture. It keeps its size when the view is zoomed.
pub const FOOT: f32 = 22.;
/// Positions in a graph take 80 steps from row to row, see docs/graph.md. The view spreads the rows so that the names fit.
pub const TALL: f32 = 1.33;
/// Room between nodes that are arranged, in the units of the graph.
pub const STEP: [f32; 2] = [200., 80.];

pub fn inputs(k: &NodeKind) -> &'static [&'static str] {
    match k {
        NodeKind::Source | NodeKind::Backdrop | NodeKind::Generator(_) => &[],
        NodeKind::Effect(_) => &["Works on"],
        NodeKind::Matte => &["Made from"],
        NodeKind::Merge => &["Lower picture", "Upper picture", "Matte"],
    }
}

pub fn def_of(k: &NodeKind) -> Option<&'static Def> {
    match k {
        NodeKind::Effect(k) => registry::effect(k),
        NodeKind::Generator(k) => registry::generator(k),
        _ => None,
    }
}

pub fn title(k: &NodeKind) -> &str {
    match k {
        NodeKind::Source => "The clip",
        NodeKind::Backdrop => "Everything below",
        NodeKind::Merge => "Mix",
        NodeKind::Matte => "Matte",
        NodeKind::Effect(e) | NodeKind::Generator(e) => def_of(k).map_or(e, |d| d.name),
    }
}

/// The word beside the name of a step: what it is.
pub fn sort(n: &Node) -> &'static str {
    match &n.kind {
        NodeKind::Source | NodeKind::Backdrop | NodeKind::Generator(_) => "picture",
        NodeKind::Matte => "matte",
        NodeKind::Merge if n.inputs.get(2).copied().flatten().is_some() => "through the matte",
        NodeKind::Merge => "one over the other",
        k if def_of(k).is_some_and(|d| d.category.contains("olour")) => "look",
        _ => "effect",
    }
}

/// True for a line that carries a matte and no picture.
pub fn is_matte(g: &Graph, to: Id, port: usize) -> bool {
    let Some(n) = find(g, to) else { return false };
    let from = n.inputs.get(port).copied().flatten().and_then(|f| find(g, f));
    n.kind == NodeKind::Merge && port == 2 || from.is_some_and(|f| f.kind == NodeKind::Matte)
}

/// The steps that draw from one, in the order of the graph.
pub fn used_by(g: &Graph, id: Id) -> Vec<&Node> {
    g.nodes.iter().filter(|n| n.inputs.contains(&Some(id))).collect()
}

pub fn find(g: &Graph, id: Id) -> Option<&Node> {
    g.nodes.iter().find(|n| n.id == id)
}

fn find_mut(g: &mut Graph, id: Id) -> Option<&mut Node> {
    g.nodes.iter_mut().find(|n| n.id == id)
}

fn free_id(g: &Graph) -> Id {
    g.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1
}

/// Everything that a node draws from, itself included.
pub fn upstream(g: &Graph, id: Id) -> HashSet<Id> {
    let (mut out, mut next) = (HashSet::new(), vec![id]);
    while let Some(id) = next.pop() {
        if out.insert(id)
            && let Some(n) = find(g, id)
        {
            next.extend(n.inputs.iter().flatten());
        }
    }
    out
}

/// The graph that does what the effects of a clip do, and what it cannot take along.
pub fn from_effects(c: &Clip) -> (Graph, Vec<String>) {
    let mut lost = vec![];
    let mut nodes = vec![Node { id: 1, kind: NodeKind::Source, params: ParamMap::new(), inputs: vec![], position: [0., 0.] }];
    for e in &c.effects {
        let kind = NodeKind::Effect(e.kind.clone());
        let name = title(&kind).to_string();
        if !e.enabled {
            lost.push(format!("{name} is off and stays out of the graph"));
            continue;
        }
        if !e.masks.is_empty() {
            lost.push(format!("{name} works on the whole picture here, without its mask"));
        }
        let id = nodes.len() as Id + 1;
        nodes.push(Node { id, kind, params: e.params.clone(), inputs: vec![Some(id - 1)], position: [STEP[0] * (id - 1) as f32, 0.] });
    }
    let output = nodes.len() as Id;
    (Graph { nodes, output }, lost)
}

/// The effects of a graph that is nothing but a chain, from the clip to the result.
pub fn as_effects(g: &Graph) -> Option<Vec<(String, ParamMap)>> {
    let mut out = vec![];
    let mut at = find(g, g.output)?;
    loop {
        match &at.kind {
            NodeKind::Source => break,
            NodeKind::Effect(k) if out.len() < g.nodes.len() => {
                out.push((k.clone(), at.params.clone()));
                at = find(g, at.inputs.first().copied().flatten()?)?;
            }
            _ => return None,
        }
    }
    out.reverse();
    Some(out)
}

/// The names of the steps that nothing in the film comes from.
pub fn loose(g: &Graph) -> Vec<String> {
    let used = upstream(g, g.output);
    g.nodes.iter().filter(|n| n.kind != NodeKind::Source && !used.contains(&n.id)).map(|n| title(&n.kind).to_string()).collect()
}

/// What puts a clip back to a row that looks as its graph does. An effect that is still in the graph stays the one it was,
/// with its mask, and those that are off keep their places. `None` for a graph that a row cannot show. `next` is the id
/// that the next new thing in the project gets.
pub fn back_to_row(c: &Clip, mut next: Id) -> Option<Vec<Command>> {
    let chain = as_effects(c.graph.as_ref()?)?;
    let mut all = vec![Command::SetGraph { clip: c.id, graph: None }];
    let old: Vec<_> = c.effects.iter().filter(|e| e.enabled).collect();
    if old.iter().map(|e| &e.kind).eq(chain.iter().map(|e| &e.0)) {
        for (e, (_, now)) in old.iter().zip(&chain) {
            if e.params != *now {
                let index = c.effects.iter().position(|x| x.id == e.id);
                all.push(Command::RemoveEffect { effect: e.id });
                all.push(Command::AddEffect { target: Target::Clip { id: c.id }, kind: e.kind.clone(), params: now.clone(), index });
                if !e.masks.is_empty() {
                    all.push(Command::SetEffectMasks { effect: next, masks: e.masks.clone() });
                }
                next += 1;
            }
        }
        return Some(all);
    }
    all.extend(old.iter().map(|e| Command::RemoveEffect { effect: e.id }));
    all.extend(chain.into_iter().map(|(kind, params)| Command::AddEffect { target: Target::Clip { id: c.id }, kind, params, index: None }));
    Some(all)
}

/// Whether the effects of the clip look the same as its graph.
#[cfg(test)]
fn says_nothing_new(c: &Clip) -> bool {
    let Some(g) = &c.graph else { return true };
    if c.effects.iter().any(|e| e.enabled && !e.masks.is_empty()) || upstream(g, g.output).len() != g.nodes.len() {
        return false;
    }
    as_effects(g).is_some_and(|l| l.iter().map(|(k, p)| (k, p)).eq(c.effects.iter().filter(|e| e.enabled).map(|e| (&e.kind, &e.params))))
}

/// Connects an output with an input. An error says why that cannot be.
pub fn connect(g: &mut Graph, from: Id, to: Id, port: usize) -> Result<(), &'static str> {
    if upstream(g, from).contains(&to) {
        return Err("That would send the picture round in a circle");
    }
    let Some(n) = find_mut(g, to).filter(|n| port < inputs(&n.kind).len()) else { return Err("This step takes no picture there") };
    if n.inputs.len() <= port {
        n.inputs.resize(port + 1, None);
    }
    n.inputs[port] = Some(from);
    Ok(())
}

pub fn cut(g: &mut Graph, to: Id, port: usize) {
    if let Some(i) = find_mut(g, to).and_then(|n| n.inputs.get_mut(port)) {
        *i = None;
    }
}

/// Where a new node goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    /// Stands alone.
    Free,
    /// Takes the picture of a node, and hands it on to everything that node fed.
    After(Id),
    /// Into a connection.
    Between(Id, usize),
    /// Takes the picture of a node, and nothing else changes.
    From(Id),
    /// Feeds an input.
    Into(Id, usize),
}

/// Adds a node with its middle at `at` and returns its id.
pub fn add(g: &mut Graph, kind: NodeKind, at: [f32; 2], join: Join) -> Id {
    let id = free_id(g);
    let ports = inputs(&kind).len();
    let mut params = ParamMap::new();
    if kind == NodeKind::Matte {
        params.insert("channel".into(), "luma".into());
    }
    let mut node = Node { id, kind, params, inputs: vec![None; ports], position: at };
    match join {
        Join::After(a) if ports > 0 => {
            for n in &mut g.nodes {
                n.inputs.iter_mut().filter(|i| **i == Some(a)).for_each(|i| *i = Some(id));
            }
            if g.output == a {
                g.output = id;
            }
            node.inputs[0] = Some(a);
        }
        Join::From(a) if ports > 0 => node.inputs[0] = Some(a),
        Join::Between(to, port) => {
            let from = find(g, to).and_then(|n| n.inputs.get(port).copied().flatten());
            if ports > 0 {
                node.inputs[0] = from;
            }
            if let Some(i) = find_mut(g, to).and_then(|n| n.inputs.get_mut(port)) {
                *i = Some(id);
            }
        }
        _ => {}
    }
    g.nodes.push(node);
    if let Join::Into(to, port) = join {
        connect(g, id, to, port).ok();
    }
    id
}

/// Gives a new step room: it comes to stand after the step that feeds it, and everything that comes after it moves aside.
pub fn make_room(g: &mut Graph, id: Id) {
    let Some(mut corner) = find(g, id).map(|n| n.position) else { return };
    let from = find(g, id).and_then(|n| n.inputs.iter().flatten().next().copied()).and_then(|f| find(g, f)).map(|n| n.position);
    if let Some(from) = from.filter(|f| corner[0] < f[0] + WIDE + 20. && (corner[1] - f[1]).abs() * TALL < HIGH + FOOT) {
        corner = [from[0] + STEP[0], from[1]];
        if let Some(n) = find_mut(g, id) {
            n.position = corner;
        }
    }
    let next: HashSet<Id> = g.nodes.iter().filter(|n| n.id != id && upstream(g, n.id).contains(&id)).map(|n| n.id).collect();
    if g.nodes.iter().any(|n| next.contains(&n.id) && n.position[0] < corner[0] + WIDE + 20.) {
        g.nodes.iter_mut().filter(|n| next.contains(&n.id)).for_each(|n| n.position[0] += STEP[0]);
    }
}

/// Takes steps out. What fed them feeds what came after them, so a chain stays whole. The last node cannot go.
pub fn remove(g: &mut Graph, ids: &[Id]) {
    for id in ids {
        if g.nodes.len() < 2 {
            return;
        }
        let Some(n) = find(g, *id) else { continue };
        let before = n.inputs.iter().flatten().next().copied();
        g.nodes.retain(|n| n.id != *id);
        for n in &mut g.nodes {
            n.inputs.iter_mut().filter(|i| **i == Some(*id)).for_each(|i| *i = before);
        }
        if g.output == *id {
            let source = g.nodes.iter().find(|n| n.kind == NodeKind::Source).or(g.nodes.last()).map(|n| n.id);
            g.output = before.or(source).unwrap_or_default();
        }
    }
}

/// Copies of nodes, ready to be put into a graph.
pub fn copy(g: &Graph, ids: &[Id]) -> Vec<Node> {
    g.nodes.iter().filter(|n| ids.contains(&n.id)).cloned().collect()
}

/// Puts copies into a graph, connected to each other like the originals, and to what fed the originals if that is here.
pub fn paste(g: &mut Graph, nodes: &[Node], by: [f32; 2]) -> Vec<Id> {
    let first = free_id(g);
    let ids: HashMap<Id, Id> = nodes.iter().enumerate().map(|(i, n)| (n.id, first + i as Id)).collect();
    let here: HashSet<Id> = g.nodes.iter().map(|n| n.id).collect();
    for n in nodes {
        let mut n = n.clone();
        n.id = ids[&n.id];
        n.position = [n.position[0] + by[0], n.position[1] + by[1]];
        n.inputs.iter_mut().for_each(|i| *i = i.and_then(|i| ids.get(&i).copied().or(here.contains(&i).then_some(i))));
        g.nodes.push(n);
    }
    nodes.iter().map(|n| ids[&n.id]).collect()
}

/// Puts the nodes into columns, the result at the right and everything as close to where it is used as it can be.
pub fn arrange(g: &mut Graph) {
    // How many steps a node is away from the end it feeds.
    fn far(g: &Graph, id: Id, depth: usize, out: &mut HashMap<Id, usize>) {
        if out.get(&id).is_some_and(|d| *d >= depth) || depth > g.nodes.len() {
            return;
        }
        out.insert(id, depth);
        if let Some(n) = find(g, id) {
            n.inputs.iter().flatten().for_each(|i| far(g, *i, depth + 1, out));
        }
    }
    let mut column = HashMap::new();
    far(g, g.output, 0, &mut column);
    let used: HashSet<Id> = column.keys().copied().collect();
    let feeds: HashSet<Id> = g.nodes.iter().flat_map(|n| n.inputs.iter().flatten().copied()).collect();
    for n in g.nodes.iter().filter(|n| !used.contains(&n.id) && !feeds.contains(&n.id)) {
        far(g, n.id, 0, &mut column);
    }
    let last = column.values().copied().max().unwrap_or(0);
    let mut row: HashMap<Id, f32> = HashMap::new();
    for c in 0..=last {
        // In the order of the inputs they feed, unused ones at the end.
        let mut here: Vec<(f32, Id)> = vec![];
        for n in g.nodes.iter().filter(|n| column.get(&n.id) == Some(&c)) {
            let at = g
                .nodes
                .iter()
                .filter_map(|to| Some(row.get(&to.id)? + to.inputs.iter().position(|i| *i == Some(n.id))? as f32 * 0.6))
                .fold(None, |a: Option<f32>, b| Some(a.map_or(b, |a| a.min(b))));
            let loose = if used.contains(&n.id) { 0. } else { 1000. };
            here.push((at.unwrap_or(0.) + loose, n.id));
        }
        here.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut least = f32::MIN;
        for (at, id) in here {
            // A chain stays on one line. Only a second input steps down.
            let at = (if at >= 1000. { least.max(0.) } else { at.round() }).max(least);
            row.insert(id, at);
            least = at + 1.;
        }
    }
    for n in &mut g.nodes {
        let c = column.get(&n.id).copied().unwrap_or(0);
        n.position = [(last - c) as f32 * STEP[0], row.get(&n.id).copied().unwrap_or(0.) * STEP[1]];
    }
}

/// The view of a graph: how far it is moved, how big it is drawn, and how far its columns are spread.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub spread: f32,
}

impl View {
    /// From a place in the graph to the element.
    pub fn out(&self, p: [f32; 2]) -> (f32, f32) {
        (p[0] * self.zoom * self.spread + self.x, p[1] * TALL * self.zoom + self.y)
    }

    pub fn back(&self, x: f32, y: f32) -> [f32; 2] {
        [(x - self.x) / self.zoom / self.spread, (y - self.y) / self.zoom / TALL]
    }

    /// Zooms so that the point under the pointer stays where it is.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        let zoom = (self.zoom * factor).clamp(0.2, 2.);
        let k = zoom / self.zoom;
        (self.x, self.y, self.zoom) = (x - (x - self.x) * k, y - (y - self.y) * k, zoom);
    }

    /// Moves the view just as far as it has to so that a node is seen whole.
    pub fn reveal(&mut self, p: [f32; 2], width: f32, height: f32) {
        let (x, y) = self.out(p);
        let (w, h) = (WIDE * self.zoom, HIGH * self.zoom + FOOT);
        let way = |at: f32, long: f32, room: f32| (room - EDGE - long - at).min(0.).max(EDGE - at);
        (self.x, self.y) = (self.x + way(x, w, width), self.y + way(y, h, height));
    }

    /// Shows everything, never larger than it is meant to be. A short graph spreads over the width.
    pub fn fit(g: &Graph, width: f32, height: f32) -> View {
        let span = |i: usize| g.nodes.iter().map(|n| n.position[i]).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let ((x0, x1), (y0, y1)) = (span(0), span(1));
        if x0 > x1 {
            return View { x: 0., y: 0., zoom: 1., spread: 1. };
        }
        let x1 = x1 + STEP[0];
        // Room for the film at the right end, and for lines that go around a step.
        let plain = Places { g, view: View { x: 0., y: 0., zoom: 1., spread: 1. } };
        let (mut top, mut low) = (y0 * TALL, y1 * TALL + HIGH);
        for c in g.nodes.iter().flat_map(|n| (0..n.inputs.len()).map(|i| (n.id, i))).filter_map(|(id, i)| plain.wire(id, i)) {
            for k in 0..=16 {
                let y = along(&c, k as f32 / 16.).1;
                (top, low) = (top.min(y), low.max(y));
            }
        }
        let (w, h) = (x1 - x0 + WIDE, low - top);
        let (width, height) = (width - 2. * EDGE, height - 16. - FOOT);
        let zoom = (width / w).min(height / h).clamp(0.2, 1.);
        let spread = ((width - WIDE * zoom) / ((x1 - x0) * zoom)).clamp(1., 1.6);
        View { x: EDGE - x0 * zoom * spread, y: 8. + (height - h * zoom) / 2. - top * zoom, zoom, spread }
    }
}

/// The least room between a step and the edge, the margin of the window.
const EDGE: f32 = 20.;

/// Where things are on the canvas, for one state of the view.
pub struct Places<'a> {
    pub g: &'a Graph,
    pub view: View,
}

/// What lies under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Out(Id),
    In(Id, usize),
    Node(Id),
    /// The connection that ends in this input.
    Wire(Id, usize),
    /// The film, where the graph ends.
    Film,
}

impl Places<'_> {
    /// Left, top, width and height of a node.
    pub fn node(&self, n: &Node) -> (f32, f32, f32, f32) {
        let (x, y) = self.view.out(n.position);
        (x, y, WIDE * self.view.zoom, HIGH * self.view.zoom)
    }

    pub fn output(&self, n: &Node) -> (f32, f32) {
        let (x, y, w, h) = self.node(n);
        (x + w, y + h / 2.)
    }

    pub fn input(&self, n: &Node, port: usize) -> (f32, f32) {
        let (x, y, _, h) = self.node(n);
        let count = inputs(&n.kind).len().max(1) as f32;
        // The matte goes in at the top, as it lies above the pictures it holds together.
        let slot = if count > 1. { (port + 1) % 3 } else { port };
        (x, y + h * (slot as f32 + 1.) / (count + 1.))
    }

    /// The picture of the film, one column after everything else and level with the step that it shows.
    pub fn film(&self) -> Option<(f32, f32, f32, f32)> {
        let end = find(self.g, self.g.output)?;
        let last = self.g.nodes.iter().map(|n| n.position[0]).fold(f32::MIN, f32::max);
        let (x, y) = self.view.out([last + STEP[0], end.position[1]]);
        Some((x, y, WIDE * self.view.zoom, HIGH * self.view.zoom))
    }

    /// The four points of the curve between two ports.
    pub fn curve(&self, a: (f32, f32), b: (f32, f32)) -> [(f32, f32); 4] {
        let d = ((b.0 - a.0).abs() * 0.5).max(28. * self.view.zoom).min(140.);
        [a, (a.0 + d, a.1), (b.0 - d, b.1), b]
    }

    /// The curve that ends in an input.
    pub fn wire(&self, to: Id, port: usize) -> Option<[(f32, f32); 4]> {
        let n = find(self.g, to)?;
        let from = find(self.g, n.inputs.get(port).copied().flatten()?)?;
        let (a, b) = (self.output(from), self.input(n, port));
        let plain = self.curve(a, b);
        let z = self.view.zoom;
        let others: Vec<_> = self.g.nodes.iter().filter(|o| o.id != from.id && o.id != to).map(|o| self.node(o)).collect();
        let free = |c: &[(f32, f32); 4]| {
            (1..32)
                .map(|k| along(c, k as f32 / 32.))
                .all(|(x, y)| others.iter().all(|(l, t, w, h)| x < l - 4. * z || x > l + w + 4. * z || y < t - 8. * z || y > t + h + 8. * z))
        };
        if b.0 <= a.0 || free(&plain) {
            return Some(plain);
        }
        // A connection behind a node looks like one of that node, so it goes around it.
        let out = 28. * z;
        let round = |by: f32| [a, (a.0 + out, a.1 + by), (b.0 - out, b.1 + by), b];
        Some((1..=16).flat_map(|k| [1., -1.].map(|side| round(side * k as f32 * 24. * z))).find(|c| free(c)).unwrap_or(plain))
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<Spot> {
        let near = |p: (f32, f32), r: f32| (p.0 - x).hypot(p.1 - y) <= r;
        let r = (9. * self.view.zoom).clamp(7., 12.);
        for n in self.g.nodes.iter().rev() {
            if near(self.output(n), r) {
                return Some(Spot::Out(n.id));
            }
            if let Some(p) = (0..inputs(&n.kind).len()).find(|p| near(self.input(n, *p), r)) {
                return Some(Spot::In(n.id, p));
            }
            let (l, t, w, h) = self.node(n);
            if (l..l + w).contains(&x) && (t..t + h + FOOT).contains(&y) {
                return Some(Spot::Node(n.id));
            }
        }
        if let Some((l, t, w, h)) = self.film()
            && (l - r..l + w).contains(&x)
            && (t..t + h + FOOT).contains(&y)
        {
            return Some(Spot::Film);
        }
        for n in self.g.nodes.iter().rev() {
            for p in 0..n.inputs.len() {
                let Some(c) = self.wire(n.id, p) else { continue };
                if (0..=40).any(|k| near(along(&c, k as f32 / 40.), 6.)) {
                    return Some(Spot::Wire(n.id, p));
                }
            }
        }
        None
    }

    /// The nodes that a box touches.
    pub fn inside(&self, a: (f32, f32), b: (f32, f32)) -> Vec<Id> {
        let (l, r, t, m) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        self.g
            .nodes
            .iter()
            .filter(|n| {
                let (x, y, w, h) = self.node(n);
                x < r && x + w > l && y < m && y + h > t
            })
            .map(|n| n.id)
            .collect()
    }
}

/// A point of a Bézier curve.
pub fn along(c: &[(f32, f32); 4], t: f32) -> (f32, f32) {
    let u = 1. - t;
    let k = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
    (0..4).fold((0., 0.), |a, i| (a.0 + c[i].0 * k[i], a.1 + c[i].1 * k[i]))
}

#[cfg(test)]
mod tests {
    use vv_core::edit::{NewClip, Placement};
    use vv_core::model::{Content, MaskShape, TrackKind};
    use vv_core::{Editor, Project};

    use super::*;

    fn effect(k: &str) -> NodeKind {
        NodeKind::Effect(k.into())
    }

    /// Clip, blur and vignette in a row.
    fn chain() -> Graph {
        let mut g = Graph { nodes: vec![Node { id: 1, kind: NodeKind::Source, params: ParamMap::new(), inputs: vec![], position: [0., 0.] }], output: 1 };
        let a = add(&mut g, effect("gaussian_blur"), [200., 0.], Join::After(1));
        add(&mut g, effect("vignette"), [400., 0.], Join::After(a));
        g
    }

    fn clip_with(effects: &[&str]) -> (Editor, Id) {
        let mut e = Editor::new(Project::new("test"));
        let sequence = e.project().active_sequence;
        let first = e.project().active().tracks_of(TrackKind::Video).next().map(|t| t.id);
        let track = match first {
            Some(t) => t,
            None => e.apply(Command::AddTrack { sequence, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first(),
        };
        let new = NewClip::new(Content::Generator { kind: "solid".into() }, 0);
        let id = e.apply(Command::AddClip { track, clip: Box::new(new), placement: Placement::Overwrite }).unwrap().first();
        for k in effects {
            e.apply(Command::AddEffect { target: Target::Clip { id }, kind: (*k).into(), params: ParamMap::new(), index: None }).unwrap();
        }
        (e, id)
    }

    fn clip(e: &Editor, id: Id) -> Clip {
        (**e.project().active().find_clip(id).unwrap().1).clone()
    }

    #[test]
    fn effects_become_a_chain_and_come_back() {
        let (mut e, id) = clip_with(&["gaussian_blur", "vignette"]);
        let (g, lost) = from_effects(&clip(&e, id));
        assert!(lost.is_empty());
        assert_eq!((g.nodes.len(), g.output), (3, 3));
        assert_eq!(as_effects(&g).unwrap().iter().map(|e| e.0.as_str()).collect::<Vec<_>>(), ["gaussian_blur", "vignette"]);
        e.apply(Command::SetGraph { clip: id, graph: Some(g.clone().into()) }).unwrap();
        assert!(says_nothing_new(&clip(&e, id)));
        let mut more = g.clone();
        add(&mut more, effect("glow"), [0., 0.], Join::After(3));
        e.apply(Command::SetGraph { clip: id, graph: Some(more.into()) }).unwrap();
        assert!(!says_nothing_new(&clip(&e, id)));
        let mut merged = g;
        add(&mut merged, NodeKind::Merge, [0., 0.], Join::After(3));
        assert!(as_effects(&merged).is_none());
    }

    #[test]
    fn a_graph_without_a_branch_turns_back_into_the_same_row() {
        let (mut e, id) = clip_with(&["gaussian_blur", "vignette", "glow"]);
        let off = clip(&e, id).effects[1].id;
        e.apply(Command::EnableEffect { effect: off, enabled: false }).unwrap();
        let row = clip(&e, id).effects.clone();
        let (g, _) = from_effects(&clip(&e, id));
        e.apply(Command::SetGraph { clip: id, graph: Some(g.clone().into()) }).unwrap();
        for c in back_to_row(&clip(&e, id), e.project().next_id).unwrap() {
            e.apply(c).unwrap();
        }
        assert!(clip(&e, id).graph.is_none());
        assert_eq!(clip(&e, id).effects, row, "the same effects with their ids, the one that is off among them");

        // A step that leads nowhere stays out of the row, and is named.
        let mut aside = g.clone();
        assert!(loose(&aside).is_empty());
        aside.nodes.push(Node { id: 90, kind: effect("glow"), params: ParamMap::new(), inputs: vec![Some(1)], position: [0., 0.] });
        assert_eq!((loose(&aside), as_effects(&aside).map(|l| l.len())), (vec!["Glow".to_owned()], Some(2)));

        // A setting that was changed in the graph comes along, and the effect keeps its place.
        let mut changed = g.clone();
        let mask = e.apply(Command::AddMask { clip: id, shape: MaskShape::Ellipse, params: ParamMap::new(), patch: Default::default() }).unwrap().first();
        e.apply(Command::SetEffectMasks { effect: row[0].id, masks: vec![mask] }).unwrap();
        changed.nodes[1].params.insert("radius".into(), 33.0.into());
        e.apply(Command::SetGraph { clip: id, graph: Some(changed.into()) }).unwrap();
        for c in back_to_row(&clip(&e, id), e.project().next_id).unwrap() {
            e.apply(c).unwrap();
        }
        let now = clip(&e, id).effects.clone();
        assert_eq!(now.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(), ["gaussian_blur", "vignette", "glow"]);
        assert_eq!((&now[0].params["radius"], &now[0].masks), (&33.0.into(), &vec![mask]));

        // A branch cannot be shown in a row.
        let mut branched = g;
        let end = branched.output;
        add(&mut branched, NodeKind::Merge, [0., 0.], Join::After(end));
        e.apply(Command::SetGraph { clip: id, graph: Some(branched.into()) }).unwrap();
        assert!(back_to_row(&clip(&e, id), e.project().next_id).is_none());
    }

    #[test]
    fn what_is_turned_off_is_named() {
        let (mut e, id) = clip_with(&["gaussian_blur", "vignette"]);
        let first = clip(&e, id).effects[0].id;
        e.apply(Command::EnableEffect { effect: first, enabled: false }).unwrap();
        let (g, lost) = from_effects(&clip(&e, id));
        assert_eq!((g.nodes.len(), lost.len()), (2, 1));
    }

    #[test]
    fn new_nodes_join_the_chain() {
        let mut g = chain();
        assert_eq!(g.output, 3);
        let id = add(&mut g, effect("glow"), [0., 0.], Join::After(2));
        assert_eq!(find(&g, id).unwrap().inputs, [Some(2)]);
        assert_eq!(find(&g, 3).unwrap().inputs, [Some(id)]);
        let mid = add(&mut g, NodeKind::Merge, [0., 0.], Join::Between(2, 0));
        assert_eq!(find(&g, mid).unwrap().inputs, [Some(1), None, None]);
        assert_eq!(find(&g, 2).unwrap().inputs, [Some(mid)]);
        let solid = add(&mut g, NodeKind::Generator("solid".into()), [0., 0.], Join::Into(mid, 1));
        assert_eq!(find(&g, mid).unwrap().inputs, [Some(1), Some(solid), None]);
        assert_eq!(g.output, 3);
    }

    #[test]
    fn loops_are_refused() {
        let mut g = chain();
        assert!(connect(&mut g, 3, 2, 0).is_err() && connect(&mut g, 2, 2, 0).is_err());
        assert!(connect(&mut g, 1, 1, 0).is_err(), "the clip has no input");
        assert!(connect(&mut g, 1, 3, 0).is_ok());
        cut(&mut g, 3, 0);
        assert_eq!(find(&g, 3).unwrap().inputs, [None]);
    }

    #[test]
    fn deleting_keeps_the_chain_whole() {
        let mut g = chain();
        remove(&mut g, &[2]);
        assert_eq!(find(&g, 3).unwrap().inputs, [Some(1)]);
        remove(&mut g, &[3]);
        assert_eq!(g.output, 1);
        remove(&mut g, &[1]);
        assert_eq!(g.nodes.len(), 1);
    }

    #[test]
    fn copies_keep_their_connections() {
        let mut g = chain();
        let nodes = copy(&g, &[2, 3]);
        let new = paste(&mut g, &nodes, [10., 20.]);
        assert_eq!(new, [4, 5]);
        assert_eq!(find(&g, 4).unwrap().inputs, [Some(1)]);
        assert_eq!(find(&g, 5).unwrap().inputs, [Some(4)]);
        assert_eq!(find(&g, 5).unwrap().position, [410., 20.]);
        assert_eq!(g.output, 3);
    }

    #[test]
    fn a_step_dropped_on_a_line_lies_on_no_other() {
        let mut g = Graph { nodes: vec![], output: 0 };
        let a = add(&mut g, NodeKind::Source, [0., 0.], Join::Free);
        g.output = a;
        let b = add(&mut g, NodeKind::Effect("glow".into()), [STEP[0], 0.], Join::After(a));
        let new = add(&mut g, NodeKind::Effect("tint".into()), [STEP[0] * 0.4, 6.], Join::Between(b, 0));
        make_room(&mut g, new);
        let x = |id| find(&g, id).unwrap().position[0];
        assert!(x(new) >= x(a) + WIDE + 20. && x(b) >= x(new) + WIDE + 20.);
        assert_eq!(find(&g, new).unwrap().position[1], 0., "a chain stays on one line");
    }

    #[test]
    fn arranged_nodes_do_not_overlap() {
        let mut g = chain();
        let m = add(&mut g, NodeKind::Merge, [0., 0.], Join::After(3));
        connect(&mut g, 1, m, 1).unwrap();
        let matte = add(&mut g, NodeKind::Matte, [0., 0.], Join::Into(m, 2));
        connect(&mut g, 1, matte, 0).unwrap();
        add(&mut g, NodeKind::Backdrop, [0., 0.], Join::Free);
        arrange(&mut g);
        for (i, a) in g.nodes.iter().enumerate() {
            for b in &g.nodes[i + 1..] {
                assert!((a.position[0] - b.position[0]).abs() >= STEP[0] || (a.position[1] - b.position[1]).abs() >= STEP[1], "{a:?} {b:?}");
            }
            for f in a.inputs.iter().flatten() {
                assert!(find(&g, *f).unwrap().position[0] < a.position[0]);
            }
        }
        let row = |id| find(&g, id).unwrap().position[1];
        assert!(row(1) == row(2) && row(2) == row(3) && row(3) == row(m), "the main chain is one line");
    }

    #[test]
    fn the_pointer_finds_what_it_is_on() {
        let g = chain();
        let p = Places { g: &g, view: View::fit(&g, 900., 400.) };
        let two = find(&g, 2).unwrap();
        let (x, y, w, h) = p.node(two);
        assert_eq!(p.hit(x + w / 2., y + h / 2.), Some(Spot::Node(2)));
        let out = p.output(two);
        assert_eq!(p.hit(out.0 + 2., out.1), Some(Spot::Out(2)));
        let into = p.input(two, 0);
        assert_eq!(p.hit(into.0 - 2., into.1), Some(Spot::In(2, 0)));
        let mid = along(&p.wire(2, 0).unwrap(), 0.5);
        assert_eq!(p.hit(mid.0, mid.1 + 1.), Some(Spot::Wire(2, 0)));
        let r = p.film().unwrap();
        assert_eq!(p.hit(r.0 + 10., r.1 + 5.), Some(Spot::Film));
        assert_eq!(p.hit(2., 2.), None);
        assert_eq!(p.inside((0., 0.), (900., 400.)).len(), 3);
        let back = p.view.back(p.view.out([33., 44.]).0, p.view.out([33., 44.]).1);
        assert!((back[0] - 33.).abs() < 1e-3 && (back[1] - 44.).abs() < 1e-3);
    }

    #[test]
    fn zooming_holds_the_point_under_the_pointer() {
        let mut v = View { x: 10., y: 20., zoom: 1., spread: 1.3 };
        let p = v.back(300., 200.);
        v.zoom_at(1.4, 300., 200.);
        let q = v.out(p);
        assert!((q.0 - 300.).abs() < 1e-2 && (q.1 - 200.).abs() < 1e-2);
    }

    #[test]
    fn a_connection_goes_around_the_nodes_between() {
        let mut g = chain();
        let blur = g.nodes[1].id;
        let end = g.output;
        connect(&mut g, 1, end, 0).unwrap();
        let p = Places { g: &g, view: View { x: 0., y: 0., zoom: 1., spread: 1. } };
        let (l, t, w, h) = p.node(find(&g, blur).unwrap());
        let c = p.wire(end, 0).unwrap();
        for k in 0..=60 {
            let (x, y) = along(&c, k as f32 / 60.);
            assert!(!((l..l + w).contains(&x) && (t..t + h).contains(&y)), "{x} {y}");
        }
    }

    #[test]
    fn a_new_node_comes_into_view() {
        let mut v = View { x: 0., y: 0., zoom: 1., spread: 1. };
        v.reveal([100., 40.], 800., 400.);
        assert_eq!((v.x, v.y), (0., 0.), "what can be seen does not move");
        v.reveal([760., 200.], 800., 400.);
        let (x, y) = v.out([760., 200.]);
        assert!(x + WIDE <= 780.1 && y + HIGH + FOOT <= 380.1);
        v.reveal([-300., 0.], 800., 400.);
        assert!((v.out([-300., 0.]).0 - 20.).abs() < 0.1);
    }

    #[test]
    fn everything_fits_with_its_connections() {
        let mut g = chain();
        let end = g.output;
        connect(&mut g, 1, end, 0).unwrap();
        let view = View::fit(&g, 700., 160.);
        let p = Places { g: &g, view };
        let c = p.wire(end, 0).unwrap();
        assert!((0..=40).map(|k| along(&c, k as f32 / 40.).1).all(|y| (0.0..=160.).contains(&y)));
        assert!(g.nodes.iter().map(|n| p.node(n)).all(|(x, y, w, h)| x >= 20. && y >= 0. && x + w <= 700. && y + h + FOOT <= 160.));
        let (x, _, w, _) = p.film().unwrap();
        assert!((x + w - 680.).abs() < 1., "a graph takes the whole width");
    }
}
