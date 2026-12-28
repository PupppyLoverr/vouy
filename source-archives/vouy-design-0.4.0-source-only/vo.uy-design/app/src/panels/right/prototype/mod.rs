//! The Prototype tab: what happens on a click, where it leads and how it moves, starting points, scrolling and the screen.

mod actions;
mod curve;
mod flows;
mod layer;
mod menus;
mod numbers;

use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*, px};
use vouy_design_core::doc::*;
use vouy_design_core::editor::EditResult;
use vouy_design_core::ops::prototype::*;

pub use numbers::Num;

use super::{Choice, Key};
use crate::canvas::links::{Arrows, Over};
use crate::canvas::present::Show;
use crate::theme::Theme;
use crate::ui::{self, Tips, section};
use crate::workspace::Workspace;

/// A list of actions: that of the interaction, or a branch of the condition at a place in it.
/// The branch after the last one is what happens otherwise.
pub type List = Option<(u8, u8)>;

/// The place of an action in the open interaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Spot {
    pub list: List,
    pub at: u8,
}

/// The text fields of this tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Text {
    Url(Spot),
    Value(Spot),
    /// The condition of a branch.
    Test(u8, u8),
    Curve,
    Flow(NodeId),
}

/// The lists of this tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Trigger,
    Action(Spot),
    AddAction(List),
    Target(Spot),
    Place(Spot),
    Variable(Spot),
    Mode(Spot),
    Motion,
    Curve,
    Scrolling,
    Device,
    /// The direction of a swipe or a pinch.
    Way,
    /// The variable a value change waits for.
    Watch,
    Drag,
    Field,
    ErrorLayer,
}

/// What the window remembers for prototypes.
#[derive(Default)]
pub struct Proto {
    /// The interaction that is unfolded, or that all are folded.
    pub open: Option<(NodeId, Option<usize>)>,
    /// The arrow that was picked on the canvas.
    pub arrow: Option<(NodeId, usize)>,
    pub arrows: Arrows,
    pub over: Option<Over>,
    /// The next key becomes the key of the open interaction.
    pub listening: Option<gpui::Subscription>,
    /// Keeps the graph still while a point of it is dragged.
    pub graph: Option<(f32, f32)>,
    pub show: Option<Box<Show>>,
}

pub fn list_of(r: &Reaction, list: List) -> Option<&Vec<Action>> {
    let Some((at, branch)) = list else { return Some(&r.actions) };
    match r.actions.get(at as usize)? {
        Action::Conditional { branches, otherwise } => Some(branches.get(branch as usize).map_or(otherwise, |b| &b.1)),
        _ => None,
    }
}

pub fn list_mut(r: &mut Reaction, list: List) -> Option<&mut Vec<Action>> {
    let Some((at, branch)) = list else { return Some(&mut r.actions) };
    match r.actions.get_mut(at as usize)? {
        Action::Conditional { branches, otherwise } => Some(match branches.get_mut(branch as usize) {
            Some(b) => &mut b.1,
            None => otherwise,
        }),
        _ => None,
    }
}

pub fn action_of(r: &Reaction, spot: Spot) -> Option<&Action> {
    list_of(r, spot.list)?.get(spot.at as usize)
}

pub fn action_mut(r: &mut Reaction, spot: Spot) -> Option<&mut Action> {
    list_mut(r, spot.list)?.get_mut(spot.at as usize)
}

