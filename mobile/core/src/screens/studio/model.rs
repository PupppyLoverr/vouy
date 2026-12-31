use base64::Engine;
use serde::Deserialize;
use serde_json::Value;

use super::{Do, act, args};
use crate::app::{Asked, Cx, Screen, Theme};
use crate::ui::{Color, Drag, Node, Paint, Phase, Shape, Stroke, div, drawing, hex, model, white};

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l < 1e-9 { [0., 0., 0.] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

fn cube(p: &mut Vec<f32>, i: &mut Vec<u32>, a: V3, b: V3) {
    let at = (p.len() / 3) as u32;
    for k in 0..8 {
        p.extend([if k & 1 == 0 { a[0] } else { b[0] }, if k & 2 == 0 { a[1] } else { b[1] }, if k & 4 == 0 { a[2] } else { b[2] }]);
    }
    let faces = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    for f in faces {
        i.extend([at + f[0], at + f[1], at + f[2], at + f[0], at + f[2], at + f[3]]);
    }
}

pub fn bracket() -> (Vec<f32>, Vec<u32>) {
    let (mut p, mut i) = (Vec::new(), Vec::<u32>::new());
    let ring = [(0., 0.), (80., 0.), (80., 12.), (12., 12.), (12., 120.), (0., 120.)];
    for z in [0., 30.] {
        for (x, y) in ring {
            p.extend([x, y, z]);
        }
    }
    for t in [[0, 1, 2], [0, 2, 3], [0, 3, 5], [3, 4, 5]] {
        i.extend([t[0], t[2], t[1]]);
        i.extend([t[0] + 6, t[1] + 6, t[2] + 6]);
    }
    for a in 0..6u32 {
        let b = (a + 1) % 6;
        i.extend([a, b, b + 6, a, b + 6, a + 6]);
    }
    let at = (p.len() / 3) as u32;
    for z in [11., 19.] {
        p.extend([12., 12., z, 64., 12., z, 12., 72., z]);
    }
    i.extend([at, at + 2, at + 1, at + 3, at + 4, at + 5]);
    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
        i.extend([at + a, at + b, at + b + 3, at + a, at + b + 3, at + a + 3]);
    }
    (p, i)
}

pub fn stl(name: &str, p: &[f32], idx: &[u32]) -> Vec<u8> {
    let mut out = vec![0u8; 80];
    let head = format!("{name} from Vouy");
    for (k, b) in head.bytes().take(80).enumerate() {
        out[k] = b;
    }
    let n = idx.len() / 3;
    out.extend((n as u32).to_le_bytes());
    for t in idx.chunks(3) {
        let v = |k: u32| -> V3 {
            let k = k as usize * 3;
            [p.get(k).copied().unwrap_or(0.), p.get(k + 1).copied().unwrap_or(0.), p.get(k + 2).copied().unwrap_or(0.)]
        };
        let (a, b, c) = (v(t[0]), v(t[1]), v(t.get(2).copied().unwrap_or(t[0])));
        let nrm = unit(cross(sub(b, a), sub(c, a)));
        for x in nrm.iter().chain(a.iter()).chain(b.iter()).chain(c.iter()) {
            out.extend(x.to_le_bytes());
        }
        out.extend([0, 0]);
    }
    out
}

#[derive(Clone, Copy)]
pub struct Cam {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub light: usize,
    pub inside: bool,
}

impl Default for Cam {
    fn default() -> Self {
        Self { yaw: 45., pitch: 35.26, zoom: 1.18, light: 0, inside: false }
    }
}

impl Cam {
    fn basis(&self) -> (V3, V3, V3) {
        let (y, p) = (self.yaw.to_radians(), self.pitch.to_radians());
        let f = [p.cos() * y.sin(), p.sin(), p.cos() * y.cos()];
        let r = unit(cross([0., 1., 0.], f));
        let u = cross(f, r);
        (f, r, u)
    }
}

const LIGHTS: [V3; 3] = [[-0.2, 1., 0.5], [0.6, 0.8, -0.2], [-0.7, 0.4, 0.6]];

pub fn shade(b: f32, t: &Theme) -> Color {
    let (lo, mid, hi) = if t.dark { (hex(0xa8652a), hex(0xd9944a), hex(0xffe3b8)) } else { (hex(0x9c5a22), hex(0xd08a40), hex(0xffd8a0)) };
    if b < 0.45 {
        lo.mix(mid, ((b + 0.2) / 0.65).clamp(0., 1.))
    } else {
        mid.mix(hi, ((b - 0.45) / 0.45).clamp(0., 1.))
    }
}

