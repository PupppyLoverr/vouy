//! The right side while the tool Effects is open: the settings of the chosen effect, or of the chosen step of the graph
//! with what feeds it and what it feeds.

use gpui::{AnyElement, AnyView, App, AppContext, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_core::model::{Blend, Clip, Graph, Node, NodeKind};
use vv_core::{Command, Id, Param, Value};

use crate::nodes::graph::{self, def_of, find, inputs};
use crate::nodes::{change, name_of, owner};
use crate::registry;
use crate::shows;
use crate::state::app;
use crate::theme::{Sizes, Theme};
use crate::ui::{Choose, Phase, Scroller, Tone, hint, list_row, nth, number, property_row, scroll_area, select, toast, toggle, v};

pub fn view(window: &mut Window, cx: &mut App) -> AnyView {
    let row = crate::asks::inspector::effect_side(window, cx);
    let settings = crate::asks::inspector::rows(settings_of_the_step, window, cx);
    cx.new(|cx| {
        cx.observe(&app(cx), |_, _, cx| {
            tell(cx);
            cx.notify();
        })
        .detach();
        Side { row, settings, scroller: Scroller::new() }
    })
    .into()
}

struct Side {
    row: Option<AnyView>,
    settings: Option<AnyView>,
    scroller: Scroller,
}

/// The clip, its graph and the chosen step.
fn step(cx: &App) -> Option<(std::sync::Arc<Clip>, std::sync::Arc<Graph>, Option<Id>)> {
    let c = owner(cx)?;
    let g = c.graph.clone()?;
    let id = match shows::steps(c.id, cx)[..] {
        [id] => find(&g, id).map(|n| n.id),
        _ => None,
    };
    Some((c, g, id))
}

fn settings_of_the_step(cx: &App) -> Vec<(Id, String, Option<&'static str>)> {
    let Some((c, g, Some(id))) = step(cx) else { return vec![] };
    let params = find(&g, id).and_then(|n| def_of(&n.kind)).map(|d| d.params.iter()).into_iter().flatten();
    params.map(|p| (c.id, format!("node.{id}.{}", p.key), None)).collect()
}

/// The steps in the order in which the picture goes through them.
fn in_order(g: &Graph) -> Vec<&Node> {
    let mut all: Vec<&Node> = g.nodes.iter().collect();
    all.sort_by(|a, b| a.position[0].total_cmp(&b.position[0]).then(a.position[1].total_cmp(&b.position[1])));
    all
}

/// Says in the head of the right side which step is chosen.
fn tell(cx: &mut App) {
    let Some((c, g, id)) = step(cx) else { return };
    let said = id.and_then(|id| {
        let all = in_order(&g);
        let at = all.iter().position(|n| n.id == id)?;
        Some((name_of(all[at], &c), format!("Step {} of {} on {}", at + 1, all.len(), c.name).into()))
    });
    registry::set_chosen("effects", said, cx);
}

/// Changes a setting of a step that has no definition: Mix and Matte.
fn set(clip: Id, node: Id, key: &'static str, value: Value, phase: Phase, cx: &mut App) {
    app(cx).update(cx, |s, cx| {
        let Some(g) = s.sequence().find_clip(clip).and_then(|(_, c)| c.graph.clone()) else { return };
        let mut g = (*g).clone();
        let Some(n) = g.nodes.iter_mut().find(|n| n.id == node) else { return };
        n.params.insert(key.into(), Param::from(value));
        s.slide("Change a step", vec![Command::SetGraph { clip, graph: Some(g.into()) }], phase, cx).ok();
    });
}

fn names(all: impl IntoIterator<Item = SharedString>) -> Vec<Choose> {
    all.into_iter().map(|label| Choose { label, ..Default::default() }).collect()
}

fn own_settings(clip: Id, n: &Node) -> Vec<AnyElement> {
    let id = n.id;
    let get = |k: &str| n.params.get(k).map(|p| p.value.clone());
    match n.kind {
        NodeKind::Merge => {
            let mode = get("mode").map(|v| v.text()).unwrap_or_default();
            let on = Blend::ALL.iter().position(|b| b.key() == mode).unwrap_or(0);
            let blend = select("mode", names(Blend::ALL.iter().map(|b| b.label().into())), Some(on), move |i, _, cx| {
                set(clip, id, "mode", Blend::ALL[i].key().into(), Phase::Done, cx)
            });
            let mix = number("mix", get("mix").map_or(100., |v| v.num())).range(0., 100.).decimals(0).unit("%").default(100.);
            vec![
                property_row("mode", "Mixes as").value(blend).into_any_element(),
                property_row("mix", "Strength").value(mix.on_change(move |v, phase, _, cx| set(clip, id, "mix", v.into(), phase, cx))).into_any_element(),
            ]
        }
        NodeKind::Matte => {
            const FROM: [(&str, &str); 5] = [("alpha", "What is not empty"), ("luma", "Bright parts"), ("red", "Red"), ("green", "Green"), ("blue", "Blue")];
            let from = get("channel").map(|v| v.text()).unwrap_or_default();
            let on = FROM.iter().position(|f| f.0 == from).unwrap_or(0);
            let made = select("channel", names(FROM.map(|f| f.1.into())), Some(on), move |i, _, cx| set(clip, id, "channel", FROM[i].0.into(), Phase::Done, cx));
            let turned = get("invert").is_some_and(|v| v.bool());
            let turn = toggle("invert", turned).on_change(move |on, _, cx| set(clip, id, "invert", Value::Bool(on), Phase::Done, cx));
            vec![property_row("channel", "White is").value(made).into_any_element(), property_row("invert", "Inside out").value(turn).into_any_element()]
        }
        _ => vec![],
    }
}

/// Where a step takes its pictures from, so that steps can be joined without the pointer.
fn feeds(c: &Clip, g: &Graph, n: &Node) -> Vec<AnyElement> {
    let to = n.id;
    let can: Vec<Id> = in_order(g).into_iter().filter(|o| !graph::upstream(g, o.id).contains(&to)).map(|o| o.id).collect();
    inputs(&n.kind)
        .iter()
        .enumerate()
        .map(|(port, name)| {
            let labels = std::iter::once("Nothing".into()).chain(can.iter().filter_map(|id| find(g, *id)).map(|o| name_of(o, c)));
            let now = n.inputs.get(port).copied().flatten();
            let on = now.and_then(|id| can.iter().position(|c| *c == id)).map_or(0, |i| i + 1);
            let can = can.clone();
            let pick = select(nth("feeds", port as u64), names(labels), Some(on), move |i, _, cx| {
                let label = if i == 0 { "Cut the line" } else { "Join two steps" };
                let done = change(label, cx, |g| match i {
                    0 => {
                        graph::cut(g, to, port);
                        Ok(())
                    }
                    i => graph::connect(g, can[i - 1], to, port),
                });
                if let Some(Err(why)) = done {
                    toast(Tone::Warn, why, cx);
                }
            });
            // A long name of a clip gives way to the label.
            property_row(nth("feeds", port as u64), *name).value(div().min_w_0().max_w_full().child(pick)).into_any_element()
        })
        .collect()
}

impl Render for Side {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, z) = (*Theme::get(cx), *Sizes::get(cx));
        let Some((c, g, id)) = step(cx) else {
            return div().size_full().children(self.row.clone()).into_any_element();
        };
        let line = || div().my(z.gap_rows).h(px(1.)).w_full().bg(t.line).into_any_element();
        let mut rows: Vec<AnyElement> = vec![];
        match id.and_then(|id| find(&g, id)) {
            None => {
                let clip = c.id;
                rows.extend(in_order(&g).into_iter().map(|n| {
                    let id = n.id;
                    let row = list_row(nth("step", id), name_of(n, &c)).fact(graph::sort(n)).on_click(move |_, _, cx| shows::choose(clip, vec![id], cx));
                    div().mx(px(-8.)).child(row).into_any_element()
                }));
            }
            Some(n) => {
                if def_of(&n.kind).is_some_and(|d| !d.params.is_empty()) {
                    rows.push(div().w_full().children(self.settings.clone()).into_any_element());
                    rows.push(line());
                }
                let own = own_settings(c.id, n);
                if !own.is_empty() {
                    rows.extend(own);
                    rows.push(line());
                }
                rows.extend(feeds(&c, &g, n));
                let value = |text: String| z.body.on(div()).truncate().text_color(t.text).child(text);
                let gives = if n.kind == NodeKind::Matte { "A matte" } else { "A picture" };
                rows.push(property_row("gives", "Gives").value(value(gives.into())).into_any_element());
                let mut used: Vec<String> = graph::used_by(&g, n.id).into_iter().map(|o| name_of(o, &c).to_string()).collect();
                if g.output == n.id {
                    used.push("The film".into());
                }
                if used.is_empty() {
                    rows.push(hint("No step uses this one, so it is not in the film.", cx).into_any_element());
                } else {
                    rows.push(property_row("used", "Used by").value(value(used.join(", "))).into_any_element());
                }
            }
        }
        // The list scrolls on its own, and the controls stand out of the column by the room around their text.
        let list = v().px(px(8.)).pt(z.gap_rows).children(rows);
        div().h_full().mx(px(-8.)).child(scroll_area("step").track(&self.scroller).on(t.stage).child(list)).into_any_element()
    }
}
