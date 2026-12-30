//! Web pages as designs: how pages become layers, and that a hostile one stays harmless.

#[allow(dead_code)]
#[path = "common/sites.rs"]
mod sites;

use std::path::{Path, PathBuf};
use std::time::Instant;

use vouy_design_core::doc::{Document, LayoutDirection, Node, NodeId, PaintKind, Sizing, TextAlignH};
use vouy_design_core::figma::Imported;
use vouy_design_core::tools::{Format, What, render};
use vouy_design_core::{Editor, html_import, site};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("vouy-html-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("page")).unwrap();
        Self(dir)
    }

    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join("page").join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn page(html: &str, width: f32) -> Imported {
    html_import::import(html.as_bytes(), "Test", None, width).unwrap()
}

/// With `VOUY_DESIGN_PAGES` set to a folder, pictures of the results are written there.
fn keep(name: &str, doc: &Document) {
    let Some(folder) = std::env::var_os("VOUY_DESIGN_PAGES").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    let png = render(doc.clone(), &What::Layers(vec![top(doc).id]), Format::Png, 1.).unwrap();
    std::fs::write(folder.join(format!("{name}.png")), png).unwrap();
}

fn top(doc: &Document) -> &Node {
    doc.get(doc.get(doc.pages[0]).unwrap().children[0]).unwrap()
}

fn all(doc: &Document) -> Vec<&Node> {
    let mut out = Vec::new();
    doc.walk(doc.pages[0], |n, _| out.push(n.id));
    out.into_iter().map(|id| doc.get(id).unwrap()).collect()
}

fn named<'a>(doc: &'a Document, name: &str) -> &'a Node {
    all(doc).into_iter().find(|n| n.name == name).unwrap_or_else(|| panic!("no {name} in {:?}", all(doc).iter().map(|n| &n.name).collect::<Vec<_>>()))
}

fn texts(doc: &Document) -> Vec<String> {
    all(doc).iter().filter_map(|n| n.kind.any_text()).map(|t| t.content.clone()).collect()
}

/// Left, top, width and height on the page.
fn place(doc: &Document, n: &Node) -> [f32; 4] {
    let (mut x, mut y, mut at) = (n.transform.tx, n.transform.ty, n.parent);
    while let Some(p) = at.and_then(|p| doc.get(p)) {
        (x, y, at) = (x + p.transform.tx, y + p.transform.ty, p.parent);
    }
    [x, y, n.size.x, n.size.y].map(f32::round)
}

fn at(doc: &Document, name: &str) -> [f32; 4] {
    place(doc, named(doc, name))
}

