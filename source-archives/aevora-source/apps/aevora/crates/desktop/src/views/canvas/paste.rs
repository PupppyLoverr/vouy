//! What comes in from the clipboard and from other windows.

use super::actions::{add_files, pasted_address, place_images};
use super::clip::{self, Clip};
use super::view::CanvasView;
use crate::shell::Shell;
use crate::theme::theme;
use core_model::canvas::{Kind, Node, mind};
use core_model::{Id, import};
use eframe::egui;
use egui::{Event, Stroke, StrokeKind, Ui};
use std::io::Cursor;

/// The size of a card with this text.
fn card_size(ctx: &egui::Context, node: &Node) -> (f64, f64) {
    let slot = super::words::slot(ctx, node, super::words::Part::Text, 0);
    let text = node.kind.text().unwrap_or("");
    let height = slot.map_or(60.0, |s| s.y + super::words::height(ctx, text, &s.style, s.width) + 13.0);
    (node.w, height.clamp(60.0, 2_000.0).ceil())
}

impl CanvasView {
    /// Where new things go: below the pointer, or in the middle of the view.
    fn target_spot(&self, ui: &Ui) -> (f64, f64) {
        let pointer = ui.input(|i| i.pointer.latest_pos()).filter(|p| self.area().contains(*p) && self.is_over());
        let middle = (self.bound_for().x, self.bound_for().y);
        self.lens.zip(pointer).map_or(middle, |(lens, pos)| lens.world(pos))
    }

    pub(super) fn receive(&mut self, ui: &Ui, shell: &mut Shell) {
        self.dropped(ui, shell);
        if !self.has_keyboard(ui.ctx()) || !self.gesture.is_idle() {
            return;
        }
        let of_clipboard = |e: &Event| matches!(e, Event::Copy | Event::Cut | Event::Paste(_) | Event::PasteImage(_));
        let events = ui.input_mut(|i| {
            let (ours, rest) = std::mem::take(&mut i.events).into_iter().partition::<Vec<_>, _>(of_clipboard);
            i.events = rest;
            ours
        });
        let split = ui.input(|i| i.modifiers.shift);
        for event in events {
            let at = self.paste_at.take().unwrap_or_else(|| self.target_spot(ui));
            match event {
                Event::Copy => self.copy(shell),
                Event::Cut => self.cut(shell),
                Event::Paste(text) => self.paste(shell, &text, at, split),
                Event::PasteImage(image) => self.paste_image(shell, &image, at),
                _ => {}
            }
        }
    }

    pub(super) fn paste(&mut self, shell: &mut Shell, text: &str, at: (f64, f64), split: bool) {
        let same = |a: &str, b: &str| a.replace("\r\n", "\n").trim() == b.replace("\r\n", "\n").trim();
        if !self.clip.is_empty() && same(&self.clip.text, text) {
            return self.paste_clip(shell, at);
        }
        let topic = self.board(shell).and_then(|b| self.chosen_topic(b)).map(|n| n.id.clone());
        if let Some(topic) = topic {
            return self.paste_topics(shell, &topic, text);
        }
        if let Some(url) = pasted_address(text) {
            let (w, h) = Kind::Link { url: String::new(), title: String::new() }.default_size();
            self.add_link(shell, &url, Some((at.0 - w / 2.0, at.1 - h / 2.0)));
            return;
        }
        let parts = clip::parts(text, split);
        if parts.is_empty() {
            return;
        }
        let across = (parts.len() as f64).sqrt().ceil().min(6.0) as usize;
        let mut nodes = Vec::new();
        let mut bottoms = vec![0.0_f64; across];
        for (n, text) in parts.into_iter().enumerate() {
            let column = n % across;
            let kind = match pasted_address(&text) {
                Some(url) => Kind::Link { url, title: String::new() },
                None => Kind::Card { title: String::new(), text },
            };
            let mut node = Node::new(kind, column as f64 * 264.0, bottoms[column]);
            if matches!(node.kind, Kind::Card { .. }) {
                (node.w, node.h) = card_size(&shell.ctx, &node);
            }
            bottoms[column] += node.h + 24.0;
            nodes.push(node);
        }
        let clip = Clip { nodes, ..Clip::default() };
        self.put_clip(shell, &clip, at);
    }

