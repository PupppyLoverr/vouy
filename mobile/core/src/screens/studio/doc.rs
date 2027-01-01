use serde::Deserialize;
use serde_json::{Value, json};

use super::save::Saves;
use super::{Do, act, args};
use crate::app::{Asked, Cx, Screen, Theme};
use crate::kit;
use crate::ui::{Node, Role, center, col, div, icon, image, input, row, scroll, text};

#[derive(Deserialize, Default, Clone, PartialEq)]
#[serde(default)]
pub struct Block {
    #[serde(rename = "type")]
    pub kind: String,
    pub text: String,
    pub line: usize,
    pub done: bool,
    pub n: u32,
    pub lang: String,
    pub src: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct DocFile {
    pub path: String,
    pub name: String,
    pub project: String,
    pub place: String,
    pub stamp: String,
    pub text: String,
    pub blocks: Vec<Block>,
}

pub fn parse(src: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let lines: Vec<&str> = src.split('\n').collect();
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let l = raw.trim_end();
        let t = l.trim_start();
        let at = i;
        i += 1;
        if t.is_empty() {
            continue;
        }
        if let Some(fence) = t.strip_prefix("```") {
            let mut body = Vec::new();
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                body.push(lines[i]);
                i += 1;
            }
            i += 1;
            out.push(json!({"type": "code", "text": body.join("\n"), "lang": fence.trim(), "line": at}));
            continue;
        }
        let block = if let Some(h) = t.strip_prefix("### ") {
            json!({"type": "h3", "text": h})
        } else if let Some(h) = t.strip_prefix("## ") {
            json!({"type": "h2", "text": h})
        } else if let Some(h) = t.strip_prefix("# ") {
            json!({"type": "h1", "text": h})
        } else if let Some(c) = t.strip_prefix("- [x] ").or_else(|| t.strip_prefix("- [X] ")) {
            json!({"type": "check", "text": c, "done": true})
        } else if let Some(c) = t.strip_prefix("- [ ] ") {
            json!({"type": "check", "text": c, "done": false})
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            json!({"type": "bullet", "text": b})
        } else if let Some(q) = t.strip_prefix("> ") {
            json!({"type": "quote", "text": q})
        } else if t == "---" || t == "***" {
            json!({"type": "rule", "text": ""})
        } else if let Some((n, rest)) = t.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
            json!({"type": "number", "text": rest, "n": n.parse::<u32>().unwrap_or(1)})
        } else if let Some(img) = t.strip_prefix("![").and_then(|r| r.split_once("](")).map(|(_, s)| s.trim_end_matches(')')) {
            json!({"type": "image", "text": "", "src": img})
        } else {
            let mut words = vec![t.to_string()];
            while i < lines.len() && !lines[i].trim().is_empty() && plain(lines[i].trim_start()) {
                words.push(lines[i].trim().to_string());
                i += 1;
            }
            json!({"type": "p", "text": words.join(" ")})
        };
        let mut block = block;
        block["line"] = json!(at);
        out.push(block);
    }
    out
}

fn plain(t: &str) -> bool {
    !(t.starts_with('#') || t.starts_with("- ") || t.starts_with("* ") || t.starts_with("> ") || t.starts_with("```") || t.starts_with("!["))
}

pub fn lead(b: &Value) -> String {
    match b["type"].as_str().unwrap_or("p") {
        "h1" => "# ".into(),
        "h2" => "## ".into(),
        "h3" => "### ".into(),
        "bullet" => "- ".into(),
        "check" if b["done"].as_bool().unwrap_or(false) => "- [x] ".into(),
        "check" => "- [ ] ".into(),
        "quote" => "> ".into(),
        "number" => format!("{}. ", b["n"].as_u64().unwrap_or(1)),
        _ => String::new(),
    }
}

fn lead_of(kind: &str, done: bool, n: u32) -> String {
    lead(&json!({"type": kind, "done": done, "n": n}))
}

pub fn rebuild(text: &str, line: usize, new: &str) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    if line < lines.len() {
        lines[line] = new.to_string();
    } else {
        lines.push(new.to_string());
    }
    lines.join("\n")
}

