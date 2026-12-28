//! Turns every Figma and SVG file of a folder into design files. The sources are only read,
//! nothing is replaced, and one bad file does not stop the others.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use vds_doc::Vec2;

use crate::editor::Editor;
use crate::figma;
use crate::file::{self, FileError};
use crate::ops::MAX_SVG_BYTES;
use crate::tools::no_font;

/// Files of one folder.
pub const MAX_FILES: usize = 5000;

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// What is missing or different, one sentence each.
    Made(Vec<String>),
    /// The design file exists, so nothing was done.
    There,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub job: Job,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub done: Vec<Done>,
    /// Files that were not reached because it was stopped.
    pub left: usize,
}

fn ends(path: &Path, ending: &str) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ending))
}

/// The files that stand directly in `folder`, sorted, with the names they get in `out`.
/// The names do not depend on what is in `out`, so a second run goes on where the first stopped.
pub fn plan(folder: &Path, out: &Path) -> Result<Vec<Job>, FileError> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).map_err(FileError::read)? {
        let path = entry.map_err(FileError::read)?.path();
        let hidden = path.file_name().is_none_or(|n| n.as_encoded_bytes().starts_with(b"."));
        if hidden || !(ends(&path, "fig") || ends(&path, "svg")) || !path.is_file() {
            continue;
        }
        if files.len() == MAX_FILES {
            return Err(FileError::TooLarge);
        }
        files.push(path);
    }
    // Figma files come first, so that a picture with the same name gets the number.
    files.sort_by_cached_key(|p| (ends(p, "svg"), p.clone()));
    let mut taken = HashSet::new();
    let stems: HashSet<String> = files.iter().filter_map(|p| p.file_stem()).map(|s| s.to_string_lossy().to_lowercase()).collect();
    let mut jobs: Vec<Job> = files
        .into_iter()
        .map(|from| {
            let stem = from.file_stem().unwrap_or_default().to_os_string();
            let mut name = stem.clone();
            let mut n = 2;
            while (n > 2 && stems.contains(&name.to_string_lossy().to_lowercase())) || !taken.insert(name.to_string_lossy().to_lowercase()) {
                name = OsString::from(&stem);
                name.push(format!(" {n}"));
                n += 1;
            }
            name.push(format!(".{}", file::EXTENSION));
            Job { to: out.join(name), from }
        })
        .collect();
    jobs.sort_by(|a, b| a.from.cmp(&b.from));
    Ok(jobs)
}

/// Runs the jobs one after the other. `go_on` is told how many are done and which file is next,
/// and ends the work by returning `false`. It is asked again before a file is written.
pub fn run(jobs: &[Job], mut go_on: impl FnMut(usize, &Job) -> bool) -> Report {
    let mut report = Report::default();
    for (i, job) in jobs.iter().enumerate() {
        let made = if go_on(i, job) { convert(job, || go_on(i, job)) } else { None };
        let Some(outcome) = made else {
            report.left = jobs.len() - i;
            break;
        };
        report.done.push(Done { job: job.clone(), outcome });
    }
    report
}

fn convert(job: &Job, go_on: impl FnOnce() -> bool) -> Option<Outcome> {
    if job.to.symlink_metadata().is_ok() {
        return Some(Outcome::There);
    }
    let made = catch_unwind(AssertUnwindSafe(|| read(job))).unwrap_or_else(|_| Err("It cannot be read.".into()));
    let (bytes, notes) = match made {
        Ok(made) => made,
        Err(e) => return Some(Outcome::Failed(e)),
    };
    if !go_on() {
        return None;
    }
    if let Some(Err(e)) = job.to.parent().map(fs::create_dir_all) {
        return Some(Outcome::Failed(FileError::write(e).to_string()));
    }
    Some(match file::write_atomic(&job.to, &bytes, false) {
        Ok(()) => Outcome::Made(notes),
        Err(FileError::Exists) => Outcome::There,
        Err(e) => Outcome::Failed(e.to_string()),
    })
}

fn read(job: &Job) -> Result<(Vec<u8>, Vec<String>), String> {
    let name = job.to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let (mut doc, notes) = if ends(&job.from, "svg") {
        let size = fs::metadata(&job.from).map_err(|e| FileError::read(e).to_string())?.len();
        if size > MAX_SVG_BYTES as u64 {
            return Err(FileError::TooLarge.to_string());
        }
        let bytes = fs::read(&job.from).map_err(|e| FileError::read(e).to_string())?;
        let text = String::from_utf8(bytes).map_err(|_| "It is not a text file.")?;
        let mut e = Editor::blank(&name);
        let page = e.page();
        let (_, notes) = e.import_svg_with_notes(&text, &name, page, Vec2::ZERO).map_err(|e| e.to_string())?;
        (e.doc, notes)
    } else {
        let mut made = figma::load(&job.from).map_err(|e| e.to_string())?;
        made.notes.extend(made.missing_fonts.iter().map(|f| no_font(f)));
        (made.doc, made.notes)
    };
    doc.name = name;
    Ok((file::encode(&doc).map_err(|e| e.to_string())?, notes))
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().replace(char::is_control, "?")
}

impl Done {
    /// The name of the source and what became of it.
    pub fn title(&self) -> String {
        let from = name(&self.job.from);
        match &self.outcome {
            Outcome::Made(_) => format!("{from} is now {}.", name(&self.job.to)),
            Outcome::There => format!("{from} was skipped. {} already exists.", name(&self.job.to)),
            Outcome::Failed(_) => format!("{from} was not converted."),
        }
    }

    pub fn lines(&self) -> &[String] {
        match &self.outcome {
            Outcome::Made(notes) => notes,
            Outcome::There => &[],
            Outcome::Failed(why) => std::slice::from_ref(why),
        }
    }
}

