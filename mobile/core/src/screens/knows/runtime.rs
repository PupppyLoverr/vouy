use serde_json::{Value, json};

use super::data::{Choice, Info, Logs, Prefs, Program, Programs};
use super::sheets::{Choose, Confirm, words_page};
use super::{label, small};
use crate::app::{Cx, How, Screen, Theme};
use crate::kit::{self, Tab};
use crate::ui::{Node, Role, col, row, text};

#[derive(Default)]
pub struct Runtime {
    updating: bool,
    updated: Option<String>,
}

fn choices(list: &[Choice]) -> Vec<(String, String, String)> {
    list.iter().map(|c| (c.id.clone(), c.title.clone(), c.about.clone())).collect()
}

fn set(cx: &mut Cx, key: &str, value: Value, title: Option<(&str, String)>) {
    let (k, v) = (key.to_string(), value.clone());
    cx.guess("prefs.get", &json!({}), |p| {
        p[&k] = v;
        if let Some((field, words)) = title {
            p[field] = json!(words);
        }
    });
    cx.save("prefs.set", json!({"key": key, "value": value}));
}

fn pick(cx: &mut Cx, head: &str, key: &'static str, items: Vec<(String, String, String)>, on: &str, number: bool) {
    let all = items.clone();
    cx.present(
        Choose::new(head, items, on, move |cx, id| {
            let title = all.iter().find(|i| i.0 == id).map(|i| i.1.clone()).unwrap_or_default();
            let value = if number { id.parse::<u64>().map_or(json!(id), |n| json!(n)) } else { json!(id) };
            let field = match key {
                "ask_before" => Some(("ask_before_title", title)),
                "effort" => Some(("effort_title", title)),
                "picture" => Some(("picture_title", title)),
                "speech" => Some(("speech_title", title)),
                _ => None,
            };
            set(cx, key, value, field);
        }),
        How::Sheet,
    );
}

const ADMIN: &str = "Only an admin can change this.";

fn admin(n: Node, can: bool, f: impl Fn(&mut Cx) + Send + Sync + 'static) -> Node {
    if can { n.does(f) } else { n.does(|cx| cx.toast(ADMIN)) }
}

fn program_words(cx: &Cx, p: &Program) -> String {
    let mut bits = Vec::new();
    if let Some(project) = &p.project {
        bits.push(project.clone());
    }
    match p.ports.as_slice() {
        [] => {}
        [one] => bits.push(format!("port {one}")),
        many => bits.push(format!("ports {}", many.iter().map(u32::to_string).collect::<Vec<_>>().join(", "))),
    }
    if p.since > 0 {
        bits.push(format!("since {}", kit::when(cx, p.since)));
    }
    bits.join(", ")
}

impl Runtime {
    fn update(&mut self, cx: &mut Cx) {
        self.updating = true;
        cx.post("machine.update", json!({}), |s: &mut Runtime, cx, got| {
            s.updating = false;
            match got {
                Ok(v) if v["status"] == "up_to_date" => s.updated = Some("Vouy is up to date.".into()),
                Ok(v) => {
                    let (from, to) = (v["from"].as_str().unwrap_or_default(), v["to"].as_str().unwrap_or_default());
                    s.updated = Some(format!("Updated to {to}. New tasks use it now. Tasks that are running keep {from} until they start again."));
                    cx.forget("machine");
                }
                Err(why) => cx.sorry(why),
            }
        });
    }

