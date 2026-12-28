//! Notes and documents: the shelf with all of them, and the page to write in.

mod actions;
mod buffer;
#[cfg(test)]
mod cases;
mod columns;
mod common;
mod doc;
mod editor;
mod find;
mod folders;
mod gallery;
mod handles;
mod highlight;
mod history;
mod images;
mod inspector;
mod journal;
mod layout;
mod menus;
mod page;
mod paint;
mod plain;
mod plan;
mod shelf;
mod table;

#[cfg(test)]
pub use cases::cases;
pub use common::long_day;
pub use doc::KeptSteps;
pub use journal::JournalView;
pub use page::PageView;
pub use shelf::ShelfView;
pub use table::Table;
