//! Websites from frames: what is written, and that nothing in a file can get out of it.

#[path = "common/sites.rs"]
mod sites;

use vouy_design_core::doc::{Document, NodeId, NodeKind, SiteHover, SitePage, SiteProps, SiteReveal, SiteSettings, SiteTag};
use vouy_design_core::site::{self, Site, SiteChange, SiteLink};
use vouy_design_core::tools::{Format, What, render};
use vouy_design_core::{Editor, file};

fn read<'a>(site: &'a Site, path: &str) -> &'a str {
    let f = site.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("no {path}"));
    std::str::from_utf8(&f.bytes).unwrap()
}

/// With `VOUY_DESIGN_SITES` set to a folder, the samples are written there to be looked at in a browser.
fn keep(name: &str, e: &Editor, made: &Site, frames: &[(&str, NodeId)]) {
    let Some(folder) = std::env::var_os("VOUY_DESIGN_SITES").map(std::path::PathBuf::from) else { return };
    site::write(made, &folder.join(name), true).unwrap();
    std::fs::write(folder.join(format!("{name}.vouydesign")), file::encode(&e.doc).unwrap()).unwrap();
    for (file, id) in frames {
        let png = render(e.doc.clone(), &What::Layers(vec![*id]), Format::Png, 1.).unwrap();
        std::fs::write(folder.join(format!("{name}-{file}.png")), png).unwrap();
    }
}

#[test]
fn a_product_page() {
    let (e, home) = sites::product();
    let made = site::export(&e.doc).unwrap();
    keep("product", &e, &made, &[("home", home)]);
    let html = read(&made, "index.html");
    for part in ["<header", "<nav", "<main", "<section", "<footer", "<h1", "<h2", "<h3", "<ul", "Content-Security-Policy"] {
        assert!(html.contains(part), "no {part}");
    }
    // The menu leads to parts of this page, so it needs the one small script that closes it.
    assert_eq!(html.matches("<script").count(), 1);
    assert_eq!(html.matches("<h1").count(), 1);
}

#[test]
fn a_portfolio_with_four_pages() {
    let (e, [home, phone, project, about, contact]) = sites::portfolio();
    let made = site::export(&e.doc).unwrap();
    keep("portfolio", &e, &made, &[("home", home), ("phone", phone), ("project", project), ("about", about), ("contact", contact)]);
    assert_eq!(made.pages, 4);
    for f in made.files.iter().filter(|f| f.path.ends_with(".html")) {
        let html = read(&made, &f.path);
        assert_eq!((html.matches("<main").count(), html.matches("<h1").count(), html.contains("<script")), (1, 1, false), "{}", f.path);
    }
    assert!(read(&made, "work/morning-fog.html").contains("href=\"../site.css\""));
}

mod common;
use common::Desk;
use serde_json::{Value, json};

fn run(desk: &Desk, name: &str, mut args: Value) -> Result<Value, String> {
    args["file"] = json!("a.vouydesign");
    desk.tools().call(name, &args).unwrap().map(|r| r.data).map_err(|e| e.to_string())
}

