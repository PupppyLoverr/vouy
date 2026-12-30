//! Animation, layers on top of each other, and small screens on exported websites.
//! With `VOUY_DESIGN_SITES` set to a folder, the pages are written there to be looked at in a browser.

mod common;

use std::collections::BTreeMap;

use common::Desk;
use serde_json::json;
use vouy_design_core::doc::motion::{AnimProperty as P, AnimValue as V};
use vouy_design_core::doc::{Color, NodeId, PaintKind, SiteHover, SitePage, SiteReveal, Vec2};
use vouy_design_core::ops::Write;
use vouy_design_core::site::{self, Site, SiteChange};
use vouy_design_core::{Editor, blocks};

fn page(markup: &str) -> Editor {
    let mut e = Editor::blank("Site");
    let parent = e.page();
    e.write_markup(markup, Write::Into { parent, index: None }, &BTreeMap::new()).unwrap();
    e
}

fn named(e: &Editor, name: &str) -> NodeId {
    e.doc.nodes.values().find(|n| n.name == name).unwrap_or_else(|| panic!("no {name}")).id
}

fn made(e: &Editor, name: &str) -> Site {
    let site = site::export(&e.doc).unwrap();
    if let Some(dir) = std::env::var_os("VOUY_DESIGN_SITES") {
        site::write(&site, &std::path::Path::new(&dir).join(name), true).unwrap();
    }
    site
}

fn read<'a>(site: &'a Site, path: &str) -> &'a str {
    std::str::from_utf8(&site.files.iter().find(|f| f.path == path).unwrap().bytes).unwrap()
}

/// The rules that a selector has at the drawn width.
fn rule<'a>(css: &'a str, selector: &str) -> &'a str {
    css.split_once(&format!("\n{selector} {{\n")).unwrap_or_else(|| panic!("no {selector} in {css}")).1.split_once('}').unwrap().0
}

fn frames<'a>(css: &'a str, name: &str) -> &'a str {
    css.split_once(&format!("@keyframes {name} {{\n")).unwrap_or_else(|| panic!("no {name} in {css}")).1.split_once("\n  }").unwrap().0
}

fn at(x: f32, y: f32) -> Option<V> {
    Some(V::Vec2(Vec2::new(x, y)))
}

#[test]
fn a_layer_of_a_drawn_page_ends_where_it_was_drawn() {
    let mut e = page(
        r##"<frame name="Home" w=1440 h=900 fill=#FFFFFF><text name="Title" x=80 y=200 size=64>Big words</text>
        <rect name="Card A" x=80 y=500 w=300 h=200 fill=#1E90FF/><rect name="Card B" x=420 y=500 w=300 h=200 fill=#FF8800/></frame>"##,
    );
    let (card, title) = (named(&e, "Card B"), named(&e, "Title"));
    e.set_key(card, P::Position, 0, at(420., 560.), None).unwrap();
    e.set_key(card, P::Position, 500, at(420., 500.), None).unwrap();
    e.set_key(title, P::Position, 0, at(-400., 200.), None).unwrap();
    e.set_key(title, P::Position, 500, at(80., 200.), None).unwrap();
    let site = made(&e, "free");
    let css = read(&site, "site.css");
    assert!(frames(css, "card-b-move").contains("0% { translate: 0px 60px; }") && frames(css, "card-b-move").contains("100% { translate: 0px 0px; }"));
    assert!(frames(css, "title-move").contains("0% { translate: -480px 0px; }") && frames(css, "title-move").contains("100% { translate: 0px 0px; }"));
}

#[test]
fn a_shape_behind_text_stays_behind() {
    let e = page(
        r##"<frame name="Home" w=1440 h=1000 fill=#FFFFFF><ellipse name="Blob" x=300 y=150 w=500 h=500 fill=#FFC0CB/>
        <text name="Small" x=200 y=200 size=20>A line above</text><text name="Words" x=200 y=300 size=80>Big words here</text></frame>"##,
    );
    let site = made(&e, "blob");
    let css = read(&site, "site.css");
    assert!(rule(css, ".blob").contains("position: absolute"));
    assert!(rule(css, ".words").contains("position: relative") && rule(css, ".small").contains("position: relative"));
}

