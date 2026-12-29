//! A website from the frames of a document: which frames are pages, what layers are on them,
//! what would go wrong, and the files.

mod blocks;
mod build;
pub mod collections;
mod edit;
mod feed;
mod files;
mod flow;
mod fonts;
pub mod forms;
mod html;
mod plan;
pub mod prose;
mod report;
mod style;
mod subset;

pub use blocks::{Block, Mode, free_slug};
pub use edit::{SiteChange, SiteLink, link_of, props_of};
pub(crate) use edit::{contact, keep_limits, leads, repair, tag_list};
pub use files::{File, Site, check_places, existing, export, in_order, write};
pub(crate) use plan::all_pages;
pub use plan::{PagePlan, Problem, clean_slug, pages, problems};
pub use report::{Report, report};

/// At this width and below, rows stack, when the site says nothing else.
pub const NARROW: u16 = 640;
pub const NARROW_RANGE: std::ops::RangeInclusive<u16> = 320..=1200;
/// The width for tablets when the site says nothing else, and what it can be.
pub const TABLET: u16 = 900;
pub const TABLET_RANGE: std::ops::RangeInclusive<u16> = 480..=1600;
/// Seconds that a round of a moving band can take.
pub const MARQUEE: std::ops::RangeInclusive<f32> = 2. ..=600.;
pub const MAX_PAGES: usize = 200;
pub const MAX_TITLE: usize = 200;
pub const MAX_DESCRIPTION: usize = 500;
pub const MAX_ALT: usize = 1000;
