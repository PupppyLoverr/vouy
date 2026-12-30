//! What happens where the parts of the app meet, in one design that uses all of them.
//! `VOUY_DESIGN_SAMPLE` names a file to write it to.

#[path = "common/sample.rs"]
mod sample;

use sample::{everything, inner};
use vouy_design_core::doc::{GlassEffect, NodeId, NodeKind, PropValue, VariableValue, Vec2};
use vouy_design_core::ops::{Code, FindQuery, Rename};
use vouy_design_core::play::Player;
use vouy_design_core::{Editor, file};

fn text_of(e: &Editor, id: NodeId) -> String {
    let NodeKind::Text(t) = &e.node(id).unwrap().kind else { panic!("not a text") };
    t.content.clone()
}

fn click(p: &mut Player, at: [f32; 2], time: &mut f64) -> bool {
    let at = Vec2::new(at[0], at[1]);
    p.pointer_move(Some(at));
    p.pointer_down(at);
    let hit = p.pointer_up(at);
    for _ in 0..40 {
        *time += 25.;
        p.tick(*time);
    }
    hit
}

#[test]
fn it_is_saved_and_opened_without_a_loss() {
    let (e, _) = everything();
    let bytes = file::encode(&e.doc).unwrap();
    let opened = file::decode(&bytes).unwrap();
    assert_eq!(opened.nodes, e.doc.nodes);
    assert_eq!(opened.variables, e.doc.variables);
    assert_eq!(opened.comments, e.doc.comments);
    assert_eq!(opened.flows, e.doc.flows);
    assert_eq!(file::encode(&opened).unwrap(), bytes);
    if let Some(path) = std::env::var_os("VOUY_DESIGN_SAMPLE") {
        file::write_atomic(std::path::Path::new(&path), &bytes, true).unwrap();
    }
}

#[test]
fn every_step_can_be_taken_back_and_made_again() {
    let (mut e, _) = everything();
    let end = e.doc.nodes.clone();
    let mut steps = 0;
    while e.undo().unwrap() {
        steps += 1;
    }
    assert!(steps > 100, "{steps}");
    assert_eq!(e.doc.nodes.values().filter(|n| !matches!(n.kind, NodeKind::Page { .. })).count(), 0);
    assert!(e.doc.variables.is_empty() && e.doc.comments.is_empty() && e.doc.flows.is_empty());
    while e.redo().unwrap() {}
    assert_eq!(e.doc.nodes, end);
}

#[test]
fn glass_of_an_instance_follows_the_component_until_it_is_changed() {
    let (mut e, all) = everything();
    let frost = |e: &Editor, id| e.glass(id).map(|g| g.frost);
    let [a, b] = all.cards;
    assert_eq!([frost(&e, a), frost(&e, b)], [Some(6.); 2]);
    e.set_glass(&[a], Some(&GlassEffect { frost: 20., ..Default::default() })).unwrap();
    e.set_glass(&[all.card], Some(&GlassEffect { frost: 2., ..Default::default() })).unwrap();
    assert_eq!([frost(&e, a), frost(&e, b)], [Some(20.), Some(2.)]);
    assert!(!e.instance_changes(a).unwrap().is_empty());
    e.reset_instance(&[a]).unwrap();
    assert_eq!(frost(&e, a), Some(2.));
    // The bound corners go on following their variable, with the glass on them.
    assert_eq!(e.node(a).unwrap().corner_radii, [24.; 4]);
    e.set_glass(&[all.card], None).unwrap();
    assert_eq!([frost(&e, a), frost(&e, b)], [None; 2]);
}

#[test]
fn a_condition_reads_the_variable_that_a_click_changed() {
    let (e, all) = everything();
    let mut p = Player::new(&e.doc, all.home).unwrap();
    let mut time = 0.;
    p.tick(time);
    let b = e.bounds(all.button).unwrap();
    let on = [b.x + b.w / 2., b.y + b.h / 2.];
    assert!(click(&mut p, on, &mut time));
    assert_eq!(p.frame(), all.home, "the first click counts");
    assert!(click(&mut p, on, &mut time));
    assert_eq!(p.frame(), all.detail, "the second goes on");
    p.back();
    for _ in 0..40 {
        time += 25.;
        p.tick(time);
    }
    assert_eq!(p.frame(), all.home);
    let s = e.bounds(all.save).unwrap();
    assert!(click(&mut p, [s.x + 10., s.y + 10.], &mut time));
    assert_eq!(p.overlays().len(), 1, "the sheet opens over the screen: {:?}", all.sheet);
    p.restart();
    assert!(click(&mut p, on, &mut time) && p.frame() == all.home, "a restart forgets the count");
    // Nothing of this touched the design.
    let mode = &e.variable_collections().iter().find(|c| c.name == "State").unwrap().default_mode;
    assert_eq!(e.variable_value(&all.visits, mode), Some(VariableValue::Number(0.)));
}

#[test]
fn the_theme_changes_while_it_plays() {
    let (e, all) = everything();
    let mut p = Player::new(&e.doc, all.home).unwrap();
    p.tick(0.);
    let corner = |p: &mut Player| p.render(1.).unwrap().pixel(380, 500).unwrap().red();
    assert!(corner(&mut p) > 200);
    assert!(p.key("d") || p.key("D"));
    for i in 1..60 {
        p.tick(i as f64 * 25.);
    }
    assert!(corner(&mut p) < 60);
}

