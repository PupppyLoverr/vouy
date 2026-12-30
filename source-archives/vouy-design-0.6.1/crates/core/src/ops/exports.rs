//! Export presets: the files that a layer is exported to, and the list of all of them.

use vds_doc::{Document, ExportConstraint, ExportFileFormat, ExportPreset, NodeId, NodeKind};
use vds_export::sanitize_file_name;

use super::*;
use crate::editor::{EditError, EditResult, Editor};

pub const MAX_PRESETS: usize = 50;
/// Pixels per page unit.
pub const PRESET_SCALES: std::ops::RangeInclusive<f32> = 0.01..=32.;
/// Pixels on one side.
pub const PRESET_SIDES: std::ops::RangeInclusive<f32> = 1. ..=16_384.;
const MAX_SUFFIX: usize = 60;
const MAX_FILE_NAME: usize = 120;

/// One file to export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportJob {
    pub node: NodeId,
    pub page: NodeId,
    pub preset: ExportPreset,
    /// A plain file name with its extension, which no other job in the list has.
    pub file: String,
}

/// The preset to add after `all`: 1x at first, then one step above the largest scale so far.
pub fn next_preset(all: &[ExportPreset]) -> ExportPreset {
    let scales = all.iter().filter_map(|p| if let ExportConstraint::Scale(s) = p.constraint { Some(s) } else { None });
    let scale = scales.reduce(f32::max).map_or(1., |s| (s.floor() + 1.).clamp(1., 32.));
    let suffix = if scale == 1. { String::new() } else { format!("@{scale}x") };
    ExportPreset { format: all.last().map_or(ExportFileFormat::Png, |p| p.format), constraint: ExportConstraint::Scale(scale), suffix }
}

impl Editor {
    /// Adds a preset to layers.
    pub fn add_export_preset(&mut self, ids: &[NodeId], preset: ExportPreset) -> EditResult {
        let preset = checked(preset)?;
        self.edit_presets(ids, |all| {
            if all.len() >= MAX_PRESETS {
                return Err(EditError::invalid(format!("A layer can have {MAX_PRESETS} export settings.")));
            }
            all.push(preset.clone());
            Ok(())
        })
    }

    /// Changes the preset with this number on every layer that has one.
    pub fn set_export_preset(&mut self, ids: &[NodeId], index: usize, preset: ExportPreset) -> EditResult {
        let preset = checked(preset)?;
        self.edit_presets(ids, |all| {
            if let Some(p) = all.get_mut(index) {
                *p = preset.clone();
            }
            Ok(())
        })
    }

    pub fn remove_export_preset(&mut self, ids: &[NodeId], index: usize) -> EditResult {
        self.edit_presets(ids, |all| {
            if index < all.len() {
                all.remove(index);
            }
            Ok(())
        })
    }

