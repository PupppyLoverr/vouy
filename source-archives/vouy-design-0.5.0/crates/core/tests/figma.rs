//! Figma files: what comes out of them, and that broken ones do no harm.

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vds_doc::{Document, Effect, ImageAdjust, ImageProps, ImageScaleMode, NodeKind, NoiseMode, PaintKind, ProgressiveBlur, Rect, StrokeCap, StrokeEnd, Vec2};
use vds_fig::container::{self, Compression};
use vds_fig::kiwi::{DefKind, FieldType, KiwiValue, Native, Schema, SchemaBuilder};
use vds_fig::testkit;
use vouy_design_core::Editor;
use vouy_design_core::figma::{self, FigmaError, Imported};
use vouy_design_core::file;
use vouy_design_core::ops::LookChange;

fn rest(children: Value) -> Vec<u8> {
    json!({"name": "Own name", "document": {"id": "0:0", "type": "DOCUMENT", "children": [
        {"id": "0:1", "type": "CANVAS", "name": "Page", "children": children}
    ]}})
    .to_string()
    .into_bytes()
}

fn frame(id: &str, more: Value) -> Value {
    let mut v = json!({"id": id, "type": "FRAME", "name": "Frame", "relativeTransform": [[1, 0, 5], [0, 1, 6]], "size": {"x": 100, "y": 80}});
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}

/// The document must survive being saved and opened, whatever it was made from.
fn sound(bytes: &[u8]) -> Result<Imported, FigmaError> {
    let out = figma::import(bytes, "")?;
    let saved = file::encode(&out.doc).unwrap();
    assert_eq!(file::decode(&saved).unwrap().nodes.len(), out.doc.nodes.len());
    Ok(out)
}

fn named<'a>(doc: &'a Document, name: &str) -> &'a vds_doc::Node {
    doc.nodes.values().find(|n| n.name == name).unwrap_or_else(|| panic!("no {name}"))
}

fn fixtures() -> Vec<(&'static str, Vec<u8>)> {
    let how = Compression::Deflate;
    vec![
        ("sample", testkit::sample_fig(how, false)),
        ("upgrade", testkit::upgrade_fig(how)),
        ("nested swap", testkit::nested_swap_fig(how)),
        ("prop values", testkit::prop_values_fig(how)),
        ("motion", testkit::motion_fig(how)),
        ("groups", testkit::groups_fig(how)),
    ]
}

