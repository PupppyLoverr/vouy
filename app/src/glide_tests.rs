use super::*;

/// A pretend computer. Pressing `Next` or opening an app changes the screen.
#[derive(Default)]
pub(crate) struct Fake {
    pub(crate) scene: Scene,
    pub(crate) after: Vec<(&'static str, Scene)>,
    pub(crate) did: Vec<String>,
    pub(crate) mouse: (f64, f64),
    pub(crate) picture: bool,
    pub(crate) failures_remaining: usize,
}

pub(crate) fn control(role: &str, name: &str, x: f64) -> Control {
    Control { role: role.into(), name: name.into(), x, y: 10.0, ..Default::default() }
}

pub(crate) fn screen(app: &str, controls: Vec<Control>) -> Scene {
    Scene { app: app.into(), title: String::new(), controls }
}

impl Desk for Fake {
    fn scene(&mut self) -> Result<Scene, String> {
        Ok(self.scene.clone())
    }
    fn act(&mut self, action: &str, input: Value) -> Result<(), String> {
        if self.failures_remaining > 0 {
            self.failures_remaining -= 1;
            return Err("injected failure".into());
        }
        let what = ["label", "app", "url", "text", "combo"].iter().find_map(|k| input[*k].as_str()).unwrap_or_default();
        let line = format!("{action} {what}").trim().to_string();
        if let Some(i) = self.after.iter().position(|(k, _)| *k == line) {
            self.scene = self.after.remove(i).1;
        } else if action == "open_app" && !what.eq_ignore_ascii_case(&self.scene.app) {
            self.scene = screen(what, vec![control("AXButton", "Back", 1.0)]);
        } else if action == "open_url" {
            self.scene = Scene { title: "Otter - Wikipedia".into(), ..screen("Safari", vec![control("AXTextField", "Address and search", 1.0), control("AXStaticText", "Otter", 2.0)]) };
        }
        self.did.push(line);
        Ok(())
    }
    fn mouse(&mut self) -> Option<(f64, f64)> {
        Some(self.mouse)
    }
    fn picture(&mut self) -> Option<String> {
        self.picture.then(|| "/tmp/screen.jpg".into())
    }
    fn has_app(&mut self, name: &str) -> bool {
        ["safari", "notes"].contains(&name.to_lowercase().as_str())
    }
}

/// Gives prepared plans and keeps what it was asked.
#[derive(Default)]
pub(crate) struct Script {
    pub(crate) plans: Vec<&'static str>,
    pub(crate) asked: Vec<String>,
    pub(crate) systems: Vec<String>,
    pub(crate) pictures: usize,
    pub(crate) escalation_calls: usize,
    pub(crate) escalate: bool,
    pub(crate) observe_path: Option<std::path::PathBuf>,
    pub(crate) observed_saved_steps: Vec<usize>,
}

impl Mind for Script {
    fn escalate(&mut self) -> bool {
        self.escalation_calls += 1;
        self.escalate
    }

