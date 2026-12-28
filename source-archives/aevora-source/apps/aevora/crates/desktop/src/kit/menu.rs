use super::{Field, Txt, appear, chip, focused_by_key, row_ring};
use crate::icons;
use crate::theme::{Level, raised_frame, theme};
use eframe::egui;
use egui::containers::menu::SubMenu;
use egui::{
    Color32, CornerRadius, Frame, Id, Key, Margin, Modifiers, Popup, PopupCloseBehavior, RectAlign, Response, Role,
    ScrollArea, Sense, Stroke, Ui, WidgetInfo, pos2, vec2,
};

/// Shows `content` on a raised surface, with a scroll bar when the window is
/// too low for all of it.
fn fill<R>(ui: &mut Ui, width: f32, pad: i8, content: impl FnOnce(&mut Ui) -> R) -> R {
    appear(ui, ui.layer_id().id);
    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
    let list = ui.layer_id().id.with("items");
    ui.data_mut(|d| d.insert_temp(list, Items::default()));
    let inner = raised_frame(ui, Margin::same(pad), 10, Level::Two, |ui| {
        ui.set_width(width);
        let most = (ui.ctx().content_rect().height() - 24.0 - 2.0 * f32::from(pad)).max(80.0);
        ui.set_max_height(most);
        // A menu that goes on shows it before the pointer is there.
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.5;
        let scroll = ScrollArea::vertical().max_height(most).show(ui, |ui| {
            ui.set_width(width);
            content(ui)
        });
        scroll.inner
    })
    .inner;
    move_by_key(ui, list);
    inner
}

/// The lines of a menu in this frame, for the keys that egui does not know.
#[derive(Clone, Default)]
struct Items {
    list: Vec<(Id, String)>,
    /// Down was pressed in the field over them.
    enter: bool,
}

/// Home, End and the first letters of a line. egui does the arrows.
fn move_by_key(ui: &Ui, list: Id) {
    let Some(Items { list, enter }) = ui.data(|d| d.get_temp::<Items>(list)) else { return };
    let at = ui.memory(|m| m.focused()).and_then(|id| list.iter().position(|item| item.0 == id));
    let last = list.len().saturating_sub(1);
    let next = if enter {
        Some(0)
    } else if let Some(at) = at {
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let typed = ui.input(|i| {
            i.events.iter().find_map(|event| match event {
                egui::Event::Text(text) if !text.trim().is_empty() => Some(text.to_lowercase()),
                _ => None,
            })
        });
        if pressed(Key::Home) {
            Some(0)
        } else if pressed(Key::End) {
            Some(last)
        } else {
            typed.and_then(|text| {
                (1..=list.len()).map(|n| (at + n) % list.len()).find(|i| list[*i].1.starts_with(&text))
            })
        }
    } else {
        None
    };
    if let Some((id, _)) = next.and_then(|next| list.get(next)) {
        ui.memory_mut(|m| m.request_focus(*id));
        ui.ctx().request_repaint();
    }
}

/// Gives the keyboard to the first line of a menu that a key opened.
pub fn enter_menu(ui: &Ui) {
    let list = ui.layer_id().id.with("items");
    ui.data_mut(|d| d.get_temp_mut_or_default::<Items>(list).enter = true);
}

/// The field at the top of a menu or a popover: no box, and a line under it.
/// It has the keyboard when the menu opens. Down goes to the lines under it.
pub fn menu_field(ui: &mut Ui, id: Id, hint: &str, text: &mut String) -> Response {
    let field = Field::new(id, hint).bare().height(34.0).inset(7.0);
    let own = field.id();
    let shown = id.with("shown");
    let pass = ui.ctx().cumulative_pass_nr();
    // A pass that only measures does not keep the keyboard.
    let sizing = ui.is_sizing_pass();
    let (last, measured) = ui.data(|d| d.get_temp::<(u64, bool)>(shown)).unwrap_or_default();
    if last + 1 < pass || measured {
        super::focus(ui.ctx(), own, text);
    }
    ui.data_mut(|d| d.insert_temp(shown, (pass, sizing)));
    let down = ui.memory(|m| m.has_focus(own)) && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
    let response = field.show(ui, text);
    if down {
        let list = ui.layer_id().id.with("items");
        ui.data_mut(|d| d.get_temp_mut_or_default::<Items>(list).enter = true);
    }
    across(ui, response.rect.max.y);
    ui.add_space(6.0);
    response
}