impl Report {
    fn count(&self, f: impl Fn(&Outcome) -> bool) -> usize {
        self.done.iter().filter(|d| f(&d.outcome)).count()
    }

    pub fn failed(&self) -> usize {
        self.count(|o| matches!(o, Outcome::Failed(_)))
    }

    pub fn summary(&self) -> String {
        let files = |n: usize| if n == 1 { "1 file".to_string() } else { format!("{n} files") };
        let mut out = format!("Converted: {}.", files(self.count(|o| matches!(o, Outcome::Made(_)))));
        let changed = self.count(|o| matches!(o, Outcome::Made(notes) if !notes.is_empty()));
        for (label, n) in [
            ("With something changed or left out", changed),
            ("Skipped, because the design exists", self.count(|o| *o == Outcome::There)),
            ("Not converted", self.failed()),
            ("Not reached", self.left),
        ] {
            if n > 0 {
                out += &format!(" {label}: {}.", files(n));
            }
        }
        out
    }

    pub fn text(&self) -> String {
        let mut out = self.summary();
        for done in &self.done {
            out += &format!("\n\n{}", done.title());
            done.lines().iter().for_each(|line| out += &format!("\n- {line}"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::TempDir;
    use vds_fig::{container::Compression, testkit};

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="30"><rect width="40" height="30" fill="#ff0000"/></svg>"##;

    fn names(jobs: &[Job]) -> Vec<(String, String)> {
        jobs.iter().map(|j| (name(&j.from), name(&j.to))).collect()
    }

    #[test]
    fn a_folder_is_converted_past_bad_files_and_nothing_is_replaced() {
        let dir = TempDir::new();
        let (from, out) = (dir.join("in"), dir.join("new/out"));
        fs::create_dir_all(from.join("deeper.fig")).unwrap();
        let fig = testkit::sample_fig(Compression::Zstd, true);
        for file in ["Board.fig", "second.FIG", "._Board.fig", "notes.txt"] {
            fs::write(from.join(file), &fig).unwrap();
        }
        fs::write(from.join("bad.fig"), "PK nonsense").unwrap();
        fs::write(from.join("board.svg"), SVG).unwrap();
        fs::write(from.join("bad.svg"), "<svg").unwrap();
        let jobs = plan(&from, &out).unwrap();
        let wanted = [("Board.fig", "Board"), ("bad.fig", "bad"), ("bad.svg", "bad 2"), ("board.svg", "board 2"), ("second.FIG", "second")];
        assert_eq!(names(&jobs), wanted.map(|(a, b)| (a.to_string(), format!("{b}.vouydesign"))));

        let mut seen = Vec::new();
        let report = run(&jobs, |i, job| {
            seen.push((i, name(&job.from)));
            true
        });
        assert_eq!((report.done.len(), report.failed(), report.left), (5, 2, 0), "{}", report.text());
        assert!(seen.contains(&(4, "second.FIG".into())));
        assert!(report.text().contains("Board.fig is now Board.vouydesign.\n- "), "{}", report.text());
        assert!(report.text().contains("1 FigJam item became a plain layer."));
        assert!(report.text().contains("bad.fig was not converted.\n- "));
        for (file, title) in [("Board.vouydesign", "Board"), ("board 2.vouydesign", "board 2"), ("second.vouydesign", "second")] {
            let doc = file::load(&out.join(file)).unwrap().doc;
            assert_eq!(doc.name, title);
            assert!(doc.pages.iter().any(|p| !doc.nodes[p].children.is_empty()), "{file}");
        }
        assert!(!out.join("bad.vouydesign").exists());
        assert_eq!(fs::read(from.join("Board.fig")).unwrap(), fig);

        fs::write(out.join("Board.vouydesign"), "mine").unwrap();
        let again = run(&plan(&from, &out).unwrap(), |_, _| true);
        assert_eq!(again.count(|o| *o == Outcome::There), 3, "{}", again.text());
        assert_eq!(fs::read(out.join("Board.vouydesign")).unwrap(), b"mine");
    }

    #[test]
    fn numbers_do_not_take_the_name_of_another_file() {
        let dir = TempDir::new();
        for file in ["a.fig", "a.svg", "a 2.svg"] {
            fs::write(dir.join(file), "x").unwrap();
        }
        let jobs = plan(&dir.join("."), &dir.join("out")).unwrap();
        let mut to: Vec<String> = names(&jobs).into_iter().map(|(_, to)| to).collect();
        to.sort();
        assert_eq!(to, ["a 2.vouydesign", "a 3.vouydesign", "a.vouydesign"]);
        assert!(plan(&dir.join("nowhere"), &dir.join("out")).is_err());
    }

    #[test]
    fn stopping_leaves_the_file_at_hand_and_the_rest_alone() {
        let dir = TempDir::new();
        for file in ["a.svg", "b.svg", "c.svg"] {
            fs::write(dir.join(file), SVG).unwrap();
        }
        let (jobs, out) = (plan(&dir.join("."), &dir.join("out")).unwrap(), dir.join("out"));
        let mut asked = 0;
        // The fourth question comes after b was read and before it is written.
        let report = run(&jobs, |_, _| {
            asked += 1;
            asked < 4
        });
        assert_eq!((report.done.len(), report.left), (1, 2));
        assert!(out.join("a.vouydesign").exists() && !out.join("b.vouydesign").exists());
        assert!(report.summary().contains("Not reached: 2 files."));
        assert_eq!(run(&jobs, |_, _| true).done.len(), 3);
        assert!(out.join("c.vouydesign").exists());
    }
}
