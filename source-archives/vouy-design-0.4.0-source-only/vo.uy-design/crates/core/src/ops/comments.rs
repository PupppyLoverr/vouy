//! Notes pinned to the canvas. They are kept in the file and go nowhere else.

use std::time::{SystemTime, UNIX_EPOCH};

use vds_doc::{Comment, CommentAnchor, CommentThread, Document, NodeId, Vec2};

use super::*;
use crate::editor::{EditError, EditResult, Editor, to_local};

pub const MAX_THREADS: usize = 10_000;
pub const MAX_REPLIES: usize = 1_000;
const MAX_TEXT: usize = 20_000;
const MAX_AUTHOR: usize = 100;
const FAR: f32 = 1e7;

impl Editor {
    /// Pins a note at the page point `at` on the current page. With `on` it moves along with that
    /// layer. Returns the id of the thread.
    pub fn add_comment(&mut self, on: Option<NodeId>, at: Vec2, author: &str, text: &str) -> EditResult<String> {
        let page = self.page();
        let comment = comment(author, text)?;
        self.edit_comments(|doc, all| {
            if all.len() >= MAX_THREADS {
                return Err(EditError::invalid("The document has too many comments."));
            }
            let anchor = anchor(doc, page, on, at)?;
            let id = free_id(all);
            all.push(CommentThread { id: id.clone(), anchor, messages: vec![Comment { id: format!("{id}-1"), ..comment }], resolved: false });
            Ok(id)
        })
    }

    /// Adds an answer to a thread and returns its id. A resolved thread opens again.
    pub fn reply_comment(&mut self, thread: &str, author: &str, text: &str) -> EditResult<String> {
        let comment = comment(author, text)?;
        self.edit_comments(|_, all| {
            let t = find(all, thread)?;
            if t.messages.len() >= MAX_REPLIES {
                return Err(EditError::invalid("This thread has too many comments."));
            }
            let used = |id: &str| t.messages.iter().any(|m| m.id == id);
            let id = (t.messages.len() + 1..).map(|i| format!("{thread}-{i}")).find(|id| !used(id)).unwrap_or_default();
            t.messages.push(Comment { id: id.clone(), ..comment });
            t.resolved = false;
            Ok(id)
        })
    }

    pub fn edit_comment(&mut self, thread: &str, comment_id: &str, text: &str) -> EditResult {
        let text = checked_text(text)?;
        self.edit_comments(|_, all| {
            let m = find(all, thread)?.messages.iter_mut().find(|m| m.id == comment_id).ok_or_else(gone)?;
            if m.text != text {
                m.text = text;
                m.edited = Some(now());
            }
            Ok(())
        })
    }

    /// Removes one comment. Without its first comment a thread goes away as a whole.
    pub fn delete_comment(&mut self, thread: &str, comment_id: &str) -> EditResult {
        self.edit_comments(|_, all| {
            let t = find(all, thread)?;
            match t.messages.iter().position(|m| m.id == comment_id).ok_or_else(gone)? {
                0 => all.retain(|t| t.id != thread),
                at => drop(t.messages.remove(at)),
            }
            Ok(())
        })
    }

    pub fn delete_thread(&mut self, thread: &str) -> EditResult {
        self.edit_comments(|_, all| {
            find(all, thread)?;
            all.retain(|t| t.id != thread);
            Ok(())
        })
    }

    pub fn resolve_thread(&mut self, thread: &str, resolved: bool) -> EditResult {
        self.edit_comments(|_, all| {
            find(all, thread)?.resolved = resolved;
            Ok(())
        })
    }

    /// Pins a thread to another point of its page, on the layer `on` or on the page itself.
    pub fn move_thread(&mut self, thread: &str, on: Option<NodeId>, at: Vec2) -> EditResult {
        self.edit_comments(|doc, all| {
            let t = find(all, thread)?;
            t.anchor = anchor(doc, page_of(doc, &t.anchor), on, at)?;
            Ok(())
        })
    }

    /// Shows [`Editor::move_thread`] during a drag, until `commit_live` or `cancel_live`.
    pub fn preview_thread(&mut self, thread: &str, on: Option<NodeId>, at: Vec2) -> EditResult {
        let t = self.doc.comments.iter().find(|t| t.id == thread).ok_or_else(gone)?;
        let anchor = anchor(&self.doc, page_of(&self.doc, &t.anchor), on, at)?;
        self.preview(|doc, ed| {
            if let Ok(t) = find(ed.comments(doc), thread) {
                t.anchor = anchor;
            }
        });
        Ok(())
    }