impl Workspace {
    pub fn prototype_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let ids = self.ed.top_selection();
        if ids.is_empty() {
            return vec![self.flow_section(window, cx), self.device_section(window, cx)];
        }
        let mut out = Vec::new();
        if let [id] = ids.as_slice() {
            if screen_of(&self.ed.doc, *id) == Some(*id) {
                out.push(self.start_section(*id, window, cx));
            }
            out.push(self.link_section(*id, window, cx));
            out.extend(self.behaviour_section(*id, window, cx));
        } else {
            out.push(self.many_section(&ids, cx));
        }
        out.extend(self.scroll_section(&ids, cx));
        out
    }

    /// Interactions belong to one layer. For several only taking them away makes sense.
    fn many_section(&mut self, ids: &[NodeId], cx: &mut Context<Self>) -> AnyElement {
        let count: usize = ids.iter().filter_map(|id| self.ed.prototype(*id).ok()).map(|p| p.reactions.len()).sum();
        let mut rows = vec![note("Select one layer to change what it does.", cx)];
        if count > 0 {
            let label = if count == 1 { "Remove 1 interaction".to_string() } else { format!("Remove {count} interactions") };
            rows.push(
                ui::button("links-clear", label, false, cx)
                    .debug_selector(|| "links-clear".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.settle(cx);
                        let ids = this.ed.top_selection();
                        let done = this.ed.clear_prototype(&ids);
                        this.check(done, cx);
                    }))
                    .into_any_element(),
            );
        }
        section("Interactions", None, rows, cx)
    }

    /// Which interaction of the layer is unfolded. A single one always starts that way.
    pub fn open_at(&self, id: NodeId) -> Option<usize> {
        let count = self.ed.prototype(id).map_or(0, |p| p.reactions.len());
        let at = match self.proto.open {
            Some((of, at)) if of == id => at,
            _ => (count == 1).then_some(0),
        };
        at.filter(|at| *at < count)
    }

    /// The unfolded interaction of the selected layer.
    pub fn open_link(&self) -> Option<(NodeId, usize, Reaction)> {
        let ids = self.ed.top_selection();
        let [id] = ids.as_slice() else { return None };
        let at = self.open_at(*id)?;
        Some((*id, at, self.ed.prototype(*id).ok()?.reactions.get(at)?.clone()))
    }

    /// Changes the unfolded interaction as one undo step.
    pub fn change_link(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Reaction)) -> bool {
        self.settle(cx);
        let Some((id, at, mut r)) = self.open_link() else { return false };
        f(&mut r);
        let done = self.ed.set_reaction(id, at, r);
        self.check(done, cx).is_some()
    }

    /// Changes it for as long as a value is dragged or typed. `f` gets the interaction from before.
    pub fn drag_link(&mut self, f: impl FnOnce(&mut Reaction)) {
        self.ed.cancel_live();
        let Some((id, at, mut r)) = self.open_link() else { return };
        f(&mut r);
        // The values are kept within their limits, so this only fails for a layer that is gone.
        let _ = self.ed.preview_reaction(id, at, r);
    }

    pub fn choose_proto(&self, pick: Pick, value: impl Into<SharedString>, tip: &'static str, cx: &mut Context<Self>) -> AnyElement {
        div().flex().flex_1().min_w_0().debug_selector(|| format!("pick-{pick:?}")).child(self.choose(Choice::Proto(pick), value, tip, cx)).into_any_element()
    }

    /// A field for words. What is typed counts when it is left or with Enter.
    fn text_box(&mut self, text: Text, shown: &str, empty: &'static str, tip: &'static str, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.field(Key::Proto(text), shown, window, cx);
        field.update(cx, |f, _| f.set_placeholder(empty));
        ui::field_box(SharedString::from(format!("{text:?}")), cx)
            .debug_selector(|| format!("text-{text:?}"))
            .tip(tip)
            .child(div().flex_1().min_w_0().child(field))
            .into_any_element()
    }

    /// Takes what was typed into one of the text fields.
    pub fn proto_typed(&mut self, text: Text, typed: &str, cx: &mut Context<Self>) {
        self.edited = None;
        match text {
            Text::Flow(start) => {
                if self.ed.doc.flows.iter().any(|f| f.start == start && f.name != typed) {
                    let done = self.ed.rename_flow(start, typed);
                    self.check(done, cx);
                }
            }
            Text::Url(spot) => self.set_typed(cx, |r| {
                if let Some(Action::OpenUrl { url, .. }) = action_mut(r, spot) {
                    *url = with_scheme(typed);
                }
            }),
            Text::Curve => match read_curve(typed) {
                Some(curve) => self.set_typed(cx, |r| {
                    if let Some(t) = &mut r.transition {
                        t.easing = Easing::Bezier(curve);
                    }
                }),
                None => self.say("Type four numbers, such as 0.3, 0, 0.2, 1. The first and the third are from 0 to 1.", true, cx),
            },
            Text::Value(spot) => {
                let words = self.open_link().is_some_and(|(_, _, r)| match action_of(&r, spot) {
                    Some(Action::SetVariable { variable, .. }) => self.ed.doc.variables.get(variable).is_some_and(|v| v.kind == VariableKind::String),
                    _ => false,
                });
                // Plain words are a text, also without quotes.
                let plain = words && !typed.is_empty() && !typed.contains(['"', '{', '}', '$']);
                if let Some(value) = if plain { Some(Expression::text(typed)) } else { self.expression(typed, cx) } {
                    self.set_typed(cx, |r| {
                        if let Some(Action::SetVariable { value: old, .. }) = action_mut(r, spot) {
                            *old = value;
                        }
                    });
                }
            }
            Text::Test(at, branch) => {
                if let Some(test) = self.expression(typed, cx) {
                    self.set_typed(cx, |r| {
                        if let Some(Action::Conditional { branches, .. }) = r.actions.get_mut(at as usize)
                            && let Some(b) = branches.get_mut(branch as usize)
                        {
                            b.0 = test;
                        }
                    });
                }
            }
        }
    }

    /// Leaving a field comes from [`Workspace::settle`] too, so this must not settle again.
    fn set_typed(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Reaction)) {
        let Some((id, at, old)) = self.open_link() else { return };
        let mut r = old.clone();
        f(&mut r);
        if r != old {
            let done = self.ed.set_reaction(id, at, r);
            self.check(done, cx);
        }
    }

    fn expression(&mut self, typed: &str, cx: &mut Context<Self>) -> Option<Expression> {
        let vars = &self.ed.doc.variables;
        let find = |name: &str| vars.values().find(|v| v.name == name).or_else(|| vars.values().find(|v| v.name.eq_ignore_ascii_case(name)));
        match parse_expression(typed, &|name| find(name).map(|v| v.id.clone())) {
            Ok(e) => Some(e),
            Err(e) => {
                self.say(format!("{e}. Write names of variables in braces and texts in quotes."), true, cx);
                None
            }
        }
    }

    pub fn written(&self, e: &Expression) -> String {
        e.to_source(&|id| self.ed.doc.variables.get(id).map(|v| v.name.clone()))
    }

    pub fn name_of_layer(&self, id: NodeId) -> String {
        self.ed.doc.get(id).map(|n| n.name.clone()).unwrap_or_else(|| "Missing layer".into())
    }
}

