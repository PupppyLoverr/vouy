//! Components and styles from a [`Library`]: copies in this document that remember where they are from.

use std::collections::BTreeMap;

use vds_doc::{
    LibraryRef, LibrarySnapshot, NodeId, Update, Vec2, apply_style_values, apply_updates, disable_library, enable_library, import_asset, import_style_key,
    local_key, pending_updates,
};
use vds_engine::layout;

use super::assets::place_at;
use super::components::swap;
use super::properties::run_around;
use super::*;
use crate::editor::{EditError, EditResult, Editor, refit_text};
use crate::library::Library;

/// A library this document knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryInfo {
    pub id: String,
    pub name: String,
    /// The version last taken over, in seconds since 1970.
    pub version: u32,
    /// Whether it is on the list. Copies stay when a library is taken off it.
    pub enabled: bool,
    /// How many components and styles were copied from it.
    pub copies: usize,
}

impl Editor {
    /// The libraries on the list of this document, then those that only have copies left.
    pub fn libraries(&self) -> Vec<LibraryInfo> {
        let state = &self.doc.library;
        let mut copies: BTreeMap<&str, usize> = BTreeMap::new();
        state.external.values().for_each(|e| *copies.entry(&e.library_id).or_default() += 1);
        let info = |l: &LibraryRef| LibraryInfo {
            id: l.id.clone(),
            name: l.name.clone(),
            version: l.version,
            enabled: true,
            copies: copies.get(l.id.as_str()).copied().unwrap_or(0),
        };
        let mut out: Vec<LibraryInfo> = state.enabled.iter().map(info).collect();
        for (id, count) in copies {
            if !out.iter().any(|l| l.id == id) {
                let version = state.external.values().filter(|e| e.library_id == id).map(|e| e.version).max().unwrap_or(0);
                out.push(LibraryInfo {
                    id: id.into(),
                    name: state.names.get(id).cloned().unwrap_or_else(|| "Library".into()),
                    version,
                    enabled: false,
                    copies: count,
                });
            }
        }
        out
    }

    /// Puts a library on the list of this document. Nothing is copied yet.
    pub fn enable_library(&mut self, library: &Library) -> EditResult {
        if self.doc.library.enabled.iter().any(|l| l.id == library.id()) {
            return Ok(());
        }
        let cmd = enable_library(&self.doc, &library.snap);
        self.exec(cmd)?;
        Ok(())
    }

    /// Takes a library off the list. Copies from it stay and keep working.
    pub fn disable_library(&mut self, id: &str) -> EditResult {
        if !self.doc.library.enabled.iter().any(|l| l.id == id) {
            return Err(EditError::invalid("This library is not in the list."));
        }
        let cmd = disable_library(&self.doc, id);
        self.exec(cmd)?;
        Ok(())
    }

    /// Copies a component with all it needs, unless that was done before, and adds an instance
    /// like [`Editor::insert_component`]. `key` is one of [`Library::components`].
    pub fn insert_library_component(&mut self, library: &Library, key: &str, at: Vec2) -> EditResult<NodeId> {
        let page = self.page();
        self.create_one(|doc, tx| {
            let component = copy_component(doc, tx, &library.snap, key)?;
            place_at(doc, tx, page, component, at)
        })
    }

