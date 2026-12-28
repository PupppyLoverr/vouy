//! The infinite canvas: what it holds, how it changes and how it is kept.
//!
//! Every change goes through [`Board::edit`]. A draft is checked as a whole
//! and then applied as a whole, so a failed operation leaves nothing behind.

pub mod board;
pub mod layout;
pub mod mind;
pub mod model;
pub mod route;
pub mod shelf;
pub mod svg;
pub mod vouyboard;

pub use board::{Board, Change, Draft, Invalid, Logged, Reverted, Tx};
pub use model::{
    Edge, End, Head, Info, Kind, Limits, Mark, Node, Rect, Route, ShapeKind, Side, TextAlign, TextSize, TreeDirection,
    TreeLayout,
};
pub use shelf::{Boards, Summary};
