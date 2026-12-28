//! Plants faults in small films and checks that the watcher finds them, and that it leaves wanted things alone.

use std::sync::Arc;
use vv_core::{Clip, ColorMode, Content, Ease, Key, MediaInfo, MediaItem, MediaKind, Param, Project, Rate, SequenceSettings, Track, TrackKind};
use vv_frame::Frame;
use vv_render::watch::{self, Fault, Limits, Look, Report};
use vv_render::{Lut, Options, Renderer, Sources};

const FPS: u32 = 24;

/// Footage that is drawn: every item is another shot, and a bar walks through it so that every frame differs.
struct Drawn;

fn shot(w: usize, h: usize, n: i64, look: u64) -> Frame {
    // Every look has its own pattern of soft waves, so that no shot lies between two others.
    let wave = |t: f32| ((t.rem_euclid(1.0)) * 2.0 - 1.0).abs();
    let k = look as f32;
    Frame::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        // The bar moves one pixel a frame in a picture 160 wide.
        let bar = (x as i64 * 160 / w as i64 - n).rem_euclid(160) < 32;
        let l = if bar { 0.95 } else { 0.2 + 0.3 * wave(u * (1 + look % 3) as f32 + 0.37 * k) + 0.25 * wave(v * (1 + look % 2) as f32 + 0.61 * k) };
        [l, l, l, 1.0]
    })
}

impl Sources for Drawn {
    /// The path of an item says how its frames are counted. A source holds its last frame, as a decoder does.
    fn picture(&self, m: &MediaItem, seconds: f64, max: (usize, usize), _: ColorMode) -> Option<Arc<Frame>> {
        let last = ((m.info.duration * m.info.rate.fps()).round() as i64 - 1).max(0);
        let n = ((seconds * m.info.rate.fps() + 1e-6).floor() as i64).clamp(0, last);
        let k = (max.0 as f64 / m.info.width as f64).min(max.1 as f64 / m.info.height as f64).min(1.0);
        let (w, h) = ((m.info.width as f64 * k).round().max(1.0) as usize, (m.info.height as f64 * k).round().max(1.0) as usize);
        Some(Arc::new(match m.path.as_str() {
            "shot" => shot(w, h, n, m.id),
            // Two shots in one file. The second starts at frame 48.
            "joined" => shot(w, h, n, if n < 48 { m.id } else { m.id + 5 }),
            // Frame 46 comes twice.
            "stutter" => shot(w, h, if n >= 47 { n - 1 } else { n }, m.id),
            // Black bars above and below, nothing between.
            "bars" => Frame::from_fn(w, h, |_, y| if y * 8 < h || y * 8 >= h * 7 { [0.0, 0.0, 0.0, 1.0] } else { [0.0; 4] }),
            _ => return None,
        }))
    }

    fn lut(&self, _: &str) -> Option<Arc<Lut>> {
        None
    }
}

struct Film {
    p: Project,
    r: Renderer,
}

impl Film {
    fn new() -> Film {
        let settings = SequenceSettings { width: 320, height: 180, rate: Rate::new(FPS, 1), background: "#000000".into(), ..Default::default() };
        let mut p = Project::with_settings("test", settings);
        Arc::make_mut(&mut p.sequences[0]).tracks.clear();
        Film { p, r: Renderer::new(Arc::new(Drawn)) }
    }

    fn media(&mut self, path: &str, seconds: f64, fps: u32) -> Content {
        let id = self.p.new_id();
        let info = MediaInfo { duration: seconds, width: 320, height: 180, rate: Rate::new(fps, 1), has_video: true, has_alpha: path == "bars", ..Default::default() };
        self.p.media.push(Arc::new(MediaItem {
            id,
            name: path.into(),
            path: path.into(),
            kind: MediaKind::Video,
            info,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis: None,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        }));
        Content::Media { media: id }
    }

    /// A new track on top.
    fn track(&mut self, name: &str) -> &mut Film {
        let id = self.p.new_id();
        Arc::make_mut(&mut self.p.sequences[0]).tracks.push(Arc::new(Track::new(id, TrackKind::Video, name)));
        self
    }

    /// A clip on the top track. Without content it shows a shot of its own, long enough.
    fn clip(&mut self, name: &str, content: Option<Content>, start: i64, len: i64, f: impl FnOnce(&mut Clip)) -> &mut Film {
        let content = content.unwrap_or_else(|| self.media("shot", 600.0, FPS));
        let mut c = Clip::new(self.p.new_id(), name, content, start, len);
        f(&mut c);
        let s = Arc::make_mut(&mut self.p.sequences[0]);
        Arc::make_mut(s.tracks.last_mut().unwrap()).clips.push(Arc::new(c));
        self
    }

