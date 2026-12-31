use serde::Deserialize;
use serde_json::json;

use super::compose::{self, Ask, Models, chip};
use super::{listen, place, send};
use crate::app::{Cx, Draft, Event, How, Route, Screen};
use crate::kit;
use crate::ui::{Node, col, div, icon, row, text};

pub const KEY: &str = "new";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Idea {
    pub title: String,
    pub sub: String,
    pub kind: String,
    pub project: String,
    pub prompt: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ideas {
    pub ideas: Vec<Idea>,
}

#[derive(Default)]
pub struct Write {
    pub sending: bool,
    pub typed: bool,
}

fn idea_icon(kind: &str) -> &'static str {
    match kind {
        "ci" => "branch",
        "review" => "chat",
        "draft" => "file-edit",
        "changes" => "diff",
        "failed" => "retry",
        "tide" => "tides",
        "todo" => "todo",
        _ => "task",
    }
}

pub fn server_of(cx: &mut Cx, d: &Draft) -> String {
    let all = cx.servers();
    d.server.clone().filter(|s| all.iter().any(|v| v.id == *s)).unwrap_or_else(|| cx.here())
}

pub fn crew_place(cx: &mut Cx, d: &Draft) -> String {
    let work = cx.get::<place::Projects>("files.projects", json!({})).data.map(|p| p.work.clone()).unwrap_or_default();
    let crew = cx.get::<compose::Crew>("crew.list", json!({})).data.and_then(|c| c.project.clone()).filter(|p| !p.is_empty() && !work.is_empty());
    crew.map(|p| format!("{work}/{p}")).or_else(|| project_of(cx, d)).unwrap_or_default()
}

pub fn project_of(cx: &mut Cx, d: &Draft) -> Option<String> {
    if let Some(c) = &d.cwd {
        return Some(c.clone());
    }
    let server = server_of(cx, d);
    let here = cx.folder();
    if here.is_some() && d.server.as_ref().is_none_or(|s| *s == cx.here()) {
        return here;
    }
    let mut rows: Vec<_> = cx.tasks().into_iter().filter(|r| r.server == server && !r.cwd.is_empty()).collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.updated));
    rows.first().map(|r| r.cwd.clone())
}

pub fn short(name: &str) -> String {
    name.split_whitespace().next().unwrap_or(name).to_string()
}

impl Write {
    fn chips_top(cx: &mut Cx) -> f32 {
        let d = cx.draft(KEY).clone();
        let per_line = ((cx.room.w - 2. * compose::side_room(cx) - 36.) / 8.6).max(10.);
        let lines = (d.text.chars().count() as f32 / per_line).ceil().clamp(1., 8.).min(((cx.room.h - compose::low(cx) - cx.room.top - 188. - if d.files.is_empty() { 0. } else { 76. }) / 24.).floor().max(2.));
        let files = if d.files.is_empty() { 0. } else { 76. };
        let composer = 78. + lines * 24. + files;
        cx.room.h - compose::low(cx) - composer - 58.
    }

    fn room_for_ideas(cx: &mut Cx) -> usize {
        let start = cx.room.top + 113.;
        ((Self::chips_top(cx) - start + 8.) / 62.).floor().max(0.) as usize
    }

    fn ideas(cx: &mut Cx) -> Vec<Node> {
        let t = cx.t;
        let got = cx.get::<Ideas>("sessions.ideas", json!({}));
        let fit = Self::room_for_ideas(cx);
        let mut list = got.data.map(|d| d.ideas.clone()).unwrap_or_default();
        list.truncate(fit);
        let n = list.len();
        list.into_iter()
            .enumerate()
            .map(|(i, idea)| {
                let words = col()
                    .flex1()
                    .child(text(idea.title.clone()).font(17., 23.).weight(500).one_line())
                    .child(text(idea.sub.clone()).font(15., 20.).color(t.muted).one_line());
                let (prompt, project) = (idea.prompt.clone(), idea.project.clone());
                row()
                    .gap(14.)
                    .h(62.)
                    .key(&idea.title)
                    .child(icon(idea_icon(&idea.kind), 21.).color(t.muted))
                    .child(words)
                    .when(i + 1 < n, |r| r.child(kit::hair(&t, 35., 0.)))
                    .does(move |cx| {
                        let work = cx.get::<place::Projects>("files.projects", json!({})).data.map(|p| p.work.clone()).unwrap_or_default();
                        let server = cx.here();
                        let d = cx.draft(KEY);
                        d.text = prompt.clone();
                        if !work.is_empty() && !project.is_empty() {
                            d.work_in(&server, &format!("{work}/{project}"));
                        }
                    })
            })
            .collect()
    }

