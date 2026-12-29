//! Designs that the app draws are measured and rebuilt, and must come out the same.

mod common;

use std::collections::BTreeMap;

use base64::Engine;
use common::Desk;
use image::{Rgba, RgbaImage};
use serde_json::{Value, json};
use vouy_design_core::doc::NodeKind;
use vouy_design_core::ops::Write;
use vouy_design_core::replicate::draft::{Options, Words, draft};
use vouy_design_core::replicate::{Area, Fill, Measured, Picture, RegionKind, measure, source};
use vouy_design_core::{Editor, export};

const SCREEN: &str = r##"<frame name="Home" w=390 h=720 fill=#F4F5F7>
  <rect x=0 y=0 w=390 h=64 fill=#FFFFFF/>
  <rect x=0 y=64 w=390 h=1 fill=#E2E4E9/>
  <text x=20 y=20 size=20 weight=700 color=#16181D>Morning overview</text>
  <frame x=20 y=90 w=350 h=140 fill=#FFFFFF radius=16 border="1 #D5D8DF">
    <text x=20 y=20 size=16 weight=600 color=#16181D>Weekly report</text>
    <text x=20 y=50 size=14 color=#6B6F7A>Numbers of the last seven days</text>
    <frame x=20 y=84 w=120 h=36 fill=#2F6BFF radius=8><text x=22 y=9 size=14 weight=500 color=#FFFFFF>Open report</text></frame>
    <ellipse x=290 y=20 w=40 h=40 fill=#F2994A/>
  </frame>
  <rect x=20 y=250 w=350 h=100 radius=20 fill="linear(90, #1B3A8C, #7FA8FF)"/>
  <rect x=20 y=380 w=165 h=120 radius=12 fill=#FFFFFF shadow="0 6 20 #00000033"/>
  <rect x=205 y=380 w=165 h=120 fill=#20242C/>
</frame>"##;