    fn shot(&mut self, name: &str, start: i64, len: i64) -> &mut Film {
        self.clip(name, None, start, len, |_| {})
    }

    fn watch(&self, limits: Limits) -> Report {
        let s = self.p.active();
        let scale = watch::scale(&s.settings);
        watch::film(&self.p, s.id, limits, &|f| self.r.render(&self.p, s.id, f, Options { scale, ..Default::default() }), &|_| true).unwrap()
    }

    fn faults(&self) -> Vec<Fault> {
        self.watch(Limits::default()).faults
    }
}

fn fade(c: &mut Clip, keys: &[(i64, f64)], ease: Ease) {
    let keys = keys.iter().map(|(t, v)| Key { t: *t, v: (*v).into(), ease }).collect();
    c.transform.insert("opacity".into(), Param { value: 100.0.into(), keys, expr: None, from: 0 });
}

#[test]
fn a_black_frame_between_two_shots_is_found_under_bars() {
    let mut f = Film::new();
    // The shots lie on two tracks in turn and bars lie over the whole film, so no track and no sum of tracks shows the hole.
    f.track("Shots A").shot("Sea", 0, 48).shot("Otters", 97, 48);
    f.track("Shots B").shot("Waves", 49, 48);
    let bars = f.media("bars", 600.0, FPS);
    f.track("Bars").clip("Bars", Some(bars), 0, 145, |_| {});
    let got = f.faults();
    assert_eq!(got.len(), 1, "{got:#?}");
    assert_eq!((got[0].kind, got[0].frame, got[0].frames, got[0].serious), ("black", 48, 1, true), "{got:#?}");
    assert!(got[0].message.contains("1 black frame at 0:02.000: 'Sea' ends 1 frame before 'Waves' starts."), "{}", got[0].message);
    // Closed, the film is clean.
    let mut f = Film::new();
    f.track("Shots A").shot("Sea", 0, 49).shot("Otters", 97, 48);
    f.track("Shots B").shot("Waves", 49, 48);
    assert_eq!(f.faults(), vec![]);
}

#[test]
fn a_hole_of_some_frames_is_serious_and_a_long_black_is_asked_about() {
    let mut f = Film::new();
    f.track("V").shot("One", 0, 40).shot("Two", 45, 40).shot("Three", 85 + 60, 40);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("black", 40, 5, true), ("black", 85, 60, true)], "{got:#?}");
    assert!(got[0].message.contains("5 black frames at 0:01.667: 'One' ends 5 frames before 'Two' starts."), "{}", got[0].message);
    assert!(got[1].message.contains("Nothing is on screen for 2.5 s at 0:03.542: 'Two' ends 60 frames before 'Three' starts."), "{}", got[1].message);
}

#[test]
fn fades_and_black_at_both_ends_are_meant() {
    for ease in [Ease::Linear, Ease::EaseInOut, Ease::EaseOut] {
        for len in [4, 12, 40] {
            let mut f = Film::new();
            f.track("V");
            // The film opens and ends on black, and fades through black in the middle. Once the black is one frame long.
            f.clip("One", None, 10, 60, |c| fade(c, &[(60 - len, 100.0), (60, 0.0)], ease));
            f.clip("Two", None, 80, 60, |c| fade(c, &[(0, 0.0), (len, 100.0), (60 - len, 100.0), (60, 0.0)], ease));
            f.clip("Three", None, 141, 60, |c| fade(c, &[(0, 0.0), (len, 100.0)], ease));
            f.clip("End", None, 230, 1, |c| fade(c, &[(0, 0.0)], Ease::Linear));
            assert_eq!(f.faults(), vec![], "{ease:?} over {len} frames");
        }
    }
}