fn change(f: &DocFile, at: usize, kind: &str, typed: &str) -> Option<Value> {
    let words = if kind == "code" { typed.to_string() } else { typed.replace('\n', " ") };
    match f.blocks.get(at) {
        Some(b) if b.kind == kind && b.text == words => None,
        Some(b) if b.kind == "code" => {
            let mut lines: Vec<String> = f.text.split('\n').map(str::to_string).collect();
            let start = b.line.min(lines.len());
            let end = (start + 1..lines.len()).find(|i| lines[*i].trim_start().starts_with("```") || lines[*i].trim_start().starts_with("~~~")).unwrap_or(lines.len());
            if kind == "code" {
                lines.splice((start + 1).min(end)..end, words.split('\n').map(str::to_string));
            } else {
                lines.splice(start..(end + 1).min(lines.len()), [format!("{}{words}", lead_of(kind, false, 1))]);
            }
            Some(json!({"text": lines.join("\n")}))
        }
        Some(b) if b.kind == kind => Some(json!({"line": b.line, "text": words})),
        Some(b) => Some(json!({"text": rebuild(&f.text, b.line, &format!("{}{words}", lead_of(kind, b.done, b.n.max(1))))})),
        None if !words.trim().is_empty() => {
            let body = f.text.trim_end_matches('\n');
            Some(json!({"text": format!("{body}\n\n{}{words}\n", lead_of(kind, false, 1))}))
        }
        None => None,
    }
}

struct Edit {
    at: usize,
    words: String,
    kind: String,
}

pub struct Doc {
    path: String,
    edit: Option<Edit>,
    saves: Saves,
}

impl Doc {
    pub fn new(path: &str) -> Self {
        Self { path: path.into(), edit: None, saves: Saves::default() }
    }

    fn data(cx: &mut Cx, path: &str) -> Asked<DocFile> {
        cx.get("studio.read", args(path))
    }

    fn send(&mut self, cx: &mut Cx, edit: Value) {
        let path = self.path.clone();
        self.saves.push(cx, &path, edit);
    }

    fn tick(&mut self, cx: &mut Cx, b: &Block) {
        let (line, done) = (b.line, !b.done);
        let key = args(&self.path);
        cx.guess("studio.read", &key, move |v| {
            if let Some(list) = v["blocks"].as_array_mut() {
                for x in list.iter_mut().filter(|x| x["line"] == line) {
                    x["done"] = json!(done);
                }
            }
        });
        cx.tap(crate::app::Tap::Light);
        self.send(cx, json!({"line": line, "done": done}));
    }

    fn open_edit(&mut self, cx: &mut Cx, i: usize, b: &Block) {
        if self.edit.is_some() {
            self.commit(cx);
        }
        self.edit = Some(Edit { at: i, words: b.text.clone(), kind: b.kind.clone() });
        cx.dirty();
    }

    fn more(&mut self, cx: &mut Cx) {
        if self.edit.is_some() {
            self.commit(cx);
        } else {
            self.edit = Some(Edit { at: usize::MAX, words: String::new(), kind: "p".into() });
        }
        cx.dirty();
    }

    fn commit(&mut self, cx: &mut Cx) {
        let Some(e) = self.edit.take() else { return };
        cx.blur();
        let Some(f) = Self::data(cx, &self.path).data else { return };
        let Some(edit) = change(&f, e.at, &e.kind, &e.words) else { return };
        if let (Some(_), Some(w)) = (edit["line"].as_u64(), edit["text"].as_str()) {
            let (key, at, w) = (args(&self.path), e.at, w.to_string());
            cx.guess("studio.read", &key, move |v| v["blocks"][at]["text"] = json!(w));
        }
        self.send(cx, edit);
    }

