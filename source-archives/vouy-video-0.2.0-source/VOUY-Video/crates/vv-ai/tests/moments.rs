//! Searching footage and film for moments.

mod common;

use common::{item, say, shot};
use std::process::Command as Run;
use std::sync::Arc;
use std::time::Instant;
use vv_ai::search::{Found, Index, Moment, MomentKind, Page, Reading, print};
use vv_ai::shots::{overview, sights};
use vv_core::*;

fn spoken(name: &str, language: &str, words: Vec<Word>, shots: Vec<Shot>) -> MediaItem {
    let end = words.last().map_or(5.0, |w| w.end) + 2.0;
    let mut m = item(name, MediaKind::Video, end.max(shots.last().map_or(0.0, |s| s.end)));
    m.transcript = Some(Arc::new(Transcript { language: language.into(), words, engine: "test".into() }));
    m.analysis = (!shots.is_empty()).then(|| Arc::new(Analysis { shots, ..Default::default() }));
    m
}

fn project(items: Vec<MediaItem>) -> Project {
    let mut p = Project::new("Test");
    for mut m in items {
        m.id = p.new_id();
        p.media.push(Arc::new(m));
    }
    p
}

fn index(p: &Project) -> Index {
    let mut i = Index::default();
    for m in i.follow(&Arc::new(p.clone())) {
        i.put(Reading::of(&m, None));
    }
    assert!(i.waiting().is_empty());
    i
}

fn first(f: &Found) -> &Moment {
    f.moments.first().unwrap_or_else(|| panic!("nothing found"))
}

fn at(m: &Moment) -> Vec<&str> {
    m.found.iter().map(|r| &m.text[r[0]..r[1]]).collect()
}

const HARBOUR: &str = "It was a long winter. We lost the harbour in the storm of that year. Nobody talks about it now. The boats came back in May.";

#[test]
fn a_sentence_comes_whole_and_in_place() {
    let words = say(HARBOUR, 3.0, "");
    let p = project(vec![spoken("a.mp4", "en", words.clone(), vec![]), spoken("b.mp4", "en", say("The harbour is a place where boats sleep.", 0.4, ""), vec![])]);
    let i = index(&p);
    let f = i.find("we lost the harbour", 10);
    let m = first(&f);
    assert_eq!((m.kind, m.media), (MomentKind::Said, Some(p.media[0].id)));
    assert_eq!(m.text, "We lost the harbour in the storm of that year.");
    assert_eq!(at(m), ["We lost the harbour"]);
    assert_eq!(m.why, "Says \"We lost the harbour\"");
    // Cut in the pauses, so that nothing is clipped and nothing else is heard.
    let (a, b) = (words[5].start, words[14].end);
    assert!(m.from <= a && a - m.from < 0.2 && m.from >= words[4].end, "{m:?}");
    assert!(m.to >= b && m.to - b < 0.35 && m.to <= words[15].start);
    assert!((m.still - words[5].start).abs() < 0.01 && m.score > 0.95);
    // The other file has only one of the words, which is not worth showing next to the whole sentence.
    assert_eq!(f.moments.len(), 1, "{f:?}");
    // While someone types, with faults, in another order, and with the end of the word still missing.
    for q in ["we lost the harb", "lost harbor", "we lsot the harbuor", "harbour lost", "HARBOUR, lost!", "the harbour we lost in the storm"] {
        let f = i.find(q, 10);
        assert_eq!(f.moments.first().map(|m| m.text.as_str()), Some(m.text.as_str()), "{q}");
    }
    assert!(i.find("submarine", 10).moments.is_empty() && i.find("  ", 10).moments.is_empty() && i.find("\"", 10).moments.is_empty());
}

