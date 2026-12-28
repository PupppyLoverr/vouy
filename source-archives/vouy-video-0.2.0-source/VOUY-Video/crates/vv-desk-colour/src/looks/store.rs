//! Every look that can be put on a clip: those of the library, its LUTs, and what the user saved or added.
//!
//! A look is a stack of effects. Which look a clip has is not written down anywhere: the effects are compared with the
//! known looks, so undo, copies and other programs cannot get it wrong.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use parking_lot::RwLock;
use vv_core::edit::Target;
use vv_core::model::Clip;
use vv_core::registry::{self, ParamKind};
use vv_core::{Command, Param, ParamMap, Value};
use vv_engine::Session;
use vv_engine::library::{self, Kind};

use super::super::colour::grade::{self, Run};

/// Effects and their settings, first to last.
pub type Stack = Vec<(String, ParamMap)>;

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A stack of effects from the library.
    BuiltIn(Stack),
    /// A LUT of the library. Its file is written when it is first used.
    BuiltInLut,
    /// A grade the user saved, and its file.
    Own(Stack, PathBuf),
    /// A .cube file the user added.
    OwnLut(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub id: String,
    pub name: String,
    pub category: String,
    /// Name, category and tags in lower case, for the search.
    words: String,
    pub source: Source,
}

impl Look {
    fn new(id: String, name: &str, category: &str, tags: &str, source: Source) -> Self {
        Self { id, name: name.into(), category: category.into(), words: format!("{name} {category} {tags}").to_lowercase(), source }
    }

    pub fn is_lut(&self) -> bool {
        matches!(self.source, Source::BuiltInLut | Source::OwnLut(_))
    }

    pub fn is_own(&self) -> bool {
        self.file().is_some()
    }

    /// The file of a look the user can rename and remove.
    pub fn file(&self) -> Option<&Path> {
        match &self.source {
            Source::Own(_, p) | Source::OwnLut(p) => Some(p),
            _ => None,
        }
    }

    fn stack(&self) -> Option<&Stack> {
        match &self.source {
            Source::BuiltIn(s) | Source::Own(s, _) => Some(s),
            _ => None,
        }
    }

    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|w| self.words.contains(w))
    }
}

/// The group of what the user made.
pub const OWN: &str = "Yours";

static BUILT_IN: LazyLock<Vec<Look>> = LazyLock::new(|| {
    let looks = library::search(Some(Kind::Look), "")
        .into_iter()
        .filter_map(|a| Some(Look::new(a.id.clone(), &a.name, &a.category, &a.tags.join(" "), Source::BuiltIn(library::look(&a.id)?))));
    let luts = library::search(Some(Kind::Lut), "").into_iter().map(|a| Look::new(a.id.clone(), &a.name, &a.category, &a.tags.join(" "), Source::BuiltInLut));
    let mut all: Vec<Look> = looks.collect();
    all.sort_by(|a, b| a.category.cmp(&b.category));
    let mut luts: Vec<Look> = luts.collect();
    luts.sort_by(|a, b| a.category.cmp(&b.category));
    all.extend(luts);
    all
});

static MINE: RwLock<Option<Arc<Vec<Look>>>> = RwLock::new(None);

/// What the user saved, newest first. Empty until [`load`] has run.
pub fn mine() -> Arc<Vec<Look>> {
    MINE.read().clone().unwrap_or_default()
}

/// Everything, the user's own first.
pub fn all() -> Vec<Look> {
    mine().iter().chain(BUILT_IN.iter()).cloned().collect()
}

pub fn by_id(id: &str) -> Option<Look> {
    mine().iter().chain(BUILT_IN.iter()).find(|l| l.id == id).cloned()
}

/// Where the user's own looks are kept.
pub fn folder(session: &Session) -> PathBuf {
    session.folders().data.join("looks")
}

/// Names the user gave to looks, by file name. The files keep theirs, since projects refer to LUTs by path.
fn names(dir: &Path) -> BTreeMap<String, String> {
    std::fs::read(dir.join(NAMES)).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default()
}

const NAMES: &str = ".names";

