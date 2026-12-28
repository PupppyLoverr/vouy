//! What each stage gets: its instructions, its tools, and a task that the app writes from the papers. Numbers and states in
//! a task come from the app. Every text of the papers stands in it as material, so that a sentence from the footage cannot
//! travel through a card into the next talk and be obeyed there.

use crate::assistant::run::closed;
use crate::describe::clip_text;
use std::fmt::Write;
use vv_core::papers::*;
use vv_core::{Id, Project};

pub(super) struct Piece {
    pub brief: &'static str,
    pub tools: &'static [&'static str],
}

const RULES: &str = include_str!("../../docs/director/rules.md");

macro_rules! brief {
    ($f:literal) => {
        include_str!(concat!("../../docs/director/", $f, ".md"))
    };
}

pub(super) const UNDERSTAND: Piece = Piece { brief: brief!("understand"), tools: &["project_state", "media_list", "media_get", "media_search", "media_view", "media_transcript", "media_similar", "paper_get", "paper_edit"] };

pub(super) const TREATMENT: Piece = Piece { brief: brief!("treatment"), tools: &["project_state", "media_list", "media_get", "media_search", "media_view", "media_transcript", "recipe_list", "recipe_get", "paper_get", "paper_edit"] };

pub(super) const SCRIPT: Piece = Piece { brief: brief!("script"), tools: TREATMENT.tools };

/// No tool that sends, spends, exports, opens or marks a stage as done.
const CUT: &[&str] = &[
    "project_state", "timeline_get", "clip_get", "media_list", "media_get", "media_search", "media_view", "media_transcript", "clip_add", "clip_remove", "clip_move", "clip_split", "clip_trim", "clip_update", "clip_slip", "clip_speed", "timeline_range",
    "title_add", "title_text", "chart_make", "transition_add", "transition_update", "effect_add", "effect_update", "param_set", "animate", "look_apply", "motion_apply", "color_match", "words_get", "words_cut", "words_move", "speech_clean", "captions_make",
    "library_search", "sound_add", "sound_level", "sound_measure", "sound_beats", "voice_make", "music_make", "music_duck", "undo", "view_frame", "view_strip", "film_check", "catalog", "scene_list", "scene_lay", "paper_get", "paper_edit",
];

pub(super) const SCENE: Piece = Piece { brief: brief!("scene"), tools: CUT };
pub(super) const JOINS: Piece = Piece { brief: brief!("joins"), tools: CUT };
pub(super) const FIX: Piece = Piece { brief: brief!("fix"), tools: CUT };

impl Piece {
    pub fn system(&self, sees: bool) -> String {
        let looks = if sees { "" } else { "\nYou cannot see pictures. When you ask for one you get words about it: brightness, colours, faces. Say what you could not judge.\n" };
        format!("{RULES}{looks}\n{}", self.brief)
    }
}

fn material(from: &str, text: &str) -> String {
    format!("<material from=\"{from}\">\n{}\n</material>\n", closed(text.trim()))
}

fn json(v: &impl serde::Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn papers(p: &Project) -> Papers {
    p.papers.as_deref().cloned().unwrap_or_default()
}

/// The treatment without the person's long request, for the stages that work under it.
fn treatment(papers: &Papers) -> String {
    let t = Treatment { request: String::new(), ..papers.treatment.clone() };
    material("the treatment", &json(&t))
}

fn state(s: SceneState) -> &'static str {
    match s {
        SceneState::Planned => "planned",
        SceneState::Laid => "laid",
        SceneState::Cut => "cut",
        SceneState::Reviewed => "reviewed",
        SceneState::Done => "done",
    }
}

/// One line for each scene. Of a long film only the chapter around `near` is in full.
fn outline(papers: &Papers, near: Option<Id>) -> String {
    let chapter = near.and_then(|id| papers.scene(id)).map(|c| c.chapter.clone());
    let long = papers.scenes.len() > 60;
    let mut out = String::new();
    let mut hidden = 0;
    for (i, c) in papers.scenes.iter().enumerate() {
        if long && Some(&c.chapter) != chapter.as_ref() {
            hidden += 1;
            continue;
        }
        let _ = writeln!(out, "{}. card {}, {:.1} s, {}: {}", i + 1, c.id, c.seconds, state(c.state), clip_text(&c.name, 80));
    }
    if hidden > 0 {
        let _ = writeln!(out, "({hidden} scenes of other chapters are not listed.)");
    }
    material("the scene cards", &out)
}

fn shot_list(papers: &Papers, p: &Project, only: Option<&[Id]>, most: usize) -> String {
    let mut cards: Vec<&Footage> = papers.footage.iter().map(|c| &**c).filter(|c| only.is_none_or(|o| o.contains(&c.media))).collect();
    cards.sort_by_key(|c| match c.worth {
        Worth::Good => 0,
        Worth::Usable => 1,
        Worth::Poor => 2,
        Worth::NotLooked => 3,
    });
    let mut out = String::new();
    for c in cards.iter().take(most) {
        let name = p.media(c.media).map_or("", |m| &m.name);
        let _ = writeln!(out, "file {} '{}': {}", c.media, clip_text(name, 80), json(&serde_json::json!({ "worth": c.worth, "about": clip_text(&c.about, 300), "parts": c.parts.iter().take(12).collect::<Vec<_>>() })));
    }
    if cards.len() > most {
        let _ = writeln!(out, "({} more cards: read them with paper_get.)", cards.len() - most);
    }
    if out.is_empty() { "There is no footage. The film is made from titles, drawn cards, voices and music.\n".into() } else { material("the shot list", &out) }
}

