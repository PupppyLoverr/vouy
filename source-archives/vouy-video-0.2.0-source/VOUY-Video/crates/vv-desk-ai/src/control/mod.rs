//! Who edits the film: the person, or an AI that was handed a part of it.
//!
//! - `live`: fills [`AiView`] from the engine; every view of the window reads that
//! - `gets`: what an AI can be given now, from the selection and the settings
//! - `film`: a whole film made in stages, the yes to its treatment, and going on
//! - `switch`: the control switch in the top bar
//! - `sheet`: the hand-over sheet, also for an agent that asks
//! - `questions`: questions about things outside the film
//! - `steps`: the steps of an AI and the talk with it, in the right side
//! - `talk`: the lines of the talk, and the whole of it over the picture
//! - `messages`: what is said when a part comes back
//! - `offers`: films that wait for the person: made by an agent alone, or newer than the saved file

pub mod film;
mod gets;
pub mod live;
mod messages;
mod offers;
pub mod questions;
mod sheet;
mod steps;
mod switch;
mod talk;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui::{AnyView, AnyWindowHandle, App, Bounds, Entity, Global, Pixels, SharedString, Window};
use serde_json::{Value, json};
use vv_core::Id;
use vv_core::editor::PERSON;
use vv_core::control::{ASSISTANT, AtWork, Part};
use vv_engine::Event;
use vv_mcp::{CallContext, Content, ToolResult};
use vv_tools::Sheet;
use vv_tools::assistant::Ending;

use crate::ai_state::{self, About, AgentAtWork, Area, Asks, WorkState};
use crate::assistant::talk::room;
use crate::connections::own;
use crate::registry::{Registry, Selected};
use crate::state::{AppEvent, AppState, Page, Selection, app, transport};
use crate::ui::{Place, Tone, toast, toast_with};
use crate::{agents, asks, commands};
use live::Waiting;

/// How long the window gathers what the engine tells before it reads the state again.
const GATHER: Duration = Duration::from_millis(30);

struct Control {
    window: AnyWindowHandle,
    /// The hand-overs as they were last read, to tell what came back to the person since.
    jobs: Vec<AtWork>,
    /// The film they belong to, as the engine numbers the films it opens.
    film: u64,
    /// The person asked for the steps while something is selected, or to see the talk while no AI has a part.
    steps: bool,
    selection: Selection,
    /// The hand-over whose steps show, when there is more than one.
    whose: Option<Id>,
    /// The last hand-over to the built-in AI in this window.
    own: Option<Id>,
    /// What the next request in the field gets, when the person chose something else than their setting.
    part: Option<(Area, Selection)>,
    /// The whole talk lies over the picture.
    wide: bool,
    face: Entity<steps::Steps>,
    talk: Entity<talk::Wide>,
    /// The sheets of agents that were put before the person once. Afterwards the switch opens them.
    shown: HashSet<u64>,
    told: messages::Told,
}

impl Global for Control {}

pub fn register(r: &mut Registry) {
    asks::control::answer(asks::control::Answers { hand, pause: |_, cx| pause_or_resume(cx), above_side: steps::above, side, over_picture, goes_to: gets::goes_to, close_talk, choose_part: gets::choose, question, offers: offers::rows, less_than_film: gets::less_than_film, ask_film: gets::whole_film, hand_film: sheet::open_film });
    r.top_centre(|window, cx| switch::Switch::new(window, cx).into());
    r.command(commands::command("open.assistant", "Open the talk", "AI", "message", |_, cx| turn_wide(cx)).in_film().checked(|cx| wide(cx)));
    r.command(commands::command("ai.yes", "Give the AI the first answer", "AI", "check", |w, cx| reply(0, w, cx)).needs(asks_something, NOTHING_ASKED));
    r.command(commands::command("ai.no", "Give the AI the second answer", "AI", "x", |w, cx| reply(1, w, cx)).needs(asks_something, NOTHING_ASKED));
    let turn = |_: &mut Window, cx: &mut App| if in_sight(cx) { hide_steps(cx) } else { go_to_steps(cx) };
    r.command(commands::command("ai.steps", "Show the steps", "AI", "list-details", turn).needs(|cx| !ai_state::current(cx).agents.is_empty(), "No AI edits the film").checked(in_sight));
}

