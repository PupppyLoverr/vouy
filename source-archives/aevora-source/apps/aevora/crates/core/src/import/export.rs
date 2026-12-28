use super::attachments::{MAX_FILE_BYTES, Store, attachment_name, ending, file_name, image_type, read_inside, stem_of};
use super::has_page_ending;
use super::links::{SYNTAX, apply, percent_encode, raw_links, scheme};
use crate::{Id, Workspace, frontmatter, fsx, markdown};
use pulldown_cmark::{CowStr, Event, LinkType, Parser, Tag, TagEnd};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageFormat {
    Markdown,
    Html,
}

/// Writes one page to `to`, or into `to` when that is a folder, and returns
/// the file. An existing file is only replaced when the person chose it in a
/// save dialog, so the caller decides with `replace`. Without it the new file
/// gets a free name.
///
/// Markdown comes with a `<name>.assets` folder for the attachments it uses.
/// HTML is one file with its pictures inside.
pub fn export_page(
    ws: &mut Workspace,
    id: &Id,
    format: PageFormat,
    to: &Path,
    replace: bool,
) -> Result<PathBuf, String> {
    let body = ws.pages.body(id).ok_or("This page is no longer there.")?;
    let page = ws.pages.get(id).ok_or("This page is no longer there.")?;
    let ext = if format == PageFormat::Html { "html" } else { "md" };
    let chosen = to;
    let is_page = has_page_ending(to) || ending(to).starts_with("htm");
    let to = if to.is_dir() {
        to.join(format!("{}.{ext}", fsx::file_stem(&page.title)))
    } else if is_page {
        to.to_path_buf()
    } else {
        to.with_file_name(format!("{}.{ext}", file_name(to)))
    };
    // The person agreed to replace the file they chose, not another one.
    let replace = replace && to == chosen;
    let dir = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dir = dir.canonicalize().map_err(|e| format!("Could not open {}: {e}", dir.display()))?;
    if dir.starts_with(ws.root()) {
        return Err("Choose a place outside the workspace folder.".into());
    }
    let mut path = dir.join(to.file_name().ok_or("Choose a name for the file.")?);
    if !replace && path.symlink_metadata().is_ok() {
        let (stem, ext) = (stem_of(&path), path.extension().map(|e| e.to_string_lossy().into_owned()));
        path = fsx::free_path(&dir, &stem, ext.as_deref().unwrap_or(""), |p| p.symlink_metadata().is_ok());
    }
    let attachments = ws.attachments();
    let text = match format {
        PageFormat::Html => {
            to_page(&page.title, &body, &mut |name| read_inside(&attachments, name, MAX_IMAGE as u64).ok())
        }
        PageFormat::Markdown => {
            let stem = stem_of(&path);
            let text = page.to_text(&body).replace("\r\n", "\n");
            let (mut front, _) = frontmatter::split(&text);
            front.set("id", None);
            front.set("pinned", None);
            front.set("title", (stem != page.title).then_some(page.title.as_str()));
            front.set("project", ws.project(page.project.as_ref()).map(|p| p.name.as_str()));
            let folder = format!("{stem}.assets");
            front.join(&copy_out(&body, &attachments, &dir.join(&folder), &folder)?)
        }
    };
    fsx::write_atomic(&path, text.as_bytes()).map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

/// Copies the attachments that a text uses next to it and points the text to
/// the copies.
fn copy_out(body: &str, attachments: &Path, to: &Path, folder: &str) -> Result<String, String> {
    let mut store = None;
    let mut edits = Vec::new();
    for link in raw_links(body) {
        let (Some(place), Some(name)) = (link.address, attachment_name(&link.dest)) else { continue };
        let Ok(bytes) = read_inside(attachments, &name, MAX_FILE_BYTES) else { continue };
        let store = store.get_or_insert_with(|| Store::open(to));
        let name = store.put(&bytes, &name).map_err(|e| format!("Could not write {name}: {e}"))?;
        edits.push((place, format!("{}/{}", percent_encode(folder), percent_encode(&name))));
    }
    Ok(apply(body, edits))
}

const MAX_IMAGE: usize = 10 * 1024 * 1024;
const MAX_IMAGES: usize = 40 * 1024 * 1024;

const STYLE: &str = "\
:root{color-scheme:light dark;--text:#1f1f1e;--soft:#6b6b68;--line:#e2e1dd;--back:#fff;--fill:#f5f4f1;--link:#1a5fb4}
@media(prefers-color-scheme:dark){:root{--text:#e8e7e3;--soft:#a3a29d;--line:#3a3a38;--back:#1b1b1a;--fill:#262625;--link:#8ab4f0}}
body{margin:0;background:var(--back);color:var(--text);font:17px/1.65 system-ui,sans-serif}
main{max-width:42rem;margin:0 auto;padding:3rem 1.25rem}
h1,h2,h3,h4,h5,h6{line-height:1.25;margin:1.8em 0 .6em}
h1:first-child{margin-top:0}
a{color:var(--link)}
img{max-width:100%;height:auto}
pre,code{font:.9em/1.5 ui-monospace,Menlo,Consolas,monospace;background:var(--fill);border-radius:4px}
code{padding:.1em .3em}
pre{padding:1em;overflow-x:auto}
pre code{padding:0}
blockquote{margin:1em 0;padding-left:1em;border-left:3px solid var(--line);color:var(--soft)}
table{border-collapse:collapse;display:block;overflow-x:auto}
th,td{border:1px solid var(--line);padding:.35em .7em;text-align:left}
hr{border:0;border-top:1px solid var(--line);margin:2em 0}
li:has(>input){list-style:none}
@media print{:root{--text:#000;--back:#fff;--soft:#444;--line:#bbb;--fill:#f4f4f4;--link:#000}
main{max-width:none;padding:0}pre{white-space:pre-wrap}h1,h2,h3{break-after:avoid}img,pre,tr{break-inside:avoid}}
";

fn to_page(title: &str, body: &str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> String {
    let mut inner = String::new();
    pulldown_cmark::html::push_html(&mut inner, safe_events(body, read).into_iter());
    let first = markdown::lines(body).find(|l| !l.text.trim().is_empty()).map(|l| l.text).unwrap_or("");
    let has_title = markdown::heading_level(first).is_some_and(|n| markdown::same_title(&first[n as usize..], title));
    let title = escape(title);
    let heading = if has_title { String::new() } else { format!("<h1>{title}</h1>\n") };
    format!(
        "<!doctype html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta http-equiv=\"Content-Security-Policy\" \
         content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">\n\
         <title>{title}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n<main dir=\"auto\">\n\
         {heading}{inner}</main>\n</body>\n</html>\n"
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The page without anything that could run or load something: HTML becomes
/// plain text, and only web links, mail links and links in the page stay.
fn safe_events<'a>(body: &'a str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Vec<Event<'a>> {
    let mut out: Vec<Event> = Vec::new();
    let mut open: Vec<Option<TagEnd>> = Vec::new();
    let mut slugs: HashSet<String> = HashSet::new();
    let mut heading = None;
    let mut block = String::new();
    let mut room = MAX_IMAGES;
    for event in Parser::new_ext(body, SYNTAX) {
        match event {
            Event::Start(Tag::Link { dest_url, title, .. }) => {
                let keep = is_safe_link(&dest_url);
                open.push(keep.then_some(TagEnd::Link));
                if keep {
                    out.push(link(dest_url, title));
                }
            }
            Event::Start(Tag::Image { dest_url, title, .. }) => {
                let data = attachment_name(&dest_url).and_then(|name| data_uri(&read(&name)?, &mut room));
                if let Some(dest_url) = data {
                    let (link_type, id) = (LinkType::Inline, CowStr::Borrowed(""));
                    out.push(Event::Start(Tag::Image { link_type, dest_url: dest_url.into(), title, id }));
                    open.push(Some(TagEnd::Image));
                } else if scheme(&dest_url).is_some() && is_safe_link(&dest_url) {
                    out.push(link(dest_url, title));
                    open.push(Some(TagEnd::Link));
                } else {
                    out.push(Event::Start(Tag::Emphasis));
                    out.push(Event::Text("Picture not included: ".into()));
                    open.push(Some(TagEnd::Emphasis));
                }
            }
            Event::End(TagEnd::Link | TagEnd::Image) => {
                if let Some(Some(end)) = open.pop() {
                    if end == TagEnd::Link && matches!(out.last(), Some(Event::Start(Tag::Link { .. }))) {
                        out.push(Event::Text("Link".into()));
                    }
                    out.push(Event::End(end));
                }
            }
            Event::Start(Tag::Heading { .. }) => {
                heading = Some(out.len());
                out.push(event);
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some(start) = heading.take() {
                    name_heading(&mut out, start, &mut slugs);
                }
                out.push(event);
            }
            Event::Start(Tag::HtmlBlock) => {}
            Event::Html(html) => block.push_str(&html),
            Event::End(TagEnd::HtmlBlock) => {
                out.push(Event::Start(Tag::Paragraph));
                out.extend(html_as_text(&std::mem::take(&mut block)));
                if matches!(out.last(), Some(Event::Start(_))) {
                    out.pop();
                } else {
                    out.push(Event::End(TagEnd::Paragraph));
                }
            }
            Event::InlineHtml(html) => out.extend(html_as_text(&html)),
            other => out.push(other),
        }
    }
    out
}

fn link<'a>(dest_url: CowStr<'a>, title: CowStr<'a>) -> Event<'a> {
    Event::Start(Tag::Link { link_type: LinkType::Inline, dest_url, title, id: CowStr::Borrowed("") })
}

/// HTML as it was typed, without comments.
fn html_as_text(html: &str) -> Option<Event<'static>> {
    let (mut text, mut rest) = (String::new(), html);
    while let Some((before, comment)) = rest.split_once("<!--") {
        let Some((_, after)) = comment.split_once("-->") else { break };
        text.push_str(before);
        rest = after;
    }
    text.push_str(rest);
    let tag: String = text.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    match tag.as_str() {
        "" => None,
        "<br>" | "<br/>" => Some(Event::HardBreak),
        _ => Some(Event::Text(text.into())),
    }
}

fn is_safe_link(url: &str) -> bool {
    url.starts_with('#') || crate::canvas::board::is_web_link(url)
}

fn name_heading(out: &mut [Event], start: usize, slugs: &mut HashSet<String>) {
    let mut text = String::new();
    for event in &out[start..] {
        if let Event::Text(t) | Event::Code(t) = event {
            text.push_str(t);
        }
    }
    let base = markdown::slug(&text);
    let mut names = std::iter::once(base.clone()).chain((1..).map(|n| format!("{base}-{n}")));
    let name = names.find(|n| !slugs.contains(n)).unwrap_or_default();
    slugs.insert(name.clone());
    if let Some(Event::Start(Tag::Heading { id, .. })) = out.get_mut(start)
        && !name.is_empty()
    {
        *id = Some(name.into());
    }
}

fn data_uri(bytes: &[u8], room: &mut usize) -> Option<String> {
    let media = image_type(bytes)?;
    if bytes.len() > MAX_IMAGE {
        return None;
    }
    *room = room.checked_sub(bytes.len())?;
    Some(format!("data:{media};base64,{}", base64(bytes)))
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = chunk.iter().fold(0u32, |bits, b| bits << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * i) & 63) as usize] as char;
            out.push(if i <= chunk.len() { letter } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::{PNG, workspace};
    use super::super::{attachment_bytes, markdown as import};
    use super::*;
    use crate::fsx::scratch;
    use crate::pages::Shelf;
    use crate::projects::{Project, Tint};
    use std::fs;

    fn html(body: &str) -> String {
        let page = to_page("Title", body, &mut |name| (name == "a.png").then(|| PNG.to_vec()));
        let (_, main) = page.split_once("<main dir=\"auto\">\n").unwrap();
        main.split_once("</main>").unwrap().0.to_string()
    }

    #[test]
    fn markdown_goes_out_with_its_files_and_comes_back_equal() {
        let mut ws = workspace("export-md");
        let project = ws.put("Add", Project::new("House", Tint::Blue));
        let picture = attachment_bytes(&mut ws, PNG, "a b.png").unwrap();
        let body = format!("# Plan\n\n![x]({}) [[Other]] #tag\n", super::super::attachment_link(&picture));
        let id = ws.pages.create(Shelf::Notes, "", "Plan: one", &body);
        ws.pages.edit(&id, |p| (p.project, p.pinned, p.tags) = (Some(project.clone()), true, vec!["t".into()]));
        let dir = scratch("export-md-to");
        let path = export_page(&mut ws, &id, PageFormat::Markdown, &dir, false).unwrap();
        assert_eq!(path, dir.canonicalize().unwrap().join("Plan one.md"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("title: \"Plan: one\"") && text.contains("project: House") && text.contains("tags: [t]"),
            "{text}"
        );
        assert!(!text.contains("id:") && !text.contains("pinned"), "{text}");
        assert!(text.ends_with("# Plan\n\n![x](Plan%20one.assets/a-b.png) [[Other]] #tag\n"), "{text}");
        assert_eq!(fs::read(dir.join("Plan one.assets/a-b.png")).unwrap(), PNG);

        ws.remove(&[crate::Ref::new(crate::RefKind::Note, id)]);
        let report = import(&mut ws, &path, Shelf::Notes).unwrap();
        let back = ws.pages.get(&report.added[0].id).unwrap();
        assert_eq!((back.title.as_str(), back.project.as_ref()), ("Plan: one", Some(&project)));
        assert_eq!(&*ws.pages.body(&report.added[0].id).unwrap(), body);
        assert_eq!((report.attachments, report.skipped.len()), (0, 0));
    }

    #[test]
    fn a_file_is_only_replaced_when_it_was_chosen() {
        let mut ws = workspace("export-replace");
        let id = ws.pages.create(Shelf::Notes, "", "A", "new");
        let dir = scratch("export-replace-to").canonicalize().unwrap();
        fs::write(dir.join("A.md"), "old").unwrap();
        let path = export_page(&mut ws, &id, PageFormat::Markdown, &dir.join("A.md"), false).unwrap();
        assert_eq!(path, dir.join("A 2.md"));
        let path = export_page(&mut ws, &id, PageFormat::Markdown, &dir.join("A"), true).unwrap();
        assert_eq!(path, dir.join("A 3.md"));
        assert_eq!(fs::read_to_string(dir.join("A.md")).unwrap(), "old");
        let path = export_page(&mut ws, &id, PageFormat::Markdown, &dir.join("A.md"), true).unwrap();
        assert_eq!(path, dir.join("A.md"));
        assert!(fs::read_to_string(&path).unwrap().ends_with("new"));
        let path = export_page(&mut ws, &id, PageFormat::Html, &dir.join("v1.2"), true).unwrap();
        assert_eq!(path, dir.join("v1.2.html"));
        let inside = ws.root().join("notes");
        assert!(export_page(&mut ws, &id, PageFormat::Html, &inside, false).is_err());
        assert!(export_page(&mut ws, &id, PageFormat::Html, &dir.join("none/a.html"), false).is_err());
    }

    #[test]
    fn html_in_a_page_is_shown_and_never_runs() {
        for text in [
            "<script>alert(1)</script>",
            "a <img src=x onerror=alert(1)> b",
            "<div onclick='x()'>\n\n<b>c</b>\n\n</div>",
            "[a](javascript:alert(1)) [b](data:text/html,x) [c](vbscript:x) [d](<JaVaScRiPt:x>)",
            "<javascript:alert(1)>",
            "![x](javascript:alert(1)) ![y](https://example.com/\"onerror=\"a.png)",
            "[x]: javascript:alert(1)\n\n[x]",
            "[[javascript:alert(1)|x]]",
            "# <img src=x onerror=y>\n\n| <script> |\n|---|\n| <svg/onload=x> |",
            "```\"><script>\n</code><script>x</script>\n```",
        ] {
            let page = html(text).to_lowercase();
            for bad in [
                "<script",
                "<img src=\"x\"",
                "<img src=x",
                "<svg",
                "<div",
                "<b>",
                "href=\"javascript",
                "href=\"data",
                "href=\"vbscript",
                "src=\"javascript",
                "src=\"http",
            ] {
                assert!(!page.contains(bad), "{bad} in {page}");
            }
        }
        assert_eq!(html("a<br>b <!-- c -->").trim(), "<h1>Title</h1>\n<p>a<br />\nb </p>");
        let page = to_page("</title><script>x</script>", "", &mut |_| None);
        assert!(!page.contains("<script"));
    }

    #[test]
    fn html_holds_pictures_and_keeps_web_links() {
        let page = html(
            "# Title\n\n![Alt <x>](attachments/a.png \"T\") [web](https://a.b/c?d=1&e=2) [[Other|name]] [up](#one-two)\n\n## One two\n## One two\n- [x] done",
        );
        assert!(page.starts_with("<h1 id=\"title\">Title</h1>"), "{page}");
        let data = format!("<img src=\"data:image/png;base64,{}\" alt=\"Alt &lt;x&gt;\" title=\"T\" />", base64(PNG));
        assert!(page.contains(&data), "{page}");
        assert!(
            page.contains("<a href=\"https://a.b/c?d=1&amp;e=2\">web</a> name <a href=\"#one-two\">up</a>"),
            "{page}"
        );
        assert!(
            page.contains("id=\"one-two\"") && page.contains("id=\"one-two-1\"") && page.contains("checked"),
            "{page}"
        );
        let page = html("![gone](attachments/b.png) ![far](https://a.b/c.png) [file](attachments/a.pdf)");
        assert!(
            page.contains("<em>Picture not included: gone</em> <a href=\"https://a.b/c.png\">far</a> file"),
            "{page}"
        );
    }

    #[test]
    fn any_mix_of_marks_can_be_read_and_exported() {
        let pieces = [
            "[",
            "]",
            "(",
            ")",
            "![",
            "[[",
            "]]",
            "|",
            "\\",
            "\\|",
            "a.png",
            "é",
            "\n",
            "\n\n",
            " ",
            "<img src=\"",
            "\">",
            "<",
            ">",
            "[r]: ",
            "[r]",
            "#",
            "# ",
            "| a |\n|---|\n| ",
            "`",
            "```\n",
            "*",
            "%20",
            "%",
            "http://x.y",
            "attachments/a.png",
            "'",
            "\"",
            "<!--",
            "-->",
            "- [ ] ",
            "日",
        ];
        let mut seed = 11u64;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..4000 {
            let text: String = (0..pick(24)).map(|_| pieces[pick(pieces.len())]).collect();
            for link in raw_links(&text) {
                let place = link.address.unwrap_or(link.span.clone());
                assert!(text.get(place.clone()).is_some() && text.get(link.content).is_some(), "{text:?}");
                assert!(link.span.start <= place.start && place.end <= link.span.end, "{text:?}");
            }
            let page = html(&text);
            assert!(!page.contains("<img src=\"a") && !page.contains("<!--"), "{text:?}");
        }
    }

    #[test]
    fn pictures_stop_at_the_limit() {
        let mut room = PNG.len() + 1;
        assert!(data_uri(PNG, &mut room).is_some());
        assert!(data_uri(PNG, &mut room).is_none());
        assert_eq!(room, 1);
        assert!(data_uri(b"no picture", &mut 100).is_none());
    }

    #[test]
    fn base64_matches_the_reference_values() {
        let pairs =
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE=")];
        for (plain, coded) in pairs {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }

    #[test]
    fn comments_stay_out_and_the_text_around_them_stays_in() {
        assert_eq!(
            html("a\n\n<!--\nprivate\n\nremark\n-->\n\n<!-- one -->\n\nb <!-- in --> c"),
            "<h1>Title</h1>\n<p>a</p>\n<p>b  c</p>\n"
        );
        assert!(html("<!-- one --> kept <!-- two -->").contains("<p> kept </p>"));
        assert!(html("<div>\n<!-- x -->\nkept\n</div>").contains("&lt;div&gt;\n\nkept\n&lt;/div&gt;"));
        assert!(html("<!-- not closed").contains("&lt;!-- not closed"));
    }
}
