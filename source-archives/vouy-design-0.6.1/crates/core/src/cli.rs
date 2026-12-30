//! The command line, for everything that needs no window.

mod tokens;

use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use serde_json::json;
use vds_doc::{Document, NodeId};

use crate::bridge::{self, BridgeError, OpenRequest};
use crate::figma;
use crate::file;
use crate::folder;
use crate::html_import;
use crate::mcp;
use crate::merge;
use crate::ops::prototype::screen_of;
use crate::ops::{Film, export_jobs};
use crate::play::{self, Player};
use crate::site;
use crate::tools::{self, Exporter, Format, MAX_SCALE, MIN_SCALE, ToolError, Tools, What};
use crate::video::{self, Kind, VideoError};

const HELP: &str = "\
vo.uy Design

Usage:
  vouy-design [FILE]             Open the app, with a design file if one is given
  vouy-design open [OPTIONS]     Open the app for a vo.uy project
  vouy-design export FILE --to OUT [--page NAME] [--layer NAME|ID] [--scale N] [--overwrite]
                                 Write a page or a layer as .svg, .png, .jpg or .pdf
  vouy-design export FILE --to OUT.mp4 --layer NAME|ID [--page NAME] [--fps N] [--scale N]
                     [--transparent] [--overwrite]
                                 Write the animation of a layer as .mp4 or .webm. This needs ffmpeg.
                                 Only .webm can be transparent
  vouy-design export FILE --all --to FOLDER [--page NAME] [--overwrite]
                                 Write every file that the export settings of the layers ask for
  vouy-design prototype FILE --to OUT.html [--start NAME|ID] [--scale N] [--overwrite]
                                 Write the prototype as one web page that plays by itself
  vouy-design site FILE FOLDER [--overwrite]
                                 Write the pages of the file as a website: HTML, one style sheet,
                                 pictures and fonts
  vouy-design check FILE         Say whether a design file is sound
  vouy-design convert FILE OUT [--overwrite]
                                 Make a .vouydesign file from a Figma .fig or REST .json file
                                 or a web page (.html, as it looks 1440 wide),
                                 or a REST .json file, without its pictures, from a .vouydesign file
  vouy-design tokens export FILE --to OUT [--format json|css|tailwind|design_md] [--overwrite]
                                 Write variables and styles as design tokens: .json, .css or .md
  vouy-design tokens import FILE TOKENS [--collection NAME] [--mode NAME] [--apply]
                                 List what a .json or .css file of tokens would change.
                                 With --apply the design file is changed
  vouy-design diff A B [--json]  Say what changed from design A to design B
  vouy-design diff --text FILE   Write a design as lines of text
  vouy-design merge BASE OURS THEIRS -o OUT [--overwrite]
                                 Put two changed versions of BASE together. With conflicts OUT has
                                 ours, they are listed, and the exit code is 1
  vouy-design git-setup          Print how Git can show and merge design files
  vouy-design import FOLDER OUT  Make a .vouydesign file in the folder OUT from every .fig and .svg
                                 file in FOLDER. Files that exist are kept
  vouy-design mcp [--root DIR]...
                                 Serve the design tools over MCP on standard input and output
  vouy-design handshake          Print the version and protocol as JSON
  vouy-design --version
  vouy-design --help
";

pub use tokens::TokensCommand;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// The only one that needs the app.
    Window(OpenRequest),
    Mcp {
        roots: Vec<PathBuf>,
    },
    Export(Export),
    Prototype(Prototype),
    Site {
        file: PathBuf,
        folder: PathBuf,
        overwrite: bool,
    },
    Check(PathBuf),
    Tokens(TokensCommand),
    Convert {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
    },
    Compare(merge::cli::Command),
    Import {
        folder: PathBuf,
        out: PathBuf,
    },
    Handshake,
    Version,
    Help,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub file: PathBuf,
    pub to: PathBuf,
    pub page: Option<String>,
    pub layer: Option<String>,
    pub scale: f32,
    /// Pictures a second of a video.
    pub fps: Option<u32>,
    pub transparent: bool,
    pub overwrite: bool,
    /// Everything with export settings, into the folder `to`.
    pub all: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prototype {
    pub file: PathBuf,
    pub to: PathBuf,
    /// The frame to begin with. Without it, that of the first flow.
    pub start: Option<String>,
    pub scale: f32,
    pub overwrite: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error("{0} Try --help.")]
    Usage(String),
    #[error("{0}")]
    Open(#[from] BridgeError),
}

fn usage<T>(message: impl Into<String>) -> Result<T, CliError> {
    Err(CliError::Usage(message.into()))
}