#[test]
fn every_fixture_becomes_a_sound_document() {
    for (name, bytes) in fixtures().into_iter().chain([("zip", testkit::sample_fig(Compression::Zstd, true))]) {
        let out = sound(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(out.doc.nodes.len() > 1, "{name}");
        let page = Editor::open(out.doc).page_bounds();
        assert!(page.is_some(), "{name}");
    }
}

#[test]
fn names_come_from_the_caller_or_the_file() {
    let bytes = rest(json!([frame("1:1", json!({}))]));
    assert_eq!(figma::import(&bytes, "Given").unwrap().doc.name, "Given");
    assert_eq!(figma::import(&bytes, " ").unwrap().doc.name, "Own name");
}

#[test]
fn what_is_not_supported_is_told_in_plain_words() {
    let widget = |id: &str| json!({"id": id, "type": "WIDGET", "name": "W"});
    let out = sound(&rest(json!([
        widget("1:1"),
        widget("1:2"),
        widget("1:3"),
        {"id": "1:4", "type": "SLICE", "name": "S"},
        {"id": "1:5", "type": "NEW_THING", "name": "T"},
        {"id": "1:6", "type": "TEXT_PATH", "name": "Curve", "fillGeometry": [{"path": "M0 0 L10 0 L10 10 Z"}]},
        {"id": "1:7", "type": "STICKY", "name": "Note", "characters": "Hello", "size": {"x": 200, "y": 200}},
        frame("1:8", json!({"fills": [{"type": "VIDEO"}, {"type": "IMAGE", "imageRef": "abc"}, {"type": "SOLID", "color": {"r": 1, "g": 0, "b": 0}}]})),
        {"id": "1:9", "type": "LINE", "name": "L", "strokeCap": "WASHI_TAPE_1", "size": {"x": 9, "y": 0}}
    ])))
    .unwrap();
    for note in [
        "3 plugin widgets were left out.",
        "1 slice was left out.",
        "1 layer of a kind this app does not have was left out.",
        "1 layer became a plain outline.",
        "1 FigJam item became a plain layer.",
        "1 video was left out.",
        "1 picture is not in the file, so its place is empty.",
        "1 line lost its arrowhead or end marker.",
    ] {
        assert!(out.notes.iter().any(|n| n == note), "{note} in {:?}", out.notes);
    }
    assert_eq!(out.notes.len(), 8);
    assert!(matches!(&named(&out.doc, "Curve").kind, NodeKind::Vector { paths, .. } if paths.len() == 1));
    let note = named(&out.doc, "Note");
    assert!(matches!(note.kind, NodeKind::Frame(_)));
    assert_eq!(out.doc.get(note.children[0]).unwrap().kind.any_text().unwrap().content, "Hello");
    assert_eq!(named(&out.doc, "Frame").fills.len(), 1);
}

#[test]
fn broken_layers_do_not_take_the_file_with_them() {
    let mut deep = json!({"id": "9:0", "type": "FRAME", "name": "Deepest"});
    for i in 1..290 {
        deep = json!({"id": format!("9:{i}"), "type": "FRAME", "name": "Deep", "children": [deep]});
    }
    let out = sound(&rest(json!([
        frame("1:1", json!({"name": "Bad size", "size": {"x": -4, "y": 1e300}, "opacity": 7, "strokeDashes": [0, 0]})),
        frame("1:2", json!({"name": "Bad place", "relativeTransform": [[1e39, 0, 0], [0, 1, 0]]})),
        frame("1:3", json!({"name": "Bad outline", "fillGeometry": [{"path": "M1e39 0 L5 5"}]})),
        {"id": "1:4", "type": "TEXT", "name": "Bad text", "characters": "Hi", "size": {"x": 9, "y": 9}, "style": {"fontSize": 0, "lineHeightPx": 1e40, "lineHeightUnit": "PIXELS"}},
        {"id": "1:5", "type": "STAR", "name": "Star", "pointCount": 4_000_000_000_u64, "size": {"x": 9, "y": 9}},
        frame("1:6", json!({"name": "Good"})),
        deep
    ])))
    .unwrap();
    assert_eq!(named(&out.doc, "Bad size").size.x, 0.);
    assert!(named(&out.doc, "Bad size").stroke.dashes.is_empty());
    assert_eq!(named(&out.doc, "Bad place").transform, vds_doc::Affine::IDENTITY);
    assert!(named(&out.doc, "Bad outline").fill_geometry.is_none());
    assert_eq!(named(&out.doc, "Good").transform.tx, 5.);
    assert!(!out.doc.nodes.values().any(|n| n.name == "Deepest"));
    assert!(out.notes.iter().any(|n| n.contains("values out of range")) && out.notes.iter().any(|n| n.contains("too deeply")), "{:?}", out.notes);
}

#[test]
fn glass_noise_and_texture_come_through() {
    // As a .fig holds them, by the names of `convert_effect`.
    let id = |n: u32| json!({"sessionID": 1, "localID": n});
    let changes = json!([
        {"guid": {"sessionID": 0, "localID": 0}, "type": "DOCUMENT", "name": "Doc"},
        {"guid": id(1), "parentIndex": {"guid": {"sessionID": 0, "localID": 0}, "position": "a"}, "type": "CANVAS", "name": "P"},
        {"guid": id(2), "parentIndex": {"guid": id(1), "position": "a"}, "type": "FRAME", "name": "Glass", "size": {"x": 10, "y": 10}, "effects": [
            {"type": "GLASS", "specularAngle": 45, "specularIntensity": 0.75, "refractionIntensity": 0.25, "bevelSize": 30, "chromaticAberration": 0.5, "radius": 8, "splay": 0.5},
            {"type": "GRAIN", "noiseType": "DUOTONE", "noiseSize": {"x": 3, "y": 3}, "density": 0.5, "color": {"r": 1, "g": 0, "b": 0, "a": 1}},
            {"type": "TEXTURE", "noiseSize": 4, "radius": 6, "clipToShape": false},
            {"type": "BACKGROUND_BLUR", "radius": 20, "blurOpType": "PROGRESSIVE", "startRadius": 2, "startOffset": {"x": 0.5, "y": 1}, "endOffset": {"x": 0.5, "y": 0}}
        ]}
    ]);
    let doc = vds_fig::import_fig_node_changes(&changes, "x").unwrap();
    let effects = &named(&doc, "Glass").effects;
    assert_eq!(effects.len(), 4);
    let Effect::Glass(g) = &effects[0] else { panic!("{:?}", effects[0]) };
    assert_eq!((g.light_angle, g.light_intensity, g.refraction, g.depth, g.dispersion, g.frost, g.splay), (45., 0.75, 0.25, 30., 0.5, 8., 0.5));
    assert!(matches!(&effects[1], Effect::Noise(n) if matches!(n.mode, NoiseMode::Duo { .. }) && n.size == 3.));
    assert!(matches!(&effects[2], Effect::Texture(t) if t.size == 4. && t.radius == 6. && !t.clip_to_shape));
    let blur = ProgressiveBlur { start: Vec2::new(0.5, 1.), end: Vec2::new(0.5, 0.), start_radius: 2. };
    assert_eq!(effects[3], Effect::BackgroundBlur { radius: 20., visible: true, progressive: Some(blur) });
}

#[test]
fn arrowheads_and_ends_of_lines_come_through() {
    let line = |id: &str, name: &str, more: Value| {
        let mut v =
            json!({"id": id, "type": "LINE", "name": name, "size": {"x": 90, "y": 0}, "strokes": [{"type": "SOLID", "color": {"r": 0, "g": 0, "b": 0}}]});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let net = |a: &str, b: &str| {
        json!({"vertices": [{"x": 0, "y": 0, "strokeCap": a}, {"x": 20, "y": 30}, {"x": 90, "y": 0, "strokeCap": b}],
               "segments": [{"start": 0, "end": 1}, {"start": 1, "end": 2}], "regions": []})
    };
    let mut curve = line("1:3", "Curve", json!({"vectorNetwork": net("CIRCLE_FILLED", "NONE")}));
    curve["type"] = "VECTOR".into();
    let out =
        sound(&rest(json!([line("1:1", "Both", json!({"strokeCap": "LINE_ARROW"})), line("1:2", "Plain", json!({"strokeCap": "ROUND"})), curve]))).unwrap();
    assert!(out.notes.is_empty(), "{:?}", out.notes);
    let ends = |doc: &Document, name: &str| (named(doc, name).stroke.start, named(doc, name).stroke.end);
    let all = [("Both", (StrokeEnd::Arrow, StrokeEnd::Arrow)), ("Plain", Default::default()), ("Curve", (StrokeEnd::Circle, StrokeEnd::None))];
    all.iter().for_each(|(name, want)| assert_eq!(ends(&out.doc, name), *want, "{name}"));
    assert_eq!(named(&out.doc, "Plain").stroke.cap, StrokeCap::Round);

    // The same from the JSON this app writes, with an arrow on one end only.
    let mut e = Editor::open(out.doc);
    let ids = [named(&e.doc, "Both").id, named(&e.doc, "Curve").id];
    e.set_look(&ids, &LookChange::EndMark(StrokeEnd::Diamond)).unwrap();
    let back = sound(&figma::rest_json(&e.doc)).unwrap();
    assert_eq!(ends(&back.doc, "Both"), (StrokeEnd::Arrow, StrokeEnd::Diamond));
    assert_eq!(ends(&back.doc, "Curve"), (StrokeEnd::Circle, StrokeEnd::Diamond));
}

#[test]
fn an_opened_layer_can_be_changed() {
    let square = |w: u32| json!([{"path": format!("M0 0 L{w} 0 L{w} {w} L0 {w} Z"), "windingRule": "NONZERO"}]);
    let black = json!([{"type": "SOLID", "color": {"r": 0, "g": 0, "b": 0}}]);
    let out = sound(&rest(json!([
        {"id": "1:1", "type": "RECTANGLE", "name": "Box", "size": {"x": 20, "y": 20}, "fills": black, "fillGeometry": square(20), "strokeGeometry": square(20)},
        {"id": "1:2", "type": "VECTOR", "name": "Open", "size": {"x": 20, "y": 20}, "strokes": black, "strokeWeight": 2, "fillGeometry": [], "strokeGeometry": square(20)}
    ])))
    .unwrap();
    let (r, open) = (named(&out.doc, "Box").id, named(&out.doc, "Open"));
    // The points of this one are not in the file, so its stroke became the shape.
    assert!(open.fills.len() == 1 && open.stroke.paints.is_empty());
    assert!(matches!(&open.kind, NodeKind::Vector { paths, .. } if paths.len() == 1));
    let mut e = Editor::open(out.doc);
    e.edit_nodes(&[r], |n| n.size = Vec2::new(60., 60.)).unwrap();
    let shot = vds_render::render_node(&e.doc, r, 1.).unwrap();
    assert_eq!(shot.pixel(50, 50).unwrap().alpha(), 255, "the new size shows");
}

#[test]
fn crops_turns_and_colours_of_pictures_come_through() {
    let red = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 0, 0, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    let adjust = ImageAdjust { exposure: 0.5, tint: -0.25, ..Default::default() };
    let crop = Some(Rect::new(0.25, 0.125, 0.5, 0.75));
    for (mode, props) in (0..4).flat_map(|turns| {
        [
            (ImageScaleMode::Crop, ImageProps { crop, turns, adjust, ..Default::default() }),
            (ImageScaleMode::Fit, ImageProps { turns, ..Default::default() }),
            (ImageScaleMode::Tile, ImageProps { turns, tile_scale: 0.5, ..Default::default() }),
        ]
    }) {
        let kind = PaintKind::Image { image_ref: "abc".into(), scale_mode: mode, props };
        let mut doc = Document::new("t");
        let page = doc.add_page("p");
        let id = doc.alloc_id();
        let mut n = vds_doc::Node::rectangle(id, Rect::new(0., 0., 9., 9.));
        n.fills = vec![vds_doc::Paint { kind: kind.clone(), ..vds_doc::Paint::solid(vds_doc::Color::BLACK) }];
        doc.insert(page, n).unwrap();
        doc.images.insert("abc".into(), Arc::new(red.clone()));
        let back = vds_fig::import_rest_json(std::str::from_utf8(&figma::rest_json(&doc)).unwrap()).unwrap();
        let n = back.nodes.values().find(|n| !n.fills.is_empty()).unwrap();
        assert_eq!(n.fills[0].kind, kind);
    }
}

#[test]
fn effects_out_of_range_are_brought_back() {
    let out = sound(&rest(json!([frame("1:1", json!({"effects": [
        {"type": "GLASS", "depth": 1e9, "radius": -4, "splay": 7},
        {"type": "LAYER_BLUR", "radius": 1e9, "blurType": "PROGRESSIVE", "startRadius": -5, "startOffset": {"x": 1e20, "y": 0}, "endOffset": {"x": 0, "y": 1}}
    ]}))])))
    .unwrap();
    let effects = &named(&out.doc, "Frame").effects;
    assert!(matches!(&effects[0], Effect::Glass(g) if g.depth == 1000. && g.frost == 0. && g.splay == 1.), "{effects:?}");
    let blur = ProgressiveBlur { start: Vec2::new(100., 0.), end: Vec2::new(0., 1.), start_radius: 0. };
    assert_eq!(effects[1], Effect::LayerBlur { radius: vds_doc::MAX_BLUR, visible: true, progressive: Some(blur) });
    assert_eq!(out.notes, ["1 layer had values out of range, which were changed."]);
}

fn pictures(images: &[(&str, Vec<u8>)]) -> Vec<u8> {
    // The canvas of the sample uses one image, by the hash that is its key.
    let zip = testkit::sample_fig(Compression::Deflate, true);
    let archive = container::open(&zip).unwrap();
    let own = archive.images.keys().next().unwrap().clone();
    let images = images.iter().map(|(k, b)| (if *k == "own" { own.clone() } else { k.to_string() }, b.clone())).collect();
    container::write_zip(&archive.canvas, &images, None)
}

#[test]
fn pictures_are_checked_and_converted() {
    let picture = |format| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(6, 4, image::Rgba([9, 8, 7, 255])).write_to(&mut out, format).unwrap();
        out.into_inner()
    };
    let fills = |doc: &Document| doc.nodes.values().flat_map(|n| &n.fills).filter(|p| matches!(p.kind, PaintKind::Image { .. })).count();
    for format in [image::ImageFormat::Png, image::ImageFormat::Gif, image::ImageFormat::WebP] {
        let out = sound(&pictures(&[("own", picture(format)), ("unused", vec![1; 50])])).unwrap();
        assert_eq!(out.doc.images.len(), 1, "{format:?}");
        assert!(out.doc.images.values().next().unwrap().starts_with(b"\x89PNG"), "{format:?}");
        assert!(!out.notes.iter().any(|n| n.contains("picture")));
        assert_eq!(fills(&out.doc), 1, "{format:?} {:?}", out.notes);
    }
    let out = sound(&pictures(&[("own", b"\x89PNG broken".to_vec())])).unwrap();
    assert_eq!((fills(&out.doc), out.doc.images.len()), (0, 0));
    assert!(out.notes.iter().any(|n| n.contains("cannot be read")), "{:?}", out.notes);
}

fn html(fig: &[u8]) -> String {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD.encode(fig);
    format!(
        "<meta charset='utf-8'><html><body><!--StartFragment--><meta charset=\"utf-8\"><div><span data-metadata=\"<!--(figmeta)e30=(/figmeta)-->\"></span>\
         <span data-buffer=\"<!--(figma){data}(/figma)-->\"></span></div><span style=\"white-space:pre-wrap;\"></span><!--EndFragment--></body></html>"
    )
}

#[test]
fn layers_copied_in_figma_can_be_pasted() {
    for (name, fig) in fixtures() {
        let copied = figma::from_clipboard_html(&html(&fig)).unwrap().unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut e = Editor::blank("Here");
        let ids = e.paste(&copied.clip, None, None).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!ids.is_empty(), "{name}");
        assert!(e.undo().unwrap(), "{name}");
        file::validate(&e.doc).unwrap();
    }
    assert!(figma::from_clipboard_html("<b>hello</b>").is_none());
    assert!(figma::from_clipboard_html("<span data-buffer=\"other\">").is_none());
    assert!(figma::from_clipboard_html("<span data-buffer=\"").is_none());
    let whole = html(b"nonsense");
    assert!(figma::from_clipboard_html(&whole).unwrap().is_err());
    for n in (0..whole.len()).filter(|n| whole.is_char_boundary(*n)) {
        let _ = figma::from_clipboard_html(&whole[..n]);
    }
}

