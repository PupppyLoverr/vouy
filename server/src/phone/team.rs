use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::accounts_store::{read_json, save_json};
use super::{Answer, Live, unknown};
use crate::org::{AuthenticatedUser, Member, OrgBroadcast};
use crate::{Server, WsIdentity};

const COLORS: [&str; 8] = ["#2F5293", "#7E3F63", "#3F6B4A", "#7D5A2A", "#0F7F73", "#A44A2F", "#6B4FB8", "#4F5866"];
const PICTURE: usize = 1 << 20;
const ADMIN: &str = "Only an admin can change the team.";

static PROFILES: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Live {
    pub fn admin(&self) -> bool {
        match &self.who {
            WsIdentity::GateKey(_) => true,
            WsIdentity::OrgUser(u) => self.server.org.snapshot().members.iter().any(|m| m.id == u.id && m.enabled && m.role == "admin"),
        }
    }

    pub fn me(&self) -> String {
        match &self.who {
            WsIdentity::GateKey(_) => String::new(),
            WsIdentity::OrgUser(u) => u.id.clone(),
        }
    }

    pub fn tell_all(&self, area: &str) {
        let news = json!({"news": area});
        self.hub.tell(&WsIdentity::GateKey(String::new()), news.clone());
        for m in self.server.org.snapshot().members {
            let who = WsIdentity::OrgUser(AuthenticatedUser { id: m.id, email: m.email, name: m.name, role: m.role, enabled: m.enabled, gate: None });
            self.hub.tell(&who, news.clone());
        }
    }
}

pub fn turned_off(at: &Live, area: &str) -> Option<String> {
    let f = at.server.org.snapshot().features;
    let (on, name) = match area {
        "crew" => (f.allow_crew, "Crew"),
        "flock" => (f.allow_flock, "Flock"),
        "tides" => (f.allow_tides, "Tides"),
        _ => return None,
    };
    (!on && matches!(at.who, WsIdentity::OrgUser(_)) && !at.admin()).then(|| format!("Your admin turned off {name} for members."))
}

pub async fn live(at: &Live, verb: &str, ask: &Value) -> Answer {
    let changes = ["invite", "member", "remove", "features"];
    if changes.contains(&verb) && (!at.admin() || !at.server.org.is_configured()) {
        return Err(if at.server.org.is_configured() { ADMIN.into() } else { "This server has no organization.".into() });
    }
    let done = match verb {
        "get" => return Ok(get(at)),
        "me" => return me(at),
        "me_set" => return me_set(at, ask),
        "leave" => return leave(at),
        "forget" => return forget(at).await,
        "invite" => {
            let role = ask["role"].as_str().filter(|r| !r.is_empty());
            let (m, b) = at.server.org.add_member(ask["email"].as_str().unwrap_or_default(), ask["name"].as_str(), role).map_err(|e| plain(&e.message))?;
            json!({"member": member(at, &m), "left": left(at), "b": broadcast(at, b)})
        }
        "member" => {
            let id = ask["member"].as_str().unwrap_or_default();
            let (m, b) = at.server.org.update_member(id, ask["on"].as_bool(), ask["role"].as_str(), None).map_err(|e| plain(&e.message))?;
            json!({"member": member(at, &m), "b": broadcast(at, b)})
        }
        "remove" => {
            let (_, b) = at.server.org.delete_member(ask["member"].as_str().unwrap_or_default()).map_err(|e| plain(&e.message))?;
            json!({"left": left(at), "b": broadcast(at, b)})
        }
        "features" => {
            let map = [("mobile", "allow_mobile_app"), ("crew", "allow_crew"), ("flock", "allow_flock"), ("tides", "allow_tides")];
            let mut f = serde_json::Map::new();
            for (short, long) in map {
                if let Some(v) = ask[short].as_bool() {
                    f.insert(long.into(), json!(v));
                }
            }
            let b = at.server.org.update_settings(&json!({"features": f})).map_err(|e| plain(&e.message))?;
            broadcast(at, b);
            json!({"features": features(&at.server)})
        }
        _ => return Err(unknown()),
    };
    at.tell_all("team");
    let mut done = done;
    if let Some(o) = done.as_object_mut() {
        o.remove("b");
    }
    Ok(done)
}

fn leave(at: &Live) -> Answer {
    let WsIdentity::OrgUser(u) = &at.who else {
        return Err("This server is yours, so you can't leave it. Remove it from this phone instead.".into());
    };
    let (_, b) = at.server.org.delete_member(&u.id).map_err(|e| {
        if e.message.starts_with("Cannot remove the last") { "You're the last admin. Make someone else an admin first.".to_string() } else { plain(&e.message) }
    })?;
    super::push::forget_owner(&at.server, &u.id)?;
    at.tell_all("team");
    let server = at.server.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let _ = server.org_tx.send(b);
    });
    Ok(json!({"left": true}))
}

