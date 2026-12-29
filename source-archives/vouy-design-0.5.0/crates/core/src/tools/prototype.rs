//! `design_prototype`: links between frames, scrolling, starting points and the device.

use serde_json::{Value, json};
use vds_doc::{
    Action, Color, Direction, DragRule, Easing, Field, FieldKind, NodeId, NodeKind, Overflow, OverlayPosition, PrototypeDevice, Reaction, Transition,
    TransitionKind, Trigger, Vec2,
};

use super::extra::{color, index, index_schema, name_schema, shown_page, text};
use super::look::{self, number};
use super::operation::{Actions, Applied, Finder, ids_schema, one_of, range, target_schema};
use crate::editor::{EditError, EditResult, Editor};
use crate::ops::prototype::{DEFAULT_TRANSITION, DEVICES, EASINGS, MAX_DELAY_MS, MAX_DURATION_MS, MAX_URL, ScrollPosition, target_of};

pub const ACTIONS: &Actions = &[
    ("add", &["id", "do"], LINK),
    ("set", &["id", "index", "do"], LINK),
    ("remove", &["id", "index"], &[]),
    ("clear", &["ids"], &[]),
    ("scroll", &["ids", "overflow"], &[]),
    ("stay", &["ids", "position"], &[]),
    ("add_flow", &["id"], &["name"]),
    ("rename_flow", &["id", "name"], &[]),
    ("remove_flow", &["id"], &[]),
    ("device", &["device"], &["background"]),
    ("drag", &["ids"], &["min", "max", "snaps"]),
    ("field", &["id", "field"], &["required", "min_length", "error"]),
    ("scroll_link", &["ids"], &["on"]),
    ("states", &["id"], &[]),
];
const LINK: &[&str] = &[
    "trigger",
    "delay",
    "key",
    "at",
    "x_percent",
    "y_percent",
    "variable",
    "way",
    "apart",
    "to",
    "url",
    "keep_scroll",
    "overlay_at",
    "close_on_click_outside",
    "background",
    "transition",
    "direction",
    "easing",
    "duration",
];
const DOES: [&str; 9] = ["go_to", "back", "open_overlay", "swap_overlay", "close_overlay", "scroll_to", "open_url", "change_to", "check_form"];
const TRIGGERS: [&str; 18] = [
    "click",
    "drag",
    "hover",
    "press",
    "mouse_enter",
    "mouse_leave",
    "mouse_down",
    "mouse_up",
    "after_delay",
    "key",
    "in_view",
    "scroll_past",
    "pointer_past",
    "value_change",
    "long_press",
    "swipe",
    "pinch",
    "focus",
];
const FIELDS: [(&str, FieldKind); 4] =
    [("text", FieldKind::Text), ("email", FieldKind::Email), ("number", FieldKind::Number), ("password", FieldKind::Password)];
const TRANSITIONS: [&str; 8] = ["instant", "dissolve", "smart_animate", "move_in", "move_out", "push", "slide_in", "slide_out"];
const SIDES: [(&str, Direction); 4] = [("left", Direction::Left), ("right", Direction::Right), ("top", Direction::Top), ("bottom", Direction::Bottom)];
const PLACES: [(&str, OverlayPosition); 7] = [
    ("center", OverlayPosition::Center),
    ("top_left", OverlayPosition::TopLeft),
    ("top", OverlayPosition::TopCenter),
    ("top_right", OverlayPosition::TopRight),
    ("bottom_left", OverlayPosition::BottomLeft),
    ("bottom", OverlayPosition::BottomCenter),
    ("bottom_right", OverlayPosition::BottomRight),
];
const OVERFLOWS: [(&str, Overflow); 4] =
    [("none", Overflow::None), ("horizontal", Overflow::Horizontal), ("vertical", Overflow::Vertical), ("both", Overflow::Both)];
const POSITIONS: [(&str, ScrollPosition); 3] = [("scrolls", ScrollPosition::Scrolls), ("fixed", ScrollPosition::Fixed), ("sticky", ScrollPosition::Sticky)];

