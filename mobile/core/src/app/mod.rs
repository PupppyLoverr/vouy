mod ask;
mod device;
mod draft;
pub(crate) mod hear;
mod panes;
mod part;
mod route;
mod theme;

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::ops::{Deref, DerefMut};
use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::core::{Core, CoreListener, CoreResult, KeyVault, ServerView, Task, TaskRow, now};
use crate::ui::html::{Place, body};
use crate::ui::layout::base_font;
use crate::ui::text::{Shaper, set_ruler};
use crate::ui::{Act, Canvas, Ease, Face, Node, On, Said, Web};

pub use ask::{Asked, SLOW_WORDS};
pub use device::{Cmd, Did, Event, Host, How, Need, Picked, Room, Source, Tap, WebStep, ZoneTurn};
pub use draft::{Attached, Draft};
pub use panes::{Pane, Panes};
pub use part::{Part, Parts};
pub use route::Route;
pub use theme::{CrewStyle, DARK, LIGHT, Mode, Style, Theme, Wall, dark_wall};

pub trait Screen: Any + Send {
    fn view(&mut self, cx: &mut Cx) -> Node;

    fn open(&mut self, _cx: &mut Cx) {}

    fn close(&mut self, _cx: &mut Cx) {}

    fn event(&mut self, _cx: &mut Cx, _event: &Event) {}

    fn dark(&self, cx: &App) -> bool {
        cx.t.dark || self.night()
    }

    fn night(&self) -> bool {
        false
    }

    fn swipes(&self) -> bool {
        true
    }

    fn part(&mut self, _ty: TypeId) -> Option<&mut dyn Screen> {
        None
    }
}

type Job = Box<dyn FnOnce(&mut App) + Send>;

struct Queue {
    jobs: Mutex<Vec<Job>>,
    woken: AtomicBool,
    host: Arc<dyn Host>,
}

impl Queue {
    fn post(&self, job: Job) {
        self.jobs.lock().unwrap_or_else(|e| e.into_inner()).push(job);
        if !self.woken.swap(true, Ordering::AcqRel) {
            self.host.wake();
        }
    }