/// A web address without its beginning is meant to be a safe one.
fn with_scheme(typed: &str) -> String {
    if typed.contains("://") || typed.is_empty() { typed.into() } else { format!("https://{typed}") }
}

pub fn read_curve(text: &str) -> Option<[f32; 4]> {
    let inner = text.trim().trim_start_matches("cubic-bezier").trim().trim_start_matches('(').trim_end_matches(')');
    let parts: Vec<f32> = inner.split([',', ' ']).filter(|p| !p.is_empty()).map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let c: [f32; 4] = parts.try_into().ok()?;
    let fine = [c[0], c[2]].iter().all(|x| (0. ..=1.).contains(x)) && [c[1], c[3]].iter().all(|y| (-10. ..=10.).contains(y));
    fine.then_some(c)
}

/// A quiet line of text that explains something.
pub fn note(text: impl Into<SharedString>, cx: &gpui::App) -> AnyElement {
    div().text_size(px(12.5)).text_color(Theme::get(cx).faint).child(text.into()).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_read_the_way_css_writes_them() {
        assert_eq!(read_curve("0.3, 0, 0.2, 1"), Some([0.3, 0., 0.2, 1.]));
        assert_eq!(read_curve("cubic-bezier(.34, 1.56, .64, 1)"), Some([0.34, 1.56, 0.64, 1.]));
        assert_eq!(read_curve("0 0 1 1"), Some([0., 0., 1., 1.]));
        for bad in ["", "1, 2", "2, 0, 0, 1", "0, 99, 0, 1", "a, b, c, d", "0, NaN, 0, 1"] {
            assert_eq!(read_curve(bad), None, "{bad}");
        }
    }

    #[test]
    fn addresses_get_their_beginning() {
        assert_eq!(with_scheme("vo.uy"), "https://vo.uy");
        assert_eq!(with_scheme("http://vo.uy"), "http://vo.uy");
        assert_eq!(with_scheme("ftp://vo.uy"), "ftp://vo.uy");
    }
}