    /// Makes an instance show a component of a library, like [`Editor::swap_instance`].
    pub fn swap_to_library_component(&mut self, id: NodeId, library: &Library, key: &str) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            layer(doc, id)?;
            let component = copy_component(doc, tx, &library.snap, key)?;
            swap(doc, tx, id, component)
        })?;
        Ok(())
    }

    /// Copies a style, unless that was done before, and gives it to layers. Without layers it is only copied. Returns its key in this document.
    pub fn apply_library_style(&mut self, ids: &[NodeId], library: &Library, key: &str) -> EditResult<String> {
        self.transact(|doc, tx| {
            check_layers(doc, ids)?;
            if !key.starts_with("style:") || library.snap.asset(key).is_none() {
                return Err(gone());
            }
            let (cmd, local) = import_style_key(doc, &library.snap, key);
            tx.cmd(doc, cmd)?;
            let local = local.ok_or_else(gone)?;
            let style = doc.styles.get(&local).cloned().ok_or_else(gone)?;
            let property = vds_doc::style_property(doc, &local);
            let fits: Vec<NodeId> = ids.iter().copied().filter(|id| doc.get(*id).is_some_and(|n| super::styles::takes(n, property))).collect();
            if fits.is_empty() && !ids.is_empty() {
                return Err(EditError::invalid("This style does not fit the selected layers."));
            }
            for id in fits {
                if let Some(n) = tx.ed.node(doc, id) {
                    n.style_refs.insert(super::styles::slot(property).into(), local.clone());
                    apply_style_values(n, &style, property, &local);
                }
                refit_text(doc, &mut tx.ed, id);
                layout::relayout_around(doc, &mut tx.ed, id);
            }
            Ok(local)
        })
        .map(|(key, _)| key)
    }

    /// What is different in the library since it was copied. A component that the library no longer has stays as it is.
    pub fn library_updates(&self, library: &Library) -> Vec<Update> {
        pending_updates(&self.doc, &library.snap)
    }

    /// Takes over the updates with these keys. Instances keep their changes.
    pub fn apply_library_updates(&mut self, library: &Library, keys: &[String]) -> EditResult {
        self.transact_at_rest(|doc, tx| {
            let mut instances = Vec::new();
            for page in doc.pages.clone() {
                doc.walk(page, |n, _| instances.extend(vds_doc::is_top_instance(n).then_some(n.id)));
            }
            let cmd = apply_updates(doc, &library.snap, keys);
            run_around(doc, tx, &instances, cmd)
        })?;
        Ok(())
    }
}

fn gone() -> EditError {
    EditError::invalid("The library does not have this any more.")
}

