//! The plan 'film': papers before the yes, a yes that belongs to one treatment, and a piece that is worked on alone.

use vv_core::edit::{ClipPatch, Edge};
use vv_core::control::{ASSISTANT, FILM_STAGES, Reach, StageState, WorkState};
use vv_core::editor::PERSON;
use vv_core::papers::*;
use vv_core::*;

const AI: &str = ASSISTANT;

struct Film {
    e: Editor,
    seq: Id,
    v: Id,
    clips: Vec<Id>,
    scenes: Vec<Id>,
}

/// Three scenes of 100 frames with one clip in each.
fn film(asks: Asks) -> Film {
    let mut e = Editor::new(Project::new("Harbour"));
    let s = e.project().active().clone();
    let v = s.tracks_of(TrackKind::Video).next().unwrap().id;
    let info = MediaInfo { duration: 600.0, width: 1920, height: 1080, has_video: true, ..Default::default() };
    let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
    let media = e.apply(Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
    let mut clips = vec![];
    let mut scenes = vec![];
    for i in 0..3 {
        let c = Command::AddMediaClip { media, video_track: Some(v), audio_track: None, start: i * 100, src_in: 0.0, src_out: Some(100.0 / s.settings.rate.fps()), placement: Placement::Overwrite };
        clips.push(e.apply(c).unwrap().created[0]);
    }
    for i in 0..3 {
        scenes.push(e.apply(Command::AddScene { sequence: s.id, start: i * 100, duration: 100, name: format!("Part {i}"), chapter: None }).unwrap().first());
    }
    e.control_mut().set_present(true);
    e.hand_over(AI, Part::Film, None, asks, "A film about the harbour.").unwrap();
    Film { e, seq: s.id, v, clips, scenes }
}

impl Film {
    fn by(&mut self, who: &str, c: Command) -> Result<Outcome, String> {
        self.e.set_author(who);
        let r = self.e.apply(c);
        self.e.set_author(PERSON);
        r.map_err(|e| e.to_string())
    }
    fn plan(&mut self) {
        let p = self.e.project().clone();
        self.e.control_mut().tell_film(AI, &p).unwrap();
    }
    fn done(&mut self) -> Result<bool, String> {
        let p = self.e.project().clone();
        self.e.control_mut().stage_done_in(AI, &p).map_err(|e| e.to_string())
    }
    fn treat(&mut self, who: &str, says: &str, seconds: f64) -> Result<Outcome, String> {
        let seen = self.e.project().papers.as_ref().map_or(0, |p| p.treatment.mark.rev);
        self.by(who, Command::treatment(TreatmentPatch { says: Some(says.into()), seconds: Some(seconds), ..Default::default() }, seen))
    }
    fn cut(&mut self, i: usize) -> Result<Outcome, String> {
        let name = format!("Named {}", self.e.steps_made());
        let id = self.clips[i];
        self.by(AI, Command::UpdateClips { ids: vec![id], patch: ClipPatch { name: Some(name), ..Default::default() }.into() })
    }
    fn question(&self) -> Option<control::Question> {
        self.e.control().view(self.e.project()).of(AI)?.question.clone()
    }
    fn yes(&mut self) -> bool {
        self.e.control_mut().approve(AI)
    }
}

#[test]
fn papers_pass_before_the_yes_and_cuts_do_not() {
    let mut f = film(Asks::StartAndEnd);
    assert!(f.treat(AI, "Boats.", 12.0).unwrap_err().contains("Tell your plan first"));
    f.plan();
    assert!(!f.done().unwrap());
    assert!(f.done().unwrap_err().contains("The treatment is not complete"));
    f.treat(AI, "Boats come home.", 12.0).unwrap();
    assert!(f.cut(0).unwrap_err().contains("has not agreed to the treatment yet"));
    assert!(f.e.control().job_of(AI).unwrap().state() == WorkState::Editing, "it works on its papers");
    assert!(!f.yes(), "nothing was asked yet");
    assert!(f.done().unwrap());
    let q = f.question().unwrap();
    assert!(q.gate && q.treatment.is_some() && q.text.contains("0:12") && q.text.contains("Boats come home."), "{q:?}");
    assert!(f.cut(0).is_err() && f.e.control().waits(AI));
    assert!(!f.e.control_mut().approve_question(AI, Some(q.id + 1)), "a yes to another question");
    assert!(f.e.control_mut().approve_question(AI, Some(q.id)));
    f.cut(0).unwrap();
}

#[test]
fn a_yes_belongs_to_one_treatment() {
    let mut f = film(Asks::StartAndEnd);
    f.plan();
    f.done().unwrap();
    f.treat(AI, "Boats.", 12.0).unwrap();
    f.done().unwrap();
    let first = f.question().unwrap().id;
    // The text is changed while the person reads it.
    f.treat(AI, "Boats.", 15.0).unwrap();
    assert!(!f.e.control_mut().approve_question(AI, Some(first)));
    assert!(f.yes());
    f.cut(0).unwrap();

    f.treat(AI, "Boats.", 30.0).unwrap();
    let q = f.question().unwrap();
    assert!(q.text.contains("0:15") && q.text.contains("0:30"), "{}", q.text);
    assert!(f.cut(1).is_err(), "a changed length closes it again");
    f.treat(AI, "Boats.", 15.0).unwrap();
    f.cut(1).unwrap();
    // A word on style is no other film, and the person needs no yes of their own.
    let seen = f.e.project().papers.as_ref().unwrap().treatment.mark.rev;
    f.by(AI, Command::treatment(TreatmentPatch { style: Some("Slow".into()), ..Default::default() }, seen)).unwrap();
    f.cut(1).unwrap();
    f.treat(PERSON, "Boats and gulls.", 20.0).unwrap();
    f.cut(1).unwrap();
    assert!(f.e.control_mut().take_messages(AI).iter().any(|m| m.contains("The person changed the treatment")));
    f.treat(AI, "Something else.", 20.0).unwrap();
    assert!(f.cut(1).is_err());

    // Taken back and handed back, it still waits.
    let p = f.e.project().clone();
    f.e.control_mut().take_back(AI, &p);
    f.e.control_mut().hand_back(AI, &p).unwrap();
    assert!(f.cut(1).unwrap_err().contains("has not agreed"));
}

#[test]
fn a_treatment_goes_back_and_is_asked_about_again() {
    let mut f = film(Asks::EveryStage);
    f.plan();
    assert!(f.done().unwrap(), "at every stage the first one asks too");
    assert!(f.question().unwrap().treatment.is_none());
    assert!(f.yes());
    assert!(f.cut(0).is_err(), "the yes to the first stage is no yes to a cut");
    f.treat(AI, "Boats.", 12.0).unwrap();
    f.done().unwrap();
    assert!(f.e.control_mut().send_back(AI, "Shorter, please."));
    assert!(f.e.control_mut().take_messages(AI).iter().any(|m| m.contains("Shorter, please.")));
    assert!(!f.e.control().waits(AI) && f.cut(0).is_err());
    f.treat(AI, "Boats.", 9.0).unwrap();
    assert!(f.done().unwrap() && f.yes());
    f.cut(0).unwrap();
}

#[test]
fn a_new_hand_over_goes_on_where_the_papers_stand() {
    let mut f = film(Asks::StartAndEnd);
    f.plan();
    f.done().unwrap();
    f.treat(AI, "Boats.", 12.0).unwrap();
    f.done().unwrap();
    f.yes();
    let run = |stage: u8| Run { stage, who: AI.into(), began: 1, stages: vec![StageEnd { stage: stage - 1, asked: true, treatment: Some(1), ..Default::default() }], ..Default::default() };
    f.e.set_run(run(4));
    let again = |f: &mut Film| {
        f.e.hand_over(AI, Part::Film, None, Asks::StartAndEnd, "").unwrap();
        f.plan();
    };
    again(&mut f);
    let stages = f.e.control().job_of(AI).unwrap().stages.clone();
    assert_eq!(stages.iter().filter(|s| s.state == StageState::Done).count(), 3);
    assert_eq!((stages[3].name.as_str(), stages[3].state), (FILM_STAGES[3].0, StageState::Now));
    f.cut(0).unwrap();

    // The film file says that the person was asked. That alone opens nothing.
    let mut other = film(Asks::StartAndEnd);
    other.treat(PERSON, "Boats.", 12.0).unwrap();
    other.e.set_run(run(4));
    other.plan();
    assert!(other.cut(0).is_err() && other.question().unwrap().treatment.is_some());
}

#[test]
fn a_stage_ends_only_with_its_papers() {
    let mut f = film(Asks::Never);
    f.plan();
    f.done().unwrap();
    f.treat(AI, "Boats.", 12.0).unwrap();
    f.done().unwrap();
    assert!(f.done().unwrap_err().contains("no scene cards"));
    let card = |f: &mut Film, patch: SceneCardPatch| {
        let seen = f.e.project().papers.as_ref().unwrap().newest();
        f.by(AI, Command::card(CardPatch::Scene(patch), seen)).unwrap().first()
    };
    let scenes = f.scenes.clone();
    let id = card(&mut f, SceneCardPatch { name: Some("Quay".into()), seconds: Some(5.0), scene: Some(Some(scenes[0])), ..Default::default() });
    assert!(f.done().unwrap_err().contains("0:05 long together"));
    card(&mut f, SceneCardPatch { id, seconds: Some(12.0), ..Default::default() });
    f.done().unwrap();
    assert!(f.done().unwrap_err().contains("'Quay' is not cut yet"));
    card(&mut f, SceneCardPatch { id, state: Some(SceneState::Cut), ..Default::default() });
    f.done().unwrap();
    f.done().unwrap();
    f.done().unwrap();
    assert!(f.e.control().job_of(AI).is_none(), "after the last stage the film is the person's again");
}

#[test]
fn one_scene_is_worked_on_alone() {
    for reach in [Reach::Window, Reach::Command, Reach::Nobody] {
        let mut f = film(Asks::Never);
        if reach == Reach::Nobody {
            f.e.control_mut().set_reach(Reach::Nobody);
        }
        let p = f.e.project().clone();
        f.e.control_mut().keep_within(AI, Some(Part::Scene { scene: f.scenes[1] }), Some(f.seq), &p).unwrap();
        f.cut(1).unwrap();
        let no = f.cut(2).unwrap_err();
        assert!(no.contains("You work on scene 2") && no.contains("nothing else may change"), "{no}");
        assert!(f.by(AI, Command::RenameProject { name: "Mine".into() }).is_err());
        assert!(f.treat(AI, "Other", 5.0).is_err());
        // It may get shorter, and what follows moves along.
        let c = f.by(AI, Command::Trim { id: f.clips[1], edge: Edge::End, to: 180, ripple: true, linked: true });
        c.unwrap();
        let s = f.e.project().sequence(f.seq).unwrap().clone();
        assert_eq!((s.scenes[1].duration, s.scenes[2].start, s.track(f.v).unwrap().clips.last().unwrap().start), (80, 180, 180));
        let p = f.e.project().clone();
        f.e.control_mut().keep_within(AI, None, None, &p).unwrap();
        f.cut(2).unwrap();
        // The person is never held.
        f.treat(PERSON, "Mine", 5.0).unwrap();
    }
}
