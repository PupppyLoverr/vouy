//! The stretch between In and Out as a file of its own in the footage. The export queue writes it, so
//! Export shows how far it is and the work goes on meanwhile.

use std::path::{Path, PathBuf};

use gpui::{App, Context, Global};
use vv_engine::{ExportJob, ExportRequest, ExportState};

use crate::state::{AppState, app};
use crate::ui::{Tone, toast};

/// The exports that come to the footage when they are done.
#[derive(Default)]
struct Coming(Vec<u64>);

impl Global for Coming {}

/// A name that no file has yet, in the folder of the project, or else where the program keeps what it makes.
fn path_for(project: Option<&Path>, data: &Path, name: &str, from: &str) -> PathBuf {
    let folder = project.and_then(Path::parent).map_or_else(|| data.join("stretches"), Path::to_path_buf);
    let clean = |s: &str| s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '-' }).collect::<String>();
    let stem = format!("{} {}", clean(name), clean(from));
    (1..).map(|n| folder.join(if n == 1 { format!("{stem}.mp4") } else { format!("{stem} {n}.mp4") })).find(|p| !p.exists()).unwrap_or_default()
}

pub fn run(cx: &mut App) {
    let made = {
        let s = app(cx).read(cx);
        let Some((from, to)) = s.marked() else { return };
        let q = s.sequence();
        let path = path_for(s.session.path().as_deref(), &s.session.folders().data, &q.name, &q.settings.rate.timecode(from));
        // Captions stay out of the picture, because the film still draws its own over it.
        let request = ExportRequest { sequence: q.id, path, settings: Default::default(), range: Some([from, to]), burn_captions: false, caption_files: vec![], loudness: None, overwrite: false };
        if let Some(d) = request.path.parent() {
            std::fs::create_dir_all(d).ok();
        }
        s.session.export(request)
    };
    match made {
        Ok(id) => {
            cx.default_global::<Coming>().0.push(id);
            toast(Tone::Info, "The stretch is written to a file. It comes to the footage when it is done.", cx);
        }
        Err(e) => toast(Tone::Bad, e, cx),
    }
}

/// An export has moved on.
pub fn follow(job: &ExportJob, state: &mut AppState, cx: &mut Context<AppState>) {
    if !job.state.is_over() || !cx.default_global::<Coming>().0.contains(&job.id) {
        return;
    }
    cx.global_mut::<Coming>().0.retain(|id| *id != job.id);
    match job.state {
        ExportState::Done => state.import(vec![job.request.path.clone()], None, |_, _, _| {}, cx),
        // The queue only speaks of failures once Export was opened.
        ExportState::Failed => toast(Tone::Bad, format!("The marked stretch was not saved. {}", job.error.as_deref().unwrap_or("Something went wrong.")), cx),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_gets_a_name_of_its_own() {
        let dir = std::env::temp_dir().join(format!("vv-stretch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let project = dir.join("film.vouy");
        let first = path_for(Some(&project), Path::new("/data"), "My: film", "00:01:02:03");
        assert_eq!(first, dir.join("My- film 00-01-02-03.mp4"));
        std::fs::write(&first, "").unwrap();
        assert_eq!(path_for(Some(&project), Path::new("/data"), "My: film", "00:01:02:03"), dir.join("My- film 00-01-02-03 2.mp4"));
        assert_eq!(path_for(None, Path::new("/data"), "A", "1").parent(), Some(Path::new("/data/stretches")));
        std::fs::remove_dir_all(&dir).ok();
    }
}