const NOTHING_ASKED: &str = "No AI asks anything";

/// Begins to follow the engine. Call it once, when the window is there.
pub fn start(window: &mut Window, cx: &mut App) {
    if cx.has_global::<Control>() {
        return;
    }
    let tools = agents::app(cx);
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
    let tell = tx.clone();
    let guard = tools.session.subscribe(move |e| {
        if matches!(e, Event::Control { .. } | Event::Project { .. } | Event::Opened) {
            tell.unbounded_send(()).ok();
        }
    });
    tools.on_sheets_change(move || _ = tx.unbounded_send(()));
    let state = app(cx);
    let (face, talk) = (steps::Steps::new(cx), talk::Wide::new(cx));
    cx.set_global(Control {
        window: window.window_handle(),
        jobs: vec![],
        film: tools.session.seen().project,
        steps: false,
        selection: state.read(cx).selection.clone(),
        whose: None,
        own: None,
        part: None,
        wide: false,
        face,
        talk,
        shown: HashSet::new(),
        told: messages::Told::default(),
    });
    cx.subscribe(&state, |state, e, cx| match e {
        // A selection that an AI made to show something is not the hand of the person.
        AppEvent::Reveal(_) => {
            let now = state.read(cx).selection.clone();
            cx.global_mut::<Control>().selection = now;
        }
        AppEvent::Opened => {
            let c = cx.global_mut::<Control>();
            (c.steps, c.wide, c.part) = (false, false, None);
            refresh(cx);
        }
        _ => {}
    })
    .detach();
    cx.observe(&state, |_, cx| looked_elsewhere(cx)).detach();
    let mut told = Instant::now();
    cx.observe(&transport(cx), move |t, cx| {
        // While the film plays the place changes with every frame. Twice a second is enough for an agent.
        if !t.read(cx).playing || told.elapsed() > Duration::from_millis(500) {
            told = Instant::now();
            tell_focus(cx);
        }
    })
    .detach();
    let (talks, links) = (room(cx), own::links(cx));
    let mut were = (false, false, false);
    cx.observe(&talks, move |r, cx| {
        // Every word of an answer comes by here. The hand-over is read again only when the job began, ended or asks.
        let s = &r.read(cx).shown;
        let now = (s.running, s.asks.is_some(), s.waits.is_some());
        if std::mem::replace(&mut were, now) != now {
            refresh(cx);
        }
    })
    .detach();
    cx.observe(&links, |_, cx| name_it(cx)).detach();
    cx.on_app_quit(|cx| {
        agents::app(cx).session.set_person_present(false);
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        let _guard = guard;
        while rx.next().await.is_some() {
            cx.background_executor().timer(GATHER).await;
            while rx.try_recv().is_ok() {}
            cx.update(refresh);
        }
    })
    .detach();
    name_it(cx);
    looked_elsewhere(cx);
    refresh(cx);
    offers::start(cx);
}

/// The built-in AI is called by the family of the model that is chosen.
fn name_it(cx: &mut App) {
    // A design picture has its own name.
    if ai_state::made_up(cx) {
        return;
    }
    let model = own::answers(cx).map(|e| e.connection.model);
    let before = ai_state::built_in(cx);
    ai_state::set_built_in(model.as_deref(), cx);
    if ai_state::built_in(cx) != before {
        refresh(cx);
    }
}

/// The person did something in the window: an agent may ask what they look at, and the hand chooses the face of the
/// right side.
fn looked_elsewhere(cx: &mut App) {
    let state = app(cx);
    let s = state.read(cx);
    let (now, editor, nothing) = (s.selection.clone(), s.page == Page::Editor, nothing_selected(s));
    let session = s.session.clone();
    // From the first film on the person holds the film. An AI edits only what it was given.
    if editor && !session.person_present() {
        session.set_person_present(true);
    }
    if editor {
        tell_focus(cx);
    }
    let c = cx.global_mut::<Control>();
    if c.selection != now {
        c.steps &= nothing;
        c.selection = now;
    }
}

