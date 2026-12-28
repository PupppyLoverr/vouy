//! The agents of this computer: whether they may come in, setting one up in its program, the text to copy, and the keys.

use std::path::Path;
use std::time::Duration;

use gpui::{AnyElement, App, AppContext, ClipboardItem, Context, Entity, IntoElement, Render, SharedString, Window, div, prelude::*, px};
use vv_connect::identity::AgentCard;
use vv_core::control::Agent;

use vv_connect::programs::{self, AiProgram, Change, Home, Line, Link, Mark, Start};
use super::{Sign, block, state, text_box};
use crate::agents;
use crate::assistant::who_name;
use crate::commands::complain;
use crate::kit::{line, says};
use crate::theme::{BW, R_FIELD, Sizes, Theme, mono};
use crate::ui::{
    Choose, InputEvent, Look, TextInput, Tone, answer, button, dialog, field, form, h, nth, peak_dot, scroll_area, select, toast, toggle, v,
};

/// How often the settings of the programs are read again: the person or the program can change them too.
const LOOK: Duration = Duration::from_secs(1);

fn known(cx: &App) -> Vec<Agent> {
    agents::app(cx).session.control_view().known
}

/// How this app is started by another program. That program gets the same folder for its settings, or its key would be
/// unknown here.
fn start() -> Start {
    const HOME: &str = "VOUY_VIDEO_HOME";
    let mut start = Start::of(vv_cli::agent_program().unwrap_or_else(|_| "vouy-video".into()));
    start.env.extend(std::env::var(HOME).ok().filter(|v| !v.is_empty()).map(|v| (HOME.to_owned(), v)));
    start
}

/// Where a program stands, for its row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// It is in the film's list of agents and there now.
    Connected,
    /// Its settings name this app, and it is not here now.
    SetUp,
    /// Its settings name this app, and that does not work any more.
    Broken,
    Found,
    /// Only the text to copy can be given.
    ByHand,
}

/// `here` says whether an agent is connected now. That comes from the engine and never from the settings.
fn standing(p: &AiProgram, here: impl Fn(&str) -> bool) -> Standing {
    match &p.link {
        Link::Yes { agent } if here(&agent.name) => Standing::Connected,
        Link::Yes { .. } => Standing::SetUp,
        Link::Stale { .. } => Standing::Broken,
        Link::No if p.file.is_some() => Standing::Found,
        Link::No | Link::Blocked { .. } => Standing::ByHand,
    }
}

/// A line of settings without the key in it.
fn veiled(line: &str) -> String {
    let Some(at) = line.find(vv_connect::identity::KEY_PREFIX) else { return line.to_owned() };
    let rest = line[at..].trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    format!("{}(its key){rest}", &line[..at])
}

/// "~/.codex/config.toml", since the folder of the person is nothing they have to read.
fn short(file: &Path) -> String {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(std::path::PathBuf::from).filter(|h| !h.as_os_str().is_empty());
    match home.and_then(|h| file.strip_prefix(h).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => file.display().to_string(),
    }
}

/// A change to the settings of a program, before the person says yes.
struct Shown {
    change: Change,
}

/// The lines as they are shown. A file that is all on one line is another line as a whole, so only what differs in it is
/// shown, with a few letters around.
fn told(lines: &[Line]) -> Vec<(Mark, usize, String)> {
    const AROUND: usize = 24;
    let all = || lines.iter().map(|l| (l.mark, l.number, veiled(&l.text)));
    let [a, b] = lines else { return all().collect() };
    let (x, y): (Vec<char>, Vec<char>) = (veiled(&a.text).chars().collect(), veiled(&b.text).chars().collect());
    if a.mark == b.mark || x.len().max(y.len()) < 4 * AROUND {
        return all().collect();
    }
    let most = x.len().min(y.len());
    let head = x.iter().zip(&y).take_while(|(p, q)| p == q).count();
    let tail = x.iter().rev().zip(y.iter().rev()).take_while(|(p, q)| p == q).count().min(most - head);
    let cut = |t: &[char]| {
        let (from, to) = (head.saturating_sub(AROUND), (t.len() - tail + AROUND).min(t.len()));
        let part: String = t[from..to].iter().collect();
        format!("{}{part}{}", if from > 0 { "..." } else { "" }, if to < t.len() { "..." } else { "" })
    };
    vec![(a.mark, a.number, cut(&x)), (b.mark, b.number, cut(&y))]
}

