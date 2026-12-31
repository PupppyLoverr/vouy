//! Design clone blueprint extraction, token scaffolding, and compact formatting.
//!
//! Turns live DOM + computed style snapshots from `preview_audit.js` (and
//! `apple/preview.swift`) into starter `tokens.css` + `blueprint.json` files
//! and a low-token Markdown summary alongside desktop and mobile screenshots.

use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

/// Removes the heavy `design` blueprint object from a viewport audit report so
/// regular `preview_audit` replies remain compact.
pub fn strip_blueprint(report: &mut Value) {
    if let Some(obj) = report.as_object_mut() {
        obj.remove("design");
    }
}

fn design_root(report: &Value) -> &Value {
    if report["design"].is_object() {
        &report["design"]
    } else {
        report
    }
}

fn non_empty<'a>(v: &'a Value) -> Option<&'a str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn string_list(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| non_empty(item).map(str::to_string))
        .collect()
}

/// Validates a live site URL for `design_clone` using shared SSRF / scheme / CRLF guards.
pub fn validate_url(url: &str) -> Result<&str, String> {
    crate::toolkit::validate_web_url(url)
}

/// Resolves `out` inside `cwd`, rejecting empty paths, NUL/control characters,
/// `..` traversal, or any absolute / symlink path that escapes `cwd`.
fn resolve_safe_out(cwd: &str, out: &str) -> Result<PathBuf, String> {
    if cwd.contains('\0') || out.contains('\0') || out.chars().any(char::is_control) {
        return Err("`out` contains invalid control characters.".into());
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        return Err("`out` must be a non-empty folder path inside the project.".into());
    }
    let out_path = Path::new(trimmed);
    if out_path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(format!("Refusing to write outside the project: `{trimmed}` contains `..`."));
    }

    let cwd_path = Path::new(cwd);
    let cwd_canon = std::fs::canonicalize(cwd_path).unwrap_or_else(|_| cwd_path.to_path_buf());
    let target = if out_path.is_absolute() {
        out_path.to_path_buf()
    } else {
        cwd_canon.join(out_path)
    };

    // Walk up until we find an existing ancestor and verify it stays inside `cwd_canon`.
    let mut probe = target.as_path();
    let mut tail = Vec::new();
    while !probe.exists() {
        if let Some(name) = probe.file_name() {
            tail.push(name.to_os_string());
        }
        match probe.parent() {
            Some(parent) if parent != probe => probe = parent,
            _ => break,
        }
    }
    let existing_canon = std::fs::canonicalize(probe).unwrap_or_else(|_| probe.to_path_buf());
    let mut resolved = existing_canon;
    for part in tail.into_iter().rev() {
        resolved.push(part);
    }

    if !resolved.starts_with(&cwd_canon) {
        return Err(format!("Refusing to write outside the project directory: `{trimmed}`."));
    }
    Ok(resolved)
}

const SMOOTH_EASE: &str = "cubic-bezier(0.22, 1, 0.36, 1)";

/// Sanitizes an extracted CSS easing string so bouncy/overshoot curves
/// (`y1 > 1.0`, `y2 > 1.0`, or negative anticipation dips) and raw
/// `linear`/`ease`/`ease-in` keywords are replaced with a smooth settling curve.
pub fn sanitize_easing(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SMOOTH_EASE.to_string();
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "linear" | "ease" | "ease-in") {
        return SMOOTH_EASE.to_string();
    }
    if let Some(inner) = lower
        .strip_prefix("cubic-bezier(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let nums: Vec<f64> = inner
            .split(',')
            .filter_map(|p| p.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .collect();
        if nums.len() != 4 {
            return SMOOTH_EASE.to_string();
        }
        let (_x1, y1, _x2, y2) = (nums[0], nums[1], nums[2], nums[3]);
        if y1 > 1.0 || y2 > 1.0 || y1 < 0.0 || y2 < 0.0 {
            return SMOOTH_EASE.to_string();
        }
        return trimmed.to_string();
    }
    trimmed.to_string()
}

