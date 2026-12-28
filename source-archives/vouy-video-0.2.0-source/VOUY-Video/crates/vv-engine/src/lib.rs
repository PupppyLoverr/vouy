//! One open project with everything needed to edit, play, analyse and export it. The desktop app, the command line and
//! the MCP tools all use [`Session`], so they behave the same.

mod cache;
pub mod cameras;
mod claims;
pub mod consents;
mod control;
mod copies;
mod export;
pub mod heard;
mod holders;
mod jobs;
mod light;
mod long;
mod parts;
pub mod media;
mod missing;
pub mod moments;
mod playback;
mod same;
mod scrub;
mod session;
mod toolbox;
mod versions;

// The tests in here share their films with the ones in the folder `tests`.
#[cfg(test)]
extern crate self as vv_engine;

pub use claims::{Window, windows};
pub use control::Handed;
pub use export::{ExportJob, ExportRequest, ExportState, Held, More, Queue, chapters};
pub use jobs::{JobHandle, JobId, JobInfo, JobState};
pub use light::LIGHT_LIMIT;
pub use parts::Parts;
pub use long::Beside;
#[doc(hidden)]
pub use playback::Ear;
pub use playback::{Player, PlayerState};
pub use same::same_at;
pub use session::{Event, Folders, ImportOutcome, NewProject, OpenError, Seen, Session, Subscription};
pub use toolbox::write_wav;
pub use versions::{BYTES_KEPT, VERSIONS_KEPT, VersionInfo};

pub use vv_ai as ai;
pub use vv_audio as audio;
pub use vv_core as core;
pub use vv_frame as frame;
pub use vv_interchange as interchange;
pub use vv_library as library;
pub use vv_media as media_io;
pub use vv_render as render;