#[test]
fn one_wrong_frame_at_a_cut_is_found() {
    // A clip that runs one frame into the next shot of its file.
    let mut f = Film::new();
    let joined = f.media("joined", 600.0, FPS);
    f.track("V").clip("Harbour", Some(joined.clone()), 0, 49, |_| {}).shot("Hill", 49, 48);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.serious)).collect::<Vec<_>>(), [("flash_frame", 48, true)], "{got:#?}");
    assert!(got[0].message.contains("last frame of 'Harbour'"), "{}", got[0].message);
    // A clip that starts one frame early, in the shot before.
    let mut f = Film::new();
    let joined = f.media("joined", 600.0, FPS);
    f.track("V").shot("Hill", 0, 49).clip("Harbour", Some(joined), 49, 48, |c| c.src_in = 47.0 / FPS as f64);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.serious)).collect::<Vec<_>>(), [("flash_frame", 49, true)], "{got:#?}");
    assert!(got[0].message.contains("first frame of 'Harbour'"), "{}", got[0].message);
    // A hole of one frame through which a plate below shows.
    let mut f = Film::new();
    f.track("Plate").shot("Plate", 0, 97);
    f.track("Shots").shot("Sea", 0, 48).shot("Waves", 49, 48);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.serious)).collect::<Vec<_>>(), [("flash_frame", 48, true)], "{got:#?}");
    assert!(got[0].message.contains("0:02.000 is unlike the frames before and after it: 'Sea' ends 1 frame before 'Waves' starts."), "{}", got[0].message);
    // Clean cuts between the same shots say nothing.
    let mut f = Film::new();
    f.track("V").shot("Hill", 0, 48).shot("Harbour", 48, 48).shot("Sea", 96, 48);
    assert_eq!(f.faults(), vec![]);
}

#[test]
fn a_pop_a_black_card_and_a_short_clip_are_meant() {
    // The last frame of a clip jumps to another size: someone set keys for that.
    let pop = |c: &mut Clip| {
        let keys = [(0, 100.0), (46, 100.0), (47, 220.0)].map(|(t, v)| Key { t, v: [v, v].into(), ease: Ease::Linear }).to_vec();
        c.transform.insert("scale".into(), Param { value: [100.0, 100.0].into(), keys, expr: None, from: 0 });
    };
    let mut f = Film::new();
    f.track("V").clip("Pop", None, 0, 48, pop).shot("Hill", 48, 48);
    assert_eq!(f.faults(), vec![]);
    // The same jump without keys comes from the footage, see `one_wrong_frame_at_a_cut_is_found`.
    // A black card of ten frames is drawn by a clip, so it is asked about and not called a hole.
    let mut f = Film::new();
    f.track("V").shot("One", 0, 40).clip("Black", Some(Content::Generator { kind: "solid".into() }), 40, 10, |c| drop(c.params.insert("color".into(), "#000000".into()))).shot("Two", 50, 40);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("black", 40, 10, false)], "{got:#?}");
    assert!(got[0].message.contains("drawn by 'Black'"), "{}", got[0].message);
    // A white flash of two frames is a clip of its own.
    let mut f = Film::new();
    f.track("V").shot("One", 0, 40).shot("Two", 40, 40);
    f.track("Accents").clip("Flash", Some(Content::Generator { kind: "solid".into() }), 40, 1, |c| drop(c.params.insert("color".into(), "#ffffff".into())));
    assert_eq!(f.faults(), vec![]);
    // So is a strobe: clips of two frames with holes of two.
    let mut f = Film::new();
    f.track("V").shot("One", 0, 80);
    f.track("Accents");
    for i in 0..4 {
        f.clip("Two frames", Some(Content::Generator { kind: "solid".into() }), 30 + i * 4, 2, |c| drop(c.params.insert("color".into(), "#ffffff".into())));
    }
    assert_eq!(f.faults(), vec![]);
}

#[test]
fn a_frame_shown_twice_at_a_cut_is_found() {
    let mut f = Film::new();
    let stutter = f.media("stutter", 600.0, FPS);
    f.track("V").clip("Run", Some(stutter), 0, 48, |_| {}).shot("Hill", 48, 48);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.serious)).collect::<Vec<_>>(), [("repeated_frame", 47, true)], "{got:#?}");
    assert!(got[0].message.contains("last frame of 'Run' before the cut at 0:02.000 is shown twice"), "{}", got[0].message);
    // After the cut.
    let mut f = Film::new();
    let stutter = f.media("stutter", 600.0, FPS);
    f.track("V").shot("Hill", 0, 48).clip("Run", Some(stutter), 48, 48, |c| c.src_in = 46.0 / FPS as f64);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame)).collect::<Vec<_>>(), [("repeated_frame", 48)], "{got:#?}");
    // Footage with half the frames a second and slow motion show every frame twice, and that is meant. So it is inside a nested
    // sequence.
    let mut f = Film::new();
    let slow = f.media("shot", 600.0, FPS / 2);
    f.track("V").clip("Twelve", Some(slow), 0, 48, |_| {}).clip("Slow", None, 48, 48, |c| c.speed.rate = 0.5).shot("Hill", 96, 48);
    assert_eq!(f.faults(), vec![]);
    let settings = f.p.active().settings.clone();
    let mut outer = f.p.blank_sequence("Outer", settings);
    let (nest, id) = (Content::Sequence { sequence: f.p.active_sequence }, f.p.new_id());
    Arc::make_mut(&mut outer.tracks[0]).clips.push(Arc::new(Clip::new(id, "Nest", nest, 0, 144)));
    f.p.active_sequence = outer.id;
    f.p.sequences.push(Arc::new(outer));
    assert_eq!(f.faults(), vec![]);
    // The doubled frame of the first film is found through a nest as well.
    let mut f = Film::new();
    let stutter = f.media("stutter", 600.0, FPS);
    f.track("V").clip("Run", Some(stutter), 0, 48, |_| {}).shot("Hill", 48, 48);
    let settings = f.p.active().settings.clone();
    let mut outer = f.p.blank_sequence("Outer", settings);
    let (nest, id) = (Content::Sequence { sequence: f.p.active_sequence }, f.p.new_id());
    Arc::make_mut(&mut outer.tracks[0]).clips.push(Arc::new(Clip::new(id, "Nest", nest, 0, 96)));
    f.p.active_sequence = outer.id;
    f.p.sequences.push(Arc::new(outer));
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.serious)).collect::<Vec<_>>(), [("repeated_frame", 47, true)], "{got:#?}");
}

