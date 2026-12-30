//! A transition between two frames as a row of pictures.

use std::borrow::Borrow;

use vds_doc::{Document, NodeId, Transition};
use vds_render::tiny_skia::Pixmap;

use super::{Player, length};
use crate::editor::{EditError, EditResult};
use crate::ops::prototype::check_transition;

pub const MAX_FRAMES: usize = 600;
const MAX_TOTAL_PIXELS: f64 = 400_000_000.;

/// The pictures of a transition from one frame to another, the first and the last at rest.
/// `fps` is from 1 to 60. Encode them with `encode_png` or [`encode_gif`].
pub fn transition_frames(doc: &Document, from: NodeId, to: NodeId, transition: &Transition, fps: u32, scale: f32) -> EditResult<Vec<Pixmap>> {
    check_transition(transition)?;
    if !(1..=60).contains(&fps) {
        return Err(EditError::invalid("Choose between 1 and 60 pictures a second."));
    }
    let steps = ((length(transition) / 1000. * f64::from(fps)).ceil() as usize).max(1);
    let mut out = Vec::new();
    let failed = || EditError::invalid("The frames could not be drawn.");
    during(doc, from, to, transition, steps, &mut |player| {
        let size = player.size();
        let pixels = f64::from(size.x * scale) * f64::from(size.y * scale) * steps as f64;
        if steps >= MAX_FRAMES || pixels.is_nan() || pixels > MAX_TOTAL_PIXELS {
            return Err(EditError::invalid("This preview would be too large. Choose a smaller size or fewer pictures."));
        }
        out.push(player.render(scale).ok_or_else(failed)?);
        Ok(())
    })?;
    Ok(out)
}

/// Calls `f` at `steps` + 1 moments of a transition. The screen has the size of the second frame all the time.
pub(super) fn during(
    doc: &Document,
    from: NodeId,
    to: NodeId,
    transition: &Transition,
    steps: usize,
    f: &mut dyn FnMut(&mut Player) -> EditResult,
) -> EditResult {
    let mut player = Player::new(doc, from)?;
    player.tick(0.);
    if !player.go_to(to, Some(*transition)) {
        return Err(EditError::invalid("Choose two different frames."));
    }
    // What starts by itself has no place here.
    player.timers.clear();
    for i in 0..=steps {
        player.advance(length(transition) * i as f64 / steps.max(1) as f64);
        f(&mut player)?;
    }
    Ok(())
}

/// An animated GIF that plays over and over. `None` without pictures or when they differ in size.
pub fn encode_gif(frames: &[Pixmap], fps: u32) -> Option<Vec<u8>> {
    encode_gif_resting(frames, fps, 80)
}

/// The same, with the time the last picture stays in hundredths of a second.
pub fn encode_gif_resting(frames: &[Pixmap], fps: u32, rest: u16) -> Option<Vec<u8>> {
    gif_of(frames.len(), frames.iter().map(Some), fps, rest)
}

/// Takes one picture after the other, so that they do not have to be there all at once.
pub(crate) fn gif_of<P: Borrow<Pixmap>>(count: usize, frames: impl Iterator<Item = Option<P>>, fps: u32, rest: u16) -> Option<Vec<u8>> {
    let mut frames = frames.peekable();
    let first = frames.peek()?.as_ref()?.borrow();
    let (w, h) = (u16::try_from(first.width()).ok()?, u16::try_from(first.height()).ok()?);
    let mut out = Vec::new();
    let mut encoder = gif::Encoder::new(&mut out, w, h, &[]).ok()?;
    encoder.set_repeat(gif::Repeat::Infinite).ok()?;
    for (i, f) in frames.enumerate() {
        let f = f?;
        let f: &Pixmap = f.borrow();
        if (f.width(), f.height()) != (u32::from(w), u32::from(h)) {
            return None;
        }
        let mut rgba = vds_export::rgba_bytes(f);
        let mut frame = gif::Frame::from_rgba_speed(w, h, &mut rgba, 10);
        // Times are in hundredths of a second. The last picture stays for a moment.
        let at = |i: usize| (i * 100 / fps.max(1) as usize) as u16;
        frame.delay = if i + 1 == count { rest.max(2) } else { (at(i + 1) - at(i)).max(2) };
        encoder.write_frame(&frame).ok()?;
    }
    drop(encoder);
    Some(out)
}
