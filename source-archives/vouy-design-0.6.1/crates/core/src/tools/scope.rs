//! The folders that tools may touch.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use super::ToolError;
use crate::file::{self, FileError};

/// The folders tools may read and write. Relative paths belong to the first one.
#[derive(Clone, Debug)]
pub struct Workspace {
    roots: Vec<PathBuf>,
}

impl Workspace {
    /// The first folder may not exist yet. It is made when something is written.
    pub fn new(roots: Vec<PathBuf>) -> Result<Self, ToolError> {
        if roots.is_empty() {
            return Err(ToolError("The tools need a folder to work in.".into()));
        }
        let absolute = |p: PathBuf| std::path::absolute(&p).map_err(|_| ToolError(format!("{} is not a folder.", p.display())));
        Ok(Self { roots: roots.into_iter().map(absolute).collect::<Result<_, _>>()? })
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The real place of `path`, which must have one of the `extensions` and stay in the workspace.
    pub fn place(&self, path: &str, extensions: &[&str]) -> Result<PathBuf, ToolError> {
        let given = Path::new(path);
        if path.contains('\0') || given.file_name().is_none() {
            return Err(ToolError(format!("\"{path}\" is not a file path.")));
        }
        if given.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(ToolError(format!("{path} contains \"..\". Give the path without it.")));
        }
        if !extensions.iter().any(|e| given.extension().is_some_and(|x| x.eq_ignore_ascii_case(e))) {
            let list: Vec<String> = extensions.iter().map(|e| format!(".{e}")).collect();
            return Err(ToolError(format!("{path} must end in {}.", list.join(" or "))));
        }
        let place = real(&self.roots[0].join(given)).map_err(|_| self.outside(path))?;
        let inside = self.roots.iter().filter_map(|r| real(r).ok()).any(|root| place.starts_with(&root));
        if inside { Ok(place) } else { Err(self.outside(path)) }
    }

    fn outside(&self, path: &str) -> ToolError {
        let roots: Vec<String> = self.roots.iter().map(|r| plain(r).display().to_string()).collect();
        ToolError(format!("{path} is outside the folders these tools may use: {}.", roots.join(", ")))
    }

    /// Reads a whole file of at most `limit` bytes.
    pub fn read(&self, path: &str, extensions: &[&str], limit: usize) -> Result<Vec<u8>, ToolError> {
        let place = self.place(path, extensions)?;
        let info = fs::metadata(&place).map_err(|_| ToolError(format!("{path} does not exist.")))?;
        if !info.is_file() {
            return Err(FileError::NotAFile.into());
        }
        if info.len() > limit as u64 {
            return Err(ToolError(format!("{path} is larger than {} MB.", limit / (1024 * 1024))));
        }
        fs::read(&place).map_err(|e| FileError::read(e).into())
    }

    /// Writes an export in full or not at all.
    pub fn write(&self, path: &str, extensions: &[&str], bytes: &[u8], overwrite: bool) -> Result<(), ToolError> {
        let place = self.place(path, extensions)?;
        make_folder(&place)?;
        file::write_atomic(&place, bytes, overwrite).map_err(|e| match e {
            FileError::Exists => ToolError(format!("{path} already exists. Set overwrite to true to replace it.")),
            e => e.into(),
        })
    }
}

pub(super) fn make_folder(file: &Path) -> Result<(), ToolError> {
    file.parent().map_or(Ok(()), fs::create_dir_all).map_err(|e| FileError::write(e).into())
}

/// Windows writes real paths with `\\?\` in front. People and many programs expect them without it,
/// and only long paths and special names need it.
pub(crate) fn plain(path: &Path) -> &Path {
    let Some(rest) = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) else { return path };
    let drive = matches!(rest.as_bytes(), [d, b':', b'\\', ..] if d.is_ascii_alphabetic());
    let usual = rest.split('\\').all(|part| {
        let stem = part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
        let port = stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT"));
        !part.ends_with(['.', ' ']) && !port && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
    });
    if drive && usual && rest.len() < 260 && !rest.contains('/') { Path::new(rest) } else { path }
}