    fn paste_clip(&mut self, shell: &mut Shell, at: (f64, f64)) {
        let clip = std::mem::take(&mut self.clip);
        self.put_clip(shell, &clip, at);
        self.clip = clip;
    }

    fn put_clip(&mut self, shell: &mut Shell, clip: &Clip, at: (f64, f64)) {
        let Some(bounds) = clip.bounds() else { return };
        let (x, y) = bounds.center();
        let mut by = (at.0 - x, at.1 - y);
        if shell.config.canvas_grid {
            by = (
                super::dragged::to_grid(bounds.x0 + by.0) - bounds.x0,
                super::dragged::to_grid(bounds.y0 + by.1) - bounds.y0,
            );
        }
        let (nodes, edges) = clip.fresh(by.0, by.1, None);
        let label = super::actions::label("Paste", nodes.len().max(1));
        let entered = self.entered.clone();
        let made = self.edit(shell, &label, |d| {
            let made = clip::insert(d, nodes, edges);
            super::actions::settle_in_frames(d, &made);
            for id in made.iter().filter(|_| entered.is_some()) {
                d.update(id, |n| n.group = n.group.take().or(entered.clone()));
            }
            made
        });
        if let Some(made) = made {
            self.sync(shell);
            self.select(made);
            let area = self.board(shell).and_then(|b| b.bounds(&self.selected));
            if let Some(area) = area {
                self.bring_into_view(shell, area);
            }
        }
    }

    /// Lines of text become topics. Their indents become levels.
    fn paste_topics(&mut self, shell: &mut Shell, topic: &Id, text: &str) {
        let lines: Vec<(usize, String)> = text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(mind::MAX_OUTLINE_LINES)
            .map(|l| {
                let inner = l.trim_start();
                let indent = l[..l.len() - inner.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
                let words = core_model::markdown::plain_line(inner);
                (indent, words)
            })
            .collect();
        if lines.is_empty() {
            return;
        }
        let made = self.edit(shell, "Paste topics", |d| {
            let mut open: Vec<(usize, Id)> = Vec::new();
            let mut made = Vec::new();
            for (indent, words) in &lines {
                open.retain(|(i, _)| i < indent);
                let parent = open.last().map_or(topic, |(_, id)| id).clone();
                if let Some(id) = mind::add_child(d, &parent, words) {
                    if open.is_empty() {
                        made.push(id.clone());
                    }
                    open.push((*indent, id));
                }
            }
            made
        });
        self.sync(shell);
        if let Some(made) = made.filter(|m| !m.is_empty()) {
            self.select(made);
        }
    }

    fn paste_image(&mut self, shell: &mut Shell, image: &egui::ColorImage, at: (f64, f64)) {
        let Some(canvas) = self.id.clone() else { return };
        let [w, h] = image.resolution();
        let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
        let mut file = Cursor::new(Vec::new());
        let written = image::write_buffer_with_format(
            &mut file,
            &bytes,
            w as u32,
            h as u32,
            image::ExtendedColorType::Rgba8,
            image::ImageFormat::Png,
        );
        if written.is_err() {
            return shell.toasts.error("The image could not be read.");
        }
        match import::attachment_bytes(&mut shell.ws, &file.into_inner(), "Pasted image.png") {
            Ok(name) => place_images(shell, &canvas, vec![(name, "Pasted image".into())], at),
            Err(problem) => shell.toasts.error(problem),
        }
    }

    fn dropped(&mut self, ui: &Ui, shell: &mut Shell) {
        let (hovering, files) = ui.input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        if hovering {
            let t = theme();
            let area = self.area().shrink(10.0);
            let line = Stroke::new(2.0, t.accent);
            ui.painter().rect(area, 12, t.accent.gamma_multiply(0.08), line, StrokeKind::Inside);
        }
        let Some(canvas) = self.id.clone().filter(|_| !files.is_empty()) else { return };
        let at = self.target_spot(ui);
        let paths: Vec<_> = files.iter().map(|f| f.path().to_owned()).collect();
        add_files(shell, &canvas, &paths, at);
    }
}
