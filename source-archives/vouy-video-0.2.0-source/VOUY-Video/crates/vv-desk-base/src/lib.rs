//! What every part of the window shares.
//!
//! Where to look when you add something:
//! - [`registry`]: how a part gets into the window, and the seams of the new window.
//! - [`asks`]: what one part asks of another without depending on it.
//! - [`state`]: the open project, the selection and the playhead, shared by all parts.
//! - [`edits`]: what the edit commands do.
//! - [`commands`] and [`keymap`]: names, keys and actions.
//! - [`ui`]: buttons, fields, menus, sliders and all other controls, drawn from [`theme`].
//!
//! A change here builds every crate of the window again, so only what more than one region needs belongs here.

pub mod agents;
pub mod ai_state;
pub mod asks;
pub mod assets;
pub mod commands;
pub mod cover;
pub mod draw;
pub mod edits;
pub mod file_dialog;
pub mod files;
pub mod forms;
pub mod hand;
pub mod keymap;
pub mod kit;
pub mod layout;
pub mod names;
pub mod pictures;
pub mod placing;
pub mod popovers;
pub mod prefs;
pub mod presets;
pub mod registry;
pub mod rows;
pub mod script;
pub mod shelf;
pub mod stage;
pub mod state;
pub mod stills;
pub mod stretch;
pub mod theme;
pub mod tool_call;
pub mod trial;
pub mod trimming;
pub mod ui;
pub mod waves;
pub mod window;

/// The one line that says what is new.
pub const NEW: &str = "New in this version: the whole film in one window, the key sets of other editors, and an AI whose steps you see and can stop.";
