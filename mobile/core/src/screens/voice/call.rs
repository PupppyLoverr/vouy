use std::collections::VecDeque;

use super::speech::{plain, sentences, yes_no};

pub const QUIET: u64 = 1100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    Vouy(Option<String>),
    Mate(String),
    Everyone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Listening,
    Thinking,
    Working,
    Speaking,
    Asking,
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub id: String,
    pub question: String,
    pub detail: String,
    pub note: String,
    pub more: String,
    pub yes: String,
    pub no: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Line {
    You(String),
    Did(String),
    Said(String),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    Listen(bool),
    Speak(String),
    Hush,
    Send(String),
    Answer { ask: String, choice: String },
}

#[derive(Clone, Debug)]
pub struct Call {
    pub to: To,
    pub started: i64,
    pub phase: Phase,
    pub muted: bool,
    pub words: bool,
    pub small: bool,
    pub interrupt: bool,
    pub think: bool,
    pub heard: String,
    pub sure: String,
    pub said: String,
    pub who: Option<String>,
    pub doing: Option<String>,
    pub ask: Option<Ask>,
    pub busy: bool,
    pub log: Vec<Line>,
    heard_at: u64,
    queue: VecDeque<(String, Option<String>)>,
    key: Option<String>,
    text: String,
    fed: usize,
    done: bool,
    skip: Option<String>,
    asked: Option<String>,
    speaker: Option<String>,
    wait: bool,
    aloud: String,
    echo: String,
    stale: bool,
}

impl Call {
    pub fn new(to: To, started: i64) -> (Self, Vec<Out>) {
        let call = Self {
            to,
            started,
            phase: Phase::Listening,
            muted: false,
            words: false,
            small: false,
            interrupt: true,
            think: false,
            heard: String::new(),
            sure: String::new(),
            said: String::new(),
            who: None,
            doing: None,
            ask: None,
            busy: false,
            log: Vec::new(),
            heard_at: 0,
            queue: VecDeque::new(),
            key: None,
            text: String::new(),
            fed: 0,
            done: true,
            skip: None,
            asked: None,
            speaker: None,
            wait: false,
            aloud: String::new(),
            echo: String::new(),
            stale: false,
        };
        (call, vec![Out::Listen(true)])
    }

    fn told(&mut self, out: Vec<Out>) -> Vec<Out> {
        for o in &out {
            match o {
                Out::Speak(s) => {
                    self.aloud.clone_from(s);
                    self.echo.push_str(s);
                    self.echo.push(' ');
                }
                Out::Hush => self.aloud.clear(),
                Out::Listen(true) => {
                    self.echo.clone_from(&self.aloud);
                    self.echo.push(' ');
                    self.stale = false;
                }
                _ => {}
            }
        }
        out
    }

    pub fn again(&mut self) -> Vec<Out> {
        self.told(vec![Out::Listen(true)])
    }

    pub fn listens(&self) -> bool {
        !self.muted && self.phase != Phase::Ended
    }

    pub fn heard(&mut self, text: &str, done: bool, ms: u64) -> Vec<Out> {
        let out = self.hear(text, done, ms);
        self.told(out)
    }

    fn hear(&mut self, text: &str, done: bool, ms: u64) -> Vec<Out> {
        if !self.listens() || text.trim().is_empty() {
            return vec![];
        }
        let own = super::echo::own(text, &self.echo);
        let own = own.as_str();
        let asking = self.phase == Phase::Asking && !self.aloud.is_empty();
        if own.is_empty() || (asking && yes_no(own) == Some(true)) {
            self.stale = true;
            return vec![];
        }
        let text = own;
        let mut out = vec![];
        if asking && self.interrupt && self.heard.is_empty() {
            out.push(Out::Hush);
        }
        if self.phase == Phase::Speaking {
            if !self.interrupt {
                self.stale = true;
                return out;
            }
            out.push(Out::Hush);
            self.queue.clear();
            self.skip = self.key.clone();
            self.done = true;
            self.phase = Phase::Listening;
        }
        if matches!(self.phase, Phase::Thinking | Phase::Working) {
            self.phase = Phase::Listening;
        }
        if self.heard.is_empty() {
            self.sure.clear();
        }
        self.sure = settled(&self.heard, text, &self.sure);
        self.heard = text.trim().to_string();
        self.heard_at = ms;
        if done {
            out.extend(self.finish());
        }
        out
    }