#[test]
fn other_files_are_refused() {
    for bytes in [&b""[..], b"hello", b"{}", b"{\"document\": 3", b"[1]", b"PK\x03\x04", b"fig-kiwi", b"{\"type\":\"vouydesign\",\"version\":1}", b"\xff\xfe{"]
    {
        assert!(figma::import(bytes, "x").is_err(), "{:?}", String::from_utf8_lossy(bytes));
    }
    assert!(matches!(figma::import(b"{\"a\": 1}", "x"), Err(FigmaError::NotFigma)));
    let e = figma::load(std::path::Path::new("/nowhere/a.fig")).err().unwrap();
    assert_eq!(e.to_string(), "That file does not exist.");
}

// ------------------------------------------------------------------ hostile files

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn mutate_bytes(b: &mut Vec<u8>, rng: &mut Rng) {
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(b.len());
        match rng.below(5) {
            0 => b.truncate(at),
            1 => b.insert(at, rng.next() as u8),
            2 if at < b.len() => {
                b.remove(at);
            }
            _ if at < b.len() => b[at] = if rng.below(2) == 0 { rng.next() as u8 } else { [0, 1, 0x7f, 0x80, 0xff][rng.below(5)] },
            _ => {}
        }
    }
}

const FLOATS: [f32; 9] = [f32::NAN, f32::INFINITY, f32::MIN, f32::MAX, -1., 0., 1e-30, 1e10, 1e30];