async fn forget(at: &Live) -> Answer {
    let me = at.me();
    let owner = matches!(at.who, WsIdentity::GateKey(_));
    for (row, ..) in at.hub.peek(&at.who) {
        if let Some(s) = row["session"].as_str() {
            at.hub.close(&at.who, s);
        }
    }
    let ids = super::sessions::owned(&at.server, &me);
    let mut ask = json!({"sessions": ids, "own": owner});
    if !me.is_empty() {
        ask["people"] = json!(me);
    }
    let got = super::helper(at, "sessions.wipe", &ask).await?;
    super::sessions::let_go(&at.server, &me, &ids);
    let phones = super::push::forget_owner(&at.server, &me)?;
    let one = PROFILES.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = profiles(&at.server);
    if let Some(o) = all.as_object_mut()
        && o.remove(&key(&at.who)).is_some()
    {
        save_profiles(&at.server, &all)?;
    }
    drop(one);
    let _ = std::fs::remove_file(store(&at.server).join(format!("me-{}.pic", key(&at.who))));
    super::pet::forget(&at.server.config.data, &at.who);
    for area in ["sessions", "crew", "flock", "tides", "push", "team", "knows"] {
        at.tell(area);
    }
    Ok(json!({"tasks": got["tasks"], "memories": got["memories"], "phones": phones, "work_stays": owner}))
}

fn broadcast(at: &Live, b: OrgBroadcast) -> Value {
    let _ = at.server.org_tx.send(b);
    Value::Null
}

fn plain(message: &str) -> String {
    let m = message.trim_end_matches('.');
    if m.starts_with("Org seat limit") {
        return format!("All {} seats are taken.", crate::org::MAX_ORG_MEMBERS);
    }
    if m.starts_with("Cannot disable or demote") {
        return "You can't turn off or demote the last admin.".into();
    }
    if m.starts_with("Cannot remove the last") {
        return "You can't remove the last admin.".into();
    }
    if m.starts_with("Role must be") {
        return "Pick admin or member.".into();
    }
    if m == "Member not found" {
        return "That person is not on the team anymore.".into();
    }
    format!("{m}.")
}

fn left(at: &Live) -> usize {
    crate::org::MAX_ORG_MEMBERS.saturating_sub(at.server.org.snapshot().members.len())
}

fn color(id: &str) -> &'static str {
    let n = id.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    COLORS[n as usize % COLORS.len()]
}

fn initial(name: &str) -> String {
    name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

fn member(at: &Live, m: &Member) -> Value {
    let you = at.me() == m.id;
    let state = if !m.enabled { "off" } else if m.last_seen == 0 && !you { "invited" } else { "active" };
    let role = if m.role == "admin" { "admin" } else { "member" };
    let label = match (you, state, role) {
        (true, _, "admin") => "You, admin".to_string(),
        (true, _, _) => "You".to_string(),
        (_, "off", _) => "Turned off".to_string(),
        (_, "invited", _) => "Invited".to_string(),
        (_, _, "admin") => "Admin".to_string(),
        _ => "Member".to_string(),
    };
    json!({"id": m.id, "name": m.name, "email": m.email, "initial": initial(&m.name), "color": color(&m.id), "role": role, "state": state, "you": you, "label": label, "last_seen": m.last_seen})
}

fn features(server: &Server) -> Value {
    let f = server.org.snapshot().features;
    json!([
        {"id": "mobile", "name": "The phone app", "on": f.allow_mobile_app},
        {"id": "crew", "name": "Crew", "on": f.allow_crew},
        {"id": "flock", "name": "Flock", "on": f.allow_flock},
        {"id": "tides", "name": "Tides", "on": f.allow_tides},
    ])
}

fn get(at: &Live) -> Value {
    let org = at.server.org.snapshot();
    if !at.server.org.is_configured() {
        return json!({"org": false, "name": super::accounts::machine(), "me": null, "admin": true, "members": [], "seats": 0, "used": 0, "left": 0, "features": features(&at.server)});
    }
    let mut members: Vec<Value> = org.members.iter().map(|m| member(at, m)).collect();
    members.sort_by_key(|m| (m["you"] != true, m["role"] != "admin", m["name"].as_str().unwrap_or_default().to_lowercase()));
    json!({
        "org": true, "name": org.name, "me": (!at.me().is_empty()).then(|| at.me()), "admin": at.admin(), "members": members,
        "seats": crate::org::MAX_ORG_MEMBERS, "used": org.members.len(), "left": left(at), "features": features(&at.server),
    })
}

fn store(server: &Server) -> PathBuf {
    server.config.data.join("phone")
}

fn key(who: &WsIdentity) -> String {
    match who {
        WsIdentity::GateKey(_) => "owner".into(),
        WsIdentity::OrgUser(u) => u.id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect(),
    }
}

fn profiles(server: &Server) -> Value {
    let v = read_json(&store(server).join("profiles.json"));
    if v.is_object() { v } else { json!({}) }
}

fn save_profiles(server: &Server, v: &Value) -> Result<(), String> {
    let dir = store(server);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    let _ = std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    save_json(&dir.join("profiles.json"), v, true)
}

fn me(at: &Live) -> Answer {
    let p = &profiles(&at.server)[key(&at.who)];
    let org = at.server.org.snapshot();
    let member = match &at.who {
        WsIdentity::OrgUser(u) => org.members.iter().find(|m| m.id == u.id).cloned(),
        WsIdentity::GateKey(_) => None,
    };
    let name = member.as_ref().map(|m| m.name.clone()).or_else(|| p["name"].as_str().map(str::to_string)).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "You".into());
    let picture = std::fs::read(store(&at.server).join(format!("me-{}.pic", key(&at.who)))).ok().and_then(|b| {
        let kind = if b.starts_with(&[0x89, b'P', b'N', b'G']) { "png" } else { "jpeg" };
        Some(format!("data:image/{kind};base64,{}", STANDARD.encode(b)))
    });
    let configured = at.server.org.is_configured();
    let role = member.as_ref().map(|m| m.role.clone());
    Ok(json!({
        "name": name, "initial": initial(&name), "color": color(&at.me()), "picture": picture,
        "does": p["does"].as_str().unwrap_or_default(), "use_name": p["use_name"].as_bool().unwrap_or(true),
        "team": configured.then(|| org.name.clone()), "role": role,
        "role_label": role.as_deref().map(|r| if r == "admin" { "Admin" } else { "Member" }),
        "signin": if member.is_some() { "Signed in with Google" } else { "Linked with this server's code" },
    }))
}