fn copy_component(doc: &mut Document, tx: &mut Tx, snap: &LibrarySnapshot, key: &str) -> EditResult<NodeId> {
    if snap.asset(key).is_none_or(|a| a.node.is_none()) {
        return Err(gone());
    }
    let cmd = import_asset(doc, snap, key, None);
    tx.cmd(doc, cmd)?;
    let copy = doc.library.external.get(&local_key(&snap.library_id, key)).and_then(|e| e.node);
    copy.filter(|id| doc.get(*id).is_some()).ok_or_else(gone)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::file::{self, DiskState, tests::TempDir};
    use vds_doc::{Color, Document, NodeKind, OverrideField, Paint, PropValue, StyleProperty, UpdateKind, instance_component, is_library_node};

    /// A library with an icon, a button that nests it, a set and a style.
    fn source() -> (Editor, [NodeId; 4]) {
        let mut e = editor();
        let page = e.page();
        let icon = frame(&mut e, page, 600., 0., 16., 16.);
        rect(&mut e, icon, 2., 2., 8., 8.);
        e.rename(icon, "Icon").unwrap();
        e.create_component(icon).unwrap();
        let f = frame(&mut e, page, 0., 0., 100., 40.);
        let label = text(&mut e, f, "Label");
        e.rename(f, "Form/Button").unwrap();
        e.create_component(f).unwrap();
        let nested = e.create_instance(icon, f, Vec2::new(70., 10.)).unwrap();
        e.create_property_from_layer(label, OverrideField::Characters, Some("Text")).unwrap();
        e.create_property_from_layer(nested, OverrideField::MainComponent, Some("Icon")).unwrap();
        e.set_component_info(f, "Sends a form", "https://example.com").unwrap();
        let [a, b] = [800., 900.].map(|x| {
            let f = frame(&mut e, page, x, 0., 50., 50.);
            e.rename(f, if x > 850. { "Chip/B" } else { "Chip/A" }).unwrap();
            e.create_component(f).unwrap()
        });
        let set = e.combine_as_variants(&[a, b]).unwrap();
        e.edit_nodes(&[f], |n| n.fills = vec![Paint::solid(Color::rgb(255, 0, 0))]).unwrap();
        e.create_style("Brand", StyleProperty::Fill, f).unwrap();
        (e, [f, label, icon, set])
    }

    fn save(e: &Editor, path: &std::path::Path) {
        file::save_over(path, &file::encode(&e.doc).unwrap()).unwrap();
    }

    fn key(lib: &Library, name: &str) -> String {
        lib.components().into_iter().find(|c| c.name == name).unwrap().key
    }

    fn reopened(e: &Editor) -> Document {
        let back = file::decode(&file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&e.doc).unwrap());
        back
    }

    #[test]
    fn an_arrow_in_a_library_component_joins_the_copies() {
        let dir = TempDir::new();
        let path = dir.join("Kit.vouydesign");
        let mut s = editor();
        let page = s.page();
        let f = frame(&mut s, page, 0., 0., 300., 40.);
        let [a, b] = [0., 200.].map(|x| rect(&mut s, f, x, 0., 40., 40.));
        let arrow = s.join_layers(&[a, b], &Default::default()).unwrap()[0];
        s.move_to(&[arrow], f, usize::MAX).unwrap();
        s.rename(f, "Flow").unwrap();
        s.create_component(f).unwrap();
        save(&s, &path);
        let lib = Library::open(&path).unwrap();
        let mut e = editor();
        let i = e.insert_library_component(&lib, &key(&lib, "Flow"), Vec2::ZERO).unwrap();
        for parent in [i, instance_component(e.node(i).unwrap()).unwrap()] {
            let kids = children(&e, parent);
            let c = e.arrow_of(kids[2]).unwrap();
            assert_eq!([c.start.node, c.end.node], [Some(kids[0]), Some(kids[1])]);
        }
    }

    #[test]
    fn a_library_is_read_and_its_components_are_copied() {
        let dir = TempDir::new();
        let path = dir.join("Kit.vouydesign");
        let (s, _) = source();
        save(&s, &path);
        let bytes = std::fs::read(&path).unwrap();
        let lib = Library::open(&path).unwrap();
        assert_eq!((lib.name(), lib.components().len(), lib.styles().len()), ("Kit", 3, 1));
        let button = lib.components().into_iter().find(|c| c.name == "Button").unwrap();
        assert_eq!((button.folder.as_slice(), button.description.as_str()), (["Form".to_string()].as_slice(), "Sends a form"));
        assert!(ThumbnailJob::new(lib.document(), button.id, 40).unwrap().run(&ThumbnailCache::new()).is_some());

        let mut e = editor();
        one_step(&mut e, |e| e.enable_library(&lib).unwrap());
        let i = one_step(&mut e, |e| e.insert_library_component(&lib, &button.key, Vec2::new(50., 50.)).unwrap());
        assert_eq!(world(&e, i), [0., 30., 100., 40.]);
        let j = e.insert_library_component(&lib, &button.key, Vec2::new(50., 200.)).unwrap();
        let main = instance_component(e.node(i).unwrap()).unwrap();
        assert_eq!(instance_component(e.node(j).unwrap()), Some(main), "copied once");
        assert!(is_library_node(&e.doc, main));
        assert_eq!(e.main_component(i).unwrap().library.as_deref(), Some("Kit"));
        assert!(e.go_to_main_component(i).unwrap_err().to_string().contains("Kit"));
        let listed = e.assets();
        assert_eq!((listed.len(), listed.iter().find(|a| a.id == main).unwrap().uses), (2, 2));
        e.set_instance_property(&[i], "Text", PropValue::Text("Buy".into())).unwrap();
        let chip = e.insert_library_component(&lib, &key(&lib, "Chip"), Vec2::new(500., 0.)).unwrap();
        one_step(&mut e, |e| e.set_instance_property(&[chip], "Property 1", PropValue::Variant("B".into())).unwrap());
        one_step(&mut e, |e| e.swap_to_library_component(chip, &lib, &key(&lib, "Icon")).unwrap());
        assert_eq!(e.node(chip).unwrap().size, Vec2::new(16., 16.));
        assert!(e.library_updates(&lib).is_empty(), "{:?}", e.library_updates(&lib));
        reopened(&e);
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "a library is only read");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);

        refused(&mut e, |e| e.insert_library_component(&lib, "c999", Vec2::ZERO));
        refused(&mut e, |e| e.insert_library_component(&lib, "style:Brand", Vec2::ZERO));
        refused(&mut e, |e| e.push_changes_to_main(i));
        refused(&mut e, |e| e.set_component_info(main, "mine", ""));
        refused(&mut e, |e| e.delete(&[main]));
        refused(&mut e, |e| e.rename(main, "mine"));
        refused(&mut e, |e| e.disable_library("nope"));
    }

    #[test]
    fn a_first_copy_is_undone_whole() {
        let dir = TempDir::new();
        let path = dir.join("Kit.vouydesign");
        save(&source().0, &path);
        let lib = Library::open(&path).unwrap();
        let mut e = editor();
        e.insert_library_component(&lib, &key(&lib, "Button"), Vec2::ZERO).unwrap();
        e.undo().unwrap();
        assert!(e.doc.library_page.is_none() && e.doc.library.is_empty());
        reopened(&e);
        e.redo().unwrap();
        reopened(&e);
    }

    #[test]
    fn updates_are_found_and_taken_over() {
        let dir = TempDir::new();
        let path = dir.join("Kit.vouydesign");
        let (mut s, [f, label, _, set]) = source();
        save(&s, &path);
        let mut lib = Library::open(&path).unwrap();
        let mut e = editor();
        let i = e.insert_library_component(&lib, &key(&lib, "Button"), Vec2::ZERO).unwrap();
        let chip = e.insert_library_component(&lib, &key(&lib, "Chip"), Vec2::new(500., 0.)).unwrap();
        let copy = children(&e, i)[0];
        e.edit_nodes(&[copy], |n| n.opacity = 0.5).unwrap();
        assert_eq!(lib.on_disk(), DiskState::Same);
        assert!(!lib.refresh().unwrap());

        s.edit_nodes(&[f], |n| n.corner_radii = [9.; 4]).unwrap();
        s.set_property_default(f, "Text", PropValue::Text("Send now".into())).unwrap();
        let extra = rect(&mut s, f, 1., 1., 3., 3.);
        s.reorder(&[extra], ZMove::Back).unwrap();
        s.delete(&[set]).unwrap();
        assert_ne!(s.node(label).unwrap().id, extra);
        save(&s, &path);
        assert_eq!(lib.on_disk(), DiskState::Changed);
        assert!(lib.refresh().unwrap());
        assert_eq!(lib.on_disk(), DiskState::Same);
        let found = e.library_updates(&lib);
        let kinds: Vec<(&str, UpdateKind)> = found.iter().map(|u| (u.name.as_str(), u.change)).collect();
        assert_eq!(kinds, [("Chip", UpdateKind::Removed), ("Form/Button", UpdateKind::Changed)]);
        let keys: Vec<String> = found.iter().map(|u| u.key.clone()).collect();
        one_step(&mut e, |e| e.apply_library_updates(&lib, &keys).unwrap());
        assert_eq!(e.node(i).unwrap().corner_radii, [9.; 4]);
        assert_eq!(children(&e, i).len(), 3);
        let n = e.node(copy).unwrap();
        assert_eq!(n.opacity, 0.5);
        assert!(matches!(&n.kind, NodeKind::Text(t) if t.content == "Send now"));
        assert!(e.node(chip).is_ok());
        assert_eq!(e.library_updates(&lib).len(), 1);
        let state = e.state();
        e.apply_library_updates(&lib, &["c999".into()]).unwrap();
        assert_eq!(e.state(), state);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(lib.on_disk(), DiskState::Missing);
        reopened(&e);
    }

    #[test]
    fn styles_come_along_and_follow_the_library() {
        let dir = TempDir::new();
        let path = dir.join("Kit.vouydesign");
        let (mut s, [f, ..]) = source();
        save(&s, &path);
        let mut lib = Library::open(&path).unwrap();
        let style = lib.styles().remove(0);
        assert_eq!((style.name.as_str(), style.property), ("Brand", StyleProperty::Fill));
        let mut e = editor();
        let page = e.page();
        let r = rect(&mut e, page, 0., 0., 5., 5.);
        one_step(&mut e, |e| e.apply_library_style(&[r], &lib, &style.key).unwrap());
        assert_eq!(e.node(r).unwrap().fills, [Paint::solid(Color::rgb(255, 0, 0))]);
        s.edit_nodes(&[f], |n| n.fills = vec![Paint::solid(Color::rgb(0, 0, 255))]).unwrap();
        let own = s.styles()[0].key.clone();
        s.update_style_from(&own, f).unwrap();
        save(&s, &path);
        lib.refresh().unwrap();
        let keys: Vec<String> = e.library_updates(&lib).into_iter().map(|u| u.key).collect();
        assert_eq!(keys, std::slice::from_ref(&style.key));
        one_step(&mut e, |e| e.apply_library_updates(&lib, &keys).unwrap());
        assert_eq!(e.node(r).unwrap().fills, [Paint::solid(Color::rgb(0, 0, 255))]);
        refused(&mut e, |e| e.apply_library_style(&[r], &lib, "style:none"));
        refused(&mut e, |e| e.apply_library_style(&[r], &lib, "c1"));
        reopened(&e);
    }

    #[test]
    fn a_document_works_without_its_library() {
        let dir = TempDir::new();
        let path = dir.join("Kit.vouydesign");
        save(&source().0, &path);
        let lib = Library::open(&path).unwrap();
        let mut e = editor();
        e.enable_library(&lib).unwrap();
        let i = e.insert_library_component(&lib, &key(&lib, "Button"), Vec2::ZERO).unwrap();
        one_step(&mut e, |e| e.disable_library(lib.id()).unwrap());
        assert_eq!(e.libraries().iter().map(|l| (l.enabled, l.name.clone())).collect::<Vec<_>>(), [(false, lib.name().to_string())]);
        assert_eq!(e.library_line(i), Some(format!("From the library {}, which was removed from this design", lib.name())));
        std::fs::remove_file(&path).unwrap();
        assert!(matches!(Library::open(&path), Err(crate::file::FileError::Missing)));
        let mut again = Editor::open(reopened(&e));
        assert_eq!(again.library_line(i), e.library_line(i));
        again.doc.library.names.clear();
        assert_eq!(again.library_line(i).as_deref(), Some("From a library that is not connected"));
        again.set_instance_property(&[i], "Text", PropValue::Text("Still works".into())).unwrap();
        again.reset_instance(&[i]).unwrap();
        assert!(again.doc.nodes.contains_key(&i));

        let mut doc = e.doc.clone();
        doc.library.external.values_mut().for_each(|x| x.node = x.node.map(|_| NodeId(99_999)));
        let back = file::decode(&file::encode(&doc).unwrap()).unwrap();
        assert!(back.library.external.values().all(|x| x.node.is_none()));
        std::fs::write(&path, b"not a design").unwrap();
        assert!(Library::open(&path).is_err());
        assert!(Library::open(dir.join("").as_path()).is_err());
    }

    #[test]
    fn a_moved_library_is_found_again_by_its_id() {
        let dir = TempDir::new();
        let (old, new) = (dir.join("Kit.vouydesign"), dir.join("Moved.vouydesign"));
        save(&source().0, &old);
        let lib = Library::open(&old).unwrap();
        let mut e = editor();
        e.insert_library_component(&lib, &key(&lib, "Button"), Vec2::ZERO).unwrap();
        std::fs::rename(&old, &new).unwrap();
        assert_ne!(Library::open(&new).unwrap().id(), lib.id());
        let moved = Library::open_as(&new, lib.id()).unwrap();
        assert!(e.library_updates(&moved).is_empty());
        e.insert_library_component(&moved, &key(&moved, "Button"), Vec2::new(0., 300.)).unwrap();
        assert_eq!(e.assets().len(), 2);
    }

    #[test]
    fn a_library_can_use_another_library() {
        let dir = TempDir::new();
        let (first, second) = (dir.join("Base.vouydesign"), dir.join("Kit.vouydesign"));
        save(&source().0, &first);
        let base = Library::open(&first).unwrap();
        let mut s = editor();
        let page = s.page();
        let f = frame(&mut s, page, 0., 0., 300., 300.);
        s.rename(f, "Card").unwrap();
        s.create_component(f).unwrap();
        s.insert_library_component(&base, &key(&base, "Button"), Vec2::new(150., 150.)).unwrap();
        save(&s, &second);
        let kit = Library::open(&second).unwrap();
        assert_eq!(kit.components().len(), 1);
        let mut e = editor();
        let i = e.insert_library_component(&kit, &key(&kit, "Card"), Vec2::ZERO).unwrap();
        let inner = children(&e, i)[0];
        assert_eq!(e.node(inner).unwrap().size, Vec2::new(100., 40.));
        e.place(&[i], Placement { w: Some(400.), ..Default::default() }).unwrap();
        reopened(&e);
    }
}