/// Whether Down was pressed in the field of this menu, for a menu where that
/// leads to something else than its first line.
pub fn left_field(ui: &Ui) -> bool {
    let list = ui.layer_id().id.with("items");
    ui.data_mut(|d| std::mem::take(&mut d.get_temp_mut_or_default::<Items>(list).enter))
}

/// A line over the whole width of a menu.
fn across(ui: &Ui, y: f32) {
    let sides = ui.max_rect().x_range().expand(5.0);
    let painter = ui.painter().with_clip_rect(ui.clip_rect().expand2(vec2(6.0, 0.0)));
    painter.hline(sides, y, Stroke::new(1.0, theme().line));
}

/// A line of a menu that opens a deeper one beside it. Right goes in and Left
/// comes back.
pub fn submenu<R>(ui: &mut Ui, item: Item, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let id = ui.next_auto_id();
    let open = Popup::is_id_open(ui.ctx(), SubMenu::id_from_widget_id(id));
    let response = item.draw(ui, true, open);
    let style = |style: &mut egui::Style| {
        style.spacing.menu_margin = Margin::ZERO;
        style.visuals.window_fill = Color32::TRANSPARENT;
        style.visuals.window_stroke = Stroke::NONE;
        style.visuals.popup_shadow = egui::Shadow::NONE;
    };
    let config =
        egui::containers::menu::MenuConfig::new().style(style).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    SubMenu::new().config(config).show(ui, &response, |ui| fill(ui, width, 5, content)).map(|shown| shown.inner)
}

/// A menu that opens from a button. It closes when an item is chosen, on
/// Escape, or on a click elsewhere.
pub fn menu<R>(opener: &Response, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    Popup::menu(opener)
        .align(RectAlign::BOTTOM_START)
        .gap(4.0)
        .frame(Frame::NONE)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| fill(ui, width, 5, content))
        .map(|shown| shown.inner)
}

/// A menu on right click, or on the menu key when `target` has the keyboard.
pub fn context<R>(target: &Response, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let mut popup =
        Popup::context_menu(target).gap(2.0).frame(Frame::NONE).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    let pressed = |i: &mut egui::InputState| {
        i.consume_key(egui::Modifiers::SHIFT, Key::F10) || i.consume_key(egui::Modifiers::NONE, Key::Menu)
    };
    let by_key = target.has_focus() && target.ctx.input_mut(pressed);
    if by_key {
        popup = popup.open_memory(egui::SetOpenCommand::Bool(true));
    }
    // A menu that was opened by a key has no pointer to stay at.
    let is_open = by_key || Popup::is_id_open(&target.ctx, popup.get_id());
    if is_open && !target.secondary_clicked() && Popup::position_of_id(&target.ctx, popup.get_id()).is_none() {
        popup = popup.at_position(target.rect.center());
    }
    popup.show(|ui| fill(ui, width, 5, content)).map(|shown| shown.inner)
}

/// Like a menu, with more room, for small forms.
pub fn popover<R>(opener: &Response, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    Popup::menu(opener)
        .align(RectAlign::BOTTOM_START)
        .gap(4.0)
        .frame(Frame::NONE)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| fill(ui, width, 12, content))
        .map(|shown| shown.inner)
}

/// A chip that opens a menu.
pub fn select<R>(
    ui: &mut Ui,
    icon: Option<&str>,
    label: &str,
    color: Option<Color32>,
    width: f32,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.next_auto_id().with("popup");
    let open = Popup::is_id_open(ui.ctx(), id);
    let response = chip(ui, icon, label, color, open);
    menu(&response, width, content)
}

/// How high a line of a menu is.
pub const MENU_ROW: f32 = 30.0;

