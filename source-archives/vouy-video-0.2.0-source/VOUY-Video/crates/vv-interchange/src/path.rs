//! File URLs and paths as other editors write them.

use std::path::Path;
use vv_core::MediaKind;

fn unescape(t: &str) -> String {
    let b = t.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| t.into())
}

fn drive(p: &str) -> bool {
    let b = p.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b.get(2), None | Some(b'/' | b'\\'))
}

pub fn is_absolute(p: &str) -> bool {
    p.starts_with(['/', '\\']) || drive(p)
}

/// A path on another machine. Touching it could contact that machine, so it is never probed.
fn is_remote(p: &str) -> bool {
    p.starts_with("\\\\") || p.starts_with("//") || p.contains("://")
}

/// Turns `file://localhost/C%3a/My%20Clip.mov`, `file:///a.mov`, `C:\a.mov` or a plain path into a path.
pub fn from_url(text: &str) -> String {
    let t = text.trim();
    if t.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) {
        let rest = &t[5..];
        let Some(rest) = rest.strip_prefix("//") else { return unescape(rest) };
        if rest.starts_with('/') || drive(&unescape(rest)) {
            let p = unescape(rest);
            return match p.strip_prefix('/') {
                Some(d) if drive(d) => d.into(),
                _ => p,
            };
        }
        let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let p = unescape(path);
        return match host.to_ascii_lowercase().as_str() {
            "localhost" | "127.0.0.1" | "." => match p.strip_prefix('/') {
                Some(d) if drive(d) => d.into(),
                // Some programs write two slashes here. On Windows they may mean a server.
                Some(d) if d.starts_with('/') && !cfg!(windows) => d.into(),
                _ => p,
            },
            // Some tools forget the third slash, so this may also be a relative path.
            _ if path.is_empty() => unescape(host),
            _ => format!("//{host}{p}"),
        };
    }
    if t.contains("://") {
        return t.into();
    }
    // A plain path may hold a real % sign, so only decode what clearly was a URL.
    let hex = |s: Option<&str>| s.is_some_and(|s| s.bytes().all(|b| b.is_ascii_hexdigit()));
    let looks_encoded = t.is_ascii() && t.contains('%') && t.match_indices('%').all(|(i, _)| hex(t.get(i + 1..i + 3)));
    if looks_encoded && !Path::new(t).exists() { unescape(t) } else { t.into() }
}

/// RFC 2396 lets more signs stand as they are, but coded they mean the same, and some programs stumble over them.
fn encode(p: &str, out: &mut String) {
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b'@' | b':' => out.push(b as char),
            b => out.push_str(&format!("%{b:02X}")),
        }
    }
}

/// `prefix` is `file://` or `file://localhost`. Relative paths stay relative.
pub fn to_url(path: &str, prefix: &str) -> String {
    if path.contains("://") {
        return path.into();
    }
    let p = if drive(path) || path.starts_with("\\\\") { path.replace('\\', "/") } else { path.into() };
    let mut s = String::new();
    if let Some(host) = p.strip_prefix("//") {
        s.push_str("file://");
        encode(host, &mut s);
        return s;
    }
    if is_absolute(&p) {
        s.push_str(prefix);
        if !p.starts_with('/') {
            s.push('/');
        }
    }
    encode(&p, &mut s);
    s
}

pub fn file_name(p: &str) -> &str {
    p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(p)
}

pub fn stem(p: &str) -> &str {
    let n = file_name(p);
    n.rfind('.').filter(|i| *i > 0).map_or(n, |i| &n[..i])
}

pub fn extension(p: &str) -> String {
    let n = file_name(p);
    n.rfind('.').filter(|i| *i > 0).map_or(String::new(), |i| n[i + 1..].to_ascii_lowercase())
}

pub fn kind(p: &str) -> Option<MediaKind> {
    Some(match extension(p).as_str() {
        "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "webp" | "psd" | "exr" | "dpx" | "tga" | "heic" | "heif" | "avif" | "svg" | "cr2" | "dng" => {
            MediaKind::Image
        }
        "wav" | "mp3" | "aac" | "m4a" | "aif" | "aiff" | "flac" | "ogg" | "opus" | "wma" | "caf" | "ac3" | "eac3" | "bwf" => MediaKind::Audio,
        "mov" | "mp4" | "m4v" | "mkv" | "webm" | "avi" | "mxf" | "mpg" | "mpeg" | "ts" | "mts" | "m2ts" | "wmv" | "flv" | "3gp" | "ogv" | "gif" | "r3d"
        | "braw" => MediaKind::Video,
        _ => return None,
    })
}

