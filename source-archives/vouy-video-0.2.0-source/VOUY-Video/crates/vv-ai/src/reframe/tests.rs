use super::*;
use crate::check;

struct Scene {
    p: Project,
    seq: Id,
}

impl Scene {
    fn new() -> Scene {
        let mut p = Project::new("Test");
        let seq = p.active_sequence;
        if p.sequence(seq).unwrap().tracks_of(TrackKind::Video).count() == 0 {
            ops::apply(&mut p, &Command::AddTrack { sequence: seq, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap();
        }
        Scene { p, seq }
    }

    fn media(&mut self, w: u32, h: u32, cuts: &[f64]) -> Id {
        let id = self.p.new_id();
        let shots = cuts.windows(2).map(|c| Shot { start: c[0], end: c[1], focus: [0.5, 0.5], ..Default::default() }).collect();
        let info = MediaInfo { duration: 60.0, width: w, height: h, rate: Rate::new(25, 1), has_video: true, ..Default::default() };
        let analysis = (cuts.len() > 1).then(|| Arc::new(Analysis { shots, ..Default::default() }));
        let item = MediaItem {
            id,
            name: "film.mp4".into(),
            path: "/nowhere/film.mp4".into(),
            kind: MediaKind::Video,
            info,
            bin: None,
            tags: vec![],
            rating: 0,
            label: 0,
            proxy: None,
            transcript: None,
            analysis,
            credit: None,
            waiting: None,
            input: None,
            offset: 0.0,
            rights: None,
        };
        self.p.media.push(Arc::new(item));
        id
    }

    fn track(&self) -> Id {
        self.p.sequence(self.seq).unwrap().tracks_of(TrackKind::Video).next().unwrap().id
    }

    fn clip(&mut self, track: Id, content: Content, start: i64, duration: i64, edit: impl FnOnce(&mut edit::NewClip)) -> Id {
        let mut c = edit::NewClip::new(content, start);
        c.duration = Some(duration);
        edit(&mut c);
        ops::apply(&mut self.p, &Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite }).unwrap().first()
    }

    fn plan(&self, w: u32, h: u32, f: impl Fn(f64) -> Sight) -> (Plan, Project) {
        let eyes =
            |_: &MediaItem, span: [f64; 2], _: usize, _: usize| Ok((0..=((span[1] - span[0]) * 5.0) as usize).map(|i| f(span[0] + i as f64 / 5.0)).collect());
        let plan = plan_from(&self.p, self.seq, w, h, &eyes).unwrap();
        let after = check(&self.p, &plan).unwrap();
        (plan, after)
    }
}

fn sight(time: f64, x: f32) -> Sight {
    Sight { time, faces: vec![[x - 0.04, 0.3, 0.08, 0.16]], ..Default::default() }
}

/// Part of the media across that a clip shows at a frame.
fn shown(p: &Project, clip: &Clip, frame: f64) -> [f64; 2] {
    let s = p.sequence(p.active_sequence).unwrap();
    let Content::Media { media } = clip.content else { panic!() };
    let m = p.media(media).unwrap();
    let (w, h) = (s.settings.width as f64, s.settings.height as f64);
    let get = |k: &str| registry::TRANSFORM.value(&clip.transform, k, frame, 25.0);
    assert_eq!(get("fit").text(), "fill");
    let layer = m.info.width as f64 * (w / m.info.width as f64).max(h / m.info.height as f64) * get("scale").point()[0] / 100.0;
    let x = get("position").point()[0];
    [(-w / 2.0 - x) / layer + 0.5, (w / 2.0 - x) / layer + 0.5]
}

#[test]
fn keeps_faces_in_view_and_jumps_at_cuts() {
    let mut s = Scene::new();
    let rate = s.p.sequence(s.seq).unwrap().settings.rate;
    let media = s.media(1920, 1080, &[0.0, 12.0, 60.0]);
    let track = s.track();
    // Ten seconds that cross the cut after four.
    s.clip(track, Content::Media { media }, 0, rate.frames(10.0), |c| c.src_in = 8.0);
    let face = |t: f64| if t < 12.0 { 0.2 } else { 0.8 };
    let (plan, after) = s.plan(1080, 1920, |t| sight(t, face(t) as f32));
    assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
    assert_eq!(plan.title, "Make a tall copy, 9:16");
    let seq = after.sequence(after.active_sequence).unwrap();
    assert!(seq.id != s.seq && (seq.settings.width, seq.settings.height) == (1080, 1920));
    let clip = seq.clips().next().unwrap().1.clone();
    let cut = rate.frames(4.0);
    for f in (0..clip.duration).step_by(3).chain([cut - 1, cut]) {
        let [a, b] = shown(&after, &clip, f as f64);
        let x = face(8.0 + f as f64 / rate.fps());
        assert!((b - a - 0.316).abs() < 0.002 && a >= -1e-3 && b <= 1.001);
        assert!(x - 0.04 > a && x + 0.04 < b, "frame {f}: {a:.3} to {b:.3} without {x}");
    }
    // The original is untouched.
    assert_eq!(after.sequence(s.seq).unwrap(), s.p.sequence(s.seq).unwrap());
}

#[test]
fn puts_a_blurred_copy_behind_two_people() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    let id = s.clip(track, Content::Media { media }, 10, 100, |_| {});
    ops::apply(&mut s.p, &Command::UpdateTrack { id: track, patch: TrackPatch { locked: Some(true), ..Default::default() } }).unwrap();
    let (plan, after) = s.plan(1080, 1920, |time| Sight { time, faces: vec![[0.3, 0.3, 0.08, 0.15], [0.58, 0.3, 0.08, 0.15]], ..Default::default() });
    let seq = after.sequence(after.active_sequence).unwrap();
    let tracks: Vec<_> = seq.tracks_of(TrackKind::Video).collect();
    let old = s.p.sequence(s.seq).unwrap().tracks_of(TrackKind::Video).count();
    assert_eq!(tracks.len(), old + 1);
    assert!(tracks[0].name.ends_with("blurred") && tracks[1].locked);
    assert_eq!(tracks[0].role, Some(TrackRole::Picture));
    let (back, front) = (&tracks[0].clips[0], &tracks[1].clips[0]);
    assert_eq!((back.start, back.duration, back.effects[0].kind.as_str()), (10, 100, "gaussian_blur"));
    let [a, b] = shown(&after, front, 0.0);
    assert!(a < 0.29 && b > 0.67 && b - a < 0.6, "{a} {b}");
    assert!(plan.summary.contains("blurred") && front.id != id);
}