/// Reads the arguments after the program name.
pub fn parse(args: &[OsString]) -> Result<Command, CliError> {
    let Some((first, rest)) = args.split_first() else {
        return Ok(Command::Window(bridge::parse_open(args)?));
    };
    let alone = |command: Command| if rest.is_empty() { Ok(command) } else { usage(format!("{} takes no arguments.", first.to_string_lossy())) };
    match first.to_str() {
        Some("--help" | "-h" | "help") => Ok(Command::Help),
        Some("--version" | "-V") => alone(Command::Version),
        Some("handshake") => alone(Command::Handshake),
        Some("mcp") => parse_mcp(rest),
        Some("check") => match rest {
            [file] if !is_option(file) => Ok(Command::Check(file.into())),
            _ => usage("check needs one file."),
        },
        Some("convert") => {
            let (options, files): (Vec<_>, Vec<_>) = rest.iter().partition(|a| is_option(a));
            match (files.as_slice(), options.as_slice()) {
                ([from, to], []) => Ok(Command::Convert { from: from.into(), to: to.into(), overwrite: false }),
                ([from, to], [o]) if *o == "--overwrite" => Ok(Command::Convert { from: from.into(), to: to.into(), overwrite: true }),
                _ => usage("convert needs two files, and takes --overwrite."),
            }
        }
        Some("import") => match rest {
            [folder, out] if !is_option(folder) && !is_option(out) => Ok(Command::Import { folder: folder.into(), out: out.into() }),
            _ => usage("import needs two folders."),
        },
        Some("site") => {
            let (options, files): (Vec<_>, Vec<_>) = rest.iter().partition(|a| is_option(a));
            match (files.as_slice(), options.as_slice()) {
                ([file, folder], []) => Ok(Command::Site { file: file.into(), folder: folder.into(), overwrite: false }),
                ([file, folder], [o]) if *o == "--overwrite" => Ok(Command::Site { file: file.into(), folder: folder.into(), overwrite: true }),
                _ => usage("site needs a file and a folder, and takes --overwrite."),
            }
        }
        Some("tokens") => tokens::parse(rest).map(Command::Tokens),
        Some(name @ ("diff" | "merge" | "git-setup")) => merge::cli::parse(name, rest).map(Command::Compare).or_else(usage),
        Some("prototype") => parse_prototype(rest),
        Some("export") => parse_export(rest),
        _ => Ok(Command::Window(bridge::parse_open(args)?)),
    }
}

fn is_option(arg: &OsString) -> bool {
    arg.as_encoded_bytes().starts_with(b"-")
}

fn parse_mcp(args: &[OsString]) -> Result<Command, CliError> {
    let mut roots = Vec::new();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match (arg.to_str(), args.next()) {
            (Some("--root"), Some(dir)) if !dir.is_empty() => roots.push(dir.into()),
            (Some("--root"), _) => return usage("--root needs a folder."),
            _ => return usage(format!("mcp does not know \"{}\".", arg.to_string_lossy())),
        }
    }
    Ok(Command::Mcp { roots })
}

fn parse_export(args: &[OsString]) -> Result<Command, CliError> {
    let (mut file, mut to, mut page, mut layer, mut scale, mut overwrite, mut all) = (None, None, None, None, None, false, false);
    let (mut fps, mut transparent) = (None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let name = arg.to_string_lossy();
        let slot = match name.as_ref() {
            "--overwrite" => {
                overwrite = true;
                continue;
            }
            "--all" => {
                all = true;
                continue;
            }
            "--transparent" => {
                transparent = true;
                continue;
            }
            "--fps" => &mut fps,
            "--to" => &mut to,
            "--page" => &mut page,
            "--layer" => &mut layer,
            "--scale" => &mut scale,
            _ if is_option(arg) => return usage(format!("export does not know \"{name}\".")),
            _ if file.is_none() => {
                file = Some(PathBuf::from(arg));
                continue;
            }
            _ => return usage("export takes one file."),
        };
        let Some(value) = args.next().filter(|v| !v.is_empty()) else { return usage(format!("{name} needs a value.")) };
        if slot.replace(value.clone()).is_some() {
            return usage(format!("{name} is given twice."));
        }
    }
    let (Some(file), Some(to)) = (file, to) else { return usage("export needs a file and --to.") };
    if all && (layer.is_some() || scale.is_some()) {
        return usage("--all uses the export settings of the layers, without --layer and --scale.");
    }
    let video = !all && Kind::of(Path::new(&to)).is_some();
    if !video && (fps.is_some() || transparent) {
        return usage("--fps and --transparent are for .mp4 and .webm files.");
    }
    if video && layer.is_none() {
        return usage("A video needs --layer, the frame or layer that is animated.");
    }
    let fps = match fps.map(|v: OsString| v.to_str().and_then(|s| s.parse::<u32>().ok()).filter(|n| (1..=60).contains(n))) {
        Some(None) => return usage("--fps must be a whole number from 1 to 60."),
        fps => fps.flatten(),
    };
    let scale = match scale {
        None => 1.,
        Some(s) => match s.to_str().and_then(|s| s.parse::<f32>().ok()).filter(|s| (MIN_SCALE..=MAX_SCALE).contains(s)) {
            Some(s) => s,
            None => return usage(format!("--scale must be a number from {MIN_SCALE} to {MAX_SCALE}.")),
        },
    };
    let text = |v: Option<OsString>| v.map(|v| v.to_string_lossy().into_owned());
    Ok(Command::Export(Export { file, to: to.into(), page: text(page), layer: text(layer), scale, fps, transparent, overwrite, all }))
}

