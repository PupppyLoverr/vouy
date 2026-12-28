//! What a layer can do in a prototype apart from its interactions: be dragged, be typed into,
//! follow the scroll position, and the states of a control.

use super::*;
use crate::panels::right::Prop;
use crate::ui::row;

/// How far a layer may go when dragging is turned on.
const REACH: f32 = 200.;
pub const DRAGS: [(&str, bool, bool); 4] =
    [("No dragging", false, false), ("Drag across", true, false), ("Drag down", false, true), ("Drag any way", true, true)];
pub const FIELDS: [(&str, Option<FieldKind>); 5] = [
    ("Not a form field", None),
    ("Text field", Some(FieldKind::Text)),
    ("Email field", Some(FieldKind::Email)),
    ("Number field", Some(FieldKind::Number)),
    ("Password field", Some(FieldKind::Password)),
];

fn drag_name(rule: Option<&DragRule>) -> &'static str {
    let (x, y) = rule.map_or((false, false), |r| (r.min.x != r.max.x, r.min.y != r.max.y));
    DRAGS.iter().find(|d| (d.1, d.2) == (x, y)).map_or("Drag", |d| d.0)
}

/// The rule after another way to drag was chosen. Limits that were set stay.
pub fn drag_way(old: Option<&DragRule>, across: bool, down: bool) -> Option<DragRule> {
    if !across && !down {
        return None;
    }
    let mut r = old.cloned().unwrap_or_default();
    let side = |on: bool, lo: f32, hi: f32| match (on, lo != hi) {
        (false, _) => (0., 0.),
        (true, true) => (lo, hi),
        (true, false) => (-REACH, REACH),
    };
    (r.min.x, r.max.x) = side(across, r.min.x, r.max.x);
    (r.min.y, r.max.y) = side(down, r.min.y, r.max.y);
    Some(r)
}

impl Workspace {
    fn layer_props(&self, id: NodeId) -> PrototypeProps {
        self.ed.prototype(id).map(|p| p.into_owned()).unwrap_or_default()
    }

    pub fn behaviour_section(&mut self, id: NodeId, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self.ed.doc.get(id)?;
        let screen = screen_of(&self.ed.doc, id);
        let component = matches!(n.kind, NodeKind::Component(_)) && variant_set(&self.ed.doc, id).is_none();
        let frame = n.kind.frame_props().is_some();
        if screen.is_none() && !component {
            return None;
        }
        let props = self.layer_props(id);
        let mut rows = Vec::new();
        if screen == Some(id) && frame {
            rows.push(self.switch("Timeline follows scroll", props.scroll_linked, cx, move |this, on| this.ed.set_scroll_linked(&[id], on)));
        } else if screen.is_some() {
            rows.push(row(vec![self.choose_proto(Pick::Drag, drag_name(props.drag.as_ref()), "Whether the layer can be dragged", cx)]));
            if let Some(rule) = &props.drag {
                if rule.min.x != rule.max.x {
                    rows.push(row(vec![
                        self.num(Prop::Proto(Num::Limit(0)), "Left", "How far it goes to the left", window, cx),
                        self.num(Prop::Proto(Num::Limit(1)), "Right", "How far it goes to the right", window, cx),
                    ]));
                }
                if rule.min.y != rule.max.y {
                    rows.push(row(vec![
                        self.num(Prop::Proto(Num::Limit(2)), "Up", "How far it goes up", window, cx),
                        self.num(Prop::Proto(Num::Limit(3)), "Down", "How far it goes down", window, cx),
                    ]));
                }
                let (min, max) = (rule.min, rule.max);
                rows.push(self.switch("Snap to start and ends", !rule.snaps.is_empty(), cx, move |this, on| {
                    let mut rule = this.layer_props(id).drag.unwrap_or_default();
                    rule.snaps = if on { snap_points(min, max) } else { Vec::new() };
                    this.ed.set_drag(&[id], Some(rule))
                }));
            }
            let mut text = false;
            self.ed.doc.walk(id, |n, _| text |= matches!(n.kind, NodeKind::Text(_)));
            if text {
                let now = props.field.as_ref().map(|f| f.kind);
                let name = FIELDS.iter().find(|f| f.1 == now).map_or("", |f| f.0);
                rows.push(row(vec![self.choose_proto(Pick::Field, name, "Whether it can be typed into", cx)]));
            }
            if let Some(field) = &props.field {
                rows.push(self.switch("Required", field.required, cx, move |this, on| {
                    let field = this.layer_props(id).field.map(|f| Field { required: on, ..f });
                    this.ed.set_field(id, field)
                }));
                let error = field.error.map_or_else(|| "No error message".into(), |e| self.name_of_layer(e));
                rows.push(row(vec![self.choose_proto(Pick::ErrorLayer, error, "Layer shown when a form check refuses it", cx)]));
            }
        }
        if component {
            rows.push(row(vec![
                ui::button("add-states", "Add hover, pressed, focus and disabled", false, cx)
                    .debug_selector(|| "add-states".into())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settle(cx);
                        let done = this.ed.add_states(id);
                        this.check(done, cx);
                    }))
                    .into_any_element(),
            ]));
        }
        (!rows.is_empty()).then(|| section("Behaviour", None, rows, cx))
    }

    fn switch(&self, label: &'static str, on: bool, cx: &mut Context<Self>, set: impl Fn(&mut Workspace, bool) -> EditResult + 'static) -> AnyElement {
        let t = Theme::get(cx);
        div()
            .h(px(ui::LINE))
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().truncate().text_color(t.muted).child(label))
            .child(ui::toggle(SharedString::from(label), on, cx).aria_label(label).debug_selector(|| format!("flag-{label}")).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.settle(cx);
                    let done = set(this, !on);
                    this.check(done, cx);
                },
            )))
            .into_any_element()
    }
}

/// The start and the far ends of where a layer can be dragged.
fn snap_points(min: Vec2, max: Vec2) -> Vec<Vec2> {
    let mut out = vec![Vec2::ZERO];
    for p in [Vec2::new(min.x, 0.), Vec2::new(max.x, 0.), Vec2::new(0., min.y), Vec2::new(0., max.y)] {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}
