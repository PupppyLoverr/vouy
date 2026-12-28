//! The start page, the empty film, the format of a film, and the samples.

pub use vv_desk_base::*;

pub mod dashboard;
pub mod first;
pub mod new_project;
pub mod one_day;
pub mod recipes;
pub mod samples;

use gpui::AppContext as _;
use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    asks::new_project::answer(asks::new_project::Answers { open: new_project::open, open_settings: new_project::open_settings });
    asks::dashboard::answer(asks::dashboard::Answers { drop_files: dashboard::drop_files });
    asks::recipes::answer(asks::recipes::Answers { open: recipes::open });
    r.start_page(|window, cx| cx.new(|cx| dashboard::Dashboard::new(window, cx)).into());
    r.empty_picture(|_, cx| cx.new(first::First::new).into());
}