    pub fn tick(&mut self, ms: u64) -> Vec<Out> {
        let quiet = ms.saturating_sub(self.heard_at) >= QUIET;
        if quiet && !self.heard.is_empty() && matches!(self.phase, Phase::Listening | Phase::Asking) {
            let out = self.finish();
            self.told(out)
        } else {
            vec![]
        }
    }

    pub fn waits(&self) -> bool {
        !self.heard.is_empty()
    }

    fn finish(&mut self) -> Vec<Out> {
        let words = std::mem::take(&mut self.heard);
        self.sure.clear();
        let mut out = match yes_no(&words) {
            Some(yes) if self.ask.is_some() => self.choose(yes),
            _ => self.send(words),
        };
        out.push(Out::Listen(true));
        out
    }

    pub fn typed(&mut self, text: &str) -> Vec<Out> {
        let words = text.trim().to_string();
        if words.is_empty() || self.phase == Phase::Ended {
            return vec![];
        }
        let mut out = vec![];
        let again = !self.heard.is_empty() || (self.phase == Phase::Speaking && self.listens());
        if self.phase == Phase::Speaking {
            out.push(Out::Hush);
            self.queue.clear();
            self.skip = self.key.clone();
            self.done = true;
        }
        self.heard.clear();
        self.sure.clear();
        out.extend(self.send(words));
        if again {
            out.push(Out::Listen(true));
        }
        self.told(out)
    }

    fn send(&mut self, words: String) -> Vec<Out> {
        self.log.push(Line::You(words.clone()));
        self.said = words.clone();
        self.who = None;
        self.phase = Phase::Thinking;
        self.wait = true;
        vec![Out::Send(words)]
    }

    pub fn failed(&mut self) {
        self.wait = false;
        if matches!(self.phase, Phase::Thinking | Phase::Working) {
            self.phase = Phase::Listening;
        }
    }

    pub fn fault(&mut self, why: &str) -> Vec<Out> {
        if self.phase == Phase::Ended {
            return vec![];
        }
        self.wait = false;
        if matches!(self.phase, Phase::Thinking | Phase::Working) {
            self.phase = Phase::Listening;
        }
        if self.phase == Phase::Asking || self.waits() {
            return vec![];
        }
        let words = short(why);
        self.said.clone_from(&words);
        self.queue.push_back((words, None));
        let out = self.next();
        self.told(out)
    }

    pub fn answer(&mut self, key: &str, who: Option<&str>, md: &str, done: bool) -> Vec<Out> {
        if self.phase == Phase::Ended || self.skip.as_deref() == Some(key) || (self.think && !done) {
            return vec![];
        }
        let text = plain(md);
        if self.key.as_deref() != Some(key) {
            if self.key.is_some() && !self.done {
                let (rest, _) = sentences(&self.text, self.fed, true);
                let was = self.speaker.clone();
                self.queue.extend(rest.into_iter().map(|r| (r, was.clone())));
            }
            self.key = Some(key.into());
            self.text.clear();
            self.fed = 0;
            self.log.push(Line::Said(String::new()));
        }
        if text.len() < self.fed {
            self.fed = 0;
        }
        let (more, fed) = sentences(&text, self.fed, done);
        self.fed = fed;
        self.text = text.clone();
        self.done = done;
        if let Some(Line::Said(last)) = self.log.last_mut() {
            last.clone_from(&text);
        }
        self.speaker = who.map(str::to_string);
        let by = self.speaker.clone();
        self.queue.extend(more.into_iter().map(|m| (m, by.clone())));
        if !text.is_empty() {
            self.said = text;
            self.wait = false;
        }
        let out = self.next();
        self.told(out)
    }

    fn next(&mut self) -> Vec<Out> {
        if matches!(self.phase, Phase::Speaking | Phase::Asking | Phase::Ended) || self.waits() {
            return vec![];
        }
        match self.queue.pop_front() {
            Some((s, by)) => {
                self.phase = Phase::Speaking;
                self.who = by;
                vec![Out::Speak(s)]
            }
            None => vec![],
        }
    }