#[test]
fn keeps_titles_inside_and_own_movement() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    let zoom = s.clip(track, Content::Media { media }, 0, 100, |_| {});
    for (frame, v) in [(0, 100.0), (99, 150.0)] {
        ops::apply(&mut s.p, &Command::SetKey { clip: zoom, path: "transform.scale".into(), frame, value: [v, v].into(), ease: None }).unwrap();
    }
    let top = ops::apply(&mut s.p, &Command::AddTrack { sequence: s.seq, kind: TrackKind::Video, name: None, index: None, role: None }).unwrap().first();
    s.clip(top, Content::Generator { kind: "title".into() }, 0, 50, |c| {
        c.params.insert("text".into(), "A long title that filled the wide frame".into());
        c.transform.insert("position".into(), [480.0, -270.0].into());
    });
    let (_, after) = s.plan(1080, 1920, |t| sight(t, 0.5));
    let seq = after.sequence(after.active_sequence).unwrap();
    let old = s.p.sequence(s.seq).unwrap().settings.clone();
    let title = seq.clips().find(|c| matches!(c.1.content, Content::Generator { .. })).unwrap().1;
    let pos = title.transform["position"].value.point();
    assert_eq!(pos, [(480.0 * 1080.0 / old.width as f64).round(), (-270.0 * 1920.0 / old.height as f64).round()]);
    assert!(title.params["wrap"].value.num() <= 1080.0 * 0.9);
    let clip = seq.clips().find(|c| matches!(c.1.content, Content::Media { .. })).unwrap().1;
    let (a, b) = (shown(&after, clip, 0.0), shown(&after, clip, 99.0));
    assert!((a[1] - a[0]) / (b[1] - b[0]) > 1.45, "{a:?} {b:?}");
}

