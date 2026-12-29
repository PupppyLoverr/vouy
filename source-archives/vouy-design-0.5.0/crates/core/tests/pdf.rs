//! PDF files as other programs see them. The tests that look at pages use pdftotext and pdftoppm of
//! poppler-utils and pass over what they need when these are not installed.

mod common;
#[allow(dead_code)]
#[path = "common/sample.rs"]
mod sample;

use std::process::Command;

use serde_json::json;
use vouy_design_core::Editor;
use vouy_design_core::doc::*;
use vouy_design_core::tools::{Format, What, render_noted};

struct Shot {
    dir: std::path::PathBuf,
}

impl Shot {
    fn new(name: &str, bytes: &[u8]) -> Option<Self> {
        let dir = std::env::temp_dir().join(format!("vouy-pdf-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.pdf"), bytes).unwrap();
        if let Some(keep) = std::env::var_os("VOUY_DESIGN_PDFS") {
            std::fs::write(std::path::Path::new(&keep).join(format!("{name}.pdf")), bytes).unwrap();
        }
        let there = Command::new("pdftotext").arg("-v").output().is_ok() && Command::new("pdftoppm").arg("-v").output().is_ok();
        let shot = Self { dir };
        there.then_some(shot)
    }

    fn run(&self, program: &str, args: &[&str]) -> String {
        let out = Command::new(program).current_dir(&self.dir).args(args).output().unwrap();
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && errors.trim().is_empty(), "{program}: {errors}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn text(&self) -> String {
        self.run("pdftotext", &["-enc", "UTF-8", "a.pdf", "-"])
    }

    /// Words without what only depends on the order in which lines are read.
    fn words(&self) -> Vec<String> {
        self.text().split_whitespace().map(str::to_string).collect()
    }

    /// The share of pixels that differ clearly, and the mean difference of all, from 0 to 255.
    fn differs(&self, doc: &Document, frame: NodeId, page: usize, finer: u32) -> (f64, f64) {
        let dpi = (192 * finer).to_string();
        self.run("pdftoppm", &["-r", &dpi, "-png", "-f", &page.to_string(), "-l", &page.to_string(), "-singlefile", "a.pdf", "page"]);
        let large = image::open(self.dir.join("page.png")).unwrap().to_rgb8();
        let seen = if finer == 1 { large } else { image::imageops::thumbnail(&large, large.width() / finer, large.height() / finer) };
        let ours = vds_render::render_node(doc, frame, 2.).unwrap();
        assert!(seen.width().abs_diff(ours.width()) <= 1 && seen.height().abs_diff(ours.height()) <= 1, "{:?}", seen.dimensions());
        let (mut far, mut sum, mut count) = (0u64, 0u64, 0u64);
        let mut map = image::RgbImage::new(ours.width(), ours.height());
        for y in 0..seen.height().min(ours.height()) {
            for x in 0..seen.width().min(ours.width()) {
                let p = ours.pixel(x, y).unwrap();
                let white = 255 - p.alpha();
                let have = [p.red() + white, p.green() + white, p.blue() + white];
                let d: Vec<u64> = have.iter().zip(seen.get_pixel(x, y).0).map(|(a, b)| a.abs_diff(b) as u64).collect();
                let most = *d.iter().max().unwrap();
                far += (most > 64) as u64;
                sum += d.iter().sum::<u64>();
                count += 1;
                map.put_pixel(x, y, image::Rgb([most as u8; 3]));
            }
        }
        if let Some(keep) = std::env::var_os("VOUY_DESIGN_PDFS") {
            let keep = std::path::Path::new(&keep);
            let name = format!("{}-{page}", self.dir.file_name().unwrap().to_string_lossy());
            seen.save(keep.join(format!("{name}-pdf.png"))).unwrap();
            map.save(keep.join(format!("{name}-diff.png"))).unwrap();
            std::fs::write(keep.join(format!("{name}-app.png")), ours.encode_png().unwrap()).unwrap();
        }
        (far as f64 / count as f64, sum as f64 / count as f64 / 3.)
    }

