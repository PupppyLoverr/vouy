use super::live::{self, Voice};
use crate::app::{App, Cmd, Cx, DARK, Screen};
use crate::kit;
use crate::ui::{Node, Role, act, center, col, div, icon, row, text, white};

pub const VOICES: [(&str, &str); 4] = [("Reed", "Low, takes its time"), ("Isla", "Bright and quick"), ("Marlow", "Warm, a little dry"), ("June", "Soft, good at night")];
const SPEEDS: [&str; 3] = ["Slow", "Normal", "Fast"];

pub struct Pick;

impl Screen for Pick {
    fn dark(&self, _: &App) -> bool {
        true
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = DARK;
        let set = cx.parts.get::<Voice>().clone();
        let done = center().h(40.).px(16.).round(20.).bg(white(0.14)).role(Role::Button).child(text("Done").font(16., 24.).weight(600)).does(|cx| cx.back());
        let head = row().pad(14., 18., 8., 18.).child(text("Voice").font(20., 27.).weight(600).track(-0.3).flex1().role(Role::Header)).child(done);
        let mut kids = vec![head];
        for (name, about) in VOICES {
            let on = set.voice == name;
            kids.push(
                row()
                    .gap(12.)
                    .h(54.)
                    .px(18.)
                    .text_size(17.)
                    .role(Role::Button)
                    .picked(on)
                    .child(text(name).weight(500).track(0.).w(84.).shrink0())
                    .child(text(about).text_size(16.).track(0.).color(t.muted).one_line().flex1())
                    .when(on, |n| n.child(icon("check", 21.).color(t.info).mr(-3.)))
                    .does(move |cx| {
                        cx.parts.set::<Voice>(|v| v.voice = name.into());
                        let rate = live::RATES[cx.parts.get::<Voice>().speed.min(2)];
                        cx.cmd(Cmd::Hush);
                        cx.cmd(Cmd::Speak { text: format!("Hi, I'm {name}."), voice: name.to_lowercase(), rate });
                    }),
            );
        }
        kids.push(div().h(1.).my(8.).mx(18.).bg(t.line));
        let speeds: Vec<Node> = SPEEDS
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let on = set.speed == i;
                center()
                    .h(38.)
                    .px(15.)
                    .round(19.)
                    .role(Role::Tab)
                    .picked(on)
                    .when(on, |n| n.bg(white(0.18)))
                    .child(text(*s).font(15., 20.).weight(500).track(0.).color(if on { t.text } else { t.muted }))
                    .does(move |cx| cx.parts.set::<Voice>(|v| v.speed = i))
            })
            .collect();
        let line = |words: &str| row().min_h(54.).px(18.).text_size(17.).child(text(words.to_string()).flex1().one_line());
        kids.push(line("Speed").child(row().p(4.).round(23.).bg(white(0.09)).kids(speeds)));
        let sound = if set.speaker { "Speaker" } else { "Phone" };
        kids.push(
            line("Sound")
                .role(Role::Button)
                .child(row().text_size(16.).color(t.muted).child(text(sound).mr(6.)).child(kit::chev(&t)))
                .does(|cx| {
                    cx.parts.set::<Voice>(|v| v.speaker = !v.speaker);
                    let speaker = cx.parts.get::<Voice>().speaker;
                    if live::on() {
                        cx.cmd(Cmd::Call { on: true, speaker });
                    }
                }),
        );
        kids.push(line("Stop when I talk over it").child(kit::tog(&t, set.interrupt).say("Stop when I talk over it").switched(|_: &mut Pick, cx, on| {
            cx.parts.set::<Voice>(|v| v.interrupt = on);
            if let Some(l) = live::live().as_mut() {
                l.call.interrupt = on;
            }
        })));
        let panel = kit::thick(col().abs().left(kit::sheet_side(cx)).right(kit::sheet_side(cx)).bottom(8.).pb(12.).clip(), &t, 34.).key("panel").flag(act::PANEL).kids(kids);
        div().color(t.text).child(kit::scrim(0., 0.)).child(panel)
    }
}