/// What was found for a path written in a timeline.
pub struct Found {
    pub path: String,
    /// Set when the file was found somewhere other than where the timeline says.
    pub moved: bool,
}

/// Looks for a file: where it says, next to the timeline, or by name in the same folder.
pub fn resolve(written: &str, base: &Path) -> Found {
    let keep = |path: String| Found { path, moved: false };
    if written.is_empty() || is_remote(written) {
        return keep(written.into());
    }
    let clean = |p: std::path::PathBuf| {
        let mut out = std::path::PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir if matches!(out.components().next_back(), Some(std::path::Component::Normal(_))) => {
                    out.pop();
                }
                c => out.push(c),
            }
        }
        out.display().to_string()
    };
    let relative = !is_absolute(written);
    if !relative && Path::new(written).exists() {
        return keep(written.into());
    }
    let has_base = base.is_absolute() || !base.as_os_str().is_empty();
    if relative && has_base {
        let full = base.join(written.replace('\\', "/"));
        if full.exists() {
            return keep(clean(full));
        }
    }
    let name = file_name(written);
    if has_base && !name.is_empty() && name != ".." {
        for p in [base.join(name), base.join("media").join(name), base.join("Media").join(name)] {
            if p.is_file() {
                return Found { path: clean(p), moved: true };
            }
        }
    }
    // Offline. A relative path is made absolute so that it still points at the same place later.
    if relative && base.is_absolute() && written.contains(['/', '\\', '.']) { keep(clean(base.join(written.replace('\\', "/")))) } else { keep(written.into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_urls_from_every_editor() {
        for (url, path) in [
            ("file:///Volumes/Media/My%20Clip.mov", "/Volumes/Media/My Clip.mov"),
            ("file://localhost/Volumes/A%26B/%E6%BC%A2.mov", "/Volumes/A&B/漢.mov"),
            ("file://localhost/D%3a/media/a.mov", "D:/media/a.mov"),
            ("file:///C:/media/a.mov", "C:/media/a.mov"),
            ("file://server/share/a.mov", "//server/share/a.mov"),
            ("file:/tmp/a.mov", "/tmp/a.mov"),
            #[cfg(not(windows))]
            ("file://localhost//Volumes/A/a.mov", "/Volumes/A/a.mov"),
            ("FILE:///tmp/a.mov", "/tmp/a.mov"),
            ("/tmp/100% real.mov", "/tmp/100% real.mov"),
            ("C:\\media\\a.mov", "C:\\media\\a.mov"),
            ("media/a%20b.mov", "media/a b.mov"),
            ("https://example.com/a%20b.mov", "https://example.com/a%20b.mov"),
            ("file:///bad%zz%f", "/bad%zz%f"),
        ] {
            assert_eq!(from_url(url), path, "{url}");
        }
    }

    #[test]
    fn urls_round_trip() {
        for p in ["/a/b c/é&#?%20 %.mov", "/a/!$&'()*+,;=@.mov", "D:/x y/z.mov", "//nas/share/clip 1.mov", "/tmp/漢字/🎬.mp4", "media/a b.mov", "média/é.mov"] {
            for prefix in ["file://", "file://localhost"] {
                let u = to_url(p, prefix);
                assert!(u.is_ascii() && !u.contains([' ', '!', '$', '&', '\'', '(', ')', '*', '+', ',', ';', '=']), "{u}");
                assert_eq!(from_url(&u), p, "{u}");
            }
        }
        assert_eq!(to_url("C:\\a b\\c.mov", "file://"), "file:///C:/a%20b/c.mov");
    }

    #[test]
    fn finds_files_near_the_timeline() {
        let dir = std::env::temp_dir().join(format!("vv-interchange-path-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("media")).unwrap();
        std::fs::write(dir.join("media/a.mov"), b"x").unwrap();
        std::fs::write(dir.join("b.mov"), b"x").unwrap();
        let at = |n: &str| dir.join(n).display().to_string();
        let r = resolve("./media/a.mov", &dir);
        assert_eq!((r.path, r.moved), (at("media/a.mov"), false));
        let r = resolve("/gone/away/b.mov", &dir);
        assert_eq!((r.path, r.moved), (at("b.mov"), true));
        let r = resolve("Z:\\cards\\a.mov", &dir);
        assert_eq!((r.path, r.moved), (at("media/a.mov"), true));
        let r = resolve("/gone/c.mov", &dir);
        assert_eq!((r.path.as_str(), r.moved), ("/gone/c.mov", false));
        assert_eq!(resolve("sub/c.mov", &dir).path, at("sub/c.mov"));
        assert_eq!(resolve("//nas/share/b.mov", &dir).path, "//nas/share/b.mov");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
