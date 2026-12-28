//! Everything vo.uy Design does without a window: editing, files, tools and the bridge to vo.uy.

pub mod adopt;
pub mod blocks;
pub mod bridge;
pub mod canvas;
pub mod cli;
pub mod editor;
pub mod figma;
pub mod file;
pub mod folder;
pub mod html_import;
pub mod library;
pub mod live;
pub mod markup;
pub mod mcp;
pub mod merge;
pub mod ops;
pub mod paths;
pub mod play;
pub mod plugins;
pub mod prefs;
pub mod proposals;
pub mod recovery;
pub mod replicate;
pub mod replicate_match;
pub mod review;
pub mod showing;
pub mod site;
pub mod text_edit;
pub mod tokens;
pub mod tools;
pub mod versions;
pub mod video;

pub use vds_doc as doc;
pub use vds_engine as engine;
pub use vds_export as export;
pub use vds_render as render;
pub use vds_svg as svg;
pub use vouy_design_kernel as kernel;

pub use editor::{EditError, EditResult, Editor, edit_each, to_local};