#[test]
fn agents_make_a_site() {
    let desk = Desk::new("site");
    run(&desk, "design_create", json!({})).unwrap();
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "home", "name": "Home", "w": 1200, "h": 800},
        {"op": "add", "kind": "frame", "as": "about", "name": "About", "x": 1400, "w": 1200, "h": 800},
        {"op": "add", "kind": "text", "as": "t", "parent": "$home", "text": "About us", "x": 40, "y": 40, "font_size": 20},
        {"op": "site", "action": "page", "id": "$home", "slug": "", "title": "Hello <b>\"you\"</b> & me"},
        {"op": "site", "action": "page", "id": "$about", "slug": "team/about"},
        {"op": "site", "action": "link", "ids": ["$t"], "to_page": "$about"},
        {"op": "site", "action": "layer", "ids": ["$t"], "reveal": "rise", "tag": "h1"}
    ]);
    let made = run(&desk, "design_batch", json!({"steps": steps})).unwrap();
    let text = made["results"][2]["ids"][0].clone();
    let list = run(&desk, "design_site", json!({"action": "list"})).unwrap();
    assert_eq!((&list["pages"][0]["file"], &list["pages"][1]["file"]), (&json!("index.html"), &json!("team/about.html")));
    assert_eq!((&list["layers"][0]["reveal"], &list["layers"][0]["tag"]), (&json!("rise"), &json!("h1")));
    let refused = |args: Value, why: &str| {
        let e = run(&desk, "design_site", args.clone()).unwrap_err();
        assert!(e.contains(why), "{args}: {e}");
    };
    refused(json!({"action": "add_section", "id": made["results"][1]["ids"][0], "section": "banner"}), "");
    let grown = run(&desk, "design_site", json!({"action": "add_section", "id": made["results"][1]["ids"][0], "section": "hero"})).unwrap();
    assert!(grown["ids"][0].is_u64(), "{grown}");
    refused(json!({"action": "page", "id": 9999, "slug": "x"}), "9999");
    for slug in ["../x", "a b", "assets/x", "con", "a//b"] {
        refused(json!({"action": "page", "id": made["results"][1]["ids"][0], "slug": slug}), "ddress");
    }
    refused(json!({"action": "link", "ids": [text], "url": "javascript:alert(1)"}), "");
    refused(json!({"action": "link", "ids": [text], "contact": "mailto:a@b.c?x=<"}), "");
    refused(json!({"action": "link", "ids": [text], "url": "https://a.test", "contact": "tel:1"}), "only one");
    refused(json!({"action": "settings", "stack_at": 10}), "");
    refused(json!({"action": "export"}), "to");
    for bad in ["../out", "/etc", "a/../../b"] {
        refused(json!({"action": "export", "to": bad}), "");
    }
    run(&desk, "design_site", json!({"action": "settings", "address": "https://example.com/a", "language": "de", "stack_at": 700})).unwrap();
    let done = run(&desk, "design_site", json!({"action": "export", "to": "out"})).unwrap();
    assert!(done["files"].as_array().unwrap().len() >= 6);
    let html = std::fs::read_to_string(desk.root().join("out/index.html")).unwrap();
    assert!(html.contains("<title>Hello &lt;b&gt;&quot;you&quot;&lt;/b&gt; &amp; me</title>") && html.contains("lang=\"de\""));
    assert!(html.contains("href=\"team/about.html\"") && html.contains("https://example.com/a/"));
    let map = std::fs::read_to_string(desk.root().join("out/sitemap.xml")).unwrap();
    assert!(map.contains("<loc>https://example.com/a/team/about.html</loc>"));
    std::fs::write(desk.root().join("out/site.css"), "mine").unwrap();
    refused(json!({"action": "export", "to": "out"}), "already exists");
    assert_eq!(std::fs::read(desk.root().join("out/site.css")).unwrap(), b"mine");
    run(&desk, "design_site", json!({"action": "export", "to": "out", "overwrite": true})).unwrap();
    assert_ne!(std::fs::read(desk.root().join("out/site.css")).unwrap(), b"mine");
}

/// Runs `f`, and checks that one undo takes all of it back and one redo brings it again.
fn one_step(e: &mut Editor, f: impl FnOnce(&mut Editor)) {
    let state = |e: &Editor| serde_json::to_value(&e.doc).unwrap();
    let before = state(e);
    f(e);
    let after = state(e);
    assert_ne!(before, after);
    e.undo().unwrap();
    assert_eq!(state(e), before);
    e.redo().unwrap();
    assert_eq!(state(e), after);
}

