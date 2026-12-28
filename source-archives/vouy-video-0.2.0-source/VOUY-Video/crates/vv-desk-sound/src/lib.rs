//! Sound and the mixer.

pub use vv_desk_base::*;

pub mod mixer;
pub mod side;
pub mod sound;
pub mod tool;

use registry::Registry;

/// Adds this region to the window.
pub fn register(r: &mut Registry) {
    r.part("mixer", mixer::register);
    r.part("sound", sound::register);
    // NEXT: the views of 0.1.0 fill the frame until this region has its own.
    r.list(registry::ListDef { id: "sound", name: "Sound", icon: "waveform", key: "list.sound", make: |w, cx| window::old("sound", w, cx) });
    tool::register(r);
}
