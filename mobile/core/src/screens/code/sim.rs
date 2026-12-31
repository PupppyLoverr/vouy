use std::sync::Arc;

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::look;
use crate::app::{Attached, Cx, How, Part, Screen};
use crate::kit::{self, Tab};
use crate::ui::{Drag, Fit, Mood, Node, Phase, center, col, div, icon, image, rgba, text};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sim {
    #[serde(alias = "sim")]
    pub id: String,
    pub kind: String,
    pub name: String,
    pub os: String,
    pub on: bool,
    pub project: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sims {
    pub machine: String,
    pub sims: Vec<Sim>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Shot {
    pub image: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Picked {
    pub sim: Option<String>,
    pub turned: bool,
    pub from: Option<String>,
}

impl Part for Picked {
    const NAME: &'static str = "code-sim";
}

pub struct Simulator {
    shot: Option<(usize, String)>,
    kept: Vec<String>,
    watching: Option<String>,
    since: i64,
    from: Option<(f32, f32)>,
    starting: bool,
}

pub fn pick(all: &[Sim], want: Option<&str>) -> Option<Sim> {
    want.and_then(|w| all.iter().find(|s| s.id == w)).or_else(|| all.iter().find(|s| s.on && s.kind == "ios")).or_else(|| all.iter().find(|s| s.on)).or_else(|| all.first()).cloned()
}

pub fn gesture(start: (f32, f32), end: (f32, f32), w: f32, h: f32) -> Option<(f32, f32, f32, f32)> {
    if w <= 0. || h <= 0. {
        return None;
    }
    let norm = |p: (f32, f32)| ((p.0 / w).clamp(0., 1.), (p.1 / h).clamp(0., 1.));
    let (a, b) = (norm(start), norm(end));
    Some((a.0, a.1, b.0, b.1))
}

impl Simulator {
    pub fn new() -> Self {
        Self { shot: None, kept: Vec::new(), watching: None, since: 0, from: None, starting: false }
    }

    fn sim(cx: &mut Cx) -> (Option<Sim>, Option<Arc<Sims>>, Option<String>) {
        let got = cx.get::<Sims>("sims.list", json!({}));
        let want = cx.parts.get::<Picked>().sim.clone();
        let one = got.data.as_ref().and_then(|d| pick(&d.sims, want.as_deref()));
        (one, got.data, got.error)
    }

    fn watch(&mut self, cx: &mut Cx, id: &str) {
        let now = cx.now();
        if self.watching.as_deref() == Some(id) && now - self.since < 25 {
            return;
        }
        if self.watching.as_deref() != Some(id) {
            self.stop(cx);
        }
        self.watching = Some(id.into());
        self.since = now;
        let mut ask = json!({"sim": id, "seconds": 30});
        if let Some(from) = cx.parts.get::<Picked>().from.clone() {
            ask["cwd"] = json!(from);
        }
        cx.save("sims.watch", ask);
        cx.again(25_000);
    }

    fn stop(&mut self, cx: &mut Cx) {
        if let Some(id) = self.watching.take() {
            cx.save("sims.watch", json!({"sim": id, "seconds": 0}));
        }
    }

    fn picture(&mut self, cx: &Cx, shot: &Arc<Shot>) -> Option<String> {
        let key = Arc::as_ptr(shot) as usize;
        if self.shot.as_ref().is_some_and(|s| s.0 == key) {
            return self.shot.as_ref().map(|s| s.1.clone());
        }
        let bytes = base64::engine::general_purpose::STANDARD.decode(shot.image.trim()).ok()?;
        let dir = cx.cache.join("code");
        std::fs::create_dir_all(&dir).ok()?;
        let ext = if shot.mime.contains("png") { "png" } else { "jpg" };
        let path = dir.join(format!("sim-{:x}.{ext}", crate::ui::hash(&shot.image.as_bytes()[..shot.image.len().min(512)]) ^ shot.image.len() as u64));
        std::fs::write(&path, bytes).ok()?;
        let path = path.display().to_string();
        self.kept.retain(|k| *k != path);
        self.kept.push(path.clone());
        while self.kept.len() > 2 {
            let old = self.kept.remove(0);
            let _ = std::fs::remove_file(old);
        }
        self.shot = Some((key, path.clone()));
        Some(path)
    }

    fn touch(&mut self, cx: &mut Cx, id: &str, d: &Drag) {
        match d.phase {
            Phase::Start => self.from = Some((d.x, d.y)),
            Phase::End => {
                let Some(from) = self.from.take() else { return };
                let Some((x, y, x2, y2)) = gesture(from, (d.x, d.y), d.w, d.h) else { return };
                let moved = ((d.x - from.0).powi(2) + (d.y - from.1).powi(2)).sqrt();
                if moved < 8. {
                    cx.post::<Self>("sims.tap", json!({"sim": id, "x": x, "y": y}), |_, cx, got| {
                        if let Err(why) = got {
                            cx.sorry(why);
                        }
                    });
                } else {
                    cx.post::<Self>("sims.swipe", json!({"sim": id, "x": x, "y": y, "x2": x2, "y2": y2}), |_, cx, got| {
                        if let Err(why) = got {
                            cx.sorry(why);
                        }
                    });
                }
            }
            Phase::Cancel => self.from = None,
            Phase::Move => {}
        }
    }
}

impl Default for Simulator {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen for Simulator {
    fn close(&mut self, cx: &mut Cx) {
        self.stop(cx);
        for p in self.kept.drain(..) {
            let _ = std::fs::remove_file(p);
        }
    }

    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let (sim, all, error) = Self::sim(cx);
        let machine = all.as_ref().map(|d| d.machine.clone()).unwrap_or_default();
        let turned = cx.parts.get::<Picked>().turned;
        let (fw, fh) = if turned { (518f32, 238f32) } else { (238f32, 518f32) };
        let room = cx.room.w - 32.;
        let scale = (room / fw).min(1.);
        let (fw, fh) = (fw * scale, fh * scale);
        let title = sim.as_ref().map_or_else(|| "Simulator".to_string(), |s| s.name.clone());
        let head = sim.as_ref().and_then(|s| s.project.as_deref()).filter(|p| !p.is_empty()).map_or_else(|| title.clone(), capital);
        let sub = match &sim {
            Some(s) if machine.is_empty() => s.name.clone(),
            Some(s) => format!("{} on {machine}", s.name),
            None => machine.clone(),
        };
        let screen = match &sim {
            Some(s) if s.on => {
                self.watch(cx, &s.id);
                let shot = cx.get::<Shot>("sims.shot", json!({"sim": s.id}));
                let id = s.id.clone();
                match shot.data.as_ref().and_then(|d| self.picture(cx, d)) {
                    Some(path) => image(path).fit(Fit::Cover, 0.5, 0.5).inset(0.).drag::<Self>(move |me, cx, d| me.touch(cx, &id, &d)),
                    None => match &shot.error {
                        Some(why) => center().inset(0.).px(18.).child(
                            col().items_center().gap(14.).child(text(why.clone()).font(15., 21.).color(t.muted).text_center()).child(kit::cap(&t, "Try again", false).say("Try again").does(|cx| cx.forget("sims"))),
                        ),
                        None => center().inset(0.).child(kit::spin(&t)),
                    },
                }
            }
            Some(s) => {
                let id = s.id.clone();
                let words = if self.starting { "Starting" } else { "Start it" };
                center().inset(0.).child(
                    col()
                        .items_center()
                        .gap(14.)
                        .child(text(format!("{} is off", s.name)).font(15., 21.).color(t.muted))
                        .child(look::capsule(&t, words).tap(move |me: &mut Self, cx| start(me, cx, &id))),
                )
            }
            None => {
                let failed = error.is_some();
                let words = error.or_else(|| all.as_ref().and_then(|d| d.note.clone())).unwrap_or_else(|| if all.is_some() { "No simulators on this server".into() } else { String::new() });
                let again = failed.then(|| kit::cap(&t, "Try again", false).say("Try again").does(|cx| cx.forget("sims")));
                center().inset(0.).px(20.).child(if words.is_empty() { kit::spin(&t) } else { col().items_center().gap(14.).child(text(words).font(15., 21.).color(t.muted).text_center()).kids(again) })
            }
        };
        let rim = if t.dark { (crate::ui::hex(0x1d1d1f), crate::ui::hex(0x55555a)) } else { (crate::ui::hex(0xd8d8dc), crate::ui::hex(0xbdbdc2)) };
        let frame = div()
            .abs()
            .top(cx.room.top + 65.)
            .left((cx.room.w - fw) / 2.)
            .wh(fw, fh)
            .round(39. * scale)
            .shadow(0., 0., 0., 6., rim.0)
            .shadow(0., 0., 0., 7., rim.1)
            .bg(rgba(0, 0, 0, 1.))
            .clip()
            .key("frame")
            .child(screen);
        let tools = kit::clus(
            &t,
            [
                kit::part("camera", "Take a picture").does(snap),
                kit::part("stop", "Stop").tap(|me: &mut Self, cx| {
                    let (sim, _, _) = Self::sim(cx);
                    let Some(s) = sim.filter(|s| s.on) else { return cx.toast("Nothing is running") };
                    me.stop(cx);
                    cx.post::<Self>("sims.stop", json!({"sim": s.id}), |_, cx, got| match got {
                        Ok(_) => cx.toast("Stopped"),
                        Err(why) => cx.sorry(why),
                    });
                }),
            ],
        );
        let words = col().flex1().px(2.).child(text(head).font(16., 20.).weight(600).one_line()).child(text(sub).font(13., 17.).color(t.muted).one_line()).does(|cx| {
            cx.present(Devices, How::Sheet);
        });
        let top = crate::ui::row().abs().left(16.).right(16.).top(cx.room.top).gap(10.).key("top").child(kit::back(&t)).child(words).child(tools);
        let cwd = sim.as_ref().and_then(|s| s.cwd.clone()).unwrap_or_default();
        let pill = look::pill(&t, "Tell Vouy what to change", move |cx| look::start(cx, &cwd, "", vec![]));
        div().bg(t.bg).child(frame).child(kit::top_fade(cx).h(104.)).child(top).child(look::dock(cx, Tab::More, pill))
    }
}

fn capital(w: &str) -> String {
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn start(me: &mut Simulator, cx: &mut Cx, id: &str) {
    if me.starting {
        return;
    }
    me.starting = true;
    let mut ask = json!({"sim": id});
    if let Some(from) = cx.parts.get::<Picked>().from.clone() {
        ask["cwd"] = json!(from);
    }
    cx.post::<Simulator>("sims.start", ask, |me, cx, got| {
        me.starting = false;
        match got {
            Ok(v) => {
                if let Some(new) = v["id"].as_str() {
                    let new = new.to_string();
                    cx.parts.set::<Picked>(|p| p.sim = Some(new));
                }
            }
            Err(why) => cx.sorry(why),
        }
    });
}

fn snap(cx: &mut Cx) {
    let mut path = None;
    cx.under::<Simulator>(|me, _| path = me.shot.as_ref().map(|s| s.1.clone()));
    let Some(from) = path else { return cx.toast("No picture yet") };
    let ext = look::ext(&from);
    let mime = if ext == "png" { "image/png" } else { "image/jpeg" };
    let to = cx.cache.join("code").join(format!("simulator-{}.{ext}", cx.now()));
    if std::fs::copy(&from, &to).is_err() {
        return cx.sorry("Could not keep the picture");
    }
    let size = std::fs::metadata(&to).map_or(0, |m| m.len());
    let (sim, _, _) = Simulator::sim(cx);
    let cwd = sim.and_then(|s| s.cwd).unwrap_or_default();
    let f = Attached { name: format!("Simulator.{ext}"), mime: mime.into(), path: to, size };
    look::start(cx, &cwd, "", vec![f]);
}

struct Devices;

impl Screen for Devices {
    fn view(&mut self, cx: &mut Cx) -> Node {
        let t = cx.t;
        let (now, all, _) = Simulator::sim(cx);
        let mut rows: Vec<Node> = Vec::new();
        for s in all.map(|d| d.sims.clone()).unwrap_or_default() {
            let picked = now.as_ref().is_some_and(|n| n.id == s.id);
            let sub = if s.on { format!("{}, running", s.os) } else { s.os.clone() };
            let mark = if picked { icon("check", 20.).color(t.info) } else { div().size(20.) };
            let id = s.id.clone();
            rows.push(kit::line(s.name.clone(), sub).right(mark).node(&t).key(&s.id).does(move |cx| {
                let id = id.clone();
                cx.parts.set::<Picked>(|p| p.sim = Some(id));
                cx.back();
                cx.dirty();
            }));
        }
        if rows.is_empty() {
            rows.push(kit::empty(&t, Mood::Idle, "No simulators", "Open Xcode or the Android tools on your server."));
        }
        let turn = kit::menu_row(&t, "retry", "Rotate", false).does(|cx| {
            let (sim, _, _) = Simulator::sim(cx);
            let turned = !cx.parts.get::<Picked>().turned;
            cx.back();
            let Some(s) = sim.filter(|s| s.on) else { return cx.toast("Start it first") };
            let ask = json!({"sim": s.id, "turn": if turned { "left" } else { "up" }});
            cx.under::<Simulator>(move |_, cx| {
                cx.post::<Simulator>("sims.rotate", ask, move |_, cx, got| match got {
                    Ok(_) => {
                        cx.parts.set::<Picked>(|p| p.turned = turned);
                        cx.dirty();
                    }
                    Err(why) => cx.sorry(why),
                })
            });
        });
        let home = kit::menu_row(&t, "home", "Home", false).does(|cx| {
            let (sim, _, _) = Simulator::sim(cx);
            if let Some(s) = sim {
                cx.save("sims.home", json!({"sim": s.id}));
            }
            cx.back();
        });
        let mut kids = rows;
        kids.push(turn);
        kids.push(home);
        kit::sheet(cx, "Device", None, kids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taps_are_shares_of_the_picture() {
        assert_eq!(gesture((119., 259.), (119., 259.), 238., 518.), Some((0.5, 0.5, 0.5, 0.5)));
        assert_eq!(gesture((0., 0.), (300., -5.), 238., 518.), Some((0., 0., 1., 0.)));
        assert_eq!(gesture((1., 1.), (2., 2.), 0., 10.), None);
    }

    #[test]
    fn real_list_rows_say_their_project() {
        let raw = r#"{"machine":"vm","sims":[{"id":"android:emulator-5554","kind":"android","name":"Pixel 9","os":"Android","on":true,"project":"umbrella","cwd":"/work/umbrella"},{"id":"avd:Pixel_9","kind":"android","name":"Pixel 9","os":"Android","on":false,"project":null,"cwd":null}],"note":"iPhone simulators need a Mac with Xcode."}"#;
        let got: Sims = serde_json::from_str(raw).unwrap();
        assert_eq!((got.sims[0].project.as_deref(), got.sims[0].cwd.as_deref()), (Some("umbrella"), Some("/work/umbrella")));
        assert_eq!((got.sims[1].project.as_deref(), got.sims[1].on), (None, false));
        assert!(got.note.is_some());
    }

    #[test]
    fn running_iphone_is_picked_first() {
        let all = vec![
            Sim { id: "avd:Pixel_9".into(), kind: "android".into(), ..Default::default() },
            Sim { id: "ios:1".into(), kind: "ios".into(), on: true, ..Default::default() },
        ];
        assert_eq!(pick(&all, None).map(|s| s.id), Some("ios:1".into()));
        assert_eq!(pick(&all, Some("avd:Pixel_9")).map(|s| s.id), Some("avd:Pixel_9".into()));
    }
}