const PAGE: &str = r#"<!doctype html><html><head><title>Shop</title><style>
:root { --ink: #102030; --gap: 24px; --brand: oklch(62.8% 0.2577 29.23) }
* { box-sizing: border-box; margin: 0 }
body { font-family: Inter, sans-serif; color: var(--ink); background: #fafafa }
.top { display: flex; justify-content: space-between; align-items: center; padding: 16px 40px; border-bottom: 1px solid #ddd }
.top nav { display: flex; gap: var(--gap) }
.wrap { max-width: 1000px; margin: 0 auto; padding: 40px 20px }
h1 { font-size: 3rem; line-height: 1.1; letter-spacing: -0.02em; text-align: center }
.lead { margin-top: 20px; color: rgb(0 0 0 / 60%) }
.cards { display: grid; grid-template-columns: repeat(3, 1fr); gap: 20px; margin-top: 40px }
.card { background: linear-gradient(135deg, #fff, #eef); border: 1px solid #ccc; border-radius: 12px; padding: 20px; box-shadow: 0 4px 12px rgba(0,0,0,.1); display: flex; flex-direction: column }
.card .more { margin-top: auto; color: var(--brand) }
.buy { display: inline-flex; align-items: center; gap: 8px; background: black; color: white; padding: 10px 20px; border-radius: 99px; border: 0 }
.badge { position: absolute; top: 10px; right: 10px; width: 30px; height: 30px; background: red; border-radius: 50% }
.photo { position: relative; height: 200px; margin-top: 40px; background: url("img/a.png") center / cover; overflow: hidden }
@media (max-width: 600px) { .cards { grid-template-columns: 1fr } .top nav { display: none } h1 { font-size: 2rem } }
</style></head><body>
<header class="top"><strong class="logo">Shop</strong><nav><a href="/a">New</a><a href="/b">Old</a></nav></header>
<main class="wrap"><h1>Things that last</h1><p class="lead">Made <b>well</b>, and<br>kept long.</p>
<div class="cards"><article class="card one"><h3>One</h3><p>Short.</p><a class="more">More</a></article>
<article class="card two"><h3>Two</h3><p>A text that is long enough to take several lines in a card that is not very wide, so the row grows.</p><a class="more">More</a></article>
<article class="card three"><h3>Three</h3><p>Short.</p></article></div>
<div class="photo"><span class="badge" title="x"></span></div>
<button class="buy"><svg width="16" height="16" viewBox="0 0 16 16" stroke="currentColor"><path d="M2 8h12"/></svg>Buy now</button>
</main><script>document.body.innerHTML = ''</script></body></html>"#;

#[test]
fn a_page_becomes_layers() {
    let dir = Folder::new("page");
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 4, image::Rgba([10, 200, 30, 255])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    dir.put("img/a.png", png.into_inner());
    let path = dir.put("shop.html", PAGE);
    let made = html_import::load(&path, 1440.).unwrap();
    let doc = &made.doc;
    keep("page", doc);
    assert_eq!((doc.name.as_str(), top(doc).name.as_str(), top(doc).size.x), ("shop", "Shop", 1440.));
    assert_eq!(texts(doc).iter().filter(|t| *t == "More").count(), 2);
    assert!(texts(doc).contains(&"Made well, and\nkept long.".to_string()), "{:?}", texts(doc));
    // Max-width in the middle, and three cards that share it.
    assert_eq!(at(doc, "Wrap")[0], 220.);
    let cards = ["One", "Two", "Three"].map(|t| {
        let text = all(doc).into_iter().find(|n| n.name == t).unwrap();
        doc.get(text.parent.unwrap()).unwrap()
    });
    let places = cards.map(|c| place(doc, c));
    assert_eq!(places.map(|p| p[0]), [240., 567., 893.]);
    assert_eq!(places.map(|p| p[2]), [307.; 3]);
    assert!(places[0][3] == places[1][3] && places[2][3] == places[1][3], "cards of a row are equally high: {places:?}");
    // What is pushed down stands at the bottom of the card.
    let more: Vec<_> = all(doc).into_iter().filter(|n| n.name == "More").map(|n| place(doc, n)).collect();
    assert_eq!(more[0][1], more[1][1]);
    assert!(matches!(cards[0].fills[0].kind, PaintKind::LinearGradient { .. }));
    assert_eq!((cards[0].corner_radii, cards[0].effects.len(), cards[0].stroke.weight), ([12.; 4], 1, 1.));
    // The bar goes from edge to edge.
    let nav = at(doc, "Navigation");
    assert_eq!(nav[0] + nav[2], 1400.);
    // A loose layer belongs to the box it is placed in.
    let (photo, badge) = (named(doc, "Photo"), named(doc, "Badge"));
    assert_eq!((badge.parent, badge.layout_child.absolute), (Some(photo.id), true));
    assert_eq!((badge.transform.tx, badge.transform.ty), (photo.size.x - 40., 10.));
    assert!(matches!(photo.fills[0].kind, PaintKind::Image { .. }) && doc.images.len() == 1);
    let title = named(doc, "Things that last").kind.any_text().unwrap();
    assert_eq!((title.style.font_size, title.style.align_h, title.style.font_weight), (48., TextAlignH::Center, 700));
    let buy = named(doc, "Buy");
    assert_eq!(buy.kind.frame_props().unwrap().auto_layout.unwrap().direction, LayoutDirection::Horizontal);
    assert_eq!((buy.layout_child.horizontal, buy.children.len()), (Sizing::Hug, 2));
    assert!(made.notes.contains(&"1 script was not run, so what it makes is missing.".to_string()), "{:?}", made.notes);
    // It is an ordinary design: it can be edited and stays as it is when it is laid out again.
    let mut e = Editor::open(doc.clone());
    let before: Vec<_> = all(doc).iter().map(|n| place(doc, n)).collect();
    let id = named(doc, "Things that last").id;
    e.set_text(id, "Things that last").unwrap();
    assert_eq!(all(&e.doc).iter().map(|n| place(&e.doc, n)).collect::<Vec<_>>(), before);
}

#[test]
fn the_width_decides_about_media_queries() {
    let made = page(PAGE, 390.);
    keep("phone", &made.doc);
    assert!(!texts(&made.doc).contains(&"New".to_string()));
    let cards: Vec<_> = all(&made.doc).into_iter().filter(|n| n.name == "Card").map(|n| place(&made.doc, n)).collect();
    assert_eq!(cards.iter().map(|c| c[0]).collect::<Vec<_>>(), [20.; 3]);
    assert!(cards[1][1] >= cards[0][1] + cards[0][3] + 20.);
    assert!(made.notes.iter().any(|n| n.contains("page hides")), "{:?}", made.notes);
}

/// Letters and digits only, in the order of the page.
fn letters(list: &[String]) -> String {
    list.iter().flat_map(|t| t.chars()).filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

#[test]
fn an_exported_site_comes_back() {
    let (e, home) = sites::product();
    let made = site::export(&e.doc).unwrap();
    let dir = Folder::new("site");
    for f in &made.files {
        dir.put(&f.path, &f.bytes);
    }
    let back = html_import::load(&dir.0.join("page/index.html"), 1440.).unwrap();
    keep("site", &back.doc);
    let inside = |doc: &Document, id: NodeId| {
        let mut ids = Vec::new();
        doc.walk(id, |n, _| ids.push(n.id));
        ids.into_iter().map(|id| doc.get(id).unwrap().clone()).collect::<Vec<_>>()
    };
    let words = |list: &[Node]| list.iter().filter_map(|n| n.kind.any_text()).map(|t| t.content.clone()).collect::<Vec<_>>();
    let (old, new) = (inside(&e.doc, home), inside(&back.doc, top(&back.doc).id));
    // The band of cities is written twice, so that it can go round.
    let (was, mut is) = (words(&old), words(&new));
    let mut seen = std::collections::HashSet::new();
    is.retain(|t| was.iter().filter(|w| *w == t).count() > 1 || seen.insert(t.clone()));
    assert_eq!(letters(&is), letters(&was));
    // The same texts at the same places, in the same type.
    let (mut same, mut count) = (0, 0);
    for n in old.iter().filter(|n| n.kind.any_text().is_some()) {
        let t = n.kind.any_text().unwrap();
        let Some(m) = new.iter().find(|m| m.kind.any_text().is_some_and(|x| x.content == t.content)) else { continue };
        let (a, b) = (place(&e.doc, n), place(&back.doc, m));
        let x = m.kind.any_text().unwrap();
        assert!((x.style.font_size - t.style.font_size).abs() < 0.5 && x.style.font_weight == t.style.font_weight, "{}", t.content);
        count += 1;
        let near = (a[1] - b[1]).abs() < 12. && (a[0] - b[0]).abs() < 12.;
        if !near {
            eprintln!("{}: {a:?} {b:?}", t.content);
        }
        same += usize::from(near);
    }
    let (a, b) = (e.doc.get(home).unwrap().size, top(&back.doc).size);
    eprintln!("{same} of {count} texts stand where they were, {a:?} {b:?}, layers {} {}, {:?}", old.len(), new.len(), back.notes);
    assert!(same * 10 >= count * 9, "{same} of {count}");
    assert!((a.y - b.y).abs() < a.y * 0.02);
}

#[test]
fn files_outside_the_folder_are_not_read() {
    let dir = Folder::new("scope");
    std::fs::write(dir.0.join("secret.css"), "p{font-size:99px}").unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::new(2, 2).write_to(&mut png, image::ImageFormat::Png).unwrap();
    std::fs::write(dir.0.join("secret.png"), png.get_ref()).unwrap();
    dir.put("css/in.css", "p { background: url(../a%20b.png) } @import '../../secret.css';");
    dir.put("a b.png", png.get_ref());
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.0.join("secret.png"), dir.0.join("page/link.png")).unwrap();
    let outside = dir.0.join("secret.png").display().to_string();
    let path = dir.put(
        "a.html",
        format!(
            "<link rel=stylesheet href=../secret.css><link rel=stylesheet href='https://example.com/x.css'><link rel=stylesheet href=css/in.css>
             <p>Text</p><img src='../secret.png'><img src='{outside}'><img src='file://{outside}'><img src=link.png><img src='//example.com/a.png'><img src='%2e%2e/secret.png'>"
        ),
    );
    let made = html_import::load(&path, 800.).unwrap();
    let text = all(&made.doc).into_iter().find(|n| n.name == "Text").unwrap();
    assert_eq!(text.kind.any_text().unwrap().style.font_size, 16.);
    assert_eq!(made.doc.images.len(), 1, "only the picture in the folder");
    let says = made.notes.join(" ");
    for part in ["1 style sheet on the web", "2 style sheets were not found", "1 picture on the web", "pictures were not found"] {
        assert!(says.contains(part), "{says}");
    }
}

#[test]
fn words_with_a_look_of_their_own_stay_in_the_line() {
    let html = "<style>h1{font-size:40px;max-width:400px} h1 span{background:linear-gradient(90deg,red,blue);-webkit-background-clip:text;color:transparent} div{text-align:center;width:300px} a{display:inline-block;padding:5px;margin-left:10px;background:red}</style>
        <h1>Numbers that <span>explain themselves</span></h1><div><strong style='display:block'>12</strong><span>teams</span></div><p><a>A</a><a>B</a></p><input placeholder='Your name'>";
    let doc = page(html, 800.).doc;
    let title = named(&doc, "Numbers that explain themselves");
    let t = title.kind.any_text().unwrap();
    assert!(t.runs.iter().any(|r| matches!(r.style.fills[0].kind, PaintKind::LinearGradient { .. })) && matches!(t.style.fills[0].kind, PaintKind::Solid(_)));
    let (big, small) = (at(&doc, "12"), at(&doc, "teams"));
    assert!((big[0] + big[2] / 2. - small[0] - small[2] / 2.).abs() <= 1., "both are in the middle: {big:?} {small:?}");
    // No space stands between the two in the source.
    let (a, b) = (all(&doc).into_iter().find(|n| n.name == "A").unwrap(), all(&doc).into_iter().find(|n| n.name == "B").unwrap());
    let (a, b) = (place(&doc, a), place(&doc, b));
    assert!((b[0] - a[0] - a[2] - 20.).abs() <= 1. || b[0] - a[0] - a[2] == 10., "{a:?} {b:?}");
    assert!(texts(&doc).contains(&"Your name".to_string()));
}

#[test]
fn hostile_pages_end() {
    let start = Instant::now();
    let bad = |html: String| drop(html_import::import(html.as_bytes(), "x", None, 1000.));
    bad(String::new());
    bad("<".into());
    bad("<div>".repeat(200_000));
    bad(format!("<style>div{{display:flex;flex:1}}</style>{}x", "<div>".repeat(3000)));
    bad(format!("<style>div{{display:grid;grid-template-columns:1fr 1fr;gap:1px}}</style>{}", "<div><p>a b".repeat(500)));
    bad("<p>x</p>".repeat(100_000));
    bad(format!("<style>{}</style><p>x", "a b c d e f g h > ".repeat(20_000)));
    bad(format!("<style>{} {{color:red}}</style>{}x", "div ".repeat(11), "<div>".repeat(58)));
    bad(format!("<style>p{{width:{}1px{}}}</style><p>x", "calc(".repeat(50_000), ")".repeat(50_000)));
    bad(format!("<style>{}</style><p>x", ":not(".repeat(100_000)));
    bad("<p style='width:1e30px;height:-5px;font-size:1e30px;margin:-1e30px;line-height:1e30;letter-spacing:1e30px;border:1e30px solid;border-radius:1e30px'>x y".into());
    bad("<svg width=1e30 height=NaN viewBox='0 0 0 0'><path d='M0 0h1'></svg><svg></svg><svg/><img><img src='data:image/png;base64,AAAA'><img src='data:'>"
        .into());
    bad(format!("<svg>{}</svg>", "<g>".repeat(100_000)));
    let slow: String = (0..200).map(|i| format!("p:last-child,p:nth-last-of-type({i}),b+p{{color:red}}")).collect();
    bad(format!("<style>{slow}</style>{}", "<p>".repeat(20_000)));
    bad(format!("<style>{}{{{}}}</style><p>x", "a,".repeat(30_000), "b{}".repeat(300_000)));
    assert!(start.elapsed().as_secs() < 90, "{:?}", start.elapsed());
}

#[test]
fn tailwind_pages_are_read_without_the_script() {
    let html = r#"<script src="https://cdn.tailwindcss.com"></script><body class="bg-slate-50 text-slate-900">
      <div class="max-w-4xl mx-auto px-6 py-12"><h1 class="text-4xl font-bold tracking-tight">Plans</h1>
      <div class="mt-8 grid grid-cols-1 md:grid-cols-2 gap-6">
      <div class="rounded-2xl bg-white p-6 shadow-lg ring-1"><p class="text-sm text-indigo-600">Basic</p></div>
      <div class="rounded-2xl bg-gradient-to-r from-indigo-500 to-pink-500 p-6 text-white"><p class="text-sm">Pro</p></div></div></div>"#;
    let made = page(html, 1200.);
    keep("tailwind", &made.doc);
    let texts: Vec<_> = ["Plans", "Basic", "Pro"].iter().map(|t| place(&made.doc, all(&made.doc).into_iter().rev().find(|n| n.name == *t).unwrap())).collect();
    assert_eq!((texts[0][0], texts[1][0], texts[2][0], texts[1][1]), (176., 200., 636., texts[2][1]));
    assert!(all(&made.doc).iter().any(|n| matches!(&n.fills[..], [p] if matches!(p.kind, PaintKind::LinearGradient { .. }))));
    assert!(made.notes.iter().any(|n| n.contains("Tailwind")));
}

/// For looking at pages of your own: `VOUY_DESIGN_PAGE` names the file.
#[test]
fn a_page_of_your_own() {
    let Ok(path) = std::env::var("VOUY_DESIGN_PAGE") else { return };
    let width = std::env::var("VOUY_DESIGN_WIDTH").ok().and_then(|w| w.parse().ok()).unwrap_or(1440.);
    let start = Instant::now();
    let made = html_import::load(Path::new(&path), width).unwrap();
    eprintln!("{:?}, {} layers, {:?} {:?}", start.elapsed(), made.doc.nodes.len(), made.notes, made.missing_fonts);
    keep("own", &made.doc);
}