#[test]
fn footage_that_runs_out_before_its_clip_stands_still() {
    let mut f = Film::new();
    let short = f.media("shot", 1.0, FPS);
    f.track("V").clip("Short", Some(short), 0, 36, |_| {}).shot("Hill", 36, 48);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("frozen", 23, 13, true)], "{got:#?}");
    assert!(got[0].message.contains("'Short' stands still for its last 13 frames at 0:00.958: its source is over"), "{}", got[0].message);
    // A shot that is long enough and holds still by itself is footage, not a fault.
    let mut f = Film::new();
    let still = f.media("shot", 1.0, FPS);
    f.track("V").clip("Still", Some(still), 0, 36, |c| c.speed.freeze = true).shot("Hill", 36, 48);
    assert_eq!(f.faults(), vec![]);
}

#[test]
fn a_small_gap_on_a_track_is_named_even_when_covered() {
    let mut f = Film::new();
    f.track("Shots").shot("Sea", 0, 48).shot("Waves", 50, 46);
    f.track("Cover").shot("Cover", 0, 96);
    let got = f.faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("gap", 48, 2, false)], "{got:#?}");
    assert!(got[0].message.contains("'Sea' and 'Waves' on track 'Shots' leave 2 empty frames"), "{}", got[0].message);
}

#[test]
fn cuts_inside_a_nested_sequence_are_looked_at() {
    let mut f = Film::new();
    let settings = f.p.active().settings.clone();
    let mut inner = f.p.blank_sequence("Inner", settings);
    let (a, b) = (f.media("shot", 600.0, FPS), f.media("shot", 600.0, FPS));
    let (one, two) = (f.p.new_id(), f.p.new_id());
    Arc::make_mut(&mut inner.tracks[0]).clips.extend([Arc::new(Clip::new(one, "Near", a, 0, 31)), Arc::new(Clip::new(two, "Far", b, 32, 60))]);
    let nested = Content::Sequence { sequence: inner.id };
    f.p.sequences.push(Arc::new(inner));
    // The hole lies at frame 31 of the inner sequence. The outer clip starts 7 frames into it, at frame 100.
    f.track("V").shot("Before", 0, 100).clip("Nest", Some(nested), 100, 80, |c| c.src_in = 7.0 / FPS as f64);
    let r = f.watch(Limits { step: 20.0, ..Default::default() });
    assert_eq!(r.faults.iter().map(|g| (g.kind, g.frame, g.frames)).collect::<Vec<_>>(), [("black", 124, 1)], "{:#?}", r.faults);
    assert!(r.faults[0].message.contains("inside 'Nest', 'Near' ends 1 frame before 'Far' starts."), "{}", r.faults[0].message);
    assert_eq!((r.cuts, r.cuts_in_film), (3, 3));
}

/// Two shots in a sequence of their own, and a film that plays it from frame 100 on.
fn nest(first: &str, frames: i64, second: i64, play: impl FnOnce(&mut Clip)) -> Film {
    let mut f = Film::new();
    let settings = f.p.active().settings.clone();
    let mut inner = f.p.blank_sequence("Inner", settings);
    let (a, b) = (f.media(first, 600.0, FPS), f.media("shot", 600.0, FPS));
    let (one, two) = (f.p.new_id(), f.p.new_id());
    Arc::make_mut(&mut inner.tracks[0]).clips.extend([Arc::new(Clip::new(one, "Near", a, 0, frames)), Arc::new(Clip::new(two, "Far", b, second, 160 - second))]);
    let nested = Content::Sequence { sequence: inner.id };
    f.p.sequences.push(Arc::new(inner));
    f.track("V").shot("Before", 0, 100).clip("Nest", Some(nested), 100, 80, play).shot("After", 180, 40);
    f
}

