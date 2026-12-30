//! Entries from files and forms on a website, from the tools to a browser.

#[allow(dead_code)]
mod common;

use common::Desk;
use serde_json::{Value, json};
use vouy_design_core::doc::{NodeId, SiteForm, SiteList};
use vouy_design_core::site::{self, Site, pages};
use vouy_design_core::{Editor, file};

const EVIL: &str = "<script>window.evil=1</script>";

fn run(desk: &Desk, name: &str, mut args: Value) -> Result<Value, String> {
    args["file"] = json!("a.vouydesign");
    desk.tools().call(name, &args).unwrap().map(|r| r.data).map_err(|e| e.to_string())
}

fn picture(r: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 6, image::Rgb([r, 90, 60])).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn posts(desk: &Desk) {
    let dir = desk.root().join("posts");
    std::fs::create_dir_all(dir.join("img")).unwrap();
    std::fs::write(dir.join("img/a.png"), picture(200)).unwrap();
    std::fs::write(dir.join("img/b.png"), picture(20)).unwrap();
    let write = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
    write(
        "one.md",
        format!(
            "---\ntitle: First {EVIL}\ndate: 2026-01-05\ncover: img/a.png\nmore: javascript:alert(1)\n---\n## A part\n\nSome **bold** words {EVIL} and [a link](https://example.org/?a=1&b=2) and [a bad one](javascript:alert(1)).\n\n- x\n- y\n\n![Inside](img/b.png)\n"
        ),
    );
    write("two.md", "---\ntitle: Second\ndate: 2026-03-01\ncover: img/none.png\nmore: https://example.org/two\n---\nShort.\n".into());
    write("three.md", "---\ntitle: Third\ndate: 2026-02-01\ncover: img/b.png\n---\nLast.\n".into());
}

/// A page with a list of posts and a form, and a frame for the page of a post. All of it is made with the tools.
fn made(desk: &Desk) -> Value {
    posts(desk);
    run(desk, "design_create", json!({})).unwrap();
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "home", "name": "Blog", "w": 1200, "h": 900, "fill": "#ffffff"},
        {"op": "arrange", "action": "auto_layout", "ids": ["$home"], "direction": "vertical", "gap": 40, "padding": 60},
        {"op": "add", "kind": "text", "parent": "$home", "text": "All posts", "font_size": 48},
        {"op": "add", "kind": "frame", "as": "list", "name": "Posts", "parent": "$home", "w": 1080, "h": 200},
        {"op": "arrange", "action": "auto_layout", "ids": ["$list"], "direction": "horizontal", "gap": 24, "padding": 0},
        {"op": "add", "kind": "frame", "as": "card", "name": "Card", "parent": "$list", "w": 340, "h": 200, "fill": "#eeeeee"},
        {"op": "arrange", "action": "auto_layout", "ids": ["$card"], "direction": "vertical", "gap": 8, "padding": 16},
        {"op": "add", "kind": "rectangle", "as": "cover", "name": "Cover", "parent": "$card", "w": 300, "h": 120, "fill": "#cccccc"},
        {"op": "add", "kind": "text", "as": "name", "parent": "$card", "text": "Sample title", "font_size": 20},
        {"op": "add", "kind": "text", "as": "more", "parent": "$card", "text": "Elsewhere", "font_size": 14},
        {"op": "add", "kind": "frame", "as": "post", "name": "Post", "x": 1400, "w": 1200, "h": 900, "fill": "#ffffff"},
        {"op": "arrange", "action": "auto_layout", "ids": ["$post"], "direction": "vertical", "gap": 24, "padding": 60},
        {"op": "add", "kind": "text", "as": "title", "parent": "$post", "text": "Sample", "font_size": 56},
        {"op": "add", "kind": "text", "as": "body", "parent": "$post", "text": "Words", "font_size": 18, "w": 700},
        {"op": "site", "action": "settings", "address": "https://example.com", "name": "Notes"},
        {"op": "site", "action": "collection", "collection": "Posts", "source": "posts", "slug": "blog", "template": "$post"},
        {"op": "site", "action": "entries", "ids": ["$list"], "collection": "Posts", "sort": "date", "descending": true},
        {"op": "site", "action": "bind", "ids": ["$name"], "text_field": "title", "link_field": "page"},
        {"op": "site", "action": "bind", "ids": ["$cover"], "picture_field": "cover"},
        {"op": "site", "action": "bind", "ids": ["$more"], "link_field": "more"},
        {"op": "site", "action": "bind", "ids": ["$title"], "text_field": "title"},
        {"op": "site", "action": "bind", "ids": ["$body"], "text_field": "body"},
        {"op": "site", "action": "add_section", "id": "$home", "section": "form", "as": "section"}
    ]);
    let done = run(desk, "design_batch", json!({"steps": steps})).unwrap();
    json!(done["results"].as_array().unwrap().iter().map(|r| r["ids"][0].clone()).collect::<Vec<_>>())
}