fn parse_prototype(args: &[OsString]) -> Result<Command, CliError> {
    let (mut file, mut to, mut start, mut scale, mut overwrite) = (None, None, None, None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let name = arg.to_string_lossy();
        let slot = match name.as_ref() {
            "--overwrite" => {
                overwrite = true;
                continue;
            }
            "--to" => &mut to,
            "--start" => &mut start,
            "--scale" => &mut scale,
            _ if is_option(arg) => return usage(format!("prototype does not know \"{name}\".")),
            _ if file.is_none() => {
                file = Some(PathBuf::from(arg));
                continue;
            }
            _ => return usage("prototype takes one file."),
        };
        let Some(value) = args.next().filter(|v| !v.is_empty()) else { return usage(format!("{name} needs a value.")) };
        if slot.replace(value.clone()).is_some() {
            return usage(format!("{name} is given twice."));
        }
    }
    let (Some(file), Some(to)) = (file, to) else { return usage("prototype needs a file and --to.") };
    let scale = match scale {
        None => 2.,
        Some(s) => match s.to_str().and_then(|s| s.parse::<f32>().ok()).filter(|s| (0.5..=4.).contains(s)) {
            Some(s) => s,
            None => return usage("--scale must be a number from 0.5 to 4."),
        },
    };
    Ok(Command::Prototype(Prototype { file, to: to.into(), start: start.map(|v| v.to_string_lossy().into_owned()), scale, overwrite }))
}

/// Runs a command and returns the exit code: 0 when it worked, 1 when it failed, 2 for wrong usage.
pub fn run(command: Command) -> i32 {
    match execute(command, &mut io::stdout().lock()) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("vouy-design: {e}");
            1
        }
    }
}

fn execute(command: Command, out: &mut impl Write) -> Result<i32, ToolError> {
    let text = match command {
        // The app opens windows itself.
        Command::Window(_) => return Ok(2),
        Command::Mcp { roots } => {
            let tools = Tools::new(mcp::workspace(roots)?);
            return mcp::serve(&tools, io::stdin().lock(), out).map(|()| 0).map_err(|e| ToolError(format!("The connection failed: {e}.")));
        }
        Command::Export(export) if export.all => write_all(&export)?,
        Command::Export(export) => write_export(&export)?,
        Command::Prototype(prototype) => write_prototype(&prototype)?,
        Command::Site { file, folder, overwrite } => write_site(&file, &folder, overwrite)?,
        Command::Check(path) => {
            let (doc, notes) = load(&path)?;
            let layers: usize = doc.pages.iter().map(|p| on_page(&doc, *p).len()).sum();
            format!("{}: fine. Pages: {}, layers: {layers}.{}", path.display(), doc.pages.len(), lines(&notes))
        }
        Command::Tokens(command) => tokens::run(&command)?,
        Command::Convert { from, to, overwrite } => convert(&from, &to, overwrite)?,
        Command::Compare(command) => {
            let (text, code) = merge::cli::run(command).map_err(ToolError)?;
            return writeln!(out, "{}", text.trim_end()).map(|()| code).map_err(|e| ToolError(format!("The answer could not be printed: {e}.")));
        }
        Command::Import { folder, out } => import_folder(&folder, &out)?,
        Command::Handshake => bridge::handshake().map_err(|e| ToolError(e.to_string()))?,
        Command::Version => bridge::version_line(),
        Command::Help => HELP.into(),
    };
    writeln!(out, "{}", text.trim_end()).map(|()| 0).map_err(|e| ToolError(format!("The answer could not be printed: {e}.")))
}

