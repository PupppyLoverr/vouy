use std::rc::Rc;

use gpui::{App, CursorStyle, ElementId, IntoElement, Pixels, RenderOnce, Window, div, prelude::*, px};

use super::{Phase, Track, pointer_area};
use crate::theme::Theme;

/// The handle between two panels. It shows only under the pointer.
#[derive(IntoElement)]
pub struct Splitter {
    id: ElementId,
    /// True when the panels are side by side.
    across: bool,
    thickness: Pixels,
    on_drag: Rc<dyn Fn(f32, Phase, &mut Window, &mut App)>,
    on_reset: Option<Rc<dyn Fn(&mut Window, &mut App)>>,
}

/// `on_drag` gets the way from where the drag began, in pixels.
pub fn splitter(id: impl Into<ElementId>, across: bool, thickness: Pixels, on_drag: impl Fn(f32, Phase, &mut Window, &mut App) + 'static) -> Splitter {
    Splitter { id: id.into(), across, thickness, on_drag: Rc::new(on_drag), on_reset: None }
}

impl Splitter {
    /// What a double click does, usually going back to the first sizes.
    pub fn on_reset(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_reset = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Splitter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let Splitter { id, across, thickness, on_drag, on_reset } = self;
        let live = window.use_keyed_state((id.clone(), "live"), cx, |_, _| false);
        let on = *live.read(cx);
        let bar = div()
            .absolute()
            .rounded_full()
            .bg(if on { t.hand } else { gpui::transparent_black() })
            .when(!on, |d| d.group_hover("split", |s| s.bg(t.faint.opacity(0.7))));
        let cursor = if across { CursorStyle::ResizeLeftRight } else { CursorStyle::ResizeUpDown };
        div()
            .id(id)
            .group("split")
            .relative()
            .flex_none()
            .map(|d| if across { d.w(thickness).h_full() } else { d.h(thickness).w_full() })
            .child(if across {
                bar.w(px(2.)).left(thickness / 2. - px(1.)).top(px(10.)).bottom(px(10.))
            } else {
                bar.h(px(2.)).top(thickness / 2. - px(1.)).left(px(10.)).right(px(10.))
            })
            .child(
                pointer_area("drag", cursor, move |track, window, cx| {
                    let way = |p: &super::PointerAt| f32::from(if across { p.pos.x - p.start.x } else { p.pos.y - p.start.y });
                    let set = |on: bool, cx: &mut App| {
                        live.update(cx, |l, cx| {
                            *l = on;
                            cx.notify();
                        })
                    };
                    match track {
                        Track::Down(p) if p.clicks == 2 => {
                            if let Some(f) = &on_reset {
                                f(window, cx);
                            }
                        }
                        Track::Down(_) => set(true, cx),
                        Track::Move(p) => on_drag(way(&p), Phase::Live, window, cx),
                        Track::Up(p) => {
                            set(false, cx);
                            if p.moved() {
                                on_drag(way(&p), Phase::Done, window, cx);
                            }
                        }
                        Track::Cancel => {
                            set(false, cx);
                            on_drag(0., Phase::Cancel, window, cx);
                        }
                    }
                })
                .grow(px(2.)),
            )
    }
}
