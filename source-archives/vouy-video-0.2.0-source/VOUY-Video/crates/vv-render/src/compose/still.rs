//! Decides which layers look the same on every frame, and names them for the cache.

use super::cache::Key;
use super::layer::{Layer, Source};
use vv_core::registry::{self, Def};
use vv_core::{Content, MaskShape, MediaKind, ParamMap};

/// Effects whose picture depends only on their settings and their input.
const STEADY: &[&str] = &[
    "color",
    "wheels",
    "curves",
    "hue_curves",
    "qualifier",
    "lut",
    "tint",
    "mono",
    "invert",
    "posterize",
    "threshold",
    "match",
    "tonemap",
    "gaussian_blur",
    "directional_blur",
    "radial_blur",
    "lens_blur",
    "tilt_shift",
    "sharpen",
    "lens_correct",
    "glow",
    "vignette",
    "spotlight",
    "drop_shadow",
    "outline",
    "halftone",
    "pixelate",
    "edges",
    "cartoon",
    "emboss",
    "repeat",
    "reflection",
    "chromatic",
    "bulge",
    "twirl",
    "fisheye",
    "kaleidoscope",
    "mirror",
    "corner_pin",
    "chroma_key",
    "luma_key",
    "matte_choke",
];

/// Effects that leave a full picture full.
pub fn keeps_opaque(kind: &str) -> bool {
    matches!(kind, "color" | "wheels" | "curves" | "hue_curves" | "lut" | "mono" | "invert" | "posterize" | "match" | "tonemap" | "sharpen")
}

/// Adds every setting as it is now. False when one of them is changing.
fn settle(key: &mut Key, map: &ParamMap, at: f64, fps: f64) -> bool {
    for (name, p) in map {
        let v = p.at(at, fps);
        if p.animated() && (p.at(at + 1.0, fps) != v || p.at(at - 1.0, fps) != v) {
            return false;
        }
        key.add(name.as_str()).value(&v);
    }
    true
}

fn text_rests(def: &Def, map: &ParamMap, at: f64, fps: f64, duration: f64) -> bool {
    let get = |k: &str| def.value(map, k, at, fps);
    let (enter, leave) = (get("anim_in").text(), get("anim_out").text());
    let lasting = |k: &str| matches!(k, "wave" | "typewriter");
    !lasting(&enter)
        && !lasting(&leave)
        && (enter == "none" || at >= get("anim_in_time").num() + 1.0)
        && (leave == "none" || at < duration - get("anim_out_time").num() - 1.0)
}

fn generator_rests(kind: &str, map: &ParamMap, at: f64, fps: f64, duration: f64) -> bool {
    let Some(def) = registry::generator(kind) else { return false };
    let zero = |k: &str| def.value(map, k, at, fps).num() == 0.0;
    match kind {
        "solid" | "gradient" | "rectangle" | "ellipse" | "polygon" | "line" | "path" | "chart" | "progress" | "frame" => true,
        "grid" | "mesh" | "noise" | "starfield" => zero("speed"),
        "rays" => zero("flicker") && zero("spin"),
        "title" | "counter" => text_rests(def, map, at, fps, duration),
        "caption" => def.value(map, "highlight", at, fps).text() == "none" && zero("max_words") && text_rests(def, map, at, fps, duration),
        _ => false,
    }
}

/// The name of a layer that will be the same on the next frame. None for layers that move, or that cost nothing to make.
pub fn key(l: &Layer) -> Option<(u64, u64)> {
    let (clip, env, at) = (l.clip, l.env, l.at);
    if clip.graph.is_some() || l.focus > 0.0 && l.focus_moves {
        return None;
    }
    let mut k = Key::new("layer");
    k.num(l.focus);
    let busy = l.focus > 0.0 || !l.effects().is_empty() || clip.masks.iter().any(|m| m.enabled);
    match &l.source {
        Source::Media { item, .. } => {
            if !busy || item.kind != MediaKind::Image && !clip.speed.freeze {
                return None;
            }
            k.add((item.id, item.path.as_str(), item.info.width, item.info.height)).num(clip.src_in);
            if let Content::Multicam { multicam, angle } = &clip.content {
                k.add((*multicam, *angle));
            }
        }
        Source::Generator { kind, words } => {
            if !generator_rests(kind, l.content_params(), at, env.fps, clip.duration as f64) {
                return None;
            }
            k.add(*kind).add(clip.duration).nums(&l.canvas_size());
            words.iter().for_each(|w| _ = k.add(w.text.as_str()));
            if !settle(&mut k, l.content_params(), at, env.fps) {
                return None;
            }
        }
        _ => return None,
    }
    k.add((clip.id, env.mode as u8, env.draft, env.out, env.math.linear)).nums(&env.size).nums(&l.size).num(l.density()).num(env.fps);
    k.add(l.shape.flip).add(l.late_cut().is_none());
    if l.late_cut().is_none() {
        k.nums(&l.shape.crop).num(l.shape.radius);
    }
    for e in l.effects() {
        if !STEADY.contains(&e.kind.as_str()) || !settle(k.add(e.kind.as_str()), &e.params, at, env.fps) {
            return None;
        }
        if e.kind == "lut" {
            // A look that is still being read must not be remembered as missing.
            let file = e.params.get("file").map(|p| p.at(at, env.fps).text()).unwrap_or_default();
            if !file.is_empty() && env.renderer.sources.lut(&file).is_none() {
                return None;
            }
        }
        k.add(e.masks.as_slice());
    }
    for m in clip.masks.iter().filter(|m| m.enabled) {
        match &m.shape {
            MaskShape::Rectangle => k.add(0u8),
            MaskShape::Ellipse => k.add(1u8),
            MaskShape::Path { points, .. } => {
                points.iter().for_each(|p| _ = k.nums(p));
                k.add(2u8)
            }
            // Drawn on the canvas, so it is not part of this picture.
            MaskShape::Matte { .. } if l.matte_is_late() && !l.effects().iter().any(|e| e.masks.contains(&m.id)) => continue,
            _ => return None,
        };
        k.add((m.id, m.mode as u8, m.invert, m.cuts_layer));
        if !settle(&mut k, &m.params, at, env.fps) {
            return None;
        }
    }
    Some(k.done())
}
