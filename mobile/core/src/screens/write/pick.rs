use serde::Deserialize;
use serde_json::json;

use super::compose::{self, Crew, Models, glow, model_id, set_pick};
use super::place::{Browse, PagePick};
use crate::app::{Cmd, Cx, Event, How, Route, Screen, Source, Theme};
use crate::kit;
use crate::ui::{Mood, Node, black, center, col, div, icon, row, scroll, text, white};

fn panel(cx: &Cx, head: &str, kids: Vec<Node>) -> Node {
    let t = &cx.t;
    let start = text(head).font(20., 27.).weight(600).track(-0.015 * 20.).pad(20., 18., 10., 18.).role(crate::ui::Role::Header);
    let inside = scroll().max_h((cx.room.h - cx.room.top - 120.).max(300.)).child(col().kids(kids));
    let body = kit::thick(col().abs().left(kit::sheet_side(cx)).right(kit::sheet_side(cx)).bottom(8.).clip().pb(14.), t, 34.).key("panel").flag(crate::ui::act::PANEL).child(start).child(inside);
    div().child(kit::scrim(0.45, 6.)).child(body)
}

fn person(t: &Theme, face: Node, name: &str, job: &str, on: bool) -> Node {
    row()
        .gap(14.)
        .h(60.)
        .px(10.)
        .mx(8.)
        .round(16.)
        .when(on, |n| n.bg(if t.dark { white(0.1) } else { black(0.05) }))
        .child(center().w(42.).shrink0().child(face))
        .child(col().flex1().child(text(name).font(17., 22.).weight(500).one_line()).child(text(job).font(15., 20.).color(t.muted).one_line()))
        .when(on, |n| n.child(icon("check", 21.).color(t.info)))
}

pub struct Who {
    pub key: String,
}

impl Screen for Who {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let key = self.key.clone();
        let now = cx.draft(&key).who.first().cloned();
        let got = cx.get::<Crew>("crew.list", json!({}));
        let k = key.clone();
        let mut rows = vec![person(&t, kit::mark(40.), "Vouy", "Does the work for you", now.is_none()).key("vouy").does(move |cx| {
            cx.draft(&k).who.clear();
            cx.back();
        })];
        for m in got.data.iter().flat_map(|c| c.mates.iter()) {
            let face = kit::head(cx, m.id.trim_start_matches("crew:"), 42., false);
            let (k, id) = (key.clone(), m.id.clone());
            rows.push(person(&t, face, &m.name, &m.job, now.as_deref() == Some(&m.id)).key(&m.id).does(move |cx| {
                cx.draft(&k).who = vec![id.clone()];
                cx.back();
            }));
        }
        if got.data.is_none() {
            rows.push(match (got.busy, got.error.clone()) {
                (busy, Some(why)) if !busy || why == crate::app::SLOW_WORDS => kit::retry(&t, &why, "crew"),
                (true, _) => kit::loading(&t).h(60.),
                _ => kit::note(&t, "No teammates yet"),
            });
        }
        rows.push(div().h(1.).mx(18.).my(8.).bg(t.line));
        let plus = center().size(42.).round(21.).bg(glow(&t)).child(icon("plus", 22.));
        rows.push(person(&t, plus, "New teammate", "Make your own", false).key("new").go(Route::NewMate));
        panel(cx, "Talk to", rows)
    }
}

pub struct Attach {
    pub key: String,
    pub wants: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Skills {
    count: u32,
}

impl Attach {
    fn tile(t: &Theme, name: &str, words: &str) -> Node {
        col()
            .items_center()
            .middle()
            .gap(8.)
            .h(92.)
            .round(14.)
            .bg(if t.dark { white(0.09) } else { black(0.04) })
            .text_size(15.)
            .say(words)
            .child(icon(name, 25.))
            .child(text(words))
    }

