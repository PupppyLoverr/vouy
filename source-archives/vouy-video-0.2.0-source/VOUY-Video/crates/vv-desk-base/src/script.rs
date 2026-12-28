//! Building a project step by step, for the samples, the templates and the demo.

use serde_json::Value as Json;
use vv_core::edit::{NewClip, Placement};
use vv_core::model::{Align, Content, SequenceSettings, TrackKind};
use vv_core::{Command, Id, ParamMap, Project, Rate};
use vv_engine::{NewProject, Session};

/// Settings of a clip written like the project file: `{"text": "Hello", "size": 90}`.
pub fn params(j: Json) -> ParamMap {
    serde_json::from_value(j).unwrap_or_default()
}

/// Commands for one sequence, with the ids they will get.
pub struct Script {
    pub project: Project,
    pub commands: Vec<Command>,
    pub sequence: Id,
}

impl Script {
    pub fn new(project: &Project) -> Self {
        Self { project: project.clone(), commands: vec![], sequence: project.active_sequence }
    }

    /// Adds a command and returns the ids it makes.
    pub fn run(&mut self, c: Command) -> Result<Vec<Id>, String> {
        let out = vv_core::ops::apply(&mut self.project, &c).map_err(|e| e.to_string())?;
        self.commands.push(c);
        Ok(out.created)
    }

    pub fn track(&mut self, kind: TrackKind, index: usize) -> Result<Id, String> {
        loop {
            if let Some(t) = self.project.active().tracks_of(kind).nth(index) {
                return Ok(t.id);
            }
            self.run(Command::AddTrack { sequence: self.sequence, kind, name: None, index: None, role: None })?;
        }
    }

    /// A drawn clip on the picture track `track`, counted from the bottom.
    pub fn draw(&mut self, track: usize, start: i64, duration: i64, kind: &str, look: Json, transform: Json) -> Result<Id, String> {
        let track = self.track(TrackKind::Video, track)?;
        let mut c = NewClip::new(Content::Generator { kind: kind.into() }, start);
        c.duration = Some(duration);
        c.params = params(look);
        c.transform = params(transform);
        Ok(self.run(Command::AddClip { track, clip: Box::new(c), placement: Placement::Overwrite })?[0])
    }

    /// A transition on the cut after the clip `left`.
    pub fn blend(&mut self, track: usize, left: Id, right: Id, kind: &str, duration: i64) -> Result<(), String> {
        let track = self.track(TrackKind::Video, track)?;
        self.run(Command::AddTransition {
            track,
            kind: kind.into(),
            left: Some(left),
            right: Some(right),
            duration,
            align: Align::Center,
            ease: None,
            params: ParamMap::new(),
        })
        .map(|_| ())
    }

    pub fn marker(&mut self, frame: i64, name: &str, color: u8) -> Result<(), String> {
        self.run(Command::AddMarker { sequence: self.sequence, frame, name: name.into(), note: String::new(), color, duration: 0 }).map(|_| ())
    }

    pub fn finish(self, session: &Session, label: &str) -> Result<(), String> {
        session.apply_all("user", label, self.commands).map(|_| ()).map_err(|e| e.to_string())
    }
}

pub fn begin(session: &Session, name: &str, width: u32, height: u32, rate: Rate) -> Script {
    session.create(NewProject { name: name.into(), settings: SequenceSettings { width, height, rate, ..Default::default() } });
    Script::new(&session.project())
}
