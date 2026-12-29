//! What to look at before a site goes out: how heavy its pages are and who could have trouble with them.

use vds_doc::Document;

use super::{Site, export, pages, problems};
use crate::editor::{EditResult, Editor};

/// A page that loads more than this is slow on a phone.
const HEAVY_PAGE: usize = 1_500_000;
const HEAVY_FILE: usize = 400_000;
const MOST: usize = 100;

#[derive(Debug, Default)]
pub struct Report {
    /// The name of each page file and the bytes it loads.
    pub weights: Vec<(String, usize)>,
    pub speed: Vec<String>,
    pub access: Vec<String>,
}

impl Report {
    /// Everything in sentences.
    pub fn lines(&self) -> Vec<String> {
        let weights = self.weights.iter().map(|(path, bytes)| format!("{path} loads {} KB.", bytes.div_ceil(1024)));
        weights.chain(self.speed.iter().cloned()).chain(self.access.iter().cloned()).collect()
    }
}

/// The files of the site that a page names, each once. Pictures for narrower screens are left out.
fn loads(site: &Site, html: &str, css: &str) -> usize {
    let named = |path: &str| html.contains(&format!("src=\"{path}\"")) || html.contains(&format!("/{path}\"")) || html.contains(&format!("href=\"{path}\""));
    let in_css = |path: &str| css.contains(path);
    site.files.iter().filter(|f| !f.path.ends_with(".html") && (named(&f.path) || in_css(&f.path))).map(|f| f.bytes.len()).sum()
}

pub fn report(doc: &Document) -> EditResult<Report> {
    let site = export(doc)?;
    let mut out = Report::default();
    let css = site.files.iter().find(|f| f.path == "site.css").map(|f| String::from_utf8_lossy(&f.bytes).into_owned()).unwrap_or_default();
    for f in site.files.iter().filter(|f| f.path.ends_with(".html") && f.path != "404.html") {
        let html = String::from_utf8_lossy(&f.bytes);
        let bytes = f.bytes.len() + loads(&site, &html, &css);
        if bytes > HEAVY_PAGE {
            out.speed.push(format!("{} is heavy. Use smaller pictures or fewer of them.", f.path));
        }
        match html.matches("<h1").count() {
            0 => out.access.push(format!("{} has no main heading.", f.path)),
            1 => {}
            n => out.access.push(format!("{} has {n} main headings. One is best.", f.path)),
        }
        out.weights.push((f.path.clone(), bytes));
    }
    for f in site.files.iter().filter(|f| f.path.starts_with("assets/") && f.bytes.len() > HEAVY_FILE) {
        out.speed.push(format!("{} is {} KB.", f.path, f.bytes.len() / 1024));
    }
    out.access.extend(problems(doc).into_iter().map(|p| p.text));
    let editor = Editor::open(doc.clone());
    for p in pages(doc) {
        out.access.extend(editor.review(p.frame)?.into_iter().map(|f| f.message));
    }
    out.access.truncate(MOST);
    Ok(out)
}
