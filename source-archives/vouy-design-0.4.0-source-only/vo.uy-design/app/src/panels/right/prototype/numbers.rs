//! The numbers of this tab. They go through the same fields and sliders as those of the Design tab.

use super::actions::{delay_mut, delay_of};
use super::*;
use crate::panels::right::Common;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Num {
    Delay,
    Duration,
    X(Spot),
    Y(Spot),
    /// The sides of the screen.
    Width,
    Height,
    Mass,
    Stiffness,
    Damping,
    /// Scrolled pixels of a trigger.
    At,
    /// Percent of the pointer position, down when true.
    Past(bool),
    /// A side of the drag limits: left, right, up, down.
    Limit(u8),
}

impl Num {
    pub fn unit(self) -> &'static str {
        if matches!(self, Num::Delay | Num::Duration) { "ms" } else { "" }
    }
}

fn offset(a: &mut Action) -> Option<&mut Vec2> {
    match a {
        Action::OpenOverlay { offset, .. } | Action::ScrollTo { offset, .. } => Some(offset),
        _ => None,
    }
}

impl Workspace {
    /// The selected layer and how it can be dragged.
    fn dragged(&self) -> Option<(NodeId, Option<DragRule>)> {
        let ids = self.ed.top_selection();
        let [id] = ids.as_slice() else { return None };
        Some((*id, self.ed.prototype(*id).ok()?.drag.clone()))
    }

    pub fn read_proto(&self, num: Num) -> Common<f32> {
        if matches!(num, Num::Width | Num::Height) {
            let size = device_size(&self.ed.doc.prototype_device);
            return size.map_or(Common::None, |s| Common::One(if num == Num::Width { s.x } else { s.y }));
        }
        if let Num::Limit(side) = num {
            let rule = self.dragged().and_then(|(_, rule)| rule);
            return rule.map_or(Common::None, |r| Common::One([-r.min.x, r.max.x, -r.min.y, r.max.y][usize::from(side.min(3))]));
        }
        let read = |mut r: Reaction| {
            Some(match num {
                Num::Delay => delay_of(&r.trigger)? as f32,
                Num::Duration => r.transition?.duration_ms as f32,
                Num::X(spot) => offset(action_mut(&mut r, spot)?)?.x,
                Num::Y(spot) => offset(action_mut(&mut r, spot)?)?.y,
                Num::Mass | Num::Stiffness | Num::Damping => match r.transition?.easing {
                    Easing::Spring { mass, stiffness, damping } => match num {
                        Num::Mass => mass,
                        Num::Stiffness => stiffness,
                        _ => damping,
                    },
                    _ => return None,
                },
                Num::At => match r.trigger {
                    Trigger::ScrollPast { at } => at as f32,
                    _ => return None,
                },
                Num::Past(down) => match r.trigger {
                    Trigger::PointerPast { x, y } => f32::from(if down { y } else { x }),
                    _ => return None,
                },
                Num::Width | Num::Height | Num::Limit(_) => return None,
            })
        };
        self.open_link().and_then(|(_, _, r)| read(r)).map_or(Common::None, Common::One)
    }

    /// Changes a number live, starting from what it was before.
    pub fn write_proto(&mut self, num: Num, value: impl Fn(Option<f32>) -> f32) {
        self.ed.cancel_live();
        let v = value(self.read_proto(num).one());
        if matches!(num, Num::Width | Num::Height) {
            let mut device = self.ed.doc.prototype_device.clone();
            let Some(mut size) = device_size(&device) else { return };
            let v = v.round().clamp(1., 10_000.);
            if num == Num::Width {
                size.x = v
            } else {
                size.y = v
            }
            (device.preset, device.size) = (None, Some(size));
            let _ = self.ed.preview_prototype_device(device);
            return;
        }
        if let Num::Limit(side) = num {
            let Some((id, Some(mut rule))) = self.dragged() else { return };
            let v = v.round().clamp(0., 100_000.);
            match side {
                0 => rule.min.x = -v,
                1 => rule.max.x = v,
                2 => rule.min.y = -v,
                _ => rule.max.y = v,
            }
            let _ = self.ed.preview_drag(id, rule);
            return;
        }
        self.drag_link(|r| match num {
            Num::Delay => {
                if let Some(d) = delay_mut(&mut r.trigger) {
                    *d = v.round().clamp(0., MAX_DELAY_MS as f32) as u32;
                }
            }
            Num::Duration => {
                if let Some(t) = &mut r.transition {
                    t.duration_ms = v.round().clamp(0., MAX_DURATION_MS as f32) as u32;
                }
            }
            Num::X(spot) | Num::Y(spot) => {
                if let Some(o) = action_mut(r, spot).and_then(offset) {
                    if matches!(num, Num::X(_)) { o.x = v } else { o.y = v }
                }
            }
            Num::At => {
                if let Trigger::ScrollPast { at } = &mut r.trigger {
                    *at = v.round().clamp(0., 100_000.) as u32;
                }
            }
            Num::Past(down) => {
                if let Trigger::PointerPast { x, y } = &mut r.trigger {
                    *if down { y } else { x } = v.round().clamp(0., 100.) as u8;
                }
            }
            _ => {
                if let Some(Transition { easing: Easing::Spring { mass, stiffness, damping }, .. }) = &mut r.transition {
                    match num {
                        Num::Mass => *mass = v.clamp(0.1, 100.),
                        Num::Stiffness => *stiffness = v.clamp(1., 10_000.),
                        _ => *damping = v.clamp(1., 1000.),
                    }
                }
            }
        });
    }
}