fn me_set(at: &Live, ask: &Value) -> Answer {
    let one = PROFILES.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = profiles(&at.server);
    let k = key(&at.who);
    if !all[&k].is_object() {
        all[&k] = json!({});
    }
    if let Some(n) = ask["name"].as_str() {
        let n = crate::org::sanitize_label(n);
        if n.is_empty() {
            return Err("Type a name.".into());
        }
        if let WsIdentity::OrgUser(u) = &at.who {
            let (_, b) = at.server.org.update_member(&u.id, None, None, Some(&n)).map_err(|e| plain(&e.message))?;
            let _ = at.server.org_tx.send(b);
        }
        all[&k]["name"] = json!(n);
    }
    if let Some(d) = ask["does"].as_str() {
        all[&k]["does"] = json!(d.trim().chars().filter(|c| !c.is_control()).take(80).collect::<String>());
    }
    if let Some(u) = ask["use_name"].as_bool() {
        all[&k]["use_name"] = json!(u);
    }
    let pic = store(&at.server).join(format!("me-{k}.pic"));
    match &ask["picture"] {
        Value::String(data) => {
            let raw = data.split_once(";base64,").map(|(_, b)| b).ok_or("Send the picture as a JPEG or PNG.")?;
            if raw.len() > PICTURE / 3 * 4 + 16 {
                return Err("That picture is over 1 MB. Pick a smaller one.".into());
            }
            let bytes = STANDARD.decode(raw.trim()).map_err(|_| "Send the picture as a JPEG or PNG.".to_string())?;
            let image = bytes.starts_with(&[0xff, 0xd8, 0xff]) || bytes.starts_with(&[0x89, b'P', b'N', b'G']);
            if !image {
                return Err("Send the picture as a JPEG or PNG.".into());
            }
            if bytes.len() > PICTURE {
                return Err("That picture is over 1 MB. Pick a smaller one.".into());
            }
            std::fs::create_dir_all(store(&at.server)).map_err(|e| e.to_string())?;
            std::fs::write(&pic, bytes).map_err(|e| e.to_string())?;
        }
        Value::Null if ask.get("picture").is_some() => {
            let _ = std::fs::remove_file(&pic);
        }
        _ => {}
    }
    save_profiles(&at.server, &all)?;
    drop(one);
    at.tell("team");
    me(at)
}

pub fn words(server: &Server, who: &WsIdentity) -> String {
    let p = &profiles(server)[key(who)];
    if p["use_name"] == false {
        return String::new();
    }
    let name = match who {
        WsIdentity::OrgUser(u) => server.org.snapshot().members.iter().find(|m| m.id == u.id).map(|m| m.name.clone()),
        WsIdentity::GateKey(_) => p["name"].as_str().map(str::to_string),
    };
    let name = name.filter(|n| !n.trim().is_empty());
    let does = p["does"].as_str().map(str::trim).filter(|d| !d.is_empty());
    match (name, does) {
        (Some(n), Some(d)) => format!("The person you work with is {n}. They work as: {d}. Use their name when it fits."),
        (Some(n), None) => format!("The person you work with is {n}. Use their name when it fits."),
        (None, Some(d)) => format!("The person you work with works as: {d}."),
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_colors_are_steady() {
        assert_eq!(initial(" noor"), "N");
        assert_eq!(initial(""), "?");
        assert_eq!(color("mem_a"), color("mem_a"));
        assert_eq!(plain("Org seat limit reached (10/10)"), "All 10 seats are taken.");
        assert_eq!(plain("Enter a valid email address."), "Enter a valid email address.");
    }
}
