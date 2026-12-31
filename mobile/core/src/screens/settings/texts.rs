use serde_json::{Value, json};

use super::main::{Bridge, Bridges};
use super::sheets::{Save, Typed, choose, confirm, words};
use super::{head, nav, page, quiet, sw};
use crate::app::{App, Asked, Cx, Screen};
use crate::kit;
use crate::ui::{Node, center, icon};

pub struct Texts;

const COMMANDS: [(&str, &str); 3] = [("never", "Never"), ("checked", "After a yes"), ("always", "Always")];

fn guess_bridge(cx: &mut Cx, id: &str, on: bool) {
    let id = id.to_string();
    cx.guess("texts.get", &json!({}), move |v| {
        if let Some(b) = v["bridges"].as_array_mut().and_then(|l| l.iter_mut().find(|b| b["id"] == id.as_str())) {
            b["on"] = json!(on);
        }
    });
}

fn paired(cx: &mut App, got: &Value, bot: &str) {
    let bot = got["bot"].as_str().unwrap_or(bot);
    if let Some(code) = got["code"].as_str() {
        let line = format!("Send /start {code} to @{bot} in Telegram. The first account that does may use the bot.");
        words(cx, "Pair Telegram", &[&line]);
    }
}

fn telegram(cx: &mut Cx, b: &Bridge, on: bool) {
    if !on {
        guess_bridge(cx, "telegram", false);
        cx.save("texts.telegram_off", json!({}));
        return;
    }
    if b.bot.is_none() {
        Typed::new("Telegram bot", "", "123456:ABC...", |_cx, token| {
            if token.is_empty() {
                return Save::Wrong("Paste the token @BotFather gave you.".into());
            }
            Save::Post("texts.telegram_on", json!({"token": token}))
        })
        .note("Make a bot with @BotFather in Telegram, then paste its token here.")
        .word("Turn on")
        .secure()
        .then(|cx, got| paired(cx, got, "your bot"))
        .open(cx);
        return;
    }
    let bot = b.bot.clone().unwrap_or_default();
    guess_bridge(cx, "telegram", true);
    cx.post("texts.telegram_on", json!({}), move |_: &mut Texts, cx, got| match got {
        Ok(v) => paired(cx, &v, &bot),
        Err(why) => cx.sorry(why),
    });
}

fn switch(cx: &mut Cx, b: &Bridge, on: bool) {
    if b.id == "telegram" && (b.ready || !on) {
        telegram(cx, b, on);
        return;
    }
    if on {
        let op = if b.id == "imessage" { "texts.imessage_on" } else { "texts.email_on" };
        let why = b.why.clone().unwrap_or_else(|| "This server can't use it.".into());
        let name = b.name.clone();
        cx.post(op, json!({}), move |_: &mut Texts, cx, got| {
            if let Err(e) = got {
                words(cx, &name, &[if e.is_empty() { &why } else { &e }]);
            }
        });
        return;
    }
    words(cx, &b.name, &["Turn this off in the Vouy app on your Mac."]);
}

