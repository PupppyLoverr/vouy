use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use vouy_design_core::tools::{Tools, Workspace};

/// A folder with a `designs` folder for the tools and one beside it that they must not reach.
pub struct Desk {
    pub dir: PathBuf,
}

impl Desk {
    pub fn new(test: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("vouy-design-{test}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("designs")).unwrap();
        Self { dir: dir.canonicalize().unwrap() }
    }

    pub fn root(&self) -> PathBuf {
        self.dir.join("designs")
    }

    pub fn tools(&self) -> Tools {
        Tools::with_journal(Workspace::new(vec![self.root()]).unwrap(), self.dir.join("undo"))
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