fn nothing_selected(s: &AppState) -> bool {
    s.selected().0 == Selected::Nothing
}

fn tell_focus(cx: &mut App) {
    let s = app(cx).read(cx);
    if s.page == Page::Editor {
        let focus = s.focus();
        agents::app(cx).set_person_focus(Some(focus));
    }
}

/// Reads the state of the engine again and shows it. In a design picture the made-up state stays.
pub fn refresh(cx: &mut App) {
    if !cx.has_global::<Control>() {
        return;
    }
    let tools = agents::app(cx);
    let session = tools.session.clone();
    let (mut view, film) = (session.control_view(), session.seen().project);
    // A job that ended by itself and changed nothing leaves nothing to look at.
    let idle: Vec<Id> = view.agents.iter().filter(|a| a.state == vv_core::control::WorkState::Done && a.changes == 0).map(|a| a.job).collect();
    if !idle.is_empty() {
        idle.iter().for_each(|job| session.looked(*job));
        cx.global_mut::<Control>().told.finished.extend(idle);
        view = session.control_view();
    }
    let project = session.project();
    let since = view.since.and_then(|job| session.since(job));
    let built_in = ai_state::built_in(cx);
    let waiting = waiting(cx);
    // A film in stages is handed over by the one who leads it, on its own thread.
    let own = room(cx).read(cx).film.then(|| view.of(ASSISTANT).filter(|a| live_job(a)).map(|a| a.job)).flatten();
    ai_state::show(live::view(&view, since.as_ref(), &waiting, &project, &built_in), cx);
    let c = cx.global_mut::<Control>();
    c.own = own.or(c.own);
    let before = std::mem::replace(&mut c.jobs, view.agents.iter().filter(|a| live_job(a)).cloned().collect());
    if std::mem::replace(&mut c.film, film) == film {
        messages::came_back(&before, &view.agents, &project, cx);
    }
    keep_step(&before, &view.agents, cx);
    ask_the_person(cx);
}

fn live_job(a: &AtWork) -> bool {
    !matches!(a.state, vv_core::control::WorkState::Done | vv_core::control::WorkState::TakenBack)
}

/// The talk of the built-in AI goes with its hand-over: whoever takes the part back or pauses it, by whatever door,
/// stops the talk too. When the AI itself says that it is done, it may still say so in words.
fn keep_step(before: &[AtWork], after: &[AtWork], cx: &mut App) {
    let room = room(cx);
    if !room.read(cx).shown.running || room.read(cx).shown.stopping {
        return;
    }
    let paused = after.iter().any(|a| a.name == ASSISTANT && a.state == vv_core::control::WorkState::Paused);
    let finished = &cx.global::<Control>().told.finished;
    if taken_back(before, after, finished) {
        room.update(cx, |r, cx| r.let_go(cx));
    } else if paused {
        room.update(cx, |r, cx| r.pause(cx));
    }
}

/// Whether the built-in AI lost its part. An earlier job of it can stand in the view beside that, until the person looked
/// at its changes.
fn taken_back(before: &[AtWork], after: &[AtWork], finished: &HashSet<Id>) -> bool {
    let of = |a: &&AtWork| a.name == ASSISTANT && live_job(a);
    match before.iter().find(|a| of(a) && !finished.contains(&a.job)) {
        Some(was) => !after.iter().any(|a| of(&a)) && !after.iter().any(|a| a.job == was.job && a.state == vv_core::control::WorkState::Done),
        None => false,
    }
}

