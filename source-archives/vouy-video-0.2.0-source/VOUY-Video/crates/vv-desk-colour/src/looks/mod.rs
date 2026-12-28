//! Looks: what a clip could look like, tried on the frame at the playhead, and the stills that were kept.

pub mod gallery;
pub mod store;

use gpui::prelude::*;

use crate::commands::command;
use crate::registry::{Finds, ListDef, Named, Registry};
use gallery::Gallery;

pub fn register(r: &mut Registry) {
    r.list(ListDef { id: "looks", name: "Looks", icon: "color-swatch", key: "list.looks", make: |window, cx| cx.new(|cx| Gallery::new(false, window, cx)).into() });
    r.finds(Finds {
        all: |_| store::all().into_iter().map(|l| Named { kind: "Look", words: format!("{} {} look lut filter", l.name, l.category).to_lowercase().into(), id: l.id.into(), name: l.name.into() }).collect(),
        run: |id, _, cx| {
            if let Some(l) = store::by_id(id) {
                gallery::put_on(&l, 1., cx);
            }
        },
    });
    r.command(command("looks.add", "Add a look from a file", "Colour", "file-import", |window, cx| gallery::add_files(false, window, cx)));
}