#[test]
fn words_in_any_language() {
    let p = project(vec![
        spoken("ar.mp4", "ar", say("كان الشتاء طويلا. فقدنا الميناء في العاصفة. لا أحد يتحدث عنه.", 0.5, ""), vec![]),
        spoken("he.mp4", "he", say("החורף היה ארוך. איבדנו את הנמל בסערה. אף אחד לא מדבר על זה.", 0.5, ""), vec![]),
        spoken("de.mp4", "de", say("Der Winter war lang. Wir haben den Hafen im Sturm verloren. Die Straße war leer.", 0.5, ""), vec![]),
        spoken("ru.mp4", "ru", say("Зима была долгой. Мы потеряли гавань во время шторма.", 0.5, ""), vec![]),
        spoken("ja.mp4", "ja", say("冬 は 長かった。 私 たち は 港 を 失いました。", 0.5, ""), vec![]),
        spoken("zh.mp4", "zh", say("冬天很长。 我们失去了港口。", 0.5, ""), vec![]),
        spoken("hi.mp4", "hi", say("सर्दी लंबी थी। हमने बंदरगाह खो दिया।", 0.5, ""), vec![]),
    ]);
    let i = index(&p);
    for (q, file, says) in [
        ("الميناء", 0, "الميناء"),
        ("فقدنا ميناء", 0, "فقدنا الميناء"),
        ("הנמל", 1, "הנמל"),
        ("איבדנו את הנמל", 1, "איבדנו את הנמל"),
        ("hafen verloren", 2, "Hafen"),
        ("strasse", 2, "Straße"),
        ("гавань", 3, "гавань"),
        ("港を失", 4, "港 を 失いました"),
        ("失去了港口", 5, "失去了港口"),
        ("बंदरगाह", 6, "बंदरगाह"),
    ] {
        let f = i.find(q, 5);
        let m = f.moments.first().unwrap_or_else(|| panic!("{q} found nothing"));
        assert_eq!(m.media, Some(p.media[file].id), "{q}: {m:?}");
        assert!(m.from > 0.6, "{q} gave the first sentence: {m:?}");
        let got = at(m).join(" ").replace(' ', "");
        assert!(got.contains(&says.replace(' ', "")) || says.replace(' ', "").contains(&got), "{q}: {got}");
    }
}

#[test]
fn looks_words_and_names_together() {
    let look = |a, b, k, tags: &[&str], light: f32, faces: usize| Shot { brightness: light, camera: "static".into(), faces: vec![[0.4, 0.2, 0.15, 0.25]; faces], motion: 0.1, ..shot(a, b, k, tags) };
    let night = vec![look(0.0, 10.0, 2, &["day"], 0.6, 0), look(10.0, 24.0, 7, &["night", "dark", "person"], 0.12, 1), look(24.0, 60.0, 9, &["night", "dark"], 0.1, 0)];
    let mut anna = spoken("Interview_Anna-02.mov", "en", say("My name is Anna. I was born at night in a small town.", 11.0, ""), night);
    anna.info.duration = 60.0;
    let p = project(vec![anna, item("interview ben.mov", MediaKind::Video, 30.0), item("rain at night.wav", MediaKind::Audio, 9.0)]);
    let i = index(&p);
    let f = i.find("faces at night", 10);
    let m = first(&f);
    assert_eq!((m.kind, m.from, m.to, m.still), (MomentKind::Seen, 10.0, 24.0, 17.0), "{f:?}");
    assert!(m.why.contains("face") && m.why.to_lowercase().contains("night"), "{}", m.why);
    // A name, however it is written.
    for q in ["interview anna", "anna interview", "interview_anna", "anna 02"] {
        let f = i.find(q, 10);
        let named = f.moments.iter().find(|m| m.kind == MomentKind::Named).unwrap_or_else(|| panic!("{q}: {f:?}"));
        assert_eq!(named.media, Some(p.media[0].id), "{q}");
        assert!(!at(named).is_empty(), "{q}: {named:?}");
    }
    // A word that is said and a look that is seen at the same time.
    let f = i.find("anna night", 10);
    let m = f.moments.iter().find(|m| m.kind == MomentKind::Said).expect("said");
    assert!(m.text.contains("Anna") && m.why.starts_with("Says"), "{m:?}");
    assert_eq!(i.find("raining", 10).moments[0].media, Some(p.media[2].id));
    // A long shot is offered as a stretch that can be used, not whole.
    let f = i.find("night", 10);
    assert!(f.moments.iter().filter(|m| m.kind == MomentKind::Seen).all(|m| m.to - m.from <= 20.01), "{f:?}");
}

