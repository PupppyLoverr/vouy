use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use super::data::{Brought, Progress, Scan, Tool};
use crate::app::{Cx, Part, Route, Screen};
use crate::kit::{self, Look, Tab};
use crate::ui::{Node, col, div, row, text};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Picks {
    pub on: BTreeMap<String, bool>,
}

impl Part for Picks {
    const NAME: &'static str = "import-picks";
}

#[derive(Default)]
pub struct Import {
    progress: Option<Progress>,
    done: Option<Brought>,
    asking: bool,
    bringing: bool,
}

pub fn count_words(t: &Tool) -> String {
    let (n, what) = if t.chats == 0 && t.projects > 0 { (t.projects, "project") } else { (t.chats, "chat") };
    let base = format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    if t.chats > 0 && t.new == 0 {
        format!("{base}, all brought")
    } else if t.chats > 0 && t.new < t.chats {
        format!("{base}, {} new", t.new)
    } else {
        base
    }
}

pub fn bring_words(tools: &[(&Tool, bool)]) -> Option<String> {
    let chats: u32 = tools.iter().filter(|(_, on)| *on).map(|(t, _)| t.new).sum();
    let projects: u32 = tools.iter().filter(|(t, on)| *on && t.chats == 0).map(|(t, _)| t.projects).sum();
    match (chats, projects) {
        (0, 0) => None,
        (0, 1) => Some("Bring 1 project".into()),
        (0, p) => Some(format!("Bring {p} projects")),
        (1, _) => Some("Bring 1 chat".into()),
        (c, _) => Some(format!("Bring {c} chats")),
    }
}

fn none_words(names: &[String]) -> Option<String> {
    match names {
        [] => None,
        [one] => Some(format!("No chats found in {one}.")),
        [rest @ .., last] => Some(format!("No chats found in {} or {last}.", rest.join(", "))),
    }
}

impl Import {
    fn watch(&mut self, cx: &mut Cx) {
        if self.asking {
            return;
        }
        self.asking = true;
        cx.after(1000, |_: &mut Import, cx| {
            cx.post("imports.progress", json!({}), |s: &mut Import, cx, got| {
                s.asking = false;
                if s.done.is_some() || s.progress.is_none() {
                    return;
                }
                match got.and_then(|v| serde_json::from_value::<Progress>(v).map_err(|e| e.to_string())) {
                    Ok(p) if p.running => {
                        s.progress = Some(p);
                        s.watch(cx);
                    }
                    Ok(_) if !s.bringing => {
                        s.progress = None;
                        cx.forget("imports");
                    }
                    _ => s.watch(cx),
                }
            });
        });
    }

    fn bring(&mut self, cx: &mut Cx, ids: Vec<String>) {
        self.progress = Some(Progress { running: true, ..Progress::default() });
        self.done = None;
        self.bringing = true;
        cx.post("imports.bring", json!({"tools": ids}), |s: &mut Import, cx, got| {
            s.progress = None;
            s.bringing = false;
            match got.and_then(|v| serde_json::from_value::<Brought>(v).map_err(|e| e.to_string())) {
                Ok(b) => {
                    s.done = Some(b);
                    cx.forget("imports");
                }
                Err(why) => cx.sorry(why),
            }
        });
        self.watch(cx);
    }
}

