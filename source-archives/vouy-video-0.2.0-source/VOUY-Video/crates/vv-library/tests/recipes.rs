//! Recipes as files: every built-in one reads and writes back the same, the old styles keep their numbers, and a damaged file is named with its line.

use std::path::PathBuf;
use vv_library::recipes::*;

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("vv-recipes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn every_built_in_recipe_reads_and_writes_back_the_same() {
    for text in sources() {
        let (r, notes) = read(text).unwrap_or_else(|f| panic!("{}", told(text.lines().next().unwrap(), &f)));
        assert!(notes.is_empty(), "{}: {notes:?}", r.id);
        let again = read(&write(&r)).unwrap_or_else(|f| panic!("{}", told(&r.id, &f))).0;
        assert_eq!(again, r);
        assert!(!r.brief.is_empty() && !r.about.is_empty(), "{}", r.id);
        assert!(r.way() == Way::Words || !r.words.is_empty() && !r.needs.is_empty() && !r.checks.is_empty(), "{}", r.id);
        assert!(!text.contains('\u{2014}'), "{}", r.id);
        // Each blank of the text is listed, so an AI knows what to give.
        let open = fill(&r.brief, |k| r.blanks.iter().any(|b| b.key == k).then(|| "x".to_string()));
        assert!(!open.contains('{'), "{}", r.id);
    }
    let book = Book::built_in();
    assert_eq!(book.iter().count(), sources().len(), "two recipes share an id");
}

