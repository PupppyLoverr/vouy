//! Films without footage: what a script becomes, how long it stands, and where its words are.

mod common;

use common::{Fake, settings, verify};
use std::sync::Arc;
use vv_ai::planners::cards::{CardBrief, card_film, write_cards};
use vv_ai::{Plan, Result, Toolbox};
use vv_core::papers::*;
use vv_core::*;
use vv_render::generators::{GeneratorContext, bounds};
use vv_render::{Options, Params, Renderer, Sources};

const SCRIPT: &str = "# Why sleep matters
Every night your brain goes to work while you rest.
It sorts the day, and it washes itself.

# What happens
Sleep comes in rounds of 90 minutes.
One round has four parts:
- Falling asleep
- Light sleep
- Deep sleep
- Dreams
Deep sleep repairs the body. Dreams repair the mind.
More than 60% of adults sleep too little.

# What helps
1. Go to bed at the same hour
2. Keep the room cool and dark
3. Leave the phone in the kitchen
\"Sleep is the best meditation\" - Dalai Lama
Phone in bed vs book in bed

# Tonight
Your brain is ready when you are.
Sleep well";

fn project(w: u32, h: u32) -> Project {
    Project::with_settings("Cards", settings(w, h, Rate::new(30, 1)))
}

fn film(p: &Project, title: &str, script: &str, change: impl FnOnce(&mut CardBrief), tools: &dyn Toolbox) -> Result<Plan> {
    let (scenes, _) = write_cards(p, title, script)?;
    let mut b = CardBrief { title: title.into(), scenes, seed: 3, ..Default::default() };
    change(&mut b);
    card_film(p, &b, tools)
}

/// The cards on the timeline: clip, design and its inner sequence.
fn cards(p: &Project, s: &Sequence) -> Vec<(Arc<Clip>, String, Arc<Sequence>)> {
    let t = s.tracks_of(TrackKind::Video).find(|t| t.name == "Cards").expect("a track for cards");
    t.clips.iter().map(|c| (c.clone(), c.note.clone(), Arc::new(p.title_of(c).expect("a title").clone()))).collect()
}

/// Every word on a card, in order.
fn text_of(s: &Sequence) -> String {
    s.clips().filter_map(|(_, c)| c.text()).collect::<Vec<_>>().join(" ")
}

#[test]
fn a_script_becomes_a_finished_film() {
    let p = project(1920, 1080);
    let plan = film(&p, "How sleep works", SCRIPT, |_| {}, &Fake::default()).unwrap();
    let done = verify(&p, &plan);
    let s = done.active();
    let list = cards(&done, s);
    assert_eq!(list.len(), 15, "{:?}", list.iter().map(|c| &c.1).collect::<Vec<_>>());
    // The last line of the script is always there.
    assert!(text_of(&list.last().unwrap().2).contains("Sleep well"), "{}", text_of(&list.last().unwrap().2));
    // No hole and no overlap between the cards.
    assert!(list.windows(2).all(|c| c[0].0.end() == c[1].0.start) && list[0].0.start == 0);
    // Every scene can be found by its name, and its card knows it.
    let names: Vec<&str> = s.scenes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Opening", "Why sleep matters", "What happens", "What helps", "Tonight"]);
    let papers = done.papers.as_ref().unwrap();
    assert_eq!(papers.sequence, s.id);
    assert_eq!(papers.scenes.len(), 5);
    for (card, scene) in papers.scenes.iter().zip(&s.scenes) {
        assert_eq!((card.scene, card.state), (Some(scene.id), SceneState::Laid));
        assert!(card.shots.iter().all(|x| x.clip.is_some_and(|c| s.find_clip(c).is_some()) && x.seconds > 0.0));
    }
    // A voice, music under it and sounds.
    let clips = |n: &str| s.tracks_of(TrackKind::Audio).filter(|t| t.name.starts_with(n)).map(|t| t.clips.len()).sum::<usize>();
    assert_eq!((clips("Voice"), clips("Music")), (14, 1));
    assert!(s.audible_tracks().count() > 2, "sounds have a track");
}

