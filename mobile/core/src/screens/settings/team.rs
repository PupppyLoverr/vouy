use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::json;

use super::main::{Me, avatar};
use super::sheets::{Save, Typed, choose, confirm};
use super::{letter, page, quiet, sw};
use crate::app::{App, Asked, Cmd, Cx, Event, How, Route, Screen, Source};
use crate::kit::{self, Look};
use crate::ui::{Keys, Mood, Node, Return, Role, Row, center, col, div, icon, input, one, row, text};

pub struct Profile;

const MOST: usize = 1_000_000;

fn picked(cx: &mut Cx, path: &str) {
    let Ok(bytes) = std::fs::read(path) else {
        cx.sorry("That picture could not be read.");
        return;
    };
    let bytes = if bytes.len() > MOST { crate::screens::home::tint::smaller(&bytes, 384).unwrap_or(bytes) } else { bytes };
    if bytes.len() > MOST {
        cx.sorry("Pick a picture under 1 MB.");
        return;
    }
    let kind = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { "png" } else { "jpeg" };
    let url = format!("data:image/{kind};base64,{}", STANDARD.encode(&bytes));
    let keep = url.clone();
    cx.guess("team.me", &json!({}), move |v| v["picture"] = json!(keep));
    cx.save("team.me_set", json!({"picture": url}));
}

fn edit(cx: &mut App, head: &str, now: &str, hint: &str, key: &'static str) {
    Typed::new(head, now, hint, move |_cx, words| {
        if key == "name" && words.is_empty() {
            return Save::Wrong("Type your name.".into());
        }
        Save::Post("team.me_set", json!({ key: words }))
    })
    .open(cx);
}