/// One second into the sequence.
fn begin(c: &mut Clip, play: &dyn Fn(&mut Clip)) {
    c.src_in = 1.0;
    play(c);
}

fn speeds() -> Vec<(&'static str, Box<dyn Fn(&mut Clip)>)> {
    let ramp = |c: &mut Clip| {
        let keys = [(0, 0.5), (79, 1.6)].map(|(t, v)| Key { t, v: v.into(), ease: Ease::Linear }).to_vec();
        c.speed.ramp = Some(Param { value: 1.0.into(), keys, expr: None, from: 0 });
    };
    vec![
        ("half", Box::new(|c| c.speed.rate = 0.5)),
        ("four fifths", Box::new(|c| c.speed.rate = 0.8)),
        ("a quarter faster", Box::new(|c| c.speed.rate = 1.25)),
        ("backwards", Box::new(|c| c.speed.reverse = true)),
        ("backwards and slow", Box::new(|c| (c.speed.reverse, c.speed.rate) = (true, 0.8))),
        ("speeding up", Box::new(ramp)),
        ("mixed frames", Box::new(|c| (c.speed.rate, c.speed.fill) = (0.5, vv_core::FrameFill::Blend))),
    ]
}

#[test]
fn a_hole_in_a_sequence_is_found_at_any_speed_and_backwards() {
    for (name, play) in speeds() {
        let f = nest("shot", 31, 32, |c| begin(c, &play));
        let s = f.p.active();
        let scale = watch::scale(&s.settings);
        let black: Vec<i64> = (100..180).filter(|i| Look::of(&f.r.render(&f.p, s.id, *i, Options { scale, ..Default::default() })).black()).collect();
        assert!(!black.is_empty(), "{name}: the hole is not on screen, so this tests nothing");
        // Looks away from cuts are too far apart to find it by chance.
        let r = f.watch(Limits { step: 20.0, ..Default::default() });
        assert_eq!(r.faults.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("black", black[0], black.len() as i64, true)], "{name}: {:#?}", r.faults);
        assert!(r.faults[0].message.contains("inside 'Nest', 'Near' ends 1 frame before 'Far' starts."), "{name}: {}", r.faults[0].message);
        assert_eq!((r.cuts, r.cuts_in_film), (4, 4), "{name}");
        // The same sequence without the hole is clean.
        let r = nest("shot", 32, 32, |c| begin(c, &play)).watch(Limits { step: 20.0, ..Default::default() });
        assert_eq!((r.faults, r.cuts_in_film), (vec![], 3), "{name}");
    }
}

#[test]
fn a_wrong_frame_in_a_sequence_is_found_at_any_speed_and_backwards() {
    // The first shot runs one frame into the next shot of its file.
    for (name, play) in speeds().into_iter().filter(|s| s.0 != "mixed frames") {
        let f = nest("joined", 49, 49, |c| begin(c, &play));
        // How long the wrong frame is on screen. Played faster, it may not be shown at all.
        let clip = f.p.active().clips().map(|(_, c)| c.clone()).find(|c| c.name == "Nest").unwrap();
        let map = clip.time_map(f.p.active().settings.rate);
        let on = (0..80).filter(|i| (map.at(*i as f64) * FPS as f64 + 0.02).floor() == 48.0).count() as i64;
        let want: Vec<_> = (on > 0).then_some(("flash_frame", true, on)).into_iter().collect();
        let got = f.faults();
        assert_eq!(got.iter().map(|g| (g.kind, g.serious, g.frames)).collect::<Vec<_>>(), want, "{name}: {got:#?}");
        assert!(nest("joined", 48, 48, |c| begin(c, &play)).faults().is_empty(), "{name}");
    }
    let got = nest("joined", 49, 49, |c| begin(c, &|c| c.speed.rate = 0.5)).faults();
    assert_eq!((got[0].frame, got[0].frames), (148, 2), "{got:#?}");
}