#[test]
fn no_two_cards_in_a_row_are_alike() {
    for seed in 0..12 {
        let p = project(1920, 1080);
        // Plain sentences only, which is the hardest case.
        let script = "The tide went out. The boats lay down. Nobody spoke. A dog ran over the sand. The bell rang twice. Then the water came back. It covered the stones. It lifted the boats. The day began again.";
        let done = verify(&p, &film(&p, "Low tide", script, |b| b.seed = seed, &Fake::default()).unwrap());
        let list = cards(&done, done.active());
        assert_eq!(list.len(), 10);
        for c in list.windows(2) {
            assert_ne!(c[0].1, c[1].1, "seed {seed}");
        }
        // A shape at least every fourth card.
        let plain = |d: &str| ["statement lines", "statement words", "statement marker", "statement poster"].contains(&d);
        assert!(list.windows(4).all(|w| w.iter().any(|c| !plain(&c.1))), "seed {seed} {:?}", list.iter().map(|c| &c.1).collect::<Vec<_>>());
    }
}

struct Pictures;

impl Sources for Pictures {
    fn picture(&self, m: &MediaItem, _: f64, max: (usize, usize), _: ColorMode) -> Option<Arc<vv_frame::Frame>> {
        // A made-up photograph: sky, sun, sea.
        let k = (max.0 as f64 / m.info.width as f64).min(max.1 as f64 / m.info.height as f64).min(1.0);
        let (w, h) = (((m.info.width as f64 * k) as usize).max(1), ((m.info.height as f64 * k) as usize).max(1));
        let mut data = vec![];
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
                let sun = ((u - 0.66).powi(2) * 2.2 + (v - 0.38).powi(2)).sqrt() < 0.09;
                let c = if sun { [1.0, 0.75, 0.45] } else if v < 0.55 { [0.45 + 0.35 * v, 0.35 + 0.2 * v, 0.55 - 0.2 * v] } else { [0.05, 0.13 + 0.1 * (v * 60.0 + u * 9.0).sin().abs() * (1.0 - v), 0.22] };
                data.extend([c[0], c[1], c[2], 1.0f32].map(|v| (v * 255.0) as u8));
            }
        }
        Some(Arc::new(vv_frame::Frame::from_rgba8(w, h, &data)))
    }
    fn lut(&self, _: &str) -> Option<Arc<vv_render::Lut>> {
        None
    }
}

/// Text of a card that reaches out of the safe area at the largest the card gets.
fn outside(p: &Project, c: &Clip, s: &Sequence) -> Vec<String> {
    let (w, h, fps) = (s.settings.width as f64, s.settings.height as f64, s.settings.rate.fps());
    let tall = h > w;
    let [sx, top, bottom] = if tall { [0.08, 0.11, 0.16] } else { [0.05, 0.05, 0.05] };
    let grown = c.transform.get("scale").map_or(1.0, |k| k.keys.iter().map(|k| k.v.point()[0] / 100.0).fold(1.0, f64::max));
    let mut bad = vec![];
    for (_, l) in s.clips() {
        let Content::Generator { kind } = &l.content else { continue };
        if !matches!(kind.as_str(), "title" | "counter" | "chart") {
            continue;
        }
        let def = registry::generator(kind).unwrap();
        let end = l.duration as f64 - 1.0;
        let cx = GeneratorContext { params: Params::new(def, &l.params, end, fps), scale: 1.0, seconds: end / fps, frame: end, fps, duration: l.duration as f64, seed: 1, draft: false, sources: &Pictures, project: p, sequence: s.id, sequence_seconds: 0.0, words: &[] };
        let b = bounds(kind, &cx, w, h).unwrap();
        let at = l.transform["position"].at(end, fps).point();
        // The box of a text has a quarter of its size as air above and below.
        let air = if kind == "chart" { 0.0 } else { l.params["size"].value.num() * 0.25 };
        let r = [(at[0] + b[0]) * grown, (at[1] + b[1] + air) * grown, (at[0] + b[0] + b[2]) * grown, (at[1] + b[1] + b[3] - air) * grown];
        let e = 1.5;
        if r[0] < (-0.5 + sx) * w - e || r[2] > (0.5 - sx) * w + e || r[1] < (-0.5 + top) * h - e || r[3] > (0.5 - bottom) * h + e {
            bad.push(format!("'{}' {r:.0?}", l.text().unwrap_or(kind.clone())));
        }
    }
    bad
}