#[test]
fn every_change_is_one_step() {
    let (mut e, [home, phone, project, about, _]) = sites::portfolio();
    let title = e.node(about).unwrap().children[4];
    one_step(&mut e, |e| {
        e.set_site(SiteSettings { name: "New".into(), address: "example.com".into(), ..e.site().clone() })
            .unwrap_or_else(|_| e.set_site(SiteSettings { name: "New".into(), address: "http://example.com".into(), ..e.site().clone() }).unwrap())
    });
    one_step(&mut e, |e| e.set_site_page(about, Some(SitePage { slug: "me".into(), tablet: Some(phone), ..Default::default() })).unwrap());
    one_step(&mut e, |e| e.set_site_page(project, None).unwrap());
    one_step(&mut e, |e| e.change_site(&[title, home], &SiteChange { reveal: Some(SiteReveal::Blur), tag: Some(SiteTag::Div), ..Default::default() }).unwrap());
    one_step(&mut e, |e| e.set_site_link(title, Some(SiteLink::Contact("tel:+47 123".into()))).unwrap());
    one_step(&mut e, |e| e.set_site_link(title, Some(SiteLink::Web("https://a.test/x".into()))).unwrap());
    assert_eq!(site::link_of(&e.doc, title), Some(SiteLink::Web("https://a.test/x".into())));
    one_step(&mut e, |e| e.set_site_link(title, None).unwrap());
    let bad = [("a b", false), ("x/../y", false), ("me-2", true)];
    for (slug, fine) in bad {
        assert_eq!(e.set_site_page(about, Some(SitePage { slug: slug.into(), ..Default::default() })).is_ok(), fine, "{slug}");
    }
    assert!(e.set_site_page(about, Some(SitePage { phone: Some(about), ..Default::default() })).is_err());
    assert!(e.set_site_page(title, Some(SitePage::default())).is_err());
}

#[test]
fn files_keep_the_site_and_old_ones_have_none() {
    let (e, _) = sites::portfolio();
    let bytes = file::encode(&e.doc).unwrap();
    let back = file::decode(&bytes).unwrap();
    assert_eq!(back.site, e.doc.site);
    assert_eq!(site::pages(&back), site::pages(&e.doc));
    let plain = serde_json::to_string(&Editor::blank("x").doc).unwrap();
    assert!(!plain.contains("\"site\""), "a file without a site stays as it was");
}

/// A file that somebody made to do harm.
fn hostile() -> (Document, NodeId, NodeId) {
    let (mut e, home) = sites::product();
    let nasty = "\"><script>alert(1)</script><img src=x onerror=alert(1)>*/}body{display:none}";
    let ids: Vec<NodeId> = e.doc.nodes.keys().copied().collect();
    for id in ids {
        let n = e.doc.nodes.get_mut(&id).unwrap();
        n.name = nasty.into();
        if let NodeKind::Text(t) = &mut n.kind {
            t.content = nasty.into();
            t.runs.clear();
            t.style.font_family = "x;}</style><script>".into();
        }
        n.site = Some(Box::new(SiteProps {
            page: (id == home).then(|| SitePage {
                slug: "../../etc/passwd".into(),
                title: nasty.into(),
                language: nasty.into(),
                tablet: Some(home),
                phone: Some(NodeId(9999)),
                ..Default::default()
            }),
            alt: Some(nasty.into()),
            contact: "javascript:alert(1)".into(),
            marquee: 1e9,
            parallax: 1e30,
            hover: SiteHover::Lift,
            ..Default::default()
        }));
    }
    for v in e.doc.variables.values_mut() {
        v.name = nasty.into();
    }
    e.doc.site = SiteSettings {
        name: nasty.into(),
        address: "javascript:alert(1)//".into(),
        language: nasty.into(),
        icon: Some(NodeId(12345)),
        narrow: 3,
        chosen: true,
        ..Default::default()
    };
    (e.doc, home, NodeId(9999))
}

