//! Faults that a check of the whole program found in films from plain requests.

mod common;

use common::*;
use std::sync::Arc;
use vv_ai::assistant::{Reply, ask};
use vv_ai::planners::*;
use vv_ai::{Focus, Plan};
use vv_core::*;

const WORDS: &str = "Twice a day the sea climbs the beach.\nTwice a day it leaves again.\nThe moon pulls at the water.\nThe earth turns under it.\nThat is why the tide comes and goes.";

fn plan(p: &Project, request: &str) -> Plan {
    match ask(p, &Focus::default(), request, &Fake::default()).unwrap() {
        Reply::Plan { plan } => plan,
        _ => panic!("no plan for {request}"),
    }
}

fn empty() -> Project {
    Project::with_settings("Empty", settings(1920, 1080, Rate::new(30, 1)))
}

fn films(p: &Project) -> Vec<Arc<Sequence>> {
    p.sequences.iter().filter(|s| !s.title && s.duration() > 0).cloned().collect()
}

#[test]
fn two_shapes_in_plain_words_make_two_films() {
    for ask in ["Make an explainer called Tides in 16:9 and 9:16:", "Make an explainer called \"Tides\", in 16:9 and 9:16, with this text:", "Make an explainer called Tides with this script, in 16:9 and in 9:16:"] {
        let p = empty();
        let done = apply(&p, &plan(&p, &format!("{ask}\n{WORDS}")), |_| true).unwrap();
        let mut shapes: Vec<_> = films(&done).iter().map(|s| (s.settings.width, s.settings.height)).collect();
        shapes.sort();
        assert_eq!(shapes, [(1080, 1920), (1920, 1080)], "{ask}");
    }
}

#[test]
fn a_film_that_cannot_be_made_leaves_the_frame_alone() {
    let p = empty();
    let long = format!("{WORDS}\n").repeat(20);
    match ask(&p, &Focus::default(), &format!("Make a 20 second explainer called Tides, in 9:16:\n{long}"), &Fake::default()) {
        Ok(Reply::Plan { plan }) => {
            let done = apply(&p, &plan, |_| true).unwrap();
            assert_eq!((done.active().settings.width, done.sequences.len()), (1920, 1), "{}", plan.summary);
        }
        Ok(_) => {}
        Err(e) => assert!(!e.to_string().is_empty()),
    }
}

#[test]
fn a_month_without_a_figure_leaves_a_gap_in_the_line() {
    let p = empty();
    let request = "Make a data story called Rain\n\nMonth;Rain\n2024-06;11\n2024-07;20.5\n2024-08;31\n2024-09;44\n2024-11;68.9\n2024-12;52";
    let done = apply(&p, &plan(&p, request), |_| true).unwrap();
    let text = serde_json::to_string(&done.sequences).unwrap();
    let from = text.find("table\\nbefore").unwrap_or_else(|| panic!("no measured line"));
    let line = &text[from..text.len().min(from + 900)];
    let at: Vec<f64> = line.split("\\nat: ").nth(1).expect("places in time").split("\\n").next().unwrap().split(' ').map(|v| v.parse().unwrap()).collect();
    let steps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(steps.len(), 5, "{line}");
    assert!(steps[3] > steps[2] * 1.8, "September to November is two months: {steps:?}");
    assert!(line.contains("highlight: 4"), "{line}");
}

/// A slowed shot mixes in the next picture, which after the last one of a shot belongs to another shot.
#[test]
fn a_slowed_shot_does_not_show_the_next_one() {
    let mut seen = 0;
    for k in 0..12 {
        let mut b = Build::new(shapes()[0].clone());
        for i in 0..3 {
            b.media(footage(&format!("day {i}.mp4"), 6, i + k));
        }
        let p = b.project();
        for style in ["trailer", "montage", "documentary"] {
            let brief = Brief { style: style.into(), seconds: 60.0, seed: k as u64, ..Default::default() };
            let done = apply(&p, &rough_cut(&p, &brief, &Fake::default()).unwrap(), |_| true).unwrap();
            let s = done.active();
            for c in s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips) {
                let Content::Media { media } = c.content else { continue };
                let m = done.media(media).unwrap();
                if m.kind != MediaKind::Video || c.speed.rate >= 1.0 || c.speed.ramp.is_some() {
                    continue;
                }
                let Some(shot) = m.analysis.as_ref().and_then(|a| a.shots.iter().find(|x| x.start <= c.src_in + 0.001 && x.end > c.src_in + 0.001)) else { continue };
                seen += 1;
                let last = c.src_in + s.settings.rate.seconds(c.duration - 1) * c.speed.rate;
                assert!(last + 1.0 / m.info.rate.fps() <= shot.end + 0.001, "{style} {k}: {last} in a shot that ends at {}", shot.end);
            }
        }
    }
    assert!(seen > 0, "nothing was slowed");
}

#[test]
fn cards_for_headings_give_way_to_the_length() {
    let p = empty();
    let words = "# The puzzle\nTwice a day the sea climbs the beach, and twice a day it leaves again.\n# The pull\nThe moon pulls on the earth, and on everything that lies on it.\n# The height\nThe shape of the coast does the rest.\n# The clock\nThe tide comes later every day.";
    let long = |request: &str| ask(&p, &Focus::default(), request, &Fake::default()).ok().and_then(|r| if let Reply::Plan { plan } = r { apply(&p, &plan, |_| true).ok().map(|d| (d, plan)) } else { None });
    let mut without = 0;
    for seconds in 14..40 {
        let Some((done, plan)) = long(&format!("Make a {seconds} second explainer called Tides:\n{words}")) else { continue };
        let s = done.active();
        if s.duration() == 0 {
            continue;
        }
        assert!((s.settings.rate.seconds(s.duration()) - seconds as f64).abs() < 0.6, "{seconds}");
        without += plan.warnings.iter().any(|w| w.starts_with("The headings have no card")) as usize;
    }
    assert!(without > 0, "headings never gave way");
}