#[test]
fn a_hole_that_shows_a_grey_background_is_found_between_a_dark_and_a_bright_shot() {
    let solid = |color: &str| {
        let color = color.to_string();
        move |c: &mut Clip| drop(c.params.insert("color".into(), color.as_str().into()))
    };
    let drawn = || Some(Content::Generator { kind: "solid".into() });
    let film = |hole: i64| {
        let mut f = Film::new();
        Arc::make_mut(&mut f.p.sequences[0]).settings.background = "#787878".into();
        // The shots lie on two tracks in turn, under bars.
        f.track("A").clip("Cave", drawn(), 0, 48, solid("#282828")).clip("Cellar", drawn(), 97, 48, solid("#303030"));
        f.track("B").clip("Snow", drawn(), 48 + hole, 49 - hole, solid("#e8e8e8"));
        let bars = f.media("bars", 600.0, FPS);
        f.track("Bars").clip("Bars", Some(bars), 0, 145, |_| {});
        f
    };
    assert_eq!(film(0).faults(), vec![]);
    let got = film(1).faults();
    assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("flash_frame", 48, 1, true)], "{got:#?}");
    assert!(got[0].message.contains("0:02.000 is unlike the frames before and after it: 'Cave' ends 1 frame before 'Snow' starts."), "{}", got[0].message);
    for n in [2, 3] {
        let got = film(n).faults();
        assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.frames, g.serious)).collect::<Vec<_>>(), [("gap", 48, n, true)], "{got:#?}");
        assert!(got[0].message.contains(&format!("{n} frames at 0:02.000 show the background: 'Cave' ends {n} frames before 'Snow' starts.")), "{}", got[0].message);
    }
    // A title that leaves two frames before a cut opens nothing.
    let mut f = Film::new();
    f.track("V").shot("Sea", 0, 48).shot("Waves", 48, 48);
    f.track("Titles").clip("Light", Some(Content::Generator { kind: "title".into() }), 10, 36, |c| {
        c.params.insert("text".into(), "LIGHT".into());
        c.params.insert("size".into(), 120.0.into());
    });
    assert_eq!(f.faults(), vec![]);
}

#[test]
fn a_long_film_stays_within_its_frames_and_says_what_was_left_out() {
    let mut f = Film::new();
    f.track("V");
    let shots: Vec<Content> = (0..4).map(|_| f.media("shot", 6000.0, FPS)).collect();
    for i in 0..600 {
        f.clip("Shot", Some(shots[i % 4].clone()), i as i64 * 24, 24, |c| c.src_in = i as f64);
    }
    let r = f.watch(Limits { frames: 400, step: 1.0 });
    assert!(r.frames <= 400, "{}", r.frames);
    assert_eq!(r.cuts_in_film, 599);
    assert!(r.cuts >= 40 && r.cuts <= 60, "{}", r.cuts);
    assert!(r.step > 5.0, "{}", r.step);
    assert_eq!(r.faults, vec![]);
    // With room for every cut all are looked at.
    let r = f.watch(Limits { frames: 6000, step: 1.0 });
    assert_eq!((r.cuts, r.step), (599, 1.0));
    assert!(r.frames <= 599 * 6 + 2, "{}", r.frames);
}

#[test]
fn black_is_told_from_dark_pictures() {
    let flat = |v: f32| Look::of(&Frame::filled(160, 90, [v, v, v, 1.0]));
    assert!(flat(0.0).black() && flat(0.008).black());
    // A grade can lift black to a flat dark grey.
    assert!(flat(0.05).black());
    assert!(!flat(0.2).black());
    // A night sky with a moon is a picture.
    let night = Frame::from_fn(160, 90, |x, y| if (x as i32 - 120).pow(2) + (y as i32 - 20).pow(2) < 36 { [0.8, 0.8, 0.7, 1.0] } else { [0.004, 0.004, 0.008, 1.0] });
    assert!(!Look::of(&night).black());
    let dusk = Frame::from_fn(160, 90, |_, y| {
        let v = 0.01 + 0.06 * y as f32 / 90.0;
        [v, v, v, 1.0]
    });
    assert!(!Look::of(&dusk).black());
}

/// Coarse things of many colours, seen through a camera that stands `(x, y)` away from its place. Every look is another place.
fn place(w: usize, h: usize, look: u64, x0: f32, y0: f32) -> Frame {
    let dice = |a: i64, b: i64, k: u64| {
        let n = (a.wrapping_mul(73_856_093) ^ b.wrapping_mul(19_349_663) ^ (look * 31 + k).wrapping_mul(83_492_791) as i64) as u64;
        (n.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / (1u64 << 24) as f32
    };
    Frame::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32 * 7.0 + x0, y as f32 / h as f32 * 4.0 + y0);
        let (a, b) = (u.floor() as i64, v.floor() as i64);
        [0.1 + 0.8 * dice(a, b, 0), 0.1 + 0.8 * dice(a, b, 1), 0.1 + 0.8 * dice(a, b, 2), 1.0]
    })
}