pub(super) fn understand(p: &Project, lot: &[Id]) -> String {
    let mut files = String::new();
    for m in lot.iter().filter_map(|id| p.media(*id)) {
        let _ = writeln!(files, "file {}, {:.1} s, {}: '{}'", m.id, m.info.duration, if m.transcript.is_some() { "with words" } else { "no words known" }, clip_text(&m.name, 120));
    }
    format!("Write a footage card for each of these {} files.\n{}", lot.len(), material("the list of files", &files))
}

/// `wish` holds sentences of the app, with the person's words when they sent the treatment back.
pub(super) fn treat(p: &Project, request: &str, wish: &str) -> String {
    let papers = papers(p);
    let mut out = format!("The person asked for this film: \"{}\"\n\n", request.trim());
    if papers.treatment.mark.rev > 0 {
        let _ = write!(out, "There is a treatment already. Change it, do not begin anew.\n{}", treatment(&papers));
    }
    if !wish.is_empty() {
        let _ = writeln!(out, "{wish}");
    }
    out.push_str(&shot_list(&papers, p, None, 200));
    out
}

pub(super) fn script(p: &Project) -> String {
    let papers = papers(p);
    let mut out = format!("Write the scene cards for a film of {:.0} seconds.\n{}{}", papers.treatment.seconds, treatment(&papers), shot_list(&papers, p, None, 200));
    if !papers.scenes.is_empty() {
        let _ = write!(out, "Some cards are written already. Keep what is right.\n{}", outline(&papers, None));
    }
    out
}

fn cast(papers: &Papers, c: &SceneCard) -> String {
    let named: Vec<&Cast> = papers.cast.iter().map(|x| &**x).filter(|x| c.cast.contains(&x.id) || c.shots.iter().any(|s| s.cast.contains(&x.id))).collect();
    if named.is_empty() { String::new() } else { material("the cast of this scene", &json(&named)) }
}

/// What a talk about one scene gets, and nothing else: its card, the neighbours, the cast, the files it names, and one line
/// for each other scene. So its size does not grow with the film.
pub(super) fn scene(p: &Project, id: Id) -> String {
    let papers = papers(p);
    let Some(at) = papers.scenes.iter().position(|c| c.id == id) else { return String::new() };
    let c = &papers.scenes[at];
    let frames = p.sequence(papers.sequence).and_then(|s| Some((s.scene(c.scene?)?.clone(), s.settings.rate)));
    let place = frames.map_or(String::new(), |(x, rate)| format!(" It lies from {:.2} to {:.2} seconds of the film, sequence {}, scene {}.", rate.seconds(x.start), rate.seconds(x.end()), papers.sequence, x.id));
    let mut out = format!("Cut scene {} of {}, card {id}, {:.1} seconds long.{place}\n{}", at + 1, papers.scenes.len(), c.seconds, treatment(&papers));
    out.push_str(&material("the card of this scene", &json(&**c)));
    for (word, k) in [("before", at.checked_sub(1)), ("after", Some(at + 1))] {
        if let Some(n) = k.and_then(|k| papers.scenes.get(k)) {
            let edge = if word == "before" { n.shots.last() } else { n.shots.first() };
            out.push_str(&material(&format!("the scene {word} it"), &json(&serde_json::json!({ "name": n.name, "purpose": n.purpose, "shot": edge.map(|s| &s.text) }))));
        }
    }
    out.push_str(&cast(&papers, c));
    let files: Vec<Id> = c.shots.iter().filter_map(|s| s.from.map(|f| f.media)).chain(c.words.iter().flat_map(|w| w.takes.iter().map(|t| t.media))).collect();
    if !files.is_empty() {
        out.push_str(&shot_list(&papers, p, Some(&files), 60));
    }
    out.push_str(&outline(&papers, Some(id)));
    out
}

pub(super) fn joins(p: &Project) -> String {
    let papers = papers(p);
    format!("Work on what crosses the scenes of this film, sequence {}.\n{}{}", papers.sequence, treatment(&papers), outline(&papers, None))
}

pub(super) fn fix(p: &Project, id: Id, faults: &[&Finding]) -> String {
    let mut list = String::new();
    for f in faults {
        let _ = writeln!(list, "finding {}, {:.2} to {:.2} s, {}: {}", f.id, f.from, f.to, f.kind, f.text);
    }
    format!("{}\nThis scene is cut. Repair only these {} faults:\n{}", scene(p, id).replacen("Cut scene", "Repair scene", 1), faults.len(), material("the checks of the app", &list))
}

/// Faults that belong to no scene.
pub(super) fn fix_film(p: &Project, faults: &[&Finding]) -> String {
    let mut list = String::new();
    for f in faults {
        let _ = writeln!(list, "finding {}, {:.2} to {:.2} s, {}: {}", f.id, f.from, f.to, f.kind, f.text);
    }
    format!("Repair only these {} faults. They belong to no single scene, so here you can change the whole film.\n{}{}", faults.len(), material("the checks of the app", &list), outline(&papers(p), None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_piece_names_tools_that_exist() {
        for piece in [UNDERSTAND, TREATMENT, SCRIPT, SCENE, JOINS, FIX] {
            let there = crate::assistant::groups::only(piece.tools);
            let gone: Vec<_> = piece.tools.iter().filter(|n| !there.iter().any(|t| t.name == **n)).collect();
            assert!(gone.is_empty(), "{gone:?}");
        }
    }
}