    /// The threads on a page, oldest first.
    pub fn threads(&self, page: NodeId) -> Vec<&CommentThread> {
        self.doc.comments.iter().filter(|t| page_of(&self.doc, &t.anchor) == page).collect()
    }

    /// Where the pin of a thread is, in page coordinates.
    pub fn thread_position(&self, thread: &CommentThread) -> Vec2 {
        position(&self.doc, &thread.anchor)
    }

    fn edit_comments<T>(&mut self, f: impl FnOnce(&Document, &mut Vec<CommentThread>) -> EditResult<T>) -> EditResult<T> {
        let (out, _) = self.transact(|doc, tx| {
            let mut all = doc.comments.clone();
            let out = f(doc, &mut all)?;
            *tx.ed.comments(doc) = all;
            Ok(out)
        })?;
        Ok(out)
    }
}

/// Threads on layers, with the page and place they show at.
pub(crate) fn pins(doc: &Document) -> Vec<(String, NodeId, NodeId, Vec2)> {
    let on_layer = doc.comments.iter().filter_map(|t| Some((t, t.anchor.node.filter(|n| doc.get(*n).is_some())?)));
    on_layer.map(|(t, node)| (t.id.clone(), node, page_of(doc, &t.anchor), position(doc, &t.anchor))).collect()
}

/// Leaves the pins of layers that were removed where they were.
pub(crate) fn keep_pins(doc: &mut Document, ed: &mut Edit, pins: Vec<(String, NodeId, NodeId, Vec2)>) {
    for (thread, node, page, at) in pins {
        if doc.get(node).is_none()
            && doc.pages.contains(&page)
            && let Ok(t) = find(ed.comments(doc), &thread)
            && t.anchor.node == Some(node)
        {
            t.anchor = CommentAnchor { page, node: None, offset: at };
        }
    }
}

fn page_of(doc: &Document, anchor: &CommentAnchor) -> NodeId {
    anchor.node.and_then(|n| doc.page_of(n)).unwrap_or(anchor.page)
}

fn position(doc: &Document, anchor: &CommentAnchor) -> Vec2 {
    match anchor.node.filter(|n| doc.get(*n).is_some()) {
        Some(node) => doc.world_transform(node).apply(anchor.offset),
        None => anchor.offset,
    }
}

fn anchor(doc: &Document, page: NodeId, on: Option<NodeId>, at: Vec2) -> EditResult<CommentAnchor> {
    let on = on.filter(|id| *id != page);
    if let Some(id) = on {
        layer(doc, id)?;
        if doc.page_of(id) != Some(page) {
            return Err(EditError::invalid("This layer is on another page."));
        }
    }
    let offset = on.map_or(at, |id| to_local(doc, id, at));
    match [at.x, at.y, offset.x, offset.y].iter().all(|v| v.is_finite() && v.abs() <= FAR) {
        true => Ok(CommentAnchor { page, node: on, offset }),
        false => Err(EditError::invalid("That place is too far away.")),
    }
}

fn gone() -> EditError {
    EditError::invalid("This comment no longer exists.")
}

fn find<'a>(all: &'a mut [CommentThread], id: &str) -> EditResult<&'a mut CommentThread> {
    all.iter_mut().find(|t| t.id == id).ok_or_else(gone)
}

fn free_id(all: &[CommentThread]) -> String {
    let used: HashSet<&str> = all.iter().map(|t| t.id.as_str()).collect();
    (all.len() + 1..).map(|i| format!("c{i}")).find(|id| !used.contains(id.as_str())).unwrap_or_default()
}

fn checked_text(text: &str) -> EditResult<String> {
    match text.trim() {
        "" => Err(EditError::invalid("Write something first.")),
        t if t.chars().count() > MAX_TEXT => Err(EditError::invalid("That comment is too long.")),
        t => Ok(t.into()),
    }
}

fn comment(author: &str, text: &str) -> EditResult<Comment> {
    let author: String = author.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_AUTHOR).collect();
    Ok(Comment { id: String::new(), author, text: checked_text(text)?, created: now(), edited: None })
}