/// One line of a menu.
pub struct Item<'a> {
    label: &'a str,
    icon: Option<&'a str>,
    tinted: Option<(Color32, bool)>,
    dot: Option<Color32>,
    keys: Option<String>,
    cap: Option<&'a str>,
    danger: bool,
    checked: bool,
    enabled: bool,
}

impl<'a> Item<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            icon: None,
            tinted: None,
            dot: None,
            keys: None,
            cap: None,
            danger: false,
            checked: false,
            enabled: true,
        }
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The color of the icon, and whether its shape is filled.
    pub fn tinted(mut self, color: Color32, full: bool) -> Self {
        self.tinted = Some((color, full));
        self
    }

    pub fn dot(mut self, color: Color32) -> Self {
        self.dot = Some(color);
        self
    }

    pub fn keys(mut self, keys: impl Into<String>) -> Self {
        self.keys = Some(super::written_keys(&keys.into()));
        self
    }

    /// A key that picks the line at once, drawn as a key.
    pub fn cap(mut self, key: &'a str) -> Self {
        self.cap = Some(key);
        self
    }

    /// Red, for what removes something. Put it last.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns true when it was chosen, and closes the menu.
    pub fn show(self, ui: &mut Ui) -> bool {
        let chosen = self.draw(ui, false, false).clicked();
        if chosen {
            ui.close();
        }
        chosen
    }

    fn draw(self, ui: &mut Ui, deeper: bool, open: bool) -> Response {
        let t = theme();
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), MENU_ROW), sense);
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::MenuItem, self.enabled, self.label);
            info.selected = self.checked.then_some(true);
            info
        });
        if self.enabled {
            let list = ui.layer_id().id.with("items");
            let item = (response.id, self.label.to_lowercase());
            ui.data_mut(|d| d.get_temp_mut_or_default::<Items>(list).list.push(item));
        }
        if response.gained_focus() {
            response.scroll_to_me_animation(None, egui::style::ScrollAnimation::none());
        }
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let live = open || self.enabled && (response.hovered() || response.has_focus());
        if live {
            ui.painter().rect_filled(rect, CornerRadius::same(6), t.chosen);
        }
        if focused_by_key(&response) {
            row_ring(ui, &response, rect, 6);
        }
        let fade = if self.enabled { 1.0 } else { 0.45 };
        let ink = if self.danger { t.danger } else { t.text }.gamma_multiply(fade);
        let sign = if self.danger { t.danger } else { t.muted }.gamma_multiply(fade);
        let side = if live { t.muted } else { t.faint };
        let mut x = rect.min.x + 8.0;
        let lead = pos2(x + 8.0, rect.center().y);
        if let Some(name) = self.icon {
            match self.tinted {
                Some((color, true)) => icons::paint_full(ui.painter(), name, lead, 16.0, color),
                Some((color, false)) => icons::paint(ui.painter(), name, lead, 16.0, color, false),
                None => icons::paint(ui.painter(), name, lead, 16.0, sign, false),
            }
            x += 25.0;
        } else if let Some(color) = self.dot {
            let dot = egui::Rect::from_center_size(lead - vec2(2.0, 0.0), vec2(12.0, 12.0));
            ui.painter().rect_filled(dot, CornerRadius::same(4), color);
            x += 21.0;
        }
        let mut end = rect.max.x - 8.0;
        if deeper {
            icons::paint(ui.painter(), "chevron-right", pos2(end - 6.0, rect.center().y), 13.0, side, false);
            end -= 20.0;
        }
        if let Some(cap) = self.cap {
            end = super::paint_keycaps(ui, pos2(end, rect.center().y), cap) - 10.0;
        }
        if let Some(keys) = &self.keys {
            let galley = Txt::detail(keys.as_str()).color(side).galley(ui, 200.0);
            end -= galley.size().x;
            ui.painter().galley(pos2(end, rect.center().y - galley.size().y / 2.0), galley, side);
            end -= 10.0;
        }
        if self.checked {
            icons::paint(ui.painter(), "check", pos2(end - 7.0, rect.center().y), 14.0, t.text, false);
            end -= 22.0;
        }
        let room = egui::Rect::from_min_max(pos2(x, rect.min.y), pos2(end, rect.max.y));
        Txt::new(self.label).color(ink).paint_in(ui, room);
        response
    }
}

