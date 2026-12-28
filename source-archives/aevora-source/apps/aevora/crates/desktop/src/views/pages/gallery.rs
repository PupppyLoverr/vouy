//! Pages as cards, with their first blocks drawn small.

use super::common::{Found, reference, shown_title, when};
use super::images::{Images, Place};
use crate::icons;
use crate::kit::{Txt, paint_bands, touch, warmth};
use crate::parts::project_name;
use crate::shell::Shell;
use crate::theme::{mix, theme};
use core_model::Id;
use core_model::markdown::{heading_level, lines, list_marker, plain_line, todo_line};
use core_model::pages::Page;
use eframe::egui;
use egui::{Color32, CornerRadius, Rect, Response, Stroke, StrokeKind, Ui, pos2, vec2};
use std::collections::HashMap;
use std::sync::Arc;

/// How much of a page is read for its card.
const BYTES: usize = 900;
const MOST: usize = 9;
/// Cards that are remembered.
const KEPT: usize = 600;
const PAD: f32 = 14.0;
const LINE: f32 = 18.0;

/// One of the first blocks of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Piece {
    Words(String),
    Head(String),
    Bullet(String),
    Todo(bool, String),
    Row(Vec<String>),
    /// The address of a picture.
    Picture(String),
}

/// The first blocks of a page without their marks. The title is not said again.
fn read(text: &str, title: &str) -> Vec<Piece> {
    let cut = text.floor_char_boundary(BYTES);
    let short = &text[..cut];
    // Words that were cut in the middle are left out.
    let text =
        if cut == text.len() { short } else { short.rfind(char::is_whitespace).map_or(short, |end| &short[..end]) };
    let mut out: Vec<Piece> = Vec::new();
    let mut goes_on = false;
    for line in lines(text) {
        let start = line.text.trim();
        if !line.code
            && let Some(cells) = cells(start)
        {
            goes_on = false;
            out.extend((!cells.is_empty()).then_some(Piece::Row(cells)));
        } else if !line.code
            && let Some(address) = picture(start)
        {
            goes_on = false;
            out.push(Piece::Picture(address));
        } else {
            let plain = if line.code { line.text.trim_end().to_string() } else { plain_line(line.text) };
            if plain.trim().is_empty() {
                goes_on = false;
                continue;
            }
            let head = !line.code && heading_level(start).is_some();
            if head && out.is_empty() && plain.trim().eq_ignore_ascii_case(title.trim()) {
                continue;
            }
            let next = if head {
                Piece::Head(plain)
            } else if let Some(todo) = todo_line(line.text, 0).filter(|_| !line.code) {
                Piece::Todo(todo.done, plain)
            } else if list_marker(start).is_some() && !line.code {
                Piece::Bullet(plain)
            } else {
                match out.last_mut() {
                    // A paragraph can be written in several lines.
                    Some(Piece::Words(before)) if goes_on && !line.code => {
                        before.push(' ');
                        before.push_str(&plain);
                        continue;
                    }
                    _ => Piece::Words(plain),
                }
            };
            goes_on = matches!(next, Piece::Words(_));
            out.push(next);
        }
        if out.len() >= MOST {
            break;
        }
    }
    out
}

/// The words of a row of a table. The line under its head has none.
fn cells(line: &str) -> Option<Vec<String>> {
    let inner = line.strip_prefix('|')?;
    if !inner.contains('|') {
        return None;
    }
    if inner.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' ')) {
        return Some(Vec::new());
    }
    Some(inner.strip_suffix('|').unwrap_or(inner).split('|').map(|cell| plain_line(cell.trim())).collect())
}

/// The address in a line that is nothing but a picture.
fn picture(line: &str) -> Option<String> {
    let rest = line.strip_prefix("![")?;
    let (_, address) = rest.split_once("](")?;
    let address = address.strip_suffix(')')?;
    (!address.contains([')', ' '])).then(|| address.to_string())
}

/// What the cards show, read once for each change of a page.
#[derive(Default)]
pub struct Gallery {
    known: HashMap<Id, (u64, Arc<Vec<Piece>>)>,
    images: Images,
}

/// How a card stands in the list.
#[derive(Clone, Copy, Default)]
pub struct Stand {
    pub chosen: bool,
    /// There is a box in the corner, so the title ends before it.
    pub boxed: bool,
}

impl Gallery {
    /// Takes in the pictures that were read. Once in a frame.
    pub fn arrived(&mut self, ui: &Ui) {
        self.images.arrived(ui.ctx());
    }