#[test]
fn a_header_keeps_its_menu_button_on_a_phone() {
    let e = blocks::all().iter().find(|b| b.id == "landing").unwrap().document().unwrap();
    let site = made(&e, "landing");
    let phone = read(&site, "site.css").split_once("@media (max-width: 640px)").unwrap().1;
    let header = phone.split_once("  .navigation {").unwrap().1.split_once('}').unwrap().0;
    assert!(header.contains("flex-wrap: wrap"), "{header}");
    let e = page(
        r##"<col name="Home" w=1440><row name="Header" w=fill justify=between p=20><text name="Logo" size=18>Logo</text>
        <row name="Nav" gap=60><text size=16>Product and more</text><text size=16>Pricing and plans</text><text size=16>Questions</text></row></row>
        <col name="Part" w=fill h=400/><col name="Other" w=fill h=400/></col>"##,
    );
    let site = made(&e, "header");
    assert!(read(&site, "index.html").contains("menu-button") && !read(&site, "site.css").contains("flex-wrap"));
}

#[test]
fn a_clipped_frame_does_not_hold_back_effects() {
    let mut e =
        page(r##"<col name="Home" w=1440 h=2000><col name="Stage" w=600 h=400 clip fill=#EEEEEE><rect name="Shown" w=300 h=700 fill=#FF0000/></col></col>"##);
    e.change_site(&[named(&e, "Shown")], &SiteChange { reveal: Some(SiteReveal::Fade), ..Default::default() }).unwrap();
    let site = made(&e, "clip");
    let stage = rule(read(&site, "site.css"), ".stage");
    assert!(stage.contains("overflow: clip") && stage.contains("min-width"), "{stage}");
}

#[test]
fn a_phone_frame_plays_its_own_animation() {
    let mut e = page(r##"<col name="Home" w=1200 h=600><rect name="Bar" w=800 h=120 fill=#1E90FF/><rect name="Panel" w=300 h=100 fill=#222222/></col>"##);
    let (home, page) = (named(&e, "Home"), e.page());
    let (bar, panel) = (named(&e, "Bar"), named(&e, "Panel"));
    e.set_key(bar, P::Width, 0, Some(V::Scalar(100.)), None).unwrap();
    e.set_key(bar, P::Width, 400, Some(V::Scalar(800.)), None).unwrap();
    let phone = r##"<col name="Home / Phone" x=1400 w=390 h=600><rect name="Bar" w=200 h=60 fill=#FF8800/><rect name="Panel" w=200 h=90 fill=#222222/></col>"##;
    e.write_markup(phone, Write::Into { parent: page, index: None }, &BTreeMap::new()).unwrap();
    let phone = named(&e, "Home / Phone");
    let small = e.doc.nodes.values().find(|n| n.name == "Panel" && n.id != panel).unwrap().id;
    e.add_preset(&[small], "Rise", 0).unwrap();
    e.set_site_page(home, Some(SitePage { phone: Some(phone), ..Default::default() })).unwrap();
    let site = made(&e, "phone");
    let moves = read(&site, "site.css").split_once("(prefers-reduced-motion: no-preference) {\n  .bar").unwrap().1;
    let (wide, narrow) = moves.split_once("@media (max-width: 640px)").unwrap();
    assert!(wide.contains("bar-size") && !wide.contains("panel"), "{wide}");
    assert!(narrow.contains(".bar {\n      animation: none;") && narrow.contains("panel_phone-move 0.8s"), "{narrow}");
}

#[test]
fn an_animation_gives_the_layer_back_to_the_page() {
    let mut e = page(
        r##"<vars collection="Theme"><var name="card" light="#EEEEF2" dark="#222226"/><var name="paper" light="#FFFFFF" dark="#101012"/></vars>
        <col name="Home" w=1440 p=40 gap=40 fill=$paper><rect name="Bar" w=600 h=80 fill=$card/><rect name="Gone" w=600 h=80 fill=#111111/>
        <row name="Cards" w=fill gap=20><col name="One" w=fill h=200 fill=$card/><col name="Two" w=fill h=200 fill=$card/></row></col>"##,
    );
    let [bar, gone, one] = ["Bar", "Gone", "One"].map(|n| named(&e, n));
    e.set_key(bar, P::FillColor, 0, Some(V::Color(Color::rgb(255, 0, 0))), None).unwrap();
    e.set_key(bar, P::FillColor, 400, Some(V::Color(Color::rgb(0xEE, 0xEE, 0xF2))), None).unwrap();
    e.set_key(bar, P::Width, 0, Some(V::Scalar(100.)), None).unwrap();
    e.set_key(bar, P::Width, 400, Some(V::Scalar(600.)), None).unwrap();
    e.set_key(gone, P::Opacity, 0, Some(V::Scalar(1.)), None).unwrap();
    e.set_key(gone, P::Opacity, 400, Some(V::Scalar(0.2)), None).unwrap();
    e.add_preset(&[one], "Rise", 0).unwrap();
    e.change_site(&[one, named(&e, "Two")], &SiteChange { hover: Some(SiteHover::Lift), ..Default::default() }).unwrap();
    let site = made(&e, "back");
    let css = read(&site, "site.css");
    assert!(css.contains("one-move 0.8s linear 0s 1 backwards") && css.contains("gone-fade 0.4s linear 0s 1 both"), "{css}");
    let size = frames(css, "bar-size");
    assert!(size.contains("0% { width: 100px; }") && !size.contains("600px") && !size.contains("height"), "{size}");
    assert!(frames(css, "bar-fill").contains("100% { background: var(--color-card); }"), "{css}");
}

#[test]
fn names_of_layers_do_not_meet_those_of_the_page() {
    let mut e = page(
        r##"<col name="Home" w=1200><rect name="Reveal" w=300 h=100 fill=#111111/><rect name="Other" w=300 h=100 fill=#222222/><row name="Only phone"><text>Here</text></row></col>"##,
    );
    let reveal = named(&e, "Reveal");
    e.set_key(reveal, P::Opacity, 0, Some(V::Scalar(0.2)), None).unwrap();
    e.set_key(reveal, P::Opacity, 400, Some(V::Scalar(0.9)), None).unwrap();
    e.change_site(&[named(&e, "Other")], &SiteChange { reveal: Some(SiteReveal::Fade), ..Default::default() }).unwrap();
    let site = made(&e, "names");
    assert_eq!(read(&site, "site.css").matches("@keyframes reveal-fade ").count(), 1);
    assert!(read(&site, "index.html").contains("class=\"only-phone-2\""));
}

#[test]
fn a_shape_that_changes_color_is_named_in_the_notes() {
    let mut e = page(r##"<col name="Home" w=1200><star name="Star" size=60 fill=#F5A623/></col>"##);
    let star = named(&e, "Star");
    e.set_key(star, P::FillColor, 0, Some(V::Color(Color::rgb(0, 0, 255))), None).unwrap();
    let site = made(&e, "star");
    assert!(site.notes.iter().any(|n| n == "The color animation of \"Star\" does not play on the website."), "{:?}", site.notes);
}

#[test]
fn a_moving_band_has_one_copy_that_the_keyboard_skips() {
    let mut e = page(r##"<col name="Home" w=1200><row name="Band" gap=20><text name="Alpha" size=20>Alpha</text></row></col>"##);
    e.set_site_link(named(&e, "Alpha"), Some(site::SiteLink::Web("https://example.com/".into()))).unwrap();
    e.change_site(&[named(&e, "Band")], &SiteChange { marquee: Some(10.), ..Default::default() }).unwrap();
    let site = made(&e, "band");
    let html = read(&site, "index.html");
    assert_eq!((html.matches("<a ").count(), html.matches("tabindex=\"-1\"").count(), html.matches("aria-hidden").count()), (2, 1, 1), "{html}");
}

#[test]
fn bands_in_bands_do_not_grow_the_page() {
    let mut text = String::from("<text name=\"Word\" size=20>Word</text>");
    for i in 0..24 {
        text = format!("<row name=\"Band {i}\">{text}</row>");
    }
    let mut e = page(&format!("<col name=\"Home\" w=1200>{text}</col>"));
    let bands: Vec<NodeId> = e.doc.nodes.values().filter(|n| n.name.starts_with("Band")).map(|n| n.id).collect();
    e.change_site(&bands, &SiteChange { marquee: Some(10.), ..Default::default() }).unwrap();
    assert_eq!(read(&made(&e, "bands"), "index.html").matches("Word").count(), 2);
}

#[test]
fn a_picture_that_is_not_there_is_refused() {
    let mut e = page(r##"<frame name="Home" w=300 h=300 fill=#FFFFFF><rect name="Box" w=50 h=50/></frame>"##);
    let (home, before) = (named(&e, "Home"), e.doc.nodes.len());
    let into = Write::Into { parent: home, index: None };
    let said = e.write_markup("<rect w=50 h=50 fill=\"image(p.png)\"/>", into, &BTreeMap::new()).unwrap_err().to_string();
    assert!(said.contains("There is no picture \"p.png\"") && said.contains("<image src=\"p.png\"/>"), "{said}");
    assert_eq!(e.doc.nodes.len(), before);
    // A file can come with such a hole.
    let mut doc = e.doc.clone();
    let n = doc.get_mut(home).unwrap();
    n.fills.push(vouy_design_core::doc::Paint {
        kind: PaintKind::Image { image_ref: "gone".into(), scale_mode: Default::default(), props: Default::default() },
        ..n.fills[0].clone()
    });
    let site = site::export(&doc).unwrap();
    assert!(!read(&site, "site.css").contains("lightgray"), "{}", read(&site, "site.css"));
}

#[test]
fn too_many_attributes_are_refused_at_once() {
    let many: String = (0..60_000).map(|i| format!(" a{i}")).collect();
    let mut e = Editor::blank("Site");
    let into = Write::Into { parent: e.page(), index: None };
    let said = e.write_markup(&format!("<col{many}/>"), into, &BTreeMap::new()).unwrap_err().to_string();
    assert!(said.contains("more than 200 attributes"), "{said}");
}

#[test]
fn the_page_for_missing_addresses_finds_its_style_anywhere() {
    let mut e = page("<col name=\"Home\" w=1200><text>Hello</text></col>");
    let missing = |e: &Editor| read(&site::export(&e.doc).unwrap(), "404.html").to_string();
    assert!(missing(&e).contains("href=\"/site.css\"") && missing(&e).contains("<a href=\"/\">"));
    let settings = vouy_design_core::doc::SiteSettings { address: "https://example.com/shop/".into(), ..e.site().clone() };
    e.set_site(settings).unwrap();
    assert!(missing(&e).contains("href=\"/shop/site.css\"") && missing(&e).contains("<a href=\"/shop/\">"));
}

#[test]
fn a_site_is_written_whole_or_not_at_all() {
    let desk = Desk::new("site-whole");
    let e = page("<col name=\"Home\" w=1200><star name=\"Star\" size=60 fill=#F5A623/></col>");
    let site = site::export(&e.doc).unwrap();
    let out = desk.root().join("out");
    std::fs::create_dir_all(&out).unwrap();
    for f in ["assets", "index.html"] {
        std::fs::write(out.join(f), "old").unwrap();
    }
    let untouched = || std::fs::read(out.join("index.html")).unwrap() == b"old" && std::fs::read_dir(&out).unwrap().count() == 2;
    let said = site::write(&site, &out, true).unwrap_err().to_string();
    assert!(said.contains("\"assets\"") && untouched(), "{said}");
    std::fs::write(desk.root().join("a.vouydesign"), vouy_design_core::file::encode(&e.doc).unwrap()).unwrap();
    let args = json!({"file": "a.vouydesign", "action": "export", "to": "out", "overwrite": true});
    let said = desk.tools().call("design_site", &args).unwrap().err().unwrap().to_string();
    assert!(said.contains("\"assets\"") && untouched(), "{said}");
}