/// Reads the user's looks again. A file that is broken is left out.
pub fn load(dir: &Path) {
    let names = names(dir);
    let mut found: Vec<(std::time::SystemTime, Look)> = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let time = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        let Some(name) = path.file_stem().and_then(|n| n.to_str()).map(String::from) else { continue };
        let source = match path.extension().and_then(|e| e.to_str()) {
            Some("cube") => Source::OwnLut(path.clone()),
            Some("json") => match std::fs::read(&path).ok().and_then(|d| serde_json::from_slice::<Stack>(&d).ok()) {
                Some(stack) if !stack.is_empty() => Source::Own(stack, path.clone()),
                _ => continue,
            },
            _ => continue,
        };
        let id = id_of(&path);
        let name = names.get(id.trim_start_matches("own/")).cloned().unwrap_or(name);
        found.push((time, Look::new(id, &name, OWN, if matches!(source, Source::OwnLut(_)) { "lut cube own" } else { "own" }, source)));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    *MINE.write() = Some(Arc::new(found.into_iter().map(|f| f.1).collect()));
}

pub fn is_loaded() -> bool {
    MINE.read().is_some()
}

/// A file name for a look. Signs that a file system may refuse become dashes.
fn file_name(name: &str) -> Result<String, String> {
    let name: String = name.trim().chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).collect();
    let name = name.trim_matches(['.', ' ']).to_string();
    if name.is_empty() { Err("A look needs a name.".into()) } else { Ok(name) }
}

/// A path in `dir` that no other look uses.
fn free(dir: &Path, name: &str, ending: &str) -> PathBuf {
    let taken = |n: &str| ["cube", "json"].iter().any(|e| dir.join(format!("{n}.{e}")).exists());
    let name = std::iter::once(name.to_string()).chain((2..).map(|i| format!("{name} {i}"))).find(|n| !taken(n)).expect("the numbers never end");
    dir.join(format!("{name}.{ending}"))
}

/// Saves a grade as a look and returns its id.
pub fn save(dir: &Path, name: &str, stack: &Stack) -> Result<String, String> {
    let name = file_name(name)?;
    let write = || -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = free(dir, &name, "json");
        vv_core::persist::write_atomic(&path, &serde_json::to_vec_pretty(stack)?)?;
        Ok(path)
    };
    let path = write().map_err(|e| format!("The look could not be saved: {e}."))?;
    load(dir);
    Ok(id_of(&path))
}

pub fn id_of(path: &Path) -> String {
    format!("own/{}", path.file_name().and_then(|n| n.to_str()).unwrap_or_default())
}

/// Copies a .cube file into the user's looks, after checking that it can be read.
pub fn add_lut(dir: &Path, from: &Path) -> Result<PathBuf, String> {
    let named = from.file_name().and_then(|n| n.to_str()).unwrap_or("The file");
    let data = std::fs::read(from).map_err(|e| format!("{named} could not be opened: {e}."))?;
    vv_engine::render::Lut::parse_cube(&String::from_utf8_lossy(&data)).map_err(|e| format!("{named} is not a look this app can read. {e}"))?;
    let name = file_name(from.file_stem().and_then(|n| n.to_str()).unwrap_or("Look"))?;
    // The same file again needs no second copy.
    let same = mine()
        .iter()
        .filter_map(|l| l.file().map(Path::to_path_buf))
        .find(|p| p.extension().is_some_and(|e| e == "cube") && std::fs::read(p).is_ok_and(|d| d == data));
    if let Some(p) = same {
        return Ok(p);
    }
    let write = || -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = free(dir, &name, "cube");
        vv_core::persist::write_atomic(&path, &data)?;
        Ok(path)
    };
    let path = write().map_err(|e| format!("{named} could not be added: {e}."))?;
    load(dir);
    Ok(path)
}

/// Gives an own look another name.
pub fn rename(dir: &Path, look: &Look, name: &str) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("A look needs a name.".into());
    }
    let mut all = names(dir);
    all.insert(look.id.trim_start_matches("own/").into(), name.into());
    let data = serde_json::to_vec_pretty(&all).unwrap_or_default();
    vv_core::persist::write_atomic(&dir.join(NAMES), &data).map_err(|e| format!("The look could not be renamed: {e}."))?;
    load(dir);
    Ok(())
}

/// Removes a look and returns what [`put_back`] needs.
pub fn remove(dir: &Path, look: &Look) -> Result<(PathBuf, Vec<u8>), String> {
    let Some(path) = look.file() else { return Err("Only your own looks can be removed.".into()) };
    let gone = |e: std::io::Error| format!("The look could not be removed: {e}.");
    let data = std::fs::read(path).map_err(gone)?;
    std::fs::remove_file(path).map_err(gone)?;
    load(dir);
    Ok((path.to_path_buf(), data))
}

