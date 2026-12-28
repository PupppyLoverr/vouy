//! How times, lengths and shapes are written.

/// "2 hours ago", for a time in seconds since 1970.
pub fn ago(then: u64, now: u64) -> String {
    let s = now.saturating_sub(then);
    let say = |n: u64, unit: &str| if n == 1 { format!("1 {unit} ago") } else { format!("{n} {unit}s ago") };
    match s {
        0..60 => "Just now".into(),
        60..3600 => say(s / 60, "minute"),
        3600..86_400 => say(s / 3600, "hour"),
        86_400..172_800 => "Yesterday".into(),
        172_800..2_592_000 => say(s / 86_400, "day"),
        2_592_000..31_536_000 => say(s / 2_592_000, "month"),
        _ => say(s / 31_536_000, "year"),
    }
}

/// The whole seconds of a length, as a timecode shows them: what is left over is cut off, not rounded up.
fn whole(seconds: f64) -> u64 {
    // A length that was worked out from frames may lie a hair under its second.
    (seconds.max(0.) + 1e-4) as u64
}

/// "0:07", "12:30" or "1:02:03" for a length in seconds.
pub fn length_name(seconds: f64) -> String {
    let s = whole(seconds);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// "8 s", "1 min 20 s" or "2 h 5 min".
pub fn time_name(seconds: f64) -> String {
    let s = whole(seconds);
    match s {
        0..60 => format!("{s} s"),
        60..600 if s % 60 > 0 => format!("{} min {} s", s / 60, s % 60),
        60..3600 => format!("{} min", s / 60),
        _ => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

/// What a file is, in one line: its name on the disk and the one number that matters ("osprey-0412.mov, 24 fps").
pub fn file_line(m: &vv_core::model::MediaItem) -> String {
    let file = m.path.rsplit(['/', '\\']).next().unwrap_or_default();
    let fact = match m.kind {
        vv_core::model::MediaKind::Audio if m.info.sample_rate > 0 => format!("{} kHz", (m.info.sample_rate as f64 / 100.).round() / 10.),
        vv_core::model::MediaKind::Image if m.info.width > 0 => format!("{} \u{d7} {}", m.info.width, m.info.height),
        vv_core::model::MediaKind::Video if m.info.has_video => fps_name(m.info.rate),
        _ => String::new(),
    };
    [file, fact.as_str()].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The name of a file without its ending.
fn stem(name: &str) -> &str {
    name.rsplit_once('.').filter(|(stem, end)| !stem.is_empty() && end.len() <= 4).map_or(name, |n| n.0)
}

/// The text of a caption or a title whose own name is only the start of it. Where there is no room for all of it, it is
/// then cut with a sign of more, and not in the middle of a word.
fn of_text(c: &vv_core::model::Clip) -> Option<String> {
    // Names that were cut end with a sign of more. Earlier versions cut them after 40 letters.
    let start = match c.name.strip_suffix('…') {
        Some(s) => s,
        None if c.name.chars().count() >= 40 => &c.name,
        None => return None,
    };
    let all = c.params.get("text")?.value.text();
    let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = if matches!(c.content, vv_core::model::Content::Caption { .. }) { flat(&all) } else { flat(all.lines().find(|l| !l.trim().is_empty())?) };
    line.starts_with(&flat(start)).then_some(line)
}

/// The name of a clip. A part of a camera clip has the name of the camera that is seen in it, until a person gives it
/// one of its own.
pub fn clip_name(p: &vv_core::model::Project, c: &vv_core::model::Clip) -> String {
    let vv_core::model::Content::Multicam { multicam, angle } = c.content else { return of_text(c).unwrap_or_else(|| c.name.clone()) };
    let Some((m, seen)) = p.multicam(multicam).and_then(|m| Some((m, m.angles.get(angle)?))) else { return c.name.clone() };
    let file = |a: &vv_core::model::Angle| p.media(a.media).is_some_and(|f| stem(&f.name) == stem(&c.name));
    let given = !c.name.is_empty() && c.name != m.name && !m.angles.iter().any(|a| a.name == c.name || file(a));
    if given || seen.name.is_empty() { c.name.clone() } else { seen.name.clone() }
}

/// "24 fps", "23.976 fps".
pub fn fps_name(rate: vv_core::Rate) -> String {
    let f = (rate.fps() * 1000.).round() / 1000.;
    format!("{f} fps")
}

/// The widest whole-number form of a shape, such as "16:9".
pub fn ratio_name(w: u32, h: u32) -> String {
    let (mut a, mut b) = (w.max(1), h.max(1));
    while b > 0 {
        (a, b) = (b, a % b);
    }
    let (x, y) = (w / a.max(1), h / a.max(1));
    if x <= 32 && y <= 32 { format!("{x}:{y}") } else { format!("{:.2}:1", w as f64 / h.max(1) as f64) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caption_is_not_named_with_half_a_word() {
        use vv_core::model::{Clip, Content};
        let text = "It left the surface of a star, and\ncrossed a hundred and fifty million kilometres.";
        let mut c = Clip::new(1, text.chars().take(40).collect::<String>(), Content::Caption { words: vec![] }, 0, 10);
        c.params.insert("text".into(), text.into());
        let p = vv_core::Project::new("Film");
        assert_eq!(clip_name(&p, &c), text.replace('\n', " "));
        c.name = vv_core::model::short_name(text);
        assert_eq!(c.name, "It left the surface of a star, and…");
        assert_eq!(clip_name(&p, &c), text.replace('\n', " "));
        c.name = "The crossing".into();
        assert_eq!(clip_name(&p, &c), "The crossing");
    }

    #[test]
    fn a_part_of_a_camera_clip_has_the_name_of_the_camera_that_is_seen() {
        use vv_core::model::{Angle, Clip, Content, Multicam, Project};
        let mut p = Project::new("Film");
        let angles = ["Wide", "Ridge"].map(|n| Angle { name: n.into(), media: 0, offset: 0., sure: None }).to_vec();
        p.multicams.push(std::sync::Arc::new(Multicam { id: 9, name: "The dune".into(), angles, audio_angle: None }));
        let name = |clip: &str, angle| clip_name(&p, &Clip::new(1, clip, Content::Multicam { multicam: 9, angle }, 0, 10));
        assert_eq!((name("The dune", 0), name("The dune", 1), name("Wide", 1), name("", 1)), ("Wide".into(), "Ridge".into(), "Ridge".into(), "Ridge".into()));
        assert_eq!(name("First steps", 1), "First steps", "a name a person gave stays");
        assert_eq!(clip_name(&p, &Clip::new(1, "The dune", Content::Null, 0, 10)), "The dune");
    }

    #[test]
    fn a_length_is_cut_to_whole_seconds_as_the_timecode_shows_it() {
        let rate = vv_core::Rate::new(24, 1);
        let film = rate.parse_timecode("00:05:02:14").unwrap();
        assert_eq!(length_name(rate.seconds(film)), "5:02");
        assert_eq!(length_name(3599.99), "59:59");
        assert_eq!(length_name(7.0 - 1e-9), "0:07", "seven seconds that were worked out from frames");
        assert_eq!([time_name(59.9), time_name(119.6), time_name(719.), time_name(7260.)], ["59 s", "1 min 59 s", "11 min", "2 h 1 min"]);
    }
}