fn drawn(markup: &str, scale: f32) -> Picture {
    let mut e = Editor::blank("Test");
    let page = e.page();
    let done = e.write_markup(markup, Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap();
    source::decode(export::export_png(&e.doc, done.roots[0], scale)).unwrap()
}

fn show(m: &Measured) {
    println!("{}x{} scale {} {} bg {:?}", m.w, m.h, m.scale, m.scale_from, m.background);
    for (i, a) in m.areas.iter().enumerate() {
        println!("{i} {:?} {:?} r{:?} b{:?} s{:?} in {:?}", a.bounds.array(), a.fill, a.radii, a.border, a.shadow, a.parent);
    }
    m.texts.iter().for_each(|t| {
        println!(
            "{:?} {:06X} base {} cap {:?} x {:?} size {} w {} {:?} in {:?}",
            t.bounds.array(),
            t.color,
            t.baseline,
            t.cap,
            t.x_height,
            t.size,
            t.weight,
            t.align,
            t.parent
        )
    });
    m.regions.iter().for_each(|r| println!("{:?}", r));
}

fn area(m: &Measured, at: [i32; 4]) -> &Area {
    m.areas
        .iter()
        .find(|a| a.bounds.array() == at)
        .unwrap_or_else(|| panic!("no area at {at:?}: {:#?}", m.areas.iter().map(|a| a.bounds.array()).collect::<Vec<_>>()))
}

fn close(got: [f32; 4], due: f32) {
    assert!(got.iter().all(|r| (r - due).abs() <= 1.), "{got:?} is not {due}");
}

#[test]
fn a_screen_is_measured_exactly() {
    for scale in [1, 2, 3] {
        let m = measure(&drawn(SCREEN, scale as f32));
        show(&m);
        let at = |x: i32, y: i32, w: i32, h: i32| area(&m, [x * scale, y * scale, w * scale, h * scale]);
        assert_eq!(m.background, Fill::Solid(0xF4F5F7));
        let plain = |a: &Area, c: u32| assert_eq!((&a.fill, a.border, a.shadow, a.radii), (&Fill::Solid(c), None, None, [0.; 4]));
        plain(at(0, 0, 390, 64), 0xFFFFFF);
        plain(at(0, 64, 390, 1), 0xE2E4E9);
        plain(at(205, 380, 165, 120), 0x20242C);
        let card = at(20, 90, 350, 140);
        assert_eq!((&card.fill, card.border), (&Fill::Solid(0xFFFFFF), Some((scale, 0xD5D8DF))));
        close(card.radii, 16. * scale as f32);
        let button = at(40, 174, 120, 36);
        assert_eq!(button.fill, Fill::Solid(0x2F6BFF));
        close(button.radii, 8. * scale as f32);
        assert_eq!(m.areas[button.parent.unwrap()].bounds, card.bounds);
        close(at(310, 110, 40, 40).radii, 20. * scale as f32);
        let blend = at(20, 250, 350, 100);
        close(blend.radii, 20. * scale as f32);
        assert_eq!(blend.fill, Fill::Linear { angle: 90., stops: vec![(0., 0x1B3A8C), (1., 0x7FA8FF)] });
        let raised = at(20, 380, 165, 120);
        let s = raised.shadow.unwrap();
        assert!((s.y - 6. * scale as f32).abs() <= 1. && s.x == 0. && (s.blur - 20. * scale as f32).abs() <= 2. && (s.opacity - 0.2).abs() < 0.02, "{s:?}");
        assert_eq!((m.areas.len(), m.texts.len(), m.regions.len()), (8, 4, 0));
        for (t, (color, size, weight)) in m.texts.iter().zip([(0x16181D, 20., 700), (0x16181D, 16., 600), (0x6B6F7A, 14., 400), (0xFFFFFF, 14., 500)]) {
            assert_eq!(t.color, color);
            assert!((t.size / scale as f32 - size).abs() <= 1.2, "{} is not {size}", t.size / scale as f32);
            assert!(t.weight.abs_diff(weight) <= 100, "{} is not {weight}", t.weight);
        }
        assert_eq!(m.scale, scale as u32);
    }
}

#[test]
fn a_row_of_cards_is_not_a_word() {
    let card = |x: i32, a: &str, b: &str| {
        format!(
            r##"<frame x={x} y=100 w=280 h=126 fill=#FFFFFF radius=12 border="1 #E4E4E7"><text x=20 y=20 size=13 color=#71717A>{a}</text>
            <text x=20 y=48 size=30 weight=700 color=#18181B>{b}</text></frame>"##
        )
    };
    let empty =
        r##"<rect x=20 y=300 w=100 h=100 radius=8 fill=#FFFFFF border="1 #E4E4E7"/><rect x=130 y=300 w=100 h=100 radius=8 fill=#FFFFFF border="1 #E4E4E7"/>"##;
    let cards = [card(20, "Revenue", "$48,210"), card(316, "Orders", "1,284"), card(612, "Refunds", "17")].concat();
    let m = measure(&drawn(&format!("<frame name=Home w=912 h=420 fill=#FAFAFA>{cards}{empty}</frame>"), 1.));
    for x in [20, 316, 612] {
        let a = area(&m, [x, 100, 280, 126]);
        assert_eq!((&a.fill, a.border), (&Fill::Solid(0xFFFFFF), Some((1, 0xE4E4E7))));
        close(a.radii, 12.);
    }
    assert_eq!(m.texts.len(), 6, "{:?}", m.texts.iter().map(|t| t.bounds.array()).collect::<Vec<_>>());
}

fn paint_photo(image: &mut RgbaImage, x0: u32, y0: u32, w: u32, h: u32) {
    let mut seed = 7_u32;
    for y in 0..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let grain = (seed >> 27) as f32;
            let c = [(u * 9.).sin() * 70. + 120. + grain, (v * 7. + u * 3.).cos() * 60. + 110. + grain, (u * v * 12.).sin() * 80. + 100. + grain];
            image.put_pixel(x0 + x, y0 + y, Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255]));
        }
    }
}