impl Screen for Profile {
    fn event(&mut self, cx: &mut Cx, event: &Event) {
        if let Event::Files { files } = event
            && let Some(f) = files.first()
        {
            let path = f.path.clone();
            picked(cx, &path);
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got: Asked<Me> = cx.get("team.me", json!({}));
        let Some(me) = got.data.as_deref().cloned() else {
            return page(cx, kit::back(&t), "You", None, vec![quiet(cx, got.busy, got.error, "team")]);
        };
        let has_picture = me.picture.is_some();
        let camera = center()
            .size(42.)
            .round(21.)
            .bg(t.bg)
            .child(center().size(36.).round(18.).bg(t.fill2).color(t.text).child(icon("camera", 20.)))
            .role(Role::Button)
            .say("Change picture")
            .does(move |cx| {
                if !has_picture {
                    cx.cmd(Cmd::Pick { source: Source::Photos, many: false });
                    return;
                }
                let items = vec![("pick".to_string(), "Choose a picture".to_string()), ("remove".into(), "Remove picture".into())];
                choose(cx, "Picture", items, "", |cx, id| {
                    if id == "remove" {
                        cx.guess("team.me", &json!({}), |v| v["picture"] = json!(null));
                        cx.save("team.me_set", json!({"picture": null}));
                    } else {
                        cx.cmd(Cmd::Pick { source: Source::Photos, many: false });
                    }
                });
            });
        let face = row().middle().pt(10.).pb(24.).child(div().size(96.).child(avatar(&me, 96., 38.)).child(div().abs().right(-8.).bottom(-8.).child(camera)));
        let (name, does) = (me.name.clone(), me.does.clone());
        let fields = kit::grp(
            &t,
            [
                super::nav(&t, "Name", &me.name).does(move |cx| edit(cx, "Name", &name, "Your name", "name")),
                super::nav(&t, "What you do", &me.does).does(move |cx| edit(cx, "What you do", &does, "Developer", "does")),
                sw(&t, "Use your name in replies", "", me.use_name).switched(|_: &mut Profile, cx, on| {
                    cx.guess("team.me", &json!({}), move |v| v["use_name"] = json!(on));
                    cx.save("team.me_set", json!({"use_name": on}));
                }),
            ],
        );
        let mut kids = vec![face, fields];
        match &me.team {
            Some(team) => {
                kids.push(super::head(&t, "Team"));
                kids.push(kit::grp(
                    &t,
                    [kit::line(team.clone(), me.signin.clone())
                        .left(super::ico(&t, "users", 22.))
                        .right(super::more(&t, &me.role_label))
                        .node(&t)
                        .role(Role::Button)
                        .go(Route::TeamAdmin)],
                ));
            }
            None => kids.push(kit::note(&t, &me.signin)),
        }
        page(cx, kit::back(&t), "You", None, kids)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Member {
    pub id: String,
    pub name: String,
    pub email: String,
    pub initial: String,
    pub color: String,
    pub role: String,
    pub state: String,
    pub you: bool,
    pub label: String,
    pub last_seen: i64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub on: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Team {
    pub org: bool,
    pub name: String,
    pub admin: bool,
    pub members: Vec<Member>,
    pub seats: u32,
    pub used: u32,
    pub left: u32,
    pub features: Vec<Feature>,
}

pub fn seen(now: i64, today: i64, day: i64, m: &Member) -> String {
    match m.state.as_str() {
        _ if m.you => "You".into(),
        "invited" => "Invited, not signed in yet".into(),
        "off" => "Turned off".into(),
        _ if m.last_seen <= 0 => "Not seen yet".into(),
        _ if now - m.last_seen < 600 => "Active now".into(),
        _ => match today - day {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            2..7 => "This week".into(),
            7..14 => "Last week".into(),
            _ => "A while ago".into(),
        },
    }
}

fn role_name(role: &str) -> &'static str {
    if role == "admin" { "Admin" } else { "Member" }
}

pub struct TeamAdmin;

fn leave(cx: &mut App, team: &str, last: bool) {
    if last {
        cx.sorry("You're the last admin. Make someone else an admin first.");
        return;
    }
    let server = cx.here();
    confirm(cx, &format!("Leave {team}?"), "You lose access to this server at once. Your tasks stay on it, so delete your data in Privacy and security first if you want them gone.", "Leave", move |cx| {
        let server = server.clone();
        super::ask_at(cx, &server.clone(), "team.leave", json!({}), move |app, got| match got {
            Ok(_) => {
                app.remove_server(&server);
                app.toast("You left the team");
            }
            Err(why) => app.sorry(why),
        });
    });
}

fn member_sheet(cx: &mut App, m: &Member) {
    let mut items = Vec::new();
    if m.role == "admin" {
        items.push(("member".to_string(), "Make a member".to_string()));
    } else {
        items.push(("admin".to_string(), "Make an admin".to_string()));
    }
    if m.state == "off" {
        items.push(("on".into(), "Turn on".into()));
    } else {
        items.push(("off".into(), "Turn off and sign out".into()));
    }
    items.push(("remove".into(), "Remove from the team".into()));
    let (id, name) = (m.id.clone(), m.name.clone());
    let now = cx.now();
    let when = seen(now, kit::date(cx, now).day, kit::date(cx, m.last_seen).day, m);
    let head = format!("{}, {}", m.name, when.to_lowercase());
    choose(cx, &head, items, "", move |cx, pick| {
        let id = id.clone();
        match pick {
            "admin" | "member" => cx.save("team.member", json!({"member": id, "role": pick})),
            "on" => cx.save("team.member", json!({"member": id, "on": true})),
            "off" => {
                confirm(cx, &format!("Turn off {name}?"), "They are signed out of every app at once.", "Turn off", move |cx| {
                    cx.save("team.member", json!({"member": id, "on": false}));
                });
            }
            _ => {
                confirm(cx, &format!("Remove {name}?"), "They lose access to this server. Their tasks stay.", "Remove", move |cx| {
                    let gone = id.clone();
                    cx.guess("team.get", &json!({}), move |v| {
                        if let Some(l) = v["members"].as_array_mut() {
                            l.retain(|m| m["id"] != gone.as_str());
                        }
                    });
                    cx.save("team.remove", json!({"member": id}));
                });
            }
        }
    });
}

impl Screen for TeamAdmin {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let got: Asked<Team> = cx.get("team.get", json!({}));
        let Some(d) = got.data.as_deref().cloned() else {
            return page(cx, kit::back(&t), "Team", None, vec![quiet(cx, got.busy, got.error, "team")]);
        };
        if !d.org {
            return page(cx, kit::back(&t), "Team", None, vec![kit::empty(&t, Mood::Idle, "No team on this server", "Only you use it, through its link.")]);
        }
        let admin = d.admin;
        let team = if d.name.is_empty() { "the team".to_string() } else { d.name.clone() };
        let last = d.members.iter().any(|m| m.you && m.role == "admin") && d.members.iter().filter(|m| m.role == "admin" && m.state != "off").count() <= 1;
        let most = super::room(cx);
        let mut rows: Vec<Row> = d
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let (m, team) = (m.clone(), team.clone());
                one(m.id.clone(), crate::ui::hash((&m.name, &m.label, &m.role, &m.color, &m.state, admin, &team, last)), move || {
                    let words = if m.label.is_empty() { role_name(&m.role).to_string() } else { m.label.clone() };
                    let open = admin || m.you;
                    let right = if open { super::cut(&t, &words, most) } else { text(words).one_line().max_w(most) };
                    let line = kit::line(m.name.clone(), "").left(letter(&m.name, &m.color, 36., 16.)).right(right).node(&t).say(m.name.clone());
                    let m2 = m.clone();
                    let team = team.clone();
                    let line = if m.you {
                        line.role(Role::Button).does(move |cx| {
                            let items = vec![("profile".to_string(), "Your profile".to_string()), ("leave".into(), format!("Leave {team}"))];
                            let team = team.clone();
                            choose(cx, &team.clone(), items, "", move |cx, pick| match pick {
                                "leave" => leave(cx, &team, last),
                                _ if cx.under::<Profile>(|_, _| {}) => cx.back(),
                                _ => cx.open(Route::Profile),
                            });
                        })
                    } else if open {
                        line.role(Role::Button).does(move |cx| member_sheet(cx, &m2))
                    } else {
                        line
                    };
                    super::lined(&t, i == 0, line)
                })
            })
            .collect();
        if d.admin {
            let left = d.left;
            let first = rows.is_empty();
            rows.push(one("invite", u64::from(left), move || {
                let seats = if left == 1 { "1 seat left".to_string() } else { format!("{left} seats left") };
                let line = kit::line("Invite someone", "")
                    .left(center().w(36.).shrink0().color(t.text).child(icon("plus", 24.)))
                    .right(super::cut(&t, &seats, most))
                    .node(&t)
                    .role(Role::Button)
                    .does(move |cx| {
                        if left == 0 {
                            cx.sorry("All seats are taken.");
                            return;
                        }
                        cx.present(Invite { email: String::new(), name: String::new(), admin: false, left, why: None, busy: false }, How::Sheet);
                    });
                super::lined(&t, first, line)
            }));
        }
        let mut kids = Vec::new();
        if rows.is_empty() {
            kids.push(kit::note(&t, "Nobody here yet."));
        } else {
            kids.push(super::long(&t, rows));
        }
        if d.admin {
            kids.push(super::head(&t, "Members may use"));
            kids.push(kit::grp(
                &t,
                d.features.iter().map(|f| {
                    let id = f.id.clone();
                    sw(&t, &f.name, "", f.on).key(&f.id).switched(move |_: &mut TeamAdmin, cx, on| {
                        let k = id.clone();
                        cx.guess("team.get", &json!({}), move |v| {
                            if let Some(l) = v["features"].as_array_mut() {
                                for f in l.iter_mut().filter(|f| f["id"] == k.as_str()) {
                                    f["on"] = json!(on);
                                }
                            }
                        });
                        cx.save("team.features", json!({ id.as_str(): on }));
                    })
                }),
            ));
        } else {
            kids.push(kit::note(&t, "Only an admin can change the team."));
        }
        let title = if d.name.is_empty() { "Team".to_string() } else { d.name.clone() };
        page(cx, kit::back(&t), &title, None, kids)
    }
}