const KINDS: &str = "# One
Internationalisation is an extraordinarily uncomfortable responsibility for telecommunications companies.
Go.
Picture: the harbour at night
The harbour never sleeps.
Picture: a sunset over the sea
Evening comes in from the west.
Map: Lisbon, Porto, Santiago de Compostela, Bilbao
From Lisbon to Bilbao in four days.
What to pack:
- A warm coat for the mountains
- Two pairs of comfortable walking shoes
- Water
- A map
- Something to read on the train
Coffee by country:
- Brazil: 3,400
- Vietnam: 1,900
- Colombia: 750
- Indonesia: 700
More than 12,400,000 people visit the coast every summer.
Only 7.5% of them come back in winter.
1. Buy the ticket before the end of the month
2. Pack
\"The sea is the same as it has been since before men ever went on it in boats\" - Ernest Hemingway
Slow and cheap by bus vs fast and expensive by plane
Book your seat at vo.uy/coast";

#[test]
fn every_word_stays_in_the_safe_area() {
    for (w, h) in [(1920, 1080), (1080, 1920), (1080, 1080), (3840, 2160)] {
        for seed in 0..7 {
            let mut p = project(w, h);
            let mut m = common::photo("sunset sea.jpg", &["sunset", "sea"], 4000, 3000);
            m.id = 900;
            p.media.push(Arc::new(m));
            p.next_id = 1000;
            let done = verify(&p, &film(&p, "Notes on an unusually long coastal journey", KINDS, |b| b.seed = seed, &Fake::default()).unwrap());
            for (c, design, inner) in cards(&done, done.active()) {
                assert_eq!(outside(&done, &c, &inner), Vec::<String>::new(), "{w}x{h} seed {seed}, {design}");
            }
        }
    }
}

#[test]
fn both_shapes_come_from_one_request() {
    let p = project(1920, 1080);
    let plan = film(&p, "How sleep works", SCRIPT, |b| b.shapes = vec![[1920, 1080], [1080, 1920]], &Fake::default()).unwrap();
    let done = verify(&p, &plan);
    let films: Vec<_> = done.sequences.iter().filter(|s| !s.title && s.name.starts_with("How sleep works")).collect();
    assert_eq!(films.iter().map(|s| (s.name.as_str(), s.settings.width, s.settings.height)).collect::<Vec<_>>(), [("How sleep works, 16:9", 1920, 1080), ("How sleep works, 9:16", 1080, 1920)]);
    let (a, z) = (cards(&done, films[0]), cards(&done, films[1]));
    assert!(a.iter().zip(&z).all(|(a, z)| a.0.start == z.0.start && a.0.duration == z.0.duration && a.1 == z.1));
    // One voice and one piece of music serve both.
    assert_eq!(done.media.iter().filter(|m| m.name.starts_with("Music")).count(), 1);
    assert_eq!(done.active_sequence, films[0].id);
}

#[test]
fn the_same_seed_gives_the_same_film() {
    let p = project(1080, 1920);
    let make = |seed| film(&p, "How sleep works", SCRIPT, |b| b.seed = seed, &Fake::default()).unwrap();
    assert_eq!(make(5), make(5));
    assert_ne!(make(5), make(6));
}

#[test]
fn a_card_stands_as_long_as_it_takes_to_read() {
    let p = project(1920, 1080);
    for voice in [true, false] {
        let done = verify(&p, &film(&p, "", SCRIPT, |_| {}, &Fake { voice, ..Fake::default() }).unwrap());
        let papers = done.papers.as_ref().unwrap();
        for shot in papers.scenes.iter().flat_map(|s| &s.shots) {
            let n = shot.text.split_whitespace().count() as f64;
            assert!(shot.seconds >= n / 2.5 + 0.4, "{} stands {} s, voice {voice}", shot.text, shot.seconds);
        }
    }
}

