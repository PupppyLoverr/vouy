//! Recipes in the planners: the eight styles cut the films they always cut, two recipes cut two films, and every kind of film finds its way.

mod common;

use common::*;
use vv_ai::assistant::{Reply, ask, ask_with, make};
use vv_ai::{Focus, Plan};
use vv_ai::planners::*;
use vv_core::*;

const STYLES: [&str; 8] = ["documentary", "trailer", "vlog", "music_video", "social", "montage", "interview", "product"];

fn rich(s: SequenceSettings) -> Project {
    let mut b = Build::new(s);
    for i in 0..8 {
        b.media(footage(&format!("day {i}.mp4"), 14, i));
    }
    b.media(interview("interview.mp4", SPEECH, "Anna Berg"));
    b.media(interview("captain.mp4", "The boat is older than me. My father built it with his own hands in 1961. Nobody knows the sea like he did. When the storm came we thought it was over.", "Jon"));
    b.media(photo("old boat.jpg", &["boat", "sea"], 3000, 4500));
    b.media(photo("harbour.jpg", &["harbour", "wide"], 6000, 2500));
    b.media(song("my song.mp3", 110.0, 150.0));
    b.project()
}

/// One number for all steps of a plan. It differs when any word, frame or setting of a step differs.
fn print(plan: &Plan) -> String {
    let text = serde_json::to_string(&(&plan.steps, &plan.warnings)).unwrap();
    format!("{:016x}", text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)))
}

/// The prints in the file were taken before the styles became files. `WRITE=1` takes them again, for a change that is meant.
#[test]
fn the_eight_styles_cut_the_same_films_as_before() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/cuts.txt");
    let mut lines = vec![];
    for (i, s) in shapes().into_iter().enumerate() {
        let p = rich(s);
        for (k, style) in STYLES.iter().enumerate() {
            for (seconds, script) in [([15.0, 30.0, 47.3, 62.0][(i + k) % 4], ""), (90.0, "# Arrival\nWe came to the coast in the early morning. The sea was calm.\n\nThen the wind turned.")] {
                let brief = Brief { style: style.to_string(), seconds, title: "Low Tide".into(), captions: k % 2 == 0, script: script.into(), music: (k % 3 == 0).then(|| p.media.last().unwrap().id), seed: (i * 10 + k) as u64, ..Default::default() };
                lines.push(format!("{style} {i} {seconds} {}", print(&rough_cut(&p, &brief, &Fake::default()).unwrap())));
            }
        }
    }
    if std::env::var("WRITE").is_ok() {
        std::fs::write(file, lines.join("\n") + "\n").unwrap();
    }
    let before = std::fs::read_to_string(file).unwrap();
    let changed: Vec<_> = before.lines().zip(&lines).filter(|(a, b)| a != b).map(|(a, _)| a).collect();
    assert_eq!(before.lines().count(), lines.len());
    assert!(changed.is_empty(), "{} of {} films changed: {changed:#?}", changed.len(), lines.len());
}

fn made(p: &Project, plan: &Plan) -> std::sync::Arc<Sequence> {
    let done = apply(p, plan, |_| true).unwrap();
    done.sequences.iter().rfind(|s| s.id == done.active_sequence).cloned().unwrap()
}

/// Mean seconds of a shot of the footage.
fn pace(p: &Project, s: &Sequence) -> f64 {
    let shots: Vec<f64> = s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter(|c| matches!(c.content, Content::Media { media } if p.media(media).is_some_and(|m| m.kind != MediaKind::Audio))).map(|c| s.settings.rate.seconds(c.duration)).collect();
    shots.iter().sum::<f64>() / shots.len() as f64
}

fn marks(s: &Sequence) -> Vec<String> {
    s.markers.iter().map(|m| m.name.clone()).collect()
}

#[test]
fn two_recipes_with_one_brief_give_two_clearly_different_films() {
    let p = rich(shapes()[0].clone());
    let brief = |id: &str| Brief { style: id.into(), seconds: 60.0, title: "Low Tide".into(), seed: 3, ..Default::default() };
    let film = |id: &str| {
        let plan = rough_cut(&p, &brief(id), &Fake::default()).unwrap();
        (made(&p, &plan), plan)
    };
    for (slow, fast) in [("wedding", "sports"), ("travel", "gaming"), ("documentary", "music_video")] {
        let ((a, pa), (b, pb)) = (film(slow), film(fast));
        assert!(pace(&p, &a) > pace(&p, &b) * 1.4, "{slow} {:.2}, {fast} {:.2}", pace(&p, &a), pace(&p, &b));
        assert_ne!(pa.title, pb.title);
        let kinds = |s: &Sequence| s.tracks.iter().flat_map(|t| &t.transitions).map(|t| t.kind.clone()).collect::<std::collections::BTreeSet<_>>();
        assert_ne!(kinds(&a), kinds(&b), "{slow} and {fast}");
    }
}

