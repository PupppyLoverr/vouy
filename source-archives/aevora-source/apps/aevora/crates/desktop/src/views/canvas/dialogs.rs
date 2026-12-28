use super::actions::web_address;
use super::live::look_up;
use super::scene::Overlay;
use super::view::CanvasView;
use crate::kit::{self, Answer, Btn, Dialog, Field, Item, Row, Txt, confirm, menu_title, submitted};
use crate::route::icon_of;
use crate::shell::Shell;
use crate::theme::{Level, raised_frame, theme};
use core_model::canvas::{Edge, End, Kind, Node, ShapeKind, TextSize};
use core_model::projects::Tint;
use core_model::{Id, Ref, RefKind, search};
use eframe::egui;
use egui::{Align, Area, Key, Layout, Margin, Order, Pos2, Ui, Vec2, pos2, vec2};

/// Something that waits for the person before it goes on.
pub enum Ask {
    /// A connector was let go over nothing. What should be there?
    Connected {
        edge: Box<Edge>,
        at: Pos2,
    },
    /// Topics that were placed by hand would move.
    Tidy {
        topic: Id,
        whole: bool,
        count: usize,
    },
    Link {
        at: Option<(f64, f64)>,
        address: String,
        refused: bool,
    },
    /// Which thing of the workspace to show on the canvas.
    Pick {
        at: Option<(f64, f64)>,
        query: String,
        row: usize,
    },
}

const LINK: &str = "canvas link";
const PICK: &str = "canvas pick";

pub const OFFER: &str = "canvas offer";

/// A place for something of this size next to a point, on the side with room.
fn near_point(at: Pos2, size: Vec2, room: egui::Rect) -> Pos2 {
    let room = room.shrink(8.0);
    let along = |at: f32, size: f32, low: f32, high: f32| {
        let (after, before) = (at + 8.0, at - 8.0 - size);
        let place = if after + size > high && before >= low { before } else { after };
        place.min(high - size).max(low)
    };
    pos2(along(at.x, size.x, room.min.x, room.max.x), along(at.y, size.y, room.min.y, room.max.y))
}

impl CanvasView {
    pub(super) fn ask_link(&mut self, shell: &Shell, at: Option<(f64, f64)>) {
        kit::focus(&shell.ctx, Field::new(LINK, "").id(), "");
        self.ask = Some(Ask::Link { at, address: String::new(), refused: false });
    }

    pub(super) fn ask_reference(&mut self, shell: &Shell, at: Option<(f64, f64)>) {
        kit::focus(&shell.ctx, Field::new(PICK, "").id(), "");
        self.ask = Some(Ask::Pick { at, query: String::new(), row: 0 });
    }

    /// Forgets the offer to make something at the end of a connector.
    pub(super) fn drop_offer(&mut self) {
        if matches!(self.ask, Some(Ask::Connected { .. })) {
            self.ask = None;
            self.overlay = Overlay::default();
        }
    }

    pub(super) fn dialogs(&mut self, shell: &mut Shell) {
        let Some(ask) = self.ask.take() else { return };
        self.ask = match ask {
            Ask::Connected { edge, at } => self.offer(shell, edge, at),
            Ask::Tidy { topic, whole, count } => self.confirm_tidy(shell, topic, whole, count),
            Ask::Link { at, address, refused } => self.link_dialog(shell, at, address, refused),
            Ask::Pick { at, query, row } => self.pick_dialog(shell, at, query, row),
        };
        if self.ask.is_none() && self.typing.is_none() && shell.ctx.memory(|m| m.focused()).is_none() {
            self.take_keyboard(shell);
        }
    }

    fn confirm_tidy(&mut self, shell: &mut Shell, topic: Id, whole: bool, count: usize) -> Option<Ask> {
        let title = if whole { "Tidy the whole map" } else { "Tidy this branch" };
        let topics = super::live::count(count, "topic");
        let text = format!("You placed topics in this map by hand. {topics} will move. You can undo this.");
        match confirm(&shell.ctx.clone(), "tidy map", title, &text, "Tidy", false) {
            Answer::Waiting => return Some(Ask::Tidy { topic, whole, count }),
            Answer::Yes => self.tidy(shell, &topic, whole),
            Answer::No => {}
        }
        None
    }