    fn chips(cx: &mut Cx) -> Node {
        let t = cx.t;
        let d = cx.draft(KEY).clone();
        let who = d.who.first().cloned();
        let who_chip = match &who {
            Some(id) => {
                let name = cx
                    .get::<compose::Crew>("crew.list", json!({}))
                    .data
                    .and_then(|c| c.mates.iter().find(|m| m.id == *id).map(|m| m.name.clone()))
                    .unwrap_or_else(|| id.trim_start_matches("crew:").to_string());
                let face = kit::head(cx, id.trim_start_matches("crew:"), 24., false);
                chip(&t, face, &name)
            }
            None => chip(&t, kit::mark(24.), "Vouy"),
        };
        let project = project_of(cx, &d).map(|c| crate::view::base(&c).to_string()).unwrap_or_else(|| "Project".into());
        let server = server_of(cx, &d);
        let server_name = cx.servers().into_iter().find(|s| s.id == server).map_or_else(|| "Server".into(), |s| short(&s.name));
        row()
            .gap(8.)
            .mb(10.)
            .key("chips")
            .child(who_chip.go(Route::Who))
            .when(who.is_none(), |r| {
                r.child(chip(&t, icon("folder", 18.), &project).does(|cx| cx.present(place::Project, How::Sheet)))
                    .child(chip(&t, icon("laptop", 18.), &server_name).does(|cx| cx.present(place::Server, How::Sheet)))
            })
    }

    fn go(&mut self, cx: &mut Cx, d: Draft) {
        if let Some(to) = d.who.first().cloned() {
            let here = cx.here();
            let cwd = crew_place(cx, &d);
            let phone: Vec<_> = d.files.iter().filter(|f| send::needs_upload(f, true)).cloned().collect();
            if !phone.is_empty() && cwd.is_empty() {
                put_back(cx, &d);
                return cx.sorry("Pick a project first, so the files have a place on the server.");
            }
            let text = send::plain(&d);
            self.sending = true;
            cx.draft(KEY).files = d.files.clone();
            let up = send::Up { core: cx.core.clone(), server: here.clone(), cwd, all: true };
            let work = async move {
                let files = send::upload(&up, &phone).await?;
                up.core.call(&up.server, json!({"op": "crew.send", "to": to, "text": text, "files": files})).await.map(|_| to)
            };
            return cx.finish(work, move |s: Option<&mut Write>, cx, got| {
                let open = s.map(|s| s.sending = false).is_some();
                match got {
                    Ok(to) => {
                        cx.forget("crew");
                        if !open {
                            return cx.toast("Sent");
                        }
                        cx.draft(KEY).files.clear();
                        cx.swap(Route::Chat(to));
                    }
                    Err(why) => {
                        put_back(cx, &d);
                        cx.sorry(why);
                    }
                }
            });
        }
        let server = server_of(cx, &d);
        if server.is_empty() {
            put_back(cx, &d);
            return cx.sorry("Connect a server first.");
        }
        let Some(cwd) = project_of(cx, &d) else {
            put_back(cx, &d);
            return cx.sorry("Pick a project first.");
        };
        let options = cx.core.start_options(server.clone());
        let models = cx.get::<Models>("accounts.models", json!({})).data;
        let picks = send::picks(&options, &d, models.as_deref());
        self.sending = true;
        cx.draft(KEY).files = d.files.clone();
        let up = send::Up { core: cx.core.clone(), server: server.clone(), cwd: cwd.clone(), all: false };
        cx.finish(send::prepare(d.clone(), Some(up)), move |s: Option<&mut Write>, cx, got| {
            let open = s.map(|s| s.sending = false).is_some();
            let ready = match got {
                Ok(r) => r,
                Err(why) => {
                    put_back(cx, &d);
                    return cx.sorry(why);
                }
            };
            match cx.core.new_task(server.clone(), cwd.clone(), ready.text, ready.pictures, picks) {
                Ok(task) => {
                    cx.keep_folder(&server, &cwd);
                    let keep = cx.draft(KEY).clone();
                    if open || !keep.ready() {
                        *cx.draft(KEY) = Draft { picks: keep.picks, server: keep.server, cwd: keep.cwd, ..Default::default() };
                    }
                    if !open {
                        return cx.toast("Started. It's in Tasks.");
                    }
                    cx.swap(Route::Task(task.id()));
                }
                Err(why) => {
                    put_back(cx, &d);
                    cx.sorry(why.to_string());
                }
            }
        });
    }
}