    fn block(&self, t: &Theme, i: usize, b: &Block, above: f32) -> Node {
        let editing = self.edit.as_ref().filter(|e| e.at == i);
        let (size, line, weight, ink, top): (f32, f32, u16, _, f32) = match editing.map_or(b.kind.as_str(), |e| e.kind.as_str()) {
            "h1" => (30., 36., 600, t.text, 0.),
            "h2" => (21., 27., 600, t.text, 24.),
            "h3" => (18., 25., 600, t.text, 18.),
            "p" => (17., 27., 400, t.soft, 0.),
            "quote" => (17., 27., 400, t.muted, 0.),
            "check" => (17., 36., 400, t.soft, 0.),
            "code" => (14., 21., 400, t.text, 4.),
            _ => (17., 27., 400, t.soft, 0.),
        };
        let b2 = b.clone();
        let words: Node = match editing {
            Some(e) => input(e.words.clone(), "Write here")
                .multi(8)
                .w_full()
                .font(size, line)
                .weight(weight)
                .color(ink)
                .focus_now(true)
                .key("edit")
                .typed(|s: &mut Doc, _, w| {
                    if let Some(e) = s.edit.as_mut() {
                        e.words = w.to_string();
                    }
                })
                .submit(|s: &mut Doc, cx| s.commit(cx)),
            None => text(b.text.clone()).font(size, line).weight(weight).color(ink).can_pick().tap(move |s: &mut Doc, cx| s.open_edit(cx, i, &b2)),
        };
        let words = if b.kind == "h1" { words.track(-0.9) } else { words };
        let kind = editing.map_or(b.kind.as_str(), |e| e.kind.as_str());
        let body = match kind {
            "bullet" => row().items_start().child(div().abs().left(3.).top(11.).size(5.6).round(2.8).bg(ink)).child(words.flex1().ml(20.)),
            "number" => row().items_start().child(text(format!("{}.", b.n.max(1))).font(size, line).color(t.muted).w(20.).shrink0()).child(words.flex1()),
            "check" => {
                let b3 = b.clone();
                let mark = if b.done { icon("check-circle", 21.).color(t.good) } else { icon("circle", 21.).color(t.muted) };
                row()
                    .gap(12.)
                    .child(center().size(36.).mx(-7.5).my(-7.5).shrink0().role(Role::Switch).picked(b.done).say(if b.done { "Done" } else { "Not done" }).child(mark).tap(move |s: &mut Doc, cx| s.tick(cx, &b3)))
                    .child(words.flex1())
            }
            "quote" => row().items_stretch().child(div().w(3.).round(2.).bg(t.line).mr(14.)).child(words.flex1()),
            "code" => div().bg(t.code).round(10.).p(12.).child(words.mono().track(0.)),
            "rule" => div().h(1.).bg(t.line).my(14.),
            "image" if crate::safe::local_picture(&b.src) => image(b.src.clone()).w_full().h(200.).round(12.),
            "image" => {
                let open = b.src.clone();
                let words = format!("Picture from {}", crate::safe::host_of(&b.src));
                row()
                    .gap(10.)
                    .h(48.)
                    .px(14.)
                    .round(12.)
                    .bg(t.fill)
                    .color(t.muted)
                    .role(Role::Link)
                    .say(words.clone())
                    .child(icon("image", 20.))
                    .child(text(words).text_size(15.).one_line().flex1())
                    .does(move |cx| cx.cmd(crate::app::Cmd::Visit { url: open.clone() }))
            }
            _ => words,
        };
        div().mt(top.max(above)).key(("b", b.line, i)).child(body).keep_look()
    }
}