#[test]
fn near_equal_moments_are_one() {
    // One take in which something flashed, so that the analysis saw three shots.
    let one = |a, b| Shot { camera: "static".into(), faces: vec![], ..shot(a, b, 3, &["sea", "wide"]) };
    let other = Shot { camera: "static".into(), faces: vec![], ..shot(12.0, 15.0, 8, &["sea", "wide"]) };
    let mut m = item("sea.mp4", MediaKind::Video, 15.0);
    m.analysis = Some(Arc::new(Analysis { shots: vec![one(0.0, 4.0), one(4.0, 7.0), one(7.0, 12.0), other], ..Default::default() }));
    let talk = spoken("talk.mp4", "en", say("The storm came. The storm stayed. The storm went. We slept.", 0.2, ""), vec![]);
    let p = project(vec![m, talk]);
    let f = index(&p).find("wide", 10);
    assert_eq!(f.moments.iter().map(|m| (m.from, m.to)).collect::<Vec<_>>(), [(0.0, 12.0), (12.0, 15.0)], "{f:?}");
    let f = index(&p).find("storm", 10);
    assert_eq!((f.moments.len(), f.counts.said), (1, 1), "{f:?}");
    assert_eq!(at(&f.moments[0]), ["storm", "storm", "storm"]);
    // A short recording whose name is what it says.
    let voice = spoken("Voice, The light is gone.wav", "en", say("The light is gone.", 0.1, ""), vec![]);
    let mut p = project(vec![voice]);
    let (clip, media) = (p.new_id(), p.media[0].id);
    let s = Arc::make_mut(&mut p.sequences[0]);
    let long = s.settings.rate.frames(2.0);
    let t = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Audio).expect("a track");
    Arc::make_mut(t).clips.push(Arc::new(Clip::new(clip, "The light is gone.", Content::Media { media }, 50, long)));
    let f = index(&p).find("light gone", 10);
    assert_eq!(f.moments.iter().map(|m| m.kind).collect::<Vec<_>>(), [MomentKind::Said], "{f:?}");
    assert_eq!((f.counts.said, f.counts.named, f.counts.film), (1, 0, 0));
}