fn write_export(x: &Export) -> Result<String, ToolError> {
    let to = x.to.display();
    if let Some(kind) = Kind::of(&x.to) {
        return write_video(x, kind);
    }
    let format = x.to.extension().and_then(|e| Format::named(&e.to_string_lossy())).filter(|f| !f.extensions().is_empty());
    let Some(format) = format else { return Err(ToolError(format!("{to} must end in .svg, .png, .jpg, .pdf, .mp4 or .webm."))) };
    let (doc, _) = load(&x.file)?;
    let page = match &x.page {
        Some(name) => Some(tools::page(&doc, &json!(name))?),
        None => None,
    };
    let what = match &x.layer {
        Some(layer) => What::Layers(vec![find_layer(&doc, page, layer)?]),
        None => What::Page(page.map_or_else(|| tools::page(&doc, &json!(null)), Ok)?),
    };
    let (bytes, notes) = tools::render_noted(doc, &what, format, x.scale)?;
    write(&x.to, &bytes, x.overwrite)?;
    Ok(format!("{to}: {} bytes.{}", bytes.len(), lines(&notes)))
}

fn write_video(x: &Export, kind: Kind) -> Result<String, ToolError> {
    let to = x.to.display();
    let (doc, _) = load(&x.file)?;
    let page = x.page.as_ref().map(|name| tools::page(&doc, &json!(name))).transpose()?;
    let id = find_layer(&doc, page, x.layer.as_deref().unwrap_or_default())?;
    let paper = (!x.transparent).then(|| tools::page_color(&doc, id));
    let options = video::Options { kind, fps: x.fps.unwrap_or(25), scale: x.scale, paper };
    let made = video::write(&mut Film::new(&doc, id)?, &options, &x.to, x.overwrite, &Default::default()).map_err(|e| match e {
        VideoError::File(file::FileError::Exists) => ToolError(format!("{to} already exists. Use --overwrite to replace it.")),
        e => ToolError(format!("{to}: {e}")),
    })?;
    Ok(format!("{to}: {} bytes. Pictures: {}, {} x {}.", made.bytes, made.frames, made.width, made.height))
}

/// Checks everything that can be checked before the first file is written.
fn write_all(x: &Export) -> Result<String, ToolError> {
    let folder = x.to.display();
    let (doc, _) = load(&x.file)?;
    let page = x.page.as_ref().map(|name| tools::page(&doc, &json!(name))).transpose()?;
    let jobs = export_jobs(&doc, page, None);
    if jobs.is_empty() {
        return Err(ToolError("No layer has export settings.".into()));
    }
    if x.to.exists() && !x.to.is_dir() {
        return Err(ToolError(format!("{folder} is not a folder.")));
    }
    if !x.overwrite
        && let Some(job) = jobs.iter().find(|j| x.to.join(&j.file).symlink_metadata().is_ok())
    {
        return Err(ToolError(format!("{} already exists. Use --overwrite to replace files.", x.to.join(&job.file).display())));
    }
    std::fs::create_dir_all(&x.to).map_err(|e| ToolError(format!("{folder}: {}", file::FileError::write(e))))?;
    let mut exporter = Exporter::new(doc);
    let mut failed = Vec::new();
    for job in &jobs {
        let made = exporter.render(job.node, &job.preset).map_err(|e| e.to_string());
        if let Err(e) = made.and_then(|bytes| file::write_atomic(&x.to.join(&job.file), &bytes, x.overwrite).map_err(|e| e.to_string())) {
            failed.push(format!("{}: {e}", job.file));
        }
    }
    let count = |n: usize| if n == 1 { "1 file".into() } else { format!("{n} files") };
    let written = jobs.len() - failed.len();
    match failed.is_empty() {
        true => Ok(format!("{folder}: {}.{}", count(written), lines(&exporter.notes))),
        false => Err(ToolError(format!("{} written to {folder}, {} not:\n{}", count(written), count(failed.len()), failed.join("\n")))),
    }
}