impl Screen for Doc {
    fn close(&mut self, cx: &mut Cx) {
        self.commit(cx);
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = Self::data(cx, &self.path);
        let Some(f) = got.data.clone() else {
            return super::waiting(cx, &super::stem(&self.path), got.error, act(|cx| cx.forget("studio")));
        };
        self.saves.sync(&f.stamp);
        let mut kids: Vec<Node> = Vec::new();
        let mut above = 0.;
        for (i, b) in f.blocks.iter().enumerate() {
            kids.push(self.block(&t, i, b, above));
            let next = f.blocks.get(i + 1).map_or("", |x| x.kind.as_str());
            above = match b.kind.as_str() {
                "bullet" | "number" | "check" if next != b.kind => 16.,
                "bullet" | "number" | "check" => 0.,
                "h1" => 12.,
                "h2" => 8.,
                "h3" => 6.,
                "quote" => 12.,
                "code" => 14.,
                _ => 16.,
            };
        }
        let n = f.blocks.len();
        if let Some(at) = self.edit.as_ref().map(|e| e.at).filter(|at| *at >= n) {
            kids.push(self.block(&t, at, &Block { kind: self.edit.as_ref().map_or("p".into(), |e| e.kind.clone()), line: usize::MAX, ..Default::default() }, above));
        }
        if f.blocks.is_empty() && self.edit.is_none() {
            kids.push(text("Tap to start writing").font(17., 27.).color(t.muted).role(Role::Button).tap(|s: &mut Doc, cx| s.more(cx)));
        }
        let space = div().h(160.).role(Role::Button).say("Write more").tap(|s: &mut Doc, cx| s.more(cx));
        let page = scroll().inset(0.).key("page").child(kit::column(col().pt(cx.room.top + 61.).pb(220.).child(col().pad(14., 24., 0., 24.).kids(kids)).child(space)));
        let above = self.edit.as_ref().map(|e| {
            let one = |label: &str, kind: &'static str, glyph: Option<&str>| {
                let on = e.kind == kind;
                let face = match glyph {
                    Some(name) => icon(name, 20.),
                    None => text(label.to_string()).text_size(15.).weight(600),
                };
                center()
                    .wh(42., 36.)
                    .round(18.)
                    .say(label.to_string())
                    .picked(on)
                    .when(on, |n| n.bg(super::lit(&t)))
                    .child(face)
                    .tap(move |s: &mut Doc, cx| {
                        if let Some(e) = s.edit.as_mut() {
                            e.kind = kind.into();
                        }
                        cx.dirty();
                    })
            };
            super::tools(&t, [
                one("H1", "h1", None),
                one("H2", "h2", None),
                one("Text", "p", Some("st-text")),
                one("List", "bullet", Some("list")),
                one("Checklist", "check", Some("todo")),
                center().h(36.).px(12.).child(text("Done").text_size(15.).weight(600)).role(Role::Button).tap(|s: &mut Doc, cx| s.commit(cx)),
            ])
        });
        let sub = if f.project.is_empty() { "Document".into() } else { format!("Document in {}", f.project) };
        let name = if f.name.is_empty() { super::stem(&self.path) } else { f.name.clone() };
        let path = self.path.clone();
        let menu: Vec<(&'static str, String, Do)> = vec![
            ("edit", "Write more".into(), act(|cx| _ = cx.under::<Doc>(|s, cx| {
                s.edit = Some(Edit { at: usize::MAX, words: String::new(), kind: "p".into() });
                cx.dirty();
            }))),
            ("copy", "Copy the text".into(), {
                let all = f.text.clone();
                act(move |cx| cx.copy(all.clone()))
            }),
            ("download", "Export".into(), super::export(&path, None)),
        ];
        let ask = super::ask_vouy(&self.path, &format!("In {}, ", if f.place.is_empty() { name.clone() } else { f.place.clone() }));
        kit::page(cx, page, [super::bar(cx, &name, &sub, super::export(&self.path, None), super::more(menu)), super::foot(cx, "Tell Vouy what to write", ask, above)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_blocks() {
        let b = parse("# Title\n\nOne line\nand more\n\n## Next\n- a\n- [x] done\n- [ ] todo\n2. two\n```rs\nfn x() {}\n```\n");
        let kinds: Vec<&str> = b.iter().map(|x| x["type"].as_str().unwrap_or("")).collect();
        assert_eq!(kinds, ["h1", "p", "h2", "bullet", "check", "check", "number", "code"]);
        assert_eq!(b[1]["text"], "One line and more");
        assert_eq!(b[4]["done"], true);
        assert_eq!(b[6]["n"], 2);
        assert_eq!(b[3]["line"], 6);
    }

    #[test]
    fn leads_round_trip() {
        for b in parse("# A\n- b\n- [ ] c\n> d\n3. e") {
            let line = format!("{}{}", lead(&b), b["text"].as_str().unwrap_or(""));
            assert_eq!(parse(&line)[0]["type"], b["type"]);
        }
        assert_eq!(rebuild("a\nb\nc", 1, "## b"), "a\n## b\nc");
    }

    fn file(text: &str) -> DocFile {
        let blocks = parse(text).into_iter().filter_map(|b| serde_json::from_value(b).ok()).collect();
        DocFile { text: text.into(), blocks, ..Default::default() }
    }

    #[test]
    fn a_code_block_saves_with_its_line_breaks() {
        let f = file("# A\n\n```sh\nls\npwd\n```\nend\n");
        assert_eq!(f.blocks[1].kind, "code");
        assert_eq!(change(&f, 1, "code", "ls\npwd"), None);
        assert_eq!(change(&f, 1, "code", "ls -a\npwd\ncd"), Some(json!({"text": "# A\n\n```sh\nls -a\npwd\ncd\n```\nend\n"})));
        assert_eq!(change(&f, 1, "p", "ls pwd"), Some(json!({"text": "# A\n\nls pwd\nend\n"})));
        assert_eq!(change(&f, 0, "h1", "B"), Some(json!({"line": 0, "text": "B"})));
    }
}
