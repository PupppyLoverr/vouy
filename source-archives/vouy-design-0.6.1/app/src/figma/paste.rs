//! Layers copied in Figma, pasted onto the page or read from an `.html` file.

use std::path::Path;

use gpui::{ClipboardItem, Context};
use vouy_design_core::doc::Vec2;
use vouy_design_core::figma::{self, MAX_HTML_BYTES};
use vouy_design_core::ops;

use super::html;
use crate::documents::{read_limited, stem};
use crate::overlays::notes::Notes;
use crate::workspace::Workspace;

pub fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|x| figma::HTML.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// Whether this is a file with layers copied in Figma, and not a web page.
pub fn holds_layers(path: &Path) -> bool {
    use std::io::Read;
    let mut start = Vec::new();
    is_html(path)
        && std::fs::File::open(path).is_ok_and(|f| f.take(64 << 10).read_to_end(&mut start).is_ok())
        && figma::is_clipboard_html(&String::from_utf8_lossy(&start))
}

impl Workspace {
    /// Pastes layers copied in Figma, and says whether the clipboard has some.
    pub fn paste_from_figma(&mut self, item: Option<&ClipboardItem>, at: Option<Vec2>, cx: &mut Context<Self>) -> bool {
        let text = item.and_then(|i| i.text());
        if text.as_ref().is_some_and(|t| ops::is_clip(t)) {
            return false;
        }
        // It may also be the HTML itself, copied as text.
        let html = text.filter(|t| figma::is_clipboard_html(t)).or_else(|| html::read().filter(|t| figma::is_clipboard_html(t)));
        if let Some(html) = html {
            self.add_copied(html, "The copied layers".into(), at, cx);
            return true;
        }
        if item.is_none() && html::may_be_hidden() {
            self.hint("Nothing here can be pasted. Some Wayland desktops do not show copied Figma layers to this app. Open the .fig file instead.", cx);
        }
        false
    }

    pub fn import_html(&mut self, path: &Path, at: Option<Vec2>, cx: &mut Context<Self>) {
        let read = read_limited(path, MAX_HTML_BYTES).map_err(|e| e.to_string());
        let read = read.and_then(|bytes| String::from_utf8(bytes).map_err(|_| "It is not a text file.".to_string()));
        match read {
            Ok(html) if figma::is_clipboard_html(&html) => {
                self.add_copied(html, format!("The layers of {}", stem(path)), at, cx);
            }
            Ok(_) => self.say(format!("{} was not imported. It is a web page. Open it instead.", stem(path)), true, cx),
            Err(e) => self.say(format!("{} was not imported. {e}", stem(path)), true, cx),
        }
    }

    /// Reads the layers beside the window's thread and adds them as one step.
    fn add_copied(&mut self, html: String, name: String, at: Option<Vec2>, cx: &mut Context<Self>) {
        let (serial, page) = (self.file.serial, self.ed.page());
        let at = at.unwrap_or_else(|| self.middle());
        self.hint("Reading layers from Figma.", cx);
        cx.spawn(async move |this, cx| {
            let read = cx.background_executor().spawn(async move { figma::from_clipboard_html(&html) }).await;
            let _ = this.update(cx, |this, cx| {
                // Another document or page is shown by now.
                if this.file.serial != serial || this.ed.page() != page {
                    this.say("The layers from Figma were not pasted, because another page is open now. Paste them again.", true, cx);
                    return;
                }
                let copied = match read {
                    Some(Ok(copied)) => copied,
                    Some(Err(e)) => return this.say(format!("The layers from Figma were not pasted. {e}"), true, cx),
                    None => return,
                };
                this.settle(cx);
                let made = this.ed.paste(&copied.clip, Some(page), Some(at));
                let Some(ids) = this.check(made, cx) else { return };
                let count = if ids.len() == 1 { "1 layer".to_string() } else { format!("{} layers", ids.len()) };
                if copied.notes.is_empty() && copied.missing_fonts.is_empty() {
                    this.say(format!("Pasted {count} from Figma."), false, cx);
                } else {
                    this.file.notes = Some(Notes { file: name, notes: copied.notes, fonts: copied.missing_fonts, pasted: true });
                    this.say(format!("Pasted {count} from Figma. Not everything is the same. See Notes about the Figma file in the menu."), false, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
pub use html::FAKE;
