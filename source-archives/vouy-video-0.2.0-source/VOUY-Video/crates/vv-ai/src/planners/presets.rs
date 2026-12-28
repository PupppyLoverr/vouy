//! Library presets. `Toolbox::find` gives planners ids of titles, looks and motions; these functions turn an id into edits.
//! The engine sets them once. Without them planners use the smaller set that is built in here.

use std::sync::OnceLock;
use vv_core::edit::NewClip;
use vv_core::{Command, Id, ParamMap, Project};

/// Layers of a title: track counted up from the chosen one, and the clip.
pub type Layers = Vec<(usize, NewClip)>;

/// The matching functions of `vv_library`.
#[derive(Clone, Copy)]
pub struct Presets {
    /// Id, project, sequence, frames and field values.
    pub title: fn(&str, &Project, Id, i64, &[(String, String)]) -> Option<Layers>,
    /// Key, label and default of each text in a title.
    pub fields: fn(&str) -> Vec<(String, String, String)>,
    pub look: fn(&str) -> Option<Vec<(String, ParamMap)>>,
    pub motion: fn(&str, &Project, Id) -> Option<Vec<Command>>,
    pub transition: fn(&str) -> Option<(String, ParamMap, i64)>,
}

static PRESETS: OnceLock<Presets> = OnceLock::new();

/// Gives planners the presets of the library. Only the first call counts.
pub fn set_presets(p: Presets) {
    let _ = PRESETS.set(p);
}

pub(crate) fn presets() -> Option<&'static Presets> {
    PRESETS.get()
}