fn with_photo() -> Picture {
    let mut image = drawn(
        r##"<frame w=600 h=400 fill=#FFFFFF><frame x=40 y=40 w=300 h=320 fill=#F0F2F5 radius=12><text x=20 y=250 size=18 weight=600 color=#101010>A walk by the sea</text></frame>
        <icon name=bell x=400 y=60 size=32 color=#D02040/></frame>"##,
        1.,
    )
    .image;
    paint_photo(&mut image, 60, 60, 260, 180);
    source::decode(source::png(&image).unwrap()).unwrap()
}

#[test]
fn photos_and_icons_have_exact_boxes() {
    let m = measure(&with_photo());
    show(&m);
    let photos: Vec<_> = m.regions.iter().filter(|r| r.kind == RegionKind::Photo).collect();
    assert_eq!(photos.len(), 1);
    assert_eq!((photos[0].bounds.array(), photos[0].radius), ([60, 60, 260, 180], 0.));
    let icons: Vec<_> = m.regions.iter().filter(|r| r.kind == RegionKind::Icon).collect();
    assert_eq!(icons.len(), 1);
    let b = icons[0].bounds;
    assert!(b.x0 >= 400 && b.y0 >= 60 && b.x1 <= 432 && b.y1 <= 92 && b.w() > 20 && b.h() > 20, "{b:?}");
    assert_eq!((m.areas.len(), m.texts.len()), (1, 1));
}

#[test]
fn strange_pictures_do_no_harm() {
    let of = |w: u32, h: u32, f: &dyn Fn(u32, u32) -> u32| {
        let image = RgbaImage::from_fn(w, h, |x, y| {
            let c = f(x, y);
            Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255])
        });
        measure(&source::decode(source::png(&image).unwrap()).unwrap())
    };
    let one = of(1, 1, &|_, _| 0x123456);
    assert_eq!((one.background, one.areas.len()), (Fill::Solid(0x123456), 0));
    for (w, h) in [(1, 300), (300, 1), (2, 2), (7, 5)] {
        of(w, h, &|x, y| x * 0x050301 + y * 0x010203);
        of(w, h, &|x, y| if (x + y) % 2 == 0 { 0 } else { 0xFFFFFF });
    }
    of(300, 300, &|x, y| if (x + y) % 2 == 0 { 0 } else { 0xFFFFFF });
    of(300, 300, &|x, y| ((x * 7919) ^ (y * 104_729)).wrapping_mul(2_654_435_761) >> 8);
    of(400, 400, &|x, y| if x % 2 == 0 && y % 2 == 0 { (x * 77) ^ (y * 9999) } else { 0xFFFFFF });
}

#[test]
fn a_border_in_front_of_a_small_shadow_is_a_border() {
    let m = measure(&drawn(
        r##"<frame w=400 h=300 fill=#F7F8FA><frame x=30 y=30 w=300 h=180 fill=#FFFFFF radius=12 border="1 #E5E7EB" shadow="0 1 3 #0000001A"/></frame>"##,
        1.,
    ));
    show(&m);
    assert_eq!((m.areas.len(), m.regions.len()), (1, 0));
    assert_eq!((m.areas[0].bounds.array(), m.areas[0].border), ([30, 30, 300, 180], Some((1, 0xE5E7EB))));
    close(m.areas[0].radii, 12.);
}

#[test]
fn jpeg_edges_are_not_measured_as_lines() {
    let image = image::DynamicImage::from(drawn(SCREEN, 2.).image).into_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&image).unwrap();
    let picture = source::decode(bytes).unwrap();
    let m = measure(&picture);
    show(&m);
    assert!(picture.lossy && !m.notes.is_empty());
    assert!(m.areas.len() <= 12, "{}", m.areas.len());
    let Fill::Solid(dark) = area(&m, [410, 760, 330, 240]).fill else { panic!("not one color") };
    assert!([16, 8, 0].iter().all(|i| ((dark >> i & 255) as i32 - (0x20242C >> i & 255)).abs() <= 2), "{dark:06X}");
    let mut e = Editor::blank("Test");
    let page = e.page();
    let done = draft(&mut e, &picture, &m, page, &Options { original: true, ..Default::default() }).unwrap();
    let last = *e.doc.get(done.root).unwrap().children.last().unwrap();
    assert_eq!(e.doc.get(last).unwrap().name, "Original");
}