/// Changes about one value in `rare`.
fn mutate_value(v: &mut KiwiValue, rng: &mut Rng, rare: usize) {
    if let KiwiValue::Array(a) = v {
        if rng.below(rare) == 0 && !a.is_empty() {
            let at = rng.below(a.len());
            match rng.below(3) {
                0 => a.truncate(at),
                1 => a.swap(at, 0),
                _ => a.push(a[at].clone()),
            }
        }
        a.iter_mut().for_each(|v| mutate_value(v, rng, rare));
        return;
    }
    match v {
        KiwiValue::Struct(f) => f.iter_mut().for_each(|(_, v)| mutate_value(v, rng, rare)),
        KiwiValue::Message(f) => {
            if rng.below(rare) == 0 && !f.is_empty() {
                f.remove(rng.below(f.len()));
            }
            f.iter_mut().for_each(|(_, v)| mutate_value(v, rng, rare));
        }
        _ if rng.below(rare) != 0 => {}
        KiwiValue::Float(x) => *x = FLOATS[rng.below(FLOATS.len())],
        // Small numbers point layers at one another.
        KiwiValue::Uint(x) => *x = if rng.below(4) == 0 { u32::MAX } else { rng.below(40) as u32 },
        KiwiValue::Int(x) => *x = [i32::MIN, i32::MAX, -1, 0][rng.below(4)],
        KiwiValue::Int64(x) => *x = [i64::MIN, i64::MAX, -1][rng.below(3)],
        KiwiValue::Uint64(x) => *x = u64::MAX,
        KiwiValue::Bool(b) => *b = !*b,
        KiwiValue::String(s) => *s = ["", "\u{1F600}\u{0}e\u{301}", ";;I1:2;", "#"][rng.below(4)].into(),
        KiwiValue::Bytes(b) if !b.is_empty() => mutate_bytes(b, rng),
        _ => {}
    }
}

