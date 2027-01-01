use std::collections::HashSet;
use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::look::{self, Sure};
use super::paint;
use crate::app::{Attached, Cmd, Cx, How, Part, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Axis, Fit, Mood, Node, col, div, image, input, one, rich, row, scroll, stack, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Text {
    pub path: String,
    pub name: String,
    #[serde(rename = "where")]
    pub place: String,
    pub text: String,
    pub language: String,
    pub size: u64,
    pub hash: String,
    pub changed: Vec<u32>,
    pub fresh: bool,
    pub lines: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Pic {
    pub path: String,
    pub name: String,
    #[serde(rename = "type")]
    pub mime: String,
    pub size: u64,
    pub limit: u64,
    pub data: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    pub wrap: bool,
}

impl Part for Reading {
    const NAME: &'static str = "code-reading";
}

pub fn keep(cx: &Cx, name: &str, data: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data.trim()).ok()?;
    let dir = cx.cache.join("code");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(file_id(name, data));
    if !path.exists() {
        std::fs::write(&path, bytes).ok()?;
    }
    Some(path.display().to_string())
}

fn file_id(name: &str, data: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    format!("{:x}-{safe}", crate::ui::hash(data.len()) ^ crate::ui::hash(&data.as_bytes()[..data.len().min(256)]))
}

struct Ready {
    key: Arc<Text>,
    lines: Arc<Vec<String>>,
    changed: Arc<HashSet<u32>>,
    most: f32,
}

pub struct File {
    pub root: String,
    ready: Option<Ready>,
    pub file: String,
    editing: bool,
    draft: String,
    hash: Option<String>,
    saving: bool,
    shown: Option<(Arc<Pic>, String)>,
}

impl File {
    pub fn new(root: &str, file: &str) -> Self {
        Self { root: root.into(), ready: None, file: file.into(), editing: false, draft: String::new(), hash: None, saving: false, shown: None }
    }

    fn full(&self) -> String {
        if self.file.starts_with('/') { self.file.clone() } else { look::join(&self.root, &self.file) }
    }

    fn name(&self) -> String {
        look::base(&self.file).to_string()
    }

    fn save(&mut self, cx: &mut Cx, hash: String) {
        if self.saving {
            return;
        }
        self.saving = true;
        let ask = json!({"path": self.full(), "text": self.draft, "hash": self.hash.clone().unwrap_or(hash)});
        cx.post::<Self>("files.write", ask, |s, cx, got| {
            s.saving = false;
            match got {
                Ok(v) => {
                    s.hash = v["hash"].as_str().map(String::from);
                    s.editing = false;
                    cx.forget("git");
                    cx.blur();
                    cx.toast("Saved");
                }
                Err(why) if why.starts_with("This file changed since") => Sure::ask(cx, "This file changed", "Someone changed it after you opened it. Save yours over theirs, or cancel and keep editing.", "Save mine", true, |cx| {
                    cx.under::<Self>(|s, cx| s.save_over(cx));
                }),
                Err(why) => cx.sorry(why),
            }
        });
    }

    fn save_over(&mut self, cx: &mut Cx) {
        cx.post::<Self>("files.read", json!({"path": self.full()}), |s, cx, got| match got {
            Ok(v) => {
                s.hash = v["hash"].as_str().map(String::from);
                s.save(cx, String::new());
            }
            Err(why) => cx.sorry(why),
        });
    }

    fn code(&mut self, cx: &Cx, d: &Arc<Text>, wrap: bool) -> Node {
        let t = cx.t;
        if self.ready.as_ref().is_none_or(|r| !Arc::ptr_eq(&r.key, d)) {
            let key = d.clone();
            let lines: Vec<String> = d.text.lines().map(|l| l.replace('\t', "    ")).collect();
            let changed = if d.fresh { (1..=lines.len() as u32).collect() } else { d.changed.iter().copied().collect() };
            let most = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32;
            self.ready = Some(Ready { key, lines: Arc::new(lines), changed: Arc::new(changed), most });
        }
        let Some(r) = &self.ready else { return div() };
        let lang = Arc::new(d.language.clone());
        let digits = r.lines.len().to_string().len().max(2) as f32;
        let num_w = (digits * 8.4 + 23.).max(40.);
        let rows: Vec<_> = (0..r.lines.len())
            .map(|i| {
                let (lines, lang) = (r.lines.clone(), lang.clone());
                let mark = r.changed.contains(&(i as u32 + 1));
                let rev = crate::ui::hash((&lines[i], mark, wrap, t.dark));
                one(i, rev, move || line(&t, i + 1, &lines[i], &lang, mark, wrap, num_w))
            })
            .collect();
        let body = stack(0., rows);
        if wrap {
            return body;
        }
        scroll().across().child(body.min_w(r.most * 8.4 + num_w + 24.))
    }
}

fn line(t: &Theme, n: usize, words: &str, lang: &str, mark: bool, wrap: bool, num_w: f32) -> Node {
    let num = text(n.to_string()).w(num_w).shrink0().pr(14.).text_right().color(t.faint);
    let body = rich(paint::spans(t, words, lang)).color(t.text);
    let body = if wrap { body.flex1().plain_wrap() } else { body.nowrap() };
    row()
        .items_start()
        .mono()
        .track(0.)
        .font(14., 24.)
        .keep_size()
        .when(mark, |r| r.child(div().abs().left(num_w - 9.).top(0.).bottom(0.).w(2.).bg(t.good)))
        .child(num)
        .child(body)
}

impl Screen for File {
    fn close(&mut self, cx: &mut Cx) {
        let key = format!("file:{}", self.full());
        kit::keep(cx, &key, (self.editing && !self.saving).then_some(self.draft.as_str()));
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let name = self.name();
        let full = self.full();
        let wrap = cx.parts.get::<Reading>().wrap;
        let top_pad = cx.room.top + 71.;
        let mut place = String::new();
        let mut size = 0;
        let mut hash = String::new();
        let body = if look::picture(&name) {
            let got = cx.get::<Pic>("files.picture", json!({"path": full}));
            match &got.data {
                Some(p) => {
                    if self.shown.as_ref().is_none_or(|s| !Arc::ptr_eq(&s.0, p)) {
                        self.shown = keep(cx, &name, &p.data).map(|path| (p.clone(), path));
                    }
                    size = p.size;
                    match &self.shown {
                        Some((_, path)) if p.mime == "application/pdf" => look::web_page(&format!("file://{path}"), None, top_pad, 120., t.dark).inset(0.),
                        Some((_, path)) => scroll()
                            .inset(0.)
                            .scrolls(|s| {
                                s.axis = Axis::Both;
                                s.zoom = 5.;
                                s.bars = false;
                            })
                            .child(image(path.clone()).fit(Fit::Contain, 0.5, 0.5).w(cx.room.w).h(cx.room.h - top_pad - 140.).mt(top_pad)),
                        None => kit::failed(&t, "This picture could not be shown."),
                    }
                }
                None => match &got.error {
                    Some(why) => col().pt(top_pad).child(kit::retry(&t, why, "files")),
                    None => col().pt(top_pad + 60.).child(kit::loading(&t)),
                },
            }
        } else {
            let got = cx.get::<Text>("files.read", json!({"path": full}));
            match got.data.clone() {
                Some(d) => {
                    if !self.editing
                        && let Some(words) = kit::kept(cx, &format!("file:{full}")).filter(|w| *w != d.text)
                    {
                        self.draft = words;
                        self.hash = Some(d.hash.clone());
                        self.editing = true;
                    }
                    place = d.place.clone();
                    size = d.size;
                    hash = d.hash.clone();
                    if self.editing {
                        let field = input(self.draft.clone(), "")
                            .say(format!("Text of {}", self.name()))
                            .multi(usize::MAX)
                            .mono()
                            .track(0.)
                            .font(14., 24.)
                            .keep_size()
                            .spec(|s| {
                                s.tint = Some(t.info);
                                s.keys = crate::ui::Keys::Plain;
                            })
                            .key("edit")
                            .typed(|s: &mut Self, _, w| s.draft = w.into());
                        scroll().inset(0.).key("editing").child(col().pt(top_pad).pb(kit::low(cx) + 40.).px(16.).child(field))
                    } else if d.text.is_empty() {
                        col().pt(top_pad).child(kit::empty(&t, Mood::Idle, "Empty file", "There is nothing in this file yet."))
                    } else {
                        scroll().inset(0.).key("read").child(col().pt(top_pad).pb(220.).pl(5.).child(self.code(cx, &d, wrap)))
                    }
                }
                None => match &got.error {
                    Some(why) => col().pt(top_pad).child(kit::retry(&t, why, "files")),
                    None => col().pt(top_pad + 60.).child(kit::loading(&t)),
                },
            }
        };
        let sub = if place.is_empty() { look::base(&self.root).to_string() } else { place };
        let tools = if self.editing {
            let h = hash.clone();
            kit::clus(
                &t,
                [
                    kit::part("close", "Cancel").tap(|s: &mut Self, cx| {
                        let full = s.full();
                        let same = cx.get::<Text>("files.read", json!({"path": full})).data.is_some_and(|d| d.text == s.draft);
                        if same {
                            s.editing = false;
                            return cx.blur();
                        }
                        Sure::ask(cx, "Leave without saving?", "Your edits to this file will be lost.", "Leave", true, |cx| {
                            cx.under::<Self>(|s, cx| {
                                s.editing = false;
                                cx.blur();
                            });
                        });
                    }),
                    kit::part("check", "Save").tap(move |s: &mut Self, cx| s.save(cx, h.clone())),
                ],
            )
        } else {
            let text_file = !look::picture(&name);
            kit::clus(
                &t,
                [
                    kit::part("edit", "Edit").when(!text_file, |n| n.opacity(0.4)).tap(move |s: &mut Self, cx| {
                        if !text_file {
                            return;
                        }
                        let full = s.full();
                        if let Some(d) = cx.get::<Text>("files.read", json!({"path": full})).data {
                            s.draft = d.text.clone();
                            s.hash = Some(d.hash.clone());
                            s.editing = true;
                        }
                    }),
                    kit::part("share", "Share").tap(|s: &mut Self, cx| cx.present(Share { full: s.full(), name: s.name() }, How::Sheet)),
                ],
            )
        };
        let (root, file) = (self.root.clone(), full.clone());
        let pill = look::pill(&t, "Ask about this file", move |cx| {
            let f = look::remote(look::base(&file), &file, size);
            look::start(cx, &root, "", vec![f]);
        });
        let foot = if self.editing { div() } else { look::dock(cx, Tab::More, pill) };
        div().bg(t.bg).child(body).child(kit::top_fade(cx)).child(kit::top(cx, kit::back(&t), &name, &sub, Some(tools))).child(foot)
    }
}

struct Share {
    full: String,
    name: String,
}

impl Screen for Share {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let wrap = cx.parts.get::<Reading>().wrap;
        let picture = look::picture(&self.name);
        let send = kit::menu_row(&t, "share", "Share or save", false).tap(|s: &mut Self, cx| {
            let local = if look::picture(&s.name) {
                cx.get::<Pic>("files.picture", json!({"path": s.full})).data.and_then(|p| keep(cx, &s.name, &p.data))
            } else {
                cx.get::<Text>("files.read", json!({"path": s.full})).data.and_then(|d| {
                    let dir = cx.cache.join("code");
                    std::fs::create_dir_all(&dir).ok()?;
                    let path = dir.join(&s.name);
                    std::fs::write(&path, &d.text).ok()?;
                    Some(path.display().to_string())
                })
            };
            cx.back();
            match local {
                Some(path) => cx.cmd(Cmd::Share { text: None, url: None, path: Some(path) }),
                None => cx.sorry("This file is not ready yet."),
            }
        });
        let copy = kit::menu_row(&t, "copy", "Copy text", false).tap(|s: &mut Self, cx| {
            let words = cx.get::<Text>("files.read", json!({"path": s.full})).data.map(|d| d.text.clone());
            cx.back();
            if let Some(w) = words {
                cx.copy(w);
            }
        });
        let fold = kit::menu_row(&t, "wrap", if wrap { "Scroll long lines sideways" } else { "Wrap long lines" }, false).does(move |cx| {
            cx.parts.set::<Reading>(|r| r.wrap = !wrap);
            cx.back();
            cx.dirty();
        });
        let ask = kit::menu_row(&t, "chat", "Ask about this file", false).tap(|s: &mut Self, cx| {
            let f = Attached { name: s.name.clone(), mime: look::REMOTE.into(), path: s.full.clone().into(), size: 0 };
            let cwd = s.full.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
            cx.back();
            look::start(cx, &cwd, "", vec![f]);
        });
        let mut rows = vec![send];
        if !picture {
            rows.push(copy);
            rows.push(fold);
        }
        rows.push(ask);
        kit::sheet(cx, "", None, rows)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn odd_picture_data_does_not_break_the_name() {
        let data = format!("{}é{}", "a".repeat(255), "b".repeat(10));
        assert!(super::file_id("../x y.png", &data).ends_with("-.._x_y.png"));
    }
}