    fn looks_like(&self, doc: &Document, frame: NodeId, page: usize) {
        let (far, mean) = self.differs(doc, frame, page, 1);
        println!("page {page}: {:.3} % far, mean {mean:.3}", far * 100.);
        assert!(far < 0.006 && mean < 1.5, "page {page}: {:.3} % of the pixels differ, {mean:.2} on average", far * 100.);
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn page_of(e: &mut Editor, name: &str, w: f32, h: f32) -> NodeId {
    let page = e.page();
    let mut n = Node::frame(NodeId(0), Rect::new(900., 70., w, h));
    n.name = name.into();
    e.insert(n, page, None).unwrap()
}

fn put(e: &mut Editor, parent: NodeId, node: Node) -> NodeId {
    e.insert(node, parent, None).unwrap()
}

fn words(x: f32, y: f32, content: &str, size: f32, color: Color) -> Node {
    let style = TextStyle { font_size: size, fills: vec![Paint::solid(color)], ..Default::default() };
    let mut n = Node::text(NodeId(0), Rect::new(x, y, 560., 40.), content, style);
    if let NodeKind::Text(t) = &mut n.kind {
        t.auto_resize = TextAutoResize::Height;
    }
    n
}

fn export(e: &Editor, frames: &[NodeId]) -> (Vec<u8>, Vec<String>) {
    render_noted(e.doc.clone(), &What::Layers(frames.to_vec()), Format::Pdf, 1.).unwrap()
}

fn has(bytes: &[u8], part: &str) -> bool {
    bytes.windows(part.len()).any(|w| w == part.as_bytes())
}

fn stop(pos: f32, color: Color) -> GradientStop {
    GradientStop { pos, color }
}

#[test]
fn text_can_be_copied_and_stands_where_the_app_draws_it() {
    let mut e = Editor::blank("Letters");
    let f = page_of(&mut e, "Größe & Maß", 600., 420.);
    let mut mixed = words(20., 60., "Weights and sizes in one line, spaced out", 18., Color::rgb(20, 40, 90));
    if let NodeKind::Text(t) = &mut mixed.kind {
        let bold = TextStyle { font_weight: 700, italic: true, letter_spacing: 1.5, font_size: 26., ..t.style.clone() };
        t.runs = vec![TextRun { start: 12, end: 17, style: bold }];
    }
    let mut gradient = words(20., 110., "Gradient words stay words", 40., Color::BLACK);
    if let NodeKind::Text(t) = &mut gradient.kind {
        let handles = [Vec2::new(0., 0.), Vec2::new(1., 0.), Vec2::new(0., 1.)];
        let stops = vec![stop(0., Color::rgb(255, 0, 80)), stop(1., Color::rgb(0, 80, 255))];
        t.style.fills = vec![Paint { kind: PaintKind::LinearGradient { handles, stops }, ..Paint::solid(Color::BLACK) }];
    }
    let mut turned = words(330., 340., "Turned text", 24., Color::rgb(0, 120, 60));
    turned.transform = Affine::translate(540., 390.) * Affine::rotate(-std::f32::consts::FRAC_PI_2);
    let mut under = words(20., 270., "Underlined AVAToo, fi fl office", 20., Color::BLACK);
    if let NodeKind::Text(t) = &mut under.kind {
        t.style.decoration = TextDecoration::Underline;
    }
    let long = "A longer paragraph that wraps over several lines, so that every line starts at its own place and all words can be found again.";
    for n in [
        words(20., 15., "Žluťoučký kůň ÄÖÜß Ωμέγα Привет", 22., Color::BLACK),
        mixed,
        gradient,
        words(20., 175., long, 15., Color::rgb(80, 80, 80)),
        under,
        turned,
    ] {
        put(&mut e, f, n);
    }
    let (bytes, notes) = export(&e, &[f]);
    assert_eq!(notes, Vec::<String>::new());
    assert!(!has(&bytes, "/Subtype /Image") && has(&bytes, "/CIDFontType0C") && has(&bytes, "/ToUnicode") && has(&bytes, "/MediaBox [0 0 450 315]"));
    let Some(shot) = Shot::new("text", &bytes) else { return };
    // In the order of the layers, because programs disagree about the order of turned text.
    let got: Vec<String> = shot.run("pdftotext", &["-raw", "-enc", "UTF-8", "a.pdf", "-"]).split_whitespace().map(str::to_string).collect();
    let want =
        format!("Žluťoučký kůň ÄÖÜß Ωμέγα Привет Weights and sizes in one line, spaced out Gradient words stay words {long} Underlined AVAToo, fi fl office");
    assert!(got.join(" ").contains("Turned text"), "{got:?}");
    assert_eq!(got.join(" ").replace("Turned text", "").split_whitespace().collect::<Vec<_>>(), want.split(' ').collect::<Vec<_>>());
    let info = shot.run("pdfinfo", &["a.pdf"]);
    assert!(info.contains("Größe & Maß") && info.contains("450 x 315"), "{info}");
    let fonts = shot.run("pdffonts", &["a.pdf"]);
    assert!(fonts.lines().skip(2).all(|l| l.contains("CID Type 0C") && l.contains("yes yes yes")), "{fonts}");
    // Poppler moves small letters to a coarse grid, so the page is drawn finer and made smaller.
    let (far, mean) = shot.differs(&e.doc, f, 1, 4);
    assert!(far < 0.001 && mean < 0.65, "{:.4} % of the pixels differ, {mean:.3} on average", far * 100.);
}

#[test]
fn shapes_paint_and_effects_look_the_same() {
    let mut e = Editor::blank("Shapes");
    let f = page_of(&mut e, "Shapes", 600., 500.);
    let handles = [Vec2::new(0., 0.2), Vec2::new(1., 0.7), Vec2::new(-0.3, 0.9)];
    let fade =
        vec![stop(0.1, Color::rgb(255, 60, 0)), stop(0.5, Color::rgba(0, 200, 90, 60)), stop(0.5, Color::rgb(0, 0, 250)), stop(1., Color::rgba(0, 0, 250, 0))];
    let kinds = [
        PaintKind::LinearGradient { handles, stops: fade.clone() },
        PaintKind::RadialGradient { handles: [Vec2::new(0.5, 0.5), Vec2::new(1., 0.5), Vec2::new(0.5, 0.8)], stops: fade.clone() },
        PaintKind::AngularGradient { handles: [Vec2::new(0.5, 0.5), Vec2::new(1., 0.5), Vec2::new(0.5, 1.)], stops: fade },
    ];
    for (i, kind) in kinds.into_iter().enumerate() {
        let mut n = Node::rectangle(NodeId(0), Rect::new(20. + 130. * i as f32, 20., 110., 80.));
        n.corner_radii = [30., 0., 12., 50.];
        n.fills = vec![Paint { kind, ..Paint::solid(Color::BLACK) }];
        put(&mut e, f, n);
    }
    for (i, align) in [StrokeAlign::Inside, StrokeAlign::Center, StrokeAlign::Outside].into_iter().enumerate() {
        let mut n = Node::ellipse(NodeId(0), Rect::new(30. + 130. * i as f32, 125., 90., 70.));
        n.stroke =
            Stroke { paints: vec![Paint { opacity: 0.6, ..Paint::solid(Color::rgb(120, 0, 160)) }], weight: 10., align, miter_limit: 4., ..Default::default() };
        if i == 1 {
            (n.stroke.dashes, n.stroke.cap) = (vec![14., 16.], StrokeCap::Round);
        }
        put(&mut e, f, n);
    }
    let mut card = Node::frame(NodeId(0), Rect::new(420., 30., 140., 140.));
    (card.name, card.corner_radii, card.opacity) = ("Card".into(), [24.; 4], 0.7);
    card.effects =
        vec![Effect::DropShadow { color: Color::rgba(0, 0, 0, 120), offset: Vec2::new(4., 10.), radius: 18., spread: 2., visible: true, show_behind: false }];
    if let NodeKind::Frame(p) = &mut card.kind {
        p.clips_content = true;
    }
    let card = put(&mut e, f, card);
    let mut over = Node::ellipse(NodeId(0), Rect::new(60., 60., 160., 160.));
    over.fills = vec![Paint::solid(Color::rgb(250, 190, 0))];
    put(&mut e, card, over);
    put(&mut e, card, words(10., 10., "Card text", 18., Color::BLACK));

    let mut multiply = Node::rectangle(NodeId(0), Rect::new(60., 60., 300., 40.));
    (multiply.blend, multiply.fills) = (BlendMode::Multiply, vec![Paint::solid(Color::rgb(120, 220, 255))]);
    put(&mut e, f, multiply);
    let mut mask = Node::ellipse(NodeId(0), Rect::new(20., 230., 160., 110.));
    mask.is_mask = true;
    let group = put(&mut e, f, Node { fills: vec![], ..Node::frame(NodeId(0), Rect::new(0., 220., 220., 140.)) });
    mask.transform = Affine::translate(20., 10.);
    put(&mut e, group, mask);
    let mut masked = Node::rectangle(NodeId(0), Rect::new(0., 0., 120., 140.));
    masked.fills = vec![Paint::solid(Color::rgb(0, 150, 130))];
    put(&mut e, group, masked);
    let mut glass = Node::rectangle(NodeId(0), Rect::new(230., 170., 170., 120.));
    (glass.name, glass.corner_radii) = ("Pane".into(), [20.; 4]);
    glass.fills = vec![Paint::solid(Color::rgba(255, 255, 255, 60))];
    glass.effects = vec![Effect::BackgroundBlur { radius: 12., visible: true, progressive: None }];
    put(&mut e, f, glass);
    let mut soft = Node::rectangle(NodeId(0), Rect::new(430., 230., 90., 60.));
    (soft.name, soft.fills) = ("Soft".into(), vec![Paint::solid(Color::rgb(200, 0, 0))]);
    soft.effects = vec![Effect::LayerBlur { radius: 10., visible: true, progressive: None }];
    put(&mut e, f, soft);
    let mut star = Node::new(NodeId(0), NodeKind::Star { count: 5, inner_ratio: 0.4 });
    (star.size, star.transform) = (Vec2::new(100., 100.), Affine::translate(60., 380.) * Affine::rotate(0.3));
    star.fills = vec![Paint::solid(Color::rgb(255, 160, 0))];
    star.effects = vec![Effect::InnerShadow { color: Color::rgba(90, 0, 0, 200), offset: Vec2::new(3., 3.), radius: 8., spread: 0., visible: true }];
    put(&mut e, f, star);

    let (bytes, notes) = export(&e, &[f]);
    assert_eq!(notes.len(), 4, "{notes:?}");
    for part in ["Shadows are pictures in the PDF: \"Card\"", "blur are pictures in the PDF: \"Pane\"", "cannot be selected: \"Soft\"", "Angular"] {
        assert!(notes.iter().any(|n| n.contains(part)), "{part}: {notes:?}");
    }
    let Some(shot) = Shot::new("shapes", &bytes) else { return };
    assert_eq!(shot.words(), ["Card", "text"]);
    shot.looks_like(&e.doc, f, 1);
}

#[test]
fn pictures_keep_their_bytes_and_links_work() {
    let mut e = Editor::blank("Pictures");
    let (a, b) = (page_of(&mut e, "First", 400., 300.), page_of(&mut e, "Second", 300., 400.));
    let photo = image::RgbImage::from_fn(120, 80, |x, y| image::Rgb([(x * 2) as u8, (y * 3) as u8, 140]));
    let mut jpeg = std::io::Cursor::new(Vec::new());
    photo.write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
    let see_through = image::RgbaImage::from_fn(40, 40, |x, y| image::Rgba([255, 0, 0, if (x / 10 + y / 10) % 2 == 0 { 255 } else { 40 }]));
    let mut png = std::io::Cursor::new(Vec::new());
    see_through.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let (jpeg, png) = (jpeg.into_inner(), png.into_inner());
    let names = ["photo".to_string(), "check".to_string()];
    e.doc.images.insert(names[0].clone(), jpeg.clone().into());
    e.doc.images.insert(names[1].clone(), png.into());
    let modes = [(0, ImageScaleMode::Fill), (0, ImageScaleMode::Fit), (1, ImageScaleMode::Tile), (0, ImageScaleMode::Crop)];
    for (i, (which, scale_mode)) in modes.into_iter().enumerate() {
        let mut n = Node::rectangle(NodeId(0), Rect::new(20. + 190. * (i % 2) as f32, 20. + 140. * (i / 2) as f32, 170., 110.));
        n.corner_radii = [16.; 4];
        let kind = PaintKind::Image { image_ref: names[which].clone(), scale_mode, props: Default::default() };
        n.fills = vec![Paint { kind, opacity: 0.9, ..Paint::solid(Color::BLACK) }];
        put(&mut e, a, n);
    }
    let react = |action| Reaction { trigger: Trigger::OnClick, actions: vec![action], transition: None };
    let mut link = Node::rectangle(NodeId(0), Rect::new(10., 20., 100., 40.));
    link.prototype.reactions = vec![react(Action::OpenUrl { url: "https://example.com/a(b)?q=ü".into(), new_tab: true })];
    let mut bad = Node::rectangle(NodeId(0), Rect::new(10., 80., 100., 40.));
    bad.prototype.reactions = vec![react(Action::OpenUrl { url: "javascript:alert(1)".into(), new_tab: true })];
    let mut go = Node::rectangle(NodeId(0), Rect::new(10., 140., 1000., 40.));
    go.prototype.reactions = vec![react(Action::Navigate { dest: a, preserve_scroll: false })];
    for n in [link, bad, go] {
        put(&mut e, b, n);
    }
    let (bytes, notes) = export(&e, &[b, a]);
    assert!(notes.is_empty(), "{notes:?}");
    let at = |part: &[u8]| bytes.windows(part.len()).filter(|w| *w == part).count();
    assert_eq!(at(&jpeg), 1, "the JPEG is in the file once and unchanged");
    assert!(has(&bytes, "/URI (https://example.com/a%28b%29?q=%C3%BC)") && !has(&bytes, "javascript"));
    assert_eq!(at(b"/Subtype /Link"), 2);
    // The link starts 10 pixels from the left and 20 from the top of a page that is 300 points high.
    assert!(has(&bytes, "/Rect [7.5 255 82.5 285]") && has(&bytes, "/Rect [7.5 165 225 195]"));
    assert!(has(&bytes, "/Count 2") && has(&bytes, "/Type /Outlines"));
    let Some(shot) = Shot::new("pictures", &bytes) else { return };
    shot.looks_like(&e.doc, b, 1);
    shot.looks_like(&e.doc, a, 2);
}

#[test]
fn letters_with_marks_and_text_from_right_to_left_keep_their_characters() {
    let mut e = Editor::blank("Marks");
    let f = page_of(&mut e, "Marks", 600., 200.);
    for (y, line) in [(10., "q\u{304}a x\u{323}\u{304}b"), (60., "\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e2}\u{5d5}\u{5dc}\u{5dd}")] {
        put(&mut e, f, words(10., y, line, 24., Color::BLACK));
    }
    let mut list = words(10., 110., "one\ntwo", 18., Color::BLACK);
    if let NodeKind::Text(t) = &mut list.kind {
        t.style.case = TextCase::Upper;
    }
    put(&mut e, f, list);
    let (bytes, _) = export(&e, &[f]);
    let Some(shot) = Shot::new("marks", &bytes) else { return };
    let got: String = shot.text().chars().filter(|c| !c.is_whitespace() && !('\u{200e}'..='\u{202e}').contains(c)).collect();
    assert_eq!(got, "q\u{304}ax\u{323}\u{304}b\u{5e9}\u{5dc}\u{5d5}\u{5dd}\u{5e2}\u{5d5}\u{5dc}\u{5dd}ONETWO");
    shot.looks_like(&e.doc, f, 1);
}

#[test]
fn pages_layers_and_answers_of_the_tool() {
    let mut e = Editor::blank("Loose");
    let (a, b) = (page_of(&mut e, "A", 200., 100.), page_of(&mut e, "B", 100., 300.));
    let page = e.page();
    let count = |e: &Editor, what: &What| {
        let (bytes, _) = render_noted(e.doc.clone(), what, Format::Pdf, 1.).unwrap();
        bytes.windows(17).filter(|w| *w == b"<< /Type /Page /P").count()
    };
    assert_eq!((count(&e, &What::Page(page)), count(&e, &What::Layers(vec![b])), count(&e, &What::Layers(vec![b, a]))), (2, 1, 2));
    // Layers beside the frames share one page after them.
    for y in [0., 500.] {
        put(&mut e, page, words(2000., y, "Beside", 20., Color::BLACK));
    }
    let (bytes, _) = render_noted(e.doc.clone(), &What::Page(page), Format::Pdf, 1.).unwrap();
    assert!(has(&bytes, "/Count 3 /Kids") && has(&bytes, "/MediaBox [0 0 150 75]") && has(&bytes, "/MediaBox [0 0 75 225]"));
}

#[test]
fn the_tool_says_what_became_a_picture() {
    let desk = common::Desk::new("pdf");
    let tools = desk.tools();
    let call = |name: &str, args: serde_json::Value| tools.call(name, &args).unwrap().unwrap().data;
    let file = "a.vouydesign";
    call("design_create", json!({"file": file, "name": "A"}));
    let shadow = json!({"color": "#00000080", "y": 4, "blur": 10});
    let frame = call("design_add", json!({"file": file, "kind": "frame", "name": "Page", "w": 200, "h": 100}))["ids"][0].clone();
    call("design_export", json!({"file": file, "to": "plain.pdf"}));
    call("design_add", json!({"file": file, "kind": "rectangle", "name": "Raised", "parent": frame, "w": 50, "h": 50, "shadow": shadow}));
    let out = call("design_export", json!({"file": file, "to": "a.pdf"}));
    assert_eq!(out["notes"], json!(["Shadows are pictures in the PDF: \"Raised\"."]));
    assert!(call("design_export", json!({"file": file, "to": "b.svg"})).get("notes").is_none());
}

#[test]
fn a_blend_that_pdf_lacks_keeps_its_text() {
    let mut e = Editor::blank("Burn");
    let f = page_of(&mut e, "Burned", 300., 200.);
    put(&mut e, f, words(20., 20., "Still here", 24., Color::BLACK));
    let mut n = Node::rectangle(NodeId(0), Rect::new(10., 10., 200., 100.));
    (n.blend, n.fills) = (BlendMode::LinearBurn, vec![Paint::solid(Color::rgb(200, 220, 120))]);
    put(&mut e, f, n);
    let mut gone = words(20., 120., "Not shown", 24., Color::BLACK);
    gone.visible = false;
    put(&mut e, f, gone);
    let (bytes, notes) = export(&e, &[f]);
    assert!(notes.len() == 1 && notes[0].contains("linear burn") && notes[0].contains("\"Burned\""), "{notes:?}");
    let Some(shot) = Shot::new("burn", &bytes) else { return };
    assert_eq!(shot.words(), ["Still", "here"]);
    shot.looks_like(&e.doc, f, 1);
}

#[test]
fn a_design_with_everything_becomes_pages() {
    let (e, _) = sample::everything();
    let frames: Vec<NodeId> =
        e.page_node().children.iter().copied().filter(|c| matches!(e.doc.get(*c), Some(n) if n.visible && matches!(n.kind, NodeKind::Frame(_)))).collect();
    let (bytes, notes) = export(&e, &frames);
    println!("{notes:?}");
    let Some(shot) = Shot::new("everything", &bytes) else { return };
    for (i, id) in frames.iter().enumerate() {
        shot.looks_like(&e.doc, *id, i + 1);
    }
}