fn now() -> String {
    rfc3339(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// Seconds since 1970 as a date and time in UTC.
fn rfc3339(seconds: u64) -> String {
    let (days, s) = (seconds / 86_400, seconds % 86_400);
    // Counting years from March puts the leap day last.
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z", doy - (153 * mp + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;

    fn at(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y)
    }

    #[test]
    fn dates_are_right() {
        for (s, text) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_735_689_599, "2024-12-31T23:59:59Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(rfc3339(s), text);
        }
    }

    #[test]
    fn threads_can_be_written_answered_and_resolved() {
        let mut e = editor();
        let page = e.page();
        let t = one_step(&mut e, |e| e.add_comment(None, at(5., 6.), " Ada  L ", " Bigger? ").unwrap());
        let reply = one_step(&mut e, |e| e.reply_comment(&t, "", "Yes").unwrap());
        assert_eq!(e.threads(page).len(), 1);
        let m = &e.doc.comments[0].messages;
        assert_eq!((m[0].author.as_str(), m[0].text.as_str(), m[1].id.as_str()), ("Ada L", "Bigger?", reply.as_str()));
        one_step(&mut e, |e| e.edit_comment(&t, &reply, "No").unwrap());
        assert!(e.doc.comments[0].messages[1].edited.is_some());
        one_step(&mut e, |e| e.resolve_thread(&t, true).unwrap());
        one_step(&mut e, |e| e.reply_comment(&t, "B", "Still").unwrap());
        assert!(!e.doc.comments[0].resolved);
        one_step(&mut e, |e| e.delete_comment(&t, &reply).unwrap());
        let doc = crate::file::decode(&crate::file::encode(&e.doc).unwrap()).unwrap();
        assert_eq!(doc.comments, e.doc.comments);
        let first = e.doc.comments[0].messages[0].id.clone();
        one_step(&mut e, |e| e.delete_comment(&t, &first).unwrap());
        assert!(e.doc.comments.is_empty());
        let t = e.add_comment(None, at(0., 0.), "", "x").unwrap();
        one_step(&mut e, |e| e.delete_thread(&t).unwrap());
        refused(&mut e, |e| e.delete_thread(&t));
        refused(&mut e, |e| e.add_comment(None, at(0., 0.), "", "  "));
        refused(&mut e, |e| e.add_comment(None, at(f32::NAN, 0.), "", "x"));
        refused(&mut e, |e| e.add_comment(Some(NodeId(999)), at(0., 0.), "", "x"));
        refused(&mut e, |e| e.add_comment(None, at(0., 0.), "", &"x".repeat(MAX_TEXT + 1)));
    }

    #[test]
    fn a_pin_follows_its_layer_and_outlives_it() {
        let mut e = editor();
        let page = e.page();
        let f = frame(&mut e, page, 100., 100., 50., 50.);
        let r = rect(&mut e, f, 10., 0., 10., 10.);
        let t = e.add_comment(Some(r), at(112., 103.), "", "x").unwrap();
        let place = |e: &Editor| {
            let t = e.doc.comments.iter().find(|c| c.id == t).unwrap();
            let p = e.thread_position(t);
            (p.x, p.y)
        };
        e.nudge(&[f], 10., 0.).unwrap();
        assert_eq!(place(&e), (122., 103.));
        one_step(&mut e, |e| {
            e.preview_thread(&t, Some(r), at(0., 0.)).unwrap();
            e.preview_thread(&t, Some(f), at(130., 120.)).unwrap();
            assert_eq!(place(e), (130., 120.));
            assert!(e.commit_live());
        });
        assert_eq!(e.doc.comments[0].anchor.offset, at(20., 20.));
        one_step(&mut e, |e| e.delete(&[f]).unwrap());
        assert_eq!((place(&e), e.doc.comments[0].anchor.node), ((130., 120.), None));
        one_step(&mut e, |e| e.move_thread(&t, None, at(1., 2.)).unwrap());
        assert_eq!(place(&e), (1., 2.));
        let other = e.add_page(None).unwrap();
        assert!(e.threads(other).is_empty());
        let far = rect(&mut e, other, 0., 0., 1., 1.);
        refused(&mut e, |e| e.move_thread(&t, Some(far), at(0., 0.)));
    }
}