    pub fn spoke(&mut self) -> Vec<Out> {
        self.aloud.clear();
        let mut out = vec![];
        if self.phase == Phase::Speaking {
            if let Some((s, by)) = self.queue.pop_front() {
                self.who = by;
                if self.stale && self.listens() && self.heard.is_empty() && self.echo.split_whitespace().count() > 60 {
                    out.push(Out::Listen(true));
                }
                out.push(Out::Speak(s));
                return self.told(out);
            }
            self.phase = if self.busy || !self.done { Phase::Working } else { Phase::Listening };
        }
        if !self.listens() || !self.heard.is_empty() {
            return out;
        }
        out.push(Out::Listen(true));
        self.told(out)
    }

    pub fn work(&mut self, busy: bool, doing: Option<String>) {
        self.busy = busy;
        self.doing = doing.filter(|_| busy);
        if busy {
            self.wait = false;
        }
        match self.phase {
            Phase::Thinking if busy && self.doing.is_some() => self.phase = Phase::Working,
            Phase::Working | Phase::Thinking if !busy && !self.wait && self.done && self.queue.is_empty() => self.phase = Phase::Listening,
            _ => {}
        }
    }

    pub fn asked(&mut self, ask: Option<Ask>) -> Vec<Out> {
        let out = self.wants(ask);
        self.told(out)
    }

    fn wants(&mut self, ask: Option<Ask>) -> Vec<Out> {
        match ask {
            Some(a) if self.asked.as_deref() != Some(a.id.as_str()) => {
                let mut out = vec![];
                if self.phase == Phase::Speaking {
                    out.push(Out::Hush);
                }
                self.asked = Some(a.id.clone());
                self.queue.clear();
                self.phase = Phase::Asking;
                self.said = a.question.clone();
                self.log.push(Line::Said(a.question.clone()));
                out.push(Out::Speak(format!("{} {}", a.question, a.note)));
                self.ask = Some(a);
                out
            }
            None if self.ask.is_some() => {
                self.ask = None;
                if self.phase == Phase::Asking {
                    self.phase = if self.busy { Phase::Working } else { Phase::Listening };
                }
                vec![]
            }
            _ => vec![],
        }
    }

    pub fn choose(&mut self, yes: bool) -> Vec<Out> {
        let Some(ask) = self.ask.take() else { return vec![] };
        self.log.push(Line::You(if yes { "Yes" } else { "No" }.into()));
        self.phase = Phase::Working;
        self.busy = true;
        let choice = if yes { ask.yes } else { ask.no };
        self.told(vec![Out::Hush, Out::Answer { ask: ask.id, choice }])
    }

    pub fn mute(&mut self, on: bool) -> Vec<Out> {
        if self.phase == Phase::Ended || self.muted == on {
            return vec![];
        }
        self.muted = on;
        self.heard.clear();
        self.sure.clear();
        self.told(vec![Out::Listen(!on)])
    }

    pub fn end(&mut self) -> Vec<Out> {
        if self.phase == Phase::Ended {
            return vec![];
        }
        self.phase = Phase::Ended;
        self.queue.clear();
        vec![Out::Hush, Out::Listen(false)]
    }

    pub fn label(&self) -> &'static str {
        match self.phase {
            _ if self.muted => "Muted",
            Phase::Listening => "Listening",
            Phase::Thinking => "Thinking",
            Phase::Working => "Working",
            Phase::Speaking => "Talking",
            Phase::Asking => "Needs you",
            Phase::Ended => "Ended",
        }
    }
}

fn short(why: &str) -> String {
    let first = sentences(&plain(why), 0, true).0.into_iter().next().unwrap_or_default();
    let fits = first.split_whitespace().count() >= 3 && first.chars().count() <= 90 && !first.ends_with(':');
    if fits { format!("That didn't work. {first}") } else { "That didn't work. The reason is on screen.".into() }
}