fn more(cx: &mut Cx, b: &Bridge, all: &Bridges) {
    if b.id != "telegram" || !b.on {
        let line = b.why.clone().unwrap_or_else(|| b.sub.clone());
        words(cx, &b.name, &[&line]);
        return;
    }
    let mut items = vec![("pair".to_string(), "Let one more account in".to_string())];
    if b.senders > 0 {
        items.push(("clear".into(), "Let nobody in until you pair again".into()));
    }
    items.push(("token".into(), "Use another bot".into()));
    if all.projects.len() > 1 {
        items.push(("project".into(), format!("Start tasks in {}", all.project)));
    }
    let (projects, project, bot) = (all.projects.clone(), all.project.clone(), b.bot.clone().unwrap_or_default());
    let head = b.bot.as_ref().map_or_else(|| "Telegram".to_string(), |bot| format!("@{bot}"));
    choose(cx, &head, items, "", move |cx, id| match id {
        "pair" => {
            let bot = bot.clone();
            super::ask(cx, "texts.pair", json!({}), move |cx, got| match got {
                Ok(v) => paired(cx, &v, &bot),
                Err(why) => cx.sorry(why),
            });
        }
        "clear" => confirm(cx, "Let nobody in?", "Nobody can text the bot until you pair again.", "Clear", |cx| cx.save("texts.senders_clear", json!({}))),
        "project" => {
            let items = projects.iter().map(|p| (p.clone(), p.clone())).collect();
            choose(cx, "Start tasks in", items, &project, |cx, id| {
                let id2 = id.to_string();
                cx.guess("texts.get", &json!({}), move |v| v["project"] = json!(id2));
                cx.save("texts.use", json!({"project": id}));
            });
        }
        _ => telegram(cx, &Bridge { bot: None, ..Default::default() }, true),
    });
}

impl Screen for Texts {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got: Asked<Bridges> = cx.get("texts.get", json!({}));
        let intro = crate::ui::text("Send Vouy a task from another app.").font(16., 23.).color(t.muted).pad(4., 24., 16., 24.);
        let Some(d) = got.data.as_deref().cloned() else {
            return page(cx, kit::back(&t), "Text Vouy", None, vec![intro, quiet(cx, got.busy, got.error, "texts")]);
        };
        let rows: Vec<Node> = d
            .bridges
            .iter()
            .map(|b| {
                let face = match b.id.as_str() {
                    "telegram" => icon("brands/telegram", 25.),
                    "imessage" => icon("chat-active", 26.),
                    _ => icon("at", 25.),
                };
                let sub = match (&b.error, &b.code) {
                    (Some(e), _) if b.on => e.clone(),
                    (_, Some(code)) if b.on => format!("Send /start {code} to the bot"),
                    _ => b.sub.clone(),
                };
                let (b1, b2, all) = (b.clone(), b.clone(), d.clone());
                kit::line(b.name.clone(), sub)
                    .left(center().w(26.).shrink0().color(t.text).child(face))
                    .right(kit::tog(&t, b.on))
                    .node(&t)
                    .key(&b.id)
                    .say(b.name.clone())
                    .switched(move |_: &mut Texts, cx, on| switch(cx, &b1, on))
                    .does(move |cx| more(cx, &b2, &all))
            })
            .collect();
        let may = d.may.clone();
        let commands = if may.commands_label.is_empty() { super::parts::name_of(&COMMANDS, &may.commands) } else { may.commands_label.clone() };
        let pick = may.commands.clone();
        let set = |cx: &mut Cx, key: &str, value: Value| {
            let k = key.to_string();
            let v2 = value.clone();
            cx.guess("texts.get", &json!({}), move |v| v["may"][&k] = v2);
            cx.save("texts.may", json!({ key: value }));
        };
        let second = kit::grp(
            &t,
            [
                sw(&t, "Use any model", "", may.any_model).switched(move |_: &mut Texts, cx, on| set(cx, "any_model", json!(on))),
                sw(&t, "Change files", "", may.files).switched(move |_: &mut Texts, cx, on| set(cx, "files", json!(on))),
                nav(&t, "Run commands", &commands).does(move |cx| {
                    choose(cx, "Run commands", super::parts::choices(&COMMANDS), &pick, move |cx, id| {
                        let label = super::parts::name_of(&COMMANDS, id);
                        let id2 = id.to_string();
                        cx.guess("texts.get", &json!({}), move |v| {
                            v["may"]["commands"] = json!(id2);
                            v["may"]["commands_label"] = json!(label);
                        });
                        cx.save("texts.may", json!({"commands": id}));
                    });
                }),
            ],
        );
        page(cx, kit::back(&t), "Text Vouy", None, vec![intro, kit::grp(&t, rows), head(&t, "Messages may"), second])
    }
}