/// What a film of two clips says, whose first frames and last frames are drawn by `at`: clip, frame of the clip.
fn drawn_film(at: impl Fn(bool, i64) -> Frame + Sync) -> Vec<Fault> {
    let mut f = Film::new();
    f.track("V").shot("Fight", 0, 48).shot("Harbour", 48, 48);
    let id = f.p.active_sequence;
    watch::film(&f.p, id, Limits::default(), &|n| if n < 48 { at(true, n) } else { at(false, n - 48) }, &|_| true).unwrap().faults.into_iter().filter(|f| f.kind == "flash_frame").collect()
}

#[test]
fn a_shaken_camera_at_a_cut_is_no_wrong_frame() {
    // Footage of 24 frames in a film of 30: every fifth frame is shown twice, and the camera jumps between the others.
    let shake = |n: i64| {
        let k = n * 4 / 5;
        ([0.0, 0.6, -0.3, 0.9, 0.2, -0.7, 0.5][k.rem_euclid(7) as usize], [0.0, -0.3, 0.4, 0.1, -0.5][k.rem_euclid(5) as usize])
    };
    for shift in 0..5 {
        let film = |first: bool, n: i64| {
            let (x, y) = shake(n + shift);
            place(160, 90, first as u64, x, y)
        };
        assert_eq!(drawn_film(film), vec![], "{shift}");
        // Grain over the film, so that a frame shown twice is not quite the same.
        let grain = |first: bool, n: i64| {
            let f = film(first, n);
            Frame::from_fn(160, 90, |x, y| {
                let g = (((x as u64 * 7919 + y as u64 * 104_729 + (n + 60) as u64 * 1_299_709 + first as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) % 1000) as f32 / 1000.0 - 0.5;
                let c = f.at(x, y);
                [c[0] + 0.16 * g, c[1] + 0.16 * g, c[2] + 0.16 * g, c[3]]
            })
        };
        assert_eq!(drawn_film(grain), vec![], "{shift} with grain");
    }
    // It rests, and moves in its last frame.
    let film = |first: bool, n: i64| place(160, 90, first as u64, if first && n == 47 { 0.7 } else { 0.0 }, 0.0);
    assert_eq!(drawn_film(film), vec![]);
    // The same with a frame of a third shot at the end of the first, and at the start of the second. That is a wrong frame, however the
    // camera shakes.
    for (stray, frame) in [((true, 47), 47), ((false, 0), 48)] {
        for shift in 0..5 {
            let film = |first: bool, n: i64| {
                let (x, y) = if (first, n) == stray || shift == 4 { (0.0, 0.0) } else { let s = shake(n + shift); (s.0 * 0.12, s.1 * 0.12) };
                place(160, 90, if (first, n) == stray { 7 } else { first as u64 }, x, y)
            };
            let got = drawn_film(film);
            assert_eq!(got.iter().map(|g| (g.kind, g.frame, g.serious)).collect::<Vec<_>>(), [("flash_frame", frame, true)], "{shift}: {got:#?}");
        }
    }
}

#[test]
fn a_missing_shot_is_serious_unless_it_is_marked() {
    let film = |frames: i64, mark: Option<&str>| {
        let mut f = Film::new();
        f.track("V").shot("One", 0, 48).shot("Two", 48 + frames, 48);
        if let Some(name) = mark {
            let id = f.p.new_id();
            Arc::make_mut(&mut f.p.sequences[0]).markers.push(vv_core::model::Marker { id, frame: 50, duration: 0, name: name.into(), note: String::new(), color: 0 });
        }
        let got = f.faults();
        assert_eq!(got.len(), 1, "{got:#?}");
        (got[0].kind, got[0].serious)
    };
    assert_eq!(film(48, None), ("black", true));
    assert_eq!(film(47, None), ("black", false));
    assert_eq!(film(48, Some("Black before the storm")), ("black", false));
    assert_eq!(film(48, Some("Chapter 2")), ("black", true));
}

#[test]
fn bars_are_measured_and_dark_pictures_are_not_bars() {
    let boxed = |x: usize, y: usize| {
        let inner = place(160, 90, 3, 0.0, 0.0);
        Frame::from_fn(160, 90, |a, b| if a < x || a >= 160 - x || b < y || b >= 90 - y { [0.01, 0.01, 0.01, 1.0] } else { inner.at(a, b) })
    };
    let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.012);
    for (x, y) in [(0, 0), (20, 0), (0, 11), (12, 9)] {
        let got = watch::pairs(watch::bars(&boxed(x, y)));
        assert!(near(got, [y as f32 / 90.0, x as f32 / 160.0]), "{x} {y}: {got:?}");
    }
    // Dark on one side only, and a frame that is black all over.
    let night = Frame::from_fn(160, 90, |a, b| if b < 30 { [0.0, 0.0, 0.0, 1.0] } else { place(160, 90, 3, 0.0, 0.0).at(a, b) });
    assert_eq!(watch::pairs(watch::bars(&night)), [0.0; 2]);
    assert_eq!(watch::bars(&Frame::filled(160, 90, [0.0, 0.0, 0.0, 1.0])), [0.0; 4]);
}