    fn pick(&mut self, cx: &mut Cx, source: Source) {
        self.wants = true;
        cx.cmd(Cmd::Pick { source, many: !matches!(source, Source::Camera) });
    }
}

impl Screen for Attach {
    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Files { files } = event {
            if !self.wants {
                return;
            }
            self.wants = false;
            let list = &mut cx.draft(&self.key).files;
            for f in files {
                if !list.iter().any(|a| a.path.display().to_string() == f.path) {
                    list.push(crate::app::Attached { name: f.name.clone(), mime: f.mime.clone(), path: f.path.clone().into(), size: f.size });
                }
            }
            if !files.is_empty() {
                cx.back();
                compose::added(cx, &self.key);
            }
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let key = self.key.clone();
        let plan = cx.draft(&key).plan;
        let skills = cx.get::<Skills>("knows.skills", json!({})).data.map(|s| s.count);
        let tiles = div().grid(3, 10.).pad(0., 18., 8., 18.).kids([
            Self::tile(&t, "camera", "Camera").tap(|s: &mut Attach, cx| s.pick(cx, Source::Camera)),
            Self::tile(&t, "image", "Photos").tap(|s: &mut Attach, cx| s.pick(cx, Source::Photos)),
            Self::tile(&t, "files", "Files").tap(|s: &mut Attach, cx| {
                let key = s.key.clone();
                cx.present(Add { key, wants: false }, How::Sheet);
            }),
        ]);
        let skill_words = skills.map_or_else(|| "Ways Vouy can work".to_string(), |n| format!("{n} on this server"));
        let k = key.clone();
        let k2 = key.clone();
        let row_of = |icon_name: &str, title: &str, sub: &str| kit::line(title, sub).left(icon(icon_name, 23.)).right(kit::chev(&t)).strong().node(&t);
        let rows = [
            row_of("command", "Commands", "Compact, review, doctor and more").go(Route::Commands(key.clone())),
            row_of("book", "Skills", &skill_words).go(Route::Skills),
            row_of("at", "Mention", "A file, a teammate or a server").does(move |cx| {
                let d = cx.draft(&k);
                if !d.text.is_empty() && !d.text.ends_with(char::is_whitespace) {
                    d.text.push(' ');
                }
                d.text.push('@');
                cx.back();
                compose::added(cx, &k);
            }),
            row_of("agent", "Start a Flock", "Several models on one goal").go(Route::Flock(None)),
            kit::line("Plan first", "Vouy shows a plan before it starts")
                .left(icon("task", 23.))
                .right(kit::tog(&t, plan).say("Plan first").switched(move |_: &mut Attach, cx, on| cx.draft(&k2).plan = on))
                .strong()
                .node(&t),
        ];
        kit::sheet(cx, "", None, std::iter::once(tiles).chain(rows))
    }
}

pub struct Add {
    pub key: String,
    pub wants: bool,
}

impl Screen for Add {
    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if !self.wants {
            return;
        }
        if let Event::Files { files } = event {
            self.wants = false;
            let list = &mut cx.draft(&self.key).files;
            for f in files {
                list.push(crate::app::Attached { name: f.name.clone(), mime: f.mime.clone(), path: f.path.clone().into(), size: f.size });
            }
            if !files.is_empty() {
                cx.close_over();
                compose::added(cx, &self.key);
            }
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let row_of = |i: &str, title: &str, sub: &str| kit::line(title, sub).left(icon(i, 23.)).strong().node(&t);
        let rows = [
            row_of("download", "From this iPhone", "Files and iCloud Drive").tap(|s: &mut Add, cx| {
                s.wants = true;
                cx.cmd(Cmd::Pick { source: Source::Files, many: true });
            }),
            row_of("folder", "From a project", "A file on your server").tap(|s: &mut Add, cx| {
                let key = s.key.clone();
                cx.present(Browse::new(key), How::Sheet);
            }),
            row_of("st-doc", "A page", "A note or table Vouy wrote").tap(|s: &mut Add, cx| {
                let key = s.key.clone();
                cx.present(PagePick { key }, How::Sheet);
            }),
            row_of("copy", "Paste", "What you copied last").tap(|s: &mut Add, cx| {
                s.wants = true;
                cx.cmd(Cmd::Pick { source: Source::Paste, many: true });
            }),
        ];
        kit::sheet(cx, "Add a file", None, rows)
    }
}

pub struct Model {
    pub key: String,
    pub again: bool,
}

fn icon_of(name: &str) -> &str {
    match name {
        "chatgpt" | "codex" => "openai",
        other => other,
    }
}

impl Model {
    fn change_task(cx: &mut Cx, key: &str) {
        let Some(task) = cx.task(key) else { return };
        let d = cx.draft(key).clone();
        let models = cx.get::<Models>("accounts.models", json!({})).data;
        for p in super::send::picks(&task.view(0).options, &d, models.as_deref()) {
            cx.wait(task.clone().set_option(p.option, p.value), |_: &mut Model, cx, got| {
                if let Err(why) = got {
                    cx.sorry(why.to_string());
                }
            });
        }
    }