/// The numbers of the eight styles as they stood in the code before they became files.
#[test]
fn the_eight_styles_keep_their_numbers() {
    type Row = (&'static str, [f64; 2], [f64; 10], f64, [f64; 2], f64, Option<f64>, f64, f64, &'static str, &'static str, f64, bool);
    let rows: [Row; 8] = [
        ("documentary", [6.2, 2.6], [12., 0.3, 5., 0.2, 46., 0.5, 22., 0.9, 15., 0.2], 45., [3., 14.], 4.0, Some(-15.), -14., 55., "cross_dissolve 1, dip_to_color 1.2, blur_dissolve 0.9", "cross_dissolve 0.7", 24., false),
        ("trailer", [3.0, 0.65], [20., 0.2, 7., 0.3, 33., 0.6, 28., 1.0, 12., 0.25], 20., [1.5, 5.], 2.0, None, -9., 10., "dip_to_color 0.7, flash 0.4, luma_fade 0.8", "whip 0.35, zoom_in 0.4, shake_cut 0.35", 6., true),
        ("vlog", [3.6, 1.3], [10., 0.7, 5., 0.5, 55., 0.55, 18., 0.85, 12., 0.35], 55., [2.5, 16.], 5.0, Some(-9.), -18., 90., "whip 0.4, zoom_in 0.45, cross_dissolve 0.6", "whip 0.35, push 0.4, zoom_in 0.4", 10., true),
        ("music_video", [2.4, 0.55], [15., 0.35, 4., 0.4, 41., 0.65, 30., 1.0, 10., 0.4], 0., [2., 6.], 3.0, None, -6., 0., "flash 0.35, glitch 0.45, blur_dissolve 0.6", "rgb_split 0.3, zoom_in 0.35, flash 0.3, spin 0.45", 5., true),
        ("social", [1.9, 0.7], [12., 0.95, 8., 0.7, 45., 0.7, 25., 1.0, 10., 0.6], 60., [1.5, 9.], 3.0, Some(-12.), -14., 30., "whip 0.3, zoom_in 0.35, flash 0.3", "push 0.3, zoom_in 0.35, whip 0.3", 5., true),
        ("montage", [3.2, 1.1], [14., 0.35, 5., 0.3, 40., 0.6, 27., 0.95, 14., 0.3], 0., [2., 8.], 4.0, Some(-18.), -12., 50., "cross_dissolve 0.8, light_leak 0.8, blur_dissolve 0.7", "whip 0.35, zoom_in 0.4, cross_dissolve 0.5", 9., true),
        ("interview", [7.0, 4.0], [8., 0.3, 4., 0.2, 60., 0.4, 18., 0.6, 10., 0.2], 85., [4., 30.], 9.0, None, -20., 80., "cross_dissolve 0.8, dip_to_color 0.8", "", 1e9, false),
        ("product", [3.4, 1.4], [14., 0.4, 7., 0.4, 45., 0.6, 20., 0.85, 14., 0.35], 25., [2., 8.], 3.5, None, -12., 0., "blur_dissolve 0.7, defocus 0.7", "slide 0.45, zoom_in 0.45, push 0.45", 9., false),
    ];
    let said = |v: &[(String, f64)]| v.iter().map(|(k, s)| format!("{k} {s}")).collect::<Vec<_>>().join(", ");
    for (r, row) in Book::built_in().iter().zip(rows) {
        let c = r.cut.as_ref().unwrap();
        let acts: Vec<f64> = r.parts.iter().flat_map(|p| [p.share, p.energy]).collect();
        assert_eq!(r.id, row.0);
        assert_eq!(([c.slow, c.fast], &acts[..], c.talk, c.bites, c.hold), (row.1, &row.2[..], row.3, row.4, row.5), "{}", r.id);
        assert_eq!((c.own_sound, c.under, c.order, said(&c.between), said(&c.accents), c.every, c.ramps), (row.6, row.7, row.8, row.9.to_string(), row.10.to_string(), row.11, row.12), "{}", r.id);
    }
}

const GOOD: &str = "recipe: my-vlog\nname: My vlog\nabout: How I like it.\nneeds: footage\nlength: 60 (20 to 90)\nmood: calm  look: warm\n\nshots: 4 calm, 2 busy\nbetween parts: whip 0.4\npart: Hook  as opening  share 20  energy 0.6\npart: Day  as story  share 50\npart: Best  as climax  share 20\npart: Bye  as ending  share 10\n";

#[test]
fn a_damaged_file_is_named_with_its_line() {
    assert!(read(GOOD).is_ok());
    for (from, to, line, says) in [
        ("part: Day  as story  share 50", "part: Day  as story", 11, "'share' is missing after 'part: Day'."),
        ("whip 0.4", "wihp 0.4", 9, "There is no transition 'wihp'. The nearest are whip,"),
        ("mood: calm", "mood: clam", 6, "'mood' can be cinematic,"),
        ("look: warm", "look: teel-orange", 6, "There is no look 'teel-orange'. The nearest are teal-orange,"),
        ("4 calm, 2 busy", "4", 8, "'shots' looks like '6 calm, 2 busy'"),
        ("4 calm, 2 busy", "2 calm, 4 busy", 8, "Busy shots are shorter than calm ones"),
        ("name: My vlog", "nmae: My vlog", 2, "'nmae' is not known here. The nearest are name,"),
        ("share 50", "share lots", 11, "'share' needs a number, and this says 'lots'."),
        ("length: 60 (20 to 90)", "length: 60 (90 to 20)", 5, "'length' looks like"),
        ("needs: footage", "needs: money", 4, "A recipe can need footage,"),
        ("needs: footage", "just a sentence", 4, "A line needs a name and a colon"),
        ("part: Best  as climax  share 20\n", "", 10, "needs a part 'as climax'"),
        ("share 50", "share 50  cards statment", 11, "There is no card 'statment'. The nearest are statement,"),
        ("needs: footage", "template: news-reprot", 4, "There is no template 'news-reprot'. The nearest are news-report,"),
        ("needs: footage", "template: news-report  with: headlin", 4, "has no field 'headlin'. The nearest are headline,"),
        ("needs: footage", "name: Again", 4, "'name' stands in line 2 already."),
        ("recipe: my-vlog", "recipe: ../../vlog", 1, "The id '../../vlog'"),
    ] {
        let faults = read(&GOOD.replacen(from, to, 1)).expect_err(to);
        assert!(faults.iter().any(|f| f.line == line && f.text.contains(says)), "{to}: {faults:?}");
    }
}

#[test]
fn a_broken_file_leaves_the_others_alone() {
    let d = folder("broken");
    std::fs::write(d.join("my-vlog.recipe"), GOOD.replace("share 50", "")).unwrap();
    std::fs::write(d.join("good.recipe"), GOOD.replace("my-vlog", "good")).unwrap();
    std::fs::write(d.join("same.recipe"), GOOD.replace("my-vlog", "good")).unwrap();
    std::fs::write(d.join("noise.recipe"), [0xffu8, 0xfe, 0, 1]).unwrap();
    std::fs::write(d.join("large.recipe"), "x".repeat(70_000)).unwrap();
    std::fs::write(d.join("notes.txt"), "not a recipe").unwrap();
    let book = Book::with(&d);
    assert_eq!(book.broken.len(), 4, "{:?}", book.broken);
    assert!(book.broken.iter().any(|b| b.to_string() == "The recipe 'my-vlog' cannot be used. Line 11: 'share' is missing after 'part: Day'."), "{:?}", book.broken);
    assert!(book.get("good").is_some_and(|r| r.is_own()));
    assert_eq!(book.iter().count(), sources().len() + 1);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn an_own_file_is_used_in_place_of_a_built_in_one() {
    let d = folder("own");
    std::fs::write(d.join("a.recipe"), GOOD.replace("my-vlog", "music-video")).unwrap();
    let book = Book::with(&d);
    assert!(book.get("music_video").unwrap().is_own());
    assert_eq!(book.iter().filter(|r| same_id(&r.id, "music_video")).count(), 1);
    assert!(!Book::built_in().get("music_video").unwrap().is_own());
    assert_eq!(Book::with(&d.join("nowhere")).iter().count(), sources().len());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn shares_that_do_not_add_up_are_scaled_and_that_is_said() {
    let (r, notes) = read(&GOOD.replace("share 50", "share 100")).unwrap();
    assert!((r.parts.iter().map(|p| p.share).sum::<f64>() - 100.0).abs() < 1e-9);
    assert!((r.parts[1].share - 2.0 * 100.0 / 3.0).abs() < 1e-9 && (r.parts[0].share - 40.0 / 3.0).abs() < 1e-9);
    assert_eq!(notes, ["The shares of the parts add up to 150, so they were scaled to 100."]);
}

#[test]
fn words_for_the_ai_fill_their_blanks() {
    let v = |k: &str| (k == "file").then(|| "a.mp4".to_string());
    assert_eq!(fill("Make {n|3} from {file}.", v), "Make 3 from a.mp4.");
    assert_eq!(fill("An open { brace", v), "An open { brace");
}