fn css_quote_url(url: &str) -> String {
    url.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\\' | '"' | '\'' | '(' | ')' | '<' | '>'))
        .collect::<String>()
        .replace("*/", "")
        .replace("/*", "")
}

fn css_comment_safe(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .replace("*/", "")
        .replace("/*", "")
}

fn css_value_safe(val: &str, fallback: &str) -> String {
    let clean: String = val
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, ';' | '{' | '}'))
        .collect::<String>()
        .replace("*/", "")
        .replace("/*", "");
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Writes starter `tokens.css` and `blueprint.json` into `out` (strictly inside `cwd`).
/// Returns the paths of the written files.
pub fn write_scaffold(cwd: &str, out: &str, report: &Value) -> Result<Vec<String>, String> {
    let dir = resolve_safe_out(cwd, out)?;
    // A project's own token file is never written over. One made here before may be.
    let taken = |name: &str, ours: &str| std::fs::read_to_string(dir.join(name)).is_ok_and(|t| !t.contains(ours));
    if taken("tokens.css", "Extracted by Vouy design_clone") || taken("blueprint.json", "\"scrollHeight\"") {
        return Err(format!("`{}` already has its own tokens.css or blueprint.json, so nothing was written. Use another folder.", out.trim()));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create `{}`: {e}", dir.display()))?;

    let design = design_root(report);
    let palette = &design["palette"];
    let ty = &design["type"];
    let nav = &design["nav"];
    let motion = &design["motion"];

    let url = non_empty(&report["url"]).unwrap_or("");
    let paper = non_empty(&palette["bg"]).unwrap_or("#ffffff");
    let ink = non_empty(&palette["text"]).unwrap_or("#111111");
    let surfaces = string_list(&palette["surfaces"]);
    let accent = non_empty(&palette["accent"])
        .or_else(|| {
            surfaces
                .iter()
                .map(String::as_str)
                .find(|c| *c != paper && *c != ink)
        })
        .unwrap_or("#2563eb");

    // Pick up to 4 fill shades (--f1..--f4), prioritizing distinct surfaces other than --paper.
    let mut fills: Vec<&str> = surfaces
        .iter()
        .map(String::as_str)
        .filter(|c| *c != paper)
        .take(4)
        .collect();
    while fills.len() < 4 {
        fills.push(fills.last().copied().unwrap_or(paper));
    }

    let body_font = non_empty(&ty["body"]["family"]).unwrap_or("system-ui, sans-serif");
    let display_font = non_empty(&ty["h1"]["family"]).unwrap_or(body_font);
    let h1_size = non_empty(&ty["h1"]["size"]).unwrap_or("3rem");
    let h2_size = non_empty(&ty["h2"]["size"]).unwrap_or("2rem");
    let body_size = non_empty(&ty["body"]["size"]).unwrap_or("16px");
    let h1_lh = non_empty(&ty["h1"]["lineHeight"]).unwrap_or("1.05");
    let h1_track = non_empty(&ty["h1"]["tracking"]).unwrap_or("-0.03em");

    let radius = non_empty(&ty["button"]["radius"])
        .filter(|r| *r != "0px")
        .or_else(|| {
            design["sections"]
                .as_array()
                .into_iter()
                .flatten()
                .find_map(|s| non_empty(&s["radius"]).filter(|r| *r != "0px"))
        })
        .or_else(|| non_empty(&ty["button"]["radius"]))
        .unwrap_or("8px");

    let nav_h = nav["height"]
        .as_i64()
        .or_else(|| nav["height"].as_f64().map(|f| f.round() as i64))
        .filter(|h| *h > 0)
        .map(|h| format!("{h}px"))
        .unwrap_or_else(|| "64px".into());

    let easings = string_list(&motion["easings"]);
    let ease = easings
        .first()
        .map(|e| sanitize_easing(e))
        .unwrap_or_else(|| SMOOTH_EASE.to_string());

    let font_links: Vec<String> = string_list(&design["fontLinks"])
        .into_iter()
        .filter(|link| validate_url(link).is_ok())
        .collect();

    let mut css = String::new();
    if url.is_empty() || validate_url(url).is_err() {
        css.push_str("/* Extracted by Vouy design_clone */\n");
    } else {
        css.push_str(&format!("/* Extracted by Vouy design_clone from {} */\n", css_comment_safe(url)));
    }
    if !font_links.is_empty() {
        css.push_str("/* HTML <link> tags:\n");
        for link in &font_links {
            css.push_str(&format!("  <link rel=\"stylesheet\" href=\"{}\">\n", css_quote_url(link)));
        }
        css.push_str("*/\n");
        for link in &font_links {
            css.push_str(&format!("@import url(\"{}\");\n", css_quote_url(link)));
        }
        css.push('\n');
    }

    css.push_str(":root {\n");
    css.push_str(&format!("  --paper: {};\n", css_value_safe(paper, "#ffffff")));
    css.push_str(&format!("  --ink: {};\n", css_value_safe(ink, "#111111")));
    css.push_str(&format!("  --accent: {};\n", css_value_safe(accent, "#2563eb")));
    css.push_str(&format!("  --f1: {};\n", css_value_safe(fills[0], "#ffffff")));
    css.push_str(&format!("  --f2: {};\n", css_value_safe(fills[1], "#ffffff")));
    css.push_str(&format!("  --f3: {};\n", css_value_safe(fills[2], "#ffffff")));
    css.push_str(&format!("  --f4: {};\n", css_value_safe(fills[3], "#ffffff")));
    css.push_str(&format!("  --display: {};\n", css_value_safe(display_font, "system-ui, sans-serif")));
    css.push_str(&format!("  --body: {};\n", css_value_safe(body_font, "system-ui, sans-serif")));
    css.push_str(&format!("  --h1: {};\n", css_value_safe(h1_size, "3rem")));
    css.push_str(&format!("  --h2: {};\n", css_value_safe(h2_size, "2rem")));
    css.push_str(&format!("  --body-size: {};\n", css_value_safe(body_size, "16px")));
    css.push_str(&format!("  --h1-lh: {};\n", css_value_safe(h1_lh, "1.05")));
    css.push_str(&format!("  --h1-track: {};\n", css_value_safe(h1_track, "-0.03em")));
    css.push_str(&format!("  --r: {};\n", css_value_safe(radius, "8px")));
    css.push_str(&format!("  --nav-h: {};\n", css_value_safe(&nav_h, "64px")));
    css.push_str(&format!("  --ease: {};\n", css_value_safe(&ease, SMOOTH_EASE)));
    css.push_str("}\n");

    let tokens_path = dir.join("tokens.css");
    std::fs::write(&tokens_path, css)
        .map_err(|e| format!("Could not write `{}`: {e}", tokens_path.display()))?;

    let blueprint_payload = if report["design"].is_object() {
        json!({
            "url": report["url"],
            "title": report["title"],
            "width": report["width"],
            "height": report["height"],
            "scrollHeight": report["scrollHeight"],
            "overflowX": report["overflowX"],
            "loadedFonts": report["loadedFonts"],
            "design": report["design"]
        })
    } else {
        report.clone()
    };
    let blueprint_json = serde_json::to_string_pretty(&blueprint_payload)
        .map_err(|e| format!("Could not serialize blueprint JSON: {e}"))?;
    let blueprint_path = dir.join("blueprint.json");
    std::fs::write(&blueprint_path, blueprint_json)
        .map_err(|e| format!("Could not write `{}`: {e}", blueprint_path.display()))?;

    Ok(vec![
        tokens_path.to_string_lossy().into_owned(),
        blueprint_path.to_string_lossy().into_owned(),
    ])
}

fn fmt_type_row(label: &str, v: &Value) -> Option<String> {
    if !v.is_object() {
        return None;
    }
    let fam = non_empty(&v["family"]).unwrap_or("-");
    let size = non_empty(&v["size"]).unwrap_or("-");
    let weight = non_empty(&v["weight"]).unwrap_or("-");
    let lh = non_empty(&v["lineHeight"]).unwrap_or("-");
    let track = non_empty(&v["tracking"]).unwrap_or("normal");
    let mut line = format!("- **{label}**: `{fam}` | {size}/{lh} | w{weight} | track {track}");
    if let Some(r) = non_empty(&v["radius"]).filter(|r| *r != "0px") {
        line.push_str(&format!(" | r={r}"));
    }
    let bg = non_empty(&v["bg"]);
    let col = non_empty(&v["color"]);
    match (bg, col) {
        (Some(b), Some(c)) => line.push_str(&format!(" | bg `{b}` fg `{c}`")),
        (Some(b), None) => line.push_str(&format!(" | bg `{b}`")),
        (None, Some(c)) => line.push_str(&format!(" | fg `{c}`")),
        (None, None) => {}
    }
    Some(line)
}

/// Formats a crisp, low-token Markdown blueprint summarizing desktop + mobile
/// extractions, palette, typography, nav, sections, motion, scaffold files, and screenshots.
pub fn format_summary(
    url: &str,
    desktop: &Value,
    mobile: &Value,
    written: &[String],
    desktop_path: &Path,
    mobile_path: &Path,
) -> String {
    let design = design_root(desktop);
    let title = non_empty(&desktop["title"]).unwrap_or("Untitled");
    let mut out = Vec::new();
    out.push(format!("# Design Clone: {title}"));
    out.push(format!("URL: {url}"));

    let d_sh = desktop["scrollHeight"].as_i64().unwrap_or(0);
    let d_ox = desktop["overflowX"].as_i64().unwrap_or(0);
    let d_err = desktop["consoleErrorCount"].as_i64().unwrap_or(0);
    let d_broken = desktop["brokenImages"].as_array().map_or(0, Vec::len);
    let m_sh = mobile["scrollHeight"].as_i64().unwrap_or(0);
    let m_ox = mobile["overflowX"].as_i64().unwrap_or(0);
    out.push(format!(
        "Viewports: desktop 1440x900 (h={d_sh}px, overflowX={d_ox}px, consoleErrors={d_err}, brokenImgs={d_broken}) | mobile 390x844 (h={m_sh}px, overflowX={m_ox}px)"
    ));

    if let Some(err) = non_empty(&desktop["error"]) {
        out.push(format!("Desktop error: {err}"));
    }
    if let Some(err) = non_empty(&mobile["error"]) {
        out.push(format!("Mobile error: {err}"));
    }

    // Palette
    let pal = &design["palette"];
    if pal.is_object() {
        let bg = non_empty(&pal["bg"]).unwrap_or("-");
        let text = non_empty(&pal["text"]).unwrap_or("-");
        let accent = non_empty(&pal["accent"]).unwrap_or("-");
        let surfaces = string_list(&pal["surfaces"]);
        let inks = string_list(&pal["inks"]);
        out.push(String::new());
        out.push("## Palette".into());
        out.push(format!("- paper: `{bg}` | ink: `{text}` | accent: `{accent}`"));
        if !surfaces.is_empty() {
            out.push(format!("- surfaces: {}", surfaces.join(", ")));
        }
        if !inks.is_empty() {
            out.push(format!("- inks: {}", inks.join(", ")));
        }
    }

    // Typography & fonts
    let loaded = string_list(&desktop["loadedFonts"]);
    let font_links = string_list(&design["fontLinks"]);
    let ty = &design["type"];
    if !loaded.is_empty() || !font_links.is_empty() || ty.is_object() {
        out.push(String::new());
        out.push("## Typography".into());
        if !loaded.is_empty() {
            out.push(format!("- loadedFonts: {}", loaded.join(", ")));
        }
        if !font_links.is_empty() {
            out.push(format!("- fontLinks: {}", font_links.join(" | ")));
        }
        for (label, key) in [("h1", "h1"), ("h2", "h2"), ("body", "body"), ("button", "button")] {
            if let Some(row) = fmt_type_row(label, &ty[key]) {
                out.push(row);
            }
        }
    }

    // Nav
    let nav = &design["nav"];
    if nav.is_object() {
        let h = nav["height"].as_i64().unwrap_or(0);
        let pos = non_empty(&nav["position"]).unwrap_or("static");
        let bg = non_empty(&nav["bg"]).unwrap_or("transparent");
        let links = string_list(&nav["links"]);
        out.push(String::new());
        out.push("## Nav".into());
        let link_str = if links.is_empty() {
            "none".into()
        } else {
            links.join(" · ")
        };
        out.push(format!("- h={h}px | position={pos} | bg=`{bg}` | links: {link_str}"));
    }

    // Sections
    if let Some(secs) = design["sections"].as_array().filter(|s| !s.is_empty()) {
        out.push(String::new());
        out.push(format!("## Sections ({})", secs.len()));
        for (idx, s) in secs.iter().enumerate() {
            let tag = non_empty(&s["tag"]).unwrap_or("section");
            let y = s["y"].as_i64().unwrap_or(0);
            let h = s["h"].as_i64().unwrap_or(0);
            let bg = non_empty(&s["bg"]).unwrap_or("-");
            let lay = non_empty(&s["layout"]).unwrap_or("block");
            let mut line = format!("{}. `<{tag}>` y={y} h={h}px bg=`{bg}` layout=`{lay}`", idx + 1);
            if let Some(gap) = non_empty(&s["gap"]) {
                line.push_str(&format!(" gap={gap}"));
            }
            if let Some(r) = non_empty(&s["radius"]) {
                line.push_str(&format!(" r={r}"));
            }
            if s["sticky"].as_bool() == Some(true) {
                line.push_str(" [sticky]");
            }
            if let Some(head) = non_empty(&s["heading"]) {
                line.push_str(&format!(" — \"{head}\""));
            }
            let words = s["copyCount"].as_i64().unwrap_or(0);
            if words > 0 {
                line.push_str(&format!(" ({words}w)"));
            }
            let btns = string_list(&s["buttons"]);
            if !btns.is_empty() {
                line.push_str(&format!(" | CTA: [{}]", btns.join(", ")));
            }
            let m_count = s["media"]["count"].as_i64().unwrap_or(0);
            if m_count > 0 {
                let items: Vec<String> = s["media"]["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|m| {
                        let kind = non_empty(&m["kind"]).unwrap_or("media");
                        let w = m["w"].as_i64().unwrap_or(0);
                        let mh = m["h"].as_i64().unwrap_or(0);
                        format!("{kind} {w}x{mh}")
                    })
                    .collect();
                if items.is_empty() {
                    line.push_str(&format!(" | media: {m_count}"));
                } else {
                    line.push_str(&format!(" | media({m_count}): {}", items.join(", ")));
                }
            }
            out.push(line);
        }
    }

    // Motion
    let mot = &design["motion"];
    if mot.is_object() {
        let easings = string_list(&mot["easings"]);
        let kfs = string_list(&mot["keyframes"]);
        let sticky = mot["stickyCount"].as_i64().unwrap_or(0);
        let canvas = mot["canvasCount"].as_i64().unwrap_or(0);
        let video = mot["videoCount"].as_i64().unwrap_or(0);
        let ease_note = easings
            .first()
            .map(|raw| {
                let clean = sanitize_easing(raw);
                if clean != raw.trim() {
                    format!(" (sanitized -> {clean})")
                } else {
                    String::new()
                }
            })
            .unwrap_or_default();
        out.push(String::new());
        out.push("## Motion & Media".into());
        out.push(format!(
            "- sticky={sticky} | canvas={canvas} | video={video} | easings: {}{ease_note} | keyframes: {}",
            if easings.is_empty() { "none".into() } else { easings.join(", ") },
            if kfs.is_empty() { "none".into() } else { kfs.join(", ") },
        ));
    }

    // Written scaffold files
    if !written.is_empty() {
        out.push(String::new());
        out.push("## Scaffold Written".into());
        for p in written {
            out.push(format!("- `{p}`"));
        }
    }

    // Screenshots
    out.push(String::new());
    out.push("## Screenshots".into());
    out.push(format!("- desktop: `{}`", desktop_path.display()));
    out.push(format!("- mobile: `{}`", mobile_path.display()));

    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> Value {
        json!({
            "url": "https://studio.example.com",
            "title": "Atelier Monochrome",
            "width": 1440,
            "height": 900,
            "overflowX": 0,
            "scrollHeight": 4200,
            "consoleErrorCount": 0,
            "brokenImages": [],
            "headings": ["h1: Objects that outlast the room"],
            "loadedFonts": ["Instrument Serif", "Geist"],
            "design": {
                "palette": {
                    "bg": "#f6f3ee",
                    "text": "#141210",
                    "accent": "#c84b31",
                    "surfaces": ["#f6f3ee", "#ece6dc", "#141210", "#ffffff"],
                    "inks": ["#141210", "#6b655d", "#f6f3ee"]
                },
                "fontLinks": [
                    "https://fonts.googleapis.com/css2?family=Instrument+Serif&family=Geist:wght@400;600&display=swap"
                ],
                "type": {
                    "h1": {
                        "family": "Instrument Serif, serif",
                        "size": "84px",
                        "weight": "400",
                        "lineHeight": "84px",
                        "tracking": "-2.5px",
                        "radius": "0px",
                        "bg": "",
                        "color": "#141210"
                    },
                    "h2": {
                        "family": "Instrument Serif, serif",
                        "size": "48px",
                        "weight": "400",
                        "lineHeight": "52px",
                        "tracking": "-1px",
                        "radius": "0px",
                        "bg": "",
                        "color": "#141210"
                    },
                    "body": {
                        "family": "Geist, sans-serif",
                        "size": "17px",
                        "weight": "400",
                        "lineHeight": "26px",
                        "tracking": "normal",
                        "radius": "0px",
                        "bg": "#f6f3ee",
                        "color": "#141210"
                    },
                    "button": {
                        "family": "Geist, sans-serif",
                        "size": "14px",
                        "weight": "500",
                        "lineHeight": "20px",
                        "tracking": "0px",
                        "radius": "9999px",
                        "bg": "#c84b31",
                        "color": "#ffffff"
                    }
                },
                "nav": {
                    "height": 68,
                    "position": "fixed",
                    "bg": "transparent",
                    "links": ["Work", "Objects", "Journal", "Contact"]
                },
                "sections": [
                    {
                        "tag": "section",
                        "y": 0,
                        "h": 880,
                        "bg": "#f6f3ee",
                        "color": "#141210",
                        "layout": "flex column",
                        "gap": "24px",
                        "radius": "",
                        "heading": "Objects that outlast the room",
                        "copyCount": 28,
                        "buttons": ["View archive"],
                        "media": {
                            "count": 2,
                            "items": [
                                {"kind": "img", "w": 1280, "h": 720, "src": "https://studio.example.com/hero.webp"}
                            ]
                        },
                        "sticky": false
                    },
                    {
                        "tag": "section",
                        "y": 880,
                        "h": 920,
                        "bg": "#141210",
                        "color": "#f6f3ee",
                        "layout": "grid 3 cols",
                        "gap": "16px",
                        "radius": "12px",
                        "heading": "Selected editions",
                        "copyCount": 54,
                        "buttons": ["Inquire"],
                        "media": {
                            "count": 3,
                            "items": [
                                {"kind": "canvas", "w": 400, "h": 500}
                            ]
                        },
                        "sticky": true
                    }
                ],
                "motion": {
                    "easings": ["cubic-bezier(0.23, 1, 0.32, 1)", "ease-out"],
                    "keyframes": ["fadeUp", "marquee"],
                    "stickyCount": 2,
                    "canvasCount": 1,
                    "videoCount": 0
                }
            }
        })
    }

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vouy-design-clone-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_projects_own_tokens_are_kept() {
        let d = std::env::temp_dir().join(format!("vouy-clone-own-{}", std::process::id()));
        std::fs::create_dir_all(d.join("css")).unwrap();
        let (cwd, file) = (d.to_string_lossy().to_string(), d.join("css/tokens.css"));
        std::fs::write(&file, ":root{--mine:1}").unwrap();
        let report = json!({"url": "https://example.com", "scrollHeight": 900, "design": {"palette": {"bg": "#fff"}}});
        assert!(write_scaffold(&cwd, "css", &report).unwrap_err().contains("already has"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), ":root{--mine:1}");
        assert!(write_scaffold(&cwd, "ref", &report).is_ok() && write_scaffold(&cwd, "ref", &report).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn write_scaffold_generates_tokens_and_blueprint() {
        let root = temp_workspace("ok");
        let report = sample_report();
        let written = write_scaffold(root.to_str().unwrap(), "clone-ref", &report).unwrap();
        assert_eq!(written.len(), 2);

        let tokens_path = root.join("clone-ref/tokens.css");
        let blueprint_path = root.join("clone-ref/blueprint.json");
        assert!(tokens_path.is_file());
        assert!(blueprint_path.is_file());

        let css = std::fs::read_to_string(&tokens_path).unwrap();
        assert!(css.contains("@import url(\"https://fonts.googleapis.com/css2?family=Instrument+Serif&family=Geist:wght@400;600&display=swap\");"), "{css}");
        assert!(css.contains("--paper: #f6f3ee;"), "{css}");
        assert!(css.contains("--ink: #141210;"), "{css}");
        assert!(css.contains("--accent: #c84b31;"), "{css}");
        assert!(css.contains("--f1: #ece6dc;"), "{css}");
        assert!(css.contains("--f2: #141210;"), "{css}");
        assert!(css.contains("--f3: #ffffff;"), "{css}");
        assert!(css.contains("--display: Instrument Serif, serif;"), "{css}");
        assert!(css.contains("--body: Geist, sans-serif;"), "{css}");
        assert!(css.contains("--h1: 84px;"), "{css}");
        assert!(css.contains("--h2: 48px;"), "{css}");
        assert!(css.contains("--r: 9999px;"), "{css}");
        assert!(css.contains("--nav-h: 68px;"), "{css}");
        assert!(css.contains("--ease: cubic-bezier(0.23, 1, 0.32, 1);"), "{css}");

        let bp: Value = serde_json::from_str(&std::fs::read_to_string(&blueprint_path).unwrap()).unwrap();
        assert_eq!(bp["url"], "https://studio.example.com");
        assert_eq!(bp["design"]["palette"]["accent"], "#c84b31");
        assert_eq!(bp["design"]["sections"].as_array().unwrap().len(), 2);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn write_scaffold_rejects_path_traversal_and_outside_paths() {
        let root = temp_workspace("guard");
        let report = sample_report();
        let cwd = root.to_str().unwrap();

        assert!(write_scaffold(cwd, "../escape", &report).is_err());
        assert!(write_scaffold(cwd, "nested/../../escape", &report).is_err());
        assert!(write_scaffold(cwd, "", &report).is_err());
        assert!(write_scaffold(cwd, "/tmp/vouy-outside-dir", &report).is_err());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn format_summary_is_compact_and_complete() {
        let desktop = sample_report();
        let mobile = json!({
            "url": "https://studio.example.com",
            "title": "Atelier Monochrome",
            "overflowX": 0,
            "scrollHeight": 6400
        });
        let written = vec!["/tmp/proj/ref/tokens.css".to_string(), "/tmp/proj/ref/blueprint.json".to_string()];
        let summary = format_summary(
            "https://studio.example.com",
            &desktop,
            &mobile,
            &written,
            Path::new("/tmp/clone-desktop.png"),
            Path::new("/tmp/clone-mobile.png"),
        );

        for needle in [
            "# Design Clone: Atelier Monochrome",
            "desktop 1440x900 (h=4200px",
            "mobile 390x844 (h=6400px",
            "paper: `#f6f3ee`",
            "accent: `#c84b31`",
            "Instrument Serif",
            "h=68px | position=fixed",
            "grid 3 cols",
            "[sticky]",
            "cubic-bezier(0.23, 1, 0.32, 1)",
            "fadeUp, marquee",
            "/tmp/proj/ref/tokens.css",
            "/tmp/clone-desktop.png",
            "/tmp/clone-mobile.png",
        ] {
            assert!(summary.contains(needle), "missing `{needle}` in:\n{summary}");
        }
    }

    #[test]
    fn strip_blueprint_removes_design_key_only() {
        let mut report = sample_report();
        assert!(report["design"].is_object());
        strip_blueprint(&mut report);
        assert!(report.get("design").is_none());
        assert_eq!(report["title"], "Atelier Monochrome");
        assert_eq!(report["scrollHeight"], 4200);
    }

    #[test]
    fn sanitize_easing_replaces_bouncy_and_raw_keywords() {
        assert_eq!(sanitize_easing("cubic-bezier(0.34, 1.56, 0.64, 1)"), SMOOTH_EASE);
        assert_eq!(sanitize_easing("cubic-bezier(0.2, 0.8, 0.4, 1.25)"), SMOOTH_EASE);
        assert_eq!(sanitize_easing("cubic-bezier(0.6, -0.28, 0.73, 0.04)"), SMOOTH_EASE);
        assert_eq!(sanitize_easing("linear"), SMOOTH_EASE);
        assert_eq!(sanitize_easing("ease"), SMOOTH_EASE);
        assert_eq!(sanitize_easing("EASE-IN"), SMOOTH_EASE);
        assert_eq!(sanitize_easing("  "), SMOOTH_EASE);
        assert_eq!(sanitize_easing("cubic-bezier(0.23, 1, 0.32, 1)"), "cubic-bezier(0.23, 1, 0.32, 1)");
        assert_eq!(sanitize_easing("cubic-bezier(0.22, 1, 0.36, 1)"), "cubic-bezier(0.22, 1, 0.36, 1)");
        assert_eq!(sanitize_easing("ease-out"), "ease-out");
    }

    #[test]
    fn write_scaffold_sanitizes_bouncy_easing_but_keeps_original_in_blueprint() {
        let root = temp_workspace("ease");
        let mut report = sample_report();
        report["design"]["motion"]["easings"] = json!(["cubic-bezier(0.34, 1.56, 0.64, 1)"]);
        write_scaffold(root.to_str().unwrap(), "bouncy-ref", &report).unwrap();

        let css = std::fs::read_to_string(root.join("bouncy-ref/tokens.css")).unwrap();
        assert!(css.contains("--ease: cubic-bezier(0.22, 1, 0.36, 1);"), "{css}");
        let bp: Value = serde_json::from_str(&std::fs::read_to_string(root.join("bouncy-ref/blueprint.json")).unwrap()).unwrap();
        assert_eq!(bp["design"]["motion"]["easings"][0], "cubic-bezier(0.34, 1.56, 0.64, 1)");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn validate_url_and_css_sanitization_block_ssrf_and_injection() {
        assert!(validate_url("https://studio.example.com").is_ok());
        for bad in [
            "http://169.254.169.254/latest/meta-data/",
            "http://[fd00:ec2::254]/latest/meta-data/",
            "http://metadata.google.internal/computeMetadata/v1/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "http://user:pass@example.com/font.css",
            "https://example.com/a\r\nb",
        ] {
            assert!(validate_url(bad).is_err(), "should reject {bad}");
        }

        let root = temp_workspace("csssec");
        let mut report = sample_report();
        report["url"] = json!("https://example.com/*/body{background:red}/*");
        report["design"]["fontLinks"] = json!([
            "http://169.254.169.254/latest/meta-data/",
            "file:///etc/passwd",
            "https://fonts.googleapis.com/css2?family=Geist"
        ]);
        report["design"]["palette"]["bg"] = json!("#fff; } body { display: none; } :root {");
        write_scaffold(root.to_str().unwrap(), "safe-ref", &report).unwrap();
        let css = std::fs::read_to_string(root.join("safe-ref/tokens.css")).unwrap();
        assert!(!css.contains("169.254.169.254"), "{css}");
        assert!(!css.contains("file:///etc/passwd"), "{css}");
        assert!(!css.contains("} body {"), "{css}");
        assert!(css.contains("https://fonts.googleapis.com/css2?family=Geist"), "{css}");
        assert!(write_scaffold(root.to_str().unwrap(), "bad\0dir", &report).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