#[test]
fn follows_the_film() {
    let mut p = project(vec![spoken("a.mp4", "en", say(HARBOUR, 0.5, ""), vec![])]);
    let media = p.media[0].id;
    let mut i = index(&p);
    assert!(i.find("lost harbour", 5).moments[0].place.is_none());
    // The clip shows seconds 2 to 9 of the file from frame 90 on, and a marker and a note stand in the film.
    let (clip, marker, note) = (p.new_id(), p.new_id(), p.new_id());
    let s = Arc::make_mut(&mut p.sequences[0]);
    let rate = s.settings.rate;
    let t = s.tracks.iter_mut().find(|t| t.kind == TrackKind::Video).expect("a track");
    let mut c = Clip::new(clip, "Opening", Content::Media { media }, 90, rate.frames(7.0));
    c.src_in = 2.0;
    c.note = "too long, ask Rosa".into();
    Arc::make_mut(t).clips.push(Arc::new(c));
    s.markers.push(Marker { id: marker, frame: 40, duration: 0, name: "Chorus".into(), note: String::new(), color: 0 });
    s.notes.push(Note { id: note, frame: 200, text: "Needs a better picture".into(), by: "user".into(), answers: vec![] });
    let next = Arc::new(p.clone());
    assert!(!i.knows(&next));
    // The footage is known, so only the film is read.
    assert!(i.follow(&next).is_empty() && i.knows(&next));
    let f = i.find("lost harbour", 5);
    let m = first(&f);
    let place = m.place.expect("in the film");
    assert_eq!(place.clip, Some(clip));
    assert!((rate.seconds(place.start) - (3.0 + m.from - 2.0)).abs() < 0.05, "{m:?}");
    let f = i.find("rosa", 5);
    let m = first(&f);
    assert_eq!((m.kind, m.why.as_str(), m.media), (MomentKind::Film, "Note of a clip", Some(media)));
    assert!((m.from - 2.0).abs() < 0.05 && (m.to - 9.0).abs() < 0.05, "{m:?}");
    for (q, why) in [("chorus", "Marker"), ("better picture", "Note"), ("opening", "Name of a clip")] {
        let f = i.find(q, 5);
        assert_eq!((first(&f).why.as_str(), first(&f).kind), (why, MomentKind::Film), "{q}");
    }
    // A removed file leaves nothing behind.
    p.media.clear();
    i.follow(&Arc::new(p));
    assert!(i.find("lost harbour", 5).moments.iter().all(|m| m.kind == MomentKind::Film));
}

#[test]
fn odd_queries_do_no_harm() {
    let said = "He said (loudly) \"never again\" to C++ and AT&T. A 🎉 party! Straße, naïve café. 東京に行きました。 قال الرجل مرحبا. I am.";
    let p = project(vec![spoken("clip.mp4", "en", say(said, 1.0, ""), vec![shot(0.0, 30.0, 0, &["outdoor"]), shot(30.0, 60.0, 1, &["night"])])]);
    let i = index(&p);
    let found = |q: &str| {
        let f = i.find(q, 10);
        for m in &f.moments {
            assert!(m.to >= m.from && m.from.is_finite() && m.score.is_finite(), "{q:?} {m:?}");
            at(m);
        }
        f.moments.len()
    };
    for q in ["\"never again\"", "“never again”", "«never»", "\"never", "(loudly)", "I", "C++", "AT&T", "STRASSE", "naive cafe", "東", "\"東京\"", "مَرْحَبًا", "🎉🎉 party", "\"\" night \"", "faces at night"] {
        assert_eq!(found(q), 1, "{q:?}");
    }
    for q in ["", " \n\t", "\"", "\"\"", "\" \"", "(", ")(", "[a-z]*", "\\", "'", "&", "--", "\0", "\u{202e}", "\u{301}", "🎉", "é", "京東", "\"again never\"", "\"night\""] {
        assert_eq!(found(q), 0, "{q:?}");
    }
    assert!(i.find("night", 0).moments.is_empty() && i.find("night", usize::MAX).moments.len() == 1);
}

#[test]
fn ten_thousand_words_are_no_work() {
    // Forty thousand words that differ, as many as in a very long project.
    let name = |n: usize| (0..5).map(|k| ["ba", "ce", "di", "fo", "gu", "la", "me", "ni", "po", "ru", "sa", "te"][n / 12usize.pow(k) % 12]).collect::<String>();
    let i = index(&project(vec![spoken("a.mp4", "en", say(&(0..40_000).map(name).collect::<Vec<_>>().join(" "), 0.0, ""), vec![])]));
    let words = (300..10_300).map(name).collect::<Vec<_>>().join(" ");
    for q in [words.clone(), format!("\"{words}\""), words.replace(' ', ""), "東京に".repeat(3_000)] {
        let began = Instant::now();
        i.find(&q, 50);
        let took = began.elapsed().as_secs_f64();
        println!("{:.1} ms for {} letters: {q:.20}", took * 1000.0, q.chars().count());
        assert!(took < 2.0, "{took:.1} s");
    }
    assert_eq!(first(&i.find(&words, 5)).kind, MomentKind::Said);
}