fn open(desk: &Desk) -> Editor {
    Editor::open(file::decode(&std::fs::read(desk.root().join("a.vouydesign")).unwrap()).unwrap())
}

fn read<'a>(site: &'a Site, path: &str) -> &'a str {
    let f = site.files.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("no {path} in {:?}", site.files.iter().map(|f| &f.path).collect::<Vec<_>>()));
    std::str::from_utf8(&f.bytes).unwrap()
}

fn form_in(e: &Editor) -> NodeId {
    e.doc.nodes.values().find(|n| n.site.as_ref().is_some_and(|s| s.form.is_some())).unwrap().id
}

#[test]
fn posts_become_cards_and_pages() {
    let desk = Desk::new("entries");
    let ids = made(&desk);
    let e = open(&desk);
    // The file is complete: the folder is not needed any more.
    std::fs::remove_dir_all(desk.root().join("posts")).unwrap();
    let before = e.doc.nodes.len();
    let site = site::export(&e.doc).unwrap();
    assert_eq!(e.doc.nodes.len(), before);
    assert_eq!((pages(&e.doc).len(), site.pages), (1, 4));
    let home = read(&site, "index.html");
    let at = |s: &str| home.find(s).unwrap_or_else(|| panic!("no {s} in {home}"));
    assert!(at("Second") < at("Third") && at("Third") < at("First &lt;script&gt;"));
    assert!(home.contains("href=\"blog/one.html\"") && home.contains("href=\"blog/two.html\"") && home.contains("href=\"https://example.org/two\""));
    assert!(!home.contains("Sample title") && !home.contains("<script") && !home.contains("javascript:"));
    // The post without its picture shows none, not that of the card.
    assert_eq!(home.matches("<img").count(), 2, "{home}");
    let post = read(&site, "blog/one.html");
    for part in [
        "<h1",
        "<h2>A part</h2>",
        "<strong>bold</strong>",
        "<li>x</li>",
        "href=\"https://example.org/?a=1&amp;b=2\"",
        "src=\"../assets/",
        "alt=\"Inside\"",
        "<title>First &lt;script&gt;",
    ] {
        assert!(post.contains(part), "no {part} in {post}");
    }
    assert!(!post.contains("<script") && !post.contains("href=\"javascript"));
    let feed = read(&site, "blog/feed.xml");
    assert!(feed.contains("<pubDate>Mon, 05 Jan 2026 00:00:00 +0000</pubDate>"), "{feed}");
    assert!(feed.contains("<link>https://example.com/blog/two.html</link>") && !feed.contains("<script"));
    assert!(read(&site, "sitemap.xml").contains("https://example.com/blog/three.html"));
    assert!(home.contains("href=\"blog/feed.xml\"") && post.contains("href=\"../blog/feed.xml\""));
    let list = run(&desk, "design_site", json!({"action": "list"})).unwrap();
    assert_eq!((&list["collections"][0]["entries"], &list["collections"][0]["template"]), (&json!(3), &ids[10]));
    assert!(list["layers"].as_array().unwrap().iter().any(|l| l["text_field"] == "body"), "{list}");
}