#[test]
fn a_slow_zoom_goes_on_and_the_subject_stays_in_the_picture() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    let id = s.clip(track, Content::Media { media }, 0, 100, |_| {});
    for (frame, v) in [(0, 100.0), (99, 106.0)] {
        ops::apply(&mut s.p, &Command::SetKey { clip: id, path: "transform.scale".into(), frame, value: [v, v].into(), ease: None }).unwrap();
    }
    let (_, after) = s.plan(1080, 1920, |t| sight(t, 0.85));
    let clip = after.sequence(after.active_sequence).unwrap().clips().next().unwrap().1;
    let [a, b] = [0.0, 99.0].map(|f| shown(&after, clip, f));
    assert!([a, b].iter().all(|r| r[0] < 0.84 && r[1] > 0.86 && r[1] < 1.001), "{a:?} {b:?}");
    let nearer = (a[1] - a[0]) / (b[1] - b[0]);
    assert!((nearer - 1.06).abs() < 0.01, "{nearer}");
}

#[test]
fn a_title_of_one_clip_stays_on_top_and_its_text_stays_inside() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    s.clip(track, Content::Media { media }, 0, 100, |_| {});
    let top = ops::apply(&mut s.p, &Command::AddTrack { sequence: s.seq, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }).unwrap().first();
    let mut text = edit::NewClip::new(Content::Generator { kind: "title".into() }, 0);
    text.duration = Some(50);
    text.params.insert("text".into(), "A long title that filled the wide frame".into());
    text.transform.insert("position".into(), [480.0, -270.0].into());
    let layers = vec![edit::TitleLayer { track: 0, clip: text }];
    let title = ops::apply(&mut s.p, &Command::AddTitle { track: top, start: 0, name: String::new(), layers, placement: Placement::Overwrite }).unwrap().first();
    let inner = s.p.title_of(s.p.find_clip(title).unwrap().2).unwrap().id;

    let (plan, after) = s.plan(1080, 1920, |t| sight(t, 0.5));
    let seq = after.sequence(after.active_sequence).unwrap();
    let old = s.p.sequence(s.seq).unwrap().settings.clone();
    let clip = seq.clips().find(|c| matches!(c.1.content, Content::Sequence { .. })).unwrap().1;
    assert!(clip.transform.get("fit").is_none(), "the title is not framed like a picture: {:?}", clip.transform);
    let layers = after.title_of(clip).unwrap();
    assert_ne!(layers.id, inner, "the copy has layers of its own");
    assert_eq!((layers.settings.width, layers.settings.height), (1080, 1920));
    let layer = layers.clips().next().unwrap().1;
    assert_eq!(layer.transform["position"].value.point(), [(480.0 * 1080.0 / old.width as f64).round(), (-270.0 * 1920.0 / old.height as f64).round()]);
    assert!(layer.params["wrap"].value.num() <= 1080.0 * 0.9);
    let before = s.p.sequence(inner).unwrap();
    assert_eq!((before.settings.width, before.clips().next().unwrap().1.transform["position"].value.point()), (old.width, [480.0, -270.0]), "the original is as it was");
    assert!(plan.steps.iter().any(|x| x.title.contains("Fit")), "{:?}", plan.steps.iter().map(|x| &x.title).collect::<Vec<_>>());
}

#[test]
fn works_without_files_and_refuses_nonsense() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    s.clip(track, Content::Media { media }, 0, 100, |_| {});
    let plan = super::plan(&s.p, s.seq, 1080, 1080).unwrap();
    let after = check(&s.p, &plan).unwrap();
    let [a, b] = shown(&after, after.sequence(after.active_sequence).unwrap().clips().next().unwrap().1, 0.0);
    assert!((a + b - 1.0).abs() < 1e-3);
    let now = s.p.sequence(s.seq).unwrap().settings.clone();
    assert!(
        super::plan(&s.p, s.seq, now.width, now.height).is_err() && super::plan(&s.p, 999_999, 1080, 1080).is_err() && super::plan(&s.p, s.seq, 0, 9).is_err()
    );
    // The same shape only gets another size.
    let half = super::plan(&s.p, s.seq, now.width / 2, now.height / 2).unwrap();
    assert_eq!(half.steps.len(), 1);
}