/// Pixels that differ by more than `limit`.
fn wrong(a: &RgbaImage, b: &RgbaImage, limit: u8) -> usize {
    assert_eq!(a.dimensions(), b.dimensions());
    a.pixels().zip(b.pixels()).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > limit)).count()
}

#[test]
fn a_draft_looks_like_the_picture() {
    let picture = drawn(SCREEN, 1.);
    let m = measure(&picture);
    let said = ["Morning overview", "Weekly report", "Numbers of the last seven days", "Open report"];
    let words = m.texts.iter().zip(said).zip([700, 600, 400, 500]).map(|((t, text), weight)| {
        let [x, y, w, h] = t.bounds.array().map(|v| v as f32);
        Words { at: [x, y], size_of_box: Some([w, h]), text: text.into(), weight: Some(weight), ..Default::default() }
    });
    let mut e = Editor::blank("Test");
    let page = e.page();
    let done = draft(&mut e, &picture, &m, page, &Options { name: "Home".into(), words: words.collect(), original: true, ..Default::default() }).unwrap();
    assert!(done.wordless.is_empty() && done.notes.is_empty(), "{done:?}");
    let sizes: Vec<f32> = done
        .texts
        .iter()
        .map(|id| match &e.doc.get(*id).unwrap().kind {
            NodeKind::Text(t) => t.style.font_size,
            _ => 0.,
        })
        .collect();
    assert_eq!(sizes, [20., 16., 14., 14.]);
    let root = e.doc.get(done.root).unwrap();
    let original = e.doc.get(*root.children.last().unwrap()).unwrap();
    assert!(original.name == "Original" && original.locked && !original.visible);
    let again = source::decode(export::export_png(&e.doc, done.root, 1.)).unwrap();
    let bad = wrong(&picture.image, &again.image, 6);
    assert_eq!(bad, 0, "pixels differ");
    e.undo().unwrap();
    assert!(e.doc.get(page).unwrap().children.is_empty());
}

#[test]
fn a_draft_holds_photos_and_icons() {
    let picture = with_photo();
    let m = measure(&picture);
    let mut e = Editor::blank("Test");
    let page = e.page();
    let words = vec![Words { at: [70., 300.], text: "A walk by the sea".into(), weight: Some(600), ..Default::default() }];
    let done = draft(&mut e, &picture, &m, page, &Options { words, ..Default::default() }).unwrap();
    assert_eq!((done.areas, done.pictures, done.texts.len()), (1, 2, 1));
    let again = source::decode(export::export_png(&e.doc, done.root, 1.)).unwrap();
    // The outlines of a vector icon smooth its edges a little differently.
    assert_eq!(wrong(&picture.image, &again.image, 64), 0);
    assert!(wrong(&picture.image, &again.image, 6) < 200);
}

