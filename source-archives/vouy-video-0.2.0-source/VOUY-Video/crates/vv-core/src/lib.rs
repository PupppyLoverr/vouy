//! The V-O-U-Y VIDEO project model and editing operations. No media, no drawing, no I/O beyond
//! reading and writing project files.

pub mod captions;
pub mod consent;
pub mod control;
pub mod edit;
pub mod editor;
pub mod expr;
pub mod merge;
pub mod model;
pub mod ops;
pub mod papers;
pub mod persist;
pub mod query;
pub mod registry;
pub mod restore;
pub mod time;
pub mod touch;
pub mod value;

pub use control::{Asks, Control, Part};
pub use edit::{Command, Placement};
pub use editor::{Blocked, EditError, Editor, InTheWay, Outcome, StepInfo, Why};
pub use model::*;
pub use time::Rate;
pub use value::{Ease, Key, Param, ParamMap, Value};