#[test]
fn pages_survive_the_cache() {
    let mut t = Transcript { language: "en".into(), words: say(&HARBOUR.repeat(40), 0.0, ""), engine: String::new() };
    let before = print(&t);
    t.words[0].speaker = "A speaker with a very long name".into();
    assert_ne!(print(&t), before);
    let page = Page::read(&t);
    let bytes = page.to_bytes();
    let back = Page::from_bytes(&bytes).expect("its own bytes");
    assert_eq!(back.to_bytes(), bytes);
    // Damage is noticed or harmless, and never stops the program.
    let mut m = item("a.mp4", MediaKind::Video, 900.0);
    m.transcript = Some(Arc::new(t));
    let p = Arc::new(project(vec![m]));
    for k in 0..400 {
        let mut bad = bytes.clone();
        let at = (k * 7919) % bad.len();
        bad[at] ^= 1 << (k % 8);
        if k % 9 == 0 {
            bad.truncate(at);
        }
        if let Some(page) = Page::from_bytes(&bad) {
            let mut i = Index::default();
            i.follow(&p);
            i.put(Reading::of(&p.media[0], Some(page)));
            i.find("lost harbour \"in may\"", 5);
        }
    }
}

/// A hundred hours of talk in 150 files with 40,000 different words. Prints how long the parts take.
#[test]
#[ignore = "takes a minute and measures"]
fn cost_of_a_hundred_hours() {
    let mut seed = 7u64;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let parts = ["ba", "ker", "lo", "min", "ta", "ro", "sel", "vi", "nor", "du", "pra", "chi", "wen", "gos", "fe", "hal"];
    let word = |mut n: usize| {
        let mut w = String::new();
        loop {
            w += parts[n % 16];
            n /= 16;
            if n == 0 {
                return w;
            }
        }
    };
    let mut items = vec![];
    let mut words = 0;
    for f in 0..150 {
        let mut list = Vec::with_capacity(6000);
        let mut at = 0.0;
        // Forty minutes at 150 words a minute, with the words as frequent as in real speech.
        while at < 2400.0 {
            let rank = (40000f64.powf(next()) - 1.0) as usize;
            let mut text = match rank {
                0 => "the".into(),
                1 => "and".into(),
                300 => "lost".into(),
                900 => "harbour".into(),
                r => word(r + 17),
            };
            let end = next() < 0.08;
            if end {
                text.push('.');
            }
            let long = 0.15 + next() * 0.3;
            list.push(Word { text, start: at, end: at + long, confidence: 1.0, speaker: String::new() });
            at += long + if end { 0.8 } else { 0.1 };
        }
        words += list.len();
        let shots = (0..240).map(|i| shot(i as f64 * 10.0, i as f64 * 10.0 + 10.0, f * 7 + i, [&["night", "dark"][..], &["day"], &["wide", "sea"]][i % 3])).collect();
        items.push(spoken(&format!("card {} take {f}.mp4", f / 10), "en", list, shots));
    }
    let hours = items.iter().map(|m| m.info.duration).sum::<f64>() / 3600.0;
    let p = Arc::new(project(items));
    let t = Instant::now();
    let mut i = Index::default();
    let read: Vec<Reading> = i.follow(&p).iter().map(|m| Reading::of(m, None)).collect();
    let bytes: Vec<Vec<u8>> = read.iter().map(|r| r.page().expect("words").to_bytes()).collect();
    read.into_iter().for_each(|r| i.put(r));
    let made = t.elapsed();
    let t = Instant::now();
    let mut again = Index::default();
    for (m, b) in again.follow(&p).iter().zip(&bytes) {
        again.put(Reading::of(m, Page::from_bytes(b)));
    }
    let kept = t.elapsed();
    println!("{hours:.0} hours, {words} words: read in {:.2} s, from the cache in {:.2} s, {} kB kept", made.as_secs_f64(), kept.as_secs_f64(), bytes.iter().map(Vec::len).sum::<usize>() / 1000);
    let mut worst = 0f64;
    for q in ["we lost the harbour", "harbour", "the", "the and", "h", "ha", "hal", "we lsot the harbuor", "faces at night", "night", "\"lost the harbour\"", "bakerlo mintaro selvinor dupra", "take 77", "zzyzx quixotic", "the harbour we lost at night in the wide sea with the boats and everything"] {
        let mut times: Vec<f64> = (0..15)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(i.find(q, 30));
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let f = i.find(q, 30);
        println!("{:6.2} ms median, {:6.2} longest: {q:?} gives {:?}", times[7], times[14], f.counts);
        worst = worst.max(times[7]);
    }
    assert!(worst < 50.0, "{worst:.1} ms");
}