/// What waits for the person beside the hand-overs, for each AI: a question of permission, or a limit.
fn waiting(cx: &mut App) -> Vec<Waiting> {
    let mut out: Vec<Waiting> = questions::open(cx)
        .iter()
        .map(|r| Waiting { who: r.who.clone(), text: questions::sentence(r, &ai_state::built_in_first(cx)), answers: questions::answers(r, cx).iter().map(|a| a.0.to_string()).collect(), about: About::Outside(r.id) })
        .collect();
    let room = room(cx);
    if let Some(q) = &room.read(cx).shown.asks {
        let (text, answers) = talk::limit_words(q, room.read(cx).next, &ai_state::built_in_first(cx));
        out.push(Waiting { who: ASSISTANT.into(), text, answers, about: About::Limit });
    }
    out
}

/// The sheets of agents that ask for something, oldest first. Empty in a design picture.
pub fn sheets(cx: &App) -> Vec<Sheet> {
    if ai_state::made_up(cx) { vec![] } else { agents::app(cx).sheets() }
}

/// Puts a new question before the person, unless they are writing or answering something else. Then the switch says
/// that an agent asks, and opens it.
fn ask_the_person(cx: &mut App) {
    let fresh: Vec<u64> = sheets(cx).iter().map(|s| s.id).filter(|id| !cx.global::<Control>().shown.contains(id)).collect();
    if fresh.is_empty() {
        return;
    }
    let window = cx.global::<Control>().window;
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, cx| {
                if crate::ui::typing(window) || crate::ui::blocked(cx) || crate::hand::now(cx).is_some() {
                    return;
                }
                cx.global_mut::<Control>().shown.extend(fresh);
                sheet::open_first(window, cx);
            })
            .ok();
    });
}

// Acts

/// The AIs that hold a part now.
pub fn at_work(cx: &App) -> Vec<AgentAtWork> {
    ai_state::current(cx).agents.iter().filter(|a| a.holds()).cloned().collect()
}

/// Hand over, or take back (Shift H).
fn hand(window: &mut Window, cx: &mut App) {
    match at_work(cx).as_slice() {
        [] => hand_over(window, cx),
        [one] => take_back(&one.who, cx),
        _ => switch::menu(window, cx),
    }
}

/// Opens the sheet for the built-in AI, or the settings where a model is connected.
fn hand_over(window: &mut Window, cx: &mut App) {
    if ai_state::made_up(cx) || own::answers(cx).is_some() {
        sheet::open_own(window, cx);
    } else {
        commands::run("connections.model", window, cx);
        toast(Tone::Info, "Connect a model first. Then you can hand it a part of the film.", cx);
    }
}

/// Runs an act of the person on the hand-overs, by the same door that a script uses. The answer is a sentence.
fn person_hand(action: &str, who: &str, more: Value, cx: &mut App) -> Result<String, String> {
    let mut arguments = json!({ "action": action, "agent": who });
    if let (Some(a), Value::Object(more)) = (arguments.as_object_mut(), more) {
        a.extend(more);
    }
    let result = agents::app(cx).call(PERSON, "person_hand", &arguments, &CallContext::detached());
    if result.is_error { Err(words_of(&result, cx)) } else { Ok(words_of(&result, cx)) }
}

/// What a tool said, with the built-in AI by its shown name.
fn words_of(r: &ToolResult, cx: &App) -> String {
    let text: Vec<&str> = r.content.iter().filter_map(|c| if let Content::Text(t) = c { Some(t.as_str()) } else { None }).collect();
    named(&text.join(" "), cx)
}

/// A sentence of the engine, which knows the built-in AI by another name than the window.
pub fn named(text: &str, cx: &App) -> String {
    let first = text.strip_prefix(ASSISTANT).map(|rest| format!("{}{rest}", ai_state::built_in_first(cx)));
    first.as_deref().unwrap_or(text).replace(&format!(" {ASSISTANT} "), &format!(" {} ", ai_state::built_in(cx)))
}

fn act(action: &str, who: &str, more: Value, cx: &mut App) -> bool {
    if who.is_empty() {
        return false;
    }
    match person_hand(action, who, more, cx) {
        Ok(_) => true,
        Err(why) => {
            commands::complain(why, cx);
            false
        }
    }
}

