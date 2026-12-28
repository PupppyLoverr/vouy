//! The lists behind the buttons of this tab.

use std::rc::Rc;

use vouy_design_core::play::control_points;

use super::actions::*;
use super::curve::MOTIONS;
use super::flows::overflow_name;
use super::*;

type Act = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

struct Row {
    label: String,
    hint: Option<String>,
    on: bool,
    enabled: bool,
    act: Act,
}

fn item(label: impl Into<String>, on: bool, act: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Row {
    Row { label: label.into(), hint: None, on, enabled: true, act: Rc::new(act) }
}

/// Changes the open interaction when it is chosen.
fn edit(label: impl Into<String>, on: bool, f: impl Fn(&mut Reaction) + 'static) -> Row {
    item(label, on, move |this, _, cx| {
        this.change_link(cx, |r| f(r));
    })
}

impl Workspace {
    pub fn proto_menu(&mut self, pick: Pick, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.proto_rows(pick);
        let empty = rows.is_empty();
        let rows = rows.into_iter().enumerate().map(|(i, row)| {
            let act = row.act;
            ui::menu_row(("proto", i), row.label, row.hint, row.on, row.enabled, cx).debug_selector(|| format!("choice-{i}")).when(row.enabled, |d| {
                d.on_click(cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    act(this, window, cx);
                    cx.notify();
                }))
            })
        });
        let rows: Vec<_> = rows.collect();
        div().flex().flex_col().children(empty.then(|| ui::menu_title("Nothing to choose from", cx))).children(rows).into_any_element()
    }

    fn proto_rows(&self, pick: Pick) -> Vec<Row> {
        let doc = &self.ed.doc;
        if pick == Pick::Device {
            let device = doc.prototype_device.clone();
            let known = |preset: Option<&'static str>, size: Option<Vec2>| {
                let color = device.background;
                move |this: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
                    this.settle(cx);
                    let done = this.ed.set_prototype_device(PrototypeDevice { preset: preset.map(Into::into), size, background: color });
                    this.check(done, cx);
                }
            };
            let mut rows = vec![item("Size of the frame", device.preset.is_none() && device.size.is_none(), known(None, None))];
            rows.extend(DEVICES.iter().map(|(name, [w, h], _)| Row {
                hint: Some(format!("{w} × {h}")),
                ..item(*name, device.preset.as_deref() == Some(name), known(Some(name), Some(Vec2::new(*w, *h))))
            }));
            let size = device_size(&device).unwrap_or(Vec2::new(390., 844.));
            rows.push(item("Custom size", device.preset.is_none() && device.size.is_some(), known(None, Some(size))));
            return rows;
        }
        if pick == Pick::Scrolling {
            let now = self.common(|n| self.ed.prototype(n.id).ok().map(|p| p.overflow)).one();
            let all = [Overflow::None, Overflow::Vertical, Overflow::Horizontal, Overflow::Both];
            return all
                .map(|o| {
                    item(overflow_name(o), now == Some(o), move |this, _, cx| {
                        this.settle(cx);
                        let ids = this.ed.top_selection();
                        let done = this.ed.set_overflow(&ids, o);
                        this.check(done, cx);
                    })
                })
                .into();
        }
        if matches!(pick, Pick::Drag | Pick::Field | Pick::ErrorLayer) {
            return self.layer_rows(pick);
        }
        let Some((id, _, r)) = self.open_link() else { return Vec::new() };
        match pick {
            Pick::Trigger => self.trigger_rows(&r),
            Pick::Action(spot) => self.action_kinds(id, action_of(&r, spot), spot.list.is_some(), move |r, a| {
                if let Some(old) = action_mut(r, spot) {
                    *old = a;
                }
            }),
            Pick::AddAction(list) => self.action_kinds(id, None, list.is_some(), move |r, a| {
                if let Some(list) = list_mut(r, list) {
                    list.push(a);
                }
            }),
            Pick::Target(spot) => {
                let Some(now) = action_of(&r, spot) else { return Vec::new() };
                let list = match now {
                    Action::ScrollTo { .. } => self.places_for(id),
                    Action::ChangeTo { .. } => self.variants_for(id),
                    _ => self.frames_for(id),
                };
                let now = target_of(now);
                let row = |to: NodeId| {
                    edit(self.name_of_layer(to), now == Some(to), move |r| {
                        if let Some(
                            Action::Navigate { dest, .. }
                            | Action::OpenOverlay { dest, .. }
                            | Action::SwapOverlay { dest }
                            | Action::ScrollTo { dest, .. }
                            | Action::ChangeTo { dest },
                        ) = action_mut(r, spot)
                        {
                            *dest = to;
                        }
                    })
                };
                list.into_iter().map(row).collect()
            }
            Pick::Place(spot) => {
                let now = match action_of(&r, spot) {
                    Some(Action::OpenOverlay { position, .. }) => *position,
                    _ => return Vec::new(),
                };
                PLACES
                    .map(|(name, to)| {
                        edit(name, now == to, move |r| {
                            if let Some(Action::OpenOverlay { position, .. }) = action_mut(r, spot) {
                                *position = to;
                            }
                        })
                    })
                    .into()
            }
            Pick::Variable(spot) => {
                let now = match action_of(&r, spot) {
                    Some(Action::SetVariable { variable, .. }) => variable.clone(),
                    _ => return Vec::new(),
                };
                let row = |v: &Variable| {
                    let (to, value) = (v.id.clone(), self.value_now(v));
                    edit(v.name.clone(), now == v.id, move |r| {
                        if let Some(Action::SetVariable { variable, value: old }) = action_mut(r, spot)
                            && *variable != to
                        {
                            (*variable, *old) = (to.clone(), value.clone());
                        }
                    })
                };
                self.all_variables().into_iter().map(row).collect()
            }
            Pick::Mode(spot) => {
                let now = match action_of(&r, spot) {
                    Some(Action::SetVariableMode { collection, mode }) => (collection.clone(), mode.clone()),
                    _ => return Vec::new(),
                };
                let modes = self.ed.variable_collections().into_iter().flat_map(|c| c.modes.iter().map(move |m| (c.id.clone(), m.id.clone())));
                modes
                    .map(|to| {
                        edit(self.mode_name(&to.0, &to.1), now == to, move |r| {
                            if let Some(Action::SetVariableMode { collection, mode }) = action_mut(r, spot) {
                                (*collection, *mode) = to.clone();
                            }
                        })
                    })
                    .collect()
            }
            Pick::Motion => {
                let now = r.transition;
                let mut rows = vec![edit("Instant", now.is_none(), |r| r.transition = None)];
                rows.extend(MOTIONS.map(|(name, kind)| {
                    let on = now.is_some_and(|t| std::mem::discriminant(&t.kind) == std::mem::discriminant(&kind));
                    edit(name, on, move |r| {
                        let old = r.transition.unwrap_or(DEFAULT_TRANSITION);
                        r.transition = Some(Transition { kind: with_direction(kind, direction_of(old.kind).unwrap_or_default()), ..old });
                    })
                }));
                rows
            }
            Pick::Curve => {
                let Some(now) = r.transition.map(|t| t.easing) else { return Vec::new() };
                let put = |to: Easing| {
                    move |r: &mut Reaction| {
                        if let Some(t) = &mut r.transition {
                            t.easing = to;
                        }
                    }
                };
                let known = EASINGS.iter().any(|(_, e)| *e == now);
                let mut rows: Vec<Row> = EASINGS.map(|(name, e)| edit(name, e == now, put(e))).into();
                let own = Easing::Bezier(control_points(&now).unwrap_or([0.3, 0., 0.2, 1.]));
                rows.push(edit("Custom curve", !known && matches!(now, Easing::Bezier(_)), put(own)));
                let own = if matches!(now, Easing::Spring { .. }) { now } else { Easing::Spring { mass: 1., stiffness: 200., damping: 18. } };
                rows.push(edit("Custom spring", !known && matches!(now, Easing::Spring { .. }), put(own)));
                rows
            }
            Pick::Way => match r.trigger {
                Trigger::Swipe { way } => [("Left", Direction::Left), ("Right", Direction::Right), ("Up", Direction::Top), ("Down", Direction::Bottom)]
                    .map(|(name, to)| edit(name, way == to, move |r| r.trigger = Trigger::Swipe { way: to }))
                    .into(),
                Trigger::Pinch { apart } => [("Fingers apart", true), ("Fingers together", false)]
                    .map(|(name, to)| edit(name, apart == to, move |r| r.trigger = Trigger::Pinch { apart: to }))
                    .into(),
                _ => Vec::new(),
            },
            Pick::Watch => {
                let now = match &r.trigger {
                    Trigger::ValueChange { variable } => variable.clone(),
                    _ => return Vec::new(),
                };
                let row = |v: &Variable| {
                    let to = v.id.clone();
                    edit(v.name.clone(), now == v.id, move |r| r.trigger = Trigger::ValueChange { variable: to.clone() })
                };
                self.all_variables().into_iter().map(row).collect()
            }
            Pick::Scrolling | Pick::Device | Pick::Drag | Pick::Field | Pick::ErrorLayer => Vec::new(),
        }
    }

    /// The lists about the selected layer itself.
    fn layer_rows(&self, pick: Pick) -> Vec<Row> {
        let ids = self.ed.top_selection();
        let [id] = ids.as_slice() else { return Vec::new() };
        let id = *id;
        let props = self.ed.prototype(id).map(|p| p.into_owned()).unwrap_or_default();
        match pick {
            Pick::Drag => {
                let now = props.drag;
                super::layer::DRAGS
                    .map(|(name, across, down)| {
                        let to = super::layer::drag_way(now.as_ref(), across, down);
                        item(name, to == now, move |this, _, cx| {
                            this.settle(cx);
                            let done = this.ed.set_drag(&[id], to.clone());
                            this.check(done, cx);
                        })
                    })
                    .into()
            }
            Pick::Field => super::layer::FIELDS
                .map(|(name, kind)| {
                    let old = props.field.clone();
                    item(name, old.as_ref().map(|f| f.kind) == kind, move |this, _, cx| {
                        this.settle(cx);
                        let field = kind.map(|kind| Field { kind, ..old.clone().unwrap_or(Field { required: true, ..Default::default() }) });
                        let done = this.ed.set_field(id, field);
                        this.check(done, cx);
                    })
                })
                .into(),
            Pick::ErrorLayer => {
                let Some(field) = props.field else { return Vec::new() };
                let put = |name: String, error: Option<NodeId>| {
                    let to = Field { error, ..field.clone() };
                    item(name, field.error == error, move |this, _, cx| {
                        this.settle(cx);
                        let done = this.ed.set_field(id, Some(to.clone()));
                        this.check(done, cx);
                    })
                };
                let mut rows = vec![put("No error message".into(), None)];
                let places = self.places_for(id).into_iter().filter(|p| !self.ed.doc.is_ancestor(*p, id) && !self.ed.doc.is_ancestor(id, *p));
                rows.extend(places.map(|p| put(self.name_of_layer(p), Some(p))));
                rows
            }
            _ => Vec::new(),
        }
    }

    fn trigger_rows(&self, r: &Reaction) -> Vec<Row> {
        let now = r.trigger.clone();
        let same = |t: &Trigger| std::mem::discriminant(t) == std::mem::discriminant(&now);
        let mut rows: Vec<Row> = TRIGGERS
            .iter()
            .map(|(name, t)| {
                let mut to = t.clone();
                if let (Some(old), Some(new)) = (delay_of(&now).filter(|d| *d > 0), delay_mut(&mut to)) {
                    *new = old;
                }
                edit(*name, same(t), move |r| {
                    if std::mem::discriminant(&r.trigger) != std::mem::discriminant(&to) {
                        r.trigger = to.clone();
                    }
                })
            })
            .collect();
        let first = self.all_variables().first().map(|v| v.id.clone());
        let watching = matches!(now, Trigger::ValueChange { .. });
        let enabled = first.is_some();
        let mut watch = edit("Value changes", watching, move |r| {
            if let Some(variable) = first.clone().filter(|_| !watching) {
                r.trigger = Trigger::ValueChange { variable };
            }
        });
        (watch.enabled, watch.hint) = (enabled, (!enabled).then(|| "No variables".into()));
        rows.push(watch);
        // The key stays right after the delay, where the hand looks for it.
        let key = TRIGGERS.iter().position(|(_, t)| *t == Trigger::InView).unwrap_or(rows.len());
        rows.insert(
            key,
            item("Key", matches!(now, Trigger::KeyPress { .. }), |this, window, cx| {
                this.change_link(cx, |r| {
                    if !matches!(r.trigger, Trigger::KeyPress { .. }) {
                        r.trigger = Trigger::KeyPress { keys: "enter".into() };
                    }
                });
                this.listen(window, cx);
            }),
        );
        rows
    }

    /// Every kind of action with something it can start with. What has nothing to lead to is grey.
    fn action_kinds(&self, id: NodeId, now: Option<&Action>, nested: bool, put: impl Fn(&mut Reaction, Action) + Copy + 'static) -> Vec<Row> {
        let kept = now.and_then(target_of);
        let (frames, variants, places) = (self.frames_for(id), self.variants_for(id), self.places_for(id));
        let pick = |list: &[NodeId]| kept.filter(|k| list.contains(k)).or_else(|| list.first().copied());
        let variables = self.all_variables();
        let mode = self.ed.variable_collections().into_iter().find_map(|c| Some((c.id.clone(), c.modes.last()?.id.clone())));
        let frame = pick(&frames);
        let mut kinds: Vec<(&'static str, Option<Action>)> = vec![
            ("Go to", frame.map(|dest| Action::Navigate { dest, preserve_scroll: false })),
            (
                "Open overlay",
                frame.map(|dest| Action::OpenOverlay {
                    dest,
                    position: OverlayPosition::Center,
                    offset: Vec2::ZERO,
                    close_on_click_outside: true,
                    background: Some(Color::BLACK.with_alpha(0.4)),
                }),
            ),
            ("Swap overlay", frame.map(|dest| Action::SwapOverlay { dest })),
            ("Close overlay", Some(Action::CloseOverlay)),
            ("Go back", Some(Action::Back)),
            ("Scroll to", pick(&places).map(|dest| Action::ScrollTo { dest, offset: Vec2::ZERO })),
            ("Open link", Some(Action::OpenUrl { url: "https://example.com".into(), new_tab: true })),
            ("Change to", pick(&variants).map(|dest| Action::ChangeTo { dest })),
            ("Set variable", variables.first().map(|v| Action::SetVariable { variable: v.id.clone(), value: self.value_now(v) })),
            ("Set variable mode", mode.map(|(collection, mode)| Action::SetVariableMode { collection, mode })),
        ];
        if !nested {
            // It starts with a comparison that is true, or with a switch.
            let test = variables.iter().find(|v| v.kind == VariableKind::Boolean).map(|v| Expression::var(v.id.clone()));
            let test = test.or_else(|| variables.first().map(|v| Expression::binary(BinaryOp::Eq, Expression::var(v.id.clone()), self.value_now(v))));
            kinds.push(("Condition", test.map(|test| Action::Conditional { branches: vec![(test, Vec::new())], otherwise: Vec::new() })));
        }
        kinds.push(("Check form", Some(Action::CheckForm)));
        kinds
            .into_iter()
            .map(|(name, action)| {
                let on = now.is_some_and(|a| action_name(a) == name);
                let enabled = action.is_some();
                let mut row = edit(name, on, move |r| {
                    if let Some(a) = &action
                        && !on
                    {
                        put(r, a.clone());
                    }
                });
                row.enabled = enabled;
                row.hint = (!enabled).then(|| {
                    let why = match name {
                        "Change to" => "Not a variant",
                        "Set variable mode" => "No modes",
                        _ => "No variables",
                    };
                    why.into()
                });
                row
            })
            .collect()
    }

    fn all_variables(&self) -> Vec<&Variable> {
        self.ed.variable_collections().into_iter().flat_map(|c| self.ed.variables_in(&c.id)).collect()
    }

    /// What a variable is now, as the start for an expression.
    fn value_now(&self, v: &Variable) -> Expression {
        let mode = self.ed.doc.variable_collections.get(&v.collection).map(|c| c.default_mode.clone()).unwrap_or_default();
        Expression::Literal(match (self.ed.variable_value(&v.id, &mode), v.kind) {
            (Some(value), _) => ExprValue::from(&value),
            (None, VariableKind::Number) => ExprValue::Number(0.),
            (None, VariableKind::Boolean) => ExprValue::Boolean(false),
            (None, VariableKind::Color) => ExprValue::Color(Color::BLACK),
            (None, VariableKind::String) => ExprValue::String(String::new()),
        })
    }
}