    fn server(&self, cx: &mut Cx, t: &Theme) -> Vec<Node> {
        let got = cx.get::<Info>("machine.info", json!({"check": true}));
        let Some(i) = got.data else {
            return got.error.map(|e| vec![label(t, "This server", 26.), kit::note(t, e)]).unwrap_or_default();
        };
        let (sub, right): (String, Option<Node>) = if self.updating {
            ("Updating, this takes a minute".into(), Some(kit::spin(t)))
        } else if i.update_ready && i.can_update {
            (format!("{} is ready", i.latest.clone().unwrap_or_default()), Some(small(t, "Update").tap(|s: &mut Runtime, cx| s.update(cx))))
        } else if i.update_ready {
            (format!("{} is ready", i.latest.clone().unwrap_or_default()), None)
        } else {
            ("Up to date".into(), None)
        };
        let title = format!("Vouy {}", i.version);
        let mut line = kit::line(title, sub);
        if let Some(r) = right {
            line = line.right(r);
        }
        let mut rows = vec![line.node(t)];
        if i.admin {
            rows.push(kit::line("Server log", "").node(t).role(Role::Button).say("Server log").does(|cx| cx.present(LogPage { pid: None, command: "Server log".into() }, How::Push)));
        }
        let mut out = vec![label(t, if i.name.is_empty() { "This server".to_string() } else { i.name.clone() }, 26.), kit::grp(t, rows).mt(6.)];
        if let Some(done) = &self.updated {
            out.push(kit::note(t, done.clone()));
        } else if i.update_ready && !i.can_update {
            out.push(kit::note(t, i.how.clone().unwrap_or_default()));
        } else if i.update_ready {
            out.push(kit::note(t, "Tasks that are running keep the old version until they start again."));
        }
        out
    }

    fn programs(&self, cx: &mut Cx, t: &Theme) -> Vec<Node> {
        let got = cx.get::<Programs>("machine.programs", json!({}));
        let Some(all) = got.data else {
            return Vec::new();
        };
        let mut out = vec![label(t, "Programs", 26.)];
        if all.items.is_empty() {
            out.push(kit::note(t, "No programs are running."));
            return out;
        }
        let rows: Vec<Node> = all
            .items
            .iter()
            .map(|p| {
                let (pid, command) = (p.pid, p.command.clone());
                let stop = small(t, "Stop").say(format!("Stop {}", p.command)).does(move |cx| {
                    let c = command.clone();
                    cx.present(
                        Confirm::new(&format!("Stop {c}?"), "The program stops at once. A task that needs it can start it again.", "Stop", move |cx| {
                            cx.guess("machine.programs", &json!({}), |v| {
                                if let Some(items) = v["items"].as_array_mut() {
                                    items.retain(|x| x["pid"].as_i64() != Some(pid));
                                }
                            });
                            cx.save("machine.program_stop", json!({"pid": pid}));
                        }),
                        How::Sheet,
                    );
                });
                let open = (p.pid, p.command.clone());
                kit::line(p.command.clone(), program_words(cx, p))
                    .right(stop)
                    .node(t)
                    .key(p.pid)
                    .role(Role::Button)
                    .say(p.command.clone())
                    .does(move |cx| cx.present(LogPage { pid: Some(open.0), command: open.1.clone() }, How::Push))
            })
            .collect();
        out.push(kit::grp(t, rows).mt(6.));
        out
    }
}