#[test]
fn mutated_files_never_panic_and_never_give_a_broken_document() {
    const BYTES: usize = 1500;
    const VALUES: usize = 1500;
    let hook = std::panic::take_hook();
    let panics = Arc::new(AtomicUsize::new(0));
    let seen = panics.clone();
    std::panic::set_hook(Box::new(move |info| {
        // Other tests run at the same time.
        if std::thread::current().name() == Some("figma import") {
            seen.fetch_add(1, Ordering::Relaxed);
        }
        let _ = writeln!(std::io::stderr(), "{info}");
    }));
    let read = AtomicUsize::new(0);
    let check = |fig: &[u8], what: &str, n: usize| {
        if let Ok(out) = figma::import(fig, "x") {
            file::validate(&out.doc).unwrap_or_else(|e| panic!("{what} {n}: {e}"));
            read.fetch_add(1, Ordering::Relaxed);
        }
    };
    let fixtures = fixtures();
    let start = Instant::now();
    std::thread::scope(|s| {
        for (i, (name, fig)) in fixtures.iter().enumerate() {
            let check = &check;
            s.spawn(move || {
                let mut rng = Rng(0x9E37_79B9_7F4A_7C15 + i as u64);
                let (schema, message) = container::read_chunks(fig).unwrap();
                let parsed = Schema::decode(&schema).unwrap();
                let root = parsed.root_message().unwrap();
                let value = parsed.decode_message(root, &message).unwrap();
                for n in 0..BYTES {
                    let (mut s, mut m, mut whole) = (schema.clone(), message.clone(), fig.clone());
                    match n % 8 {
                        0 => mutate_bytes(&mut whole, &mut rng),
                        1 => mutate_bytes(&mut s, &mut rng),
                        _ => mutate_bytes(&mut m, &mut rng),
                    }
                    let bytes = if n % 8 == 0 { whole } else { container::write_container(&s, &m, Compression::Deflate, 1) };
                    check(&bytes, name, n);
                }
                for n in 0..VALUES {
                    let mut v = value.clone();
                    mutate_value(&mut v, &mut rng, [30, 100, 400][n % 3]);
                    let m = parsed.encode_message(root, &v).unwrap();
                    check(&container::write_container(&schema, &m, Compression::Deflate, 1), name, n);
                }
            });
        }
        // The same for JSON: numbers in it are swapped for others.
        s.spawn(|| {
            let mut rng = Rng(77);
            let text = figma::rest_json(&figma::import(&testkit::upgrade_fig(Compression::Deflate), "x").unwrap().doc);
            for n in 0..BYTES {
                let mut b = text.clone();
                for _ in 0..1 + rng.below(6) {
                    let at = rng.below(b.len());
                    if let Some(d) = b[at..].iter().position(u8::is_ascii_digit) {
                        let new: &[u8] = [&b"-1"[..], b"1e39", b"99999999999999999999", b"0"][rng.below(4)];
                        b.splice(at + d..=at + d, new.iter().copied());
                    }
                }
                check(&b, "json", n);
            }
        });
    });
    std::panic::set_hook(hook);
    let read = read.into_inner();
    println!("{read} of {} were still readable, {:?}", fixtures.len() * (BYTES + VALUES) + BYTES, start.elapsed());
    assert_eq!(panics.load(Ordering::Relaxed), 0);
    assert!(read > 3000, "{read}");
}