    fn take(&self) -> Vec<Job> {
        self.woken.store(false, Ordering::Release);
        std::mem::take(&mut *self.jobs.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

struct Ears(Arc<Queue>);

impl CoreListener for Ears {
    fn servers_changed(&self) {
        self.0.post(Box::new(|app| {
            app.answers.retry_failed();
            app.dirty();
        }));
    }

    fn tasks_changed(&self) {
        self.0.post(Box::new(App::dirty));
    }

    fn task_changed(&self, _: String) {
        self.0.post(Box::new(App::dirty));
    }

    fn news(&self, server: String, area: String) {
        self.0.post(Box::new(move |app| {
            app.answers.forget(&server, &area);
            app.dirty();
        }));
    }
}

struct Keys(Arc<dyn Host>);

impl KeyVault for Keys {
    fn get(&self, server: String) -> Option<String> {
        self.0.key_get(server)
    }

    fn set(&self, server: String, key: String) -> bool {
        self.0.key_set(server, key)
    }

    fn remove(&self, server: String) {
        self.0.key_remove(server);
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Here {
    pub server: Option<String>,
    pub folders: HashMap<String, String>,
    pub welcomed: bool,
}

impl Part for Here {
    const NAME: &'static str = "here";
}

struct Surface {
    route: Option<Route>,
    server: Option<String>,
    how: How,
    screen: Box<dyn Screen>,
    canvas: Canvas,
    last: Option<Node>,
    dirty: bool,
    ease: Ease,
    dark: Option<bool>,
    again: Option<Instant>,
}

pub struct App {
    pub core: Arc<Core>,
    pub t: Theme,
    pub room: Room,
    pub keyboard: f32,
    pub still: bool,
    phone_still: bool,
    pub tablet: bool,
    pub pane: bool,
    catch: Option<Vec<(Route, Option<String>)>>,
    on: Option<String>,
    zone: i32,
    turns: Vec<ZoneTurn>,
    pub behind: bool,
    resting: Option<u32>,
    hearing: hear::Hearing,
    told: Option<(String, std::time::Instant)>,
    pub parts: Parts,
    pub drafts: HashMap<String, Draft>,
    pub cache: PathBuf,
    pub data: PathBuf,
    pub device: String,
    answers: ask::Answers,
    queue: Arc<Queue>,
    system_dark: bool,
    epoch: u64,
    surfaces: HashMap<u32, Surface>,
    roots: Vec<u32>,
    stack: Vec<u32>,
    gone: HashSet<u32>,
    next: u32,
    shaper: Shaper,
    sent: HashSet<u32>,
    cmds: Vec<Cmd>,
    waiting: usize,
    pub outside: crate::screens::outside::Outside,
    later: Vec<(u32, Late)>,
}

enum Late {
    End,
    Web(WebStep),
}

pub struct Cx<'a> {
    pub app: &'a mut App,
    pub at: u32,
}

impl Deref for Cx<'_> {
    type Target = App;

    fn deref(&self) -> &App {
        self.app
    }
}

impl DerefMut for Cx<'_> {
    fn deref_mut(&mut self) -> &mut App {
        self.app
    }
}

fn owner(key: &str) -> Option<&str> {
    let bare = key.strip_prefix("kept:").or_else(|| key.strip_prefix("side:")).unwrap_or(key);
    bare.split_once('/').map(|(server, _)| server)
}

impl App {
    pub fn new(host: Arc<dyn Host>, dir: &str, cache: &str, device: &str) -> CoreResult<Self> {
        let ruler = host.clone();
        set_ruler(Box::new(move |t, face, size| ruler.measure(t.into(), matches!(face, Face::Mono | Face::MonoMedium), size)));
        let queue = Arc::new(Queue { jobs: Mutex::default(), woken: AtomicBool::new(false), host: host.clone() });
        let core = Core::new(dir.into(), Arc::new(Keys(host)), Arc::new(Ears(queue.clone())))?;
        core.hold();
        let _ = std::fs::create_dir_all(cache);
        let mut app = Self {
            core,
            t: DARK,
            room: Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() },
            keyboard: 0.,
            still: false,
            phone_still: false,
            tablet: false,
            pane: false,
            catch: None,
            on: None,
            zone: 0,
            turns: Vec::new(),
            behind: false,
            resting: None,
            hearing: hear::Hearing::default(),
            told: None,
            later: Vec::new(),
            parts: Parts::open(PathBuf::from(dir).join("app.json")),
            drafts: HashMap::new(),
            cache: cache.into(),
            data: dir.into(),
            device: device.into(),
            answers: ask::Answers::default(),
            queue,
            system_dark: true,
            epoch: 0,
            surfaces: HashMap::new(),
            roots: Vec::new(),
            stack: Vec::new(),
            gone: HashSet::new(),
            next: 1,
            shaper: Shaper::default(),
            sent: HashSet::new(),
            cmds: Vec::new(),
            waiting: 0,
            outside: Default::default(),
        };
        app.restyle();
        Ok(app)
    }

    pub fn style(&mut self) -> Style {
        self.parts.get::<Style>().clone()
    }

    pub fn reading(&mut self) -> f32 {
        let phone = if self.room.text > 0. { self.room.text } else { 1. };
        (self.style().scale * phone).clamp(0.8, 1.6)
    }

    pub fn grow(&self) -> f32 {
        crate::ui::text_grow(self.room.text)
    }

    pub fn set_style(&mut self, change: impl FnOnce(&mut Style)) {
        let was = self.style().mode;
        self.parts.set::<Style>(change);
        self.restyle();
        let now = self.style().mode;
        if was != now {
            self.cmd(Cmd::Theme { dark: now.dark() });
        }
    }

    fn dress(&mut self) {
        let dark = self.style().mode.dark();
        if dark.is_some() {
            self.cmd(Cmd::Theme { dark });
        }
    }

    fn restyle(&mut self) {
        let style = self.style();
        let was = std::mem::replace(&mut self.still, self.phone_still || style.less_motion);
        if was != self.still {
            self.cmd(Cmd::Still { on: self.still });
        }
        self.t = theme::theme(&style, self.system_dark);
        self.epoch += 1;
        self.dirty();
    }

    pub fn dirty(&mut self) {
        self.surfaces.values_mut().for_each(|s| s.dirty = true);
    }

    pub fn cmd(&mut self, cmd: Cmd) {
        if let Cmd::Visit { url } = &cmd
            && !crate::safe::may_visit(url)
        {
            return self.sorry("Vouy opens only web and mail links.");
        }
        if matches!(cmd, Cmd::Listen { on: true }) {
            self.hearing = hear::Hearing::default();
        }
        self.cmds.push(cmd);
    }

    pub fn tap(&mut self, tap: Tap) {
        if self.style().haptics {
            self.cmd(Cmd::Haptic { tap });
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.cmd(Cmd::Toast { text: text.into(), bad: false });
    }

    pub fn sorry(&mut self, text: impl Into<String>) {
        self.cmd(Cmd::Toast { text: text.into(), bad: true });
    }

    pub fn copy(&mut self, text: impl Into<String>) {
        self.cmd(Cmd::Copy { text: text.into() });
        self.toast("Copied");
    }

    pub fn now(&self) -> i64 {
        now()
    }

    pub fn zone(&self) -> i64 {
        self.zone_at(self.now())
    }

    pub fn zone_at(&self, at: i64) -> i64 {
        if self.demo() {
            return 0;
        }
        let past = self.turns.iter().rev().find(|t| t.at <= at).map(|t| t.after);
        past.or_else(|| self.turns.first().map(|t| t.before)).unwrap_or(self.zone).into()
    }

    pub fn coming_turns(&self) -> Vec<(i64, i64)> {
        let now = self.now();
        self.turns.iter().filter(|t| t.at > now).map(|t| (t.at, i64::from(t.after) / 60)).collect()
    }

    pub fn announce(&mut self, text: impl Into<String>) {
        let text = text.into();
        let at = std::time::Instant::now();
        if self.told.as_ref().is_some_and(|(was, when)| *was == text && at - *when < Duration::from_secs(5)) {
            return;
        }
        self.told = Some((text.clone(), at));
        self.cmd(Cmd::Announce { text });
    }

    pub fn demo(&self) -> bool {
        self.core.servers().iter().any(|s| s.id == crate::demo::ID)
    }

    pub fn servers(&self) -> Vec<ServerView> {
        self.core.servers()
    }

    pub fn here(&mut self) -> String {
        let all = self.core.servers();
        if let Some(on) = self.on.clone().filter(|on| all.iter().any(|s| s.id == *on)) {
            return on;
        }
        let want = self.parts.get::<Here>().server.clone();
        want.filter(|w| all.iter().any(|s| s.id == *w)).or_else(|| all.first().map(|s| s.id.clone())).unwrap_or_default()
    }

    pub fn on_server<R>(&mut self, server: Option<String>, f: impl FnOnce(&mut Self) -> R) -> R {
        let was = std::mem::replace(&mut self.on, server);
        let out = f(self);
        self.on = was;
        out
    }

    pub fn belong(&mut self, server: Option<String>) {
        self.on = server;
    }

    pub fn chosen(&mut self) -> String {
        self.on_server(None, |app| app.here())
    }

    pub fn folder(&mut self) -> Option<String> {
        let here = self.here();
        self.parts.get::<Here>().folders.get(&here).cloned()
    }

    pub fn keep_folder(&mut self, server: &str, cwd: &str) {
        self.parts.set::<Here>(|h| {
            h.folders.insert(server.into(), cwd.into());
        });
    }

    pub fn give_back(&mut self, key: &str, old: &Draft) {
        let gone = owner(key).is_some_and(|server| !self.servers().iter().any(|s| s.id == server));
        if !gone {
            self.draft(key).give_back(old);
        }
    }

    pub fn go_to_server(&mut self, id: &str) {
        if self.chosen() != id {
            let d = self.draft("new");
            if !d.ready() {
                d.server = None;
                d.cwd = None;
            }
        }
        self.parts.set::<Here>(|h| h.server = Some(id.into()));
        self.dirty();
    }

    pub fn remove_server(&mut self, id: &str) {
        self.core.remove_server(id.into());
        self.answers.drop_server(id);
        self.drafts.retain(|k, d| owner(k) != Some(id) && d.server.as_deref() != Some(id));
        let here = self.parts.get::<Here>();
        if here.server.as_deref() == Some(id) || here.folders.contains_key(id) {
            self.parts.set::<Here>(|h| {
                h.server.take_if(|s| s == id);
                h.folders.remove(id);
            });
        }
        crate::screens::dropped(id, self);
        let _ = std::fs::remove_dir_all(self.cache.join("code"));
        let _ = std::fs::remove_file(self.cache.join("Vouy chats.md"));
        for e in std::fs::read_dir(&self.cache).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with("crew-") {
                let _ = std::fs::remove_file(e.path());
            }
        }
        self.dirty();
    }

    pub fn tasks(&self) -> Vec<TaskRow> {
        self.core.tasks()
    }

    pub fn rows(&self) -> Arc<[TaskRow]> {
        self.core.rows()
    }

    pub fn task(&self, id: &str) -> Option<Arc<Task>> {
        self.core.open_task(id.into()).ok()
    }

    pub fn draft(&mut self, key: &str) -> &mut Draft {
        if self.drafts.len() > 64 && !self.drafts.contains_key(key) {
            self.drafts.retain(|_, d| *d != Draft::default());
        }
        self.drafts.entry(key.into()).or_default()
    }

    pub fn get<T: DeserializeOwned + Send + Sync + 'static>(&mut self, op: &str, args: Value) -> Asked<T> {
        let server = self.here();
        self.get_at(&server, op, args)
    }