#[test]
fn a_hostile_file_stays_harmless() {
    let (doc, home, _) = hostile();
    let doc = Editor::open(file::decode(&file::encode(&doc).unwrap()).unwrap()).doc;
    let page = site::pages(&doc);
    assert!(page.iter().all(|p| !p.page.slug.contains("..") && p.page.tablet != Some(home)));
    let made = site::export(&doc).unwrap();
    for f in &made.files {
        assert!(!f.path.contains("..") && !f.path.starts_with('/') && f.path.chars().all(|c| c.is_ascii_alphanumeric() || "/-.".contains(c)), "{}", f.path);
        let Ok(text) = std::str::from_utf8(&f.bytes) else { continue };
        if f.path.ends_with(".html") {
            let scripts = text.matches("<script").count();
            assert!(scripts == text.matches("<script src=\"site.js\" defer></script>").count(), "{}", f.path);
            assert!(!text.contains("<img src=x") && !text.contains("javascript:"));
            assert!(!text.contains("NaN") && !text.contains("inf"));
        } else if f.path.ends_with(".css") {
            assert!(!text.contains("body{display") && !text.contains("</style") && !text.contains("NaN"));
        } else if f.path.ends_with(".svg") {
            assert!(!text.contains("<script"));
        }
    }
}

#[test]
fn writing_never_replaces_or_leaves_the_folder() {
    let desk = Desk::new("site-write");
    let (e, _) = sites::portfolio();
    let made = site::export(&e.doc).unwrap();
    let out = desk.dir.join("out");
    site::write(&made, &out, false).unwrap();
    assert!(site::write(&made, &out, false).is_err());
    std::fs::write(out.join("mine.txt"), "mine").unwrap();
    site::write(&made, &out, true).unwrap();
    assert_eq!(std::fs::read(out.join("mine.txt")).unwrap(), b"mine");
    #[cfg(unix)]
    {
        let (other, away) = (desk.dir.join("other"), desk.dir.join("away"));
        std::fs::create_dir_all(&other).unwrap();
        std::fs::create_dir_all(&away).unwrap();
        std::os::unix::fs::symlink(&away, other.join("assets")).unwrap();
        assert!(site::write(&made, &other, true).is_err());
        assert_eq!(std::fs::read_dir(&away).unwrap().count(), 0);
    }
}

#[allow(dead_code)]
#[path = "common/sample.rs"]
mod sample;

/// Components, variants, vectors, glass, overlays: a design that was not made for the web.
#[test]
fn an_app_design_becomes_a_site_too() {
    let (e, _) = sample::everything();
    let made = site::export(&e.doc).unwrap();
    keep("app", &e, &made, &[]);
    assert!(made.pages >= 2);
}

#[test]
fn a_started_page_becomes_a_site() {
    let mut e = Editor::blank("Start");
    let page = e.add_site_start("Home").unwrap();
    for (block, name, _) in site::Block::ALL {
        if !["header", "footer"].contains(&name) {
            e.add_site_block(page, block, None).unwrap();
        }
    }
    let made = site::export(&e.doc).unwrap();
    assert!(made.files.iter().any(|f| f.path == "index.html"));
    if let Some(dir) = std::env::var_os("VOUY_DESIGN_SITES") {
        site::write(&made, &std::path::Path::new(&dir).join("start"), true).unwrap();
    }
}

#[test]
fn the_command_line_writes_a_site() {
    let desk = Desk::new("site-cli");
    let (from, to) = (desk.root().join("site.vouydesign"), desk.root().join("out"));
    std::fs::write(&from, file::encode(&sites::portfolio().0.doc).unwrap()).unwrap();
    let run = |args: &[&str]| {
        let args = ["site"].iter().chain(args).map(|a| (*a).into()).collect::<Vec<_>>();
        vouy_design_core::cli::parse(&args).map(vouy_design_core::cli::run).unwrap_or(2)
    };
    let (from, folder) = (from.to_str().unwrap(), to.to_str().unwrap());
    assert_eq!(run(&[from, folder]), 0);
    assert!(to.join("index.html").is_file() && to.join("site.css").is_file());
    assert_eq!(run(&[from, folder]), 1, "it is there already");
    assert_eq!(run(&[from, folder, "--overwrite"]), 0);
    for wrong in [&[from][..], &[], &[from, folder, "--fast"], &[from, folder, "x"]] {
        assert_eq!(run(wrong), 2, "{wrong:?}");
    }
}