#[test]
fn reading_again_keeps_the_rest_and_is_one_step() {
    let desk = Desk::new("again");
    let ids = made(&desk);
    std::fs::write(desk.root().join("posts/four.md"), "---\ntitle: Fourth\ndate: 2026-04-01\n---\nNew.").unwrap();
    let done = run(&desk, "design_site", json!({"action": "read_again", "collection": "Posts"})).unwrap();
    assert_eq!(done["entries"], 4, "{done}");
    let c = &open(&desk).doc.site.collections[0];
    assert_eq!((c.entries.len(), c.slug.as_str(), c.template.map(|t| json!(t.0))), (4, "blog", Some(ids[10].clone())));
    run(&desk, "design_undo", json!({})).unwrap();
    assert_eq!(open(&desk).doc.site.collections[0].entries.len(), 3);
    run(&desk, "design_site", json!({"action": "entries", "ids": [ids[3]], "collection": "Posts", "limit": 1})).unwrap();
    let home = read(&site::export(&open(&desk).doc).unwrap(), "index.html").to_string();
    assert!(home.contains("First") && !home.contains("Second"));
    run(&desk, "design_site", json!({"action": "remove_collection", "collection": "Posts"})).unwrap();
    let check = run(&desk, "design_site", json!({"action": "check"})).unwrap();
    assert!(check.to_string().contains("which is not there"), "{check}");
}

#[test]
fn a_table_and_wrong_requests() {
    let desk = Desk::new("table");
    let ids = made(&desk);
    std::fs::write(desk.root().join("people.csv"), "Name,Site\n\"Mira, H\",https://mira.test\nJon,\n").unwrap();
    run(&desk, "design_site", json!({"action": "collection", "collection": "People", "source": "people.csv"})).unwrap();
    run(&desk, "design_site", json!({"action": "entries", "ids": [ids[3]], "collection": "People", "sort": "Name"})).unwrap();
    run(&desk, "design_site", json!({"action": "bind", "ids": [ids[8]], "text_field": "Name", "link_field": "Site"})).unwrap();
    let site = site::export(&open(&desk).doc).unwrap();
    let home = read(&site, "index.html");
    assert!(home.find("Jon").unwrap() < home.find("Mira, H").unwrap() && home.contains("https://mira.test"));
    let refused = |args: Value, why: &str| {
        let e = run(&desk, "design_site", args.clone()).unwrap_err();
        assert!(e.contains(why), "{args}: {e}");
    };
    for bad in ["../posts", "/etc", "//server/share", "a.txt/..", "missing", "missing.csv"] {
        refused(json!({"action": "collection", "collection": "X", "source": bad}), "");
    }
    refused(json!({"action": "collection", "collection": "X"}), "source");
    refused(json!({"action": "read_again", "collection": "X"}), "no collection");
    refused(json!({"action": "bind", "ids": [ids[8]], "text_field": "Nothing"}), "no field");
    refused(json!({"action": "bind", "ids": [ids[7]], "text_field": "Name"}), "text layer");
    refused(json!({"action": "entries", "ids": [ids[7]], "collection": "People"}), "auto layout");
    refused(json!({"action": "entries", "ids": [ids[5]], "collection": "People"}), "inside another");
    refused(json!({"action": "collection", "collection": "Posts", "template": ids[5]}), "page of entries");
}

#[cfg(unix)]
#[test]
fn links_do_not_lead_out_of_the_folder() {
    let desk = Desk::new("out");
    posts(&desk);
    run(&desk, "design_create", json!({})).unwrap();
    let outside = std::env::temp_dir().join(format!("vouy-design-secret-{}.md", std::process::id()));
    std::fs::write(&outside, "secret").unwrap();
    std::os::unix::fs::symlink(&outside, desk.root().join("posts/z.md")).unwrap();
    let done = run(&desk, "design_site", json!({"action": "collection", "collection": "Posts", "source": "posts"}));
    std::fs::remove_file(&outside).unwrap();
    assert!(done.unwrap_err().contains("outside"));
}