fn write_site(from: &Path, folder: &Path, overwrite: bool) -> Result<String, ToolError> {
    let to = folder.display();
    let (doc, mut notes) = load(from)?;
    if folder.exists() && !folder.is_dir() {
        return Err(ToolError(format!("{to} is not a folder.")));
    }
    let made = site::export(&doc).map_err(|e| ToolError(e.to_string()))?;
    if let Some(name) = site::existing(&made, folder).first().filter(|_| !overwrite) {
        return Err(ToolError(format!("{} already exists. Use --overwrite to replace files.", folder.join(name).display())));
    }
    site::write(&made, folder, overwrite).map_err(|e| ToolError(format!("{to}: {e}")))?;
    notes.extend(site::problems(&doc).into_iter().map(|p| p.text));
    notes.extend(made.notes);
    Ok(format!("{to}: {} files. Pages: {}.{}", made.files.len(), made.pages, lines(&notes)))
}

fn write_prototype(x: &Prototype) -> Result<String, ToolError> {
    let to = x.to.display();
    if !x.to.extension().is_some_and(|e| ["html", "htm"].iter().any(|h| e.eq_ignore_ascii_case(h))) {
        return Err(ToolError(format!("{to} must end in .html.")));
    }
    let (doc, mut notes) = load(&x.file)?;
    let start = match &x.start {
        Some(name) => find_layer(&doc, None, name)?,
        None => {
            let flow = doc.flows.iter().map(|f| f.start).find(|f| screen_of(&doc, *f) == Some(*f));
            let first = || doc.pages.iter().find_map(|p| Player::start_on(&doc, *p));
            flow.or_else(first).ok_or_else(|| ToolError("There is no frame to start from.".into()))?
        }
    };
    let made = play::export_html(&doc, start, x.scale).map_err(|e| ToolError(e.to_string()))?;
    write(&x.to, made.html.as_bytes(), x.overwrite)?;
    notes.extend(made.notes);
    Ok(format!("{to}: {} bytes. Frames: {}.{}", made.html.len(), made.screens, lines(&notes)))
}

fn write(to: &Path, bytes: &[u8], overwrite: bool) -> Result<(), ToolError> {
    file::write_atomic(to, bytes, overwrite).map(drop).map_err(|e| match e {
        file::FileError::Exists => ToolError(format!("{} already exists. Use --overwrite to replace it.", to.display())),
        e => ToolError(format!("{}: {e}", to.display())),
    })
}

/// A design file, or a Figma file or a web page with what was lost on the way.
fn load(path: &Path) -> Result<(Document, Vec<String>), ToolError> {
    let failed = |e: &dyn std::fmt::Display| ToolError(format!("{}: {e}", path.display()));
    if !figma::is_figma(path) && !html_import::is_html(path) {
        return file::load(path).map(|l| (l.doc, Vec::new())).map_err(|e| failed(&e));
    }
    let made = if html_import::is_html(path) {
        html_import::load(path, html_import::WIDTH).map_err(|e| failed(&e))
    } else {
        figma::load(path).map_err(|e| failed(&e))
    };
    let mut made = made?;
    made.notes.extend(made.missing_fonts.iter().map(|f| tools::no_font(f)));
    Ok((made.doc, made.notes))
}

fn lines(notes: &[String]) -> String {
    notes.iter().map(|n| format!("\n{n}")).collect()
}

fn convert(from: &Path, to: &Path, overwrite: bool) -> Result<String, ToolError> {
    let ends = |path: &Path, ending: &str| path.extension().is_some_and(|x| x.eq_ignore_ascii_case(ending));
    let (bytes, notes) = if (figma::is_figma(from) || html_import::is_html(from)) && ends(to, file::EXTENSION) {
        let (mut doc, notes) = load(from)?;
        if let Some(stem) = to.file_stem() {
            doc.name = stem.to_string_lossy().into_owned();
        }
        (file::encode(&doc).map_err(|e| ToolError(format!("{}: {e}", from.display())))?, notes)
    } else if ends(from, file::EXTENSION) && ends(to, "json") {
        let (doc, _) = load(from)?;
        let left_out =
            if doc.images.is_empty() { Vec::new() } else { vec![format!("Pictures cannot be kept in this format. Left out: {}.", doc.images.len())] };
        (figma::rest_json(&doc), left_out)
    } else {
        return Err(ToolError("convert makes a .vouydesign file from a .fig, .json or .html file, or a .json file from a .vouydesign file.".into()));
    };
    write(to, &bytes, overwrite)?;
    Ok(format!("{}: {} bytes.{}", to.display(), bytes.len(), lines(&notes)))
}