/// A film of plain pictures with some life in them, made by the ffmpeg of the system.
fn film(name: &str, shots: &[(&str, f64)]) -> Option<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("vouy-moments-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join(name);
    let mut c = Run::new("ffmpeg");
    c.args(["-v", "error", "-y"]);
    for (source, long) in shots {
        c.args(["-f", "lavfi", "-t", &long.to_string(), "-i", &format!("{source},format=yuv420p,setsar=1")]);
    }
    let join = format!("{}concat=n={}:v=1", (0..shots.len()).map(|i| format!("[{i}]")).collect::<String>(), shots.len());
    c.args(["-filter_complex", &join, "-c:v", "libx264", "-preset", "ultrafast", "-g", "50"]).arg(&out);
    c.status().ok()?.success().then_some(out)
}

#[test]
fn one_picture_for_each_shot() {
    // Four shots of 1.6, 9, 3 and 14 seconds. The last ones move.
    let four = [
        ("smptebars=s=320x180:r=25", 1.6),
        ("mandelbrot=s=320x180:r=25:maxiter=60:end_scale=2.5", 9.0),
        ("gradients=s=320x180:r=25:c0=navy:c1=orange:speed=0.01:seed=4", 3.0),
        ("testsrc=s=320x180:r=25", 14.0),
    ];
    let Some(path) = film("four.mp4", &four) else {
        eprintln!("skipped, there is no ffmpeg");
        return;
    };
    let edges = [0.0, 1.6, 10.6, 13.6, 27.6];
    let shots = vv_ai::shots::analyse(&path, &|_, _| true).unwrap();
    assert_eq!(shots.len(), 4, "{:?}", shots.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>());
    let whole = |list: &[(vv_ai::shots::Sight, Arc<vv_frame::Frame>)], how: &str| {
        let times: Vec<f64> = list.iter().map(|s| s.0.at).collect();
        assert_eq!(times.len(), 4, "{how}: {times:?}");
        for (k, t) in times.iter().enumerate() {
            assert!(edges[k] < *t && *t < edges[k + 1], "{how}: {times:?}");
        }
        assert!(list.iter().all(|s| s.1.width() == 160), "{how}");
    };
    whole(&overview(&path, &shots, None, 12, (160, 160), &|_, _| true).unwrap(), "with shots");
    whole(&overview(&path, &[], None, 12, (160, 160), &|_, _| true).unwrap(), "without");
    assert_eq!(sights(&shots, None, 12).len(), 4);
    assert_eq!(overview(&path, &shots, None, 2, (160, 160), &|_, _| true).unwrap().len(), 2);
    let part = overview(&path, &[], Some([2.0, 12.0]), 12, (160, 160), &|_, _| true).unwrap();
    assert_eq!(part.len(), 2, "{:?}", part.iter().map(|s| &s.0).collect::<Vec<_>>());
    assert!(matches!(overview(&path, &shots, None, 12, (160, 160), &|_, _| false), Err(vv_ai::AiError::Cancelled)));
    std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
}