    fn edit_presets(&mut self, ids: &[NodeId], mut f: impl FnMut(&mut Vec<ExportPreset>) -> EditResult) -> EditResult {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            for id in ids {
                if let Some(n) = tx.ed.node(doc, *id) {
                    f(&mut n.export_settings)?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Every file that the presets on a page ask for, or on all pages with `None`, in document order.
    pub fn export_jobs(&self, page: Option<NodeId>) -> Vec<ExportJob> {
        export_jobs(&self.doc, page, None)
    }

    /// The files that the presets of these layers ask for.
    pub fn export_jobs_of(&self, ids: &[NodeId]) -> Vec<ExportJob> {
        export_jobs(&self.doc, None, Some(ids))
    }
}

pub(crate) fn export_jobs(doc: &Document, page: Option<NodeId>, only: Option<&[NodeId]>) -> Vec<ExportJob> {
    let only: Option<HashSet<NodeId>> = only.map(|ids| ids.iter().copied().collect());
    let mut taken = HashSet::new();
    let mut out = Vec::new();
    for p in doc.pages.iter().filter(|p| page.is_none_or(|only| only == **p)) {
        doc.walk(*p, |n, _| {
            if matches!(n.kind, NodeKind::Page { .. }) || only.as_ref().is_some_and(|ids| !ids.contains(&n.id)) {
                return;
            }
            for preset in &n.export_settings {
                out.push(ExportJob { node: n.id, page: *p, preset: preset.clone(), file: file_name(&n.name, preset, &mut taken) });
            }
        });
    }
    out
}

fn extension(format: ExportFileFormat) -> &'static str {
    match format {
        ExportFileFormat::Png => "png",
        ExportFileFormat::Jpg => "jpg",
        ExportFileFormat::Svg => "svg",
        ExportFileFormat::Pdf => "pdf",
    }
}

/// A name that is safe on every system and not in `taken`, where names in other letter cases count as the same.
fn file_name(layer: &str, preset: &ExportPreset, taken: &mut HashSet<String>) -> String {
    let short = |s: &str, max: usize| -> String { s.chars().take(max).collect() };
    let whole = format!("{}{}", short(layer, MAX_FILE_NAME), short(&preset.suffix, MAX_SUFFIX));
    let mut stem = sanitize_file_name(&whole);
    // Windows keeps these names for devices, whatever comes after the first dot.
    let device = stem.split('.').next().unwrap_or_default().trim().to_ascii_uppercase();
    let numbered = device.strip_prefix("COM").or(device.strip_prefix("LPT")).is_some_and(|n| n.len() == 1);
    if numbered || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        stem.insert(0, '_');
    }
    let extension = extension(preset.format);
    let mut names = std::iter::once(format!("{stem}.{extension}")).chain((2..).map(|i| format!("{stem} {i}.{extension}")));
    names.find(|name| taken.insert(name.to_lowercase())).unwrap_or(stem)
}

fn checked(preset: ExportPreset) -> EditResult<ExportPreset> {
    match preset.constraint {
        ExportConstraint::Scale(s) if !PRESET_SCALES.contains(&s) => return Err(EditError::invalid("Use a scale from 0.01 to 32.")),
        ExportConstraint::Width(s) | ExportConstraint::Height(s) if !PRESET_SIDES.contains(&s) => {
            return Err(EditError::invalid("Use a size from 1 to 16384 pixels."));
        }
        _ => {}
    }
    let suffix = preset.suffix.trim();
    if suffix.chars().count() > MAX_SUFFIX {
        return Err(EditError::invalid("That suffix is too long."));
    }
    if suffix.chars().any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c)) {
        return Err(EditError::invalid("File names cannot have this character."));
    }
    Ok(ExportPreset { suffix: suffix.into(), ..preset })
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    fn preset(format: ExportFileFormat, constraint: ExportConstraint, suffix: &str) -> ExportPreset {
        ExportPreset { format, constraint, suffix: suffix.into() }
    }

    #[test]
    fn presets_can_be_managed() {
        let mut e = editor();
        let page = e.page();
        let (a, b) = (rect(&mut e, page, 0., 0., 10., 10.), rect(&mut e, page, 0., 0., 10., 10.));
        let first = next_preset(&[]);
        assert_eq!(first, preset(ExportFileFormat::Png, ExportConstraint::Scale(1.), ""));
        one_step(&mut e, |e| e.add_export_preset(&[a, b], first).unwrap());
        let second = next_preset(&e.node(a).unwrap().export_settings);
        assert_eq!(second, preset(ExportFileFormat::Png, ExportConstraint::Scale(2.), "@2x"));
        one_step(&mut e, |e| e.add_export_preset(&[a], second).unwrap());
        one_step(&mut e, |e| e.set_export_preset(&[a, b], 1, preset(ExportFileFormat::Jpg, ExportConstraint::Width(64.), " -small ")).unwrap());
        assert_eq!(e.node(a).unwrap().export_settings[1].suffix, "-small");
        assert_eq!(e.node(b).unwrap().export_settings.len(), 1);
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(doc.get(a), e.doc.get(a));
        one_step(&mut e, |e| e.remove_export_preset(&[a], 0).unwrap());
        for bad in [
            preset(ExportFileFormat::Png, ExportConstraint::Scale(0.), ""),
            preset(ExportFileFormat::Png, ExportConstraint::Scale(f32::NAN), ""),
            preset(ExportFileFormat::Png, ExportConstraint::Height(1e6), ""),
            preset(ExportFileFormat::Png, ExportConstraint::Scale(1.), "/../x"),
            preset(ExportFileFormat::Png, ExportConstraint::Scale(1.), &"x".repeat(61)),
        ] {
            refused(&mut e, |e| e.add_export_preset(&[a], bad));
        }
        refused(&mut e, |e| e.add_export_preset(&[page], ExportPreset::default()));
    }

    #[test]
    fn jobs_get_safe_and_different_names() {
        let mut e = editor();
        let page = e.page();
        let names = ["Icon", "icon", "../../etc/passwd", "con", "", "a.b"];
        let ids: Vec<NodeId> = names.iter().map(|_| rect(&mut e, page, 0., 0., 10., 10.)).collect();
        for (id, name) in ids.iter().zip(names) {
            e.edit_nodes(&[*id], |n| n.name = name.into()).unwrap();
        }
        e.add_export_preset(&ids, ExportPreset::default()).unwrap();
        let other = e.add_page(None).unwrap();
        let far = rect(&mut e, other, 0., 0., 10., 10.);
        e.add_export_preset(&[far], preset(ExportFileFormat::Svg, ExportConstraint::Scale(1.), "-x")).unwrap();
        let files = |jobs: Vec<ExportJob>| jobs.into_iter().map(|j| j.file).collect::<Vec<_>>();
        assert_eq!(files(e.export_jobs(Some(page))), ["Icon.png", "icon 2.png", "_.._etc_passwd.png", "_con.png", "export.png", "a.b.png"]);
        assert_eq!(e.export_jobs(None).len(), 7);
        assert_eq!(files(e.export_jobs(Some(other))), ["Rectangle 1-x.svg"]);
        assert_eq!(e.export_jobs_of(&[ids[0], far]).len(), 2);
        // A copy in an instance does not ask for the same file again.
        let f = frame(&mut e, other, 0., 0., 20., 20.);
        e.add_export_preset(&[f], ExportPreset::default()).unwrap();
        let main = e.create_component(f).unwrap();
        e.create_instance(main, other, Vec2::ZERO).unwrap();
        assert_eq!(e.export_jobs(Some(other)).len(), 2);
    }
}