#[test]
fn the_tool_measures_drafts_and_crops() {
    let desk = Desk::new("replicate");
    let tools = desk.tools();
    let call = |args: Value| tools.call("design_replicate", &args).unwrap().map(|r| r.data);
    let picture = with_photo();
    std::fs::write(desk.root().join("shot.png"), &picture.bytes).unwrap();
    std::fs::write(desk.dir.join("private.png"), &picture.bytes).unwrap();
    let measured = call(json!({"action": "measure", "source": "shot.png"})).unwrap();
    assert_eq!((&measured["size"], &measured["background"]), (&json!([600, 400]), &json!("#FFFFFF")));
    assert_eq!(measured["areas"][0]["at"], json!([40, 40, 300, 320]));
    let mut webp = std::io::Cursor::new(Vec::new());
    picture.image.write_to(&mut webp, image::ImageFormat::WebP).unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(webp.into_inner());
    assert_eq!(call(json!({"action": "measure", "data": data})).unwrap(), measured);
    assert_eq!(call(json!({"action": "measure", "data": format!("data:image/webp;base64,{data}")})).unwrap(), measured);

    tools.call("design_create", &json!({"file": "a.vouydesign"})).unwrap().unwrap();
    let texts = json!([{"at": measured["texts"][0]["at"], "text": "A walk by the sea"}]);
    let made = call(json!({"action": "draft", "file": "a.vouydesign", "source": "shot.png", "name": "Walk", "texts": texts, "original": true})).unwrap();
    assert_eq!((&made["areas"], &made["pictures"], &made["texts_without_words"]), (&json!(1), &json!(2), &Value::Null));
    let cut = call(json!({"action": "crop", "file": "a.vouydesign", "data": data, "at": [60, 60, 260, 180], "parent": made["id"], "name": "Sea"})).unwrap();
    let seen = tools.call("design_inspect", &json!({"file": "a.vouydesign", "ids": [cut["id"]]})).unwrap().unwrap().data.to_string();
    assert!(seen.contains("Sea") && seen.contains("260") && seen.contains("180"), "{seen}");
    tools.call("design_undo", &json!({"file": "a.vouydesign"})).unwrap().unwrap();
    tools.call("design_undo", &json!({"file": "a.vouydesign"})).unwrap().unwrap();
    assert_eq!(tools.call("design_read", &json!({"file": "a.vouydesign"})).unwrap().unwrap().data["total"], 0);

    for (args, why) in [
        (json!({"action": "measure"}), "source"),
        (json!({"action": "measure", "source": "shot.png", "data": data}), "either"),
        (json!({"action": "measure", "source": "../private.png"}), ".."),
        (json!({"action": "measure", "source": desk.dir.join("private.png")}), "outside"),
        (json!({"action": "measure", "source": "none.png"}), "does not exist"),
        (json!({"action": "measure", "data": "%%%"}), "base64"),
        (json!({"action": "measure", "data": "aGVsbG8gd29ybGQ="}), "PNG"),
        (json!({"action": "measure", "source": "shot.png", "texts": []}), "no meaning"),
        (json!({"action": "draft", "source": "shot.png"}), "file"),
        (json!({"action": "crop", "file": "a.vouydesign", "source": "shot.png"}), "at"),
        (json!({"action": "crop", "file": "a.vouydesign", "source": "shot.png", "at": [500, 300, 200, 50]}), "inside"),
        (json!({"action": "crop", "file": "a.vouydesign", "source": "shot.png", "at": [5, 5, 0, 0]}), "inside"),
        (json!({"action": "crop", "file": "a.vouydesign", "source": "shot.png", "at": [5, 5, 9, 9], "parent": 9999}), ""),
    ] {
        let error = call(args.clone()).unwrap_err().to_string();
        assert!(error.contains(why), "{args}: {error}");
    }
}

/// Run with --release --ignored. A large screenshot takes a few seconds at most.
#[test]
#[ignore]
fn large_pictures_are_quick() {
    let mut rows = String::new();
    for i in 0..40 {
        let (x, y) = (20 + i % 4 * 370, 90 + i / 4 * 90);
        rows += &format!(
            r##"<frame x={x} y={y} w=350 h=80 fill=#FFFFFF radius=12 shadow="0 4 12 #00000022"><text x=16 y=12 size=15 weight=600 color=#111111>Row number {i} of the list</text><text x=16 y=40 size=13 color=#666666>Some more words about this row, and others</text></frame>"##
        );
    }
    let mut picture = drawn(&format!("<frame w=1500 h=1000 fill=#F4F5F7>{rows}</frame>"), 2.);
    paint_photo(&mut picture.image, 2300, 1400, 600, 500);
    let start = std::time::Instant::now();
    let m = measure(&picture);
    let took = start.elapsed();
    println!("{took:?} areas {} texts {} regions {}", m.areas.len(), m.texts.len(), m.regions.len());
    let noise = RgbaImage::from_fn(3000, 2000, |x, y| {
        let c = ((x * 7919) ^ (y * 104_729)).wrapping_mul(2_654_435_761);
        Rgba([(c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8, 255])
    });
    let start = std::time::Instant::now();
    measure(&source::decode(source::png(&noise).unwrap()).unwrap());
    println!("noise {:?}", start.elapsed());
    assert!(took.as_secs_f32() < 5. && start.elapsed().as_secs_f32() < 15.);
}
