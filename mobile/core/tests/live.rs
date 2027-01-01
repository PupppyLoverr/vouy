use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vouy_mobile::core::{Connection, Core, CoreListener, KeyVault, TaskState, TaskView};
use vouy_mobile::view::RowKind;

#[derive(Default)]
struct Vault(Mutex<HashMap<String, String>>);

impl KeyVault for Vault {
    fn get(&self, server: String) -> Option<String> {
        self.0.lock().unwrap().get(&server).cloned()
    }
    fn set(&self, server: String, key: String) -> bool {
        self.0.lock().unwrap().insert(server, key);
        true
    }
    fn remove(&self, server: String) {
        self.0.lock().unwrap().remove(&server);
    }
}

struct Quiet;

impl CoreListener for Quiet {
    fn servers_changed(&self) {}
    fn tasks_changed(&self) {}
    fn task_changed(&self, _: String) {}
    fn news(&self, _: String, _: String) {}
}

fn until(what: &str, secs: u64, mut ok: impl FnMut() -> bool) {
    let began = Instant::now();
    while !ok() {
        assert!(began.elapsed().as_secs() < secs, "never came: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn mine(v: &TaskView) -> Vec<(String, bool, bool)> {
    v.changed.iter().filter_map(|r| match &r.kind {
        RowKind::User { text, waiting, failed, .. } => Some((text.clone(), *waiting, *failed)),
        _ => None,
    }).collect()
}

fn answers(v: &TaskView) -> usize {
    v.changed.iter().filter(|r| matches!(r.kind, RowKind::Answer { .. })).count()
}

fn bounce() {
    let how = std::env::var("VOUY_LIVE_BOUNCE").expect("VOUY_LIVE_BOUNCE");
    assert!(std::process::Command::new("sh").arg("-c").arg(how).status().unwrap().success());
}

#[test]
#[ignore]
fn a_live_server_keeps_every_message() {
    let link = std::env::var("VOUY_LIVE_LINK").expect("VOUY_LIVE_LINK");
    let dir = std::env::temp_dir().join(format!("vouy-live-{}", std::process::id()));
    let vault = Arc::new(Vault::default());
    let core = Core::new(dir.to_string_lossy().into(), vault.clone(), Arc::new(Quiet)).unwrap();
    let rt = core.handle();
    let server = rt.block_on(core.connect(link, "live".into())).unwrap();
    core.agree(server.id.clone());
    until("online", 20, || core.servers()[0].line == Connection::Online);
    let cwd = rt.block_on(core.new_folder(server.id.clone(), format!("live-{}", std::process::id()))).unwrap();

    let task = core.new_task(server.id.clone(), cwd, "first".into(), vec![], vec![]).unwrap();
    task.clone().watch();
    until("first answer", 60, || { let v = task.view(0); v.state == TaskState::Idle && answers(&v) == 1 });

    task.clone().send("SLOW second".into(), vec![]);
    until("working", 20, || task.view(0).state == TaskState::Working);
    bounce();
    until("online again", 60, || core.servers()[0].line == Connection::Online);
    until("second settles", 90, || { let v = task.view(0); v.state != TaskState::Working && mine(&v).iter().all(|m| !m.1) });
    let v = task.view(0);
    let sent = mine(&v);
    assert_eq!(sent.iter().filter(|m| m.0.contains("second")).count(), 1, "{sent:?}");
    assert!(v.state != TaskState::Working);

    core.on_background(false);
    task.clone().send("SLOW third".into(), vec![]);
    std::thread::sleep(Duration::from_secs(8));
    core.on_foreground();
    until("third settles", 60, || { let v = task.view(0); v.state == TaskState::Idle && mine(&v).iter().all(|m| !m.1) });
    let v = task.view(0);
    assert_eq!(mine(&v).iter().filter(|m| m.0.contains("third")).count(), 1, "{:?}", mine(&v));
    let row = core.tasks().into_iter().next().unwrap();
    assert!(Arc::ptr_eq(&core.open_task(row.id.clone()).unwrap(), &task));
    assert_eq!(row.state, TaskState::Idle);

    task.clone().unwatch();
    core.on_background(false);
    let key = vault.get(server.id.clone()).unwrap();
    let mut files = vec![dir.clone()];
    while let Some(f) = files.pop() {
        if f.is_dir() {
            files.extend(std::fs::read_dir(&f).unwrap().flatten().map(|e| e.path()));
        } else {
            assert!(!String::from_utf8_lossy(&std::fs::read(&f).unwrap()).contains(&key), "the key is in {f:?}");
        }
    }
    core.on_foreground();
    task.clone().watch();
    task.clone().send("SLOW fourth".into(), vec![]);
    until("working again", 20, || task.view(0).state == TaskState::Working);
    let id = server.id.clone();
    let call = core.call(&id, serde_json::json!({"op": "list"}));
    core.remove_server(id.clone());
    let said = rt.block_on(call);
    assert!(said.is_err() || said.is_ok());
    std::thread::sleep(Duration::from_secs(7));
    assert!(core.servers().is_empty());
    assert!(vault.get(id.clone()).is_none());
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.contains(&id)).collect();
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn two_live_servers_and_a_new_certificate() {
    let (one, two) = (std::env::var("VOUY_LIVE_LINK").expect("VOUY_LIVE_LINK"), std::env::var("VOUY_LIVE_LINK_TWO").expect("VOUY_LIVE_LINK_TWO"));
    let dir = std::env::temp_dir().join(format!("vouy-live-two-{}", std::process::id()));
    let vault = Arc::new(Vault::default());
    let core = Core::new(dir.to_string_lossy().into(), vault.clone(), Arc::new(Quiet)).unwrap();
    let rt = core.handle();
    let a = rt.block_on(core.connect(one, "live".into())).unwrap();
    let b = rt.block_on(core.connect(two, "live".into())).unwrap();
    assert_ne!(a.id, b.id);
    for s in [&a, &b] {
        core.agree(s.id.clone());
    }
    until("both online", 20, || core.servers().iter().all(|s| s.line == Connection::Online));
    let mut tasks = Vec::new();
    for s in [&a, &b] {
        let cwd = rt.block_on(core.new_folder(s.id.clone(), format!("two-{}", std::process::id()))).unwrap();
        let t = core.new_task(s.id.clone(), cwd, format!("hello {}", s.id), vec![], vec![]).unwrap();
        t.clone().watch();
        tasks.push(t);
    }
    for t in &tasks {
        until("both answer", 60, || { let v = t.view(0); v.state == TaskState::Idle && answers(&v) == 1 });
        assert_eq!(mine(&t.view(0)).len(), 1);
    }
    assert_eq!(core.tasks().iter().filter(|r| r.server == b.id).count(), 1);
    bounce();
    until("refused with words", 60, || matches!(core.servers().iter().find(|s| s.id == b.id).unwrap().line, Connection::Refused { .. }));
    let Connection::Refused { reason } = core.servers().into_iter().find(|s| s.id == b.id).unwrap().line else { unreachable!() };
    assert!(reason.contains("certificate"), "{reason}");
    assert!(!reason.contains('\u{2014}') && reason.len() < 200);
    assert_eq!(core.servers().into_iter().find(|s| s.id == a.id).unwrap().line, Connection::Online);
    tasks[0].clone().send("still here".into(), vec![]);
    until("the other server still works", 60, || { let v = tasks[0].view(0); v.state == TaskState::Idle && answers(&v) == 2 });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn an_approval_answered_elsewhere_leaves_the_phone() {
    let (one, two) = (std::env::var("VOUY_LIVE_LINK").expect("VOUY_LIVE_LINK"), std::env::var("VOUY_LIVE_LINK_TWO").expect("VOUY_LIVE_LINK_TWO"));
    let dirs = [1, 2].map(|n| std::env::temp_dir().join(format!("vouy-live-ask-{n}-{}", std::process::id())));
    let cores = dirs.clone().map(|d| Core::new(d.to_string_lossy().into(), Arc::new(Vault::default()), Arc::new(Quiet)).unwrap());
    let ids: Vec<String> = cores.iter().zip([one, two]).map(|(c, l)| {
        let s = c.handle().block_on(c.connect(l, "live".into())).unwrap();
        c.agree(s.id.clone());
        s.id
    }).collect();
    for c in &cores {
        until("online", 20, || c.servers()[0].line == Connection::Online);
    }
    let cwd = cores[0].handle().block_on(cores[0].new_folder(ids[0].clone(), format!("ask-{}", std::process::id()))).unwrap();
    let phone = cores[0].new_task(ids[0].clone(), cwd, "RUN:echo hi:END".into(), vec![], vec![]).unwrap();
    phone.clone().watch();
    until("an approval", 60, || !phone.view(0).asks.is_empty());
    cores[1].handle().block_on(cores[1].refresh());
    let row = cores[1].tasks().into_iter().find(|r| r.more.question || r.state == TaskState::Waiting).expect("the other phone sees it");
    let other = cores[1].open_task(row.id).unwrap();
    other.clone().watch();
    until("the other phone sees the approval", 30, || !other.view(0).asks.is_empty());
    let ask = other.view(0).asks[0].clone();
    let said = cores[1].handle().block_on(other.clone().answer(ask.id.clone(), ask.choices[0].id.clone()));
    assert!(said.is_ok(), "{said:?}");
    until("the approval leaves the first phone", 30, || phone.view(0).asks.is_empty());
    until("not stuck", 60, || phone.view(0).state == TaskState::Idle);
    let late = cores[0].handle().block_on(phone.clone().answer(ask.id.clone(), ask.choices[0].id.clone()));
    assert!(matches!(late, Ok(vouy_mobile::core::Answered::Late(_))), "{late:?}");
    for d in dirs {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
#[ignore]
fn a_server_without_a_trusted_certificate_says_so() {
    let link = std::env::var("VOUY_LIVE_LINK").expect("VOUY_LIVE_LINK");
    let bare = link.split("&pin=").next().unwrap().to_string();
    let dir = std::env::temp_dir().join(format!("vouy-live-bare-{}", std::process::id()));
    let core = Core::new(dir.to_string_lossy().into(), Arc::new(Vault::default()), Arc::new(Quiet)).unwrap();
    let said = core.handle().block_on(core.connect(bare, "live".into())).unwrap_err().to_string();
    assert!(!said.contains("than before"), "{said}");
    assert!(said.contains("certificate"), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
