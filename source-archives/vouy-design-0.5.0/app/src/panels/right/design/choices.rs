//! The lists behind the select buttons of the inspector.

use gpui::{AnyElement, Context, Window, div, prelude::*};
use vouy_design_core::doc::*;

use super::*;
use crate::panels::right::*;
use crate::ui::{self};
use crate::workspace::Workspace;
use vouy_design_core::ops::arrows::{ArrowEnd, ArrowLook};

impl Workspace {
    pub fn choice_menu(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match choice {
            Choice::Font => return self.font_menu(window, cx),
            Choice::Style(property) => return self.style_menu(property, window, cx),
            Choice::GridKind(i) => return self.grid_menu(i, cx),
            Choice::Features => return self.feature_menu(cx),
            Choice::Part(part) => return self.part_menu(part, window, cx),
            Choice::Proto(pick) => return self.proto_menu(pick, cx),
            Choice::Motion(pick) => return self.motion_menu(pick, cx),
            Choice::Site(pick) => return self.site_menu(pick, cx),
            Choice::AddEffect => return self.add_effect_menu(cx),
            Choice::ExportFormat(i) => {
                let now = self.common(|n| n.export_settings.get(i as usize).map(|p| p.format));
                return list(&export::FORMATS, now, move |this, v, cx| this.change_preset(i, cx, |p| p.format = v), cx);
            }
            Choice::ExportSize(i) => {
                let now = self.common(|n| n.export_settings.get(i as usize).map(|p| p.constraint));
                let sizes: Vec<_> = export::SCALES.iter().filter_map(|s| Some((export::scale_of(s)?, *s))).collect();
                return list(&sizes, now, move |this, v, cx| this.set_preset_size(i, v, cx), cx);
            }
            _ => {}
        }
        fn list<T: Copy + PartialEq + 'static>(
            items: &[(T, &'static str)],
            value: Common<T>,
            set: impl Fn(&mut Workspace, T, &mut Context<Workspace>) + Copy + 'static,
            cx: &mut Context<Workspace>,
        ) -> AnyElement {
            let rows = items.iter().enumerate().map(|(i, (v, name))| {
                let v = *v;
                ui::menu_row(("choice", i), *name, None, value == Common::One(v), true, cx).debug_selector(|| name.to_string()).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.menu = None;
                        set(this, v, cx);
                        cx.notify();
                    },
                ))
            });
            div().flex().flex_col().children(rows.collect::<Vec<_>>()).into_any_element()
        }
        match choice {
            Choice::Weight => list(&WEIGHTS, self.style(|s| s.font_weight), |this, v, cx| this.change_style(cx, move |s| s.font_weight = v), cx),
            Choice::Case => list(&CASES, self.style(|s| s.case), |this, v, cx| this.change_style(cx, move |s| s.case = v), cx),
            Choice::Blend => list(&BLENDS, self.common(|n| Some(n.blend)), |this, v, cx| this.change(cx, |n| n.blend = v), cx),
            Choice::SizeX | Choice::SizeY => {
                let wide = choice == Choice::SizeX;
                let nodes: Vec<&Node> = self.nodes().collect();
                let fill = nodes.iter().all(|n| flow_parent(&self.ed, n));
                let hug = nodes.iter().all(|n| matches!(n.kind, NodeKind::Text(_)) || n.kind.frame_props().is_some_and(|f| f.auto_layout.is_some()));
                let items: Vec<_> = SIZINGS.into_iter().filter(|(s, _)| (*s != Sizing::Fill || fill) && (*s != Sizing::Hug || hug)).collect();
                let value = self.sizing(wide);
                if wide {
                    list(&items, value, |this, v, cx| this.set_sizing(true, v, cx), cx)
                } else {
                    list(&items, value, |this, v, cx| this.set_sizing(false, v, cx), cx)
                }
            }
            Choice::PinX => {
                let items = PINS.map(|p| (p.0, p.1));
                list(&items, self.common(|n| Some(n.constraints.horizontal)), |this, v, cx| this.change(cx, |n| n.constraints.horizontal = v), cx)
            }
            Choice::PinY => {
                let items = PINS.map(|p| (p.0, p.2));
                list(&items, self.common(|n| Some(n.constraints.vertical)), |this, v, cx| this.change(cx, |n| n.constraints.vertical = v), cx)
            }
            Choice::StrokeAlign => list(&STROKE_ALIGNS, self.common(|n| Some(n.stroke.align)), |this, v, cx| this.change(cx, |n| n.stroke.align = v), cx),
            Choice::StartMark => list(&MARKS, self.common(|n| Some(n.stroke.start)), |this, v, cx| this.change(cx, |n| n.stroke.start = v), cx),
            Choice::EndMark => list(&MARKS, self.common(|n| Some(n.stroke.end)), |this, v, cx| this.change(cx, |n| n.stroke.end = v), cx),
            Choice::ArrowMark(start) => {
                let value = self.common(|n| match &n.kind {
                    NodeKind::Connector(c) => Some(if start { c.start_cap } else { c.end_cap }),
                    _ => None,
                });
                let set = move |this: &mut Workspace, v: ArrowEnd, cx: &mut Context<Workspace>| {
                    let (first, last) = if start { (Some(v), None) } else { (None, Some(v)) };
                    this.restyle(ArrowLook { start: first, end: last, ..Default::default() }, cx)
                };
                list(&crate::extra::arrows::ENDS, value, set, cx)
            }
            Choice::NoiseBlend(i) => {
                let value = self.common(|n| match n.effects.get(i as usize) {
                    Some(Effect::Noise(e)) => Some(e.blend),
                    _ => None,
                });
                let set = move |this: &mut Workspace, v: BlendMode, cx: &mut Context<Workspace>| {
                    this.change(cx, |n| {
                        if let Some(Effect::Noise(e)) = n.effects.get_mut(i as usize) {
                            e.blend = v;
                        }
                    })
                };
                list(&NOISE_BLENDS, value, set, cx)
            }
            Choice::Font
            | Choice::Style(_)
            | Choice::AddEffect
            | Choice::GridKind(_)
            | Choice::Features
            | Choice::Part(_)
            | Choice::Proto(_)
            | Choice::Motion(_)
            | Choice::Site(_)
            | Choice::ExportFormat(_)
            | Choice::ExportSize(_) => div().into_any_element(),
        }
    }
}
