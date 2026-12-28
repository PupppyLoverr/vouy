//! What is picked in All settings.

#[derive(Default)]
pub struct Pad {
    /// The point of the speed curve that is picked.
    pub point: Option<usize>,
}

impl Pad {
    pub fn leave(&mut self) {
        *self = Pad::default();
    }
}