const OWN: &str = "recipe: harbour-postcard
name: Harbour postcard
called: a harbour postcard
about: Long looks at the water.
words: harbour postcard
needs: footage
length: 40 (20 to 90)
mood: calm  look: cold
shots: 9 calm, 7 busy
between parts: cross_dissolve 1
part: Fog lifts  as opening  share 30  energy 0.2
part: Boats  as story  share 30  energy 0.3
part: High water  as climax  share 20  energy 0.4
part: Lamp on  as ending  share 20  energy 0.2
";

#[test]
fn a_recipe_of_the_person_is_found_and_followed() {
    let dir = std::env::temp_dir().join(format!("vv-own-recipe-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("harbour-postcard.recipe"), OWN).unwrap();
    std::fs::write(dir.join("torn.recipe"), "recipe: torn\nname").unwrap();
    let book = vv_library::recipes::Book::with(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(book.broken.len(), 1, "{:?}", book.broken);
    let p = rich(shapes()[0].clone());
    for request in ["make a harbour postcard", "make a film with the recipe harbour-postcard"] {
        let Reply::Plan { plan } = ask_with(&p, &Focus::default(), request, &Fake::default(), false, &book).unwrap() else { panic!("{request}") };
        let s = made(&p, &plan);
        assert!(plan.title.contains("harbour postcard"), "{}", plan.title);
        assert_eq!(marks(&s).iter().filter(|m| ["Fog lifts", "Boats", "High water", "Lamp on"].contains(&m.as_str())).count(), 4, "{:?}", marks(&s));
        assert!(pace(&p, &s) > 4.5, "{}", pace(&p, &s));
    }
    // Without the file the same words are not known.
    assert!(!matches!(ask(&p, &Focus::default(), "make a harbour postcard", &Fake::default()), Ok(Reply::Plan { plan }) if plan.title.contains("postcard")));
}

const SCRIPT: &str = "Rain begins with the sun. It warms the sea, and water rises as vapour.\n\nHigh up the air is cold. The vapour turns into tiny drops.\n\nThe drops join. When they are heavy enough, they fall.";

/// Twenty kinds of film: a request, what stands below it, and what the plan is called. An empty name has no recipe on purpose.
fn twenty() -> Vec<(&'static str, String, &'static str)> {
    let s = |t: &str| t.to_string();
    vec![
        ("make an explainer about how rain forms", s(SCRIPT), "explainer"),
        ("make a kinetic type video", s("Say it once.\nSay it well.\nThen stop."), "moving type"),
        ("make a data story about coffee", s("Country, Cups\nFinland, 1200\nNorway, 990\nKenya, 120"), "data story"),
        ("make a slideshow of the photos with music", s(""), "slideshow"),
        ("make a tutorial on how to bake bread", s("1. Mix flour, water and salt.\n2. Let it rest for an hour.\n3. Bake it for forty minutes."), "tutorial"),
        ("make a lesson about light", s(SCRIPT), "lesson"),
        ("edit my podcast episode", s(""), "podcast"),
        ("make an audiogram", s(""), "audiogram"),
        ("make a wedding film", s(""), "wedding"),
        ("make a sports highlights video", s(""), "sports"),
        ("make a property tour", s(""), "property"),
        ("make a news report", s("Headline: Ferry stops, Detail: Until Thursday, Place: Bergen, Reporter: Aiko Mori"), "news"),
        ("make a gaming video", s(""), "gaming"),
        ("make a company film", s(""), "company"),
        ("make a faceless video", s(SCRIPT), "narrated"),
        ("make an event recap", s("Title: Low Tide Forum\nNumbers: 1200 guests, 14 talks\nQuote: We leave with friends."), "event"),
        ("make a social ad", s(""), "advert"),
        ("make a 15 second advert called \"Fresh every day\"", s(""), "advert"),
        ("make a launch video called Sorted with this text:", s("Every bolt looks the same.\nReady in spring."), "product"),
        ("make a presentation video", s("# Three plans\n- Grow\n- Hire\n- Rest"), "slides"),
        ("make a travel film", s(""), "travel"),
        ("make an animated story about a fox", s(""), ""),
    ]
}

#[test]
fn a_request_for_each_of_twenty_kinds_finds_a_recipe_or_a_clear_offer() {
    let mut b = Build::new(shapes()[0].clone());
    for i in 0..6 {
        b.media(footage(&format!("day {i}.mp4"), 14, i));
        b.media(photo(&format!("photo {i}.jpg"), &["sea", "wide"], 4000, 3000));
    }
    b.media(interview("captain.mp4", SPEECH, "Jon"));
    let p = b.project();
    let empty = Build::new(shapes()[0].clone()).project();
    let mut bad = vec![];
    for (request, below, name) in twenty() {
        let whole = if below.is_empty() { request.to_string() } else { format!("{request}\n\n{below}") };
        match ask(&p, &Focus::default(), &whole, &Fake::default()) {
            Ok(Reply::Plan { plan }) if !name.is_empty() => {
                verify(&p, &plan);
                if !plan.title.to_lowercase().contains(name) {
                    bad.push(format!("{request}: the plan is '{}'", plan.title));
                }
            }
            Ok(Reply::Question { text, options }) if name.is_empty() && !options.is_empty() => assert!(text.contains("animated story"), "{text}"),
            Ok(other) => bad.push(format!("{request}: {}", said(&other))),
            Err(e) => bad.push(format!("{request}: {e}")),
        }
        // Without anything to work with it says what is missing, and never cuts something else.
        match ask(&empty, &Focus::default(), request, &Fake::default()) {
            Ok(Reply::Question { text, .. } | Reply::Answer { text }) if text.len() > 25 && !text.starts_with("I am not sure") => {}
            Ok(other) => bad.push(format!("{request}, empty: {}", said(&other))),
            Err(e) => bad.push(format!("{request}, empty: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn said(r: &Reply) -> String {
    match r {
        Reply::Plan { plan } => format!("plan '{}'", plan.title),
        Reply::Question { text, .. } | Reply::Answer { text } => text.clone(),
    }
}

#[test]
fn a_template_holds_the_words_that_were_given_and_none_of_its_examples() {
    let p = rich(shapes()[0].clone());
    let words = "Headline: Library opens at night, Detail: The doors stay open until two, Place: Old Mill Road, Reporter: Ines Falk";
    let texts = |plan: &Plan| {
        let done = apply(&p, plan, |_| true).unwrap();
        let film = serde_json::to_string(&done.sequences).unwrap();
        (film, plan.warnings.clone())
    };
    let news = vv_library::recipes::Book::built_in().get("news").unwrap().clone();
    let plan = make(&p, &news, &Brief { seconds: 0.0, ..Default::default() }, words, &Fake::default()).unwrap();
    let (film, warnings) = texts(&plan);
    for w in ["Library opens at night", "Old Mill Road", "Ines Falk"] {
        assert!(film.contains(w), "{w}");
    }
    for (_, _, usual) in vv_library::fields("template/news-report").iter().filter(|f| f.2.len() > 6 && !f.0.starts_with("color")) {
        assert!(!film.contains(usual.as_str()), "the example '{usual}' is in the film");
    }
    assert!(warnings.iter().any(|w| w.starts_with("Left empty, because nobody said")), "{warnings:?}");
    assert!(!film.contains("\"Sound: "), "a marker for a sound is left");
}

#[test]
fn a_film_of_words_without_words_offers_what_works() {
    let p = rich(shapes()[0].clone());
    for (request, what) in [("make an explainer about how rain forms", "words"), ("make a data story about sales", "table"), ("make a tutorial on how to bake bread", "steps")] {
        let Reply::Question { text, options } = ask(&p, &Focus::default(), request, &Fake::default()).unwrap() else { panic!("{request}") };
        assert!(text.to_lowercase().contains(what) || text.contains("rows"), "{request}: {text}");
        assert!(!options.is_empty(), "{request}");
        for o in options {
            assert!(matches!(ask(&p, &Focus::default(), &o, &Fake::default()), Ok(Reply::Plan { .. })), "{o}");
        }
    }
}

/// The texts on the new film, with the names of the pictures it shows in order.
fn film_of(p: &Project, request: &str) -> (Vec<String>, Vec<String>, f64) {
    let Reply::Plan { plan } = ask(p, &Focus::default(), request, &Fake::default()).unwrap() else { panic!("{request}") };
    let done = apply(p, &plan, |_| true).unwrap();
    let q = &done;
    let s = q.active();
    // Titles stand in text layers, and those of cards inside groups of their own.
    let mut texts = vec![];
    let mut walk = vec![serde_json::to_value(&q.sequences).unwrap()];
    while let Some(v) = walk.pop() {
        match v {
            serde_json::Value::Object(m) => {
                texts.extend(m.get("text").and_then(|t| t.as_str()).map(String::from));
                texts.extend(m.get("text").and_then(|t| t["value"].as_str()).map(String::from));
                walk.extend(m.into_iter().map(|x| x.1));
            }
            serde_json::Value::Array(a) => walk.extend(a),
            _ => {}
        }
    }
    let mut shots: Vec<(i64, String)> = s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).filter_map(|c| if let Content::Media { media } = c.content { q.media(media).map(|m| (c.start, m.name.clone())) } else { None }).collect();
    shots.sort();
    (texts, shots.into_iter().map(|s| s.1).collect(), s.settings.rate.seconds(s.duration()))
}

#[test]
fn a_name_with_small_words_is_kept_whole() {
    let p = rich(shapes()[0].clone());
    for (request, name) in [
        ("make a 40 second wedding film called Ines and Jon", "Ines and Jon"),
        ("make a 40 second company film called Made here", "Made here"),
        ("make a 40 second travel film called From field to shelf and add captions", "From field to shelf"),
    ] {
        let (texts, _, _) = film_of(&p, request);
        assert!(texts.iter().any(|t| t.to_lowercase() == name.to_lowercase()), "{request}: {texts:?}");
    }
}

#[test]
fn a_news_report_claims_nothing_that_nobody_said() {
    let p = rich(shapes()[0].clone());
    let (texts, _, _) = film_of(&p, "make a news report\n\nHeadline: Library opens at night, Detail: Until two, Place: Old Mill Road, Reporter: Ines Falk");
    assert!(texts.iter().any(|t| t == "Old Mill Road"), "{texts:?}");
    let Reply::Plan { plan } = ask(&p, &Focus::default(), "make a news report\n\nHeadline: A, Detail: B, Place: C, Reporter: D", &Fake::default()).unwrap() else { panic!() };
    assert!(plan.warnings.iter().any(|w| w == "Nothing in this film is checked."), "{:?}", plan.warnings);
    for t in &texts {
        assert!(!t.trim().is_empty() && !["live", "breaking"].contains(&t.to_lowercase().as_str()), "{texts:?}");
    }
}

#[test]
fn a_report_shows_its_place_and_keeps_every_sentence() {
    let words = "Make a news report\nHeadline: Ferry stops\nPlace: Lake Sherburne\nReporter: Ines Hart\nTickets are paid back on Friday.\nBuses run every hour.\nOffices open as usual.";
    for with_place in [true, false] {
        let mut b = Build::new(shapes()[0].clone());
        for (name, tags) in [("roman-colosseum.jpg", ["ruin", "arch"]), ("spices.jpg", ["market", "food"]), ("lake-sherburne.jpg", ["lake", "mountain"])].into_iter().take(if with_place { 3 } else { 2 }) {
            b.media(photo(name, &tags, 6000, 4000));
        }
        let p = b.project();
        let Reply::Plan { plan } = ask(&p, &Focus::default(), words, &Fake::default()).unwrap() else { panic!() };
        let done = apply(&p, &plan, |_| true).unwrap();
        let s = done.active();
        let clips: Vec<&Clip> = s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).map(|c| &**c).collect();
        let place = clips.iter().any(|c| matches!(c.content, Content::Media { media } if done.media(media).unwrap().name.starts_with("lake")));
        assert_eq!(place, with_place, "the place");
        // A headline or a name over a card takes nothing from its sentence.
        let of = |name: &str| clips.iter().filter(|c| c.name == name).map(|c| (c.start, c.duration)).collect::<Vec<_>>();
        assert_eq!(of("Ground"), of("Sentence"));
        assert!(with_place || of("Ground").len() > 1, "{:?}", of("Ground"));
        for n in ["Ferry stops", "Ines Hart"] {
            assert!(serde_json::to_string(s).unwrap().contains(n), "{n}");
        }
    }
}

#[test]
fn a_narrated_film_is_as_long_as_its_words() {
    let p = rich(shapes()[0].clone());
    let words = "Every apple passes a camera. It sees colour and shape. Then a person packs it. The shelf is full by eight.";
    let (_, _, seconds) = film_of(&p, &format!("make a faceless video\n\n{words}"));
    assert!((12.0..22.0).contains(&seconds), "{seconds}");
}

#[test]
fn headings_and_names_of_card_films_are_seen() {
    let p = rich(shapes()[0].clone());
    let (texts, _, _) = film_of(&p, "make a presentation video\n\n# Far places\n- Go early\n- Pack light\n- Ask people");
    // Moving type may lay each word by itself.
    assert!(["Far", "places"].iter().all(|w| texts.iter().any(|t| t.contains(w))), "{texts:?}");
    let (texts, _, _) = film_of(&p, "make a tutorial on how to bake bread\n\n1. Mix flour and water.\n2. Let it rest.\n3. Bake it.");
    assert!(["how", "bread"].iter().all(|w| texts.iter().any(|t| t.to_lowercase().contains(w))), "{texts:?}");
}

/// A talk without a picture.
fn heard(name: &str) -> MediaItem {
    let mut talk = interview(name, SPEECH, "Anna Berg");
    talk.kind = MediaKind::Audio;
    (talk.info.has_video, talk.info.width, talk.info.height) = (false, 0, 0);
    talk
}

#[test]
fn a_podcast_is_not_cut_without_its_talk() {
    let mut b = Build::new(shapes()[0].clone());
    b.media(photo("harbour.jpg", &["harbour", "wide"], 6000, 2500));
    let Reply::Question { text, options } = ask(&b.project(), &Focus::default(), "make a podcast episode", &Fake::default()).unwrap() else { panic!("a film without the talk") };
    assert!(text.contains("people talk") && !options.is_empty(), "{text}");
}

#[test]
fn a_podcast_from_sound_alone_shows_photos_or_a_wave() {
    let mut b = Build::new(shapes()[0].clone());
    let talk = b.media(heard("talk.wav"));
    let Reply::Plan { plan } = ask(&b.project(), &Focus::default(), "make a podcast episode", &Fake::default()).unwrap() else { panic!("no wave") };
    let done = serde_json::to_string(&apply(&b.project(), &plan, |_| true).unwrap().active()).unwrap();
    assert!(done.contains("waveform"), "nothing moves with the voice");
    // The words are not needed for that.
    let mut quiet = Build::new(shapes()[0].clone());
    quiet.media(MediaItem { transcript: None, ..heard("talk.wav") });
    assert!(matches!(ask(&quiet.project(), &Focus::default(), "make a podcast episode", &Fake::default()), Ok(Reply::Plan { .. })));
    for (n, w) in ["harbour", "boat", "market"].into_iter().enumerate() {
        b.media(photo(&format!("{w}.jpg"), &[w], 6000, 4000 + n as u32));
    }
    let p = b.project();
    let Reply::Plan { plan } = ask(&p, &Focus::default(), "make a podcast episode", &Fake::default()).unwrap() else { panic!("no film") };
    let film = made(&p, &plan);
    let of = |kind: TrackKind| film.tracks_of(kind).flat_map(|t| &t.clips).filter(|c| matches!(c.content, Content::Media { media } if (kind == TrackKind::Audio) == (media == talk))).count();
    assert!(of(TrackKind::Video) >= 3 && of(TrackKind::Audio) > 0, "{} pictures, {} pieces of the talk", of(TrackKind::Video), of(TrackKind::Audio));
}

#[test]
fn an_audiogram_needs_something_to_hear() {
    let mut b = Build::new(shapes()[0].clone());
    let mut m = song("hum.mp3", 110.0, 40.0);
    let mut a = m.analysis.as_deref().cloned().unwrap_or_default();
    a.loudness = Some(-70.0);
    m.analysis = Some(std::sync::Arc::new(a));
    b.media(m);
    let r = ask(&b.project(), &Focus::default(), "make an audiogram", &Fake::default()).unwrap();
    assert!(!matches!(r, Reply::Plan { .. }) && said(&r).contains("made from a recording"), "{}", said(&r));
}

#[test]
fn a_property_tour_keeps_the_order_of_the_files() {
    let mut b = Build::new(shapes()[0].clone());
    for i in 0..9 {
        b.media(photo(&format!("room {i}.jpg"), &[], 6000, 4000));
    }
    let (_, shots, _) = film_of(&b.project(), "make a 40 second property tour");
    // A room may come back, but no room is shown before the ones ahead of it.
    let mut first: Vec<&String> = vec![];
    shots.iter().for_each(|s| if !first.contains(&s) { first.push(s) });
    assert!(first.len() > 4 && first.is_sorted(), "{shots:?}");
}

#[test]
fn an_explainer_of_few_words_says_that_it_is_short() {
    let p = rich(shapes()[0].clone());
    for (length, wants) in [("60 second ", "and not 1:00"), ("", "is usually 1:00")] {
        let request = format!("make a {length}explainer called Tides\n\nThe moon pulls the sea. Twice a day the water comes back.");
        let Reply::Plan { plan } = ask(&p, &Focus::default(), &request, &Fake::default()).unwrap() else { panic!() };
        assert!(plan.warnings[0].starts_with("The words take ") && plan.warnings[0].contains(wants) && plan.summary.contains(wants), "{:?} {}", plan.warnings, plan.summary);
    }
}

#[test]
fn a_sentence_stands_whole_on_a_card_or_in_the_captions() {
    // The names of the second footage tell what it shows, and none of it is a ship.
    let films = [rich(shapes()[0].clone()), named(&["small town", "lake", "market", "forest", "letters", "clock"])];
    let script = "We make clocks in a small town. Every spring is bent by hand. Forty people work here. The oldest bench came by ship. Accuracy is a promise. Our customers write letters to us. We answer each one.";
    let plain = |t: &str| t.split_whitespace().map(str::to_lowercase).collect::<Vec<_>>().join(" ");
    let mut cards = 0;
    for (p, voice) in films.iter().flat_map(|p| [(p, true), (p, false)]) {
        for seconds in [24.0, 31.0, 45.0, 60.0, 90.0] {
            for seed in 0..4 {
                let brief = Brief { style: "company".into(), seconds, title: "Low Tide".into(), captions: true, script: script.into(), seed, ..Default::default() };
                let plan = rough_cut(p, &brief, &Fake { voice, ..Fake::default() }).unwrap();
                // A voice that is longer than the film ends with it, and so do the captions. The plan says so.
                let cut = plan.warnings.iter().any(|w| w.contains("cut off at the end"));
                assert!(!cut || voice && seconds < 30.0, "{seconds} {voice}: {:?}", plan.warnings);
                let s = made(p, &plan);
                let clips: Vec<&Clip> = s.tracks.iter().flat_map(|t| &t.clips).map(|c| &**c).collect();
                let text = |c: &Clip| c.params.get("text").map(|p| plain(&p.value.text())).unwrap_or_default();
                let captions = s.tracks.iter().filter(|t| t.name == "Captions").flat_map(|t| &t.clips).map(|c| text(c)).collect::<Vec<_>>().join(" ");
                for sentence in script.split_inclusive('.').map(plain).take(if cut { 6 } else { 7 }) {
                    let card = clips.iter().find(|c| c.name == "Sentence" && text(c) == sentence);
                    assert!(card.is_some() != captions.contains(&sentence), "{seconds} {voice} {sentence}: {captions}");
                    // Not even its beginning stands there twice.
                    let begins = sentence.split(' ').take(3).collect::<Vec<_>>().join(" ");
                    assert!(card.is_none() || !captions.contains(&begins), "{seconds} {voice} {begins}: {captions}");
                    if let Some(c) = card {
                        cards += 1;
                        let least = sentence.split(' ').count() as f64 / 3.2;
                        assert!(s.settings.rate.seconds(c.duration) >= least, "{seconds} {voice} {sentence}: {}", s.settings.rate.seconds(c.duration));
                    }
                }
                // No hole in the picture.
                let film = s.tracks.iter().find(|t| t.name == "Film").unwrap();
                assert!(film.clips.windows(2).all(|w| w[0].end() >= w[1].start), "{seconds} {voice}");
            }
        }
    }
    assert!(cards > 0);
}

#[test]
fn a_chart_stays_long_enough_to_be_read() {
    let p = rich(shapes()[0].clone());
    let request = "make a data story called Coffee\n\nCountry, Cups per person\nFinland, 1200\nNorway, 990\nIceland, 900\nDenmark, 870\nItaly, 590\nKenya, 120";
    let Reply::Plan { plan } = ask(&p, &Focus::default(), request, &Fake::default()).unwrap() else { panic!() };
    assert!(!plan.summary.contains("The words take") && plan.warnings.iter().all(|w| !w.contains("The words take")), "{}", plan.summary);
    let (texts, _, seconds) = film_of(&p, request);
    assert!(seconds > 9.0, "{seconds}");
    assert!(texts.iter().any(|t| t.contains("Cups per person")), "{texts:?}");
}

fn named(names: &[&str]) -> Project {
    let mut b = Build::new(shapes()[0].clone());
    for n in names {
        b.media(photo(&format!("{n}.jpg"), &n.split(' ').collect::<Vec<_>>(), 6000, 4000));
    }
    b.project()
}

#[test]
fn a_price_and_a_place_are_facts_and_not_orders() {
    let p = named(&["garden", "kitchen", "hall", "bedroom", "roof", "street"]);
    let request = "Make a property tour called \"House by the lake\"\nPrice: 480,000\nPlace: Lake Sherburne\nBuilt in: 1931";
    let (texts, _, _) = film_of(&p, request);
    for w in ["480,000", "Lake Sherburne", "1931"] {
        assert!(texts.iter().any(|t| t.contains(w)), "{w} is not in {texts:?}");
    }
    let Reply::Plan { plan } = ask(&p, &Focus::default(), request, &Fake::default()).unwrap() else { panic!() };
    assert!(plan.warnings.iter().all(|w| !w.contains("not understood")), "{:?}", plan.warnings);
    // What is no fact stays a wish.
    let (_, _, seconds) = film_of(&p, "Make a property tour\nPrice: 480,000\n24 seconds, calm music");
    assert_eq!(seconds, 24.0);
    // So does a length after a comma.
    for request in ["Make a property tour, 24 seconds", "Make a montage, 24 seconds"] {
        assert_eq!(film_of(&p, request).2, 24.0, "{request}");
    }
}

#[test]
fn a_wedding_has_the_names_of_the_couple() {
    let p = named(&["church", "rings", "dress", "dance", "garden", "table"]);
    for request in ["Make a wedding film for Ines and Jon, one minute", "make Ines and Jon's wedding film", "Make a wedding video of Ines Hart and Jon Bell"] {
        let (texts, _, _) = film_of(&p, request);
        assert!(texts.iter().any(|t| t.starts_with("Ines") && t.contains("Jon")), "{request}: {texts:?}");
    }
    let (texts, _, _) = film_of(&p, "Make a wedding film for Instagram and YouTube");
    assert!(texts.iter().all(|t| !t.contains("Instagram")), "{texts:?}");
}

#[test]
fn a_news_report_shows_headline_place_and_reporter() {
    let p = named(&["road", "lake", "harbour", "school", "train"]);
    let (texts, _, _) = film_of(&p, "Make a news report\nHeadline: Snow closes the coast road\nPlace: Lake Sherburne\nReporter: Ines Hart\nThe road is closed until Friday.\nThe school is open.");
    for w in ["Snow closes the coast road", "Lake Sherburne", "Ines Hart", "Reporter"] {
        assert!(texts.iter().any(|t| t.contains(w)), "{w} is not in {texts:?}");
    }
    // Also when no picture fits a word of it and every sentence stands on a card.
    let p = named(&["harbour", "market"]);
    let (texts, _, _) = film_of(&p, "Make a news report\nHeadline: Heavy snow\nPlace: Lake Sherburne\nReporter: Ines Hart\nTwo passes are closed until Friday.\nTrains run every hour.\nSchools open as usual.");
    for w in ["Heavy snow", "Lake Sherburne", "Ines Hart", "Trains run every hour."] {
        assert!(texts.iter().any(|t| t.contains(w)), "{w} is not in {texts:?}");
    }
}

#[test]
fn no_photo_comes_back_while_others_were_not_seen() {
    let names = ["sea", "church", "garden", "bridge", "market", "forest", "castle", "train", "snow", "horse"];
    let p = named(&names);
    for request in ["Make a wedding film, one minute", "Make a 40 second travel film", "Make a 50 second montage", "Make a property tour, 60 seconds"] {
        let (_, shots, _) = film_of(&p, request);
        let mut seen: Vec<&String> = vec![];
        for s in &shots {
            assert!(!seen.contains(&s) || seen.len() == names.len(), "{request}: {s} came back early in {shots:?}");
            seen.push(s);
            seen.sort();
            seen.dedup();
        }
    }
}

#[test]
fn moving_type_does_not_say_its_text_twice() {
    let p = rich(shapes()[0].clone());
    let (texts, _, _) = film_of(&p, "Make a kinetic type film that says \"Start small. Stay curious. Then make it.\"");
    let all = texts.join(" ").to_lowercase();
    assert_eq!((all.matches("curious").count(), all.matches("small").count()), (1, 1), "{texts:?}");
}

#[test]
fn a_tour_shows_every_picture_it_was_given() {
    let names = ["01_front", "02_hall", "03_kitchen", "04_garden", "05_street", "06_view"];
    let (_, shots, _) = film_of(&named(&names), "Make a property tour called \"House by the lake\"\nPrice: 480,000\nPlace: Lake Sherburne");
    let want: Vec<String> = names.iter().map(|n| format!("{n}.jpg")).collect();
    assert_eq!(shots, want);
}

#[test]
fn a_sentence_without_a_picture_stands_on_a_card() {
    let p = named(&["lake", "mountain", "desert dune", "market"]);
    let request = "Make a narrated film called \"Mornings\" with this text:\nThe lake was frozen.\nThe trains and the school were closed.\nWe climbed the dune.";
    let Reply::Plan { plan } = ask(&p, &Focus::default(), request, &Fake::default()).unwrap() else { panic!() };
    assert!(plan.warnings.iter().any(|w| w.contains("No footage fits") && w.contains("trains")), "{:?}", plan.warnings);
    let done = apply(&p, &plan, |_| true).unwrap();
    let s = done.active();
    let clips: Vec<_> = s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).collect();
    let card = clips.iter().find(|c| c.name == "Sentence").expect("no card");
    assert!(clips.iter().all(|c| !matches!(c.content, Content::Media { .. }) || c.start >= card.end() || c.end() <= card.start), "a picture lies under the card");
    let lake = clips.iter().find(|c| c.note.contains("'lake'")).expect("the lake is not shown");
    assert!(lake.start < card.start);
}

#[test]
fn look_for_decides_which_shot_takes_a_part() {
    let p = named(&["harbour", "market", "forest", "castle", "train", "horse"]);
    let first = |word: &str| {
        let text = format!("recipe: mine\nname: Mine\ncalled: a mine\nabout: A test.\nneeds: footage\nlength: 30 (10 to 60)\n\nshots: 5 calm, 4 busy\norder: 0\n\npart: Start  as opening  share 20  energy 0.3  look for {word}\npart: Name  as title  share 10  energy 0.3\npart: Rest  as story  share 40  energy 0.5\npart: High  as climax  share 20  energy 0.6\npart: End  as ending  share 10  energy 0.3\n");
        let r = vv_library::recipes::read(&text).unwrap().0;
        let plan = make(&p, &r, &Brief { seconds: 30.0, titles: false, ..Default::default() }, "", &Fake::default()).unwrap();
        let s = made(&p, &plan);
        s.tracks_of(TrackKind::Video).flat_map(|t| &t.clips).min_by_key(|c| c.start).map(|c| c.name.clone()).unwrap()
    };
    for w in ["castle", "horse", "market"] {
        assert_eq!(first(w), format!("{w}.jpg"));
    }
}

#[test]
fn the_least_pause_between_two_statements_is_kept() {
    let mut b = Build::new(shapes()[0].clone());
    b.media(interview("interview.mp4", SPEECH, "Anna Berg"));
    b.media(footage("day.mp4", 14, 1));
    let p = b.project();
    let gap = |pause: f64| {
        let text = format!("recipe: mine\nname: Mine\ncalled: a mine\nabout: A test.\nneeds: footage\nlength: 40 (10 to 60)\n\nshots: 5 calm, 4 busy\ntalk: 90, statements 2 to 6  pause: {pause}  hold: 5\n\npart: Start  as opening  share 20  energy 0.3\npart: Name  as title  share 10  energy 0.3\npart: Rest  as story  share 40  energy 0.5\npart: High  as climax  share 20  energy 0.6\npart: End  as ending  share 10  energy 0.3\n");
        let r = vv_library::recipes::read(&text).unwrap().0;
        let s = made(&p, &make(&p, &r, &Brief { seconds: 40.0, titles: false, add_music: false, sound_design: false, ..Default::default() }, "", &Fake::default()).unwrap());
        let mut v: Vec<(i64, i64)> = s.tracks_of(TrackKind::Audio).filter(|t| t.name == "Voice").flat_map(|t| &t.clips).map(|c| (c.start, c.end())).collect();
        v.sort();
        assert!(v.len() > 1, "one statement at {pause}");
        s.settings.rate.seconds(v.windows(2).map(|w| w[1].0 - w[0].1).min().unwrap())
    };
    let (short, long) = (gap(0.3), gap(5.0));
    assert!(long >= 4.5 && short < 4.0, "{short} and {long}");
}

#[test]
fn all_columns_that_are_alike_stand_in_one_chart() {
    let p = rich(shapes()[0].clone());
    let (texts, _, _) = film_of(&p, "make a data story called Rain\n\nMonth, North, South\nJanuary, 120, 80\nFebruary, 90, 70\nMarch, 60, 95");
    for w in ["North", "South"] {
        assert!(texts.iter().any(|t| t == w), "{w} has no name in {texts:?}");
    }
    let Reply::Plan { plan } = ask(&p, &Focus::default(), "make a data story called Rain\n\nMonth, North, South\nJanuary, 120, 80\nFebruary, 90, 70\nMarch, 60, 95", &Fake::default()).unwrap() else { panic!() };
    assert!(serde_json::to_string(&plan.steps).unwrap().contains("row: 120 80"), "the second column is not drawn");
    // Millimetres and days are no pair.
    let Reply::Plan { plan } = ask(&p, &Focus::default(), "make a data story called Rain\n\nMonth, Rain in mm, Rainy days\nJanuary, 58, 11\nFebruary, 44, 9\nMarch, 50, 10", &Fake::default()).unwrap() else { panic!() };
    assert!(!serde_json::to_string(&plan.steps).unwrap().contains("row: 58 11"), "two measures share one scale");
}

#[test]
fn a_new_film_has_no_empty_rows_and_whole_seconds_in_its_notes() {
    let p = rich(shapes()[0].clone());
    let s = made(&p, &rough_cut(&p, &Brief { seconds: 30.0, titles: false, ..Default::default() }, &Fake::default()).unwrap());
    assert!(s.tracks.iter().all(|t| !t.clips.is_empty()), "{:?}", s.tracks.iter().filter(|t| t.clips.is_empty()).map(|t| &t.name).collect::<Vec<_>>());
    assert!(!s.markers.is_empty() && s.markers.iter().all(|m| m.note.starts_with("0:") && m.note.ends_with(" long.")), "{:?}", s.markers.iter().map(|m| &m.note).collect::<Vec<_>>());
}

#[test]
fn a_text_that_was_given_is_said_in_any_kind_of_film() {
    let mut b = Build::new(shapes()[0].clone());
    for i in 0..4 {
        b.media(footage(&format!("bolts {i}.mp4"), 14, i));
    }
    let p = b.project();
    let words = "Every bolt looks the same.\nSorted sees the difference.\nReady in spring.";
    for kind in ["launch video", "documentary", "trailer"] {
        let Reply::Plan { plan } = ask(&p, &Focus::default(), &format!("Make a {kind} called \"Sorted\" with this text:\n{words}"), &Fake::default()).unwrap() else { panic!("{kind}") };
        verify(&p, &plan);
        let done = apply(&p, &plan, |_| true).unwrap();
        let film = serde_json::to_string(done.active()).unwrap();
        for line in words.lines() {
            assert!(film.contains(line), "{kind}: {line}\n{:?}", plan.warnings);
        }
        assert!(!plan.warnings.iter().any(|w| w.contains("not understood")), "{kind}: {:?}", plan.warnings);
    }
}
