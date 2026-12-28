//! Another design file used as a library. It is only read, and only from a path the person picked.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};
use vds_doc::{Document, LibraryAssetKind, LibrarySnapshot, NodeId, StyleProperty, snapshot, style_property};

use crate::file::{self, DiskState, FileError, Stamp};

/// The components and styles of a library file as they were when it was opened.
pub struct Library {
    path: PathBuf,
    stamp: Stamp,
    doc: Document,
    pub(crate) snap: LibrarySnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryComponent {
    /// What [`crate::Editor::insert_library_component`] needs.
    pub key: String,
    pub name: String,
    pub folder: Vec<String>,
    /// The layer in [`Library::document`], for a thumbnail.
    pub id: NodeId,
    /// How many variants it has. 0 for a single component.
    pub variants: usize,
    pub description: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryStyle {
    /// What [`crate::Editor::apply_library_style`] needs.
    pub key: String,
    pub name: String,
    pub property: StyleProperty,
}

impl Library {
    /// Reads a design file. The id of the library comes from the path, so it stays the same when the file changes.
    pub fn open(path: &Path) -> Result<Self, FileError> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let hash = Sha256::digest(path.as_os_str().as_encoded_bytes());
        let id: String = hash.iter().take(12).map(|b| format!("{b:02x}")).collect();
        Self::open_as(&path, &format!("file-{id}"))
    }

    /// Reads the file of a library that a document knows by `id`, for when it has moved.
    pub fn open_as(path: &Path, id: &str) -> Result<Self, FileError> {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let loaded = file::load(&path)?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Library".into());
        let snap = snapshot(&loaded.doc, id, &name, version(loaded.stamp.mtime));
        Ok(Self { path, stamp: loaded.stamp, doc: loaded.doc, snap })
    }

    /// Whether the file is still the one that was read.
    pub fn on_disk(&self) -> DiskState {
        file::changed_on_disk(&self.path, &self.stamp)
    }

    /// Reads the file again when it has changed. Returns whether it had.
    pub fn refresh(&mut self) -> Result<bool, FileError> {
        match self.on_disk() {
            DiskState::Same => Ok(false),
            DiskState::Missing => Err(FileError::Missing),
            DiskState::Changed => {
                *self = Self::open_as(&self.path, self.id())?;
                Ok(true)
            }
        }
    }

    pub fn id(&self) -> &str {
        &self.snap.library_id
    }

    pub fn name(&self) -> &str {
        &self.snap.name
    }

    /// When the file was saved, in seconds since 1970.
    pub fn version(&self) -> u32 {
        self.snap.version
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn document(&self) -> &Document {
        &self.doc
    }

    pub fn components(&self) -> Vec<LibraryComponent> {
        let found = self.snap.assets.iter().filter(|a| matches!(a.kind, LibraryAssetKind::Component | LibraryAssetKind::ComponentSet));
        found
            .filter_map(|a| {
                let id = a.node?;
                let n = self.doc.get(id)?;
                let mut folder: Vec<String> = a.name.split('/').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect();
                Some(LibraryComponent {
                    key: a.key.clone(),
                    name: folder.pop().unwrap_or_else(|| a.name.clone()),
                    folder,
                    id,
                    variants: if a.kind == LibraryAssetKind::ComponentSet { n.children.len() } else { 0 },
                    description: n.component.description.clone(),
                    link: n.component.link.clone(),
                })
            })
            .collect()
    }

    pub fn styles(&self) -> Vec<LibraryStyle> {
        let style = |key: &str| key.strip_prefix("style:").map(|k| style_property(&self.doc, k));
        let found = self.snap.assets.iter().filter(|a| a.kind == LibraryAssetKind::Style);
        found.filter_map(|a| Some(LibraryStyle { key: a.key.clone(), name: a.name.clone(), property: style(&a.key)? })).collect()
    }
}

fn version(saved: SystemTime) -> u32 {
    saved.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs().min(u64::from(u32::MAX)) as u32)
}