    fn link_dialog(
        &mut self,
        shell: &mut Shell,
        at: Option<(f64, f64)>,
        mut address: String,
        mut refused: bool,
    ) -> Option<Ask> {
        let mut add = false;
        let open = Dialog::new("canvas link", "Add a link").show(&shell.ctx.clone(), |ui| {
            let field =
                Field::new(LINK, "example.org/page").name("Web address").lined().icon("link").show(ui, &mut address);
            hold(ui, &field, &address);
            if field.changed() {
                refused = false;
            }
            add |= submitted(ui, &field);
            ui.add_space(6.0);
            let note = if refused {
                "This is not a web address."
            } else {
                "Only the address is kept. The page is not loaded."
            };
            let note = Txt::new(note).size(12.0);
            if refused { note.color(theme().danger) } else { note.faint() }.show(ui);
            ui.add_space(14.0);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), |ui| {
                add |= Btn::primary("Add link").enabled(!address.trim().is_empty()).show(ui).clicked();
            });
        });
        if add {
            if self.add_link(shell, &address, at) {
                return None;
            }
            refused = web_address(&address).is_none();
            kit::focus(&shell.ctx, Field::new(LINK, "").id(), &address);
        }
        open.then_some(Ask::Link { at, address, refused })
    }

    fn pick_dialog(
        &mut self,
        shell: &mut Shell,
        at: Option<(f64, f64)>,
        mut query: String,
        mut row: usize,
    ) -> Option<Ask> {
        let found = self.things_to_pick(shell, &query);
        let mut chosen = None;
        let ctx = shell.ctx.clone();
        let step = ctx.input_mut(|i| {
            let down = i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
            let up = i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
            i32::from(down) - i32::from(up)
        });
        row = row.saturating_add_signed(step as isize).min(found.len().saturating_sub(1));
        let title = format!("Add something from {}", core_model::brand::NAME);
        let open = Dialog::new("canvas pick", &title).width(520.0).top().show(&ctx, |ui| {
            let hint = "Search notes, documents, tasks, events and projects";
            let field = Field::new(PICK, hint).lined().icon("search").show(ui, &mut query);
            hold(ui, &field, &query);
            if field.changed() {
                row = 0;
            }
            if submitted(ui, &field) {
                chosen = found.get(row).cloned();
            }
            ui.add_space(8.0);
            if found.is_empty() {
                ui.add_space(16.0);
                ui.vertical_centered(|ui| Txt::new("Nothing with this name.").muted().show(ui));
                ui.add_space(16.0);
            }
            for (n, target) in found.iter().enumerate() {
                if pick_row(ui, shell, target, n == row) {
                    chosen = Some(target.clone());
                }
            }
        });
        if let Some(target) = chosen {
            let title = shell.name_of(&target).unwrap_or_default();
            self.add_reference(shell, target, title, at);
            return None;
        }
        open.then_some(Ask::Pick { at, query, row })
    }

    fn things_to_pick(&self, shell: &Shell, query: &str) -> Vec<Ref> {
        const MOST: usize = 8;
        let not_this = |r: &Ref| r.kind != RefKind::Canvas || Some(&r.id) != self.id.as_ref();
        if query.trim().is_empty() {
            return shell.recent().into_iter().filter(not_this).take(MOST).collect();
        }
        let hits = search::titles(&shell.ws, query, MOST + 1).into_iter().map(|h| h.target);
        hits.filter(not_this).take(MOST).collect()
    }

    /// The small menu at the loose end of a new connector.
    fn offer(&mut self, shell: &mut Shell, edge: Box<Edge>, at: Pos2) -> Option<Ask> {
        let is_gone = |id: &Id| self.board(shell).is_none_or(|b| b.node(id).is_none());
        if edge.from.node().is_some_and(is_gone) {
            self.overlay = Overlay::default();
            return None;
        }
        let ctx = shell.ctx.clone();
        let mut made: Option<Option<(Kind, Tint)>> = None;
        let id = egui::Id::unique(OFFER);
        let size = ctx.memory(|m| m.area_rect(id)).map_or(vec2(206.0, 190.0), |r| r.size());
        let place = near_point(at, size, self.area());
        let area = Area::new(id).order(Order::Foreground).fixed_pos(place).constrain_to(self.area());
        let shown = area.show(&ctx, |ui| {
            raised_frame(ui, Margin::same(6), 14, Level::Two, |ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                menu_title(ui, "Connect to a new");
                let text = String::new;
                let shape = self.defaults.shape;
                let choices = [
                    ("card", "Card", Kind::Card { title: text(), text: text() }, Tint::Neutral),
                    ("sticky", "Sticky note", Kind::Sticky { text: text() }, self.defaults.sticky),
                    ("text", "Text", Kind::Text { text: text(), size: TextSize::Medium }, Tint::Neutral),
                    ("shape", "Shape", Kind::Shape { shape, text: text(), filled: true }, Tint::Neutral),
                    (
                        "diamond",
                        "Decision",
                        Kind::Shape { shape: ShapeKind::Diamond, text: text(), filled: true },
                        Tint::Neutral,
                    ),
                ];
                for (icon, label, kind, tint) in choices {
                    if Item::new(label).icon(icon).show(ui) {
                        made = Some(Some((kind, tint)));
                    }
                }
                kit::menu_line(ui);
                if Item::new("Leave the end here").icon("connector").show(ui) {
                    made = Some(None);
                }
            });
        });
        let within = shown.response.rect;
        let away =
            ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_none_or(|p| !within.contains(p)));
        if away || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            self.overlay = Overlay::default();
            return None;
        }
        let Some(kind) = made else { return Some(Ask::Connected { edge, at }) };
        self.overlay = Overlay::default();
        self.finish_offer(shell, *edge, kind);
        None
    }

    fn finish_offer(&mut self, shell: &mut Shell, edge: Edge, kind: Option<(Kind, Tint)>) {
        let End::Point { x, y } = edge.to else { return };
        let Some((kind, tint)) = kind else {
            let id = edge.id.clone();
            self.edit(shell, "Connect", |d| d.put_edge(edge));
            (self.selected, self.wires) = (Vec::new(), vec![id]);
            return;
        };
        let (w, h) = super::actions::new_size(&kind);
        // The new thing starts at the end of the line, on the far side.
        let from = edge.from.node().and_then(|id| self.board(shell)?.node(id)).map_or((x, y), Node::center);
        let (dx, dy) = (x - from.0, y - from.1);
        let corner = if dx.abs() >= dy.abs() {
            (if dx > 0.0 { x } else { x - w }, y - h / 2.0)
        } else {
            (x - w / 2.0, if dy > 0.0 { y } else { y - h })
        };
        let node = Node::new(kind, corner.0, corner.1).tinted(tint);
        if let Some(id) = self.add(shell, "Add connected object", node, Some(edge)) {
            self.type_in_new(shell, &id, true);
        }
    }
}

/// The field of a dialog has the keyboard unless something else took it. A
/// dialog is laid out once before it is seen, and nothing can have the keyboard then.
fn hold(ui: &Ui, field: &egui::Response, text: &str) {
    if !field.has_focus() && !field.lost_focus() && ui.memory(|m| m.focused()).is_none() {
        kit::focus(ui.ctx(), field.id, text);
    }
}

fn pick_row(ui: &mut Ui, shell: &Shell, target: &Ref, on: bool) -> bool {
    let t = theme();
    let live = look_up(shell, target, "");
    let label = format!("{}: {}", target.kind.label(), live.title);
    let row = Row::new(("pick", &target.id), &label).height(50.0).pad(10.0).selected(on);
    row.show(ui, |ui, _| {
        let (rect, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
        crate::icons::paint(
            ui.painter(),
            icon_of(target.kind),
            rect.center(),
            17.0,
            live.color.unwrap_or(t.muted),
            false,
        );
        ui.add_space(6.0);
        ui.with_layout(Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(5.0);
            Txt::new(&live.title).medium().one_line().show(ui);
            Txt::new(&live.line).size(12.0).faint().one_line().show(ui);
        });
    })
    .clicked()
}
