use serde_json::json;

use super::sheets::{confirm, words};
use super::{nav, page};
use crate::app::{Asked, Cmd, Cx, How, Route, Screen};
use crate::kit::{self, Look};
use crate::ui::{Node, Role, center, col, div, image, row, scroll, text};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
    "The Geist and Geist Mono typefaces are under the SIL Open Font Licence.",
];

pub struct About;

fn link(cx: &mut Cx, url: &str) {
    cx.cmd(Cmd::Visit { url: url.into() });
}

struct Terms;

impl Screen for Terms {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let body = col().gap(12.).px(18.).kids(TERMS.iter().map(|l| text(*l).font(16., 23.).color(t.soft).can_pick()));
        let delete = row().px(18.).pt(20.).child(kit::bt(&t, "Delete my data", Look::Bad).does(|cx| {
            confirm(
                cx,
                "Delete your data?",
                "Everything Vouy keeps on this phone is removed. To remove your data from a server, delete it there.",
                "Delete",
                |cx| super::guard::wipe(cx),
            );
        }));
        kit::sheet(cx, "Terms and privacy", None, [scroll().max_h((cx.room.h * 0.62).max(240.)).child(col().child(body).child(delete))])
    }
}

impl Screen for About {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let info: Asked<super::servers::Info> = cx.get("machine.info", json!({}));
        let top = col()
            .items_center()
            .pt(10.)
            .child(image("asset:icon").size(92.).round(22.))
            .child(text(format!("Vouy {VERSION}")).font(22., 28.).weight(600).mt(14.))
            .child(text("Made by Woozlit").font(15., 24.).color(t.muted).mb(20.));
        let server = match info.data.as_deref() {
            Some(i) => {
                let name = if i.name.is_empty() { "Server".to_string() } else { i.name.clone() };
                let sub = match (&i.latest, i.update_ready) {
                    (Some(l), true) => format!("Vouy {l} is ready"),
                    _ if i.version.is_empty() => "Connected".into(),
                    _ => format!("Vouy {}", i.version),
                };
                let right: Node = if i.update_ready && i.can_update {
                    center().h(36.).px(16.).round(18.).bg(t.fill2).role(Role::Button).child(text("Update").font(15., 20.).weight(500).color(t.text)).does(
                        |cx| {
                            confirm(cx, "Update the server?", "Tasks pause for a moment while it restarts.", "Update", |cx| {
                                super::ask(cx, "machine.update", json!({}), |app, got| match got {
                                    Ok(v) if v["status"] == "up_to_date" => app.toast("It already has the newest Vouy."),
                                    Ok(v) => app.toast(format!(
                                        "Updated to Vouy {}. Running tasks keep the old one until they start again.",
                                        v["to"].as_str().unwrap_or_default()
                                    )),
                                    Err(why) => app.sorry(why),
                                });
                            });
                        },
                    )
                } else {
                    div()
                };
                let how = i.how.clone().filter(|_| i.update_ready && !i.can_update);
                kit::line(name, sub).right(right).node(&t).does(move |cx| match &how {
                    Some(h) => words(cx, "Update the server", &[h]),
                    None => {
                        let id = cx.here();
                        cx.open(Route::Server(id));
                    }
                })
            }
            None => {
                let sub = match (&info.error, info.busy) {
                    (_, true) => "Checking".to_string(),
                    (Some(why), false) => why.clone(),
                    (None, false) => "Not connected".into(),
                };
                kit::line("Server", sub).node(&t).does(|cx| cx.forget("machine"))
            }
        };
        let first = kit::grp(&t, [nav(&t, "What's new", "").does(|cx| link(cx, NEWS)), server]);
        let second = kit::grp(
            &t,
            [
                nav(&t, "Help", "").does(|cx| link(cx, HELP)),
                nav(&t, "Report a problem", "").does(|cx| link(cx, REPORT)),
                nav(&t, "Terms and privacy", "").does(|cx| cx.present(Terms, How::Sheet)),
                nav(&t, "Open source licences", "").does(|cx| words(cx, "Open source licences", &LICENCES)),
            ],
        )
        .mt(14.);
        page(cx, kit::back(&t), "About", None, vec![top, first, second])
    }
}