    pub fn get_at<T: DeserializeOwned + Send + Sync + 'static>(&mut self, server: &str, op: &str, args: Value) -> Asked<T> {
        if server.is_empty() {
            return Asked { data: None, error: Some("Connect your server first.".into()), busy: false };
        }
        let key = ask::name(server, op, &args);
        let (asked, wants) = self.answers.read(&key, now());
        self.fetch(server, op, args, key, wants);
        asked
    }

    pub fn get_once<T: DeserializeOwned + Send + Sync + 'static>(&mut self, op: &str, args: Value) -> Asked<T> {
        let server = self.here();
        if server.is_empty() {
            return self.get_at(&server, op, args);
        }
        let key = ask::name(&server, op, &args);
        let (asked, wants) = self.answers.read_once(&key, now());
        self.fetch(&server, op, args, key, wants);
        asked
    }

    fn fetch(&mut self, server: &str, op: &str, args: Value, key: String, wants: bool) {
        if wants {
            let (queue, wait, late) = (self.queue.clone(), key.clone(), ask::SLOW + Duration::from_millis(500));
            self.core.handle().spawn(async move {
                tokio::time::sleep(late).await;
                queue.post(Box::new(move |app| {
                    if app.answers.waits_long(&wait) {
                        app.dirty();
                    }
                }));
            });
            let work = self.core.call(server, with_op(args, op));
            self.spawn(work, move |app, got| {
                let why = got.as_ref().err().filter(|_| app.answers.empty(&key)).cloned();
                let changed = app.answers.store(&key, got, now());
                if changed {
                    app.dirty();
                    why.into_iter().for_each(|w| app.announce(w));
                }
            });
        }
    }

    pub fn guess(&mut self, op: &str, args: &Value, change: impl FnOnce(&mut Value)) {
        let server = self.here();
        self.guess_at(&server, op, args, change);
    }

    pub fn guess_at(&mut self, server: &str, op: &str, args: &Value, change: impl FnOnce(&mut Value)) {
        self.answers.change(&ask::name(server, op, args), change);
        self.dirty();
    }

    pub fn guess_hold(&mut self, server: &str, area: &str) -> Vec<String> {
        self.answers.hold(server, area)
    }

    pub fn guess_done(&mut self, keys: &[String], ok: bool) {
        if self.answers.settle(keys, ok) {
            self.dirty();
        }
    }

    pub fn forget(&mut self, area: &str) {
        let server = self.here();
        self.forget_at(&server, area);
    }

    pub fn forget_at(&mut self, server: &str, area: &str) {
        self.answers.forget(server, area);
        self.dirty();
    }

    pub fn spawn<T: Send + 'static>(&mut self, work: impl Future<Output = T> + Send + 'static, then: impl FnOnce(&mut Self, T) + Send + 'static) {
        let queue = self.queue.clone();
        let on = self.on.clone();
        self.waiting += 1;
        self.core.handle().spawn(async move {
            let got = work.await;
            queue.post(Box::new(move |app| {
                app.waiting -= 1;
                app.on_server(on, |app| then(app, got));
            }));
        });
    }

    pub fn secret(&self, name: &str) -> Option<String> {
        self.queue.host.key_get(name.into())
    }

    pub fn keep_secret(&self, name: &str, value: &str) -> bool {
        self.queue.host.key_set(name.into(), value.into())
    }

    pub fn soon(&mut self, ms: u64, then: impl FnOnce(&mut Self) + Send + 'static) {
        self.spawn(async move { tokio::time::sleep(Duration::from_millis(ms)).await }, move |app, ()| then(app));
    }

    pub fn at_top(&self) -> Option<u32> {
        self.stack.last().copied()
    }

    fn visible(&self) -> Vec<u32> {
        let from = self.stack.iter().rposition(|id| self.surfaces.get(id).is_some_and(|s| !s.how.over())).unwrap_or(0);
        self.stack[from..].to_vec()
    }

    pub fn wide(&self) -> bool {
        self.room.w >= 900.
    }

    fn rewide(&mut self) {
        let ids: Vec<u32> = self.surfaces.iter().filter(|(_, s)| matches!(s.route, Some(Route::Tasks | Route::Task(_)))).map(|(id, _)| *id).collect();
        for id in ids {
            let Some((route, server)) = self.surfaces.get(&id).and_then(|s| Some((s.route.clone()?, s.server.clone()))) else { continue };
            self.with(id, |s, cx| s.close(cx));
            let screen = self.on_server(server, |app| app.build(&route));
            if let Some(s) = self.surfaces.get_mut(&id) {
                s.screen = screen;
                s.last = None;
                s.dirty = true;
            }
            self.with(id, |s, cx| s.open(cx));
        }
    }

    fn build(&mut self, route: &Route) -> Box<dyn Screen> {
        crate::screens::wide(route, self).unwrap_or_else(|| route.build())
    }

    pub fn open(&mut self, route: Route) {
        let server = route.server().or_else(|| self.on.clone());
        if let Some(caught) = self.catch.as_mut() {
            return caught.push((route, server));
        }
        let how = route.how();
        if self.at_top().and_then(|id| self.surfaces.get(&id)).is_some_and(|s| s.route.as_ref() == Some(&route) && (how == How::Root || server.is_none() || s.server == server)) {
            return;
        }
        if how == How::Root {
            return self.on_server(None, |app| app.root(route));
        }
        self.on_server(server, |app| {
            let screen = app.build(&route);
            app.put(Some(route), how, screen);
        });
    }

    pub fn open_at(&mut self, server: &str, route: Route) {
        self.on_server(Some(server.to_string()), |app| app.open(route));
    }

    pub fn present(&mut self, screen: impl Screen, how: How) {
        self.put(None, how, Box::new(screen));
    }

    fn put(&mut self, route: Option<Route>, how: How, screen: Box<dyn Screen>) -> u32 {
        let id = self.next;
        self.next += 1;
        let ease = Ease::None;
        let server = self.on.clone();
        self.surfaces.insert(id, Surface { route, server, how, screen, canvas: Canvas::default(), last: None, dirty: true, ease, dark: None, again: None });
        if how != How::Root {
            self.stack.push(id);
        }
        self.with(id, |s, cx| s.open(cx));
        self.draw(id);
        if let Some(s) = self.surfaces.get(&id) {
            let (dark, swipe) = (s.screen.dark(self), s.screen.swipes());
            if how != How::Root {
                self.rest_keys(id, how.over());
                self.cmd(Cmd::Open { surface: id, how, dark, swipe });
            }
        }
        id
    }

    fn rest_keys(&mut self, id: u32, over: bool) {
        let under = self.stack.iter().rev().copied().find(|s| *s != id);
        let types = self.surfaces.get(&id).is_some_and(|s| s.canvas.list().iter().any(|i| matches!(i.kind, crate::ui::Kind::Input { focus: true, .. })));
        if self.keyboard > 0. && !types {
            self.resting = under.filter(|_| over);
            self.cmd(Cmd::Blur);
        }
    }

    fn root(&mut self, route: Route) {
        let old: Vec<u32> = self.stack.iter().skip(1).copied().collect();
        old.into_iter().rev().for_each(|id| self.close_one(id));
        let found = self.roots.iter().copied().find(|id| self.surfaces.get(id).is_some_and(|s| s.route.as_ref() == Some(&route)));
        let id = found.unwrap_or_else(|| {
            let screen = self.build(&route);
            let id = self.put(Some(route), How::Root, screen);
            self.roots.push(id);
            id
        });
        let surfaces = &self.surfaces;
        self.stack.retain(|s| *s != id && surfaces.get(s).is_some_and(|x| x.how != How::Root));
        self.stack.insert(0, id);
        self.draw(id);
        self.rest_keys(id, false);
        let dark = self.surfaces.get(&id).is_none_or(|s| s.screen.dark(self));
        self.cmd(Cmd::Root { surface: id, dark });
    }

    fn close_one(&mut self, id: u32) {
        self.stack.retain(|s| *s != id);
        self.cmd(Cmd::Close { surface: id });
        self.drop_one(id);
    }

    fn drop_one(&mut self, id: u32) {
        self.stack.retain(|s| *s != id);
        match self.surfaces.remove(&id) {
            Some(mut s) => self.on_server(s.server.take(), |app| {
                s.screen.close(&mut Cx { app, at: id });
                crate::screens::write::left(app, id);
            }),
            None => _ = self.gone.insert(id),
        }
        self.dirty();
    }

    pub fn close_from(&mut self, id: u32) {
        let Some(at) = self.stack.iter().position(|s| *s == id).filter(|at| *at > 0) else { return };
        let old = self.stack[at..].to_vec();
        old.into_iter().rev().for_each(|id| self.close_one(id));
    }

    pub fn close_over(&mut self) {
        while let Some(id) = self.at_top().filter(|id| self.surfaces.get(id).is_none_or(|s| s.how.over()) && self.stack.len() > 1) {
            self.close_one(id);
        }
    }

    fn with<R>(&mut self, id: u32, f: impl FnOnce(&mut dyn Screen, &mut Cx) -> R) -> Option<R> {
        let mut s = self.surfaces.remove(&id)?;
        let out = self.on_server(s.server.clone(), |app| {
            let out = f(&mut *s.screen, &mut Cx { app, at: id });
            s.server = app.on.clone();
            if app.gone.remove(&id) {
                s.screen.close(&mut Cx { app, at: id });
            } else {
                app.surfaces.insert(id, s);
            }
            out
        });
        Some(out)
    }

    fn run(&mut self, id: u32, act: &Act, said: &Said) {
        self.with(id, |s, cx| {
            let any: &mut dyn Any = s;
            act(any, cx, said);
        });
        self.dirty();
    }

    fn draw(&mut self, id: u32) {
        let Some(mut s) = self.surfaces.remove(&id) else { return };
        s.dirty = false;
        let phone = self.t;
        if s.screen.night() {
            self.t = phone.as_dark();
        }
        let node = self.on_server(s.server.clone(), |app| {
            let node = s.screen.view(&mut Cx { app, at: id });
            s.server = app.on.clone();
            node
        });
        self.t = phone;
        self.paint(id, &mut s, node);
        self.surfaces.insert(id, s);
    }

    fn paint(&mut self, id: u32, s: &mut Surface, node: Node) {
        let mut font = base_font(if s.screen.night() { self.t.as_dark().text } else { self.t.text });
        font.mono = Some(self.t.mono);
        font.grow = Some(self.grow());
        font.bold = Some(self.room.bold);
        let mut patch = s.canvas.draw(&node, self.room.w, self.room.h, &font, self.epoch, &mut self.shaper);
        s.last = Some(node);
        patch.shapes = s.canvas.shapes(&patch, &mut self.sent);
        patch.ease = std::mem::take(&mut s.ease);
        let dark = s.screen.dark(self);
        if s.dark.replace(dark).is_some_and(|was| was != dark) {
            self.cmd(Cmd::Bars { surface: id, dark });
        }
        if patch.order.is_some() || !patch.put.is_empty() || !patch.gone.is_empty() || !patch.nudges.is_empty() {
            self.cmd(Cmd::Draw { surface: id, patch });
        }
    }

    fn redraw(&mut self, id: u32) {
        let Some(mut s) = self.surfaces.remove(&id) else { return };
        if let Some(node) = s.last.take() {
            self.paint(id, &mut s, node);
        }
        self.surfaces.insert(id, s);
    }

    fn flush(&mut self) -> Vec<Cmd> {
        if self.parts.broke() {
            self.sorry("Vouy could not save that on this phone. Free some space and try again.");
        }
        for _ in 0..6 {
            let old: Vec<u32> = self.visible().into_iter().filter(|id| self.surfaces.get(id).is_some_and(|s| s.dirty)).collect();
            if old.is_empty() {
                break;
            }
            old.into_iter().for_each(|id| self.draw(id));
        }
        for (surface, what) in std::mem::take(&mut self.later) {
            let items = self.surfaces.get(&surface).map(|s| s.canvas.list()).unwrap_or_default();
            let found = items.iter().find(|i| match what {
                Late::End => matches!(i.kind, crate::ui::Kind::Scroll { end: true, .. }),
                Late::Web(_) => matches!(i.kind, crate::ui::Kind::Web { .. }),
            });
            let Some(item) = found.map(|i| i.id) else { continue };
            self.cmd(match what {
                Late::End => Cmd::ScrollTo { surface, item, at: f32::MAX, ease: true },
                Late::Web(step) => Cmd::Web { surface, item, step },
            });
        }
        std::mem::take(&mut self.cmds)
    }

    fn work(&mut self) {
        loop {
            let jobs = self.queue.take();
            if jobs.is_empty() {
                break;
            }
            jobs.into_iter().for_each(|j| j(self));
        }
    }

    pub fn event(&mut self, event: Event) -> Vec<Cmd> {
        self.work();
        match event {
            Event::Start { room, dark, still, tablet, zone, screen } => {
                (self.room, self.system_dark, self.phone_still, self.tablet, self.zone) = (room, dark, still, tablet, zone);
                self.core.on_foreground();
                self.restyle();
                self.dress();
                match screen {
                    Some(name) => crate::screens::preview(&name, self),
                    None => {
                        if self.core.servers().is_empty() {
                            self.open(Route::Welcome);
                        } else {
                            self.open(Route::Home);
                        }
                        crate::screens::heard(&Event::Start { room, dark, still, tablet, zone, screen: None }, self);
                        crate::screens::outside::start(self);
                    }
                }
            }
            Event::Room { room } => {
                let was = self.wide();
                self.room = room;
                if was != self.wide() {
                    self.rewide();
                }
                self.epoch += 1;
                self.dirty();
            }
            Event::Dark { on } => {
                self.system_dark = on;
                self.restyle();
            }
            Event::Still { on } => {
                self.phone_still = on;
                self.restyle();
            }
            Event::Zone { seconds } => {
                self.zone = seconds;
                crate::screens::heard(&Event::Zone { seconds }, self);
                self.dirty();
            }
            Event::Turns { turns } => {
                self.turns = turns;
                self.dirty();
            }
            Event::Keyboard { h } => {
                self.keyboard = h;
                self.dirty();
                self.surfaces.values_mut().for_each(|s| s.ease = Ease::Keyboard);
            }
            Event::Woke => crate::screens::outside::woke(self),
            Event::Front => {
                self.behind = false;
                self.core.on_foreground();
                crate::screens::heard(&Event::Front, self);
                crate::screens::outside::front(self, true);
                self.each(&Event::Front);
            }
            Event::Back => {
                crate::screens::heard(&Event::Back, self);
                crate::screens::outside::front(self, false);
                self.each(&Event::Back);
                self.behind = true;
                let call = crate::screens::calling();
                self.core.on_background(call);
                if call {
                    crate::screens::unseen(self);
                }
            }
            Event::Did { surface, item, what } => self.did(surface, item, what),
            Event::Peek { surface } => {
                if self.surfaces.get(&surface).is_some_and(|s| s.dirty) {
                    self.draw(surface);
                }
            }
            Event::Gone { surface } => self.drop_one(surface),
            Event::Url { url } => crate::screens::url(&url, self),
            Event::Note { id, action, text } => crate::screens::note(&id, &action, &text, self),
            event @ (Event::Heard { .. } | Event::HeardError { .. } | Event::Spoke) => {
                let event = match event {
                    Event::Heard { text, done } => Event::Heard { text: self.hearing.take(&text), done },
                    event => event,
                };
                crate::screens::heard(&event, self);
                if let Some(id) = self.at_top() {
                    self.with(id, |s, cx| s.event(cx, &event));
                }
                self.dirty();
            }
            event @ (Event::Token { .. } | Event::LiveToken { .. } | Event::Allowed { .. } | Event::Unlocked { .. }) => {
                crate::screens::heard(&event, self);
                self.each(&event);
            }
            event => {
                if let Some(id) = self.at_top() {
                    self.with(id, |s, cx| s.event(cx, &event));
                }
                self.dirty();
            }
        }
        crate::screens::tick(self);
        self.flush()
    }

    fn each(&mut self, event: &Event) {
        for id in self.stack.clone() {
            self.with(id, |s, cx| s.event(cx, event));
        }
        self.dirty();
    }

    fn did(&mut self, surface: u32, item: u64, what: Did) {
        let mut said = Said::default();
        let on = match what {
            Did::Tap => On::Tap,
            Did::TapAt { x, y } => {
                (said.drag.x, said.drag.y) = (x, y);
                said.n = self.surfaces.get(&surface).and_then(|s| s.canvas.piece_at(item, x, y)).map_or(0., |i| i as f32 + 1.);
                On::Tap
            }
            Did::Hold => On::Hold,
            Did::Swipe { n } => On::Swipe(n),
            Did::More { n } => On::More(n),
            Did::Drag { drag } => {
                said.drag = drag;
                On::Drag
            }
            Did::Pinch { drag } => {
                said.drag = drag;
                On::Pinch
            }
            Did::Text { text } => {
                said.text = text;
                On::Text
            }
            Did::Submit => On::Submit,
            Did::Focus { on } => {
                said.on = on;
                On::Focus
            }
            Did::Toggle { on } => {
                said.on = on;
                On::Toggle
            }
            Did::Roll { at, hand } => {
                said.n = at;
                let Some(s) = self.surfaces.get_mut(&surface) else { return };
                if s.canvas.rolled(item, at, hand) && !s.dirty {
                    self.redraw(surface);
                }
                said.on = self.surfaces.get(&surface).is_none_or(|s| s.canvas.at_end(item));
                On::Scrolled
            }
            Did::Top => On::Top,
            Did::End => On::End,
            Did::Pull => On::Pull,
            Did::Scan { text } => {
                said.text = text;
                On::Scan
            }
            Did::Page { url, title, loading, back, forward, night } => {
                (said.text, said.more, said.on) = (url, title, loading);
                said.n = f32::from(u8::from(back) + 2 * u8::from(forward) + 4 * u8::from(night));
                On::Page
            }
            Did::Broke { url, code } => {
                (said.text, said.n, said.web) = (url, code as f32, Web::Broke);
                On::Page
            }
            Did::Console { level, text } => {
                (said.more, said.text, said.web) = (level, text, Web::Console);
                On::Page
            }
            Did::Part { path, text } => {
                (said.more, said.text, said.web) = (path, text, Web::Part);
                On::Page
            }
            Did::Snapshot { path } => {
                (said.text, said.web) = (path, Web::Snapshot);
                On::Page
            }
            Did::Link { url } => {
                if url.trim_start().to_ascii_lowercase().starts_with("file:") {
                    return;
                }
                said.text = url.clone();
                if self.surfaces.get(&surface).is_none_or(|s| s.canvas.act(item, On::Link).is_none()) {
                    return self.cmd(Cmd::Visit { url });
                }
                On::Link
            }
        };
        let found = self.surfaces.get(&surface).and_then(|s| if on == On::Toggle { s.canvas.act_up(item, on) } else { s.canvas.act(item, on) });
        let Some(act) = found else { return };
        self.run(surface, &act, &said);
    }

    pub fn settle(&mut self, most: Duration) -> Vec<Cmd> {
        let end = Instant::now() + most;
        let mut quiet = Instant::now();
        let mut out = self.flush();
        while Instant::now() < end {
            let jobs = self.queue.take();
            if !jobs.is_empty() || self.waiting > 0 {
                quiet = Instant::now();
            }
            jobs.into_iter().for_each(|j| j(self));
            out.extend(self.flush());
            if quiet.elapsed() > Duration::from_millis(60) {
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        out
    }

    pub fn layers(&self, assets: &str) -> Vec<String> {
        self.visible()
            .iter()
            .filter_map(|id| self.surfaces.get(id))
            .map(|s| body(&s.canvas.list(), &Place { assets, offset: &|item| s.canvas.offset(item) }))
            .collect()
    }

    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn top_canvas(&self) -> Option<&Canvas> {
        self.surfaces.get(&self.at_top()?).map(|s| &s.canvas)
    }

    pub fn top_dark(&self) -> bool {
        self.at_top().and_then(|id| self.surfaces.get(&id)).map_or(self.t.dark, |s| s.screen.dark(self))
    }

    pub fn press(&mut self, words: &str) -> bool {
        let Some(id) = self.at_top() else { return false };
        let Some(item) = self.surfaces.get(&id).and_then(|s| s.canvas.find(words)) else { return false };
        let on = self.surfaces.get(&id).is_some_and(|s| s.canvas.act(item, On::Tap).is_some());
        self.did(id, item, if on { Did::Tap } else { Did::Toggle { on: true } });
        self.dirty();
        let cmds = self.flush();
        self.cmds.extend(cmds);
        true
    }

    pub fn from_web(&mut self, what: Did) -> bool {
        let Some(id) = self.at_top() else { return false };
        let found = self.surfaces.get(&id).and_then(|s| s.canvas.list().into_iter().find(|i| matches!(i.kind, crate::ui::Kind::Web { .. })));
        let Some(item) = found else { return false };
        self.did(id, item.id, what);
        self.dirty();
        let cmds = self.flush();
        self.cmds.extend(cmds);
        true
    }

    pub fn faults(&mut self) -> Vec<String> {
        std::mem::take(&mut self.answers.faults)
    }

    pub fn refused(&mut self) -> Vec<String> {
        std::mem::take(&mut self.answers.refused)
    }

    pub fn waiting(&self) -> usize {
        self.waiting
    }

    pub fn asking(&self) -> Vec<String> {
        self.answers.busy()
    }

    pub fn top_route(&self) -> Option<Route> {
        self.surfaces.get(&self.at_top()?)?.route.clone()
    }

    fn mend(&mut self) -> Vec<Cmd> {
        let lost: Vec<u32> = self.stack.iter().copied().filter(|id| !self.surfaces.contains_key(id)).collect();
        for id in lost {
            self.stack.retain(|s| *s != id);
            self.cmds.push(Cmd::Close { surface: id });
        }
        self.roots.retain(|id| self.surfaces.contains_key(id));
        if self.stack.is_empty() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.open(Route::Home)));
        }
        self.sorry("Something went wrong on that screen.");
        std::mem::take(&mut self.cmds)
    }
}