impl Render for Shown {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, s) = (*Theme::get(cx), *Sizes::get(cx));
        let c = &self.change;
        let lines = told(&c.lines);
        // About as many letters stand in one row of the sheet.
        let high: usize = lines.iter().map(|l| l.2.chars().count().div_ceil(56).max(1)).sum();
        let rows = lines.into_iter().map(|(kind, number, text)| {
            let (mark, ink) = if kind == Mark::Added { ("+", t.text) } else { ("-", t.dim) };
            h().items_start()
                .gap(px(8.))
                .text_color(ink)
                .child(div().flex_none().w(px(28.)).text_color(t.faint).text_right().child(number.to_string()))
                .child(div().flex_none().w(px(8.)).child(mark))
                .child(div().flex_1().min_w_0().when(kind == Mark::Removed, |d| d.line_through()).child(text))
        });
        let tall = (high as f32 * 18. + 16.).min(260.);
        v().gap(px(8.))
            .child(div().truncate().text_color(t.dim).child(short(&c.file)))
            .when(c.lines.is_empty(), |d| d.child(says("Nothing changes in the file.", cx)))
            .when(!c.lines.is_empty(), |d| {
                let list = s.label.on(v()).px(px(8.)).py(px(8.)).line_height(px(18.)).font_family(mono()).children(rows);
                d.child(div().h(px(tall)).rounded(R_FIELD).border(BW).border_color(t.line2).overflow_hidden().child(scroll_area("change").child(list)))
            })
            .children(c.notes.iter().map(|n| says(n.clone(), cx)))
    }
}

/// A key that was just made. It is shown until the person puts it away, and never again.
struct Fresh {
    name: String,
    key: String,
    again: bool,
}

pub struct Agents {
    /// Every agent the engine knows, as it says now.
    known: Vec<Agent>,
    home: Option<Home>,
    start: Start,
    list: Vec<AiProgram>,
    looked: bool,
    /// The program whose text is open.
    text: Option<String>,
    fresh: Option<Fresh>,
    /// The name of an agent that is being made.
    name: Option<Entity<TextInput>>,
}

pub(super) fn copy(text: String, what: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    toast(Tone::Good, format!("{what} was copied."), cx);
}

