use std::collections::HashMap;
use std::path::Path;

use base64::Engine as _;
use serde_json::{Value, json};

use super::{ext, read_bytes};

const MESH: usize = 100_000;
const BIG: u64 = 64 << 20;

#[derive(Default)]
struct Mesh {
    points: Vec<[f32; 3]>,
    tris: Vec<[u32; 3]>,
    parts: Vec<(String, usize)>,
}

impl Mesh {
    fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let first = *self.points.first()?;
        Some(self.points.iter().fold((first, first), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1]), lo[2].min(p[2])], [hi[0].max(p[0]), hi[1].max(p[1]), hi[2].max(p[2])])))
    }
}

struct Points {
    mesh: Mesh,
    seen: HashMap<[u32; 3], u32>,
}

impl Points {
    fn add(&mut self, p: [f32; 3]) -> u32 {
        let key = p.map(f32::to_bits);
        if let Some(i) = self.seen.get(&key) {
            return *i;
        }
        let i = self.mesh.points.len() as u32;
        self.mesh.points.push(p);
        self.seen.insert(key, i);
        i
    }
}

fn stl(b: &[u8]) -> Result<Mesh, String> {
    let mut pts = Points { mesh: Mesh::default(), seen: HashMap::new() };
    let binary = b.len() >= 84 && {
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        84 + n * 50 == b.len()
    };
    if binary {
        let n = (b.len() - 84) / 50;
        for t in 0..n {
            let at = 84 + t * 50 + 12;
            let v = |k: usize| {
                let o = at + k * 12;
                let f = |j: usize| f32::from_le_bytes([b[o + j], b[o + j + 1], b[o + j + 2], b[o + j + 3]]);
                [f(0), f(4), f(8)]
            };
            let tri = [pts.add(v(0)), pts.add(v(1)), pts.add(v(2))];
            pts.mesh.tris.push(tri);
        }
        return Ok(pts.mesh);
    }
    let text = String::from_utf8_lossy(b);
    let mut face = vec![];
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("vertex") => {}
            Some("solid") => {
                let name = line.trim_start().strip_prefix("solid").unwrap_or_default().trim().to_string();
                pts.mesh.parts.push((name, pts.mesh.tris.len()));
                continue;
            }
            _ => continue,
        }
        let xyz: Vec<f32> = w.filter_map(|n| n.parse().ok()).collect();
        if xyz.len() == 3 {
            face.push(pts.add([xyz[0], xyz[1], xyz[2]]));
        }
        if face.len() == 3 {
            pts.mesh.tris.push([face[0], face[1], face[2]]);
            face.clear();
        }
    }
    if pts.mesh.tris.is_empty() { Err("This STL file has no triangles.".into()) } else { Ok(pts.mesh) }
}

fn obj(text: &str) -> Result<Mesh, String> {
    let mut m = Mesh::default();
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let xyz: Vec<f32> = w.take(3).filter_map(|n| n.parse().ok()).collect();
                if xyz.len() == 3 {
                    m.points.push([xyz[0], xyz[1], xyz[2]]);
                }
            }
            Some(k @ ("o" | "g")) => {
                let name = line.trim_start()[k.len()..].trim().to_string();
                if k == "o" || m.parts.last().is_none_or(|p| p.1 != m.tris.len()) {
                    m.parts.push((name, m.tris.len()));
                } else if let Some(last) = m.parts.last_mut().filter(|p| p.0.is_empty()) {
                    last.0 = name;
                }
            }
            Some("f") => {
                let n = m.points.len() as i64;
                let idx: Vec<u32> = w
                    .filter_map(|t| t.split('/').next()?.parse::<i64>().ok())
                    .filter_map(|i| {
                        let i = if i < 0 { n + i } else { i - 1 };
                        (0..n).contains(&i).then_some(i as u32)
                    })
                    .collect();
                for k in 1..idx.len().saturating_sub(1) {
                    m.tris.push([idx[0], idx[k], idx[k + 1]]);
                }
            }
            _ => {}
        }
    }
    if m.tris.is_empty() { Err("This OBJ file has no faces.".into()) } else { Ok(m) }
}

const MOST_PARTS: usize = 500;