/// The part is the person's again, and the AI stops after the change it is writing. The message comes with the new
/// state, whoever took the part back.
pub fn take_back(who: &str, cx: &mut App) {
    if act("take_back", who, Value::Null, cx) {
        refresh(cx);
    }
}

pub fn hand_back(who: &str, cx: &mut App) {
    let session = agents::app(cx).session.clone();
    let back = session.hand_back(who);
    let film = session.control_view().of(who).is_some_and(|a| a.film);
    if back.is_ok() && !film {
        // The press is the yes to go on where it stopped. A treatment is said yes to by itself.
        session.approve(who);
    }
    match back {
        Ok(_) if film && session.control_view().of(who).is_some_and(|a| a.question.is_some()) => {}
        Ok(_) if who == ASSISTANT => {
            let room = room(cx);
            room.update(cx, |r, cx| r.after_pause(cx));
            show_steps(cx);
        }
        Ok(_) => {}
        Err(why) => {
            let why = named(&why.to_string(), cx);
            commands::complain(why, cx);
        }
    }
    refresh(cx);
}

pub fn pause(who: &str, cx: &mut App) {
    if act("pause", who, Value::Null, cx) && who == ASSISTANT {
        room(cx).update(cx, |r, cx| r.pause(cx));
    }
    refresh(cx);
}

pub fn resume(who: &str, cx: &mut App) {
    if act("resume", who, Value::Null, cx) && who == ASSISTANT {
        // It still waits for a yes about its plan. The question shows again, and its answer goes on.
        let asks = agents::app(cx).session.control_view().of(ASSISTANT).is_some_and(|a| a.state == vv_core::control::WorkState::Asking);
        if !asks {
            room(cx).update(cx, |r, cx| r.after_pause(cx));
        }
    }
    refresh(cx);
}

/// P: pauses every AI that edits, or lets them go on when all are paused.
fn pause_or_resume(cx: &mut App) {
    let all = at_work(cx);
    let paused = all.iter().all(|a| a.state == WorkState::Paused);
    for a in &all {
        match paused {
            true => resume(&a.who, cx),
            false if a.state != WorkState::Paused => pause(&a.who, cx),
            false => {}
        }
    }
}

pub fn set_asks(who: &str, asks: Asks, cx: &mut App) {
    let asks = match asks {
        Asks::EveryStage => "every_stage",
        Asks::StartAndEnd => "start_and_end",
        Asks::Never => "never",
    };
    act("asks", who, json!({ "asks": asks }), cx);
    refresh(cx);
}

/// The yes of the person before it told a plan.
pub fn start_now(who: &str, cx: &mut App) {
    act("yes", who, Value::Null, cx);
    refresh(cx);
}

/// The person chose the answer with this number to the question of an AI.
pub fn answer(a: &AgentAtWork, i: usize, window: &mut Window, cx: &mut App) {
    let Some(q) = &a.question else { return };
    let Some(words) = q.answers.get(i) else { return };
    if a.who.is_empty() {
        return;
    }
    match q.about {
        About::Treatment(id) => match i {
            0 => film::yes(&a.who, id, cx),
            1 => film::send_back(&a.who, window, cx),
            _ => film::read(window, cx),
        },
        About::Stage if i == 0 => {
            act("yes", &a.who, Value::Null, cx);
            told_the_talk(&a.who, words, cx);
        }
        // "Stop here" after a stage ends the work, "Not yet" before the first change only holds it up.
        About::Stage if words == "Stop here" => take_back(&a.who, cx),
        About::Stage => pause(&a.who, cx),
        About::Work => {
            act("answer", &a.who, json!({ "text": words }), cx);
            told_the_talk(&a.who, words, cx);
        }
        About::Outside(id) => questions::answer(id, i, cx),
        About::Limit => talk::answer_limit(i, window, cx),
    }
    refresh(cx);
}

/// Whether an AI waits for an answer of the person.
fn asks_something(cx: &App) -> bool {
    !sheets(cx).is_empty() || questions::waits(cx) || ai_state::current(cx).agents.iter().any(|a| a.holds() && a.question.is_some())
}