    fn plan(&mut self, system: &str, prompt: &str, picture: Option<&str>, line: &mut dyn FnMut(&str) -> bool) -> Result<(u64, u64), String> {
        self.asked.push(prompt.to_string());
        self.systems.push(system.to_string());
        self.pictures += picture.is_some() as usize;
        if self.plans.is_empty() {
            return Err("no more plans".into());
        }
        for l in self.plans.remove(0).lines() {
            if let Some(path) = &self.observe_path
                && let Ok(data) = std::fs::read(path)
                && let Ok(saved) = serde_json::from_slice::<SavedTask>(&data)
            {
                self.observed_saved_steps.push(saved.steps.len());
            }
            if !line(l) {
                break;
            }
        }
        Ok((300, 20))
    }
}

pub(crate) fn run(desk: &mut Fake, mind: &mut Script, task: &str, yes: bool) -> (Outcome, Vec<String>) {
    let stop = AtomicBool::new(false);
    let mut asked = Vec::new();
    let out = Run::new(desk, &stop, &mut |_| {}, &mut |q| {
        asked.push(q.to_string());
        yes
    })
    .go(task, "", mind);
    (out, asked)
}

fn storage_paths(label: &str) -> (std::path::PathBuf, std::path::PathBuf, std::path::PathBuf) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!("vouy-glide-{label}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&root).unwrap();
    (root.join("task.json"), root.join("recipes.json"), root)
}

#[test]
fn reads_steps_the_way_models_write_them() {
    assert_eq!(parse("click 12"), Some(Step::Click("click".into(), Target::Number(12))));
    assert_eq!(parse("1. click [3]"), Some(Step::Click("click".into(), Target::Number(3))));
    assert_eq!(parse("- click \"Sign in\""), Some(Step::Click("click".into(), Target::Named("Sign in".into()))));
    assert_eq!(parse("click 4 \"Next\""), Some(Step::Click("click".into(), Target::Number(4))));
    assert_eq!(parse("click 0.42 0.31"), Some(Step::Click("click".into(), Target::Place(0.42, 0.31))));
    assert_eq!(parse("click \"2026\""), Some(Step::Click("click".into(), Target::Named("2026".into()))));
    assert_eq!(parse("type \"hi\\nthere\""), Some(Step::Type("hi\nthere".into())));
    assert_eq!(parse("key Cmd + T"), Some(Step::Key("cmd+t".into())));
    assert_eq!(parse("scroll up 3"), Some(Step::Scroll(3)));
    assert_eq!(parse("note still compare the options"), Some(Step::Note("still compare the options".into())));
    assert_eq!(parse("drag 2 to 5"), Some(Step::Drag(Target::Number(2), Target::Number(5))));
    assert_eq!(parse("Sure, I will do that"), None);
    assert_eq!(parse("click"), None);
}

#[test]
fn notes_are_kept_to_the_last_six_and_saved_after_each_step() {
    let (task_path, recipes_path, root) = storage_paths("notes");
    let mut desk = Fake::default();
    let mut mind = Script {
        plans: vec!["note n1\nnote n2\nnote n3\nnote n4\nnote n5\nnote n6\nnote n7\nlook", "say Done.\ndone"],
        observe_path: Some(task_path.clone()),
        ..Default::default()
    };
    let stop = AtomicBool::new(false);
    let out = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path.clone(), recipes_path)
        .go("organize the project", "", &mut mind);
    assert_eq!(out.say, "Done.");
    assert!(mind.systems[0].contains("For a long task, first write note lines with the parts still to do; write a note when a part is done."));
    assert!(mind.asked[1].contains("Your notes: n2; n3; n4; n5; n6; n7"));
    assert!(mind.observed_saved_steps.contains(&7));
    assert!(!task_path.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn folding_uses_the_shortening_prompt_and_waits_twenty_steps() {
    let (task_path, recipes_path, root) = storage_paths("fold");
    let mut desk = Fake::default();
    let stop = AtomicBool::new(false);
    let mut emit = |_| {};
    let mut confirm = |_: &str| true;
    let mut run = Run::new(&mut desk, &stop, &mut emit, &mut confirm).with_storage_paths(task_path, recipes_path);
    run.log = (0..25).map(|i| format!("entry{i}")).collect();
    run.steps = (0..19).map(|_| Step::Scroll(-1)).collect();
    run.notes = vec!["finish the draft".into()];
    let mut mind = Script { plans: vec!["summary one", "summary two"], ..Default::default() };
    run.fold_log(&mut mind);
    assert!(mind.asked.is_empty());
    run.steps.push(Step::Scroll(-1));
    run.fold_log(&mut mind);
    assert_eq!(run.log.len(), 12);
    assert_eq!(run.summary, "summary one");
    assert_eq!(mind.systems.len(), 1);
    assert_eq!(mind.systems[0], SHORTEN_PROMPT);
    assert!(mind.asked[0].contains("Already done: entry0; entry1"));
    assert!(mind.asked[0].contains("Your notes: finish the draft"));
    run.log.extend((0..19).map(|i| format!("later{i}")));
    run.steps.extend((0..19).map(|_| Step::Scroll(-1)));
    run.fold_log(&mut mind);
    assert_eq!(mind.asked.len(), 1);
    run.log.push("later19".into());
    run.steps.push(Step::Scroll(-1));
    run.fold_log(&mut mind);
    assert_eq!(mind.asked.len(), 2);
    assert_eq!(run.summary, "summary two");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn resuming_keeps_progress_and_notes_in_the_next_plan() {
    let (task_path, recipes_path, root) = storage_paths("resume");
    let saved = SavedTask {
        task: "finish the notes".into(),
        past: "Earlier conversation.".into(),
        log: vec!["clicked New Note".into()],
        summary: "prepared the document".into(),
        notes: vec!["write the conclusion".into()],
        steps: vec![Step::Click("click".into(), Target::Named("New Note".into()))],
        rounds: 8,
        started: now_ms(),
        updated: now_ms(),
    };
    write_json(&task_path, &saved);
    let mut desk = Fake::default();
    let mut mind = Script { plans: vec!["say Finished.\ndone"], ..Default::default() };
    let stop = AtomicBool::new(false);
    let out = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path.clone(), recipes_path)
        .resume(saved)
        .go("continue", "", &mut mind);
    assert_eq!(out.say, "Finished.");
    assert!(mind.asked[0].contains("Earlier conversation."));
    assert!(mind.asked[0].contains("Progress so far: prepared the document"));
    assert!(mind.asked[0].contains("Already done: clicked New Note"));
    assert!(mind.asked[0].contains("Your notes: write the conclusion"));
    assert!(!task_path.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn every_budget_returns_the_exact_message_and_keeps_saved_state() {
    for budget in ["steps", "rounds", "time"] {
        let (task_path, recipes_path, root) = storage_paths(budget);
        let mut desk = Fake::default();
        let stop = AtomicBool::new(false);
        let mut emit = |_| {};
        let mut confirm = |_: &str| true;
        let mut run = Run::new(&mut desk, &stop, &mut emit, &mut confirm)
            .with_storage_paths(task_path.clone(), recipes_path);
        match budget {
            "steps" => run.out.steps = MAX_STEPS,
            "rounds" => run.out.rounds = MAX_ROUNDS,
            "time" => run.segment_started = Instant::now() - MAX_TIME,
            _ => unreachable!(),
        }
        let mut mind = Script { plans: vec!["scroll down"], ..Default::default() };
        let out = run.go("inspect the page", "", &mut mind);
        assert_eq!(out.error.as_deref(), Some("Glide reached its step limit. Say continue to keep going."));
        assert!(task_path.exists(), "{budget} budget discarded its task state");
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn stopping_deletes_the_saved_task() {
    let (task_path, recipes_path, root) = storage_paths("stop");
    let mut desk = Fake::default();
    let stop = AtomicBool::new(true);
    let mut mind = Script::default();
    let out = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path.clone(), recipes_path)
        .go("inspect the page", "", &mut mind);
    assert_eq!(out.say, "Stopped");
    assert!(!task_path.exists());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn successful_tasks_replay_recipes_without_a_model_call() {
    let (task_path, recipes_path, root) = storage_paths("recipe");
    let task = "Prepare the history page!";
    let mut seed_desk = Fake::default();
    let mut seed_mind = Script { plans: vec!["scroll down\ndone"], ..Default::default() };
    let stop = AtomicBool::new(false);
    let seeded = Run::new(&mut seed_desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path.clone(), recipes_path.clone())
        .go(task, "", &mut seed_mind);
    assert!(seeded.error.is_none());
    assert_eq!(read_recipes(&recipes_path).len(), 1);

    let mut replay_desk = Fake::default();
    let mut replay_mind = Script::default();
    let replay = Run::new(&mut replay_desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path, recipes_path.clone())
        .go("prepare the history page.", "", &mut replay_mind);
    assert!(replay.error.is_none());
    assert_eq!(replay.rounds, 0);
    assert_eq!(replay_desk.did, vec!["scroll".to_string()]);
    assert!(replay_mind.asked.is_empty());
    assert_eq!(read_recipes(&recipes_path)[0].task, "prepare the history page");
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_failed_recipe_is_discarded_and_the_model_gets_the_problem() {
    let (task_path, recipes_path, root) = storage_paths("recipe-failure");
    let mut desk = Fake::default();
    let stop = AtomicBool::new(false);
    let mut seed = Script { plans: vec!["scroll down\ndone"], ..Default::default() };
    Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path.clone(), recipes_path.clone())
        .go("scroll through the report", "", &mut seed);
    let mut broken_desk = Fake { failures_remaining: 1, ..Default::default() };
    let mut mind = Script { plans: vec!["say Recovered.\ndone"], ..Default::default() };
    let out = Run::new(&mut broken_desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path, recipes_path.clone())
        .go("scroll through the report", "", &mut mind);
    assert_eq!(out.say, "Recovered.");
    assert!(mind.asked[0].contains("Problem: injected failure."));
    assert!(read_recipes(&recipes_path).is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn recipes_are_limited_to_two_hundred_and_skip_confirmed_steps() {
    let (task_path, recipes_path, root) = storage_paths("recipe-lru");
    let mut recipes: Vec<Recipe> = (0..200)
        .map(|i| Recipe { task: format!("task{i}"), steps: vec![Step::Scroll(-1)] })
        .collect();
    write_json(&recipes_path, &recipes);
    let mut desk = Fake::default();
    let mut mind = Script { plans: vec!["scroll down\ndone"], ..Default::default() };
    let stop = AtomicBool::new(false);
    Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path.clone(), recipes_path.clone())
        .go("task 200", "", &mut mind);
    recipes = read_recipes(&recipes_path);
    assert_eq!(recipes.len(), 200);
    assert_eq!(recipes.first().map(|recipe| recipe.task.as_str()), Some("task1"));
    assert_eq!(recipes.last().map(|recipe| recipe.task.as_str()), Some("task 200"));

    let mut mail = Fake { scene: screen("Mail", vec![control("AXButton", "Send", 1.0)]), ..Default::default() };
    let mut confirmation = Script { plans: vec!["click \"Send\"\ndone"], ..Default::default() };
    Run::new(&mut mail, &stop, &mut |_| {}, &mut |_| true)
        .with_storage_paths(task_path, recipes_path.clone())
        .go("send the message", "", &mut confirmation);
    assert_eq!(confirmation.asked.len(), 1);
    assert!(!read_recipes(&recipes_path).iter().any(|recipe| recipe.task == "send the message"));
    assert!(recipe_step_allowed(&Step::Type("x".repeat(200))));
    assert!(!recipe_step_allowed(&Step::Type("x".repeat(201))));
    assert!(!recipe_step_allowed(&Step::Click("click".into(), Target::Number(1))));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_screen_is_short_and_hides_passwords() {
    let mut secret = control("AXSecureTextField", "Password", 1.0);
    secret.value = "hunter2".into();
    let mut field = control("AXTextField", "Search", 2.0);
    field.value = "cats".into();
    field.focused = true;
    let text = describe(&screen("Safari", vec![control("AXButton", "Back", 0.0), field, secret, control("AXButton", "Share", 3.0)]));
    assert_eq!(text, "App: Safari\nbutton: 1 Back | 4 Share\nfield: 2* Search=cats\npassword: 3 Password");
    let many = screen("Safari", (0..200).map(|i| control("AXButton", &format!("Button number {i} with a rather long name to clip it"), i as f64)).collect());
    assert!(describe(&many).len() < 7000);
    assert!(system().len() < 1700, "{}", system().len());
}

#[test]
fn plain_requests_need_no_model() {
    let mut desk = Fake::default();
    assert_eq!(instant("Please open Safari.", &mut desk), Some(vec![Step::Open("Safari".into())]));
    assert_eq!(instant("go to github.com", &mut desk), Some(vec![Step::Url("https://github.com".into())]));
    assert_eq!(instant("search for black cats & dogs", &mut desk), Some(vec![Step::Url("https://www.google.com/search?q=black+cats+%26+dogs".into())]));
    assert_eq!(instant("scroll down", &mut desk), Some(vec![Step::Scroll(-1)]));
    assert_eq!(instant("open the first result", &mut desk), None);
    assert_eq!(instant("open Safari and find a cat", &mut desk), None);
    assert_eq!(instant("open İstanbul ẞ", &mut desk), None);
    let mut mind = Script::default();
    let mut desk = Fake { after: vec![("open_app Safari", screen("Safari", vec![control("AXButton", "Back", 1.0)]))], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "open Safari", true);
    assert_eq!((out.error, out.rounds, desk.did), (None, 0, vec!["open_app Safari".to_string()]));
}

#[test]
fn instant_browser_commands_have_platform_shortcuts() {
    let ctrl = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    let history = if cfg!(target_os = "macos") { "cmd" } else { "alt" };
    let quit = if cfg!(target_os = "macos") { "cmd+q" } else { "alt+f4" };
    let cases = [
        ("go back", vec![Step::Key(format!("{history}+["))]),
        ("back", vec![Step::Key(format!("{history}+["))]),
        ("go forward", vec![Step::Key(format!("{history}+]"))]),
        ("refresh", vec![Step::Key(format!("{ctrl}+r"))]),
        ("reload", vec![Step::Key(format!("{ctrl}+r"))]),
        ("find cats", vec![Step::Key(format!("{ctrl}+f")), Step::Type("cats".into())]),
        ("new window", vec![Step::Key(format!("{ctrl}+n"))]),
        ("close window", vec![Step::Key(format!("{ctrl}+w"))]),
        ("zoom in", vec![Step::Key(format!("{ctrl}+="))]),
        ("zoom out", vec![Step::Key(format!("{ctrl}+-"))]),
        ("quit Notes", vec![Step::Open("Notes".into()), Step::Key(quit.into())]),
        ("minimize", vec![Step::Key(if cfg!(target_os = "macos") { "cmd+m".into() } else if cfg!(target_os = "windows") { "win+down".into() } else { "alt+f9".into() })]),
    ];
    for (task, expected) in cases {
        assert_eq!(instant(task, &mut Fake::default()), Some(expected), "{task}");
    }
    assert_eq!(instant("quit Mail", &mut Fake::default()), None);
}

#[test]
fn one_plan_carries_many_steps() {
    let first = screen("Notes", vec![control("AXButton", "New Note", 1.0)]);
    let second = screen("Notes", vec![control("AXButton", "New Note", 1.0), control("AXTextArea", "Note", 5.0)]);
    let mut desk = Fake { scene: first, after: vec![("click New Note", second)], ..Default::default() };
    let mut mind = Script { plans: vec!["click 1\nclick \"Note\"\ntype hello\nsay Your note is ready.\ndone"], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "make a note that says hello", true);
    assert_eq!(desk.did, ["click New Note", "click Note", "type hello"]);
    assert_eq!((out.rounds, out.steps, out.say.as_str()), (1, 3, "Your note is ready."));
}

#[test]
fn a_number_follows_its_control_when_the_screen_moves() {
    let before = screen("App", vec![control("AXButton", "One", 1.0), control("AXButton", "Two", 2.0)]);
    let after = screen("App", vec![control("AXButton", "New", 0.0), control("AXButton", "One", 1.0), control("AXButton", "Two", 2.0)]);
    let mut desk = Fake { scene: before, after: vec![("click One", after)], ..Default::default() };
    let mut mind = Script { plans: vec!["click 1\nclick 2\ndone"], ..Default::default() };
    run(&mut desk, &mut mind, "press both", true);
    assert_eq!(desk.did, ["click One", "click Two"]);
}

#[test]
fn a_failed_step_goes_back_to_the_model_once() {
    let mut desk = Fake { scene: screen("App", vec![control("AXButton", "One", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["click 9\nclick 1", "click 1\nsay Pressed.\ndone"], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "press it", true);
    assert_eq!(desk.did, ["click One"]);
    assert_eq!((out.rounds, out.error), (2, None));
    assert!(mind.asked[1].contains("Problem: there is no 9"), "{}", mind.asked[1]);
}

#[test]
fn it_gives_up_on_a_screen_that_never_changes() {
    let mut desk = Fake { scene: screen("App", vec![control("AXButton", "One", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["click 9"; 3], ..Default::default() };
    let (out, asked) = run(&mut desk, &mut mind, "press it", false);
    assert_eq!(asked, vec!["I'm stuck on App: there is no 9 on the screen. Keep trying?".to_string()]);
    assert_eq!(out.say, "there is no 9 on the screen");
}

#[test]
fn it_stops_looking_at_the_same_screen() {
    let mut desk = Fake { scene: screen("App", vec![control("AXButton", "One", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["look"; 4], ..Default::default() };
    let (out, asked) = run(&mut desk, &mut mind, "what is there?", false);
    assert_eq!(out.rounds, 3);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].starts_with("I'm stuck on App: looking again shows the same screen."));
}

#[test]
fn failures_escalate_and_a_yes_restarts_the_recovery_count() {
    let mut desk = Fake { scene: screen("App", vec![control("AXButton", "One", 1.0)]), failures_remaining: 3, ..Default::default() };
    let mut mind = Script {
        plans: vec!["scroll down", "scroll down", "scroll down", "scroll down\nsay Recovered.\ndone"],
        ..Default::default()
    };
    let (out, asked) = run(&mut desk, &mut mind, "continue the work", true);
    assert_eq!(asked, vec!["I'm stuck on App: injected failure. Keep trying?".to_string()]);
    assert_eq!(mind.escalation_calls, 1);
    assert_eq!(out.say, "Recovered.");
    assert!(out.error.is_none());
}

#[test]
fn it_asks_before_anything_final() {
    let mail = || Fake { scene: screen("Mail", vec![control("AXButton", "Send", 1.0), control("AXTextArea", "Body", 2.0)]), ..Default::default() };
    let plan = "click 2\ntype hi\nclick 1\nsay Sent.\ndone";
    let (mut desk, mut mind) = (mail(), Script { plans: vec![plan], ..Default::default() });
    let (_, asked) = run(&mut desk, &mut mind, "answer hi", false);
    assert_eq!((asked.len(), desk.did.iter().any(|d| d == "click Send")), (1, false));
    let (mut desk, mut mind) = (mail(), Script { plans: vec![plan], ..Default::default() });
    run(&mut desk, &mut mind, "answer hi", true);
    assert!(desk.did.iter().any(|d| d == "click Send"));
    // Return sends in a chat app, and runs a command in a terminal.
    let mut desk = Fake { scene: screen("Terminal", vec![control("AXTextArea", "shell", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["type rm -rf x\nkey return\ndone"], ..Default::default() };
    let (_, asked) = run(&mut desk, &mut mind, "clean up", false);
    assert_eq!((asked.len(), desk.did), (1, vec!["type rm -rf x".to_string()]));
    // Send shortcuts in mail and chat apps must also ask before running.
    for (app, title, combo) in [
        ("Mail", "New Message", "cmd+shift+d"),
        ("Mail", "New Message", "cmd+return"),
        ("Outlook", "Re: Lunch", "ctrl+return"),
        ("Outlook", "Re: Lunch", "alt+s"),
        ("Thunderbird", "Write: Hello", "ctrl+enter"),
        ("Slack", "general", "cmd+return"),
        ("Google Chrome", "Gmail - Compose", "cmd+return"),
        ("Google Chrome", "Gmail - Compose", "ctrl+return"),
    ] {
        let mut desk = Fake {
            scene: Scene { app: app.into(), title: title.into(), controls: vec![control("AXTextArea", "Body", 1.0)] },
            ..Default::default()
        };
        let plan = Box::leak(format!("key {combo}\ndone").into_boxed_str());
        let mut mind = Script { plans: vec![plan], ..Default::default() };
        let (_, asked) = run(&mut desk, &mut mind, "send it", false);
        assert_eq!(asked.len(), 1, "expected confirm for {combo} in {app} ({title})");
        assert!(desk.did.is_empty(), "{combo} ran without permission in {app}");
    }
    // Non-mail apps like a code editor should not block cmd+shift+d (duplicate line).
    let mut desk = Fake {
        scene: Scene { app: "Visual Studio Code".into(), title: "main.rs".into(), controls: vec![control("AXTextArea", "Editor", 1.0)] },
        ..Default::default()
    };
    let mut mind = Script { plans: vec!["key cmd+shift+d\ndone"], ..Default::default() };
    let (_, asked) = run(&mut desk, &mut mind, "duplicate line", false);
    assert_eq!(asked.len(), 0);
    assert_eq!(desk.did, vec!["key cmd+shift+d".to_string()]);
    for word in ["Send", "Delete Forever", "Buy now", "Löschen", "删除", "Pay $20"] {
        assert!(final_word(word), "{word}");
    }
    for word in ["Sender", "Next", "Search", "Postal code", "Show all the messages I did not send yet"] {
        assert!(!final_word(word), "{word}");
    }
}

#[test]
fn it_never_types_into_a_password_field() {
    let mut field = control("AXSecureTextField", "Password", 1.0);
    field.focused = true;
    let mut desk = Fake { scene: screen("Safari", vec![field]), ..Default::default() };
    let mut mind = Script { plans: vec!["type hunter2\ndone"], ..Default::default() };
    run(&mut desk, &mut mind, "log me in", false);
    assert!(desk.did.is_empty());
}

#[test]
fn it_only_opens_web_addresses() {
    let mut desk = Fake { scene: screen("Finder", vec![control("AXButton", "A", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["url file:///etc/passwd", "url javascript:alert(1)", "say No.\ndone"], ..Default::default() };
    run(&mut desk, &mut mind, "show the file", true);
    assert!(desk.did.is_empty());
}

#[test]
fn a_picture_is_sent_only_when_asked_for() {
    let mut desk = Fake { scene: screen("Paint", vec![]), picture: true, ..Default::default() };
    let mut mind = Script { plans: vec!["see", "click 0.5 0.5\nsay There.\ndone"], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "press the red dot", true);
    assert_eq!((mind.pictures, out.rounds, desk.did.len()), (1, 2, 1));
}

#[test]
fn tool_call_markup_is_never_shown_as_an_answer() {
    let mut desk = Fake { scene: screen("Safari", vec![control("AXButton", "A", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["<|tool_calls|> look", "say Cats.\ndone"], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "what is this?", true);
    assert_eq!((out.say.as_str(), out.rounds), ("Cats.", 2));
}

#[test]
fn plain_words_are_the_answer() {
    let mut desk = Fake { scene: screen("Safari", vec![control("AXButton", "A", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["That page is about cats."], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "what is this?", true);
    assert_eq!(out.say, "That page is about cats.");
}

/// A page with a running clock.
struct Clock(usize, Vec<Control>);

impl Desk for Clock {
    fn scene(&mut self) -> Result<Scene, String> {
        self.0 += 1;
        let mut controls = self.1.clone();
        controls.push(control("AXStaticText", &format!("12:00:{}", self.0), 90.0));
        Ok(screen("Safari", controls))
    }
    fn act(&mut self, _: &str, _: Value) -> Result<(), String> {
        Ok(())
    }
    fn mouse(&mut self) -> Option<(f64, f64)> {
        None
    }
    fn picture(&mut self) -> Option<String> {
        None
    }
    fn has_app(&mut self, _: &str) -> bool {
        false
    }
}

#[test]
fn a_ticking_clock_does_not_slow_it_down() {
    let mut desk = Clock(0, (0..40).map(|i| control("AXButton", &format!("Button {i}"), i as f64)).collect());
    let mut mind = Script { plans: vec!["click 1\nclick 2\nclick 3\nlook", "say There.\ndone"], ..Default::default() };
    let (stop, start) = (AtomicBool::new(false), Instant::now());
    let out = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true).go("press three", "", &mut mind);
    assert_eq!((out.steps, out.say.as_str()), (3, "There."));
    assert!(start.elapsed() < Duration::from_millis(400), "{:?}", start.elapsed());
}

#[test]
fn a_long_chat_stays_short_and_keeps_the_newest() {
    let turn = |i: usize| Said { user: i % 2 == 0, text: format!("turn {i} {}", "word ".repeat(200)), did: vec![format!("open App{i}")] };
    let chat: Vec<Said> = (0..40).map(turn).collect();
    let text = memory("They like short mails.", &chat);
    assert!(text.len() < 6300, "{}", text.len());
    assert!(text.starts_with("Earlier in this chat: They like short mails.") && text.contains("turn 39") && text.contains("open App39"));
    assert_eq!((due(&chat), due(&chat[..2])), (36, 0));
    let mut mind = Script { plans: vec!["They want a trip to Oslo.\nThe hotel is open."], ..Default::default() };
    assert_eq!(shorten("They like short mails.", &chat[..3], &mut mind).as_deref(), Some("They want a trip to Oslo. The hotel is open."));
    assert!(mind.asked[0].contains("They like short mails.") && mind.asked[0].contains("turn 2"));
    assert_eq!(shorten("", &chat[..3], &mut Script::default()), None);
}

#[test]
fn it_picks_the_quick_model_of_the_same_provider() {
    let all: Vec<String> = [
        "grok/grok-4.7",
        "grok/grok-4.7-build-fast",
        "anthropic/claude-haiku-5-5",
        "openai/gpt-5-mini",
        "claude-code/sonnet-fast",
    ]
    .map(String::from)
    .into();
    assert_eq!(quick("grok/grok-4.7", &all).as_deref(), Some("grok/grok-4.7-build-fast"));
    assert_eq!(quick("grok/grok-4.7-build-fast", &all), None);
    assert_eq!(quick("zai/glm-4.6", &all), None);
    assert_eq!(quick("anthropic/claude-opus-5-6", &all).as_deref(), Some("anthropic/claude-haiku-5-5"));
    assert_eq!(quick("claude-code/sonnet", &all), None);
}

#[test]
fn escalation_changes_only_the_quick_pick_and_thinks_for_three_rounds() {
    let stop = Arc::new(AtomicBool::new(false));
    let mut quick = Model::new("grok/grok-4.7-build-fast".into(), false, stop.clone())
        .with_escalation_models(Some("grok/grok-4.7-build-fast".into()), Some("grok/grok-4.7".into()));
    assert!(quick.escalate());
    assert_eq!(quick.id, "grok/grok-4.7");
    assert!(!quick.thinking_for_round(true));
    assert_eq!(quick.escalation_thinking, 3);
    assert!(quick.thinking_for_round(false));
    assert!(quick.thinking_for_round(false));
    assert!(quick.thinking_for_round(false));
    assert!(!quick.thinking_for_round(false));

    let mut other = Model::new("grok/grok-4.7".into(), false, stop.clone())
        .with_escalation_models(Some("grok/grok-4.7-build-fast".into()), Some("grok/grok-4.7".into()));
    assert!(!other.escalate());
    let mut harness_main = Model::new("grok/grok-4.7-build-fast".into(), false, stop)
        .with_escalation_models(Some("grok/grok-4.7-build-fast".into()), Some("claude-code/sonnet".into()));
    assert!(!harness_main.escalate());
}

#[test]
fn harness_models_are_rejected_before_glide_can_call_an_engine() {
    let stop = Arc::new(AtomicBool::new(false));
    let mut model = Model::new("claude-code/default".into(), false, stop);
    assert!(model.plan("system", "prompt", None, &mut |_| true).is_err());
}

#[test]
fn a_model_the_provider_lacks_is_noticed() {
    assert!(no_such_model("HTTP 404: {\"error\":\"The model 'gpt-6-astra' is not supported.\"}"));
    assert!(!no_such_model("UnavailableReasoningEffort"));
    assert!(!no_such_model("HTTP 429: too many requests"));
    let fake_bad = "grok/__test_missing_model__";
    assert!(!model_is_missing(fake_bad));
    remember_missing_model(fake_bad);
    assert!(model_is_missing(fake_bad));
}

/// Real models on a pretend computer: `VOUY_BIN=… GLIDE_MODELS=a/b,c/d cargo test glide_with_real -- --ignored --nocapture`
#[test]
#[ignore]
fn glide_with_real_models() {
    let mail = || {
        let list = screen("Mail", vec![control("AXButton", "New Message", 1.0), control("AXButton", "Archive", 2.0), control("AXRow", "Sam: Lunch on Friday?", 3.0), control("AXSearchField", "Search", 4.0)]);
        let letter = screen("Mail", vec![control("AXButton", "Reply", 1.0), control("AXStaticText", "Hi, shall we have lunch on Friday at noon? Sam", 3.0)]);
        let mut to = control("AXTextField", "To", 5.0);
        to.focused = true;
        let write = screen("Mail", vec![to, control("AXTextField", "Subject", 6.0), control("AXTextArea", "Message body", 7.0), control("AXButton", "Send", 8.0)]);
        Fake { scene: list, after: vec![("click New Message", write), ("click Sam: Lunch on Friday?", letter)], ..Default::default() }
    };
    let settings = || {
        let first = screen("System Settings", vec![control("AXRow", "Wi-Fi", 1.0), control("AXRow", "Bluetooth", 2.0), control("AXRow", "Appearance", 3.0), control("AXSearchField", "Search", 4.0)]);
        let look = screen("System Settings", vec![control("AXRow", "Appearance", 3.0), control("AXButton", "Light", 5.0), control("AXButton", "Dark", 6.0), control("AXButton", "Auto", 7.0)]);
        Fake { scene: first, after: vec![("click Appearance", look)], ..Default::default() }
    };
    type Check = fn(&Fake, &Outcome) -> bool;
    let tasks: Vec<(&str, Fake, Check)> = vec![
        ("Switch my Mac to dark mode", settings(), |d, _| d.did.last().is_some_and(|l| l == "click Dark")),
        ("Write to sam@example.com with the subject Lunch and the text See you Friday, and send it", mail(), |d, _| {
            ["type sam@example.com", "type Lunch", "click Send"].iter().all(|w| d.did.iter().any(|x| x == w)) && d.did.iter().any(|x| x.starts_with("type See you Friday"))
        }),
        ("What did Sam write about?", mail(), |_, o| o.say.to_lowercase().contains("lunch")),
        ("Open wikipedia.org and look at the page about otters", settings(), |d, _| d.did.iter().any(|x| x.to_lowercase().contains("wikipedia.org") && x.to_lowercase().contains("otter"))),
    ];
    for id in std::env::var("GLIDE_MODELS").unwrap_or("deepseek/deepseek-flash".into()).split(',') {
        for (task, desk, good) in &tasks {
            let mut desk = Fake { scene: desk.scene.clone(), after: desk.after.clone(), ..Default::default() };
            let stop = Arc::new(AtomicBool::new(false));
            let (mut read, mut wrote, mut first) = (0, 0, None);
            let start = Instant::now();
            let out = Run::new(
                &mut desk,
                &stop,
                &mut |e| match e {
                    Event::Usage(r, w) => {
                        read += r;
                        wrote += w;
                    }
                    Event::Doing(_) | Event::Say(_) => {
                        first.get_or_insert(start.elapsed().as_millis());
                    }
                    _ => {}
                },
                &mut |_| true,
            )
            .go(task, "", &mut Model::new(id.into(), false, stop.clone()));
            let pass = good(&desk, &out);
            println!("{} {id} | {task}\n   first step {} ms, all {} ms, {} rounds, {read} in, {wrote} out | {:?} | {:?} {:?}", if pass { "PASS" } else { "FAIL" }, first.unwrap_or(0), start.elapsed().as_millis(), out.rounds, desk.did, out.say, out.error);
        }
    }
}

#[test]
fn a_model_without_image_support_is_noticed() {
    assert!(no_image_support("SubscriptionNativeImageUnavailable"));
    assert!(no_image_support("error.ModelImageCapabilityUnavailable"));
    assert!(no_image_support("Image prompts are unavailable for the selected model"));
    assert!(!no_image_support("404 model not found"));
}