    fn pieces(&mut self, shell: &mut Shell, page: &Page) -> Arc<Vec<Piece>> {
        if let Some((_, pieces)) = self.known.get(&page.id).filter(|(rev, _)| *rev == page.rev) {
            return pieces.clone();
        }
        let text = shell.ws.pages.body(&page.id).unwrap_or_else(|| "".into());
        let pieces = Arc::new(read(&text, &page.title));
        if self.known.len() >= KEPT {
            self.known.clear();
        }
        self.known.insert(page.id.clone(), (page.rev, pieces.clone()));
        pieces
    }

    pub fn paint(
        &mut self,
        ui: &Ui,
        shell: &mut Shell,
        page: &Page,
        found: Option<&Found>,
        response: &Response,
        stand: Stand,
    ) {
        let t = theme();
        let rect = response.rect;
        let sign = shell.sign(&reference(page));
        let tint = page.icon().and_then(|(_, tint)| tint).map(|tint| t.tint(tint));
        let fill = tint.as_ref().map_or(t.menu, |tint| tint.wash);
        let edge = tint.as_ref().map_or(t.line_strong, |tint| tint.paper);
        let warm = warmth(ui.ctx(), response.id, response.hovered());
        let edge = mix(edge, tint.as_ref().map_or(t.muted, |tint| tint.solid), warm * 0.35);
        let round = CornerRadius::same(8);
        let painter = ui.painter();
        painter.rect_filled(rect, round, fill);
        if response.is_pointer_button_down_on() {
            painter.rect_filled(rect, round, touch(response).gamma_multiply(0.5));
        }
        let line = if stand.chosen { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, edge) };
        painter.rect_stroke(rect, round, line, StrokeKind::Inside);
        let inner = rect.shrink(PAD);
        let middle = inner.min.y + 10.0;
        let icon = if page.journal.is_some() { "journal" } else { sign.icon };
        icons::paint(painter, icon, pos2(inner.min.x + 8.0, middle), 16.0, sign.color().unwrap_or(t.muted), false);
        let room = inner.width() - 23.0 - if stand.boxed || page.pinned { 22.0 } else { 0.0 };
        let marks = found.map_or(&[][..], |found| &found.title);
        let title = Txt::new(shown_title(shell, page)).size(14.0).line(20.0).medium().marks(marks).one_line();
        painter.galley(pos2(inner.min.x + 23.0, inner.min.y), title.galley(ui, room), t.text);
        if page.pinned && !stand.boxed {
            icons::paint(painter, "pin", pos2(inner.max.x - 7.0, middle), 13.0, t.faint, false);
        }
        self.foot(ui, shell, page, Rect::from_min_max(pos2(inner.min.x, inner.max.y - 16.0), inner.max));
        let body = Rect::from_min_max(inner.min + vec2(0.0, 27.0), inner.max - vec2(0.0, 24.0));
        if let Some(found) = found.filter(|found| !found.line.is_empty()) {
            let words = small(&found.line).marks(&found.in_line).lines(6).galley(ui, body.width());
            painter.galley(body.min, words, t.muted);
            return;
        }
        let pieces = self.pieces(shell, page);
        let end = self.body(ui, shell, page, &pieces, body);
        if end > body.max.y {
            let veil = Rect::from_min_max(pos2(body.min.x, body.max.y - 34.0), body.max);
            paint_bands(painter, veil, &[(0.0, Color32::TRANSPARENT), (1.0, fill)]);
        }
    }

    fn foot(&self, ui: &Ui, shell: &Shell, page: &Page, rect: Rect) {
        let t = theme();
        let day = Txt::detail(when(shell, page.updated)).muted().galley(ui, 90.0);
        let mut left = rect.min.x + day.size().x + 12.0;
        ui.painter().galley(rect.min, day, t.muted);
        if let Some(project) = shell.ws.project(page.project.as_ref()) {
            let name = crate::parts::named(&project.name);
            let wide = Txt::detail(name).galley(ui, 400.0).size().x + 14.0;
            left = left.max(rect.max.x - wide - 1.0);
            let place = Rect::from_min_max(pos2(left, rect.min.y), rect.max);
            project_name(ui, place, name, t.tint(project.color).solid);
        }
    }

    /// Draws the blocks and returns where they end, which can be under `rect`.
    fn body(&mut self, ui: &Ui, shell: &Shell, page: &Page, pieces: &[Piece], rect: Rect) -> f32 {
        let t = theme();
        let painter = ui.painter().with_clip_rect(rect.expand2(vec2(1.0, 0.0)).intersect(ui.clip_rect()));
        let mut y = rect.min.y;
        for (i, piece) in pieces.iter().enumerate() {
            if y >= rect.max.y {
                return y + 1.0;
            }
            let words =
                |text: &str, inset: f32, lines: usize| small(text).lines(lines).galley(ui, rect.width() - inset);
            match piece {
                Piece::Words(text) => {
                    let galley = words(text, 0.0, 9);
                    let height = galley.size().y;
                    painter.galley(pos2(rect.min.x, y), galley, t.muted);
                    y += height + 2.0;
                }
                Piece::Head(text) => {
                    y += if i > 0 { 3.0 } else { 0.0 };
                    let galley = small(text).semibold().color(t.text).one_line().galley(ui, rect.width());
                    painter.galley(pos2(rect.min.x, y), galley, t.text);
                    y += LINE;
                }
                Piece::Bullet(text) => {
                    painter.circle_filled(pos2(rect.min.x + 4.0, y + LINE / 2.0), 1.75, t.muted);
                    painter.galley(pos2(rect.min.x + 13.0, y), words(text, 13.0, 1), t.muted);
                    y += LINE;
                }
                Piece::Todo(done, text) => {
                    let place = Rect::from_center_size(pos2(rect.min.x + 5.0, y + LINE / 2.0), vec2(10.0, 10.0));
                    if *done {
                        painter.rect_filled(place, 3, t.good_fill);
                        icons::paint(&painter, "check", place.center(), 8.0, t.on_accent, true);
                    } else {
                        painter.rect_stroke(place, 3, Stroke::new(1.2, t.box_line), StrokeKind::Inside);
                    }
                    painter.galley(pos2(rect.min.x + 16.0, y), words(text, 16.0, 1), t.muted);
                    y += LINE;
                }
                Piece::Row(cells) => {
                    let line = Stroke::new(1.0, t.line_strong);
                    if !matches!(i.checked_sub(1).map(|i| &pieces[i]), Some(Piece::Row(_))) {
                        y += 4.0;
                        painter.hline(rect.x_range(), y - 0.5, line);
                    }
                    let wide = rect.width() / cells.len() as f32;
                    for (n, cell) in cells.iter().enumerate() {
                        let galley = small(cell).one_line().galley(ui, wide - 8.0);
                        let last = n > 0 && n + 1 == cells.len();
                        let x = if last { rect.max.x - galley.size().x } else { rect.min.x + wide * n as f32 };
                        painter.galley(pos2(x, y + 2.0), galley, t.muted);
                    }
                    y += 23.0;
                    painter.hline(rect.x_range(), y - 0.5, line);
                }
                Piece::Picture(address) => {
                    let place = Place::new(&shell.ws, page.path());
                    let texture = self.images.get(ui.ctx(), address, &place);
                    let size = self.images.size(address).unwrap_or(vec2(16.0, 9.0));
                    let height = (rect.width() * size.y / size.x.max(1.0)).clamp(20.0, 118.0);
                    let room = Rect::from_min_size(pos2(rect.min.x, y + 2.0), vec2(rect.width(), height));
                    let round = CornerRadius::same(5);
                    match texture {
                        Some(texture) => {
                            // As much of the picture as the room shows, from its middle.
                            let shown = (room.aspect_ratio() / (size.x / size.y)).max(1.0);
                            let cut = (1.0 - 1.0 / shown) / 2.0;
                            let uv = Rect::from_min_max(pos2(0.0, cut), pos2(1.0, 1.0 - cut));
                            let image = egui::epaint::RectShape::filled(room, round, Color32::WHITE);
                            painter.add(image.with_texture(texture.id(), uv));
                        }
                        None => _ = painter.rect_filled(room, round, t.field),
                    }
                    y += height + 8.0;
                }
            }
        }
        y
    }
}