fn put_back(cx: &mut Cx, d: &Draft) {
    cx.give_back(KEY, d);
}

impl Screen for Write {
    fn close(&mut self, cx: &mut Cx) {
        if listen::listening() {
            listen::stop(cx, KEY, true);
        }
        if self.sending {
            cx.draft(KEY).files.clear();
        }
    }

    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Files { files } = event
            && !files.is_empty()
        {
            let d = cx.draft(KEY);
            d.attach(files);
            d.added = true;
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let to = cx.draft(KEY).server.clone();
        cx.belong(to);
        let back = cx.uncovered();
        if std::mem::take(&mut cx.draft(KEY).added) || back {
            self.typed = false;
        }
        self.typed |= cx.keyboard > 0. || listen::state(KEY).is_some();
        let d = cx.draft(KEY).clone();
        let open = !matches!(compose::popup_of(&d.text), compose::Popup::None) && listen::state(KEY).is_none();
        let talk = kit::circ(&t, "wave", "Talk").go(Route::Voice(None));
        let mut kids = vec![];
        if !open && Self::chips_top(cx) >= cx.room.top + 107. {
            let mut head = col().abs().left(compose::side_room(cx) + 12.).right(compose::side_room(cx) + 12.).top(cx.room.top + 69.).key("head").child(kit::title("New task")).child(div().h(10.));
            if d.files.is_empty() && d.who.is_empty() {
                head = head.kids(Self::ideas(cx));
            }
            kids.push(head);
        }
        let calm = cx.keyboard <= 0.;
        if calm {
            kids.push(kit::foot_fade(cx, 232.));
            kids.push(kit::wave(cx, "blue").bottom(26.));
        }
        let mut ask = Ask::new(|s: &mut Write, cx, d| s.go(cx, d)).sending(self.sending).focus(!self.typed && !self.sending && !cx.covered());
        if !open {
            ask = ask.above(Self::chips(cx));
        }
        let hint = if d.who.is_empty() { "Tell Vouy" } else { "Write a message" };
        kids.push(compose::composer(cx, KEY, hint, ask));
        kids.push(kit::top(cx, kit::close(&t), "", "", Some(talk)));
        div().bg(t.bg).kids(kids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_ideas_read_with_their_icons() {
        let raw = r#"{"ideas":[{"title":"Fix done: hello","sub":"aurora, Invalid request","kind":"failed","project":"aurora","prompt":"The task \"done: hello\" stopped with this problem: Invalid request Find out why and fix it."},{"title":"Commit the work in aurora","sub":"aurora, 1 file changed","kind":"changes","project":"aurora","prompt":"Look over the uncommitted changes in aurora (1 file changed) and commit them with a short message."},{"title":"Follow up on Look for bugs","sub":"Tide, The login page loses your place","kind":"tide","project":"","prompt":"x"},{"title":"Do the TODO in todo.txt","sub":"aurora, keep the place after login","kind":"todo","project":"aurora","prompt":"In todo.txt in aurora there is a TODO: \"keep the place after login\". Do it."}]}"#;
        let got: Ideas = serde_json::from_str(raw).unwrap();
        assert_eq!(got.ideas.len(), 4);
        assert_eq!(got.ideas[1].sub, "aurora, 1 file changed");
        assert!(got.ideas.iter().all(|i| idea_icon(&i.kind) != "task"));
        assert!(got.ideas[2].project.is_empty());
        assert_eq!(serde_json::from_str::<Ideas>(r#"{"ideas":[]}"#).unwrap().ideas.len(), 0);
    }
}