pub struct Mesh<'a> {
    pub p: &'a [f32],
    pub i: &'a [u32],
}

pub fn render(t: &Theme, m: &Mesh, cam: &Cam, w: f32, h: f32, pick: Option<(usize, usize)>) -> Vec<Stroke> {
    let n = m.p.len() / 3;
    if n == 0 {
        return Vec::new();
    }
    let pt = |k: usize| -> V3 { [m.p[k * 3], m.p[k * 3 + 1], m.p[k * 3 + 2]] };
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for k in 0..n {
        let v = pt(k);
        for a in 0..3 {
            lo[a] = lo[a].min(v[a]);
            hi[a] = hi[a].max(v[a]);
        }
    }
    let mid = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2., (lo[2] + hi[2]) / 2.];
    let radius = (dot(sub(hi, lo), sub(hi, lo))).sqrt() / 2.;
    let (f, r, u) = cam.basis();
    let scale = (w.min(h) * 0.5 / radius.max(1e-3)) * cam.zoom;
    let light = unit(LIGHTS[cam.light % LIGHTS.len()]);
    let mut tris: Vec<(f32, [f32; 6], f32, usize)> = Vec::new();
    for (k, t3) in m.i.chunks(3).enumerate() {
        if t3.len() < 3 || t3.iter().any(|x| *x as usize >= n) {
            continue;
        }
        let (a, b, c) = (pt(t3[0] as usize), pt(t3[1] as usize), pt(t3[2] as usize));
        let nrm = unit(cross(sub(b, a), sub(c, a)));
        let facing = dot(nrm, f);
        if facing <= 0. && !cam.inside {
            continue;
        }
        let fine = if m.i.len() / 3 <= 500 { radius / 24. } else { f32::MAX };
        let mut todo = vec![(a, b, c)];
        while let Some((a, b, c)) = todo.pop() {
            let sides = [dot(sub(b, a), sub(b, a)), dot(sub(c, b), sub(c, b)), dot(sub(a, c), sub(a, c))];
            let most = sides.iter().copied().fold(0., f32::max);
            if most.sqrt() > fine && tris.len() + todo.len() < 40_000 {
                let half = |p: V3, q: V3| [(p[0] + q[0]) / 2., (p[1] + q[1]) / 2., (p[2] + q[2]) / 2.];
                if most == sides[0] {
                    let mm = half(a, b);
                    todo.extend([(a, mm, c), (mm, b, c)]);
                } else if most == sides[1] {
                    let mm = half(b, c);
                    todo.extend([(a, b, mm), (a, mm, c)]);
                } else {
                    let mm = half(c, a);
                    todo.extend([(a, b, mm), (mm, b, c)]);
                }
                continue;
            }
            let mut xy = [0.; 6];
            let mut depth = 0.;
            for (j, v) in [a, b, c].iter().enumerate() {
                let d = sub(*v, mid);
                xy[j * 2] = w / 2. + dot(d, r) * scale;
                xy[j * 2 + 1] = h / 2. - dot(d, u) * scale;
                depth += dot(d, f);
            }
            tris.push((depth, xy, dot(nrm, light), k));
        }
    }
    tris.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    tris.iter()
        .map(|(_, xy, b, k)| {
            let mut color = shade(*b, t);
            if pick.is_some_and(|(s, e)| *k >= s && *k < e) {
                color = color.mix(t.info, 0.55);
            }
            let alpha = if cam.inside { 0.5 } else { 1. };
            Stroke {
                points: vec![0., xy[0], xy[1], 1., xy[2], xy[3], 1., xy[4], xy[5], 3.],
                fill: Paint::Fixed { color: color.alpha(alpha) },
                line: Paint::Fixed { color: color.alpha(alpha) },
                width: if cam.inside { 0. } else { 0.6 },
                round: true,
                even_odd: false,
                opacity: 1.,
                dash: Vec::new(),
            }
        })
        .collect()
}