fn small(text: &str) -> Txt {
    Txt::new(text).size(12.5).line(LINE).muted()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_blocks_of_a_page_keep_what_they_are() {
        let text = "# Bed layout\n\nThree beds along\nthe **south** wall.\n\n## To do\n- [x] Measure\n- [ ] Dig\n\
            - Soil [[Compost]]\n\n| Paper | Price |\n| --- | ---: |\n| *Linen* | 0,31 |\n\n![](attachments/a.png)\n";
        let is = |s: &str| s.to_string();
        assert_eq!(
            read(text, "Bed layout"),
            [
                Piece::Words(is("Three beds along the south wall.")),
                Piece::Head(is("To do")),
                Piece::Todo(true, is("Measure")),
                Piece::Todo(false, is("Dig")),
                Piece::Bullet(is("Soil Compost")),
                Piece::Row(vec![is("Paper"), is("Price")]),
                Piece::Row(vec![is("Linen"), is("0,31")]),
                Piece::Picture(is("attachments/a.png")),
            ]
        );
        assert!(read("", "").is_empty());
    }

    #[test]
    fn a_long_page_is_cut_between_words_and_blocks() {
        let long = "żółw ".repeat(400);
        let read_long = read(&long, "");
        let [Piece::Words(words)] = read_long.as_slice() else { panic!("one paragraph") };
        assert!(words.len() <= BYTES && words.ends_with("żółw"));
        assert_eq!(read(&"- a\n".repeat(40), "").len(), MOST);
    }
}