#[test]
fn pale_words_on_a_bright_picture_are_told_from_words_that_stand_out() {
    // Strokes of six pixels stand in for letters.
    let ink = |x: usize, y: usize| (30..60).contains(&y) && (20..220).contains(&x) && x % 16 < 6;
    let words = |c: f32| Frame::from_fn(240, 90, |x, y| if ink(x, y) { [c, c, c, 1.0] } else { [0.0; 4] });
    let film = |c: f32, ground: &(dyn Fn(usize) -> f32 + Sync)| Frame::from_fn(240, 90, |x, y| if ink(x, y) { [c, c, c, 1.0] } else { let g = ground(x); [g, g, g, 1.0] });
    let judge = |c: f32, ground: &(dyn Fn(usize) -> f32 + Sync)| watch::stands_out(&film(c, ground), &words(c), None, [c; 3]).unwrap();
    let sky = judge(1.0, &|_| 0.88);
    assert!(sky.lost > 0.9 && sky.contrast < 1.5 && sky.pale, "{sky:?}");
    let night = judge(0.15, &|_| 0.05);
    assert!(night.lost > 0.9 && !night.pale, "{night:?}");
    for ground in [0.0, 0.3, 0.6] {
        assert_eq!(judge(1.0, &|_| ground).lost, 0.0, "{ground}");
    }
    // Red on a grey of the same lightness.
    let red = Frame::from_fn(240, 90, |x, y| if ink(x, y) { [0.9, 0.2, 0.1, 1.0] } else { [0.5, 0.5, 0.5, 1.0] });
    let only = Frame::from_fn(240, 90, |x, y| if ink(x, y) { [0.9, 0.2, 0.1, 1.0] } else { [0.0; 4] });
    assert_eq!(watch::stands_out(&red, &only, None, [0.9, 0.2, 0.1]).unwrap().lost, 0.0);
    // Painted in another colour the film looks the same: the words lie behind something.
    let hidden = film(1.0, &|_| 0.88);
    assert_eq!(watch::stands_out(&hidden, &words(1.0), Some(&hidden), [1.0; 3]), None);
    assert!(watch::stands_out(&hidden, &words(1.0), Some(&film(0.0, &|_| 0.88)), [1.0; 3]).unwrap().lost > 0.9);
    // Half on the sky and half on a hill.
    let half = judge(1.0, &|x| if x < 120 { 0.9 } else { 0.2 });
    assert!((0.35..0.65).contains(&half.lost), "{half:?}");
}

/// A shot ends over a whole picture and a shape or words come in on that picture some frames later. No frame is empty.
#[test]
fn words_that_wait_a_moment_over_a_whole_picture_are_no_gap() {
    let shape = || Some(Content::Generator { kind: "rectangle".into() });
    let film = |first: bool, scale: f64| {
        let mut f = Film::new();
        let from = if first { 0 } else { 48 };
        f.track("Under").clip("Under", None, from, 96 - from, |c| {
            if scale != 100.0 {
                c.transform.insert("scale".into(), vv_core::Value::Vec(vec![scale, scale]).into());
            }
        });
        f.track("Over");
        if first { f.clip("Words", shape(), 0, 45, |_| {}).shot("Sea", 48, 48) } else { f.shot("Sea", 0, 48).clip("Words", shape(), 51, 45, |_| {}) };
        f.faults()
    };
    assert_eq!(film(false, 100.0), vec![]);
    assert_eq!(film(true, 100.0), vec![]);
    // A small picture leaves the rest of the frame empty.
    assert!(film(false, 40.0).iter().any(|g| g.serious && g.frame == 48 && g.frames == 3), "{:#?}", film(false, 40.0));
}