    fn retry(cx: &mut Cx, key: &str) {
        let Some(task) = cx.task(key) else { return cx.back() };
        let d = cx.draft(key).clone();
        let models = cx.get::<Models>("accounts.models", json!({})).data;
        let v = task.view(0);
        let Some(said) = super::slash::last_said(&v.changed, &v.order) else { return cx.back() };
        let Some(o) = v.options.iter().find(|o| o.category == "model") else { return cx.sorry("This task can't change its model.") };
        let Some(value) = super::send::model_value(o, &d, models.as_deref()) else { return cx.sorry("This task can't use that model.") };
        if value == o.current {
            task.send(said, vec![]);
            return cx.back();
        }
        cx.wait(task.clone().set_option(o.id.clone(), value), move |_: &mut Model, cx, got| match got {
            Ok(()) => {
                task.clone().send(said.clone(), vec![]);
                cx.back();
            }
            Err(why) => cx.sorry(why.to_string()),
        });
    }
}

impl Screen for Model {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let key = self.key.clone();
        let again = self.again;
        let got = cx.get::<Models>("accounts.models", json!({}));
        let Some(m) = got.data.clone() else {
            let body = if got.busy { kit::loading(&t) } else { kit::retry(&t, got.error.as_deref().unwrap_or("No models"), "accounts") };
            return kit::sheet(cx, "Model", None, [body]);
        };
        if m.models.is_empty() {
            return kit::sheet(cx, "Model", None, [kit::empty(&t, Mood::Idle, "No models yet", "Add an AI account in Settings.").pb(20.)]);
        }
        let d = cx.draft(&key).clone();
        let picked = m.picked(&d).cloned().unwrap_or_default();
        let mut kids: Vec<Node> = m
            .models
            .iter()
            .map(|x| {
                let on = model_id(x) == model_id(&picked);
                let (k, id, account) = (key.clone(), model_id(x), x.account.clone());
                let face = center().w(24.).shrink0().child(kit::brand(icon_of(&x.icon), 22.).color(t.text));
                let mut l = kit::line(x.name.clone(), x.sub.clone()).left(face).strong();
                if on {
                    l = l.right(icon("check", 21.).color(t.info));
                }
                l.node(&t).key(model_id(x)).picked(on).does(move |cx| {
                    let (k, id) = (k.clone(), id.clone());
                    crate::screens::home::before_sending(cx, &account, move |cx| {
                        set_pick(cx.draft(&k), "model", &id);
                        if again {
                            Model::retry(cx, &k);
                        } else {
                            Model::change_task(cx, &k);
                        }
                    });
                })
            })
            .collect();
        let efforts = picked.efforts.clone();
        let fast = compose::pick(&d, "fast").map_or(m.fast, |v| v == "true");
        let mut lower = col().px(18.);
        if !efforts.is_empty() {
            let now = m.effort(&d);
            let at = efforts.iter().position(|e| *e == now).unwrap_or(efforts.len() / 2);
            lower = lower.child(text("Effort").font(17., 23.).weight(500)).child(slider(cx, &key, &efforts, at, &m));
        }
        let k = key.clone();
        lower = lower.child(
            row()
                .between()
                .min_h(60.)
                .mt(8.)
                .child(col().child(text("Fast mode").font(17., 23.).weight(500)).child(text("Quicker answers, costs more").font(15., 20.).color(t.muted)))
                .child(kit::tog(&t, fast).say("Fast mode").switched(move |_: &mut Model, cx, on| {
                    set_pick(cx.draft(&k), "fast", if on { "true" } else { "false" });
                    Model::change_task(cx, &k);
                })),
        );
        kids.push(div().h(1.).pad(0., 0., 0., 0.).mx(18.).mt(8.).mb(16.).bg(if t.dark { white(0.12) } else { t.line }));
        kids.push(lower);
        kit::sheet(cx, "Model", None, kids)
    }
}

