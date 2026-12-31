use serde_json::json;

use super::sheets::{confirm, words};
use super::{nav, page, red};
use crate::app::{Asked, Cmd, Cx, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, col, image, row, text};

pub const VERSION: &str = "1.0";

const NEWS: &str = "https://github.com/mohameodo/vouy/releases/latest";
const HELP: &str = "https://github.com/mohameodo/vouy";
const REPORT: &str = "https://github.com/mohameodo/vouy/issues/new/choose";

const TERMS: [&str; 4] = [
    "Vouy runs on your own server. Your chats, files and keys stay there and on this phone.",
    "Vouy sends nothing to us. There is no tracking and no analytics.",
    "The AI services you connect see what you send them, under their own terms.",
    "Notifications pass through Apple. Their text is sealed so only this phone can read it.",
];

const LICENCES: [&str; 4] = [
    "Vouy is open source under the MIT licence.",
    "It is built with Rust, Tokio, Serde, Tungstenite, Rustls and UniFFI, each under MIT or Apache 2.0.",
    "Icons come from Lucide under the ISC licence, and brand marks belong to their owners.",
    "The Inter typeface is under the SIL Open Font Licence.",
];

pub struct About;

fn link(cx: &mut Cx, url: &str) {
    cx.cmd(Cmd::Visit { url: url.into() });
}

impl Screen for About {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let info: Asked<super::servers::Info> = cx.get("machine.info", json!({}));
        let top = col()
            .items_center()
            .pt(8.)
            .child(image("asset:icon").size(92.).round(22.))
            .child(text(format!("Vouy {VERSION}")).font(22., 28.).weight(600).track(-0.4).mt(14.))
            .child(text("Made by Woozlit").font(15., 20.).color(t.muted).mb(20.));
        let server = match info.data.as_deref() {
            Some(i) => {
                let name = if i.name.is_empty() { "Server".to_string() } else { i.name.clone() };
                let sub = match (&i.latest, i.update_ready) {
                    (Some(l), true) => format!("Vouy {}, {l} is ready", i.version),
                    _ => format!("Vouy {}", i.version),
                };
                let right: Node = if i.update_ready && i.can_update && i.admin {
                    kit::bt(&t, "Update", Look::Fill).h(34.).px(14.).does(|cx| {
                        confirm(cx, "Update the server?", "Tasks pause for a moment while it restarts.", "Update", |cx| {
                            super::ask(cx, "machine.update", json!({}), |app, got| match got {
                                Ok(_) => app.toast("Updating. It will be back in a minute."),
                                Err(why) => app.sorry(why),
                            });
                        });
                    })
                } else {
                    kit::chev(&t)
                };
                let how = i.how.clone();
                let mut l = kit::line(name, sub).right(right);
                l.high = 64.;
                l.node(&t).does(move |cx| {
                    if let Some(h) = &how {
                        words(cx, "Update the server", &[h]);
                    }
                })
            }
            None => kit::line("Server", if info.busy { "Checking" } else { "Not connected" }).node(&t),
        };
        let first = kit::grp(&t, [nav(&t, "What's new", "").does(|cx| link(cx, NEWS)), server]);
        let second = kit::grp(
            &t,
            [
                nav(&t, "Help", "").does(|cx| link(cx, HELP)),
                nav(&t, "Report a problem", "").does(|cx| link(cx, REPORT)),
                nav(&t, "Terms and privacy", "").does(|cx| words(cx, "Terms and privacy", &TERMS)),
                nav(&t, "Licences", "").does(|cx| words(cx, "Licences", &LICENCES)),
            ],
        )
        .mt(14.);
        let third = kit::grp(
            &t,
            [red(&t, "Delete my data").does(|cx| {
                confirm(
                    cx,
                    "Delete your data?",
                    "Everything Vouy keeps on this phone is removed. To remove your data from a server, delete it there.",
                    "Delete",
                    |cx| super::guard::wipe(cx),
                );
            })],
        )
        .mt(14.);
        let foot = row().middle().pt(18.).child(text("No tracking. No analytics.").font(14., 20.).color(t.muted));
        page(cx, kit::back(&t), "About", None, vec![top, first, second, third, foot])
    }
}