fn with_op(args: Value, op: &str) -> Value {
    let mut ask = if args.is_object() { args } else { json!({}) };
    ask["op"] = json!(op);
    ask
}

impl Cx<'_> {
    pub fn back(&mut self) {
        let at = self.at;
        self.app.close_from(at);
    }

    pub fn covered(&self) -> bool {
        self.app.at_top() != Some(self.at)
    }

    pub fn uncovered(&mut self) -> bool {
        let back = !self.covered() && self.app.resting == Some(self.at);
        if back {
            self.app.resting = None;
        }
        back
    }

    pub fn swap(&mut self, route: Route) {
        self.back();
        self.app.open(route);
    }

    pub fn ease(&mut self, ease: Ease) {
        let ease = if self.app.still { Ease::None } else { ease };
        self.app.surfaces.values_mut().for_each(|s| s.ease = ease);
        self.app.dirty();
    }

    pub fn post<S: Screen>(&mut self, op: &str, args: Value, then: impl FnOnce(&mut S, &mut Cx, Result<Value, String>) + Send + 'static) {
        let server = self.here();
        self.post_at(&server, op, args, then);
    }

    pub fn post_at<S: Screen>(
        &mut self,
        server: &str,
        op: &str,
        args: Value,
        then: impl FnOnce(&mut S, &mut Cx, Result<Value, String>) + Send + 'static,
    ) {
        let work = self.core.call(server, with_op(args, op));
        let (server, area) = (server.to_string(), op.split('.').next().unwrap_or(op).to_string());
        let held = self.app.guess_hold(&server, &area);
        self.finish(work, move |s: Option<&mut S>, cx, got| {
            cx.app.guess_done(&held, got.is_ok());
            cx.answers.forget(&server, &area);
            if let Some(s) = s {
                then(s, cx, got);
            }
        });
    }

    pub fn save(&mut self, op: &str, args: Value) {
        let server = self.here();
        let work = self.core.call(&server, with_op(args, op));
        let area = op.split('.').next().unwrap_or(op).to_string();
        let held = self.app.guess_hold(&server, &area);
        self.app.spawn(work, move |app, got| {
            app.guess_done(&held, got.is_ok());
            app.answers.forget(&server, &area);
            if let Err(why) = got {
                app.sorry(why);
            }
            app.dirty();
        });
    }

    pub fn wait<S: Screen, T: Send + 'static>(
        &mut self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(&mut S, &mut Cx, T) + Send + 'static,
    ) {
        self.finish(work, move |s: Option<&mut S>, cx, got| {
            if let Some(s) = s {
                then(s, cx, got);
            }
        });
    }

    pub fn finish<S: Screen, T: Send + 'static>(
        &mut self,
        work: impl Future<Output = T> + Send + 'static,
        then: impl FnOnce(Option<&mut S>, &mut Cx, T) + Send + 'static,
    ) {
        let at = self.at;
        self.app.spawn(work, move |app, got| {
            let on = app.on.clone();
            let mut left = Some((then, got));
            app.with(at, |s, cx| {
                if let Some(s) = panes::pick::<S>(s)
                    && let Some((then, got)) = left.take()
                {
                    cx.app.on_server(on, |app| then(Some(s), &mut Cx { app, at }, got));
                }
            });
            if let Some((then, got)) = left {
                then(None, &mut Cx { app, at }, got);
            }
            app.dirty();
        });
    }

    pub fn after<S: Screen>(&mut self, ms: u64, then: impl FnOnce(&mut S, &mut Cx) + Send + 'static) {
        self.wait(async move { tokio::time::sleep(Duration::from_millis(ms)).await }, move |s: &mut S, cx, ()| then(s, cx));
    }

    pub fn again(&mut self, ms: u64) {
        let (at, when) = (self.at, Instant::now() + Duration::from_millis(ms));
        let queue = self.queue.clone();
        self.core.handle().spawn(async move {
            tokio::time::sleep_until(when.into()).await;
            queue.post(Box::new(move |app| {
                if let Some(s) = app.surfaces.get_mut(&at)
                    && s.again.is_none_or(|last| when.saturating_duration_since(last) > Duration::from_millis(ms / 2))
                {
                    s.again = Some(when);
                    s.dirty = true;
                }
            }));
        });
    }

    pub fn under<S: Screen>(&mut self, f: impl FnOnce(&mut S, &mut Cx)) -> bool {
        let mut found = None;
        for id in self.stack.clone().into_iter().rev() {
            if self.app.surfaces.get_mut(&id).is_some_and(|s| panes::pick::<S>(&mut *s.screen).is_some()) {
                found = Some(id);
                break;
            }
        }
        let Some(id) = found else { return false };
        self.app
            .with(id, |s, cx| {
                if let Some(s) = panes::pick::<S>(s) {
                    f(s, cx);
                }
            })
            .is_some()
    }

    pub fn scroll_to_end(&mut self) {
        let at = self.at;
        self.later.push((at, Late::End));
    }

    pub fn blur(&mut self) {
        self.cmd(Cmd::Blur);
    }

    pub fn pulled(&mut self) {
        let surface = self.at;
        self.cmd(Cmd::Pulled { surface });
    }

    pub fn web(&mut self, step: WebStep) {
        let at = self.at;
        self.later.push((at, Late::Web(step)));
    }
}