impl Agents {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut a = Self { home: Home::of_this_computer().ok(), start: start(), known: known(cx), list: vec![], looked: false, text: None, fresh: None, name: None };
        a.look(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK).await;
                if this.update(cx, |a, cx| a.look(cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        a
    }

    /// Asks the engine who is here, and reads the settings of the programs beside the window.
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = known(cx);
        if self.known != now {
            self.known = now;
            cx.notify();
        }
        let Some(home) = self.home.clone() else { return };
        let (start, who) = (self.start.clone(), agents::app(cx).identities.clone());
        let read = cx.background_executor().spawn(async move { programs::list(&home, &start, &who) });
        cx.spawn(async move |this, cx| {
            let list = read.await;
            this.update(cx, |a, cx| {
                if a.list != list || !a.looked {
                    (a.list, a.looked) = (list, true);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn here(&self, name: &str) -> bool {
        self.known.iter().any(|k| k.name == name && k.connected)
    }

    /// Shows what connecting or disconnecting a program changes, and does it after a yes.
    fn offer(&mut self, id: &str, undo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = &self.home else { return };
        let who = agents::app(cx).identities.clone();
        let plan = if undo { programs::plan_undo(home, id, &who) } else { programs::plan(home, id, &self.start, &who) };
        let change = match plan {
            Ok(c) => c,
            Err(e) => return complain(e.to_string(), cx),
        };
        let title = if undo { format!("Undo the change to {}?", change.name) } else { format!("Set up {}?", change.name) };
        let note = if undo { "This is taken out of its settings." } else { "This is written to its settings, so that it can edit the film that is open here." };
        let (body, me) = (cx.new(|_| Shown { change: change.clone() }), cx.weak_entity());
        let yes = answer(if undo { "Undo the change" } else { "Set up" }, Look::Primary, move |_, cx| {
            let who = agents::app(cx).identities.clone();
            match programs::apply(&change, &who) {
                Ok(done) => {
                    if let Some(gone) = done.agent.as_ref().filter(|_| undo) {
                        let_go(&gone.name, cx);
                    }
                    let what = if undo { format!("{} is as it was before.", done.name) } else { format!("{} is set up.", done.name) };
                    toast(Tone::Good, format!("{what} {}", done.after).trim().to_owned(), cx);
                }
                Err(e) => complain(e.to_string(), cx),
            }
            me.update(cx, |a, cx| a.look(cx)).ok();
        });
        window.defer(cx, move |window, cx| {
            form(title, note, Some(body.into()), px(560.), vec![answer("Cancel", Look::Soft, |_, _| {}), yes], window, cx);
        });
    }

    fn program(&self, i: usize, p: &AiProgram, cx: &mut Context<Self>) -> AnyElement {
        let stands = standing(p, |name| self.here(name));
        let at = |n: u64| nth("program", i as u64 * 4 + n);
        let (id, open) = (p.id.clone(), self.text.as_deref() == Some(&p.id));
        let set = |label: &'static str, cx: &mut Context<Self>| {
            let id = id.clone();
            button(at(0), label).on_click(cx.listener(move |a, _, window, cx| a.offer(&id, false, window, cx)))
        };
        let undo = {
            let id = id.clone();
            button(at(1), "Undo the change").ghost().on_click(cx.listener(move |a, _, window, cx| a.offer(&id, true, window, cx)))
        };
        let text = {
            let id = id.clone();
            button(at(2), "Text to copy").ghost().active(open).on_click(cx.listener(move |a, _, _, cx| {
                a.text = if a.text.as_deref() == Some(&id) { None } else { Some(id.clone()) };
                cx.notify();
            }))
        };
        let has = match &p.link {
            Link::Stale { why } | Link::Blocked { why } => Some(why.clone()),
            _ => None,
        };
        let controls = h().gap(px(8.)).map(|d| match stands {
            Standing::Connected => d.child(undo).child(state("Connected", Sign::Good, cx)),
            Standing::SetUp => d.child(undo).child(state("Set up, not here now", Sign::Quiet, cx)),
            Standing::Broken => d.child(undo).child(set("Set up again", cx)),
            Standing::Found => d.child(text).child(set("Set up", cx)),
            Standing::ByHand => d.child(text),
        });
        v().child(line(p.name.clone(), "", controls, cx))
            .children(has.map(|w| h().items_start().gap(px(8.)).pb(px(8.)).child(peak_dot(cx).mt(px(6.))).child(says(w, cx).flex_1())))
            .when(open, |d| d.child(self.text_of(p, cx)))
            .into_any_element()
    }

    /// The second way: the text to put in by hand, and where it goes.
    fn text_of(&self, p: &AiProgram, cx: &App) -> AnyElement {
        let note = "Without a key of its own it is an agent that is not proven. For a name that is proven, make a key below and copy the settings with it.";
        v().gap(px(8.)).pb(px(12.)).child(says(p.by_hand.clone(), cx)).child(text_box("text", p.text.clone(), "The text", cx)).child(says(note, cx)).into_any_element()
    }

    fn make(&mut self, name: &str, cx: &mut Context<Self>) {
        match agents::app(cx).identities.add(name) {
            Ok((card, key)) => (self.fresh, self.name) = (Some(Fresh { name: card.name, key, again: false }), None),
            Err(e) => complain(e.to_string(), cx),
        }
        cx.notify();
    }

    fn ask_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextInput::new("Its name, such as Cutter", cx));
        cx.subscribe(&input, |a, input, e: &InputEvent, cx| match e {
            InputEvent::Submit(_) => {
                let name = input.read(cx).text().trim().to_owned();
                a.make(&name, cx)
            }
            InputEvent::Cancel => {
                a.name = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        window.focus(&gpui::Focusable::focus_handle(input.read(cx), cx), cx);
        self.name = Some(input);
        cx.notify();
    }

    fn fresh_key(&self, f: &Fresh, cx: &mut Context<Self>) -> AnyElement {
        let said = if f.again { format!("The new key of {}. The old one does not work any more.", f.name) } else { format!("The key of {}.", f.name) };
        let settings = self.home.as_ref().and_then(|_| programs::text("claude-code", &self.start, Some(&f.key)).ok()).map(|t| t.0);
        let done = button("key-done", "Done").on_click(cx.listener(|a, _, _, cx| {
            a.fresh = None;
            cx.notify();
        }));
        v().gap(px(8.))
            .pb(px(12.))
            .child(says(format!("{said} It is shown once, so copy it now. Whoever has it edits as {}.", f.name), cx))
            .child(text_box("fresh-key", f.key.clone(), "The key", cx))
            .child(h().gap(px(8.)).child(done).children(settings.map(|text| {
                button("key-settings", "Copy the settings with it").ghost().tip("For a program with its servers in a JSON file").on_click(move |_, _, cx| copy(text.clone(), "The text", cx))
            })))
            .into_any_element()
    }

    fn card(&self, i: usize, c: &AgentCard, here: bool, cx: &mut Context<Self>) -> AnyElement {
        let at = |n: u64| nth("agent", i as u64 * 4 + n);
        let me = cx.weak_entity();
        let (renew, gone) = (c.name.clone(), c.name.clone());
        let again = button(at(0), "New key").ghost().on_click(move |_, window, cx| {
            let (name, me) = (renew.clone(), me.clone());
            let yes = answer("New key", Look::Primary, move |_, cx| {
                let made = agents::app(cx).identities.renew(&name);
                me.update(cx, |a, cx| {
                    match made {
                        Ok((card, key)) => a.fresh = Some(Fresh { name: card.name, key, again: true }),
                        Err(e) => complain(e.to_string(), cx),
                    }
                    a.look(cx);
                    cx.notify();
                })
                .ok();
            });
            dialog(format!("Give {renew} a new key?"), "The key it has now stops working at once.", vec![answer("Cancel", Look::Soft, |_, _| {}), yes], window, cx);
        });
        let me = cx.weak_entity();
        let away = button(at(1), "Take the key away").ghost().on_click(move |_, window, cx| {
            let (name, me) = (gone.clone(), me.clone());
            let yes = answer("Take it away", Look::Danger, move |_, cx| {
                match agents::app(cx).identities.remove(&name) {
                    Ok(card) => let_go(&card.name, cx),
                    Err(e) => complain(e.to_string(), cx),
                }
                me.update(cx, |a, cx| a.look(cx)).ok();
            });
            let note = "It cannot come in with this key again, and the part it holds is yours. What it changed stays. Its own rules in Control go too.";
            dialog(format!("Take the key of {gone} away?"), note, vec![answer("Cancel", Look::Soft, |_, _| {}), yes], window, cx);
        });
        let stands = if here { state("Connected", Sign::Good, cx).into_any_element() } else { state("Not here now", Sign::Quiet, cx).into_any_element() };
        line(c.name.clone(), "", h().gap(px(8.)).child(again).child(away).child(stands), cx).into_any_element()
    }
}

/// Ends the hand-over of an agent whose key ended, and its rules: they go by the name, and the next agent of that name is
/// another one.
fn let_go(name: &str, cx: &mut App) {
    let session = agents::app(cx).session.clone();
    session.take_back(name);
    session.agent_gone(name);
    super::set_rules(name, Default::default(), cx);
}

impl Render for Agents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (door, problem) = (agents::door(cx), agents::problem(cx));
        let open = door.is_some();
        let list = self.list.clone();
        let (seen, rest): (Vec<_>, Vec<_>) = list.iter().partition(|p| p.found || p.link != Link::No);
        let rows: Vec<AnyElement> = seen.iter().enumerate().map(|(i, p)| self.program(i, p, cx)).collect();
        let none = rows.is_empty() && self.looked && self.home.is_some();
        let cards = agents::app(cx).identities.list();
        let guests: Vec<SharedString> = self.known.iter().filter(|k| k.connected && !k.proven && k.name != vv_tools::assistant::WHO).map(|k| who_name(&k.name).into()).collect();
        let other = rest.iter().position(|p| self.text.as_deref() == Some(&p.id));
        let ids: Vec<String> = rest.iter().map(|p| p.id.clone()).collect();
        let me = cx.entity();
        let more = select("other-program", rest.iter().map(|p| Choose { label: p.name.clone().into(), ..Default::default() }).collect(), other, move |i, _, cx| {
            me.update(cx, |a, cx| {
                a.text = Some(ids[i].clone());
                cx.notify();
            })
        })
        .placeholder("Choose a program");
        let people: Vec<AnyElement> = cards.iter().enumerate().map(|(i, c)| self.card(i, c, self.here(&c.name), cx)).collect();
        let fresh = self.fresh.as_ref().map(|f| self.fresh_key(f, cx));
        let naming = self.name.clone().map(|input| {
            let typed = input.clone();
            let make = button("make-agent", "Make its key").primary().off(input.read(cx).text().trim().is_empty().then(|| "Give it a name first".into())).on_click(cx.listener(move |a, _, _, cx| {
                let name = typed.read(cx).text().trim().to_owned();
                a.make(&name, cx)
            }));
            h().gap(px(8.)).py(px(4.)).child(div().flex_1().min_w_0().child(field(&input))).child(make)
        });
        v().child(says("An agent such as Claude Code can edit the open film. You can take it back at any time.", cx).pb(px(8.)))
            .child(line(
                "Let them connect",
                "Programs on this computer only",
                toggle("open", open).label("Let agents on this computer connect").on_change(|on, _, cx| {
                    agents::set_open(on, cx);
                    cx.refresh_windows();
                }),
                cx,
            ))
            .children(problem.map(|p| h().items_start().gap(px(8.)).child(peak_dot(cx).mt(px(6.))).child(says(p, cx).flex_1())))
            .when(!open, |d| d.child(says("Agents are turned away. One that is set up here can still open a film file by itself, without this window.", cx)))
            .children(door.map(|door| {
                // The token of the door is the person's own, also as the first half of a longer key. It is never given out:
                // an agent that comes by the address gets a key of its own below.
                let url = door.url();
                let shown = url.clone();
                let take = button("url", "Copy the address").ghost().tip("The program needs a key as well. New agent makes one").on_click(move |_, _, cx| copy(url.clone(), "The address", cx));
                // The words of the button end at the edge of the page.
                line("Address", shown, div().mr(px(-12.)).child(take), cx)
            }))
            .child(block("Programs on this computer", cx))
            .child(v().gap(px(4.)).children(rows))
            .when(none, |d| d.child(says("None that this app knows was found.", cx)))
            .when(!rest.is_empty(), |d| {
                d.child(line("Another program", "", div().w(px(200.)).child(more), cx)).children(other.map(|i| self.text_of(rest[i], cx)))
            })
            .child(block("Agents with a key", cx))
            .child(says("The key proves who an agent is, so its name on a change is true.", cx).pb(px(4.)))
            .children(people)
            .children(fresh)
            .children(naming)
            .when(self.name.is_none() && self.fresh.is_none(), |d| {
                d.child(h().pt(px(8.)).child(button("new-agent", "New agent").icon("plus").on_click(cx.listener(|a, _, window, cx| a.ask_name(window, cx)))))
            })
            .when(!guests.is_empty(), |d| {
                d.child(block("Here without a key", cx)).children(guests.into_iter().map(|name| line(name, "It gave this name itself", state("Not proven", Sign::Wrong, cx), cx)))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(link: Link, file: bool) -> AiProgram {
        AiProgram { id: "codex".into(), name: "Codex".into(), found: true, file: file.then(|| "/h/.codex/config.toml".into()), link, text: String::new(), by_hand: String::new() }
    }

    #[test]
    fn only_the_engine_makes_a_program_connected() {
        let card = AgentCard { id: 1, name: "Codex".into(), colour: 1, made: 0 };
        let set = program(Link::Yes { agent: card }, true);
        assert_eq!(standing(&set, |_| false), Standing::SetUp, "a line in a settings file is no connection");
        assert_eq!(standing(&set, |n| n == "Codex"), Standing::Connected);
        assert_eq!(standing(&program(Link::No, true), |_| true), Standing::Found, "an agent of that name came by another way");
        assert_eq!(standing(&program(Link::No, false), |_| false), Standing::ByHand);
        assert_eq!(standing(&program(Link::Stale { why: "Its key ended.".into() }, true), |_| true), Standing::Broken);
    }

    #[test]
    fn a_file_on_one_line_shows_only_what_differs() {
        let (head, tail) = ("a".repeat(500), "z".repeat(500));
        let line = |mark, text: String| Line { mark, number: 1, text };
        let was = told(&[line(Mark::Removed, format!("{head}{tail}")), line(Mark::Added, format!("{head}\"vouy-video\"{tail}"))]);
        assert_eq!(was[1].2, format!("...{}\"vouy-video\"{}...", "a".repeat(24), "z".repeat(24)));
        assert_eq!(was[0].2, format!("...{}{}...", "a".repeat(24), "z".repeat(24)));
        // The same letters before and behind the change are counted once.
        let same = "e".repeat(200);
        let more = told(&[line(Mark::Removed, same.clone()), line(Mark::Added, format!("{same}e"))]);
        assert_eq!(more.len(), 2);
        assert_eq!(told(&[line(Mark::Added, "short".into())])[0].2, "short");
    }

    #[test]
    fn a_key_is_never_drawn_with_the_settings() {
        assert_eq!(veiled(r#"  "KEY": "vvk_0123abc","#), r#"  "KEY": "(its key)","#);
        assert_eq!(veiled("args = [\"mcp\"]"), "args = [\"mcp\"]");
    }
}