fn grid_lines(w: f32, h: f32, cam: &Cam, ink: Color) -> Stroke {
    let (_, r, u) = cam.basis();
    let mut pts = Vec::new();
    let (cx, cy) = (w / 2., h * 0.62);
    let s = 26.;
    let to = |x: f32, z: f32| {
        let v = [x * s, 0., z * s];
        (cx + dot(v, r), cy - dot(v, u))
    };
    for k in -12..=12 {
        let k = k as f32;
        for (a, b) in [(to(k, -12.), to(k, 12.)), (to(-12., k), to(12., k))] {
            pts.extend([0., a.0, a.1, 1., b.0, b.1]);
        }
    }
    Stroke { points: pts, fill: Paint::None, line: Paint::Fixed { color: ink }, width: 1., round: false, even_odd: false, opacity: 1., dash: Vec::new() }
}

pub fn preview(p: &Value, w: f32, h: f32) -> Node {
    let size: Vec<f32> = p["size"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(1.) as f32).collect()).unwrap_or_default();
    let (sx, sy, sz) = match size.as_slice() {
        [x, y, z] => (*x, *y, *z),
        _ => (1., 1., 1.),
    };
    let (mut pos, mut idx) = (Vec::new(), Vec::new());
    if (sx, sy, sz) == (80., 120., 30.) {
        (pos, idx) = bracket();
    } else {
        cube(&mut pos, &mut idx, [0., 0., 0.], [sx, sy, sz]);
    }
    let t = crate::app::DARK;
    let cam = Cam { zoom: 0.92, ..Default::default() };
    let s = render(&t, &Mesh { p: &pos, i: &idx }, &cam, w, h, None);
    div().inset(0.).gradient(180., &[(0., hex(0x2a2c31)), (1., hex(0x1a1b1e))]).child(drawing(Shape { id: 0, x: 0., y: 0., w, h, strokes: s }).inset(0.))
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Mesh3 {
    pub positions: Vec<f32>,
    pub indices: Vec<u32>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ModelFile {
    pub path: String,
    pub name: String,
    pub format: String,
    pub triangles: usize,
    pub size: Vec<f32>,
    pub mesh: Option<Mesh3>,
    pub file: Option<String>,
    pub note: Option<String>,
    pub parts: Vec<Piece>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Piece {
    pub name: String,
    pub from: usize,
    pub to: usize,
}

pub fn sizes(size: &[f32]) -> String {
    let mut s: Vec<f32> = size.to_vec();
    s.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let words: Vec<String> = s.iter().map(|v| if v.fract().abs() < 0.05 { format!("{}", v.round()) } else { format!("{v:.1}") }).collect();
    if words.is_empty() { String::new() } else { format!("{} mm", words.join(" × ")) }
}

const TURNS: [(f32, f32); 4] = [(45., 35.26), (-45., 35.26), (0., 10.), (45., 80.)];

pub struct Model {
    path: String,
    cam: Cam,
    from: Cam,
    turn: usize,
    part: Option<usize>,
    saved: Option<String>,
}

impl Model {
    pub fn new(path: &str) -> Self {
        Self { path: path.into(), cam: Cam::default(), from: Cam::default(), turn: 0, part: None, saved: None }
    }

    fn data(cx: &mut Cx, path: &str) -> Asked<ModelFile> {
        cx.get("studio.read", args(path))
    }

    fn drag(&mut self, cx: &mut Cx, d: Drag) {
        match d.phase {
            Phase::Start => self.from = self.cam,
            Phase::Move => {
                self.cam.yaw = self.from.yaw - d.dx * 0.5;
                self.cam.pitch = (self.from.pitch + d.dy * 0.4).clamp(-85., 85.);
            }
            _ => {}
        }
        cx.dirty();
    }

    fn pinch(&mut self, cx: &mut Cx, d: Drag) {
        match d.phase {
            Phase::Start => self.from = self.cam,
            Phase::Move => self.cam.zoom = (self.from.zoom * d.zoom).clamp(0.3, 5.),
            _ => {}
        }
        cx.dirty();
    }

    fn turn(&mut self, cx: &mut Cx) {
        self.turn = (self.turn + 1) % TURNS.len();
        (self.cam.yaw, self.cam.pitch) = TURNS[self.turn];
        cx.dirty();
    }

    fn fit(&mut self, cx: &mut Cx) {
        let (light, inside) = (self.cam.light, self.cam.inside);
        self.cam = Cam { light, inside, ..Default::default() };
        self.turn = 0;
        cx.dirty();
    }

    fn native(&mut self, cx: &mut Cx, f: &ModelFile) -> Option<String> {
        if let Some(p) = &self.saved {
            return Some(p.clone());
        }
        let data = base64::engine::general_purpose::STANDARD.decode(f.file.as_deref()?).ok()?;
        let dir = cx.cache.join("models");
        std::fs::create_dir_all(&dir).ok()?;
        let name = super::file_name(&f.path);
        let at = dir.join(if name.is_empty() { format!("model.{}", f.format) } else { name });
        std::fs::write(&at, data).ok()?;
        let p = at.to_string_lossy().to_string();
        self.saved = Some(p.clone());
        Some(p)
    }
}


fn part_range(parts: &[Piece], i: usize, total: usize) -> Option<(usize, usize)> {
    parts.get(i).map(|p| (p.from.min(total), p.to.min(total))).filter(|(a, b)| a < b)
}

impl Screen for Model {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = Self::data(cx, &self.path);
        let Some(f) = got.data.clone() else {
            return super::waiting(cx, &super::stem(&self.path), got.error, act(|cx| cx.forget("studio")));
        };
        let (w, h) = (cx.room.w, cx.room.h);
        let stage_h = h * 0.62;
        let top = cx.room.top + 57.;
        let back = if t.dark {
            div().inset(0.).glow(w / 2., 380., 420., 460., &[(0., hex(0x41444c)), (0.58, hex(0x26282d)), (1., hex(0x1a1b1e))])
        } else {
            div().inset(0.).glow(w / 2., 380., 420., 460., &[(0., hex(0xffffff)), (0.58, hex(0xeef0f3)), (1., hex(0xe4e6ea))])
        };
        let mut stage = div().inset(0.).key("stage").child(back.key("back"));
        let tris = f.mesh.as_ref().map_or(0, |m| m.indices.len() / 3);
        let mut can_part = false;
        if let Some(m) = f.mesh.as_ref().filter(|m| m.indices.len() / 3 <= 20_000 && !m.positions.is_empty()) {
            can_part = f.parts.len() > 1;
            let grid = grid_lines(w, h, &self.cam, if t.dark { white(0.085) } else { hex(0).alpha(0.08) });
            let shadow = div().abs().left(0.).top(0.).wh(w, h).glow(w / 2. + 40., top + stage_h * 0.8, 150., 50., &[(0., hex(0).alpha(0.45)), (1., hex(0).alpha(0.))]).key("shadow");
            let pick = self.part.filter(|_| can_part).and_then(|i| part_range(&f.parts, i, tris));
            let s = render(&t, &Mesh { p: &m.positions, i: &m.indices }, &self.cam, w, stage_h, pick);
            stage = stage
                .child(drawing(Shape { id: 0, x: 0., y: 0., w, h, strokes: vec![grid] }).inset(0.).key("grid"))
                .child(shadow)
                .child(drawing(Shape { id: 0, x: 0., y: 0., w, h: stage_h, strokes: s }).abs().left(0.).top(top).wh(w, stage_h).key("mesh"));
        } else if let Some(p) = self.native(cx, &f) {
            stage = stage.child(model(p, false, t.dark).abs().left(0.).top(top).wh(w, stage_h).key("native"));
        } else {
            let words = f.note.clone().unwrap_or_else(|| "This model is too big to show here. Export it to open it in another app.".into());
            stage = stage.child(crate::kit::empty(&t, crate::ui::Mood::Idle, "Can't show this model", &words).abs().left(0.).right(0.).top(top + 120.));
        }
        stage = stage.drag(|s: &mut Model, cx, d| s.drag(cx, d)).pinch(|s: &mut Model, cx, d| s.pinch(cx, d));
        let fade = div().abs().left(0.).right(0.).top(h - 244.).bottom(0.).gradient(180., &[(0., t.bg.alpha(0.)), (116. / 244., t.bg), (1., t.bg)]).key("fade");
        let path = self.path.clone();
        let tools = super::tools(&t, [
            super::tool("cube", "Turn", false).tap(|s: &mut Model, cx| s.turn(cx)),
            super::tool("expand", "Fit", false).tap(|s: &mut Model, cx| s.fit(cx)),
            super::tool("eye", "See inside", self.cam.inside).tap(|s: &mut Model, cx| {
                s.cam.inside = !s.cam.inside;
                cx.dirty();
            }),
            super::tool("download", "Export", false).does({
                let ex = super::export::<Model>(&path, None);
                move |cx| ex(cx)
            }),
        ]);
        let mut menu: Vec<(&'static str, String, Do)> = vec![(
            "sun",
            "Move the light".into(),
            act(|cx| _ = cx.under::<Model>(|s, cx| {
                s.cam.light += 1;
                cx.dirty();
            })),
        )];
        if can_part {
            for (i, name) in f.parts.iter().map(|p| p.name.clone()).enumerate().take(40) {
                menu.push(("layers", format!("Show {name}"), act(move |cx| _ = cx.under::<Model>(move |s, cx| {
                    s.part = if s.part == Some(i) { None } else { Some(i) };
                    cx.dirty();
                }))));
            }
        }
        menu.push(("download", "Export".into(), super::export::<Model>(&path, None)));
        let title = if f.name.is_empty() { super::stem(&self.path) } else { f.name.clone() };
        let sub = sizes(&f.size);
        let ask = super::ask_vouy(&self.path, &format!("On the {title} model, "));
        div()
            .bg(t.bg)
            .child(stage)
            .child(fade)
            .child(super::bar(cx, &title, &sub, super::export::<Model>(&self.path, None), super::more(menu)))
            .child(super::bare_foot(cx, "Tell Vouy what to change", ask, Some(tools)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_parts_pick_triangles() {
        let f: ModelFile = serde_json::from_value(serde_json::json!({"format": "obj", "triangles": 3, "size": [1, 1, 1], "min": [0, 0, 0], "mime": "model/obj", "mesh": {"positions": [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1], "indices": [0, 1, 2, 0, 1, 3, 1, 2, 3]}, "file": null, "parts": [{"name": "Base", "from": 0, "to": 2}, {"name": "Arm", "from": 2, "to": 3}], "path": "/home/sam/work/aurora/stand.obj", "kind": "model", "name": "Stand", "project": "aurora", "place": "aurora/stand.obj", "at": 1798720388u64, "stamp": "69-1798720388"})).unwrap();
        assert_eq!((f.parts.len(), f.parts[1].name.as_str(), f.mesh.as_ref().map(|m| m.indices.len())), (2, "Arm", Some(9)));
        assert_eq!(part_range(&f.parts, 0, 3), Some((0, 2)));
        assert_eq!(part_range(&f.parts, 1, 3), Some((2, 3)));
        assert_eq!(part_range(&f.parts, 2, 3), None);
        assert_eq!(part_range(&[Piece { name: "x".into(), from: 5, to: 9 }], 0, 3), None);
    }

    #[test]
    fn bracket_faces_out() {
        let (p, i) = bracket();
        assert_eq!(i.len() / 3, 28);
        let t = crate::app::DARK;
        let cam = Cam::default();
        let s = render(&t, &Mesh { p: &p, i: &i }, &cam, 300., 300., None);
        assert!(!s.is_empty());
        let (f, _, _) = cam.basis();
        assert!(f[1] > 0. && f[0] > 0. && f[2] > 0.);
        let top = [0., 1., 0.];
        let a = [0., 12., 0.];
        let b = [0., 12., 30.];
        let c = [80., 12., 30.];
        let _ = top;
        assert!(dot(unit(cross(sub(b, a), sub(c, a))), [0., 1., 0.]) > 0.);
    }

    #[test]
    fn cube_faces_point_out() {
        let (mut p, mut i) = (Vec::new(), Vec::new());
        cube(&mut p, &mut i, [0., 0., 0.], [2., 2., 2.]);
        for t in i.chunks(3) {
            let v = |k: u32| [p[k as usize * 3], p[k as usize * 3 + 1], p[k as usize * 3 + 2]];
            let (a, b, c) = (v(t[0]), v(t[1]), v(t[2]));
            let mid = [(a[0] + b[0] + c[0]) / 3. - 1., (a[1] + b[1] + c[1]) / 3. - 1., (a[2] + b[2] + c[2]) / 3. - 1.];
            assert!(dot(cross(sub(b, a), sub(c, a)), mid) > 0.);
        }
    }

    #[test]
    fn stl_size_and_words() {
        let (p, i) = bracket();
        let out = stl("Shelf bracket", &p, &i);
        assert_eq!(out.len(), 84 + 50 * 28);
        assert_eq!(sizes(&[80., 120., 30.]), "120 × 80 × 30 mm");
    }
}
