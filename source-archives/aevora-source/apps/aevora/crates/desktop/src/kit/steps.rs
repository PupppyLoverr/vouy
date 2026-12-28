use eframe::egui;
use egui::{Context, Event, Plugin, PointerButton, Pos2, RawInput};

/// A quick hand presses, moves and lets go within one frame. A drag needs these
/// one after another, so what comes too early waits for the next frame.
#[derive(Default)]
pub struct Steps {
    kept: Vec<Event>,
    press: Option<Pos2>,
    /// A frame before this one went far from the press.
    far: bool,
}

impl Steps {
    /// Gives back what belongs to this frame.
    fn take(&mut self, new: Vec<Event>, limit: f32) -> Vec<Event> {
        let mut events = std::mem::take(&mut self.kept);
        events.extend(new);
        let (mut pressed_now, mut far_now) = (false, false);
        let mut cut = None;
        for (at, event) in events.iter().enumerate() {
            let is_far = |to: &Pos2| self.press.is_some_and(|from| from.distance(*to) > limit);
            match event {
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } => {
                    (self.press, self.far, pressed_now, far_now) = (Some(*pos), false, true, false);
                }
                Event::PointerMoved(to) if is_far(to) => {
                    if pressed_now {
                        cut = Some((at, None));
                        break;
                    }
                    far_now = true;
                }
                Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, .. } => {
                    if is_far(pos) && !self.far {
                        cut = Some((at, (!pressed_now && !far_now).then_some(*pos)));
                        break;
                    }
                    self.press = None;
                }
                Event::PointerGone => self.press = None,
                _ => {}
            }
        }
        self.far |= far_now;
        if let Some((at, moved)) = cut {
            self.kept = events.split_off(at);
            events.extend(moved.map(Event::PointerMoved));
            self.far |= moved.is_some();
        }
        events
    }
}

impl Plugin for Steps {
    fn debug_name(&self) -> &'static str {
        "steps of the pointer"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        let limit = ctx.options(|o| o.input_options.max_click_dist);
        input.events = self.take(std::mem::take(&mut input.events), limit);
        if !self.kept.is_empty() {
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Modifiers, pos2};

    fn button(x: f32, pressed: bool) -> Event {
        let (button, modifiers) = (PointerButton::Primary, Modifiers::NONE);
        Event::PointerButton { pos: pos2(x, 0.0), button, pressed, modifiers }
    }

    fn moved(x: f32) -> Event {
        Event::PointerMoved(pos2(x, 0.0))
    }

    #[test]
    fn a_drag_within_one_frame_takes_three() {
        let mut steps = Steps::default();
        let mut next = |new: Vec<Event>| steps.take(new, 6.0);
        assert_eq!(next(vec![button(0.0, true), moved(3.0), moved(50.0), button(50.0, false)]).len(), 2);
        assert_eq!(next(vec![]), [moved(50.0)]);
        assert_eq!(next(vec![moved(60.0)]), [button(50.0, false), moved(60.0)]);
        assert!(next(vec![]).is_empty());
    }

    #[test]
    fn a_button_that_lets_go_far_away_moves_there_first() {
        let mut steps = Steps::default();
        let mut next = |new: Vec<Event>| steps.take(new, 6.0);
        assert_eq!(next(vec![button(0.0, true), button(50.0, false)]), [button(0.0, true)]);
        assert_eq!(next(vec![]), [moved(50.0)]);
        assert_eq!(next(vec![]), [button(50.0, false)]);
    }

    #[test]
    fn clicks_and_slow_drags_pass_as_they_are() {
        let mut steps = Steps::default();
        let mut whole = |new: Vec<Event>| assert_eq!(steps.take(new.clone(), 6.0), new);
        whole(vec![button(0.0, true), moved(2.0), button(2.0, false)]);
        whole(vec![button(0.0, true)]);
        whole(vec![moved(50.0)]);
        whole(vec![moved(60.0), button(60.0, false)]);
        whole(vec![moved(90.0), button(90.0, true), button(90.0, false)]);
    }
}