fn parts(m: &Mesh) -> Value {
    let mut out = vec![];
    for (i, (name, from)) in m.parts.iter().enumerate() {
        let to = m.parts.get(i + 1).map_or(m.tris.len(), |n| n.1);
        if to > *from {
            let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
            let name = if name.is_empty() { format!("Part {}", out.len() + 1) } else { name };
            out.push(json!({"name": name, "from": from, "to": to}));
        }
    }
    if out.len() < 2 {
        return json!([]);
    }
    out.truncate(MOST_PARTS);
    json!(out)
}

fn gltf_doc(path: &Path, b: &[u8]) -> Option<Value> {
    if ext(path) == "gltf" {
        return serde_json::from_slice(b).ok();
    }
    if b.len() < 20 || &b[..4] != b"glTF" {
        return None;
    }
    let len = u32::from_le_bytes([b[12], b[13], b[14], b[15]]) as usize;
    serde_json::from_slice(b.get(20..20 + len)?).ok()
}

fn gltf_facts(doc: &Value) -> (usize, Option<([f64; 3], [f64; 3])>) {
    let acc = |i: &Value| i.as_u64().and_then(|i| doc["accessors"].get(i as usize));
    let (mut tris, mut lo, mut hi) = (0usize, [f64::MAX; 3], [f64::MIN; 3]);
    for prim in doc["meshes"].as_array().into_iter().flatten().flat_map(|m| m["primitives"].as_array().into_iter().flatten()) {
        let pos = acc(&prim["attributes"]["POSITION"]);
        let count = acc(&prim["indices"]).or(pos).and_then(|a| a["count"].as_u64()).unwrap_or(0) as usize;
        tris += count / 3;
        if let Some(p) = pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p["min"][k].as_f64().unwrap_or(f64::MAX));
                hi[k] = hi[k].max(p["max"][k].as_f64().unwrap_or(f64::MIN));
            }
        }
    }
    (tris, (lo[0] <= hi[0]).then_some((lo, hi)))
}

fn round(v: f64) -> Value {
    let r = (v * 100.).round() / 100.;
    if r.fract() == 0. { json!(r as i64) } else { json!(r) }
}

struct Facts {
    tris: usize,
    lo: [f64; 3],
    hi: [f64; 3],
    mesh: Option<Mesh>,
}

fn facts(path: &Path, b: &[u8]) -> Result<Facts, String> {
    let mesh = match ext(path).as_str() {
        "stl" => Some(stl(b)?),
        "obj" => Some(obj(&String::from_utf8_lossy(b))?),
        _ => None,
    };
    if let Some(m) = mesh {
        let (lo, hi) = m.bounds().unwrap_or_default();
        return Ok(Facts { tris: m.tris.len(), lo: lo.map(f64::from), hi: hi.map(f64::from), mesh: Some(m) });
    }
    let doc = gltf_doc(path, b).ok_or("This model file can't be read.")?;
    let (tris, b) = gltf_facts(&doc);
    let (lo, hi) = b.unwrap_or(([0.; 3], [0.; 3]));
    Ok(Facts { tris, lo, hi, mesh: None })
}

fn span(f: &Facts) -> [Value; 3] {
    [0, 1, 2].map(|k| round(f.hi[k] - f.lo[k]))
}

pub fn preview(path: &Path) -> Value {
    let Ok(b) = read_bytes(path, 16 << 20) else { return Value::Null };
    match facts(path, &b) {
        Ok(f) => json!({"triangles": f.tris, "size": (span(&f))}),
        Err(_) => Value::Null,
    }
}