/// What a press of the answer key does.
#[derive(Debug, PartialEq)]
enum Reply {
    /// Its question is in sight, so the press answers it.
    Answer(Id),
    /// The sheet of an agent that asks for a part.
    Sheet,
    /// A question about something outside the film.
    Outside,
    /// Its question comes into sight, and the next press answers it.
    Show(Id),
    Nothing,
}

/// Nothing is answered that the person cannot see. `seen` is the job whose question stands in the right side.
fn meant(asking: &[AgentAtWork], seen: Option<Id>, sheet: bool, outside: bool) -> Reply {
    let inside = |a: &&AgentAtWork| a.question.as_ref().is_some_and(|q| !matches!(q.about, About::Outside(_)));
    if let Some(a) = asking.iter().filter(inside).find(|a| Some(a.id) == seen) {
        return Reply::Answer(a.id);
    }
    if sheet {
        return Reply::Sheet;
    }
    if outside {
        return Reply::Outside;
    }
    asking.iter().find(inside).map_or(Reply::Nothing, |a| Reply::Show(a.id))
}

/// Answers the question of an AI from wherever the hand is (Alt Enter and Alt Shift Enter). An open sheet takes these
/// keys itself.
fn reply(i: usize, window: &mut Window, cx: &mut App) {
    if crate::ui::blocked(cx) {
        return;
    }
    let asking: Vec<AgentAtWork> = at_work(cx).into_iter().filter(|a| a.question.is_some()).collect();
    let face = cx.global::<Control>().face.clone();
    let seen = face.read(cx).asked().filter(|_| in_sight(cx) && app(cx).read(cx).frame.right);
    let outside = !questions::open(cx).is_empty();
    match meant(&asking, seen.map(|s| s.0), !sheets(cx).is_empty(), outside) {
        // The first press after a question came was meant for something else.
        Reply::Answer(_) if seen.is_some_and(|s| s.1.elapsed() < sheet::SETTLE) => {}
        Reply::Answer(id) => {
            let Some(a) = asking.iter().find(|a| a.id == id) else { return };
            if a.question.as_ref().is_some_and(|q| q.answers.is_empty()) {
                asks::palette::ask(window, cx);
            } else {
                answer(a, i, window, cx);
            }
        }
        Reply::Sheet => sheet::open_first(window, cx),
        Reply::Outside => questions::show(window, cx),
        Reply::Show(id) => {
            cx.global_mut::<Control>().whose = Some(id);
            go_to_steps(cx);
        }
        Reply::Nothing => toast(Tone::Info, format!("{NOTHING_ASKED}."), cx),
    }
}

/// The question on the open sheet of an agent, for the bottom line: the sentence, and what Enter and Esc do.
fn question(cx: &App) -> Option<asks::Question> {
    questions::in_words(cx).or_else(|| sheet::in_words(cx))
}

/// The built-in AI ends its turn when it asks. The answer begins the next one.
fn told_the_talk(who: &str, words: &str, cx: &mut App) {
    if who != ASSISTANT {
        return;
    }
    if room(cx).read(cx).film {
        return film::answered(who, cx);
    }
    let (room, focus) = (room(cx), app(cx).read(cx).focus());
    if !room.read(cx).shown.running {
        room.update(cx, |r, cx| r.say(words, focus, cx));
    }
}

/// What a hand-over gives, and whether the words of the person are the yes to begin.
pub struct Terms {
    pub part: Part,
    pub sequence: Option<Id>,
    pub asks: Asks,
    pub request: String,
    pub begin: bool,
    /// What is selected goes along.
    pub selection: bool,
}

