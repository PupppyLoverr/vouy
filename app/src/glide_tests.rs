use super::*;

/// A pretend computer. Pressing `Next` or opening an app changes the screen.
#[derive(Default)]
struct Fake {
    scene: Scene,
    after: Vec<(&'static str, Scene)>,
    did: Vec<String>,
    mouse: (f64, f64),
    picture: bool,
    /// Every time the pixels of the screen were read, and how.
    looked: Vec<&'static str>,
}

fn control(role: &str, name: &str, x: f64) -> Control {
    Control { role: role.into(), name: name.into(), x, y: 10.0, ..Default::default() }
}

fn screen(app: &str, controls: Vec<Control>) -> Scene {
    Scene { app: app.into(), controls, ..Default::default() }
}

impl Desk for Fake {
    fn scene(&mut self) -> Result<Scene, String> {
        Ok(self.scene.clone())
    }
    fn act(&mut self, action: &str, input: Value) -> Result<(), String> {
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
    fn print(&mut self) -> Vec<u8> {
        self.looked.push("print");
        Vec::new()
    }
    fn words(&mut self) -> Vec<Control> {
        self.looked.push("words");
        Vec::new()
    }
    fn hands(&mut self, _: &Step, _: &[(f64, f64)], _: &AtomicBool) -> Result<String, String> {
        self.looked.push("hands");
        Ok("done".into())
    }
    fn watch_screen(&mut self, on: bool) {
        self.looked.push(if on { "on" } else { "off" });
    }
    fn picture(&mut self, _: usize) -> Option<String> {
        self.looked.push("picture");
        self.picture.then(|| "/tmp/screen.jpg".into())
    }
    fn has_app(&mut self, name: &str) -> bool {
        ["safari", "notes"].contains(&name.to_lowercase().as_str())
    }
}

/// Gives prepared plans and keeps what it was asked.
#[derive(Default)]
struct Script {
    plans: Vec<&'static str>,
    asked: Vec<String>,
    pictures: usize,
}

impl Mind for Script {
    fn plan(&mut self, _: &str, prompt: &str, picture: Option<&str>, line: &mut dyn FnMut(&str) -> bool) -> Result<(u64, u64), String> {
        self.asked.push(prompt.to_string());
        self.pictures += picture.is_some() as usize;
        if self.plans.is_empty() {
            return Err("no more plans".into());
        }
        for l in self.plans.remove(0).lines() {
            if !line(l) {
                break;
            }
        }
        Ok((300, 20))
    }
}

fn run(desk: &mut Fake, mind: &mut Script, task: &str, yes: bool) -> (Outcome, Vec<String>) {
    let stop = AtomicBool::new(false);
    let mut asked = Vec::new();
    let out = Run::new(desk, &stop, &mut |_| {}, &mut |q| {
        asked.push(q.to_string());
        yes
    })
    .go(task, "", mind);
    (out, asked)
}

#[test]
fn reads_steps_the_way_models_write_them() {
    assert_eq!(parse("click 12"), Some(Step::Click("click", Target::Number(12))));
    assert_eq!(parse("1. click [3]"), Some(Step::Click("click", Target::Number(3))));
    assert_eq!(parse("- click \"Sign in\""), Some(Step::Click("click", Target::Named("Sign in".into()))));
    assert_eq!(parse("click 4 \"Next\""), Some(Step::Click("click", Target::Number(4))));
    assert_eq!(parse("click 0.42 0.31"), Some(Step::Click("click", Target::Place(0.42, 0.31))));
    assert_eq!(parse("click \"2026\""), Some(Step::Click("click", Target::Named("2026".into()))));
    assert_eq!(parse("type \"hi\\nthere\""), Some(Step::Type("hi\nthere".into())));
    assert_eq!(parse("key Cmd + T"), Some(Step::Key("cmd+t".into())));
    assert_eq!(parse("scroll up 3"), Some(Step::Scroll(0, 3, None)));
    assert_eq!(parse("drag 2 to 5"), Some(Step::Drag(Target::Number(2), Target::Number(5))));
    assert_eq!(parse("Sure, I will do that"), None);
    assert_eq!(parse("click"), None);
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
    assert!(system().len() < 3400, "{}", system().len());
}

#[test]
fn plain_requests_need_no_model() {
    let mut desk = Fake::default();
    assert_eq!(instant("Please open Safari.", &mut desk), Some(vec![Step::Open("Safari".into())]));
    assert_eq!(instant("go to github.com", &mut desk), Some(vec![Step::Url("https://github.com".into())]));
    assert_eq!(instant("search for black cats & dogs", &mut desk), Some(vec![Step::Url("https://www.google.com/search?q=black+cats+%26+dogs".into())]));
    assert_eq!(instant("scroll down", &mut desk), Some(vec![Step::Scroll(0, -1, None)]));
    assert_eq!(instant("open the first result", &mut desk), None);
    assert_eq!(instant("open Safari and find a cat", &mut desk), None);
    assert_eq!(instant("open İstanbul ẞ", &mut desk), None);
    let mut mind = Script::default();
    let mut desk = Fake { after: vec![("open_app Safari", screen("Safari", vec![control("AXButton", "Back", 1.0)]))], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "open Safari", true);
    assert_eq!((out.error, out.rounds, desk.did), (None, 0, vec!["open_app Safari".to_string()]));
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
    let mut mind = Script { plans: vec!["click 9"; 12], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "press it", true);
    assert!(out.error.is_some() && out.rounds <= 4, "{out:?}");
}

#[test]
fn it_stops_looking_at_the_same_screen() {
    let mut desk = Fake { scene: screen("App", vec![control("AXButton", "One", 1.0)]), ..Default::default() };
    let mut mind = Script { plans: vec!["look"; 12], ..Default::default() };
    let (out, _) = run(&mut desk, &mut mind, "what is there?", true);
    assert!(out.rounds <= 4 && mind.asked[1].contains("same screen"), "{out:?}");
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
            scene: Scene { app: app.into(), title: title.into(), controls: vec![control("AXTextArea", "Body", 1.0)], ..Default::default() },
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
        scene: Scene { app: "Visual Studio Code".into(), title: "main.rs".into(), controls: vec![control("AXTextArea", "Editor", 1.0)], ..Default::default() },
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
    // Nothing in the list, so it looks by itself every time.
    assert_eq!((mind.pictures, out.rounds, desk.did.len()), (2, 2, 1));
    let list = (0..6).map(|i| control("AXButton", &format!("B{i}"), i as f64)).collect();
    let mut desk = Fake { scene: screen("Notes", list), picture: true, ..Default::default() };
    let mut mind = Script { plans: vec!["click 1\nsee", "say There.\ndone"], ..Default::default() };
    run(&mut desk, &mut mind, "press one", true);
    assert_eq!(mind.pictures, 1);
}

/// Runs with a choice for pictures. Gives back what was asked on cards.
fn run_seeing(desk: &mut Fake, mind: &mut Script, sight: GlideSight, answer: Option<&str>) -> (Outcome, Vec<Question>) {
    let stop = AtomicBool::new(false);
    let mut cards = Vec::new();
    let out = Run::new(desk, &stop, &mut |_| {}, &mut |_| true)
        .asking(&mut |q| {
            cards.push(q.clone());
            answer.map(str::to_string)
        })
        .sight(sight)
        .go("press the picture", "", mind);
    (out, cards)
}

fn six(name: &str) -> Scene {
    screen("Notes", (0..6).map(|i| control("AXButton", &format!("{name}{i}"), i as f64)).collect())
}

#[test]
fn without_pictures_the_pixels_are_never_read() {
    for scene in [six("B"), screen("Paint", vec![])] {
        for (sight, plans) in [
            (GlideSight::Never, vec!["click 0.5 0.5\nsee", "watch #ff0000 click 1", "say I need a picture for that.\ndone"]),
            // Asking first asks nothing as long as the list is enough.
            (GlideSight::Ask, vec!["key ctrl+t\nlook", "say Done.\ndone"]),
        ] {
            let mut desk = Fake { scene: scene.clone(), picture: true, ..Default::default() };
            let mut mind = Script { plans, ..Default::default() };
            let (_, cards) = run_seeing(&mut desk, &mut mind, sight, Some("Allow once"));
            assert!(mind.plans.is_empty() && desk.looked.is_empty(), "{sight:?} {:?}", desk.looked);
            assert_eq!((cards.len(), mind.pictures), (0, 0));
        }
    }
}

#[test]
fn a_yes_counts_for_one_picture_or_for_the_task() {
    let plans = || vec!["see", "see", "say There.\ndone"];
    let mut desk = Fake { scene: six("B"), picture: true, ..Default::default() };
    let mut mind = Script { plans: plans(), ..Default::default() };
    let (_, cards) = run_seeing(&mut desk, &mut mind, GlideSight::Ask, Some("Allow once"));
    assert_eq!((cards.len(), mind.pictures), (2, 2));
    assert_eq!(cards[0].choices, ["Allow once", "Allow for this task", "Don't allow"]);
    assert_eq!(desk.looked, ["on", "picture", "off", "on", "picture", "off"]);

    let mut desk = Fake { scene: six("B"), picture: true, ..Default::default() };
    let mut mind = Script { plans: plans(), ..Default::default() };
    let (_, cards) = run_seeing(&mut desk, &mut mind, GlideSight::Ask, Some("Allow for this task"));
    assert_eq!(cards.len(), 1);
    assert!(mind.pictures >= 2 && !desk.looked.contains(&"off"));
}

#[test]
fn a_no_holds_for_the_whole_task() {
    let mut desk = Fake { scene: six("B"), picture: true, ..Default::default() };
    let mut mind = Script { plans: vec!["see", "see", "say I can't.\ndone"], ..Default::default() };
    let (out, cards) = run_seeing(&mut desk, &mut mind, GlideSight::Ask, Some("No, it is the button B3"));
    assert_eq!((cards.len(), mind.pictures, out.say.as_str()), (1, 0, "I can't."));
    assert!(desk.looked.is_empty(), "{:?}", desk.looked);
    // Said in their own words, so it helps.
    assert!(mind.asked[1].contains("it is the button B3") && mind.asked[1].contains("no pictures"), "{}", mind.asked[1]);
    // Stop on the card ends the task.
    let mut desk = Fake { scene: six("B"), picture: true, ..Default::default() };
    let mut mind = Script { plans: vec!["see", "click \"B1\"\ndone"], ..Default::default() };
    run_seeing(&mut desk, &mut mind, GlideSight::Ask, None);
    assert_eq!((mind.asked.len(), desk.did.len()), (1, 0));
}

#[test]
fn a_color_is_watched_only_after_a_yes() {
    let mut desk = Fake { scene: six("B"), ..Default::default() };
    let mut mind = Script { plans: vec!["watch #ff0000 click 1", "say Done.\ndone"], ..Default::default() };
    let (_, cards) = run_seeing(&mut desk, &mut mind, GlideSight::Ask, Some("Allow once"));
    assert_eq!((cards.len(), &desk.looked[..]), (1, &["on", "hands", "off"][..]));
}

#[test]
fn without_pictures_a_click_that_did_nothing_is_noticed() {
    for (after, noticed) in [(vec![], true), (vec![("click B1", six("C"))], false)] {
        let mut desk = Fake { scene: six("B"), after, ..Default::default() };
        let mut mind = Script { plans: vec!["click \"B1\"\nlook", "say Done.\ndone"], ..Default::default() };
        run_seeing(&mut desk, &mut mind, GlideSight::Never, None);
        assert_eq!(mind.asked[1].contains("nothing changed in the list"), noticed, "{}", mind.asked[1]);
    }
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
    fn picture(&mut self, _: usize) -> Option<String> {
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
    let stop = AtomicBool::new(false);
    let out = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true).go("press three", "", &mut mind);
    assert_eq!((out.steps, out.say.as_str()), (3, "There."));
    // Looks are counted, not milliseconds, so a busy computer does not fail this.
    // One at the start and two after each click.
    assert!(desk.0 <= 7, "{} looks", desk.0);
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
    let all: Vec<String> = ["grok/grok-4.7", "grok/grok-4.7-build-fast", "anthropic/claude-haiku-5-5", "openai/gpt-5-mini"].map(String::from).into();
    assert_eq!(quick("grok/grok-4.7", &all).as_deref(), Some("grok/grok-4.7-build-fast"));
    assert_eq!(quick("grok/grok-4.7-build-fast", &all), None);
    assert_eq!(quick("zai/glm-4.6", &all), None);
    assert_eq!(quick("anthropic/claude-opus-5-6", &all).as_deref(), Some("anthropic/claude-haiku-5-5"));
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
            .go(task, "", &mut Model::new(id.into(), id.into(), false, stop.clone()));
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

#[test]
fn it_reads_what_hands_can_do() {
    use crate::glide_hands::{Reflex, Watch};
    assert_eq!(parse("click 420 310"), Some(Step::Click("click", Target::Place(0.42, 0.31))));
    assert_eq!(parse("click(12)"), Some(Step::Click("click", Target::Number(12))));
    assert_eq!(parse("hold w 3"), Some(Step::Hold("w".into(), Some(3.0))));
    assert_eq!(parse("hold right mouse for 1.5s"), Some(Step::Hold("right mouse".into(), Some(1.5))));
    assert_eq!(parse("hold shift"), Some(Step::Hold("shift".into(), None)));
    assert_eq!(parse("turn 300 -50"), Some(Step::Turn(300.0, -50.0)));
    assert_eq!(parse("drag 100 200 to 300 400"), Some(Step::Drag(Target::Place(0.1, 0.2), Target::Place(0.3, 0.4))));
    assert_eq!(parse("throw \"Ball\" to \"Hoop\""), Some(Step::Throw(Target::Named("Ball".into()), Target::Named("Hoop".into()))));
    assert!(matches!(parse("draw 0 0 500 500 1000 0"), Some(Step::Draw(p)) if p.len() == 3));
    assert_eq!(parse("draw 1 2 3"), None);
    assert_eq!(parse("watch #ff0000 hit 5 in 250 250 750 750"), Some(Step::Watch(Watch { rgb: [255, 0, 0], act: Reflex::Hit, secs: 5.0, area: [0.25, 0.25, 0.5, 0.5] })));
    assert_eq!(parse("scroll down 2 at \"List\""), Some(Step::Scroll(0, -2, Some(Target::Named("List".into())))));
    assert_eq!(parse("wait 0.5"), Some(Step::Rest(0.5)));
    assert_eq!(parse("wait \"Saved\""), Some(Step::Wait("Saved".into())));
    assert_eq!(parse("plan Find it | Write it"), Some(Step::Plan(vec!["Find it".into(), "Write it".into()])));
}

#[test]
fn a_question_about_folders_shows_the_real_ones() {
    assert_eq!(parse("ask Which folder should I use? | Desktop | Documents"), Some(Step::Folder("Which folder should I use?".into())));
    assert_eq!(parse("ask Which color? | Red | Blue"), Some(Step::Ask("Which color? | Red | Blue".into())));
    assert_eq!(parse("open https://a.org/b"), Some(Step::Url("https://a.org/b".into())));
    assert_eq!(parse("open Mail and compose the message."), Some(Step::Open("Mail".into())));
}

#[test]
fn it_never_picks_an_expensive_model() {
    let all: Vec<String> = ["codex/gpt-6.3-astra", "codex/gpt-6.2-sol", "codex/gpt-6.1-terra", "codex/gpt-6-luna"].map(String::from).into();
    assert_eq!(quick("codex/gpt-6.3-astra", &all).as_deref(), Some("codex/gpt-6-luna"));
    assert_eq!(strong("codex/gpt-6.3-astra", &all), "codex/gpt-6.1-terra");
    assert_eq!(strong("codex/gpt-6-luna", &all), "codex/gpt-6.1-terra");
    assert_eq!(strong("ollama/qwen3", &["ollama/qwen3".to_string()]), "ollama/qwen3");
}

#[test]
fn an_answer_on_a_card_goes_back_into_the_work() {
    let list = (0..6).map(|i| control("AXButton", &format!("B{i}"), i as f64)).collect();
    let mut desk = Fake { scene: screen("Notes", list), ..Default::default() };
    let mut mind = Script { plans: vec!["plan Pick one | Press it\nask Which one? | B1 | B2", "did 1\nclick \"B2\"\nsay Pressed.\ndone"], ..Default::default() };
    let stop = AtomicBool::new(false);
    let mut shown = Vec::new();
    let out = Run::new(&mut desk, &stop, &mut |_| {}, &mut |_| true)
        .asking(&mut |q| {
            shown.push(q.clone());
            Some("B2".into())
        })
        .go("press one of them", "", &mut mind);
    assert_eq!((out.say.as_str(), shown.len(), shown[0].choices.len()), ("Pressed.", 1, 2));
    assert!(mind.asked[1].contains("the person said: B2") && mind.asked[1].contains("Plan: 1 Pick one | 2 Press it"), "{}", mind.asked[1]);
    assert_eq!(desk.did, ["click B2"]);
}

#[test]
fn a_place_on_a_send_button_still_asks() {
    let (x, y) = crate::desktop::place(0.5, 0.5);
    let mut send = control("AXButton", "Send", x);
    (send.y, send.w, send.h) = (y, 40.0, 20.0);
    let mut desk = Fake { scene: screen("Mail", vec![send]), ..Default::default() };
    let mut mind = Script { plans: vec!["click 500 500\ndone"], ..Default::default() };
    let (_, asked) = run(&mut desk, &mut mind, "send it", false);
    assert_eq!((asked.len(), desk.did.len()), (1, 0));
}

/// The real Mac, without the panel: `VOUY_BIN=… GLIDE_MODEL=a/b GLIDE_TASK="…" cargo test glide_on_this_mac -- --ignored --nocapture --test-threads=1`
#[cfg(vouy_preview)]
#[test]
#[ignore]
fn glide_on_this_mac() {
    let id = std::env::var("GLIDE_MODEL").unwrap();
    let task = std::env::var("GLIDE_TASK").unwrap();
    crate::preview::eyes_start();
    let stop = Arc::new(AtomicBool::new(false));
    let (start, mut read, mut wrote) = (Instant::now(), 0, 0);
    let mut desk = Computer::default();
    let out = Run::new(
        &mut desk,
        &stop,
        &mut |e| match e {
            Event::Usage(r, w) => {
                read += r;
                wrote += w;
            }
            e => println!("{:6} ms {e:?}", start.elapsed().as_millis()),
        },
        &mut |q| {
            println!("asks: {q}");
            true
        },
    )
    .asking(&mut |q| {
        println!("question: {q:?}");
        std::env::var("GLIDE_ANSWER").ok()
    })
    .go(&task, "", &mut Model::new(id.clone(), id.clone(), false, stop.clone()));
    println!("{} ms, {} rounds, {read} in, {wrote} out | {:?} | {:?}", start.elapsed().as_millis(), out.rounds, out.say, out.error);
    crate::preview::eyes_stop();
}

#[test]
fn a_poem_is_typed_whole_and_only_into_the_new_window() {
    let old = screen("TextEdit", vec![control("AXTextArea", "my old text", 1.0)]);
    let plan = "key cmd+n\ntype The Sea\n\nWaves come in\nand go again\ndone";
    let mut desk = Fake { scene: old.clone(), after: vec![("key cmd+n", screen("TextEdit", vec![control("AXTextArea", "", 1.0)]))], ..Default::default() };
    run(&mut desk, &mut Script { plans: vec![plan], ..Default::default() }, "write a poem", true);
    assert_eq!(desk.did, ["key cmd+n", "type The Sea", "type \n\nWaves come in", "type \nand go again"]);
    // No new window came: the old text stays as it is.
    let mut desk = Fake { scene: old, ..Default::default() };
    run(&mut desk, &mut Script { plans: vec![plan, "say It did not open.\ndone"], ..Default::default() }, "write a poem", true);
    assert_eq!(desk.did, ["key cmd+n"]);
}

#[test]
fn it_asks_before_it_wipes_a_document() {
    let page = |text: &str| Control { focused: true, value: text.into(), ..control("AXTextArea", "", 1.0) };
    let script = || Script { plans: vec!["key cmd+a\ntype The Sea\ndone"], ..Default::default() };
    let mut desk = Fake { scene: screen("TextEdit", vec![page("my letter")]), ..Default::default() };
    let (_, asked) = run(&mut desk, &mut script(), "write about the sea", false);
    assert_eq!((desk.did, asked), (vec!["key cmd+a".to_string()], vec!["Replace the text that is open in TextEdit?".to_string()]));
    // An empty page, and what it wrote itself, need no question.
    let mut desk = Fake { scene: screen("TextEdit", vec![page("")]), ..Default::default() };
    assert!(run(&mut desk, &mut script(), "write about the sea", false).1.is_empty());
    let mut desk = Fake { scene: screen("TextEdit", vec![page("my letter")]), ..Default::default() };
    let mut own = Script { plans: vec!["type one\nkey cmd+a\ntype two\ndone"], ..Default::default() };
    assert!(run(&mut desk, &mut own, "write about the sea", false).1.is_empty());
}

#[test]
fn navigation_shortcuts_stay_local() {
    for command in ["go back", "go forward", "refresh", "new window", "zoom in", "zoom out"] {
        let mut desk = Fake::default();
        assert!(matches!(instant(command, &mut desk).as_deref(), Some([Step::Key(_)])), "{command}");
        assert!(instant(&format!("{command} and type tomorrow"), &mut desk).is_none());
    }
}

#[test]
fn twenty_local_commands_do_not_request_a_plan() {
    for command in [
        "open Safari", "go to github.com", "search for black cats", "scroll up", "scroll down",
        "go back", "go forward", "refresh", "new window", "zoom in", "zoom out", "new tab",
        "close tab", "undo", "copy", "paste", "select all", "save", "press escape", "press enter",
    ] {
        let mut desk = Fake::default();
        let mut mind = Script::default();
        let (out, _) = run(&mut desk, &mut mind, command, true);
        assert!(out.error.is_none(), "{command} {:?}",out.error);
        assert_eq!(out.rounds,0,"{command}");
        assert!(mind.asked.is_empty(),"{command}");
        assert_eq!(desk.did.len(),1,"{command}");
    }
}