#[test]
fn a_form_is_a_real_form() {
    let desk = Desk::new("form");
    made(&desk);
    let form = form_in(&open(&desk));
    let problems = |desk: &Desk| run(desk, "design_site", json!({"action": "check"})).unwrap()["problems"].to_string();
    assert!(problems(&desk).contains("has no address to send to"));
    assert!(read(&site::export(&open(&desk).doc).unwrap(), "index.html").contains("form-action 'none'"));
    let call = |args: Value| run(&desk, "design_site", args);
    for bad in ["javascript:alert(1)", "http://example.org", "tel:1", "https://a.test;script-src"] {
        assert!(call(json!({"action": "form", "id": form.0, "send_to": bad})).is_err(), "{bad}");
    }
    call(json!({"action": "form", "id": form.0, "send_to": "https://forms.example.org/send?x=1&y=2"})).unwrap();
    call(json!({"action": "add_field", "id": form.0, "kind": "choice", "label": "Topic", "options": ["Work", "\"><script>"], "required": true})).unwrap();
    call(json!({"action": "add_field", "id": form.0, "kind": "checkbox", "label": "I agree"})).unwrap();
    assert!(call(json!({"action": "add_field", "id": form.0, "label": " "})).is_err());
    assert!(!problems(&desk).contains("The form") && !problems(&desk).contains("The field"), "{}", problems(&desk));
    let made = site::export(&open(&desk).doc).unwrap();
    let home = read(&made, "index.html");
    for part in [
        "<form ",
        "action=\"https://forms.example.org/send?x=1&amp;y=2\" method=\"post\"",
        "form-action https://forms.example.org\"",
        "for=\"field-name\"",
        "type=\"email\" autocomplete=\"email\" id=\"field-mail\" name=\"mail\" placeholder=\"you@example.com\" required",
        "<textarea",
        "<select",
        "<option>&quot;&gt;&lt;script&gt;</option>",
        "type=\"checkbox\"",
        "type=\"submit\"",
    ] {
        assert!(home.contains(part), "no {part} in {home}");
    }
    assert_eq!((home.matches("<label").count(), home.matches("aria-label").count()), (5, 0), "{home}");
    assert!(home.find("type=\"checkbox\"").unwrap() < home.find("type=\"submit\"").unwrap());
    // A field without words around it is on the list.
    let mut e = open(&desk);
    let field = site::forms::fields_of(&e.doc, form)[0];
    let row = e.doc.get(field).unwrap().parent.unwrap();
    let label = e.doc.get(row).unwrap().children[0];
    let mut f = site::props_of(&e.doc, field).field.clone().unwrap();
    f.label.clear();
    e.set_site_field(field, Some(f)).unwrap();
    assert!(!site::problems(&e.doc).iter().any(|p| p.text.contains("has no label")));
    e.delete(&[label]).unwrap();
    assert!(site::problems(&e.doc).iter().any(|p| p.layer == Some(field) && p.text.contains("has no label")));
    e.set_site_form(form, Some(SiteForm { action: "mailto:me@example.org".into(), get: true })).unwrap();
    let mail = site::export(&e.doc).unwrap();
    assert!(read(&mail, "index.html").contains("action=\"mailto:me@example.org\" method=\"post\" enctype=\"text/plain\""));
}

#[test]
fn a_hostile_file_is_brought_into_limits() {
    let desk = Desk::new("hostile");
    made(&desk);
    let mut doc = open(&desk).doc;
    let form = form_in(&open(&desk));
    let c = &mut doc.site.collections[0];
    c.slug = "../../etc".into();
    c.source = "//server/share".into();
    c.entries[0].slug = "../x".into();
    c.entries[1].values.clear();
    c.entries[2].slug = "nul".into();
    doc.nodes.get_mut(&form).unwrap().site.as_mut().unwrap().form = Some(SiteForm { action: "javascript:alert(1)".into(), get: false });
    let e = Editor::open(file::decode(&file::encode(&doc).unwrap()).unwrap());
    assert!(e.doc.site.collections[0].source.is_empty());
    let made = site::export(&e.doc).unwrap();
    assert!(made.files.iter().all(|f| !f.path.contains("..") && !f.path.contains("nul.")), "{:?}", made.files.iter().map(|f| &f.path).collect::<Vec<_>>());
    assert!(!read(&made, "index.html").contains("javascript:"));
}

#[test]
fn lists_and_new_fields_are_one_step() {
    let desk = Desk::new("steps");
    let ids = made(&desk);
    let mut e = open(&desk);
    let list = NodeId(ids[3].as_u64().unwrap());
    let state = |e: &Editor| serde_json::to_value(&e.doc).unwrap();
    let before = state(&e);
    e.set_site_list(list, Some(SiteList { collection: "Posts".into(), limit: 2, ..Default::default() })).unwrap();
    assert_ne!(state(&e), before);
    e.undo().unwrap();
    assert_eq!(state(&e), before);
    let form = form_in(&e);
    let field = vouy_design_core::doc::SiteField { label: "Phone".into(), ..Default::default() };
    e.add_site_field(form, field).unwrap();
    assert_ne!(state(&e)["nodes"], before["nodes"]);
    e.undo().unwrap();
    assert_eq!(state(&e)["nodes"], before["nodes"]);
}