/// The part of a menu that scrolls when it is higher than `height`.
pub fn menu_scroll<R>(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    // A menu is as high as in its first pass, so the area asks for its room.
    let height = height.min(ui.ctx().content_rect().height() - 140.0).max(90.0);
    let area = egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height);
    area.content_margin(super::RING).show(ui, content).inner
}

pub fn menu_title(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        ui.add_space(8.0);
        Txt::detail(text).show(ui);
    });
}

pub fn menu_line(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 11.0), Sense::hover());
    across(ui, rect.center().y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn harness(field: bool) -> Harness<'static, Option<&'static str>> {
        let app = move |ui: &mut Ui, chosen: &mut Option<&'static str>| {
            crate::fonts::install(ui.ctx());
            let opener = ui.button("Open");
            let mut text = ui.data(|d| d.get_temp::<String>(Id::unique("text"))).unwrap_or_default();
            menu(&opener, 200.0, |ui| {
                if field {
                    menu_field(ui, Id::unique("field"), "Find", &mut text);
                }
                for name in ["Alpha", "Beta", "Bravo", "Gamma"] {
                    if Item::new(name).show(ui) {
                        *chosen = Some(name);
                    }
                }
                let inside = submenu(ui, Item::new("State"), 120.0, |ui| Item::new("Doing").show(ui));
                if inside == Some(true) {
                    *chosen = Some("Doing");
                }
            });
            ui.data_mut(|d| d.insert_temp(Id::unique("text"), text));
        };
        let mut harness = Harness::builder().with_size([600.0, 400.0]).build_ui_state(app, None);
        harness.run_steps(3);
        harness.get_by_label("Open").click();
        harness.run_steps(3);
        harness
    }

    fn press(harness: &mut Harness<Option<&str>>, key: Key) {
        harness.key_press(key);
        harness.run_steps(3);
    }

    #[test]
    fn keys_go_through_a_menu() {
        let mut harness = harness(false);
        press(&mut harness, Key::ArrowDown);
        press(&mut harness, Key::End);
        assert!(harness.get_by_label("State").is_focused());
        press(&mut harness, Key::Home);
        assert!(harness.get_by_label("Alpha").is_focused());
        for name in ["Beta", "Bravo", "Beta"] {
            harness.event(egui::Event::Text("b".into()));
            harness.run_steps(3);
            assert!(harness.get_by_label(name).is_focused(), "{name}");
        }
        press(&mut harness, Key::Enter);
        assert_eq!(*harness.state(), Some("Beta"));
        assert!(harness.query_by_label("Alpha").is_none(), "the menu is closed");
    }

    #[test]
    fn right_goes_into_a_deeper_menu_and_left_comes_back() {
        let mut harness = harness(false);
        press(&mut harness, Key::ArrowDown);
        press(&mut harness, Key::End);
        press(&mut harness, Key::ArrowRight);
        assert!(harness.get_by_label("Doing").is_focused());
        press(&mut harness, Key::ArrowLeft);
        assert!(harness.get_by_label("State").is_focused());
        press(&mut harness, Key::ArrowRight);
        press(&mut harness, Key::Enter);
        assert_eq!(*harness.state(), Some("Doing"));
        assert!(harness.query_by_label("State").is_none(), "both menus are closed");
    }

    #[test]
    fn down_leaves_the_field_over_a_menu() {
        let mut harness = harness(true);
        harness.event(egui::Event::Text("b".into()));
        harness.run_steps(3);
        press(&mut harness, Key::ArrowDown);
        assert!(harness.get_by_label("Alpha").is_focused());
        press(&mut harness, Key::ArrowDown);
        press(&mut harness, Key::Enter);
        assert_eq!(*harness.state(), Some("Beta"));
    }
}