#[test]
fn words_come_when_they_are_said() {
    let p = project(1920, 1080);
    let mut seen = 0;
    for seed in 0..12 {
        let done = verify(&p, &film(&p, "", "The old harbour wakes long before the rest of the town. Then the boats go out.", |b| b.seed = seed, &Fake::default()).unwrap());
        let s = done.active();
        let voice = s.tracks_of(TrackKind::Audio).find(|t| t.name == "Voice").unwrap();
        for (c, design, inner) in cards(&done, s).iter().filter(|c| c.1 == "statement words") {
            let v = voice.clips.iter().find(|v| v.start >= c.start && v.start < c.end()).unwrap();
            let Content::Media { media } = v.content else { panic!() };
            let words = &done.media(media).unwrap().transcript.as_ref().unwrap().words;
            // Every word is one layer, in the order they are said.
            for ((_, l), w) in inner.clips().filter(|(_, l)| l.text().is_some()).zip(words) {
                assert_eq!(Some(&w.text), l.text().as_ref(), "{design}");
                let said = (v.start - c.start) as f64 / 30.0 + w.start;
                let there = l.start as f64 / 30.0;
                // At the end of a card the last words may be a little early, so that they can be read.
                assert!(there <= said + 0.05 && there >= said - 0.9, "{} is said at {said:.2} and comes at {there:.2}", w.text);
                seen += usize::from((said - there - 0.12).abs() < 0.05);
            }
        }
    }
    assert!(seen > 10, "only {seen} words came with the voice");
}

#[test]
fn a_script_that_is_too_long_is_refused_whole() {
    let p = project(1920, 1080);
    let long = "The river is long and it takes its time to reach the sea. ".repeat(30);
    let e = film(&p, "", &long, |b| b.seconds = Some(60.0), &Fake::default()).unwrap_err().to_string();
    assert!(e.starts_with("The script takes 2:") && e.contains(" to say. The film is 1:00. Make the film longer, or shorten the text."), "{e}");
    // The same words without a length make a film as long as they need.
    let done = verify(&p, &film(&p, "", &long, |_| {}, &Fake::default()).unwrap());
    let said: String = cards(&done, done.active()).iter().map(|c| text_of(&c.2)).collect::<Vec<_>>().join(" ");
    assert_eq!(said.matches("sea.").count(), 30);
}

#[test]
fn an_asked_length_is_kept() {
    let p = project(1920, 1080);
    let free = verify(&p, &film(&p, "How sleep works", SCRIPT, |_| {}, &Fake::default()).unwrap()).active().duration() as f64 / 30.0;
    let want = (free + 4.0).round();
    let done = verify(&p, &film(&p, "How sleep works", SCRIPT, |b| b.seconds = Some(want), &Fake::default()).unwrap());
    assert!((done.active().duration() as f64 / 30.0 - want).abs() < 0.1);
    // Far more room than words: the film says what it really is.
    let plan = film(&p, "How sleep works", SCRIPT, |b| b.seconds = Some(600.0), &Fake::default()).unwrap();
    assert!(plan.warnings.iter().any(|w| w.contains("and not 10:00")), "{:?}", plan.warnings);
}

#[test]
fn without_a_voice_the_words_are_shown() {
    let p = project(1920, 1080);
    let plan = film(&p, "", "El mar está en calma y la luna sale. Los barcos no se mueven en el puerto.", |_| {}, &Fake::default()).unwrap();
    assert_eq!(plan.warnings, ["There is no voice for Spanish on this computer. The words are shown."]);
    let done = verify(&p, &plan);
    assert!(done.active().tracks_of(TrackKind::Audio).filter(|t| t.name == "Voice").all(|t| t.clips.is_empty()));
    let said: String = cards(&done, done.active()).iter().map(|c| text_of(&c.2)).collect::<Vec<_>>().join(" ");
    for w in ["mar", "calma", "luna", "barcos", "puerto."] {
        assert!(said.contains(w), "{w} is not in '{said}'");
    }
    let plan = film(&p, "", SCRIPT, |_| {}, &Fake { voice: false, ..Fake::default() }).unwrap();
    assert!(plan.warnings[0].starts_with("No voice is installed, so the script is shown on the cards."), "{:?}", plan.warnings);
}