impl Screen for Import {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Scan>("imports.scan", json!({}));
        let mut kids = vec![super::heading("Bring your chats")];
        match super::state(&t, &got, "imports") {
            Some(n) => kids.push(n),
            None => {
                let scan = got.data.unwrap_or_default();
                if scan.running && self.progress.is_none() && self.done.is_none() {
                    self.progress = Some(Progress { running: true, ..Progress::default() });
                    self.watch(cx);
                }
                let place = if scan.machine.is_empty() { "this server".to_string() } else { scan.machine.clone() };
                kids.push(div().pad(4., 24., 18., 24.).child(text(format!("Found on {place}. The originals stay where they are.")).font(16., 23.).color(t.muted)));
                let picks = cx.parts.get::<Picks>().on.clone();
                let tools: Vec<(&Tool, bool)> = scan.tools.iter().map(|x| (x, picks.get(&x.id).copied().unwrap_or(x.on))).collect();
                if tools.is_empty() {
                    kids.push(super::nothing(&t, "Nothing to bring", "No chats from other coding tools were found on the server."));
                } else {
                    let rows: Vec<Node> = tools
                        .iter()
                        .map(|(x, on)| {
                            let id = x.id.clone();
                            let switch = kit::tog(&t, *on).say(x.name.clone()).switched(move |_: &mut Import, cx, on| {
                                let id = id.clone();
                                cx.parts.set::<Picks>(|p| _ = p.on.insert(id, on));
                            });
                            kit::line(x.name.clone(), count_words(x)).right(switch).node(&t).key(&x.id)
                        })
                        .collect();
                    kids.push(kit::grp(&t, rows));
                }
                if let Some(words) = none_words(&scan.none) {
                    kids.push(text(words).font(14., 20.).color(t.muted).pad(10., 34., 0., 34.));
                }
                let ids: Vec<String> = tools.iter().filter(|(_, on)| *on).map(|(x, _)| x.id.clone()).collect();
                let action = match (&self.progress, &self.done) {
                    (Some(p), _) => {
                        let share = if p.total > 0 { p.done as f32 / p.total as f32 } else { 0. };
                        let words = match &p.tool {
                            Some(tool) => format!("Bringing chats from {tool}"),
                            None => "Getting ready".into(),
                        };
                        let count = if p.total > 0 { format!("{} of {}", p.done, p.total) } else { String::new() };
                        col()
                            .p(18.)
                            .round(16.)
                            .bg(t.fill)
                            .child(row().between().child(text(words).font(16., 23.).weight(500).one_line().flex1()).child(text(count).font(15., 21.).color(t.muted).tabular().nowrap()))
                            .child(div().mt(12.).h(6.).round(3.).bg(t.fill2).clip().child(div().h(6.).w_pct(share.clamp(0.02, 1.)).round(3.).bg(t.info)))
                    }
                    (None, Some(b)) => {
                        let projects = if b.projects == 1 { "1 project".to_string() } else { format!("{} projects", b.projects) };
                        let words = match (b.brought, b.skipped) {
                            (0, s) if s > 0 => "They were all brought before.".to_string(),
                            (n, 0) => format!("Brought {n} chat{} into {projects}.", if n == 1 { "" } else { "s" }),
                            (n, s) => format!("Brought {n} chat{} into {projects}. {s} were there already.", if n == 1 { "" } else { "s" }),
                        };
                        col().child(text(words).font(16., 23.).color(t.muted).pb(14.).px(18.)).child(row().child(kit::bt(&t, "Open Tasks", Look::Main).go(Route::Tasks)))
                    }
                    (None, None) => match bring_words(&tools) {
                        Some(words) => row().child(kit::bt(&t, words, Look::Main).tap(move |s: &mut Import, cx| s.bring(cx, ids.clone()))),
                        None => row().child(kit::bt(&t, "Nothing new to bring", Look::Fill).opacity(0.6)),
                    },
                };
                kids.push(div().pad(20., 16., 0., 16.).child(action));
            }
        }
        let list = kit::list(cx, "", 140., [col().kids(kids)]);
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", None), kit::tabs_only(cx, Tab::More)])
    }
}

#[cfg(test)]
mod tests {
    use super::super::data::Tool;
    use super::{bring_words, count_words, none_words};

    fn tool(chats: u32, projects: u32, new: u32) -> Tool {
        Tool { id: "x".into(), name: "X".into(), chats, projects, new, on: true }
    }

    #[test]
    fn words_for_tools() {
        assert_eq!(count_words(&tool(131, 9, 131)), "131 chats");
        assert_eq!(count_words(&tool(0, 23, 0)), "23 projects");
        assert_eq!(count_words(&tool(10, 2, 4)), "10 chats, 4 new");
        let (a, b) = (tool(131, 9, 131), tool(58, 4, 58));
        assert_eq!(bring_words(&[(&a, true), (&b, true)]).as_deref(), Some("Bring 189 chats"));
        assert_eq!(bring_words(&[(&a, false)]), None);
        assert_eq!(none_words(&["Aider".into()]).as_deref(), Some("No chats found in Aider."));
        assert_eq!(none_words(&["Aider".into(), "Zed".into()]).as_deref(), Some("No chats found in Aider or Zed."));
    }
}