#[test]
fn a_frame_off_the_site_can_be_the_page_of_entries() {
    let desk = Desk::new("template");
    let ids = made(&desk);
    let post = ids[10].clone();
    let call = |args: Value| run(&desk, "design_site", args);
    let steps = json!([
        {"op": "site", "action": "new_page", "name": "About"},
        {"op": "add", "kind": "frame", "as": "other", "name": "Later", "x": 9000, "w": 1200, "h": 900, "fill": "#ffffff"},
        {"op": "add", "kind": "text", "as": "t", "parent": "$other", "text": "Sample", "font_size": 56},
        {"op": "site", "action": "collection", "collection": "Posts", "template": "$other"},
        {"op": "site", "action": "bind", "ids": ["$t"], "text_field": "title"}
    ]);
    run(&desk, "design_batch", json!({"steps": steps})).unwrap();
    let made = site::export(&open(&desk).doc).unwrap();
    assert!(read(&made, "blog/two.html").contains("Second"));
    assert!(read(&made, "blog/feed.xml").contains("blog/two.html"));
    // A page with the address of an entry is on the list before the export stops.
    call(json!({"action": "page", "id": post, "slug": "blog/two"})).unwrap();
    assert!(call(json!({"action": "check"})).unwrap()["problems"].to_string().contains("blog/two"));
    assert!(site::export(&open(&desk).doc).is_err());
}

#[test]
fn versions_for_phones_show_the_entries_too() {
    let desk = Desk::new("phone");
    made(&desk);
    let steps = json!([
        {"op": "add", "kind": "frame", "as": "p", "name": "Post / Phone", "x": 3000, "w": 390, "h": 800, "fill": "#ffffff"},
        {"op": "arrange", "action": "auto_layout", "ids": ["$p"], "direction": "vertical", "gap": 24, "padding": 20},
        {"op": "add", "kind": "text", "as": "t", "parent": "$p", "text": "Small sample", "font_size": 30},
        {"op": "site", "action": "bind", "ids": ["$t"], "text_field": "title"}
    ]);
    run(&desk, "design_batch", json!({"steps": steps})).unwrap();
    let made = site::export(&open(&desk).doc).unwrap();
    let two = read(&made, "blog/two.html");
    assert!(two.contains("Second") && !two.contains("Small sample") && !two.contains(">Sample<"), "{two}");
    assert!(!made.files.iter().any(|f| f.path.contains("phone")));
}

#[test]
fn many_entries_are_written_in_time() {
    let desk = Desk::new("many");
    made(&desk);
    for i in 0..497 {
        std::fs::write(
            desk.root().join(format!("posts/n{i}.md")),
            format!("---\ntitle: Entry {i}\ndate: 2025-01-01\n---\n{}", "Some words here. ".repeat(100)),
        )
        .unwrap();
    }
    run(&desk, "design_site", json!({"action": "read_again", "collection": "Posts"})).unwrap();
    let doc = open(&desk).doc;
    let start = std::time::Instant::now();
    let made = site::export(&doc).unwrap();
    eprintln!("500 entries: {:?}", start.elapsed());
    assert_eq!(made.pages, 501);
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

/// Fills in the form and follows a card in Chromium. `SITE_SHOTS` names a folder for screenshots.
#[test]
#[ignore = "needs node with playwright and Chromium"]
fn a_browser_uses_it() {
    let desk = Desk::new("entries-browser");
    made(&desk);
    let form = form_in(&open(&desk));
    run(&desk, "design_site", json!({"action": "form", "id": form.0, "send_to": "https://forms.example.org/send"})).unwrap();
    run(&desk, "design_site", json!({"action": "add_field", "id": form.0, "kind": "choice", "label": "Topic", "options": ["Work", "Play"]})).unwrap();
    run(&desk, "design_site", json!({"action": "add_field", "id": form.0, "kind": "checkbox", "label": "I agree", "required": true})).unwrap();
    run(&desk, "design_site", json!({"action": "export", "to": "out"})).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/browser/entries.cjs");
    let done = std::process::Command::new("node").arg(script).arg(desk.root().join("out/index.html")).status().unwrap();
    assert!(done.success());
}