#[test]
fn it_says_what_is_missing() {
    let p = project(1920, 1080);
    let e = write_cards(&p, "", "Coffee").unwrap_err().to_string();
    assert_eq!(e, "I need the words. Paste a script or a few points, or connect an AI that can write them.");
    let (scenes, notes) = write_cards(&p, "", &format!("The road along the coast is long and narrow, and nobody who drives it in winter forgets the wind.\n{KINDS}")).unwrap();
    assert!(notes.iter().any(|n| n.starts_with("2 pictures are not in the project.")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("longer than 14 words")), "{notes:?}");
    let done = verify(&p, &card_film(&p, &CardBrief { scenes, ..Default::default() }, &Fake::default()).unwrap());
    let list = cards(&done, done.active());
    assert!(list.iter().any(|c| text_of(&c.2).replace('\n', " ").contains("Picture: the harbour at night")));
}

#[test]
fn a_project_with_a_brand_keeps_to_it() {
    let mut p = project(1920, 1080);
    p.brand = Some(Arc::new(Brand { colours: BrandColours { main: "#c0186a".into(), second: "#00aa88".into(), dark: "#101010".into(), light: "#fafafa".into() }, heading: BrandFont { family: "Oswald".into(), ..Default::default() }, body: BrandFont { family: "Geist".into(), ..Default::default() }, ..Default::default() }));
    let done = verify(&p, &film(&p, "How sleep works", SCRIPT, |_| {}, &Fake::default()).unwrap());
    let (mut fonts, mut colours) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for (_, _, s) in cards(&done, done.active()) {
        for (_, l) in s.clips() {
            fonts.extend(l.params.get("font").map(|f| f.value.text()));
            colours.extend(["color", "stroke_color"].iter().filter_map(|k| l.params.get(*k)).map(|c| c.value.text()[..7].to_string()).filter(|c| c != "#000000"));
        }
    }
    assert!(fonts.len() <= 2 && fonts.contains("Oswald"), "{fonts:?}");
    assert!(colours.len() <= 3 && colours.contains("#c0186a"), "{colours:?}");
}

/// Writes one picture for every card and three through every change, for somebody to look at. `CARDS_OUT` is a folder.
#[test]
#[ignore]
fn pictures_to_look_at() {
    let out = std::env::var("CARDS_OUT").expect("CARDS_OUT");
    let get = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let seed: u64 = get("SEED", "3").parse().unwrap();
    let kinds = get("SCRIPT", "sleep") == "kinds";
    for (w, h) in [(1920, 1080), (1080, 1920)] {
        let mut p = project(w, h);
        let mut m = common::photo("sunset sea.jpg", &["sunset", "sea"], 4000, 3000);
        m.id = 900;
        p.media.push(Arc::new(m));
        p.next_id = 1000;
        let (title, script) = if kinds { ("Notes from the coast", KINDS) } else { ("How sleep works", SCRIPT) };
        let done = verify(&p, &film(&p, title, script, |b| b.seed = seed, &Fake::default()).unwrap());
        let s = done.active();
        let r = Renderer::new(Arc::new(Pictures));
        let scale = 480.0 / w.max(h) as f32;
        let shot = |frame: i64, name: String| {
            let f = r.render(&done, s.id, frame, Options { scale, ..Default::default() });
            let file = std::fs::File::create(format!("{out}/{name}.png")).unwrap();
            let mut e = png::Encoder::new(std::io::BufWriter::new(file), f.width() as u32, f.height() as u32);
            e.set_color(png::ColorType::Rgb);
            let data: Vec<u8> = f.to_rgba8().chunks(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
            e.write_header().unwrap().write_image_data(&data).unwrap();
        };
        let kind = if w > h { "wide" } else { "tall" };
        for (i, (c, design, _)) in cards(&done, s).iter().enumerate() {
            let d = design.replace(' ', "-");
            shot(c.start + c.duration * 3 / 4, format!("{kind}-{i:02}-a-{d}"));
            for (k, at) in [4, 9, 15].into_iter().enumerate() {
                shot(c.start + at, format!("{kind}-{i:02}-m{k}-{d}"));
            }
        }
    }
}