fn add_title(p: &mut Project, seq: Id, track: Id, asset: &str, fields: &[(&str, &str)], start: i64, frames: i64) -> Id {
    let fields: Vec<(String, String)> = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let layers = vv_library::title(asset, p, seq, frames, &fields).unwrap().into_iter().map(|l| edit::TitleLayer { track: l.track, clip: l.clip }).collect();
    let made = vv_library::made(asset, p, seq, frames, &fields).unwrap();
    let id = ops::apply(p, &Command::AddTitle { track, start, name: String::new(), layers, placement: Placement::Overwrite }).unwrap().first();
    ops::apply(p, &Command::UpdateClips { ids: vec![id], patch: Box::new(edit::ClipPatch { made: Some(Some(Arc::new(made))), ..Default::default() }) }).unwrap();
    id
}

/// What a sequence shows, without the numbers of its parts.
fn content(p: &Project, id: Id) -> String {
    let s = p.sequence(id).unwrap();
    let clips: Vec<String> = s
        .clips()
        .flat_map(|(_, c)| {
            let inner = p.title_of(c).map(|t| t.clips().map(|(_, c)| c.clone()).collect::<Vec<_>>()).unwrap_or_default();
            [c.clone()].into_iter().chain(inner).map(|c| format!("{} {} {:?} {:?} {:?}", c.start, c.duration, c.transform, c.params, c.made))
        })
        .collect();
    format!("{:?} {}", s.settings, clips.join("\n"))
}

#[test]
fn a_copy_of_a_copy_is_cut_from_the_main_film() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    s.clip(track, Content::Media { media }, 0, 100, |_| {});
    let top = ops::apply(&mut s.p, &Command::AddTrack { sequence: s.seq, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }).unwrap().first();
    add_title(&mut s.p, s.seq, top, "title/lower-third-clean", &[("name", "Maya Okafor"), ("role", "Marine biologist")], 0, 90);

    let direct = plan_using(&s.p, s.seq, 1080, 1080, &NoTools, &|_, _| true).unwrap();
    let direct = check(&s.p, &direct).unwrap();
    let tall = check(&s.p, &plan_using(&s.p, s.seq, 1080, 1920, &NoTools, &|_, _| true).unwrap()).unwrap();
    let copy = tall.active_sequence;
    let plan = plan_using(&tall, copy, 1080, 1080, &NoTools, &|_, _| true).unwrap();
    assert!(plan.warnings.iter().any(|w| w.starts_with("Cut from the main film")), "{:?}", plan.warnings);
    let both = check(&tall, &plan).unwrap();
    assert_eq!(content(&both, both.active_sequence), content(&direct, direct.active_sequence), "16:9 to 9:16 to 1:1 is 16:9 to 1:1");
    let origin = both.active().main.clone().unwrap();
    assert_eq!((origin.sequence, origin.differs), (s.seq, vec!["1:1".to_string()]));

    // The title is drawn for the new frame and nothing of it runs out.
    let title = tall.active().clips().find(|(_, c)| c.made.is_some()).unwrap().1;
    assert_eq!(title.made.as_ref().unwrap().size, [1080, 1920]);
    assert_eq!(misfits(&tall, copy), []);

    // Three shapes at once, one of them the film itself. The copies say when the main film moved on.
    let now = s.p.sequence(s.seq).unwrap().settings.clone();
    let three = plan_shapes(&tall, copy, &[[1080, 1920], [1080, 1080], [now.width, now.height]], &NoTools, &|_, _| true).unwrap();
    assert!(three.warnings.iter().any(|w| w.contains("16:9 already")), "{:?}", three.warnings);
    let mut all = check(&tall, &three).unwrap();
    let copies: Vec<Id> = all.sequences.iter().filter(|q| q.main.is_some()).map(|q| q.id).collect();
    assert_eq!(copies.len(), 3);
    assert!(copies.iter().all(|c| behind(&all, *c) == Some(false)));
    let clip = all.sequence(s.seq).unwrap().clips().next().unwrap().1.id;
    ops::apply(&mut all, &Command::SetParam { clip, path: "transform.opacity".into(), value: 50.0.into() }).unwrap();
    assert!(copies.iter().all(|c| behind(&all, *c) == Some(true)));
    assert_eq!(behind(&all, s.seq), None);
    assert!(plan_shapes(&tall, copy, &[[now.width, now.height]], &NoTools, &|_, _| true).unwrap_err().to_string().contains("main film"));
}