fn slider(cx: &Cx, key: &str, efforts: &[String], at: usize, m: &Models) -> Node {
    let t = cx.t;
    let w = cx.room.w - 2. * kit::sheet_side(cx) - 36.;
    let n = efforts.len().max(2);
    let x = |i: usize| 18. + i as f32 * (w - 36.) / (n - 1) as f32;
    let track = if t.dark { white(0.1) } else { black(0.06) };
    let mut bar = div().h(36.).mt(12.).mb(8.).round(18.).bg(track).child(div().abs().left(0.).top(0.).bottom(0.).w(x(at) + 19.).round(18.).bg(t.info));
    for i in 0..efforts.len() {
        bar = bar.child(div().abs().left(x(i) - 3.).top(15.).size(6.).round(3.).bg(white(0.5)));
    }
    bar = bar.child(div().abs().left(x(at) - 14.).top(3.).size(30.).round(15.).bg(white(1.)).shadow(0., 1., 3., 0., black(0.2)));
    let mut labels = div().h(18.);
    for (i, e) in efforts.iter().enumerate() {
        let (k, value) = (key.to_string(), e.clone());
        let on = i == at;
        bar = bar.child(div().abs().left(x(i) - 24.).top(0.).wh(48., 36.).say(m.label(e)).picked(on).does(move |cx| {
            set_pick(cx.draft(&k), "effort", &value);
            Model::change_task(cx, &k);
        }));
        labels = labels.child(
            text(m.label(e))
                .abs()
                .left(x(i) - 40.)
                .w(80.)
                .text_center()
                .font(13., 18.)
                .weight(if on { 500 } else { 400 })
                .color(if on { t.text } else { t.muted }),
        );
    }
    col().child(bar).child(labels)
}

pub struct Commands {
    pub key: String,
}

impl Screen for Commands {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let (all, busy, error) = super::slash::listed(cx, &self.key);
        if all.is_empty() {
            let body = if busy { kit::loading(&t) } else { kit::empty(&t, Mood::Idle, "No commands", error.as_deref().unwrap_or("")).pb(20.) };
            return kit::sheet(cx, "Commands", None, [body]);
        }
        let rows: Vec<Node> = all
            .into_iter()
            .map(|(name, about)| {
                let (k, n) = (self.key.clone(), name.clone());
                compose::shelf_row(&t, false, None, &format!("/{name}"), &about).mx(6.).key(&name).does(move |cx| {
                    cx.close_over();
                    compose::use_command(cx, &k, &n);
                })
            })
            .collect();
        let list = scroll().max_h((cx.room.h * 0.6).max(260.)).child(col().kids(rows));
        kit::sheet(cx, "Commands", None, [list])
    }
}
