use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::json;

use super::main::{Me, avatar};
use super::sheets::{Save, Typed, choose, confirm};
use super::{letter, page, quiet, sw};
use crate::app::{App, Asked, Cmd, Cx, Event, How, Route, Screen, Source, Theme};
use crate::kit::{self, Look};
use crate::ui::{Keys, Mood, Node, Return, Role, center, col, div, icon, input, row, text};

fn label(t: &Theme, words: &str, top: f32) -> Node {
    row().mt(top).px(32.).h(34.).text_size(16.).color(t.muted).child(text(words.to_string()))
}

pub struct Profile;

fn picked(cx: &mut Cx, path: &str) {
    let Ok(bytes) = std::fs::read(path) else {
        cx.sorry("That picture could not be read.");
        return;
    };
    if bytes.len() > 1_000_000 {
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
        let camera = kit::glass(center().size(40.), &t, 20.)
            .color(t.text)
            .child(icon("camera", 22.))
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
        let face = row()
            .middle()
            .pb(20.)
            .child(div().size(104.).child(avatar(&me, 104., 42.)).child(div().abs().right(-4.).bottom(-4.).child(camera)));
        let (name, does) = (me.name.clone(), me.does.clone());
        let fields = kit::grp(
            &t,
            [
                super::nav(&t, "Name", &me.name).does(move |cx| edit(cx, "Name", &name, "Your name", "name")),
                super::nav(&t, "What you do", &me.does).does(move |cx| edit(cx, "What you do", &does, "Developer", "does")),
                sw(&t, "Use my name", "", me.use_name).switched(|_: &mut Profile, cx, on| {
                    cx.guess("team.me", &json!({}), move |v| v["use_name"] = json!(on));
                    cx.save("team.me_set", json!({"use_name": on}));
                }),
            ],
        );
        let mut kids = vec![face, fields];
        if me.use_name {
            kids.push(kit::note(&t, "New tasks know your name and what you do."));
        }
        match &me.team {
            Some(team) => {
                kids.push(label(&t, "Team server", 14.));
                kids.push(kit::grp(
                    &t,
                    [kit::line(team.clone(), me.signin.clone())
                        .left(icon("users", 23.).color(t.text))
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
    let head = if m.email.is_empty() { m.name.clone() } else { format!("{}, {}", m.name, m.email) };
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
        let intro = text(format!("{}, {} of {} seats", d.name, d.used, d.seats)).font(16., 23.).color(t.muted).pad(8., 24., 18., 24.);
        let now = cx.now();
        let today = kit::date(cx, now).day;
        let rows: Vec<Node> = d
            .members
            .iter()
            .map(|m| {
                let sub = seen(now, today, kit::date(cx, m.last_seen).day, m);
                let right = if d.admin && !m.you { super::more(&t, role_name(&m.role)) } else { kit::val(&t, role_name(&m.role)) };
                let line = kit::line(m.name.clone(), sub).left(letter(&m.name, &m.color, 38., 16.)).right(right).node(&t).key(&m.id);
                if d.admin && !m.you {
                    let m2 = m.clone();
                    line.role(Role::Button).does(move |cx| member_sheet(cx, &m2))
                } else {
                    line
                }
            })
            .collect();
        let mut kids = vec![intro];
        if rows.is_empty() {
            kids.push(kit::note(&t, "Nobody here yet. Invite someone to start."));
        } else {
            kids.push(kit::grp(&t, rows));
        }
        if d.admin {
            let left = d.left;
            let invite = kit::glass(row().h(52.).px(18.).gap(8.).middle(), &t, 14.)
                .color(t.text)
                .role(Role::Button)
                .say("Invite someone")
                .child(icon("plus", 20.))
                .child(text("Invite someone").font(17., 24.).weight(500).nowrap())
                .does(move |cx| {
                    if left == 0 {
                        cx.sorry("All seats are taken.");
                        return;
                    }
                    cx.present(Invite { email: String::new(), name: String::new(), left, why: None, busy: false }, How::Sheet);
                });
            kids.push(col().pad(16., 16., 4., 16.).child(invite));
            kids.push(label(&t, "Members may use", 10.));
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
        page(cx, kit::back(&t), "Team", None, kids)
    }
}

pub struct Invite {
    email: String,
    name: String,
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
        let mut args = json!({"email": email, "role": "member"});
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
            text(format!("They join by signing in with Google at your server's address. {seats}.")).font(16., 23.).color(t.muted).px(18.),
            col()
                .px(18.)
                .pt(16.)
                .gap(10.)
                .child(field(&self.email, "Email", "email", Keys::Email, Return::Next).focus_now(true).typed(|s: &mut Invite, _cx, w| {
                    s.email = w.into();
                    s.why = None;
                }))
                .child(field(&self.name, "Name, if you like", "name", Keys::Text, Return::Send).typed(|s: &mut Invite, _cx, w| s.name = w.into()).submit(|s: &mut Invite, cx| s.send(cx))),
        ];
        if let Some(why) = &self.why {
            kids.push(text(why.clone()).font(15., 21.).color(t.bad).px(18.).pt(10.));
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
