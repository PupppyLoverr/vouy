use std::collections::HashSet;
use std::sync::Arc;

use crate::app::{Cx, Route, Screen, Theme};
use crate::core::TaskState;
use crate::kit;
use crate::screens::code::{changes, look};
use crate::ui::{Node, Role, center, col, div, hex, icon, one, rgba, row, scroll, stack, text};
use crate::view::{DiffLine, FileChange, Row, RowKind, StepIcon};

pub struct Review {
    id: String,
    shut: HashSet<String>,
    open: HashSet<String>,
    rev: u64,
    sums: Option<(u32, u32)>,
    files: Arc<Vec<FileChange>>,
    last: Option<Row>,
}

impl Review {
    pub fn new(id: &str) -> Self {
        Self { id: id.into(), shut: HashSet::new(), open: HashSet::new(), rev: 0, sums: None, files: Arc::default(), last: None }
    }

    fn turn(&mut self, path: &str, open: bool) {
        let (from, to) = if open { (&mut self.open, &mut self.shut) } else { (&mut self.shut, &mut self.open) };
        from.remove(path);
        to.insert(path.into());
    }
}

fn editing(last: Option<&Row>, done: &[FileChange]) -> Option<String> {
    let RowKind::Steps { steps, .. } = &last?.kind else { return None };
    let step = steps.iter().rev().find(|s| s.running && s.icon == StepIcon::Edit)?;
    let path = step.files.first().map_or_else(|| step.label.clone(), |f| f.path.clone());
    (!path.is_empty() && !done.iter().any(|f| f.path == path)).then_some(path)
}

fn split<'a>(path: &'a str, cwd: &str) -> (&'a str, &'a str) {
    let path = path.strip_prefix(cwd).unwrap_or(path).trim_start_matches('/');
    path.rsplit_once('/').map_or(("", path), |(dir, name)| (dir, name))
}

fn head(path: &str, cwd: &str, t: &Theme, right: Node) -> Node {
    let (dir, name) = split(path, cwd);
    let words = col().flex1().child(text(name).font(17., 22.).one_line()).when(!dir.is_empty(), |n| n.child(text(dir).font(14., 19.).color(t.muted).one_line()));
    row().gap(12.).min_h(58.).px(18.).child(look::file_icon(name, false).mr(4.)).child(words).child(right)
}

fn line(l: &DiffLine) -> changes::Line {
    let kind = match l.sign {
        1 => "add",
        -1 => "del",
        2 => "gap",
        _ => "",
    };
    changes::Line { kind: kind.into(), old: l.number, new: l.number, text: if l.sign == 2 { "...".into() } else { l.text.clone() } }
}

fn body(t: &Theme, f: &FileChange) -> Node {
    let back = if t.dark { hex(0x0e0e0e) } else { rgba(0, 0, 0, 0.03) };
    let rows: Vec<crate::ui::Row> = f
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (t, l) = (*t, line(l));
            one(i, crate::ui::hash((&l, t.dark)), move || changes::diff_row(&t, &l))
        })
        .collect();
    let wide = f.lines.iter().map(|l| l.text.chars().count()).max().unwrap_or(0) as f32 * 7.8 + 70.;
    div().bg(back).py(10.).mb(4.).child(scroll().across().key(("diff", f.path.clone())).child(stack(0., rows).min_w(wide)))
}

impl Screen for Review {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let tools = kit::clus(&t, [kit::part("todo", "Plan").go(Route::Plan(self.id.clone())), kit::part("more", "More").go(Route::TaskMenu(self.id.clone()))]);
        let root = div().child(row().abs().right(14.).top(cx.room.top).child(tools));
        let Some(task) = cx.task(&self.id) else { return root };
        let v = task.view(self.rev);
        self.rev = v.rev;
        if self.sums != Some((v.added, v.removed)) {
            self.sums = Some((v.added, v.removed));
            self.files = Arc::new(task.changes());
        }
        self.last = v.changed.into_iter().chain(self.last.take()).find(|r| Some(&r.id) == v.order.last());
        let files = self.files.clone();
        let now = editing(self.last.as_ref().filter(|_| v.state == TaskState::Working), &files);
        if files.is_empty() && now.is_none() {
            return root;
        }
        let cwd = task.cwd();
        let (adds, dels) = files.iter().fold((0, 0), |(a, d), f| (a + f.added, d + f.removed));
        let words = look::many((files.len() + usize::from(now.is_some())) as u64, "file", "files");
        let mut kids = vec![row().gap(10.).pad(16., 18., 6., 18.).child(text(words).text_size(17.).weight(600)).child(kit::pm(&t, adds, dels))];
        let mut ruled = false;
        for (i, f) in files.iter().enumerate() {
            let open = self.open.contains(&f.path) || (i == 0 && !self.shut.contains(&f.path));
            if ruled {
                kids.push(div().h(1.).mx(18.).ml(58.).bg(t.line));
            }
            ruled = !open;
            let chev = icon(if open { "chevron-down" } else { "chevron-right" }, 17.).color(t.faint).mr(-5.);
            let path = f.path.clone();
            let right = row().gap(12.).shrink0().child(kit::pm(&t, f.added, f.removed)).child(chev);
            kids.push(head(&f.path, &cwd, &t, right).key(&f.path).role(Role::Button).tap(move |s: &mut Self, cx| {
                cx.ease(crate::ui::Ease::Quick);
                s.turn(&path, open);
            }));
            if open && !f.lines.is_empty() {
                kids.push(body(&t, f));
            }
        }
        if let Some(path) = now {
            if ruled {
                kids.push(div().h(1.).mx(18.).ml(58.).bg(t.line));
            }
            kids.push(head(&path, &cwd, &t, text("Editing").text_size(15.).color(t.muted).shrink0()));
        }
        let button = |words: &str, strong: bool| {
            let (bg, ink) = if strong { (t.text, t.bg) } else { (t.fill2, t.text) };
            let at = cwd.clone();
            center().flex1().h(44.).round(14.).bg(bg).role(Role::Button).child(text(words).text_size(16.).weight(500).color(ink).nowrap()).does(move |cx| changes::open_commit(cx, &at, strong))
        };
        let card = if t.dark { hex(0x151515) } else { t.fill };
        root.child(
            div()
                .abs()
                .left(0.)
                .right(14.)
                .top(cx.room.top + 54.)
                .bottom(14.)
                .bg(card)
                .round(16.)
                .clip()
                .child(scroll().inset(0.).key("files").child(col().pb(76.).kids(kids)))
                .child(row().abs().left(0.).right(0.).bottom(0.).gap(8.).pad(12., 14., 14., 14.).bg(card).key("ship").child(button("Commit", false)).child(button("Open PR", true))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shown_from_the_project() {
        assert_eq!(split("/work/aurora/src/ui/button.rs", "/work/aurora"), ("src/ui", "button.rs"));
        assert_eq!(split("save.rs", "/work/aurora"), ("", "save.rs"));
    }
}