#[derive(uniffi::Object)]
pub struct Vouy {
    app: Mutex<App>,
}

impl Vouy {
    fn app(&self) -> MutexGuard<'_, App> {
        self.app.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum StartError {
    #[error("{reason}")]
    Failed { reason: String },
}

#[uniffi::export]
impl Vouy {
    #[uniffi::constructor]
    pub fn new(host: Arc<dyn Host>, dir: String, cache: String, device: String) -> Result<Arc<Self>, StartError> {
        #[cfg(not(test))]
        static QUIET: std::sync::Once = std::sync::Once::new();
        #[cfg(not(test))]
        QUIET.call_once(|| {
            std::panic::set_hook(Box::new(|info| {
                let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
                eprintln!("vouy: something broke at {at}");
            }));
        });
        let app = App::new(host, &dir, &cache, &device).map_err(|e| StartError::Failed { reason: e.to_string() })?;
        Ok(Arc::new(Self { app: Mutex::new(app) }))
    }

    pub fn event(&self, event: Event) -> Vec<Cmd> {
        let mut app = self.app();
        match std::panic::catch_unwind(AssertUnwindSafe(|| app.event(event))) {
            Ok(cmds) => cmds,
            Err(_) => app.mend(),
        }
    }

    pub fn fonts(&self) -> Vec<Vec<u8>> {
        crate::ui::text::font_files()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Node, div};

