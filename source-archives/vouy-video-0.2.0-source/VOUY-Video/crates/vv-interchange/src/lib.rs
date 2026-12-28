//! Reads and writes timelines and captions of other tools.

mod builder;
mod captions;
mod curve;
mod edl;
mod fcpxml;
mod look;
mod notes;
mod otio;
mod path;
mod rat;
mod xmeml;
mod xml;

pub use captions::{read_caption_style, write_captions_with};
pub use edl::{export_edl, import_edl};

use serde::{Deserialize, Serialize};
use std::path::Path;
use vv_core::edit::CaptionLine;
use vv_core::{Id, Project, Rate};

#[derive(Debug, Clone, thiserror::Error)]
pub enum InterchangeError {
    #[error("This is not a valid {format} file: {reason}")]
    Parse { format: &'static str, reason: String },
    #[error("{0}")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, InterchangeError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// Final Cut Pro and DaVinci Resolve.
    Fcpxml,
    /// Premiere Pro and older Final Cut.
    Fcp7Xml,
    Otio,
    Edl,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Fcpxml, Format::Fcp7Xml, Format::Otio, Format::Edl];

    pub fn name(self) -> &'static str {
        match self {
            Format::Fcpxml => "FCPXML",
            Format::Fcp7Xml => "Final Cut Pro 7 XML",
            Format::Otio => "OpenTimelineIO",
            Format::Edl => "EDL",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Fcpxml => "fcpxml",
            Format::Fcp7Xml => "xml",
            Format::Otio => "otio",
            Format::Edl => "edl",
        }
    }
}

/// The program a timeline file is written for. They read the same format in different ways.
/// What differs for Resolve is what its users report. Nobody has checked it in the program itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    /// By the text of the format, for any program.
    #[default]
    Any,
    Resolve,
    FinalCut,
    Premiere,
}

impl Target {
    pub const ALL: [Target; 4] = [Target::Any, Target::Resolve, Target::FinalCut, Target::Premiere];

    pub fn label(self) -> &'static str {
        match self {
            Target::Any => "Any program",
            Target::Resolve => "DaVinci Resolve",
            Target::FinalCut => "Final Cut Pro",
            Target::Premiere => "Premiere Pro",
        }
    }

    /// The formats to offer for a program, the best one first.
    pub fn formats(self) -> &'static [Format] {
        match self {
            Target::Any => &Format::ALL,
            Target::Resolve => &[Format::Fcpxml, Format::Fcp7Xml, Format::Otio, Format::Edl],
            Target::FinalCut => &[Format::Fcpxml],
            Target::Premiere => &[Format::Fcp7Xml, Format::Edl],
        }
    }
}

/// What will not survive an export or was skipped by an import.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub kept: Vec<String>,
    pub changed: Vec<String>,
    pub lost: Vec<String>,
}

pub fn export(format: Format, project: &Project, sequence: Id) -> Result<(String, Report)> {
    export_for(format, Target::Any, project, sequence)
}

/// Writes a timeline the way one program reads it.
pub fn export_for(format: Format, target: Target, project: &Project, sequence: Id) -> Result<(String, Report)> {
    let s = project.sequence(sequence).ok_or_else(|| InterchangeError::Unsupported("That sequence is not in this project.".into()))?;
    if s.duration() == 0 {
        return Err(InterchangeError::Unsupported(format!("'{}' is empty. Add a clip before you export it.", s.name)));
    }
    let (text, mut report) = match format {
        Format::Fcpxml => fcpxml::write(project, s, target),
        Format::Fcp7Xml => xmeml::write(project, s, target),
        Format::Otio => otio::write(project, s),
        Format::Edl => edl::export_edl(project, sequence, None),
    }?;
    if !target.formats().contains(&format) {
        report.changed.push(format!("{} may not read this kind of file. {} suits it better", target.label(), target.formats()[0].name()));
    } else if target == Target::Resolve && matches!(format, Format::Fcpxml | Format::Fcp7Xml) {
        report.changed.push("Written the way DaVinci Resolve is said to read it. Look at sizes, crops and speeds after you open it".into());
    }
    Ok((text, report))
}

/// Reads a timeline into a new project. Media that cannot be found stays offline and keeps its path.
/// The format is found from the content, so the file name does not have to match it.
pub fn import(text: &str, path: &Path) -> Result<(Project, Report)> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.is_empty() {
        return Err(InterchangeError::Unsupported("This file is empty.".into()));
    }
    if t.starts_with('{') {
        return otio::read(t, path);
    }
    if t.starts_with('<') {
        let format = if t.contains("<fcpxml") { "FCPXML" } else { "Final Cut Pro XML" };
        let root = xml::parse(t).map_err(|reason| InterchangeError::Parse { format, reason })?;
        return match root.name.as_str() {
            // The words above the first element say when we wrote the file for Resolve.
            "fcpxml" => fcpxml::read(&root, path, t.split("<fcpxml").next().is_some_and(|head| head.contains(fcpxml::FOR_RESOLVE))),
            "xmeml" => xmeml::read(&root, path),
            other => Err(InterchangeError::Unsupported(format!(
                "This XML file is not a timeline. It starts with <{}>, and VOUY reads <fcpxml> and <xmeml>.",
                other.chars().take(40).collect::<String>()
            ))),
        };
    }
    if edl::looks_like(t) {
        return edl::import_edl(t, path, None);
    }
    Err(InterchangeError::Unsupported("VOUY does not know this file. It reads FCPXML, Final Cut Pro XML, OpenTimelineIO and CMX3600 EDL.".into()))
}

/// The text of a file. UTF-16 is told by its mark. What is not UTF-8 either is read as Windows-1252, as old subtitle files are.
pub fn decode(bytes: &[u8]) -> String {
    let wide = |b: &[u8], unit: fn([u8; 2]) -> u16| {
        String::from_utf16_lossy(&b.chunks_exact(2).map(|c| unit([c[0], c[1]])).collect::<Vec<_>>())
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    // The places of Windows-1252 that differ from Latin-1.
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    std::str::from_utf8(bytes).map(str::to_string).unwrap_or_else(|_| {
        bytes.iter().map(|&b| if (0x80..0xa0).contains(&b) { HIGH.chars().nth(b as usize - 0x80).unwrap_or(' ') } else { b as char }).collect()
    })
}

/// SRT, WebVTT, ASS or plain text by extension.
pub fn read_captions(text: &str, extension: &str, rate: Rate) -> Result<Vec<CaptionLine>> {
    captions::read(text, extension, rate)
}

pub fn write_captions(project: &Project, sequence: Id, track: Id, extension: &str) -> Result<String> {
    captions::write_captions_with(project, sequence, track, extension).map(|(text, _)| text)
}

#[cfg(test)]
mod decoding {
    #[test]
    fn old_and_wide_files_are_read() {
        let line = "Grün – “ja”";
        let le: Vec<u8> = [0xff, 0xfe].into_iter().chain(line.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let be: Vec<u8> = [0xfe, 0xff].into_iter().chain(line.encode_utf16().flat_map(u16::to_be_bytes)).collect();
        assert_eq!(super::decode(&le), line);
        assert_eq!(super::decode(&be), line);
        assert_eq!(super::decode(&[&[0xef, 0xbb, 0xbf], line.as_bytes()].concat()), line);
        assert_eq!(super::decode(b"Gr\xfcn \x96 \x93ja\x94"), line);
    }
}