pub fn read(path: &Path, most_file: u64) -> Result<Value, String> {
    let b = read_bytes(path, BIG)?;
    let f = facts(path, &b)?;
    let format = ext(path);
    let mime = match format.as_str() {
        "stl" => "model/stl",
        "obj" => "model/obj",
        "glb" => "model/gltf-binary",
        _ => "model/gltf+json",
    };
    let mut out = json!({"format": format, "triangles": f.tris, "size": (span(&f)), "min": f.lo.map(round), "mime": mime, "mesh": null, "file": null, "parts": []});
    match f.mesh.filter(|m| m.tris.len() <= MESH) {
        Some(m) => {
            let positions: Vec<Value> = m.points.iter().flat_map(|p| p.map(|v| round(v as f64))).collect();
            let indices: Vec<u32> = m.tris.iter().flatten().copied().collect();
            out["mesh"] = json!({"positions": positions, "indices": indices});
            out["parts"] = parts(&m);
        }
        None if (b.len() as u64) <= most_file => out["file"] = json!(base64::engine::general_purpose::STANDARD.encode(&b)),
        None => out["note"] = json!("This model is too big to send to the phone. Export it to share it."),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binary_stl(tris: &[[[f32; 3]; 3]]) -> Vec<u8> {
        let mut b = vec![0u8; 80];
        b.extend((tris.len() as u32).to_le_bytes());
        for t in tris {
            b.extend([0u8; 12]);
            for v in t {
                for f in v {
                    b.extend(f.to_le_bytes());
                }
            }
            b.extend([0u8; 2]);
        }
        b
    }

    #[test]
    fn stl_and_obj_become_shared_points_and_triangles() {
        let b = binary_stl(&[[[0., 0., 0.], [120., 0., 0.], [0., 80., 30.]], [[120., 0., 0.], [0., 80., 30.], [120., 80., 0.]]]);
        let f = facts(Path::new("a.stl"), &b).unwrap();
        assert_eq!((f.tris, f.mesh.as_ref().unwrap().points.len()), (2, 4));
        assert_eq!([f.hi[0] - f.lo[0], f.hi[1] - f.lo[1], f.hi[2] - f.lo[2]], [120., 80., 30.]);
        let ascii = "solid x\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid\n";
        assert_eq!(facts(Path::new("a.stl"), ascii.as_bytes()).unwrap().tris, 1);
        let quad = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1/1 2/2 3/3 -1\n";
        let m = obj(quad).unwrap();
        assert_eq!(m.tris, vec![[0, 1, 2], [0, 2, 3]]);
        assert!(obj("v 0 0 0\n").is_err());
    }

    #[test]
    fn named_groups_become_parts_to_tap() {
        let o = obj("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\no Bracket\ng\nf 1 2 3\nf 1 2 4\no Gusset\nf 2 3 4\n").unwrap();
        assert_eq!(parts(&o), json!([{"name": "Bracket", "from": 0, "to": 2}, {"name": "Gusset", "from": 2, "to": 3}]));
        let one = obj("v 0 0 0\nv 1 0 0\nv 0 1 0\ng only\nf 1 2 3\n").unwrap();
        assert_eq!(parts(&one), json!([]));
        let tri = "facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\n";
        let two = format!("solid base\n{tri}endsolid base\nsolid\n{tri}{tri}endsolid\n");
        assert_eq!(parts(&stl(two.as_bytes()).unwrap()), json!([{"name": "base", "from": 0, "to": 1}, {"name": "Part 2", "from": 1, "to": 3}]));
    }

    #[test]
    fn gltf_gives_its_size_from_the_accessors() {
        let doc = json!({"meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}], "accessors": [{"count": 4, "min": [0, 0, 0], "max": [1, 2, 3]}, {"count": 6}]});
        let (tris, b) = gltf_facts(&doc);
        assert_eq!((tris, b), (2, Some(([0., 0., 0.], [1., 2., 3.]))));
        let dir = std::env::temp_dir().join(format!("vouy-model-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("m.gltf");
        std::fs::write(&path, doc.to_string()).unwrap();
        let v = read(&path, 8 << 20).unwrap();
        assert_eq!(v["size"], json!([1, 2, 3]));
        assert!(v["file"].is_string() && v["mesh"].is_null());
        let stl_path = dir.join("m.stl");
        std::fs::write(&stl_path, binary_stl(&[[[0., 0., 0.], [1.5, 0., 0.], [0., 1., 0.]]])).unwrap();
        let s = read(&stl_path, 8 << 20).unwrap();
        assert_eq!(s["mesh"]["indices"], json!([0, 1, 2]));
        assert_eq!(s["mesh"]["positions"][3], json!(1.5));
        let _ = std::fs::remove_dir_all(dir);
    }
}
