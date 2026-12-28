//! The lists of the left side that hold footage, titles and effects, and the library.

pub use vv_desk_base::*;

pub mod cards;
pub mod effects;
pub mod footage;
pub mod library;
pub mod stars;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    asks::trying::answer(asks::trying::Answers { part: trial::part });
    r.part("footage", footage::register);
    r.part("effects", effects::register);
    r.part("library", library::register);
}

#[cfg(test)]
pub(crate) mod sample {
    /// A file of a film.
    pub fn file(id: vv_core::Id, name: &str, kind: vv_core::model::MediaKind, seconds: f64) -> vv_core::model::MediaItem {
        let info = serde_json::json!({ "duration": seconds, "has_video": true, "has_audio": true, "width": 1920, "height": 1080 });
        serde_json::from_value(serde_json::json!({ "id": id, "name": name, "path": format!("/none/{name}"), "kind": kind, "info": info })).unwrap()
    }
}