fn zip_of(entries: &[(&str, u64)]) -> Vec<u8> {
    let images = entries.iter().filter_map(|(k, n)| Some((k.strip_prefix("images/")?.to_string(), vec![0; *n as usize]))).collect();
    let canvas = entries.iter().find(|(k, _)| *k == "canvas.fig").map_or_else(Vec::new, |(_, n)| vec![0; *n as usize]);
    container::write_zip(&canvas, &images, None)
}

#[test]
fn bombs_are_stopped() {
    let start = Instant::now();
    let limit = |what: &str, started: Instant| assert!(started.elapsed() < Duration::from_secs(60), "{what} took {:?}", started.elapsed());

    // 300 MB of zeros as the canvas, and as one image that is only left out.
    assert!(figma::import(&zip_of(&[("canvas.fig", 300 << 20)]), "x").is_err());
    limit("canvas", start);

    // A message chunk that unpacks to more than any file holds.
    let schema = testkit::figma_like_schema().encode();
    let at = Instant::now();
    assert!(figma::import(&container::write_container(&schema, &vec![0; 520 << 20], Compression::Deflate, 1), "x").is_err());
    limit("message", at);
    assert!(figma::import(&container::write_container(&vec![0; 20 << 20], &[0], Compression::Deflate, 1), "x").is_err());

    // A struct that holds itself, and structs that take no bytes at all.
    let mut b = SchemaBuilder::new();
    let m = b.define("Message", DefKind::Message);
    let s = b.define("Self", DefKind::Struct);
    let empty = b.define("Empty", DefKind::Struct);
    b.field(m, "nodeChanges", FieldType::Def(s), false, 1);
    b.field(m, "blobs", FieldType::Def(empty), true, 2);
    b.field(s, "a", FieldType::Def(s), false, 1);
    b.field(s, "b", FieldType::Native(Native::Bool), false, 2);
    let schema = b.build().encode();
    for message in [vec![1, 0, 0], [vec![2, 0xff, 0xff, 0x7f], vec![2; 1 << 22]].concat()] {
        let _ = figma::import(&container::write_container(&schema, &message, Compression::Deflate, 1), "x");
    }
    limit("schema", at);

    // JSON brackets without end.
    assert!(figma::import(format!("{{\"document\":{}", "[".repeat(1 << 20)).as_bytes(), "x").is_err());
}