fn settled(was: &str, now: &str, sure: &str) -> String {
    let a: Vec<&str> = was.split_whitespace().collect();
    let b: Vec<&str> = now.split_whitespace().collect();
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let keep = same.min(b.len().saturating_sub(2)).max(sure.split_whitespace().count().min(same));
    b[..keep].join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Ask {
        Ask { id: "a1".into(), question: "Can I push it to main?".into(), detail: "git push origin main".into(), note: "You can just say yes".into(), more: String::new(), yes: "allow_once".into(), no: "reject_once".into() }
    }

    #[test]
    fn words_are_sent_after_a_short_silence() {
        let (mut c, out) = Call::new(To::Vouy(None), 0);
        assert_eq!(out, vec![Out::Listen(true)]);
        assert!(c.heard("have a look", false, 100).is_empty());
        assert!(c.tick(600).is_empty());
        assert!(c.heard("have a look at the cards page", false, 900).is_empty());
        assert!(c.tick(1500).is_empty());
        assert_eq!(c.tick(2100), vec![Out::Send("have a look at the cards page".into()), Out::Listen(true)]);
        assert_eq!(c.phase, Phase::Thinking);
        assert_eq!(c.log, vec![Line::You("have a look at the cards page".into())]);
    }

    #[test]
    fn thinking_first_waits_for_the_whole_answer() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.think = true;
        c.typed("what looks off");
        assert!(c.answer("r1", None, "The third card is **shorter**. Want me", false).is_empty());
        assert_eq!(c.answer("r1", None, "The third card is **shorter**. Want me to fix it?", true), vec![Out::Speak("The third card is shorter.".into())]);
    }

    #[test]
    fn the_answer_is_spoken_sentence_by_sentence() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("what looks off");
        assert!(c.answer("r1", None, "The third card is", false).is_empty());
        assert_eq!(c.answer("r1", None, "The third card is **shorter**. Want me", false), vec![Out::Speak("The third card is shorter.".into())]);
        assert_eq!(c.phase, Phase::Speaking);
        assert!(c.answer("r1", None, "The third card is **shorter**. Want me to fix it?", true).is_empty());
        assert_eq!(c.spoke(), vec![Out::Speak("Want me to fix it?".into())]);
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
        assert_eq!(c.phase, Phase::Listening);
        assert_eq!(c.said, "The third card is shorter. Want me to fix it?");
    }

    #[test]
    fn talking_over_it_stops_the_voice() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("go");
        c.answer("r1", None, "One. Two. Three. Four", false);
        assert_eq!(c.heard("wait", false, 50), vec![Out::Hush]);
        assert_eq!(c.phase, Phase::Listening);
        assert!(c.answer("r1", None, "One. Two. Three. Four. Five.", true).is_empty());
        c.interrupt = false;
        c.tick(5000);
        c.answer("r2", None, "Six. Seven.", true);
        assert!(c.heard("hello", false, 6000).is_empty());
        assert_eq!(c.phase, Phase::Speaking);
    }

    #[test]
    fn approvals_are_answered_by_voice() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        let out = c.asked(Some(ask()));
        assert_eq!(out, vec![Out::Speak("Can I push it to main? You can just say yes".into())]);
        assert_eq!(c.phase, Phase::Asking);
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
        assert_eq!(c.heard("yes go ahead", true, 10), vec![Out::Hush, Out::Answer { ask: "a1".into(), choice: "allow_once".into() }, Out::Listen(true)]);
        assert_eq!(c.ask, None);
        assert_eq!(c.phase, Phase::Working);
        assert!(c.asked(Some(ask())).is_empty());
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.asked(Some(ask()));
        assert_eq!(c.choose(false), vec![Out::Hush, Out::Answer { ask: "a1".into(), choice: "reject_once".into() }]);
        assert_eq!(c.log.last(), Some(&Line::You("No".into())));
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.asked(Some(ask()));
        assert_eq!(c.heard("no", false, 10), vec![Out::Hush]);
        assert!(c.heard("no don't", false, 20).is_empty());
    }

    #[test]
    fn its_own_question_never_answers_itself() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.asked(Some(ask()));
        for (n, heard) in ["can", "can I push it to main", "can I push it to main you can just say yes", "you can just say yes", "yes", "yes do it"].iter().enumerate() {
            assert!(c.heard(heard, false, n as u64 * 100).is_empty(), "{heard}");
        }
        assert!(c.heard("can I push it to main you can just say yes", true, 700).is_empty());
        assert!(c.tick(9000).is_empty());
        assert!(c.ask.is_some());
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
        assert!(c.heard("yes", false, 9100).is_empty());
        assert_eq!(c.tick(10_300), vec![Out::Hush, Out::Answer { ask: "a1".into(), choice: "allow_once".into() }, Out::Listen(true)]);
    }

    #[test]
    fn its_own_answer_is_not_a_message() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("what looks off");
        c.answer("r1", None, "The third card is shorter. Want me to fix it?", true);
        assert!(c.heard("the third card is", false, 100).is_empty());
        assert_eq!(c.phase, Phase::Speaking);
        assert_eq!(c.spoke(), vec![Out::Speak("Want me to fix it?".into())]);
        assert!(c.heard("the third card is shorter want me to fix it", false, 900).is_empty());
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
        assert!(c.tick(5000).is_empty());
        assert!(c.heard("fix it please", false, 6000).is_empty());
        assert_eq!(c.tick(7200), vec![Out::Send("fix it please".into()), Out::Listen(true)]);
    }

    #[test]
    fn every_message_starts_a_new_round() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        assert_eq!(c.heard("one", true, 0), vec![Out::Send("one".into()), Out::Listen(true)]);
        assert!(c.heard("two", false, 100).is_empty());
        assert_eq!(c.typed("three"), vec![Out::Send("three".into()), Out::Listen(true)]);
        c.mute(true);
        assert!(!c.listens());
        assert_eq!(c.typed("four"), vec![Out::Send("four".into())]);
    }

    #[test]
    fn typing_over_an_answer_drops_the_rest_of_it() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("go");
        c.answer("r1", None, "One. Two. Three", false);
        assert_eq!(c.typed("stop"), vec![Out::Hush, Out::Send("stop".into()), Out::Listen(true)]);
        assert_eq!(c.answer("r2", None, "Okay.", true), vec![Out::Speak("Okay.".into())]);
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
    }

    #[test]
    fn words_after_an_interrupted_answer_are_kept_whole() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("go");
        c.answer("r1", None, "I changed the tests and the button is blue now.", true);
        c.typed("stop, check the footer");
        assert!(c.heard("the tests are failing", false, 100).is_empty());
        assert_eq!(c.tick(1400), vec![Out::Send("the tests are failing".into()), Out::Listen(true)]);
    }

    #[test]
    fn muted_calls_hear_nothing() {
        let (mut c, _) = Call::new(To::Everyone, 0);
        assert_eq!(c.mute(true), vec![Out::Listen(false)]);
        assert!(c.heard("hello", true, 10).is_empty());
        assert_eq!(c.label(), "Muted");
        assert_eq!(c.mute(false), vec![Out::Listen(true)]);
        assert_eq!(c.end(), vec![Out::Hush, Out::Listen(false)]);
        assert!(c.end().is_empty());
    }

    #[test]
    fn a_new_speaker_finishes_the_last_one_first() {
        let (mut c, _) = Call::new(To::Everyone, 0);
        c.typed("how is it going");
        assert_eq!(c.answer("m1", Some("Scout"), "Half done", false), vec![]);
        assert_eq!(c.answer("m2", Some("Tester"), "Login works.", true), vec![Out::Speak("Half done".into())]);
        assert_eq!(c.spoke(), vec![Out::Speak("Login works.".into())]);
        assert_eq!(c.who.as_deref(), Some("Tester"));
    }

    #[test]
    fn a_failure_is_said_once_and_it_listens_again() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("run the tests");
        assert_eq!(c.phase, Phase::Thinking);
        assert_eq!(c.fault("The model is busy. Try again in a minute."), vec![Out::Speak("That didn't work. The model is busy.".into())]);
        assert_eq!(c.phase, Phase::Speaking);
        assert_eq!(c.spoke(), vec![Out::Listen(true)]);
        assert_eq!(c.phase, Phase::Listening);
        c.work(false, None);
        assert_eq!(c.phase, Phase::Listening);
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("go");
        let long = "error: failed to spawn process because the binary at /usr/local/lib/node_modules/thing/bin was not found";
        assert_eq!(c.fault(long), vec![Out::Speak("That didn't work. The reason is on screen.".into())]);
    }

    #[test]
    fn working_shows_what_it_does() {
        let (mut c, _) = Call::new(To::Vouy(Some("t".into())), 0);
        c.typed("run the tests");
        c.work(false, None);
        assert_eq!(c.phase, Phase::Thinking);
        c.work(true, Some("cargo test cards".into()));
        assert_eq!(c.phase, Phase::Working);
        c.work(false, None);
        assert_eq!(c.phase, Phase::Listening);
        assert_eq!(c.doing, None);
        c.typed("again");
        c.failed();
        assert_eq!(c.phase, Phase::Listening);
    }
}
