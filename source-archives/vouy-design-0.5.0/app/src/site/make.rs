//! Writes the site on another thread, into a folder the person chose or into the one for the preview.

use std::path::{Path, PathBuf};

use gpui::{Context, Window};
use vouy_design_core::export::sanitize_file_name;
use vouy_design_core::{paths, site};

use crate::overlays::dialogs::{Ask, Dialog};
use crate::workspace::Workspace;

/// Room for documents that are nested deeply.
const STACK: usize = 32 << 20;

enum Made {
    Saved(site::Site, PathBuf),
    /// Files that are there already.
    Asks(PathBuf, Vec<String>),
}

/// The folder itself when it is empty or holds a site, or else a new one inside it.
fn place_in(folder: PathBuf, name: &str) -> PathBuf {
    let empty = std::fs::read_dir(&folder).map_or(true, |mut d| d.next().is_none());
    if empty || folder.join("index.html").is_file() { folder } else { folder.join(name) }
}

fn save(made: site::Site, folder: PathBuf, over: bool) -> Result<Made, String> {
    let there = site::existing(&made, &folder);
    if !over && !there.is_empty() {
        return Ok(Made::Asks(folder, there));
    }
    site::write(&made, &folder, over).map_err(|e| e.to_string())?;
    Ok(Made::Saved(made, folder))
}

/// Makes a folder that only this person can read.
fn private_folder(folder: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        builder.mode(0o700).create(folder)?;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
    }
    #[cfg(not(unix))]
    builder.create(folder)
}

/// The preview has a folder of its own, which only ever holds the last one.
fn save_preview(mut made: site::Site, folder: &Path, widths: [u16; 2]) -> Result<Made, String> {
    made.files.push(site::File { path: WIDTHS.into(), bytes: side_by_side(widths).into_bytes() });
    // Two windows can ask at the same time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    match folder.symlink_metadata() {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(folder).map_err(|e| format!("The last preview could not be removed. {e}"))?,
        Ok(_) => return Err("Something else is in the place of the preview.".into()),
        Err(_) => {}
    }
    private_folder(folder).map_err(|e| format!("The folder for the preview could not be made. {e}"))?;
    save(made, folder.into(), false)
}

const WIDTHS: &str = "_widths.html";