fn named<T: Copy>(list: &[(&'static str, T)], name: &str) -> Option<T> {
    list.iter().find(|x| x.0 == name).map(|x| x.1)
}

fn name_of<T: PartialEq>(list: &[(&'static str, T)], value: &T) -> Option<&'static str> {
    list.iter().find(|x| x.1 == *value).map(|x| x.0)
}

fn keys<T>(list: &[(&'static str, T)]) -> Vec<&'static str> {
    list.iter().map(|x| x.0).collect()
}

/// "Ease in and out" becomes "ease_in_and_out".
fn easing_name(name: &str) -> String {
    name.to_lowercase().replace(' ', "_")
}

pub fn fields() -> Value {
    let easings: Vec<String> = EASINGS.iter().map(|e| easing_name(e.0)).collect();
    let easings: Vec<&str> = easings.iter().map(String::as_str).collect();
    let mut devices: Vec<&str> = DEVICES.iter().map(|d| d.0).collect();
    devices.push("none");
    json!({
        "action": "add and set link a layer, scroll lets frames scroll, stay keeps layers in place in a frame that scrolls, add_flow makes a frame a starting point",
        "id": target_schema("The layer that is clicked, or the frame where a flow starts"),
        "ids": ids_schema(),
        "index": index_schema("Number of the interaction on the layer, from 0"),
        "at": {"type": "integer", "minimum": 0, "maximum": 100_000, "description": "Scrolled pixels for the trigger scroll_past"},
        "x_percent": {"type": "integer", "minimum": 0, "maximum": 100, "description": "For pointer_past: share of the width the pointer has passed"},
        "y_percent": {"type": "integer", "minimum": 0, "maximum": 100, "description": "For pointer_past: share of the height the pointer has passed"},
        "variable": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Id of the variable for value_change"},
        "way": one_of(&keys(&SIDES), "Which way the finger goes for swipe"),
        "apart": {"type": "boolean", "description": "For pinch: true when the fingers move apart"},
        "min": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "For drag: furthest left and up, as offsets like [-100, 0]. Leave out min and max to stop dragging"},
        "max": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2, "description": "For drag: furthest right and down"},
        "snaps": {"type": "array", "maxItems": 200, "items": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}, "description": "For drag: offsets where the layer comes to rest"},
        "field": one_of(&["text", "email", "number", "password", "none"], "What a form field takes; the layer needs a text layer, whose text is the placeholder"),
        "required": {"type": "boolean", "description": "For field"},
        "min_length": {"type": "integer", "minimum": 0, "maximum": 500, "description": "For field: fewest characters"},
        "error": target_schema("For field: layer shown while check_form refuses the field"),
        "on": {"type": "boolean", "description": "For scroll_link: true if left out"},
        "do": one_of(&DOES, "What happens. check_form stops unless all fields are accepted. go_to and the overlays need a frame in to, scroll_to a layer, change_to another variant, open_url a url"),
        "to": target_schema("Id of the frame, layer or variant"),
        "url": {"type": "string", "minLength": 1, "maxLength": MAX_URL, "description": "Address with http or https"},
        "trigger": one_of(&TRIGGERS, "click if left out"),
        "delay": {"type": "integer", "minimum": 0, "maximum": MAX_DELAY_MS, "description": "Milliseconds to wait, for after_delay and the mouse_ triggers"},
        "key": {"type": "string", "minLength": 1, "maxLength": 60, "description": "For the trigger key, like \"Enter\" or \"Ctrl+K\""},
        "keep_scroll": {"type": "boolean", "description": "For go_to: keep the scroll position"},
        "overlay_at": one_of(&keys(&PLACES), "Place of an overlay, center if left out"),
        "close_on_click_outside": {"type": "boolean", "description": "For open_overlay"},
        "background": look::color_schema(),
        "transition": one_of(&TRANSITIONS, "dissolve if left out, smart_animate for change_to"),
        "direction": one_of(&keys(&SIDES), "Side for move, push and slide, left if left out"),
        "easing": one_of(&easings, "ease_out if left out. The last four are springs with their own length"),
        "duration": range(0., f64::from(MAX_DURATION_MS), "Milliseconds, 300 if left out"),
        "overflow": one_of(&keys(&OVERFLOWS), "Direction in which the frames scroll"),
        "position": one_of(&keys(&POSITIONS), "What the layers do while the frame scrolls"),
        "name": name_schema("Name of the flow"),
        "device": one_of(&devices, "Screen that the prototype is shown on"),
        "page": target_schema("For list: id or name of the page. The first page if left out")
    })
}

/// Refuses a field that the rest of the arguments makes meaningless.
fn only_with(args: &Value, fields: &[&str], wanted: bool, what: &str) -> EditResult {
    match fields.iter().find(|f| !wanted && args.get(**f).is_some()) {
        Some(field) => Err(EditError::invalid(format!("\"{field}\" has a meaning only with {what}."))),
        None => Ok(()),
    }
}

fn reaction(e: &Editor, args: &Value, find: &Finder) -> EditResult<Reaction> {
    let does = text(args, "do");
    let given = |key: &str| args.get(key).is_some();
    let trigger = args["trigger"].as_str().unwrap_or("click");
    let moves = matches!(does, "go_to" | "back" | "open_overlay" | "swap_overlay" | "close_overlay" | "scroll_to" | "change_to");
    let leads = matches!(does, "go_to" | "open_overlay" | "swap_overlay" | "scroll_to" | "change_to");
    let kind = args["transition"].as_str().unwrap_or(if does == "change_to" { "smart_animate" } else { "dissolve" });
    let sided = matches!(kind, "move_in" | "move_out" | "push" | "slide_in" | "slide_out");
    only_with(args, &["to"], leads, "something that leads to a layer")?;
    only_with(args, &["url"], does == "open_url", "open_url")?;
    only_with(args, &["keep_scroll"], does == "go_to", "go_to")?;
    only_with(args, &["overlay_at", "close_on_click_outside", "background"], does == "open_overlay", "open_overlay")?;
    only_with(args, &["transition", "direction", "easing", "duration"], moves, "something that changes the screen")?;
    only_with(args, &["direction"], sided, "a transition that moves, pushes or slides")?;
    only_with(args, &["easing", "duration"], kind != "instant", "a transition")?;
    only_with(args, &["key"], trigger == "key", "the trigger key")?;
    let delayed = trigger.starts_with("mouse_") || matches!(trigger, "after_delay" | "long_press");
    only_with(args, &["delay"], delayed, "after_delay, long_press and the mouse_ triggers")?;
    only_with(args, &["at"], trigger == "scroll_past", "the trigger scroll_past")?;
    only_with(args, &["x_percent", "y_percent"], trigger == "pointer_past", "the trigger pointer_past")?;
    only_with(args, &["variable"], trigger == "value_change", "the trigger value_change")?;
    only_with(args, &["way"], trigger == "swipe", "the trigger swipe")?;
    only_with(args, &["apart"], trigger == "pinch", "the trigger pinch")?;
    if leads && !given("to") {
        return Err(EditError::invalid(format!("\"to\" is missing. \"{does}\" needs it.")));
    }
    if trigger == "key" && !given("key") {
        return Err(EditError::invalid("\"key\" is missing. The trigger key needs it."));
    }
    let delay_ms = args["delay"].as_u64().unwrap_or(0) as u32;
    let trigger = match trigger {
        "drag" => Trigger::OnDrag,
        "hover" => Trigger::WhileHovering,
        "press" => Trigger::WhilePressing,
        "mouse_enter" => Trigger::MouseEnter { delay_ms },
        "mouse_leave" => Trigger::MouseLeave { delay_ms },
        "mouse_down" => Trigger::MouseDown { delay_ms },
        "mouse_up" => Trigger::MouseUp { delay_ms },
        "after_delay" => Trigger::AfterDelay { delay_ms },
        "key" => Trigger::KeyPress { keys: text(args, "key").into() },
        "in_view" => Trigger::InView,
        "scroll_past" => Trigger::ScrollPast { at: args["at"].as_u64().unwrap_or(0).min(100_000) as u32 },
        "pointer_past" => {
            let share = |key: &str| args[key].as_u64().unwrap_or(0).min(100) as u8;
            Trigger::PointerPast { x: share("x_percent"), y: share("y_percent") }
        }
        "value_change" => Trigger::ValueChange { variable: text(args, "variable").into() },
        "long_press" => Trigger::LongPress { delay_ms: if delay_ms == 0 { 500 } else { delay_ms } },
        "swipe" => Trigger::Swipe { way: named(&SIDES, text(args, "way")).unwrap_or(Direction::Left) },
        "pinch" => Trigger::Pinch { apart: args["apart"] != false },
        "focus" => Trigger::WhileFocused,
        _ => Trigger::OnClick,
    };
    let dest = if leads { find.node_in(e, args, "to")? } else { NodeId(0) };
    let action = match does {
        "go_to" => Action::Navigate { dest, preserve_scroll: args["keep_scroll"] == true },
        "back" => Action::Back,
        "open_overlay" => Action::OpenOverlay {
            dest,
            position: named(&PLACES, text(args, "overlay_at")).unwrap_or_default(),
            offset: Vec2::ZERO,
            close_on_click_outside: args["close_on_click_outside"] == true,
            background: if given("background") { Some(color(args, "background")?) } else { None },
        },
        "swap_overlay" => Action::SwapOverlay { dest },
        "close_overlay" => Action::CloseOverlay,
        "scroll_to" => Action::ScrollTo { dest, offset: Vec2::ZERO },
        "change_to" => Action::ChangeTo { dest },
        "check_form" => Action::CheckForm,
        _ => Action::OpenUrl { url: text(args, "url").into(), new_tab: true },
    };
    let side = named(&SIDES, text(args, "direction")).unwrap_or(Direction::Left);
    let kind = match kind {
        "smart_animate" => TransitionKind::SmartAnimate,
        "move_in" => TransitionKind::MoveIn(side),
        "move_out" => TransitionKind::MoveOut(side),
        "push" => TransitionKind::Push(side),
        "slide_in" => TransitionKind::SlideIn(side),
        "slide_out" => TransitionKind::SlideOut(side),
        "instant" => return Ok(Reaction { trigger, actions: vec![action], transition: None }),
        _ => TransitionKind::Dissolve,
    };
    let easing = EASINGS.iter().find(|x| args["easing"] == easing_name(x.0)).map_or(Easing::EaseOut, |x| x.1);
    let duration_ms = args["duration"].as_f64().map_or(DEFAULT_TRANSITION.duration_ms, |d| d as u32);
    Ok(Reaction { trigger, actions: vec![action], transition: moves.then_some(Transition { kind, easing, duration_ms }) })
}

pub fn apply(e: &mut Editor, args: &Value, find: &Finder) -> EditResult<Applied> {
    let at = index(args, "index").unwrap_or_default();
    let action = text(args, "action");
    let ids = match action {
        "clear" | "scroll" | "stay" | "drag" | "scroll_link" => find.layers(e, args)?,
        "device" => {
            let name = text(args, "device");
            let background = if args.get("background").is_some() { Some(color(args, "background")?) } else { None };
            let preset = (name != "none").then(|| name.to_string());
            e.set_prototype_device(PrototypeDevice { preset, size: None, background })?;
            return Ok(Applied::default());
        }
        _ => vec![find.node_in(e, args, "id")?],
    };
    let mut count = None;
    match action {
        "add" => count = Some(("index", e.add_reaction(ids[0], reaction(e, args, find)?)?)),
        "set" => e.set_reaction(ids[0], at, reaction(e, args, find)?)?,
        "remove" => e.remove_reaction(ids[0], at)?,
        "clear" => e.clear_prototype(&ids)?,
        "scroll" => e.set_overflow(&ids, named(&OVERFLOWS, text(args, "overflow")).unwrap_or_default())?,
        "stay" => e.set_scroll_position(&ids, named(&POSITIONS, text(args, "position")).unwrap_or_default())?,
        "add_flow" => e.add_flow(ids[0], args["name"].as_str())?,
        "drag" => {
            let pair = |v: &Value| Vec2::new(v[0].as_f64().unwrap_or(0.) as f32, v[1].as_f64().unwrap_or(0.) as f32);
            let rule = (args.get("min").is_some() || args.get("max").is_some()).then(|| DragRule {
                min: pair(&args["min"]),
                max: pair(&args["max"]),
                snaps: args["snaps"].as_array().map(|a| a.iter().map(pair).collect()).unwrap_or_default(),
            });
            e.set_drag(&ids, rule)?;
        }
        "field" => {
            let field = match named(&FIELDS, text(args, "field")) {
                Some(kind) => Some(Field {
                    kind,
                    required: args["required"] == true,
                    min_length: args["min_length"].as_u64().unwrap_or(0).min(500) as u32,
                    error: if args.get("error").is_some() { Some(find.node_in(e, args, "error")?) } else { None },
                }),
                None => None,
            };
            e.set_field(ids[0], field)?;
        }
        "scroll_link" => e.set_scroll_linked(&ids, args["on"] != false)?,
        "states" => return Ok(Applied::of(vec![e.add_states(ids[0])?])),
        "rename_flow" => e.rename_flow(ids[0], text(args, "name"))?,
        _ => e.remove_flow(ids[0])?,
    }
    Ok(Applied { count, ..Applied::of(ids) })
}

fn show_action(a: &Action) -> Value {
    let does = match a {
        Action::Navigate { .. } => "go_to",
        Action::Back => "back",
        Action::OpenOverlay { .. } => "open_overlay",
        Action::SwapOverlay { .. } => "swap_overlay",
        Action::CloseOverlay => "close_overlay",
        Action::ScrollTo { .. } => "scroll_to",
        Action::OpenUrl { .. } => "open_url",
        Action::ChangeTo { .. } => "change_to",
        Action::CheckForm => "check_form",
        // These can be made in the app or come from Figma. The tools show them and do not write them.
        Action::SetVariable { .. } => "set_variable",
        Action::SetVariableMode { .. } => "set_variable_mode",
        Action::Conditional { .. } => "condition",
        _ => "other",
    };
    let mut out = json!({"do": does});
    if let Some(to) = target_of(a) {
        out["to"] = json!(to.0);
    }
    match a {
        Action::OpenUrl { url, .. } => out["url"] = json!(url),
        Action::Navigate { preserve_scroll: true, .. } => out["keep_scroll"] = json!(true),
        Action::OpenOverlay { position, close_on_click_outside, background, .. } => {
            out["overlay_at"] = json!(name_of(&PLACES, position).unwrap_or("custom"));
            out["close_on_click_outside"] = json!(close_on_click_outside);
            if let Some(c) = background {
                out["background"] = show_color(c);
            }
        }
        _ => {}
    }
    out
}

fn show_color(c: &Color) -> Value {
    look::show_paints(&[vds_doc::Paint::solid(*c)])
}

fn show_reaction(index: usize, r: &Reaction) -> Value {
    let (trigger, delay) = match &r.trigger {
        Trigger::OnClick => ("click", None),
        Trigger::OnDrag => ("drag", None),
        Trigger::WhileHovering => ("hover", None),
        Trigger::WhilePressing => ("press", None),
        Trigger::MouseEnter { delay_ms } => ("mouse_enter", Some(delay_ms)),
        Trigger::MouseLeave { delay_ms } => ("mouse_leave", Some(delay_ms)),
        Trigger::MouseDown { delay_ms } => ("mouse_down", Some(delay_ms)),
        Trigger::MouseUp { delay_ms } => ("mouse_up", Some(delay_ms)),
        Trigger::AfterDelay { delay_ms } => ("after_delay", Some(delay_ms)),
        Trigger::KeyPress { .. } => ("key", None),
        Trigger::InView => ("in_view", None),
        Trigger::ScrollPast { .. } => ("scroll_past", None),
        Trigger::PointerPast { .. } => ("pointer_past", None),
        Trigger::ValueChange { .. } => ("value_change", None),
        Trigger::LongPress { delay_ms } => ("long_press", Some(delay_ms)),
        Trigger::Swipe { .. } => ("swipe", None),
        Trigger::Pinch { .. } => ("pinch", None),
        Trigger::WhileFocused => ("focus", None),
        Trigger::GamepadPress { .. } => ("other", None),
    };
    let mut out = match r.actions.as_slice() {
        [one] => show_action(one),
        many => json!({"actions": many.iter().map(show_action).collect::<Vec<_>>()}),
    };
    (out["index"], out["trigger"]) = (json!(index), json!(trigger));
    if let Some(delay) = delay.filter(|d| **d > 0) {
        out["delay"] = json!(delay);
    }
    if let Trigger::KeyPress { keys } = &r.trigger {
        out["key"] = json!(keys);
    }
    match &r.trigger {
        Trigger::ScrollPast { at } => out["at"] = json!(at),
        Trigger::PointerPast { x, y } => (out["x_percent"], out["y_percent"]) = (json!(x), json!(y)),
        Trigger::ValueChange { variable } => out["variable"] = json!(variable),
        Trigger::Swipe { way } => out["way"] = json!(name_of(&SIDES, way)),
        Trigger::Pinch { apart } => out["apart"] = json!(apart),
        _ => {}
    }
    let Some(t) = &r.transition else {
        out["transition"] = json!("instant");
        return out;
    };
    let (kind, side) = match t.kind {
        TransitionKind::Dissolve => ("dissolve", None),
        TransitionKind::SmartAnimate => ("smart_animate", None),
        TransitionKind::MoveIn(d) => ("move_in", Some(d)),
        TransitionKind::MoveOut(d) => ("move_out", Some(d)),
        TransitionKind::Push(d) => ("push", Some(d)),
        TransitionKind::SlideIn(d) => ("slide_in", Some(d)),
        TransitionKind::SlideOut(d) => ("slide_out", Some(d)),
    };
    let easing = EASINGS.iter().find(|x| x.1 == t.easing).map_or("custom".into(), |x| easing_name(x.0));
    (out["transition"], out["easing"], out["duration"]) = (json!(kind), json!(easing), json!(t.duration_ms));
    if let Some(side) = side.and_then(|d| name_of(&SIDES, &d)) {
        out["direction"] = json!(side);
    }
    out
}

pub fn list(e: &Editor, args: &Value) -> EditResult<Value> {
    let page = shown_page(e, args)?;
    let mut layers = Vec::new();
    e.doc.walk(page, |n, _| {
        if n.prototype.reactions.is_empty() {
            return;
        }
        let all = n.prototype.reactions.iter().enumerate().map(|(i, r)| show_reaction(i, r));
        layers.push(json!({"id": n.id.0, "name": n.name, "interactions": all.collect::<Vec<_>>()}));
    });
    let flows = e.flows(page).into_iter().map(|f| json!({"id": f.start.0, "name": f.name}));
    let device = &e.doc.prototype_device;
    let mut out = json!({"page": page.0, "flows": flows.collect::<Vec<_>>(), "layers": layers, "device": device.preset.as_deref().unwrap_or("none")});
    if let Some(size) = device.size {
        out["device_size"] = json!([number(size.x), number(size.y)]);
    }
    if let Some(c) = &device.background {
        out["background"] = show_color(c);
    }
    Ok(out)
}

/// What `design_inspect` says about one layer.
pub fn details(e: &Editor, id: NodeId, put: &mut dyn FnMut(&str, Value)) {
    let Ok(p) = e.prototype(id) else { return };
    put("interactions", p.reactions.iter().enumerate().map(|(i, r)| show_reaction(i, r)).collect());
    if p.overflow != Overflow::None {
        put("overflow", json!(name_of(&OVERFLOWS, &p.overflow)));
    }
    let position = e.scroll_position(id);
    if position != ScrollPosition::Scrolls && !e.doc.get(id).is_some_and(|n| matches!(n.kind, NodeKind::Page { .. })) {
        put("scroll_position", json!(name_of(&POSITIONS, &position)));
    }
}