#[test]
fn code_of_an_instance_names_variables_and_blurs_what_is_behind() {
    let (e, all) = everything();
    let css = e.code(all.cards[1], Code::Css).unwrap();
    assert!(css.contains("backdrop-filter: blur(") && css.contains("var(--"), "{css}");
    for code in [Code::Html, Code::Tailwind, Code::React, Code::ReactTailwind] {
        let text = e.code(all.cards[1], code).unwrap();
        assert!(text.contains("Lake") && !text.contains("Ridge"), "the text of this instance: {text}");
        assert!(text.contains("backdrop") && text.contains("var(--"), "{text}");
    }
    let html = e.code(all.home, Code::Html).unwrap();
    assert!(html.contains("Walk today") && html.contains("Save") && html.contains("Lake"), "{html}");
    let button = e.code(all.button, Code::Css).unwrap();
    assert!(button.contains("var(--button-back)"), "{button}");
    let tokens = e.tokens_css();
    assert!(tokens.contains("--button-back: var(--color-accent)") && tokens.contains("dark"), "{tokens}");
}

#[test]
fn a_duplicated_frame_leaves_the_comments_with_the_original() {
    let (mut e, all) = everything();
    let page = e.page();
    let before = e.threads(page).len();
    let at = |e: &Editor| e.threads(page).into_iter().find(|t| t.id == all.thread).map(|t| e.thread_position(t)).unwrap();
    let place = at(&e);
    let twin = e.duplicate(&[all.home], Vec2::new(0., 900.)).unwrap()[0];
    assert_eq!(e.threads(page).len(), before, "a copy starts without comments");
    assert_eq!(at(&e), place);
    // The original goes, and its thread with it or to the page, never to nowhere.
    e.delete(&[all.home]).unwrap();
    let opened = file::decode(&file::encode(&e.doc).unwrap()).unwrap();
    assert_eq!(opened.comments, e.doc.comments);
    e.undo().unwrap();
    assert_eq!(at(&e), place);
    assert!(e.node(twin).is_ok());
}

#[test]
fn find_and_replace_reaches_variants_and_their_instances() {
    let (mut e, all) = everything();
    let page = e.page();
    let find = |e: &Editor, text: &str| e.find(&FindQuery { in_names: false, ..FindQuery::on_page(text, page) }).unwrap().len();
    // Both variants, and the button that shows the text of its component.
    let open = find(&e, "Open");
    assert!(open >= 2, "{open}");
    let query = FindQuery { in_names: false, ..FindQuery::on_page("Open", page) };
    e.replace(&query, None, "Begin").unwrap();
    assert_eq!(find(&e, "Open"), 0);
    assert_eq!(text_of(&e, inner(&e, all.button, "Label")), "Begin");
    assert_eq!(text_of(&e, inner(&e, all.save, "Label")), "Save", "a text of its own stays");
    let shown = e.instance_properties(all.button).unwrap().into_iter().find(|p| p.name == "Label").unwrap();
    assert_eq!(shown.value, PropValue::Text("Begin".into()));
    e.undo().unwrap();
    assert_eq!(text_of(&e, inner(&e, all.button, "Label")), "Open");
    assert_eq!(find(&e, "Open"), open);

    let query = FindQuery { in_texts: false, ..FindQuery::on_page("Label", page) };
    assert!(e.find(&query).unwrap().len() >= 2);
    e.rename_layers(&[all.cards[0], all.cards[1]], &Rename { to: "Card {n}".into(), start: 1, ..Default::default() }).unwrap();
    assert_eq!(e.node(all.cards[1]).unwrap().name.len(), 6);
}

#[test]
fn deleting_a_variable_that_everything_uses_keeps_what_is_shown() {
    let (mut e, all) = everything();
    let look = |e: &Editor| e.node(all.button).unwrap().fills.clone();
    let before = look(&e);
    e.delete_variables(&[all.accent.clone(), all.visits.clone()]).unwrap();
    assert_eq!(look(&e), before);
    let mut p = Player::new(&e.doc, all.home).unwrap();
    p.tick(0.);
    let mut time = 0.;
    let b = e.bounds(all.button).unwrap();
    click(&mut p, [b.x + 5., b.y + 5.], &mut time);
    assert!(p.render(0.5).is_some());
    let opened = file::decode(&file::encode(&e.doc).unwrap()).unwrap();
    assert_eq!(opened.nodes, e.doc.nodes);
    e.undo().unwrap();
    e.set_variable_mode(&[all.home], &all.theme, Some(&all.dark)).unwrap();
    assert_ne!(look(&e), before);
}

#[test]
fn it_plays_as_a_web_page_and_exports() {
    let (e, all) = everything();
    let web = vouy_design_core::play::export_html(&e.doc, all.home, 1.).unwrap();
    assert!(web.screens == 3 && web.html.contains("<script"));
    assert_eq!(e.export_jobs(None).len(), 6, "two pages with the same three settings");
}
