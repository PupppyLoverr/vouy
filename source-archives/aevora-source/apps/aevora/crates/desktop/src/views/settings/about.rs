use crate::kit::{Btn, Dialog, Txt, group_row, line, space};
use crate::shell::Shell;
use core_model::brand;
use eframe::egui;
use egui::{Sense, Ui, vec2};

struct License {
    name: &'static str,
    about: &'static str,
    text: &'static str,
}

const LICENSES: [License; 2] = [
    License {
        name: "Geist and Geist Mono",
        about: "The letters. SIL Open Font License 1.1.",
        text: include_str!("../../../assets/licenses/geist-OFL.txt"),
    },
    License {
        name: "Hugeicons",
        about: "The icons. MIT License.",
        text: include_str!("../../../assets/licenses/hugeicons-MIT.txt"),
    },
];

#[derive(Default)]
pub struct About {
    reading: Option<usize>,
}

impl About {
    pub fn show(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (mark, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            crate::brand::paint(ui.painter(), mark);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                Txt::view(brand::NAME).line(26.0).show(ui);
                Txt::new(format!("Version {}", brand::VERSION)).muted().show(ui);
            });
        });
        space(ui, 16.0);
        line(ui);
        let detail = format!(
            "There is no account. Nothing about you or your use is collected. {} opens no network connection by itself.",
            brand::NAME
        );
        group_row(ui, "Privacy", &detail, |_| {});
        let detail = "Free software under the GNU Affero General Public License, version 3 or later.";
        group_row(ui, "AGPL-3.0-or-later", detail, |_| {});
        for (at, license) in LICENSES.iter().enumerate() {
            group_row(ui, license.name, license.about, |ui| {
                let button = Btn::secondary("Read").show(ui);
                let name = format!("Read the license of {}", license.name);
                ui.ctx().accesskit_node_builder(button.id, |node| node.set_label(name));
                if button.clicked() {
                    self.reading = Some(at);
                }
            });
        }
    }

    pub fn overlays(&mut self, shell: &Shell) {
        let Some(license) = self.reading.and_then(|at| LICENSES.get(at)) else {
            return;
        };
        let open = Dialog::new("license", license.name).width(600.0).show(&shell.ctx, |ui| {
            Txt::new(license.text).size(12.0).mono().soft().line(18.0).show(ui);
        });
        if !open {
            self.reading = None;
        }
    }
}