/// Hands a part to the built-in AI and gives it the request. Every other AI goes the same way: first the hand-over,
/// then the work.
pub fn begin(terms: Terms, cx: &mut App) -> Result<(), String> {
    let room = room(cx);
    room.update(cx, |r, cx| r.may_begin(cx))?;
    let session = agents::app(cx).session.clone();
    let handed = session.hand_over(ASSISTANT, terms.part, terms.sequence, live::asks_of(terms.asks), &terms.request).map_err(|e| named(&e.to_string(), cx))?;
    if terms.begin {
        session.approve(ASSISTANT);
    }
    if let Some(fault) = handed.fault {
        toast(Tone::Bad, format!("The film as it was before could not be kept, so undoing all of it at once will not work. {fault}"), cx);
    }
    let focus = focus(terms.selection, cx);
    room.update(cx, |r, cx| r.say(&terms.request, focus, cx));
    let job = session.control_view().of(ASSISTANT).map(|a| a.job);
    let c = cx.global_mut::<Control>();
    // Beside other AIs the steps show the one that was just asked.
    (c.part, c.whose, c.own) = (None, job, job);
    show_steps(cx);
    refresh(cx);
    Ok(())
}

/// The last job of the built-in AI is over and the engine counts no change of it, whatever the AI says about it.
fn changed_nothing(cx: &App) -> bool {
    let job = cx.try_global::<Control>().and_then(|c| c.own);
    job.and_then(|j| app(cx).read(cx).session.since(j)).is_some_and(|x| live::without_change(&x))
}

/// The last job of the built-in AI is over and something of it stands in the film.
fn changed_something(cx: &App) -> bool {
    let job = cx.try_global::<Control>().and_then(|c| c.own);
    job.and_then(|j| app(cx).read(cx).session.since(j)).is_some_and(|x| x.changes.iter().any(|c| c.verdict != vv_core::control::Verdict::Undone))
}

/// A request that was written in the field: itself a hand-over, for this request only. While the built-in AI still
/// holds a part the words go to that work.
pub fn request(text: &str, selection: bool, cx: &mut App) -> Result<(), String> {
    let room = room(cx);
    if room.read(cx).shown.running {
        return Err(format!("{} still works on the last request. Pause it, take the part back, or pin a note with /.", ai_state::built_in_first(cx)));
    }
    let session = agents::app(cx).session.clone();
    let chosen = cx.global::<Control>().part.is_some();
    let held = session.control_view().of(ASSISTANT).filter(|a| live_job(a)).cloned();
    if let Some(a) = held.as_ref().filter(|a| a.film && !chosen) {
        // The words are what should be different. They are no yes.
        if a.question.as_ref().is_some_and(|q| q.gate && q.treatment.is_some()) {
            film::back(ASSISTANT, text, cx);
            return Ok(());
        }
        return Err(format!("{} makes this film in stages. Pin a note with /, or change a scene card in the whole film.", ai_state::built_in_first(cx)));
    }
    let held = held.is_some();
    if held && !chosen {
        room.update(cx, |r, cx| r.may_begin(cx))?;
        session.resume(ASSISTANT);
        session.approve(ASSISTANT);
        session.answer(ASSISTANT, text);
        let focus = focus(selection, cx);
        room.update(cx, |r, cx| r.say(text, focus, cx));
        show_steps(cx);
        refresh(cx);
        return Ok(());
    }
    let area = gets::for_request(cx);
    let part = live::part(&area).ok_or("That part is in a sequence that is not open.")?;
    let asks = live::asks(session.control_defaults().asks);
    begin(Terms { part, sequence: None, asks, request: text.into(), begin: true, selection }, cx)
}

/// What the person looks at, with what is selected only when that goes along.
fn focus(selection: bool, cx: &App) -> vv_ai::Focus {
    let mut f = app(cx).read(cx).focus();
    if !selection {
        f.clips.clear();
        f.media.clear();
    }
    f
}