/// The start page at three widths next to each other. Only the preview has this page.
fn side_by_side([phone, tablet]: [u16; 2]) -> String {
    let (small, middle) = (phone.min(390), (phone + tablet) / 2);
    let frames: String = [("Phone", small), ("Tablet", middle), ("Desktop", tablet.max(1280) + 160)]
        .iter()
        .map(|(name, w)| format!("<figure><figcaption>{name}, {w} wide</figcaption><iframe src=\"index.html\" style=\"width:{w}px\"></iframe></figure>\n"))
        .collect();
    format!(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<title>Widths side by side</title>\n<style>body{{display:flex;gap:24px;margin:24px;font:14px system-ui}}\
         figure{{margin:0}}iframe{{display:block;height:85vh;margin-top:8px;border:1px solid #888}}</style>\n{frames}"
    )
}

/// A file as an address for the browser.
fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with('/') { "file://" } else { "file:///" });
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

impl Workspace {
    pub fn ask_site_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.site.busy {
            self.settle(cx);
            self.pick(Ask::SiteFolder, window, cx);
        }
    }

    /// Writes the site into the folder that was chosen.
    pub fn export_site(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let name = if self.ed.doc.site.name.is_empty() { &self.ed.doc.name } else { &self.ed.doc.site.name };
        self.write_site(place_in(folder, &sanitize_file_name(name)), false, cx);
    }

    pub fn write_site(&mut self, folder: PathBuf, over: bool, cx: &mut Context<Self>) {
        self.make_site(
            cx,
            move |made| save(made, folder, over),
            |this, made, folder, cx| {
                let pages = if made.pages == 1 { "1 page".to_string() } else { format!("{} pages", made.pages) };
                let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                this.say(format!("Saved {pages} in {name}."), false, cx);
                // A dialog that was opened meanwhile stays.
                if this.dialog.is_none() && !made.notes.is_empty() {
                    this.dialog = Some(Dialog::SiteNotes(made.notes));
                }
            },
        );
    }

    pub fn preview_site(&mut self, cx: &mut Context<Self>) {
        self.open_preview("index.html", cx);
    }

    /// The preview with phone, tablet and desktop next to each other.
    pub fn preview_widths(&mut self, cx: &mut Context<Self>) {
        self.open_preview(WIDTHS, cx);
    }

    fn open_preview(&mut self, page: &'static str, cx: &mut Context<Self>) {
        self.settle(cx);
        let s = self.ed.site();
        let widths = [if s.narrow == 0 { site::NARROW } else { s.narrow }, if s.tablet == 0 { site::TABLET } else { s.tablet }];
        let folder = paths::data_dir().join("site-preview");
        self.make_site(
            cx,
            move |made| save_preview(made, &folder, widths),
            move |this, _, folder, cx| {
                cx.open_url(&file_url(&folder.join(page)));
                this.hint("The preview opens in your browser.", cx);
            },
        );
    }

    fn make_site(
        &mut self,
        cx: &mut Context<Self>,
        save: impl FnOnce(site::Site) -> Result<Made, String> + Send + 'static,
        then: impl FnOnce(&mut Self, site::Site, &Path, &mut Context<Self>) + 'static,
    ) {
        if std::mem::replace(&mut self.site.busy, true) {
            return;
        }
        cx.notify();
        let doc = self.ed.doc.clone();
        let work = move || save(site::export(&doc).map_err(|e| e.to_string())?);
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_executor()
                .spawn(async move {
                    let thread = std::thread::Builder::new().stack_size(STACK).spawn(work).map_err(|e| e.to_string())?;
                    thread.join().unwrap_or_else(|_| Err("The site could not be made.".into()))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.site.busy = false;
                match done {
                    Ok(Made::Saved(made, folder)) => then(this, made, &folder, cx),
                    Ok(Made::Asks(folder, there)) => this.dialog = Some(Dialog::SiteReplace(folder, there)),
                    Err(e) => this.say(e, true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What the question before replacing files says.
    pub fn site_replace_text(folder: &Path, there: &[String]) -> String {
        let first = there.iter().find(|f| *f == "index.html").or(there.first()).cloned().unwrap_or_default();
        let more = match there.len() - 1.min(there.len()) {
            0 => String::new(),
            1 => " and 1 other file".into(),
            n => format!(" and {n} other files"),
        };
        format!("{first}{more} of the site are in {} already. Everything else in that folder stays.", folder.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_files() {
        assert_eq!(file_url(Path::new("/home/a b/ø#?.html")), "file:///home/a%20b/%C3%B8%23%3F.html");
        assert_eq!(file_url(Path::new("C:\\Users\\x\\index.html")), "file:///C:/Users/x/index.html");
    }

    #[cfg(unix)]
    #[test]
    fn only_this_person_reads_the_preview() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("vouy-design-private-{}", std::process::id()));
        let site = || site::Site { files: vec![site::File { path: "index.html".into(), bytes: b"x".to_vec() }], pages: 1, notes: Vec::new() };
        for _ in 0..2 {
            assert!(save_preview(site(), &dir, [640, 900]).is_ok());
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_with_other_things_gets_a_new_one() {
        let dir = std::env::temp_dir().join(format!("vouy-design-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(place_in(dir.clone(), "Site"), dir);
        std::fs::write(dir.join("notes.txt"), "x").unwrap();
        assert_eq!(place_in(dir.clone(), "Site"), dir.join("Site"));
        std::fs::write(dir.join("index.html"), "x").unwrap();
        assert_eq!(place_in(dir.clone(), "Site"), dir);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