/// Follows links as far as the path exists. A link that leads nowhere is an error,
/// because what is written through it would end up somewhere else.
fn real(path: &Path) -> io::Result<PathBuf> {
    let mut at = path;
    let mut rest = Vec::new();
    loop {
        if fs::symlink_metadata(at).is_ok() {
            return Ok(rest.iter().rev().fold(at.canonicalize()?, |p, part| p.join(part)));
        }
        rest.push(at.file_name().ok_or(io::ErrorKind::NotFound)?);
        at = at.parent().ok_or(io::ErrorKind::NotFound)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::TempDir;

    const ANY: &[&str] = &["vouydesign"];

    #[test]
    fn real_windows_paths_are_shown_plainly() {
        let shown = |p: &'static str| plain(Path::new(p)).to_str().unwrap();
        assert_eq!(shown(r"\\?\C:\Users\me\a.vouydesign"), r"C:\Users\me\a.vouydesign");
        for kept in [r"\\?\UNC\server\share", r"\\?\C:\a.", r"\\?\C:\nul.txt", r"\\?\C:\com1\b", r"C:\a", "/home/me", r"\\?\C:"] {
            assert_eq!(shown(kept), kept);
        }
        let long: &'static str = Box::leak(format!(r"\\?\C:\{}", "a".repeat(300)).into_boxed_str());
        assert_eq!(shown(long), long);
    }

    #[test]
    fn paths_stay_inside() {
        let dir = TempDir::new();
        let root = dir.join("root");
        let other = dir.join("other");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(&other).unwrap();
        let space = Workspace::new(vec![root.clone(), other.clone()]).unwrap();
        let ok = |p: &str| space.place(p, ANY);
        let real_root = root.canonicalize().unwrap();
        assert_eq!(ok("a.vouydesign").unwrap(), real_root.join("a.vouydesign"));
        assert_eq!(ok("new/deep/a.vouydesign").unwrap(), real_root.join("new/deep/a.vouydesign"));
        assert!(ok(other.join("a.vouydesign").to_str().unwrap()).is_ok());
        for bad in ["../a.vouydesign", "sub/../../a.vouydesign", "sub/../a.vouydesign", "/etc/a.vouydesign", "a.txt", "", "a\0.vouydesign", ".vouydesign"] {
            assert!(ok(bad).is_err(), "{bad:?}");
        }
        assert!(ok(dir.join("root2.vouydesign").to_str().unwrap()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn links_cannot_lead_out() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new();
        let root = dir.join("root");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(dir.join("secret.vouydesign"), "x").unwrap();
        symlink(&dir.path, root.join("up")).unwrap();
        symlink(dir.join("secret.vouydesign"), root.join("file.vouydesign")).unwrap();
        symlink(dir.join("not-there.vouydesign"), root.join("dangling.vouydesign")).unwrap();
        symlink(root.join("sub"), root.join("inner")).unwrap();
        let space = Workspace::new(vec![root.clone()]).unwrap();
        for bad in ["up/secret.vouydesign", "up/new.vouydesign", "file.vouydesign", "dangling.vouydesign"] {
            assert!(space.read(bad, ANY, 10).is_err(), "{bad}");
            assert!(space.write(bad, ANY, b"y", true).is_err(), "{bad}");
        }
        assert_eq!(fs::read(dir.join("secret.vouydesign")).unwrap(), b"x");
        assert!(!dir.join("not-there.vouydesign").exists());
        space.write("inner/a.vouydesign", ANY, b"y", false).unwrap();
        assert!(root.join("sub/a.vouydesign").exists());
    }

    #[test]
    fn folders_appear_with_the_first_write() {
        let dir = TempDir::new();
        let root = dir.join("later");
        let space = Workspace::new(vec![root.clone()]).unwrap();
        assert!(space.read("a.vouydesign", ANY, 10).is_err());
        assert!(!root.exists());
        space.write("x/a.vouydesign", ANY, b"1", false).unwrap();
        assert_eq!(space.read("x/a.vouydesign", ANY, 10).unwrap(), b"1");
        let again = space.write("x/a.vouydesign", ANY, b"2", false).unwrap_err().to_string();
        assert!(again.contains("overwrite"), "{again}");
        assert!(space.read("x/a.vouydesign", ANY, 0).is_err());
    }
}