/// The job of the built-in AI ended. The hand-over ends with it, unless it waits for the person.
pub fn talk_ended(ending: &Ending, waits: bool, cx: &mut App) {
    let session = agents::app(cx).session.clone();
    let Some(job) = session.control_view().of(ASSISTANT).filter(|a| live_job(a)).cloned() else { return refresh(cx) };
    match ending {
        // It asked something and waits for the answer.
        Ending::Done(_) if job.question.is_some() => {}
        Ending::Done(_) | Ending::Stopped => finish(cx),
        Ending::Failed(_) if !waits => finish(cx),
        // It can go on. Until the person says so it edits nothing.
        Ending::Asks(_) => {}
        Ending::Paused | Ending::Failed(_) => _ = session.pause(ASSISTANT),
    }
    if matches!(ending, Ending::Failed(_)) && !in_sight(cx) {
        toast_with(Tone::Bad, format!("{} stopped before it was done.", ai_state::built_in_first(cx)), "Show why", |_, cx| go_to_steps(cx), cx);
    }
    refresh(cx);
}

fn finish(cx: &mut App) {
    let tools = agents::app(cx);
    // By the tool and not by the session, so that folders and a budget end with the job.
    let result = tools.call(ASSISTANT, "work_tell", &json!({ "finished": true }), &CallContext::detached());
    if result.is_error {
        commands::complain(words_of(&result, cx), cx);
    }
}

// What the right side and the picture show

/// Whether the right side shows the steps and the talk now.
fn shows_steps(cx: &App) -> bool {
    let Some(c) = cx.try_global::<Control>() else { return false };
    c.steps || nothing_selected(app(cx).read(cx)) && ai_state::current(cx).agents.iter().any(|a| a.holds())
}

pub fn show_steps(cx: &mut App) {
    crate::since::leave(cx);
    cx.global_mut::<Control>().steps = true;
    app(cx).update(cx, |s, cx| s.show_side(false, cx));
    cx.refresh_windows();
}

/// The steps, also when the whole film stands in their place now.
pub fn go_to_steps(cx: &mut App) {
    leave_whole_film(cx);
    show_steps(cx);
}

/// Whether the person sees the steps now. The whole film has its own column.
fn in_sight(cx: &App) -> bool {
    shows_steps(cx) && !app(cx).read(cx).frame.whole_film
}

fn leave_whole_film(cx: &mut App) {
    let state = app(cx);
    if state.read(cx).frame.whole_film {
        state.update(cx, |s, cx| s.turn_whole_film(cx));
    }
}

pub fn hide_steps(cx: &mut App) {
    cx.global_mut::<Control>().steps = false;
    cx.refresh_windows();
}

fn side(_: &mut Window, cx: &mut App) -> Option<(SharedString, AnyView)> {
    if !shows_steps(cx) {
        return None;
    }
    let face = cx.global::<Control>().face.clone();
    Some((steps::title(cx), face.into()))
}

fn wide(cx: &App) -> bool {
    cx.try_global::<Control>().is_some_and(|c| c.wide)
}

pub fn turn_wide(cx: &mut App) {
    let c = cx.global_mut::<Control>();
    c.wide = !c.wide;
    if c.wide {
        // It lies over the picture, and the whole film has none there.
        leave_whole_film(cx);
    }
    cx.refresh_windows();
}

/// The whole talk over the picture, when it is not there yet.
fn open_talk(cx: &mut App) {
    if !wide(cx) {
        turn_wide(cx);
    }
}

fn close_talk(cx: &mut App) -> bool {
    let open = wide(cx);
    if open {
        turn_wide(cx);
    }
    open || crate::since::leave(cx)
}

fn over_picture(cx: &mut App) -> Option<AnyView> {
    let c = cx.try_global::<Control>()?;
    c.wide.then(|| c.talk.clone().into())
}

/// Where the sheets and the questions of an AI hang.
fn under_the_switch(cx: &App) -> Place {
    match switch::place(cx) {
        Some(at) if f32::from(at.size.width) > 0. => Place::Below(at),
        _ => Place::Upper,
    }
}

/// `at` moved so that something `width` wide is centred under it.
fn centred(at: Bounds<Pixels>, width: Pixels) -> Bounds<Pixels> {
    Bounds::new(gpui::point(at.center().x - width / 2., at.origin.y), gpui::size(width, at.size.height))
}

#[cfg(test)]
mod tests;