pub fn put_back(dir: &Path, (path, data): &(PathBuf, Vec<u8>)) -> Result<(), String> {
    vv_core::persist::write_atomic(path, data).map_err(|e| format!("The look could not be put back: {e}."))?;
    load(dir);
    Ok(())
}

/// The .cube file of a LUT. Writes those of the library on first use, so call it off the window thread.
pub fn cube_file(session: &Session, look: &Look) -> Result<PathBuf, String> {
    match &look.source {
        Source::OwnLut(p) => Ok(p.clone()),
        Source::BuiltInLut => library::write(&look.id, &session.folders().library()).map_err(|e| format!("The look could not be written: {e}.")),
        _ => Err("This look has no file of its own.".into()),
    }
}

/// Settings that say how much of an effect there is. Others, such as a size or a colour, stay when a look gets weaker.
fn is_amount(kind: &str, key: &str) -> bool {
    match kind {
        "color" => true,
        "gaussian_blur" | "tilt_shift" | "lens_blur" => key == "radius",
        "crt" => ["curve", "scanlines", "mask", "glow"].contains(&key),
        "spotlight" => ["dim", "gain"].contains(&key),
        "denoise" => ["luma", "chroma", "temporal"].contains(&key),
        "qualifier" => ["hue", "saturation", "exposure"].contains(&key),
        _ => ["amount", "intensity", "density", "dust", "scratches", "flicker", "weave", "fade", "tracking", "bleed", "scanlines", "split", "lines"]
            .contains(&key),
    }
}

fn amounts(kind: &str) -> Vec<&'static registry::ParamDef> {
    let Some(def) = registry::effect(kind) else { return vec![] };
    if let Some(mix) = def.param("mix") {
        return vec![mix];
    }
    def.params.iter().filter(|p| matches!(p.kind, ParamKind::Number { .. }) && is_amount(kind, p.key)).collect()
}

fn value(def: &registry::ParamDef, map: &ParamMap) -> f64 {
    map.get(def.key).map_or_else(|| def.default_value().num(), |p| p.value.num())
}

/// The settings of one effect of a look at a strength from 0 to 1.
pub fn scaled(kind: &str, params: &ParamMap, strength: f64) -> ParamMap {
    let mut out = params.clone();
    if strength >= 1. {
        return out;
    }
    for d in amounts(kind) {
        match out.get_mut(d.key) {
            Some(p) if !p.keys.is_empty() => p.keys.iter_mut().for_each(|k| k.v = Value::Num(k.v.num() * strength)),
            _ => _ = out.insert(d.key.into(), Param::from(Value::Num(value(d, params) * strength))),
        }
    }
    out
}

/// The strength at which `now` equals a scaled `look`, when there is one.
fn strength_of(kind: &str, look: &ParamMap, now: &ParamMap) -> Option<f64> {
    amounts(kind).iter().map(|d| (value(d, look), value(d, now))).find(|v| v.0.abs() > 1e-9).map(|(a, b)| b / a)
}

fn is_same(kind: &str, a: &ParamMap, b: &ParamMap) -> bool {
    let Some(def) = registry::effect(kind) else { return a == b };
    def.params.iter().all(|d| {
        let of = |m: &ParamMap| m.get(d.key).cloned().unwrap_or_else(|| Param::from(d.default_value()));
        let (a, b) = (of(a), of(b));
        a.keys.len() == b.keys.len()
            && a.expr == b.expr
            && if a.keys.is_empty() { near(&a.value, &b.value) } else { a.keys.iter().zip(&b.keys).all(|(a, b)| a.t == b.t && near(&a.v, &b.v)) }
    })
}

fn near(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(a), Value::Num(b)) => (a - b).abs() <= 1e-6 * a.abs().max(1.),
        _ => grade::same(a, b),
    }
}

fn find_run(clip: &Clip, look: &Look) -> Option<Run> {
    let stack = look.stack()?;
    let n = stack.len();
    (0..(clip.effects.len() + 1).saturating_sub(n)).find_map(|at| {
        let here = &clip.effects[at..at + n];
        if n == 0 || !here.iter().zip(stack).all(|(e, s)| e.kind == s.0) {
            return None;
        }
        let strength = here.iter().zip(stack).find_map(|(e, s)| strength_of(&e.kind, &s.1, &e.params)).unwrap_or(1.);
        if !(0.005..=1.0001).contains(&strength) {
            return None;
        }
        let same = here.iter().zip(stack).all(|(e, s)| is_same(&e.kind, &scaled(&e.kind, &s.1, strength), &e.params));
        same.then(|| Run { look: look.id.clone(), name: look.name.clone(), strength: strength.min(1.), range: at..at + n, own: look.is_own() })
    })
}