fn import_folder(from: &Path, out: &Path) -> Result<String, ToolError> {
    let jobs = folder::plan(from, out).map_err(|e| ToolError(format!("{}: {e}", from.display())))?;
    if jobs.is_empty() {
        return Err(ToolError(format!("{} has no .fig or .svg files.", from.display())));
    }
    if out.exists() && !out.is_dir() {
        return Err(ToolError(format!("{} is not a folder.", out.display())));
    }
    let shown = io::stderr().is_terminal();
    let report = folder::run(&jobs, |i, job| {
        if shown {
            let name = job.from.file_name().unwrap_or_default().to_string_lossy().replace(char::is_control, "?");
            eprint!("\r\x1b[K{} of {}: {name}", i + 1, jobs.len());
        }
        true
    });
    if shown {
        eprint!("\r\x1b[K");
    }
    if report.failed() > 0 { Err(ToolError(report.text())) } else { Ok(report.text()) }
}

fn on_page(doc: &Document, page: NodeId) -> Vec<NodeId> {
    let mut layers = Vec::new();
    doc.walk(page, |n, depth| {
        if depth > 0 {
            layers.push(n.id);
        }
    });
    layers
}

/// The layer with this name, or else with this id.
fn find_layer(doc: &Document, page: Option<NodeId>, wanted: &str) -> Result<NodeId, ToolError> {
    let pages = doc.pages.iter().filter(|p| page.is_none_or(|only| only == **p));
    let all: Vec<NodeId> = pages.flat_map(|p| on_page(doc, *p)).collect();
    let mut found: Vec<NodeId> = all.iter().copied().filter(|id| doc.get(*id).is_some_and(|n| n.name == wanted)).collect();
    if found.is_empty() {
        found.extend(all.into_iter().filter(|id| wanted.parse() == Ok(id.0)));
    }
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(ToolError(format!("There is no layer \"{wanted}\"."))),
        several => {
            let ids: Vec<String> = several.iter().map(|id| id.0.to_string()).collect();
            Err(ToolError(format!("Several layers fit \"{wanted}\": {}. Rename one, or use the id of one.", ids.join(", "))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::{TempDir, sample};

    fn args(list: &[&str]) -> Result<Command, CliError> {
        parse(&list.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn commands_are_told_apart_from_files() {
        assert_eq!(args(&[]).unwrap(), Command::Window(OpenRequest::default()));
        assert_eq!(args(&["--version"]).unwrap(), Command::Version);
        assert_eq!(args(&["-h"]).unwrap(), Command::Help);
        assert_eq!(args(&["handshake"]).unwrap(), Command::Handshake);
        assert_eq!(args(&["check", "a.vouydesign"]).unwrap(), Command::Check("a.vouydesign".into()));
        assert_eq!(args(&["mcp", "--root", "/a", "--root", "/b"]).unwrap(), Command::Mcp { roots: vec!["/a".into(), "/b".into()] });
        let dir = TempDir::new();
        let file = dir.join("a.vouydesign");
        std::fs::write(&file, "x").unwrap();
        assert!(matches!(args(&[file.to_str().unwrap()]).unwrap(), Command::Window(r) if r.path.is_some()));
        assert!(matches!(args(&["/x/a.vouydesign"]), Err(CliError::Open(_))));
        assert_eq!(
            args(&["convert", "a.fig", "--overwrite", "b.vouydesign"]).unwrap(),
            Command::Convert { from: "a.fig".into(), to: "b.vouydesign".into(), overwrite: true }
        );
        assert_eq!(args(&["import", "a", "b"]).unwrap(), Command::Import { folder: "a".into(), out: "b".into() });
        let wrong: [&[&str]; 15] = [
            &["import", "a"],
            &["import", "a", "b", "--overwrite"],
            &["export", "a.vouydesign", "--all"],
            &["export", "a.vouydesign", "--all", "--to", "out", "--scale", "2"],
            &["convert", "a.fig"],
            &["convert", "a.fig", "b.vouydesign", "--force"],
            &["check"],
            &["check", "a", "b"],
            &["mcp", "--root"],
            &["mcp", "/a"],
            &["handshake", "x"],
            &["export", "a.vouydesign"],
            &["export", "a.vouydesign", "--to", "a.png", "--scale", "9"],
            &["export", "a.vouydesign", "--to", "a.png", "--scale", "NaN"],
            &["export", "a.vouydesign", "--to", "a.png", "--to", "b.png"],
        ];
        for w in wrong {
            assert!(args(w).is_err(), "{w:?}");
        }
    }

    #[test]
    fn exports_everything_with_settings() {
        use vds_doc::{ExportConstraint, ExportFileFormat, ExportPreset};
        let dir = TempDir::new();
        let run = |list: &[&str]| {
            let mut out = Vec::new();
            execute(args(list).unwrap(), &mut out).map(|_| String::from_utf8(out).unwrap()).map_err(|e| e.to_string())
        };
        let mut doc = sample();
        let (file, to) = (dir.join("a.vouydesign"), dir.join("new/out"));
        let paths = [file.to_str().unwrap().to_string(), to.to_str().unwrap().to_string()];
        let all = ["export", &paths[0], "--all", "--to", &paths[1]];
        std::fs::write(&file, file::encode(&doc).unwrap()).unwrap();
        assert!(run(&all).unwrap_err().contains("export settings") && !to.exists());
        let layers = on_page(&doc, doc.pages[0]);
        let preset = |format, scale, suffix: &str| ExportPreset { format, constraint: ExportConstraint::Scale(scale), suffix: suffix.into() };
        doc.get_mut(layers[0]).unwrap().export_settings = vec![preset(ExportFileFormat::Png, 2., "@2x"), preset(ExportFileFormat::Pdf, 1., "")];
        doc.get_mut(layers[1]).unwrap().name = "../../up".into();
        doc.get_mut(layers[1]).unwrap().export_settings = vec![preset(ExportFileFormat::Svg, 1., "")];
        std::fs::write(&file, file::encode(&doc).unwrap()).unwrap();
        assert!(run(&all).unwrap().contains("3 files"));
        let mut names: Vec<String> = std::fs::read_dir(&to).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["Frame.pdf", "Frame@2x.png", "_.._up.svg"]);
        assert_eq!(image::open(to.join("Frame@2x.png")).unwrap().width(), 600);
        assert!(run(&all).unwrap_err().contains("--overwrite"));
        assert!(run(&[&all[..], &["--overwrite", "--page", "Page 1"]].concat()).is_ok());
        assert!(run(&["export", &paths[0], "--all", "--to", &paths[0]]).unwrap_err().contains("not a folder"));
        // One that cannot be made does not stop the others.
        doc.get_mut(layers[0]).unwrap().export_settings[0].constraint = ExportConstraint::Width(16_384.);
        doc.get_mut(layers[0]).unwrap().size = vds_doc::Vec2::new(1., 1.);
        std::fs::write(&file, file::encode(&doc).unwrap()).unwrap();
        let error = run(&[&all[..], &["--overwrite"]].concat()).unwrap_err();
        assert!(error.contains("2 files written") && error.contains("Frame@2x.png"), "{error}");
    }

    #[test]
    fn exports_a_video() {
        let of = |list: &[&str]| args(&[&["export", "a.vouydesign", "--to"], list].concat());
        for wrong in [&["a.mp4"][..], &["a.png", "--fps", "9"], &["a.png", "--transparent"], &["a.mp4", "--layer", "x", "--fps", "0"]] {
            assert!(of(wrong).is_err(), "{wrong:?}");
        }
        let Command::Export(x) = of(&["a.webm", "--layer", "x", "--fps", "9", "--transparent"]).unwrap() else { panic!() };
        assert_eq!((x.fps, x.transparent), (Some(9), true));
        if video::find_ffmpeg().is_none() {
            println!("skipped: ffmpeg is not installed");
            return;
        }
        let dir = TempDir::new();
        let mut e = crate::editor::Editor::open(sample());
        let id = e.doc.get(e.page()).unwrap().children[0];
        e.add_preset(&[id], "Rise", 0).unwrap();
        e.set_timeline(500, 60, false).unwrap();
        let (file, to) = (dir.join("a.vouydesign"), dir.join("a.mp4"));
        std::fs::write(&file, file::encode(&e.doc).unwrap()).unwrap();
        let list = ["export", file.to_str().unwrap(), "--to", to.to_str().unwrap(), "--layer", "Frame", "--scale", "0.25", "--fps", "8"];
        let run = |list: &[&str]| execute(args(list).unwrap(), &mut Vec::new());
        run(&list).unwrap();
        assert_eq!(&std::fs::read(&to).unwrap()[4..8], b"ftyp");
        assert!(run(&list).unwrap_err().0.contains("--overwrite"));
        run(&[&list[..], &["--overwrite"]].concat()).unwrap();
    }

    #[test]
    fn exports_and_checks_a_file() {
        let dir = TempDir::new();
        let file = dir.join("a.vouydesign");
        std::fs::write(&file, file::encode(&sample()).unwrap()).unwrap();
        let run = |list: &[&str]| {
            let mut out = Vec::new();
            execute(args(list).unwrap(), &mut out).map(|code| (code, String::from_utf8(out).unwrap()))
        };
        let (file, to) = (file.to_str().unwrap(), dir.join("a.png"));
        let to = to.to_str().unwrap();
        assert!(run(&["check", file]).unwrap().1.contains("Pages: 1, layers: 3"));
        assert_eq!(run(&["export", file, "--to", to, "--scale", "2"]).unwrap().0, 0);
        let png = image::open(to).unwrap();
        assert_eq!((png.width(), png.height()), (600, 400));
        assert!(run(&["export", file, "--to", to]).unwrap_err().to_string().contains("--overwrite"));
        run(&["export", file, "--to", to, "--overwrite", "--layer", "Rectangle", "--page", "Page 1"]).unwrap();
        assert!(image::open(to).unwrap().width() < 40);
        assert!(run(&["export", file, "--to", to, "--overwrite", "--layer", "nope"]).is_err());
        assert!(run(&["export", file, "--to", "a.gif"]).is_err());
        assert!(run(&["check", to]).is_err());
        assert!(run(&["--help"]).unwrap().1.contains("Usage"));
    }

    #[test]
    fn web_pages_are_converted() {
        let dir = TempDir::new();
        let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
        let (page, out) = (path("a.html"), path("b.vouydesign"));
        std::fs::write(&page, "<p>Hello</p><script></script>").unwrap();
        let mut said = Vec::new();
        execute(args(&["convert", &page, &out]).unwrap(), &mut said).unwrap();
        assert!(String::from_utf8(said).unwrap().contains("1 script was not run"));
        let made = file::load(out.as_ref()).unwrap().doc;
        assert!(made.name == "b" && made.nodes.values().any(|n| n.name == "Hello"));
    }

    #[test]
    fn figma_files_are_converted_checked_and_exported() {
        use vds_fig::{container::Compression, testkit};
        let dir = TempDir::new();
        let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
        let (fig, out, json, back) = (path("Board.fig"), path("Mine.vouydesign"), path("a.json"), path("back.vouydesign"));
        let bytes = testkit::sample_fig(Compression::Zstd, true);
        std::fs::write(&fig, &bytes).unwrap();
        let run = |list: &[&str]| {
            let mut out = Vec::new();
            execute(args(list).unwrap(), &mut out).map(|_| String::from_utf8(out).unwrap())
        };
        assert!(run(&["convert", &fig, &out]).unwrap().contains("1 FigJam item became a plain layer."));
        let made = file::load(out.as_ref()).unwrap().doc;
        assert_eq!(made.name, "Mine");
        assert!(run(&["convert", &fig, &out]).unwrap_err().0.contains("--overwrite"));
        run(&["convert", &fig, &out, "--overwrite"]).unwrap();
        assert!(run(&["check", &fig]).unwrap().contains("fine"));
        run(&["export", &fig, "--to", &path("a.png")]).unwrap();
        assert!(image::open(dir.join("a.png")).unwrap().width() > 0);
        assert_eq!(std::fs::read(&fig).unwrap(), bytes, "the source is only read");

        // There and back through JSON.
        std::fs::write(&out, file::encode(&sample()).unwrap()).unwrap();
        run(&["convert", &out, &json]).unwrap();
        run(&["convert", &json, &back]).unwrap();
        let names = |doc: &Document| on_page(doc, doc.pages[0]).iter().map(|id| doc.get(*id).unwrap().name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&file::load(back.as_ref()).unwrap().doc), names(&sample()));
        assert!(run(&["convert", &out, &path("b.fig")]).is_err());
        assert!(run(&["convert", &fig, &path("b.json")]).is_err());
    }

    #[test]
    fn a_folder_is_imported() {
        let dir = TempDir::new();
        let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
        let run = |list: &[&str]| {
            let mut out = Vec::new();
            execute(args(list).unwrap(), &mut out).map(|_| String::from_utf8(out).unwrap()).map_err(|e| e.0)
        };
        assert!(run(&["import", &path("."), &path("out")]).unwrap_err().contains("no .fig or .svg files"));
        std::fs::write(path("a.fig"), vds_fig::testkit::sample_fig(vds_fig::container::Compression::Deflate, true)).unwrap();
        assert!(run(&["import", &path("."), &path("a.fig")]).unwrap_err().contains("is not a folder"));
        assert!(run(&["import", &path("."), &path("out")]).unwrap().contains("Converted: 1 file."));
        assert!(run(&["check", &path("out/a.vouydesign")]).unwrap().contains("fine"));
        std::fs::write(path("b.fig"), "nonsense").unwrap();
        let error = run(&["import", &path("."), &path("out")]).unwrap_err();
        assert!(error.contains("Skipped, because the design exists: 1 file. Not converted: 1 file."), "{error}");
    }
}