#[test]
fn a_title_without_a_design_stays_in_one_piece() {
    let mut s = Scene::new();
    let top = s.track();
    let layer = |kind: &str, track: usize, set: &[(&str, Value)], at: [f64; 2]| {
        let mut c = edit::NewClip::new(Content::Generator { kind: kind.into() }, 0);
        c.duration = Some(50);
        c.params.extend(set.iter().map(|(k, v)| (k.to_string(), v.clone().into())));
        c.transform.insert("position".into(), at.into());
        edit::TitleLayer { track, clip: c }
    };
    let layers = vec![
        layer("rectangle", 0, &[("size", [1920.0, 1080.0].into())], [0.0, 0.0]),
        layer("rectangle", 1, &[("size", [1400.0, 200.0].into())], [0.0, 300.0]),
        layer("title", 2, &[("text", "On its plate".into()), ("size", 90.0.into())], [-300.0, 300.0]),
    ];
    ops::apply(&mut s.p, &Command::AddTitle { track: top, start: 0, name: "Card".into(), layers, placement: Placement::Overwrite }).unwrap();
    let after = check(&s.p, &plan_from(&s.p, s.seq, 1080, 1920, &|_, _, _, _| Ok(vec![])).unwrap()).unwrap();
    let seq = after.active();
    let t = after.title_of(seq.clips().next().unwrap().1).unwrap();
    let mut c: Vec<&Arc<Clip>> = t.clips().map(|(_, c)| c).collect();
    c.sort_by_key(|c| c.id);
    assert_eq!(c[0].params["size"].value.point(), [1080.0, 1920.0], "the ground fills the frame");
    let (plate, words) = (c[1].transform["position"].value.point(), c[2].transform["position"].value.point());
    let k = c[1].transform["scale"].value.point()[0] / 100.0;
    assert_eq!(c[2].transform["scale"].value.point()[0] / 100.0, k);
    assert!(1400.0 * k <= 1080.0 && (plate[1] - words[1]).abs() < 0.1 && (plate[0] - words[0] - 300.0 * k).abs() < 0.1, "{plate:?} {words:?} {k}");
    assert_eq!(misfits(&after, after.active_sequence), []);
}

#[test]
fn a_headline_stands_above_two_people_and_not_on_them() {
    let mut s = Scene::new();
    let media = s.media(1920, 1080, &[]);
    let track = s.track();
    s.clip(track, Content::Media { media }, 0, 100, |_| {});
    let top = ops::apply(&mut s.p, &Command::AddTrack { sequence: s.seq, kind: TrackKind::Video, name: None, index: None, role: Some(TrackRole::Title) }).unwrap().first();
    add_title(&mut s.p, s.seq, top, "title/title-bold", &[("title", "Mornings"), ("subtitle", "A kettle")], 0, 90);
    let y = |faces: Vec<[f32; 4]>, h: u32| {
        let (_, after) = s.plan(1080, h, |time| Sight { time, faces: faces.clone(), ..Default::default() });
        assert_eq!(misfits(&after, after.active_sequence), []);
        let c = after.active().clips().find(|(_, c)| c.made.is_some()).unwrap().1.clone();
        c.transform.get("position").map_or(0.0, |p| p.value.point()[1])
    };
    let two = vec![[0.24, 0.3, 0.08, 0.15], [0.68, 0.3, 0.08, 0.15]];
    assert!(y(two.clone(), 1920) < -300.0);
    assert_eq!(y(vec![[0.4, 0.3, 0.08, 0.15]], 1920), 0.0, "a picture that fills the frame leaves no room above it");
}