    struct Quiet;

    impl Host for Quiet {
        fn wake(&self) {}

        fn measure(&self, text: String, _: bool, size: f32) -> f32 {
            text.chars().count() as f32 * size * 0.6
        }

        fn key_get(&self, _: String) -> Option<String> {
            None
        }

        fn key_set(&self, _: String, _: String) -> bool {
            true
        }

        fn key_remove(&self, _: String) {}
    }

    fn asking_for_the_cursor(app: &App) -> Vec<u32> {
        let asks = |c: &Canvas| c.list().iter().any(|i| matches!(i.kind, crate::ui::Kind::Input { focus: true, .. }));
        app.stack.iter().copied().filter(|id| app.surfaces.get(id).is_some_and(|s| asks(&s.canvas))).collect()
    }

    fn drawn(name: &str, text: f32, bold: bool) -> Vec<crate::ui::Item> {
        let dir = std::env::temp_dir().join(format!("vouy-text-{}-{name}-{text}-{bold}", std::process::id()));
        let at = dir.display().to_string();
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., text, bold, ..Default::default() };
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some(name.into()) });
        app.settle(std::time::Duration::from_millis(300));
        let items = app.top_canvas().map(|c| c.list().iter().map(|i| (**i).clone()).collect()).unwrap_or_default();
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
        items
    }

    #[test]
    fn normal_text_size_changes_nothing() {
        for name in ["XHome", "XSettings", "XTask", "XWriteNew"] {
            let plain = drawn(name, 0., false);
            assert!(!plain.is_empty(), "{name} draws");
            assert!(plain == drawn(name, 1., false), "{name} moves at text size 1");
            assert!(plain != drawn(name, 1.3, false), "{name} follows a bigger text size");
            assert!(plain != drawn(name, 1., true), "{name} follows bold text");
        }
    }

    #[test]
    fn only_the_top_page_asks_for_the_cursor() {
        let dir = std::env::temp_dir().join(format!("vouy-cursor-{}", std::process::id()));
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        let task = format!("{}/button", crate::demo::ID);
        let wait = std::time::Duration::from_millis(300);
        for (from, opens, key) in [(Route::Write, "", "new".to_string()), (Route::Task(task.clone()), "Tell Vouy more", task.clone()), (Route::Everyone, "Message everyone", format!("{}/everyone", crate::demo::ID))] {
            for over in [Route::Who, Route::Attach(key.clone()), Route::Model(key.clone()), Route::TaskMenu(task.clone()), Route::NewMate] {
                let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
                app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XHome".into()) });
                app.settle(wait);
                app.open(from.clone());
                app.settle(wait);
                if !opens.is_empty() {
                    assert!(app.press(opens), "{from:?} has no {opens:?}");
                    app.settle(wait);
                }
                assert_eq!(asking_for_the_cursor(&app), [app.at_top().unwrap()], "{from:?} wants the cursor when it opens");
                app.event(Event::Keyboard { h: 336. });
                app.open(over.clone());
                let said = app.event(Event::Keyboard { h: 336. });
                let top = app.at_top().unwrap();
                assert!(asking_for_the_cursor(&app).iter().all(|id| *id == top), "{over:?} over {from:?}");
                assert!(said.iter().any(|c| matches!(c, Cmd::Blur)), "{over:?} over {from:?} puts the keyboard away");
                app.event(Event::Keyboard { h: 0. });
                app.settle(wait);
                app.close_from(top);
                app.event(Event::Keyboard { h: 0. });
                app.settle(wait);
                assert_eq!(asking_for_the_cursor(&app), [app.at_top().unwrap()], "{from:?} takes the cursor back after {over:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_server_not_agreed_to_is_asked_about_when_the_app_opens() {
        let dir = std::env::temp_dir().join(format!("vouy-agree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        let saved = serde_json::json!([{"id": "far", "url": "vouy://127.0.0.1:1/?pin=p", "name": "Mac", "provider": "claude", "agreed": false}]);
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        for (button, first) in [("Agree and connect", Route::Home), ("Cancel", Route::Welcome)] {
            std::fs::write(dir.join("servers.json"), saved.to_string()).expect("a saved server");
            let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
            let cmds = app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
            let top = app.at_top().unwrap();
            assert_eq!(app.depth(), 2, "the question sits over Home");
            assert!(app.surfaces.get(&top).is_some_and(|s| matches!(s.route, Some(Route::Confirm(_)))));
            assert!(cmds.iter().any(|c| matches!(c, Cmd::Open { surface, .. } if *surface == top)));
            let item = app.surfaces[&top].canvas.find(button).unwrap_or_else(|| panic!("no {button:?}"));
            let cmds = app.event(Event::Did { surface: top, item, what: Did::Tap });
            assert!(cmds.iter().any(|c| matches!(c, Cmd::Close { surface } if *surface == top)), "{button:?} closes the question");
            assert_eq!(app.depth(), 1);
            assert_eq!(app.surfaces[&app.at_top().unwrap()].route, Some(first));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn turning_an_ipad_leaves_nothing_behind() {
        let dir = std::env::temp_dir().join(format!("vouy-turn-{}", std::process::id()));
        let at = dir.display().to_string();
        let tall = Room { w: 834., h: 1194., top: 24., bottom: 20., ..Default::default() };
        let long = Room { w: 1194., h: 834., ..tall };
        let wait = std::time::Duration::from_millis(300);
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        app.event(Event::Start { room: tall, dark: true, still: true, tablet: true, zone: 0, screen: Some("XHome".into()) });
        app.settle(wait);
        let id = format!("{}/button", crate::demo::ID);
        app.open(Route::Task(id.clone()));
        app.settle(wait);
        let task = app.task(&id).expect("a sample task");
        assert_eq!(task.watchers(), 1);
        for _ in 0..3 {
            app.event(Event::Room { room: long });
            app.settle(wait);
            assert_eq!(task.watchers(), 1, "turned on its side");
            app.event(Event::Room { room: tall });
            app.settle(wait);
            assert_eq!(task.watchers(), 1, "turned back");
        }
        app.close_from(app.at_top().unwrap());
        app.settle(wait);
        assert_eq!(task.watchers(), 0);
        let read = app.tasks().into_iter().map(|r| r.id).find(|id| {
            app.open(Route::Task(id.clone()));
            app.settle(wait);
            let read = app.press("Read out loud");
            if !read {
                app.close_from(app.at_top().unwrap());
            }
            read
        });
        assert!(read.is_some(), "an answer can be read out loud");
        app.settle(wait);
        let cmds = app.event(Event::Room { room: long });
        assert!(cmds.iter().any(|c| matches!(c, Cmd::Hush)), "the voice stops when its page is built again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_scan_page_looks_from_the_start() {
        let dir = std::env::temp_dir().join(format!("vouy-scan-{}", std::process::id()));
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
        app.open(Route::Scan);
        let look = |app: &App| {
            app.top_canvas()
                .and_then(|c| {
                    c.list().into_iter().find_map(|i| match i.kind {
                        crate::ui::Kind::Camera { scan, on, light } => Some((scan, on, light)),
                        _ => None,
                    })
                })
                .expect("a camera")
        };
        assert_eq!(look(&app), (true, true, false));
        assert!(app.press("Light on"));
        assert_eq!(look(&app), (true, true, true));
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Long {
        rows: bool,
    }

    fn many_lines() -> String {
        (0..900).map(|n| format!("line {n} of a long file")).collect::<Vec<_>>().join("\n")
    }

    impl Screen for Long {
        fn view(&mut self, _: &mut Cx) -> Node {
            let make = || crate::ui::text(many_lines()).mono().font(14., 21.).nowrap().can_pick();
            let list = crate::ui::scroll().inset(0.).key("list");
            let list = if self.rows { list.child(crate::ui::later("one", 1, make)) } else { list.child(make()) };
            div().inset(0.).child(list)
        }
    }

    #[test]
    fn long_text_is_drawn_in_short_parts_near_the_screen() {
        let dir = std::env::temp_dir().join(format!("vouy-long-{}", std::process::id()));
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        for rows in [false, true] {
            let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
            app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XHome".into()) });
            app.present(Long { rows }, How::Push);
            let id = app.at_top().unwrap();
            app.settle(std::time::Duration::from_millis(100));
            let texts = |app: &App| -> Vec<(f32, f32, usize, usize, bool)> {
                let whole = many_lines();
                app.top_canvas()
                    .map(|c| c.list())
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|i| match &i.kind {
                        crate::ui::Kind::Text { runs, copy, .. } => {
                            let n = |r: Option<&crate::ui::Run>| r.and_then(|r| r.text.split(' ').nth(1)).and_then(|n| n.parse().ok()).unwrap_or(9999);
                            Some((i.y, i.h, n(runs.first()), n(runs.last()), *copy == whole))
                        }
                        _ => None,
                    })
                    .collect()
            };
            for (roll, line) in [(0., 0), (9000., 428), (18_900. - 844., 859)] {
                let list = app.top_canvas().and_then(|c| c.list().into_iter().find(|i| matches!(i.kind, crate::ui::Kind::Scroll { .. }))).expect("a list");
                app.event(Event::Did { surface: id, item: list.id, what: Did::Roll { at: roll, hand: true } });
                app.event(Event::Peek { surface: id });
                let all = texts(&app);
                assert!((2..=6).contains(&all.len()), "{} parts at {roll}", all.len());
                assert!(all.iter().all(|p| p.1 <= 620. && p.4), "every part is short and copies the whole text");
                assert!(all.windows(2).all(|w| (w[0].0 + w[0].1 - w[1].0).abs() < 0.6 && w[0].3 + 1 == w[1].2), "no line is lost between parts");
                assert!(all.iter().any(|p| p.2 <= line && line <= p.3), "line {line} is there at {roll}");
                assert!(all.iter().all(|p| (p.0 / 21. - p.2 as f32).abs() < 0.1), "lines keep their place");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Ending;

    impl Screen for Ending {
        fn view(&mut self, _: &mut Cx) -> Node {
            let list = crate::ui::scroll().inset(0.).key("chat").starts_at_end().child(div().h(4000.));
            div().inset(0.).child(list).child(div().size(44.).say("Jump to the end").does(|cx| cx.scroll_to_end()))
        }
    }

    #[test]
    fn jumping_to_the_end_names_the_list_on_the_screen() {
        let dir = std::env::temp_dir().join(format!("vouy-jump-{}", std::process::id()));
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XHome".into()) });
        app.present(Ending, How::Push);
        let id = app.at_top().unwrap();
        app.settle(std::time::Duration::from_millis(100));
        let items = app.top_canvas().map(|c| c.list()).unwrap_or_default();
        let list = items.iter().find(|i| matches!(i.kind, crate::ui::Kind::Scroll { .. })).expect("a list").id;
        let button = items.iter().find(|i| i.label == "Jump to the end").expect("a button").id;
        let said = app.event(Event::Did { surface: id, item: button, what: Did::Tap });
        assert!(said.iter().any(|c| matches!(c, Cmd::ScrollTo { surface, item, .. } if *surface == id && *item == list)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn less_motion_reaches_the_phone() {
        let dir = std::env::temp_dir().join(format!("vouy-still-{}", std::process::id()));
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        let told = |cmds: &[Cmd]| cmds.iter().find_map(|c| if let Cmd::Still { on } = c { Some(*on) } else { None });
        assert_eq!(told(&app.event(Event::Start { room, dark: true, still: false, tablet: false, zone: 0, screen: Some("XHome".into()) })), None);
        assert_eq!(told(&app.event(Event::Still { on: true })), Some(true));
        assert_eq!(told(&app.event(Event::Still { on: true })), None);
        assert_eq!(told(&app.event(Event::Still { on: false })), Some(false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_web_page_only_picks_when_asked_and_keeps_its_own_links() {
        let dir = std::env::temp_dir().join(format!("vouy-web-{}", std::process::id()));
        let at = dir.display().to_string();
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        let wait = std::time::Duration::from_millis(100);
        let mut app = App::new(Arc::new(Quiet), &at, &format!("{at}/cache"), "Test").expect("the app opens");
        app.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: Some("XHome".into()) });
        app.open(Route::Browser(Some("https://example.com/".into())));
        app.settle(wait);
        let web = |app: &App| {
            app.top_canvas()
                .and_then(|c| {
                    c.list().into_iter().find_map(|i| match &i.kind {
                        crate::ui::Kind::Web { url, .. } => Some((i.id, url.clone())),
                        _ => None,
                    })
                })
                .expect("a page")
        };
        let surface = app.at_top().unwrap();
        let part = || Did::Part { path: "main > a".into(), text: "Buy now".into() };
        let page = |loading| Did::Page { url: "https://example.com/".into(), title: "Shop".into(), loading, back: false, forward: false, night: false };
        let say = |app: &mut App, what: Did| {
            let item = web(app).0;
            let said = app.event(Event::Did { surface, item, what });
            app.settle(wait);
            said
        };
        say(&mut app, page(false));
        say(&mut app, part());
        assert_eq!(app.at_top(), Some(surface), "a page can't open a new task by itself");
        let steps = |app: &mut App, words: &str| {
            assert!(app.press(words), "no {words}");
            app.settle(wait).into_iter().filter_map(|c| if let Cmd::Web { surface: s, step, .. } = c { (s == surface).then_some(step) } else { None }).collect::<Vec<_>>()
        };
        for (words, step) in [("Back", WebStep::Back), ("Forward", WebStep::Forward), ("Reload", WebStep::Reload), ("Screenshot to a task", WebStep::Snapshot)] {
            say(&mut app, Did::Page { url: "https://example.com/".into(), title: "Shop".into(), loading: false, back: true, forward: true, night: false });
            assert!(app.press("More"));
            app.settle(wait);
            assert_eq!(steps(&mut app, words), [step], "{words}");
        }
        assert_eq!(steps(&mut app, "Point at something"), [WebStep::Pick]);
        say(&mut app, page(true));
        say(&mut app, part());
        assert_eq!(app.at_top(), Some(surface), "a new page starts without picking");
        let said = say(&mut app, Did::Link { url: "https://other.example/".into() });
        assert!(said.iter().any(|c| matches!(c, Cmd::Visit { url } if url == "https://other.example/")));
        assert_eq!(web(&app).1, "https://example.com/");
        let said = say(&mut app, Did::Link { url: "http://localhost:3000/docs".into() });
        assert!(!said.iter().any(|c| matches!(c, Cmd::Visit { .. })));
        assert_eq!(web(&app).1, "http://localhost:3000/docs");
        say(&mut app, Did::Broke { url: "http://localhost:3000/docs/two".into(), code: -1004 });
        assert!(app.press("Try again"));
        app.settle(wait);
        assert_eq!(web(&app).1, "http://localhost:3000/docs/two");
        assert!(app.press("Point at something"));
        say(&mut app, part());
        assert_ne!(app.at_top(), Some(surface), "a picked part opens a new task");
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Boom(u32);

    impl Screen for Boom {
        fn view(&mut self, _: &mut Cx) -> Node {
            self.0 += 1;
            assert!(self.0 < 2, "a screen broke");
            div()
        }
    }

    #[test]
    fn a_broken_screen_does_not_reach_the_phone() {
        let dir = std::env::temp_dir().join(format!("vouy-boom-{}", std::process::id()));
        let at = dir.display().to_string();
        let vouy = Vouy::new(Arc::new(Quiet), at.clone(), format!("{at}/cache"), "Test".into()).expect("the app opens");
        let room = Room { w: 390., h: 844., top: 47., bottom: 34., ..Default::default() };
        vouy.event(Event::Start { room, dark: true, still: true, tablet: false, zone: 0, screen: None });
        vouy.app().present(Boom(0), How::Push);
        let cmds = vouy.event(Event::Room { room });
        assert!(cmds.iter().any(|c| matches!(c, Cmd::Toast { bad: true, .. })));
        assert!(cmds.iter().any(|c| matches!(c, Cmd::Close { .. })));
        let again = vouy.event(Event::Room { room });
        assert!(!again.iter().any(|c| matches!(c, Cmd::Toast { .. })));
        assert_eq!(vouy.app().depth(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_web_links_leave_the_app() {
        let dir = std::env::temp_dir().join(format!("vouy-visit-{}", std::process::id()));
        let at = dir.display().to_string();
        let vouy = Vouy::new(Arc::new(Quiet), at.clone(), format!("{at}/cache"), "Test".into()).expect("the app opens");
        let mut app = vouy.app();
        for url in ["vouy://evil.example/?code=1&pin=2", "file:///etc/hosts", "javascript:alert(1)", "tel:1"] {
            app.cmd(Cmd::Visit { url: url.into() });
        }
        app.cmd(Cmd::Visit { url: "https://example.com".into() });
        let cmds = std::mem::take(&mut app.cmds);
        let visits: Vec<&Cmd> = cmds.iter().filter(|c| matches!(c, Cmd::Visit { .. })).collect();
        assert!(matches!(visits.as_slice(), [Cmd::Visit { url }] if url == "https://example.com"), "{visits:?}");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drafts_go_with_their_server() {
        let dir = std::env::temp_dir().join(format!("vouy-drafts-{}", std::process::id()));
        let at = dir.display().to_string();
        let vouy = Vouy::new(Arc::new(Quiet), at.clone(), format!("{at}/cache"), "Test".into()).expect("the app opens");
        let mut app = vouy.app();
        app.draft("office/s1").text = "secret plan".into();
        app.draft("kept:office/s2").text = "more".into();
        app.draft("new").server = Some("office".into());
        app.draft("home/s1").text = "stays".into();
        app.parts.set::<Here>(|h| {
            h.server = Some("office".into());
            h.folders.insert("office".into(), "/work/aurora".into());
            h.folders.insert("home".into(), "/work/garden".into());
        });
        crate::screens::agreed(&mut app, "office", vec!["OpenAI".into()]);
        crate::screens::agreed(&mut app, "home", vec!["Anthropic".into()]);
        std::fs::create_dir_all(app.cache.join("code")).expect("a cache");
        std::fs::write(app.cache.join("code").join("a-file.png"), b"x").expect("a file");
        std::fs::write(app.cache.join("crew-1.png"), b"x").expect("a file");
        app.remove_server("office");
        assert!(!app.cache.join("code").exists() && !app.cache.join("crew-1.png").exists());
        let file = std::fs::read_to_string(dir.join("app.json")).expect("the kept settings");
        assert!(!file.contains("office") && file.contains("Anthropic"), "{file}");
        let mut left: Vec<&String> = app.drafts.keys().collect();
        left.sort();
        assert_eq!(left, vec!["home/s1"]);
        let here = app.parts.get::<Here>();
        assert_eq!((here.server.as_deref(), here.folders.get("office")), (None, None), "the phone does not stay on a removed server");
        assert_eq!(here.folders.get("home").map(String::as_str), Some("/work/garden"), "the other server keeps its folder");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