/// The look a clip has. The longest match wins.
pub fn run_of(clip: &Clip) -> Option<Run> {
    if clip.effects.is_empty() {
        return None;
    }
    let mine = mine();
    let best = |list: &[Look]| list.iter().filter_map(|l| find_run(clip, l)).max_by_key(|r| r.range.len());
    let (a, b) = (best(&BUILT_IN), best(&mine));
    match (a, b) {
        (Some(a), Some(b)) => Some(if b.range.len() > a.range.len() { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// The library LUT or added file that the LUT effect of a clip uses.
pub fn lut_of(clip: &Clip, run: Option<&Run>) -> Option<(String, String)> {
    let file = grade::find(clip, run, "lut")?.params.get("file")?.value.text();
    let path = Path::new(&file);
    let mine = mine();
    if let Some(l) = mine.iter().find(|l| l.file() == Some(path)) {
        return Some((l.id.clone(), l.name.clone()));
    }
    let stem = path.file_stem()?.to_str()?;
    let known = BUILT_IN.iter().find(|l| l.is_lut() && l.id.strip_prefix("lut/") == Some(stem) && path.parent().is_some_and(|d| d.ends_with("library")));
    Some(known.map_or_else(|| (String::new(), stem.to_string()), |l| (l.id.clone(), l.name.clone())))
}

/// Puts a look on a clip in place of the one it has. `file` is the .cube file when the look is a LUT.
pub fn put(clip: &Clip, look: &Look, file: Option<&Path>, strength: f64) -> Vec<Command> {
    let run = run_of(clip);
    let mut out: Vec<Command> = run.iter().flat_map(|r| clip.effects[r.range.clone()].iter()).map(|e| Command::RemoveEffect { effect: e.id }).collect();
    // The commands below see the clip without its old look.
    let mut left = clip.clone();
    if let Some(r) = &run {
        left.effects.drain(r.range.clone());
    }
    if let Some(stack) = look.stack() {
        // A library LUT is a look too, so it makes room. A file the user loaded stays: it may belong to the camera.
        if let Some(e) = grade::find(&left, None, "lut").filter(|_| lut_of(&left, None).is_some_and(|l| l.0.starts_with("lut/"))) {
            out.push(Command::RemoveEffect { effect: e.id });
            let id = e.id;
            left.effects.retain(|e| e.id != id);
        }
        let at = grade::slot(&left, None, "lut");
        out.extend(stack.iter().enumerate().map(|(i, (kind, params))| Command::AddEffect {
            target: Target::Clip { id: clip.id },
            kind: kind.clone(),
            params: scaled(kind, params, strength),
            index: Some(at + i),
        }));
    } else if let Some(file) = file {
        out.extend(grade::set(
            &left,
            None,
            "lut",
            &[("file", Value::Text(file.to_string_lossy().into_owned())), ("look", Value::Text(String::new())), ("mix", Value::Num(100. * strength))],
            0,
        ));
    }
    out
}

/// Makes the look of a clip weaker or stronger.
pub fn set_strength(clip: &Clip, strength: f64) -> Vec<Command> {
    let run = run_of(clip);
    if let Some(r) = &run
        && let Some(look) = by_id(&r.look)
        && let Some(stack) = look.stack()
    {
        let mut out = vec![];
        for (e, (kind, params)) in clip.effects[r.range.clone()].iter().zip(stack) {
            // Settings with keyframes would lose them one by one, so such an effect is made again.
            let new = scaled(kind, params, strength.max(0.01));
            for d in amounts(kind) {
                if let Some(p) = new.get(d.key).filter(|p| p.keys.is_empty()) {
                    out.push(Command::SetParam { clip: clip.id, path: format!("fx.{}.{}", e.id, d.key), value: p.value.clone() });
                }
            }
        }
        return out;
    }
    grade::find(clip, run.as_ref(), "lut")
        .map(|e| Command::SetParam { clip: clip.id, path: format!("fx.{}.mix", e.id), value: Value::Num(strength * 100.) })
        .into_iter()
        .collect()
}

/// Takes the look off again, and a library LUT with it.
pub fn clear(clip: &Clip) -> Vec<Command> {
    let run = run_of(clip);
    match &run {
        Some(r) => clip.effects[r.range.clone()].iter().map(|e| Command::RemoveEffect { effect: e.id }).collect(),
        None => grade::reset(clip, None, &["lut"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip() -> Clip {
        serde_json::from_value(serde_json::json!({ "id": 1, "name": "A", "start": 0, "duration": 50, "content": { "type": "adjustment" } })).unwrap()
    }

    /// Does what the commands say, on one clip.
    fn run(c: &mut Clip, list: Vec<Command>) {
        for (n, command) in list.into_iter().enumerate() {
            match command {
                Command::AddEffect { kind, params, index, .. } => {
                    let e = vv_core::model::Effect { id: 100 + c.effects.len() as u64 * 10 + n as u64, kind, enabled: true, params, masks: vec![] };
                    c.effects.insert(index.unwrap_or(c.effects.len()), e);
                }
                Command::RemoveEffect { effect } => c.effects.retain(|e| e.id != effect),
                Command::SetParam { path, value, .. } => {
                    let mut p = path.split('.').skip(1);
                    let id: u64 = p.next().unwrap().parse().unwrap();
                    c.effects.iter_mut().find(|e| e.id == id).unwrap().params.insert(p.next().unwrap().into(), Param::from(value));
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_look_is_recognised_at_any_strength() {
        for look in BUILT_IN.iter().filter(|l| !l.is_lut()) {
            let mut c = clip();
            let list = put(&c, look, None, 1.);
            run(&mut c, list);
            let found = run_of(&c).unwrap_or_else(|| panic!("{} is not found", look.id));
            assert!((found.strength - 1.).abs() < 1e-6, "{}", look.id);
            if look.stack().unwrap().iter().all(|(k, _)| amounts(k).is_empty()) {
                continue;
            }
            let list = set_strength(&c, 0.4);
            run(&mut c, list);
            let found = run_of(&c).unwrap_or_else(|| panic!("{} is not found when weaker", look.id));
            assert!((found.strength - 0.4).abs() < 1e-6, "{}: {}", look.id, found.strength);
        }
    }

    #[test]
    fn a_new_look_takes_the_place_of_the_old_one_and_keeps_corrections() {
        let looks: Vec<&Look> = BUILT_IN.iter().filter(|l| !l.is_lut()).take(2).collect();
        let mut c = clip();
        run(
            &mut c,
            vec![Command::AddEffect {
                target: Target::Clip { id: 1 },
                kind: "color".into(),
                params: [("exposure".to_string(), Param::from(Value::Num(0.7)))].into(),
                index: None,
            }],
        );
        let list = put(&c, looks[0], None, 1.);
        run(&mut c, list);
        let list = put(&c, looks[1], None, 0.5);
        run(&mut c, list);
        assert_eq!(run_of(&c).unwrap().look, looks[1].id);
        assert_eq!(c.effects.len(), 1 + looks[1].stack().unwrap().len());
        assert_eq!(c.effects[0].params["exposure"].value, Value::Num(0.7));
        let list = clear(&c);
        run(&mut c, list);
        assert_eq!(c.effects.len(), 1);
    }

    #[test]
    fn own_looks_are_kept_in_files() {
        let dir = std::env::temp_dir().join(format!("vv-looks-{}", std::process::id()));
        let stack: Stack = vec![("vignette".into(), [("amount".to_string(), Param::from(Value::Num(33.)))].into())];
        let id = save(&dir, "Evening / harbour", &stack).unwrap();
        assert_eq!(id, "own/Evening - harbour.json");
        let look = by_id(&id).unwrap();
        assert_eq!(look.stack(), Some(&stack));
        assert!(look.matches("harbour own"));
        assert_eq!(save(&dir, "Evening / harbour", &stack).unwrap(), "own/Evening - harbour 2.json");
        rename(&dir, &look, "Dusk").unwrap();
        let look = by_id(&id).unwrap();
        assert_eq!(look.name, "Dusk");
        let kept = remove(&dir, &look).unwrap();
        assert!(by_id(&id).is_none());
        put_back(&dir, &kept).unwrap();
        assert!(by_id(&id).is_some());
        assert!(save(&dir, " .. ", &stack).is_err());
        let bad = dir.join("bad.cube.txt");
        std::fs::write(&bad, "LUT_3D_SIZE nonsense").unwrap();
        assert!(add_lut(&dir, &bad).unwrap_err().contains("bad.cube.txt"));
        std::fs::remove_dir_all(dir).ok();
    }
}