impl Screen for Runtime {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got = cx.get::<Prefs>("prefs.get", json!({}));
        let mut kids = vec![super::heading("How Vouy works")];
        match super::state(&t, &got, "prefs") {
            Some(n) => kids.push(n),
            None => {
                let p = got.data.unwrap_or_default();
                let can = p.can_set;
                let most = (cx.room.w.min(kit::READ) - 200.).max(80.);
                let value = |label: &str, v: &str| kit::line(label, "").right(row().shrink0().child(text(v.to_string()).one_line().max_w(most).mr(6.)).child(kit::chev(&t))).node(&t).role(Role::Button).say(label.to_string()).when(!can, |n| n.opacity(0.5));
                let (a, e, h) = (p.ask_before_choices.clone(), p.effort_choices.clone(), p.helpers_choices.clone());
                let (a_on, e_on, h_on) = (p.ask_before.clone(), p.effort.clone(), p.helpers.to_string());
                let first = kit::grp(
                    &t,
                    [
                        admin(value("Ask before", &p.ask_before_title), can, move |cx| pick(cx, "Ask before", "ask_before", choices(&a), &a_on, false)),
                        admin(value("Usual effort", &p.effort_title), can, move |cx| pick(cx, "Usual effort", "effort", choices(&e), &e_on, false)),
                        admin(value("Helpers at once", &p.helpers.to_string()), can, move |cx| {
                            let items = h.iter().map(|n| (n.to_string(), n.to_string(), String::new())).collect();
                            pick(cx, "Helpers at once", "helpers", items, &h_on, true);
                        }),
                    ],
                );
                let switch = |on: bool, label: &str, key: &'static str| {
                    kit::tog(&t, on).say(label.to_string()).when(!can, |n| n.opacity(0.5)).switched(move |_: &mut Runtime, cx, on| {
                        if can {
                            set(cx, key, json!(on), None)
                        } else {
                            cx.forget("prefs");
                            cx.toast(ADMIN)
                        }
                    })
                };
                let sc = p.shorten_choices.clone();
                let at = p.shorten_at.to_string();
                let shorten = kit::tog(&t, true).say("Shorten long chats").switched(move |_: &mut Runtime, cx, _on| {
                    cx.toast("Vouy always shortens long chats. You can choose when.");
                });
                let second = kit::grp(
                    &t,
                    [
                        kit::line("Keep going until it's done", "").right(switch(p.keep_going, "Keep going", "keep_going")).node(&t),
                        admin(kit::line("Shorten long chats", format!("When a chat is {}% full", p.shorten_at)).right(shorten).node(&t).role(Role::Button).say("When to shorten"), can, move |cx| {
                            let items = sc.iter().map(|n| (n.to_string(), format!("When a chat is {n}% full"), String::new())).collect();
                            pick(cx, "Shorten long chats", "shorten_at", items, &at, true);
                        }),
                        kit::line("Ask several models", "Combines the best of each answer").right(switch(p.several, "Several models", "several")).node(&t),
                        kit::line("Use the mouse and keyboard", "").right(switch(p.computer, "Use the mouse and keyboard", "computer")).node(&t),
                    ],
                )
                .mt(14.);
                let (pc, sp) = (p.picture_choices.clone(), p.speech_choices.clone());
                let (p_on, s_on) = (p.picture.clone(), p.speech.clone());
                let third = kit::grp(
                    &t,
                    [
                        admin(value("Picture model", &p.picture_title), can, move |cx| pick(cx, "Picture model", "picture", choices(&pc), &p_on, false)),
                        admin(value("Speech model", &p.speech_title), can, move |cx| pick(cx, "Speech model", "speech", choices(&sp), &s_on, false)),
                    ],
                )
                .mt(14.);
                kids.extend([first, second, third]);
                if !can {
                    kids.push(kit::note(&t, ADMIN));
                }
            }
        }
        kids.extend(self.server(cx, &t));
        kids.extend(self.programs(cx, &t));
        let list = kit::list(cx, "", 140., [col().kids(kids)]);
        kit::page(cx, list, [kit::top(cx, kit::back(&t), "", "", None), kit::tabs_only(cx, Tab::More)])
    }
}

pub struct LogPage {
    pid: Option<i64>,
    command: String,
}

impl Screen for LogPage {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let ask = match self.pid {
            Some(pid) => json!({"pid": pid}),
            None => json!({"server": true}),
        };
        let got = cx.get::<Logs>("machine.logs", ask);
        let body = match super::state(&t, &got, "machine") {
            Some(n) => n,
            None => {
                let l = got.data.unwrap_or_default();
                let words = if l.text.trim().is_empty() { "Nothing printed yet.".to_string() } else { l.text.clone() };
                words_page(cx, &self.command, if l.cut { "The last part of what it printed" } else { "What it printed" }, &words, true)
            }
        };
        let Some(pid) = self.pid else {
            return kit::page(cx, kit::list(cx, "", 120., [body]), [kit::top(cx, kit::back(&t), "", "", None)]);
        };
        let c = self.command.clone();
        let stop = kit::circ(&t, "stop", "Stop").does(move |cx| {
            let c = c.clone();
            cx.present(
                Confirm::new(&format!("Stop {c}?"), "The program stops at once.", "Stop", move |cx| {
                    cx.save("machine.program_stop", json!({"pid": pid}));
                    cx.under(|_: &mut LogPage, cx| cx.back());
                }),
                How::Sheet,
            );
        });
        kit::page(cx, kit::list(cx, "", 120., [body]), [kit::top(cx, kit::back(&t), "", "", Some(stop))])
    }
}