pub struct Invite {
    email: String,
    name: String,
    admin: bool,
    left: u32,
    why: Option<String>,
    busy: bool,
}

impl Invite {
    fn send(&mut self, cx: &mut Cx) {
        let email = self.email.trim().to_string();
        if !email.contains('@') || !email.contains('.') {
            self.why = Some("Enter a valid email address.".into());
            return;
        }
        if self.busy {
            return;
        }
        self.busy = true;
        let mut args = json!({"email": email, "role": if self.admin { "admin" } else { "member" }});
        if !self.name.trim().is_empty() {
            args["name"] = json!(self.name.trim());
        }
        cx.post("team.invite", args, |s: &mut Invite, cx, got| {
            s.busy = false;
            match got {
                Ok(_) => {
                    cx.toast(format!("Invited {}", s.email.trim()));
                    cx.back();
                }
                Err(why) => s.why = Some(why),
            }
        });
    }
}

impl Screen for Invite {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let field = |v: &str, hint: &str, key: &str, keys: Keys, ret: Return| {
            input(v.to_string(), hint.to_string()).h(52.).px(16.).bg(t.fill2).round(14.).text_size(17.).key(key.to_string()).keys(keys, ret)
        };
        let seats = if self.left == 1 { "1 seat left".to_string() } else { format!("{} seats left", self.left) };
        let mut kids = vec![
            col().px(18.).child(text(format!("They join by signing in with Google at your server's address. {seats}.")).font(16., 23.).color(t.muted)),
            col()
                .px(18.)
                .pt(16.)
                .gap(10.)
                .child(field(&self.email, "Email", "email", Keys::Email, Return::Next).focus_now(true).typed(|s: &mut Invite, _cx, w| {
                    s.email = w.into();
                    s.why = None;
                }))
                .child(
                    field(&self.name, "Name, if you like", "name", Keys::Text, Return::Send)
                        .typed(|s: &mut Invite, _cx, w| s.name = w.into())
                        .submit(|s: &mut Invite, cx| s.send(cx)),
                ),
        ];
        kids.push(col().mx(-16.).pt(16.).child(kit::grp(&t, [sw(&t, "Make an admin", "", self.admin).switched(|s: &mut Invite, _cx, on| s.admin = on)])));
        if let Some(why) = &self.why {
            kids.push(col().px(18.).pt(10.).child(text(why.clone()).font(15., 21.).color(t.bad)));
        }
        kids.push(row().px(18.).pt(18.).child(kit::bt(&t, if self.busy { "Sending" } else { "Invite" }, Look::Main).tap(|s: &mut Invite, cx| s.send(cx))));
        kit::sheet(cx, "Invite someone", None, kids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_seen_reads_plainly() {
        let m = |state: &str, seen: i64| Member { state: state.into(), last_seen: seen, ..Default::default() };
        assert_eq!(seen(1000, 10, 10, &m("active", 900)), "Active now");
        assert_eq!(seen(100_000, 10, 9, &m("active", 10)), "Yesterday");
        assert_eq!(seen(100_000, 20, 10, &m("active", 10)), "Last week");
        assert_eq!(seen(100_000, 20, 10, &m("invited", 0)), "Invited, not signed in yet");
        assert_eq!(seen(1, 1, 1, &Member { you: true, ..Default::default() }), "You");
    }
}