/// Components that hold ten instances of the one before: each level multiplies the layers by ten.
fn doubling(levels: u32) -> Value {
    let guid = |n: u32| json!({"sessionID": 1, "localID": n});
    let mut list = vec![
        json!({"guid": {"sessionID": 0, "localID": 0}, "type": "DOCUMENT", "name": "Doc"}),
        json!({"guid": guid(1), "parentIndex": {"guid": {"sessionID": 0, "localID": 0}, "position": "a"}, "type": "CANVAS", "name": "P"}),
        json!({"guid": guid(100), "parentIndex": {"guid": guid(1), "position": "a"}, "type": "SYMBOL", "name": "C", "size": {"x": 9, "y": 9}}),
        json!({"guid": guid(101), "parentIndex": {"guid": guid(100), "position": "a"}, "type": "RECTANGLE", "name": "R".repeat(400), "size": {"x": 9, "y": 9}}),
    ];
    for level in 1..=levels {
        let own = 100 * (level + 1);
        list.push(json!({"guid": guid(own), "parentIndex": {"guid": guid(1), "position": "a"}, "type": "SYMBOL", "name": "C", "size": {"x": 9, "y": 9}}));
        for i in 1..=10 {
            list.push(json!({"guid": guid(own + i), "parentIndex": {"guid": guid(own), "position": format!("{i:02}")}, "type": "INSTANCE", "name": "I",
                "size": {"x": 9, "y": 9}, "symbolData": {"symbolID": guid(own - 100)}}));
        }
    }
    Value::Array(list)
}

#[test]
fn components_that_multiply_stop_at_the_limit() {
    let start = Instant::now();
    let doc = vds_fig::import_fig_node_changes(&doubling(12), "x").unwrap();
    assert!(doc.nodes.len() <= vds_fig::MAX_NODES, "{}", doc.nodes.len());
    assert!(doc.nodes.len() > 10_000);
    assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
    println!("{} layers in {:?}", doc.nodes.len(), start.elapsed());
}

// ------------------------------------------------------------------ and back

#[test]
fn rest_json_survives_a_round_trip() {
    for (name, fig) in fixtures() {
        let first = figma::import(&fig, "x").unwrap().doc;
        let again = figma::import(vds_fig::export_rest_json(&first).to_string().as_bytes(), "x").unwrap().doc;
        assert_eq!(again.pages.len(), first.pages.len(), "{name}");
        let shape = |d: &Document| {
            let mut out = Vec::new();
            for p in &d.pages {
                d.walk(*p, |n, depth| {
                    out.push((depth, n.name.clone(), n.kind.any_text().map(|t| t.content.clone()), n.size, n.fills.clone(), n.effects.clone()))
                });
            }
            out
        };
        assert_eq!(shape(&again), shape(&first), "{name}");
    }
}
