//! One pointer drag that started on a control. It works everywhere in the window, also outside the control.

use std::rc::Rc;

use gpui::{Context, DispatchPhase, Modifiers, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, canvas, prelude::*};

use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move,
    Drop,
    /// Escape was pressed. The live edit was already taken back.
    Cancel,
}

type Act = Rc<dyn Fn(&mut Workspace, &Pull, Step, &mut Context<Workspace>)>;

#[derive(Clone)]
pub struct Pull {
    pub from: Point<Pixels>,
    pub at: Point<Pixels>,
    /// How far the pointer went sideways: ten times as far with Shift, a tenth with Alt.
    pub travel: f32,
    /// Whether tenths were asked for at any time, so that the value keeps them.
    pub fine: bool,
    /// Whether Shift is held now.
    pub steps: bool,
    /// Whether the pointer left its place. A press without that is a click.
    pub moved: bool,
    act: Act,
}

const SLACK: f32 = 3.;

impl Workspace {
    /// Starts a drag. Changes made through `Editor::preview` while it runs become one undo step when it ends.
    pub fn pull(&mut self, from: Point<Pixels>, act: impl Fn(&mut Self, &Pull, Step, &mut Context<Self>) + 'static) {
        self.pull = Some(Pull { from, at: from, travel: 0., fine: false, steps: false, moved: false, act: Rc::new(act) });
    }

    pub fn pull_to(&mut self, at: Point<Pixels>, keys: Modifiers, cx: &mut Context<Self>) {
        let Some(pull) = &mut self.pull else { return };
        let speed = if keys.shift {
            10.
        } else if keys.alt {
            0.1
        } else {
            1.
        };
        pull.travel += f32::from(at.x - pull.at.x) * speed;
        pull.fine |= keys.alt;
        pull.steps = keys.shift;
        pull.at = at;
        pull.moved |= f32::from(at.x - pull.from.x).hypot(f32::from(at.y - pull.from.y)) > SLACK;
        if pull.moved {
            let pull = pull.clone();
            (pull.act)(self, &pull, Step::Move, cx);
        }
    }

    pub fn end_pull(&mut self, step: Step, cx: &mut Context<Self>) {
        let Some(pull) = self.pull.take() else { return };
        if step == Step::Cancel {
            self.ed.cancel_live();
        }
        (pull.act)(self, &pull, step, cx);
        if step == Step::Drop && self.text.is_none() {
            self.ed.commit_live();
        }
        cx.notify();
    }

    /// Follows the pointer for a drag that started in a panel. The panels hide the pointer from everything under them,
    /// so this listens to the window.
    pub fn pull_watch(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.entity();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let (moved, pressed) = (this.clone(), this.clone());
                // Before the open menu hears of the press and closes.
                window.on_mouse_event(move |_: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Capture {
                        super::popover::pressed(window);
                        pressed.update(cx, |this, _| this.shut_menu = None);
                    }
                });
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        moved.update(cx, |this, cx| {
                            this.layer_move(e.position, e.pressed_button, cx);
                            match e.pressed_button {
                                _ if this.pull.is_none() => {}
                                Some(_) => this.pull_to(e.position, e.modifiers, cx),
                                None => this.end_pull(Step::Drop, cx),
                            }
                        });
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        this.update(cx, |this, cx| {
                            this.layer_drop(cx);
                            this.end_pull(Step::Drop, cx);
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }
}
