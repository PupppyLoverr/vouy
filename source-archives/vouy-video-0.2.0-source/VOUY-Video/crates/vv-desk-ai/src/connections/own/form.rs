//! One connection while it is set up or changed: what the page asks for next, and what it says. No window in here.

use vv_connect::ai::book::{Budget, KeyInfo, State, USUAL_MINUTES, USUAL_STEPS};
use vv_connect::ai::{Connection, Entry, Group, ModelInfo, Next, Preset, Prices, Protocol, SignIn, Walk, thousands};

use super::{SUGGESTED, stays, whereto};

/// Models that are drawn at once. A longer list is found by typing.
pub const SHOWN: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Listing,
    Trying,
}

/// The fields that a caret can be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Address,
    Key,
    Model,
}

/// The next thing to do, which is what the main button is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Address,
    Key,
    /// Ask for the models. When there is a model already, it is tried right after.
    Ask,
    Pick,
    Try,
    /// It answers. Set what a job may use and let it answer in the panel.
    Use,
    Done,
}

/// What stands in the fields of the page. The key itself stays in its field.
#[derive(Clone, Debug, Default)]
pub struct Typed {
    pub address: String,
    pub key: bool,
}

/// What the last step found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub state: Option<State>,
    pub said: String,
    pub next: Next,
    /// Seconds the service asks to wait.
    pub wait: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Form {
    /// Another number for each subject, so that the page knows when its fields belong to something else.
    pub id: u64,
    pub preset: Option<&'static Preset>,
    /// The connection as it is kept. None before the first step.
    pub entry: Option<Entry>,
    pub key: Option<KeyInfo>,
    /// Another key is being entered.
    pub changing: bool,
    pub models: Option<Vec<ModelInfo>>,
    /// The list of models is open.
    pub picking: bool,
    /// The model that was picked, which may not be the kept one yet.
    pub model: String,
    pub doing: Option<Doing>,
    pub found: Option<Found>,
    pub tokens: u64,
    pub money: f64,
    pub steps: u32,
    pub minutes: u32,
    pub prices: Prices,
}

impl Form {
    /// Begins with a service nobody set up yet.
    pub fn new(id: u64, preset: &'static Preset, key: Option<KeyInfo>) -> Form {
        Form {
            id,
            preset: Some(preset),
            entry: None,
            key,
            changing: false,
            models: None,
            picking: false,
            model: String::new(),
            doing: None,
            found: None,
            tokens: if stays(&preset.connection) { 0 } else { SUGGESTED },
            money: 0.,
            steps: USUAL_STEPS,
            minutes: USUAL_MINUTES,
            prices: Prices::default(),
        }
    }

    /// Opens a connection that is kept.
    pub fn of(id: u64, entry: Entry, preset: Option<&'static Preset>, key: Option<KeyInfo>) -> Form {
        let last = entry.trouble.as_ref().or(entry.tried.as_ref()).map(|t| Found { state: Some(t.state), said: t.said.clone(), next: t.state.next(), wait: None });
        let outside = !stays(&entry.connection);
        Form {
            id,
            preset,
            key,
            changing: false,
            models: None,
            picking: false,
            model: entry.connection.model.clone(),
            doing: None,
            found: last,
            // A budget in money alone is one the person chose, so no tokens are put beside it.
            tokens: entry.budget.tokens.unwrap_or(if entry.budget.is_set() || !outside { 0 } else { SUGGESTED }),
            money: entry.budget.money.unwrap_or(0.),
            steps: entry.steps(),
            minutes: entry.minutes(),
            prices: entry.connection.prices.clone(),
            entry: Some(entry),
        }
    }

    pub fn connection(&self) -> Option<&Connection> {
        self.entry.as_ref().map(|e| &e.connection).or(self.preset.map(|p| &p.connection))
    }

    pub fn name(&self) -> String {
        self.connection().map(|c| c.name.clone()).unwrap_or_default()
    }

    pub fn stays(&self) -> bool {
        self.connection().is_some_and(stays)
    }

    /// The connection as it would be with the address that stands in the field.
    pub fn aimed(&self, address: &str) -> Option<Connection> {
        let mut c = self.connection()?.clone();
        let typed = address.trim();
        if self.asks_address() && typed.contains(['.', '/', ':']) {
            c.address = if typed.contains("://") { typed.into() } else { format!("http://{typed}") };
        }
        Some(c)
    }

    /// The Vouy app runs the talk itself: no address, no key and no list of models.
    pub fn is_app(&self) -> bool {
        self.connection().is_some_and(|c| c.protocol == Protocol::VouyApp)
    }

    /// The person enters the address, or their part of it.
    pub fn asks_address(&self) -> bool {
        !self.is_app()
            && match self.preset {
                Some(p) => p.group != Group::Cloud || p.needs_address(),
                None => true,
            }
    }

    /// There is a place for a key: always at an address of one's own, since only the person knows.
    pub fn takes_key(&self) -> bool {
        self.needs_key() || (self.asks_address() && self.connection().is_some_and(|c| matches!(c.sign_in, SignIn::None | SignIn::Key { .. })))
    }

    pub fn needs_key(&self) -> bool {
        self.preset.is_some_and(|p| p.group == Group::Cloud || p.needs_key()) && self.connection().is_some_and(|c| matches!(c.sign_in, SignIn::Key { .. }))
    }

    pub fn has_key(&self) -> bool {
        self.key.as_ref().is_some_and(|k| k.kept || k.waiting)
    }

    /// Whether the address in the field is another one than the kept one.
    pub fn moved(&self, typed: &Typed) -> bool {
        let same = |a: &str, b: &str| a.trim().trim_end_matches('/') == b.trim().trim_end_matches('/');
        let typed = typed.address.trim();
        self.asks_address() && !typed.is_empty() && self.entry.as_ref().is_some_and(|e| !same(typed, &e.connection.address))
    }

    pub fn answered(&self) -> bool {
        self.entry.as_ref().is_some_and(|e| e.reached() && e.trouble.is_none() && e.connection.model == self.model)
    }

    /// Where the caret goes: the field that waits for the person, or the one that has to be put right.
    pub fn caret(&self) -> Option<Place> {
        if self.doing.is_some() || self.is_app() {
            return None;
        }
        let address = Some(Place::Address).filter(|_| self.asks_address());
        match self.found.as_ref().map(|f| f.next) {
            // A new key was refused and the old one stays: then there is no field for a key.
            Some(Next::Key) => return Some(Place::Key).filter(|_| self.changing || !self.has_key()),
            Some(Next::Address) => return address,
            _ => {}
        }
        if self.changing {
            Some(Place::Key)
        } else if self.picking && self.models.is_some() {
            Some(Place::Model)
        } else if self.entry.is_some() {
            None
        } else if self.preset.is_some_and(|p| p.needs_address()) {
            address
        } else {
            Some(Place::Key).filter(|_| self.needs_key())
        }
    }

    pub fn step(&self, typed: &Typed, in_use: bool) -> Step {
        if self.preset.is_some_and(|p| p.needs_address()) && self.entry.is_none() && typed.address.trim().is_empty() {
            return Step::Address;
        }
        if self.needs_key() && !typed.key && (self.changing || !self.has_key()) {
            return Step::Key;
        }
        if self.entry.is_none() || typed.key || self.moved(typed) {
            return Step::Ask;
        }
        if self.is_app() {
            return if !self.answered() { Step::Try } else if in_use { Step::Done } else { Step::Use };
        }
        if self.model.trim().is_empty() {
            return if self.models.is_some() { Step::Pick } else { Step::Ask };
        }
        if !self.answered() {
            return Step::Try;
        }
        if in_use && !self.unsaved() && self.budget_ok() { Step::Done } else { Step::Use }
    }

    pub fn budget(&self) -> Budget {
        Budget { tokens: (self.tokens > 0).then_some(self.tokens), money: (self.money > 0.).then_some(self.money) }
    }

    /// Whether the limits or the prices differ from what is kept.
    pub fn unsaved(&self) -> bool {
        self.entry.as_ref().is_some_and(|e| e.budget != self.budget() || e.steps() != self.steps || e.minutes() != self.minutes || e.connection.prices != self.prices)
    }

    /// Whether the budget lets anything be sent.
    pub fn budget_ok(&self) -> bool {
        self.stays() || self.tokens > 0 || self.money > 0. && self.prices.known()
    }

    /// A price the person entered. Zero for both means that nobody knows them.
    pub fn price(&mut self, output: bool, value: f64) {
        let p = &mut self.prices;
        let (mut input, mut out) = (p.input.unwrap_or(0.), p.output.unwrap_or(0.));
        if output { out = value } else { input = value }
        *p = if input == 0. && out == 0. { Prices::default() } else { Prices { input: Some(input), output: Some(out), source: "you".into(), currency: p.currency.clone(), ..Default::default() } };
    }

    pub fn pick(&mut self, model: &str) {
        let model = model.trim();
        if model.is_empty() {
            return;
        }
        if self.model != model {
            self.model = model.to_owned();
            // What was found and what it costs belongs to the model before.
            self.found = None;
            self.prices = self.models.iter().flatten().find(|m| m.id == model).map(|m| m.prices.clone()).unwrap_or_default();
        }
        self.picking = false;
    }

    /// What was typed was turned away before anything was kept. So the form stays the one of a new connection, with
    /// the reason in it: an entry that is in no list would not be shown at all.
    pub fn refuse(&mut self, walk: Walk) {
        let Walk { state, said, wait, next, .. } = walk;
        (self.found, self.entry, self.doing) = (Some(Found { state, said, next, wait }), None, None);
    }

    pub fn take(&mut self, walk: Walk, key: Option<KeyInfo>) {
        let Walk { entry, state, said, wait, next, models } = walk;
        // The first step asks to choose a model even when there is one, and then there is nothing wrong.
        let settled = state.is_none() && !entry.connection.model.is_empty();
        self.model = entry.connection.model.clone();
        if !models.is_empty() || state == Some(State::NoModel) {
            self.models = Some(models);
        }
        self.picking = next == Next::Model && !settled;
        self.changing = next == Next::Key && !entry.reached();
        self.prices = entry.connection.prices.clone();
        if entry.budget.is_set() {
            (self.tokens, self.money) = (entry.budget.tokens.unwrap_or(0), entry.budget.money.unwrap_or(0.));
        } else if stays(&entry.connection) {
            self.tokens = 0;
        } else if self.tokens == 0 && self.money == 0. {
            self.tokens = SUGGESTED;
        }
        self.found = Some(Found { state, said, next, wait });
        (self.key, self.entry, self.doing) = (key, Some(entry), None);
    }

    /// The entry with everything the page shows, to be kept.
    pub fn settled(&self) -> Option<Entry> {
        let mut e = self.entry.clone()?;
        e.connection.prices = self.prices.clone();
        (e.budget, e.steps, e.minutes) = (self.budget(), Some(self.steps), Some(self.minutes));
        Some(e)
    }

    /// The label of the main button, whether it can be pressed, and the line that says what a press does.
    pub fn main(&self, step: Step, in_use: bool, address: &str) -> Option<(&'static str, bool, String)> {
        let to = self.aimed(address);
        let at = to.as_ref().map(whereto).unwrap_or_default();
        // A service at an address of one's own has no name before it is kept.
        let own = self.entry.is_none() && self.preset.is_some_and(|p| p.needs_address() && p.address_form.is_empty());
        let name = if own { "it".into() } else { self.name() };
        let first = if self.model.is_empty() && !self.is_app() { "Show its models" } else { "Try it" };
        let tries = match (self.is_app(), to.as_ref().is_some_and(stays)) {
            (true, _) => "Asks the Vouy app whether it answers.".to_owned(),
            (_, true) => format!("Sends a few short messages to {at}, which is this computer."),
            _ => format!("Sends a few short messages to {at}, to see that it answers, uses tools and sees pictures. That costs a few tokens."),
        };
        Some(match step {
            Step::Address => (first, false, "Enter the address first.".into()),
            Step::Key => (first, false, "Paste your API key first.".into()),
            Step::Ask if self.model.is_empty() && !self.is_app() => (first, true, format!("Asks {name} which models it has. That costs nothing.")),
            Step::Ask | Step::Try => ("Try it", true, tries),
            Step::Pick => ("Try it", false, "Choose a model first.".into()),
            Step::Use => (if in_use { "Keep this" } else { "Use it" }, self.budget_ok(), self.spending()),
            Step::Done => return None,
        })
    }

    /// What one job may use, in one sentence.
    pub fn spending(&self) -> String {
        if self.stays() && !self.budget().is_set() {
            return "It runs on this computer, so no budget is needed.".into();
        }
        if !self.budget_ok() {
            return if self.money > 0. { "The prices are not known, so a budget in money cannot be kept. Set one in tokens, or enter the prices.".into() } else { "Set a budget for one job first. Without one nothing is sent.".into() };
        }
        let mut most = vec![];
        if self.tokens > 0 {
            most.push(format!("{} tokens", thousands(self.tokens)));
        }
        if self.money > 0. {
            most.push(format!("{:.2} {}", self.money, self.prices.currency()));
        }
        format!("One job may use {} and then stops and asks you.", most.join(" and "))
    }

    /// The most a full budget in tokens can cost, when the prices are known.
    pub fn at_most(&self) -> Option<String> {
        let p = &self.prices;
        if self.tokens == 0 || self.stays() {
            return None;
        }
        let dearest = p.input?.max(p.output?).max(p.cache_write.unwrap_or(0.));
        Some(format!("At most about {:.2} {}, if every token were the dearest kind.", self.tokens as f64 * dearest / 1_000_000., p.currency()))
    }
}

/// How well a model fits, in the words that stand above its group.
pub fn group(m: &ModelInfo) -> &'static str {
    match m.fits() {
        Some(true) => "Sees pictures and uses tools",
        None => "The service does not say all of it",
        Some(false) if m.cannot_edit() => "Cannot edit",
        Some(false) => "Does not see pictures",
    }
}

/// The models that contain every word that was typed, and how many more there are than are shown.
pub fn found<'a>(list: &'a [ModelInfo], typed: &str) -> (Vec<&'a ModelInfo>, usize) {
    let words: Vec<String> = typed.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<&ModelInfo> = list.iter().filter(|m| words.iter().all(|w| m.id.to_lowercase().contains(w))).collect();
    let more = hits.len().saturating_sub(SHOWN);
    hits.truncate(SHOWN);
    (hits, more)
}

/// Whether what was typed as a name is an API key: one long word of letters and digits, or one that begins like a key.
pub fn is_like_a_key(text: &str) -> bool {
    let text = text.trim();
    let begins = ["sk-", "gsk_", "AIza", "xai-", "fw_", "tgp_", "vvk_"].iter().any(|p| text.starts_with(p));
    let mixed = text.chars().any(|c| c.is_ascii_digit()) && text.chars().any(|c| c.is_ascii_alphabetic());
    let plain = text.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    plain && (begins && text.len() >= 12 || mixed && text.len() >= 28)
}

/// Whether a link file has a key written in it.
pub fn carries_a_key(v: &serde_json::Value) -> bool {
    match v {
        serde_json::Value::Object(m) => m.iter().any(|(k, v)| (matches!(k.as_str(), "key" | "api_key") && v.as_str().is_some_and(|s| !s.trim().is_empty())) || carries_a_key(v)),
        serde_json::Value::Array(a) => a.iter().any(carries_a_key),
        _ => false,
    }
}

/// The model that Enter takes: the one that was named, or the only one that is left. Several are no choice.
pub fn meant(list: &[ModelInfo], typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let (hits, _) = found(list, typed);
    match hits.as_slice() {
        [] => Some(typed.to_owned()),
        many if many.iter().any(|m| m.id == typed) => Some(typed.to_owned()),
        [one] => Some(one.id.clone()).filter(|_| !one.cannot_edit()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_connect::ai::{Abilities, preset, presets};

    fn cloud() -> &'static Preset {
        presets().iter().find(|p| p.group == Group::Cloud && p.connection.key_slot().is_some()).unwrap()
    }

    fn key(kept: bool, waiting: bool) -> Option<KeyInfo> {
        Some(KeyInfo { kept, waiting, place: "Here".into(), also_for: vec![] })
    }

    fn model(id: &str, pictures: Option<bool>, tools: Option<bool>) -> ModelInfo {
        ModelInfo { id: id.into(), abilities: Abilities { pictures, tools, ..Default::default() }, prices: Prices::default() }
    }

    #[test]
    fn a_key_pasted_as_a_name_is_noticed() {
        for key in ["sk-standin-0001-aa", "gsk_0123456789abcd", "0a1b2c3d4e5f60718293a4b5c6d7e8f9", " sk-ant-api03-abcdef "] {
            assert!(is_like_a_key(key), "{key}");
        }
        for name in ["", "OpenRouter", "sk-test", "My second key for the film of 2026", "models.example-company.internal", "Fast one 2"] {
            assert!(!is_like_a_key(name), "{name}");
        }
    }

    #[test]
    fn a_key_in_a_link_file_is_noticed() {
        use serde_json::json;
        assert!(carries_a_key(&json!({"name": "a", "key": "x"})) && carries_a_key(&json!([{"api_key": "x"}])));
        assert!(!carries_a_key(&json!({"name": "key", "key": " ", "sign_in": {"kind": "variable", "name": "KEY"}})));
    }

    #[test]
    fn a_model_that_reads_too_little_is_not_offered_for_an_edit() {
        let mut small = model("small", Some(true), Some(true));
        assert_eq!(group(&small), "Sees pictures and uses tools");
        small.abilities.context = Some(4096);
        assert_eq!((group(&small), meant(&[small.clone()], "smal")), ("Cannot edit", None));
        assert!(small.line().contains("Reads 4,096 tokens, too few to edit."), "{}", small.line());
    }

    #[test]
    fn enter_takes_a_model_only_when_it_is_clear_which() {
        let list = [model("a/large", Some(true), Some(true)), model("a/large-2", Some(true), Some(true)), model("a/words", None, Some(false))];
        assert_eq!(meant(&list, "large-2").as_deref(), Some("a/large-2"));
        assert_eq!(meant(&list, "a/large").as_deref(), Some("a/large"), "its whole name");
        assert_eq!((meant(&list, "large"), meant(&list, " "), meant(&list, "words")), (None, None, None), "two of them, nothing, and one that cannot edit");
        assert_eq!(meant(&list, "a/new").as_deref(), Some("a/new"), "a list can be behind");
        assert_eq!(meant(&[], "mine").as_deref(), Some("mine"));
    }

    /// An entry of the book, made as the book writes it.
    fn entry(p: &Preset, model: &str, state: Option<&str>) -> Entry {
        let mut v = serde_json::to_value(&p.connection).unwrap();
        v["model"] = model.into();
        v["origin"] = "person".into();
        if let Some(s) = state {
            v["tried"] = serde_json::json!({"at": 1, "state": s, "said": "So it went."});
        }
        serde_json::from_value(v).unwrap()
    }

    fn walk(entry: Entry, state: Option<State>, next: Next, models: Vec<ModelInfo>) -> Walk {
        Walk { entry, state, said: "Said.".into(), wait: None, next, models }
    }

    #[test]
    fn the_page_asks_for_one_thing_after_the_other() {
        let mut f = Form::new(1, cloud(), None);
        let (none, typed) = (Typed::default(), Typed { key: true, ..Default::default() });
        assert_eq!(f.step(&none, false), Step::Key);
        assert!(!f.main(Step::Key, false, "").unwrap().1, "nothing can be sent without a key");
        assert_eq!(f.step(&typed, false), Step::Ask);
        assert_eq!(f.main(Step::Ask, false, "").unwrap().0, "Show its models");
        f.take(walk(entry(cloud(), "", None), None, Next::Model, vec![model("one", Some(true), Some(true)), model("two", None, None)]), key(false, true));
        assert!(f.picking && !f.changing);
        assert_eq!(f.step(&none, false), Step::Pick);
        f.pick("one");
        assert_eq!((f.step(&none, false), f.picking), (Step::Try, false));
        f.take(walk(entry(cloud(), "one", Some("answers")), Some(State::Answers), Next::Budget, vec![]), key(true, false));
        assert_eq!(f.step(&none, false), Step::Use);
        assert!(f.main(Step::Use, false, "").unwrap().2.contains("200,000 tokens"));
        let mut kept = f.settled().unwrap();
        assert_eq!(kept.budget.tokens, Some(SUGGESTED));
        kept.tried = f.entry.as_ref().unwrap().tried.clone();
        let f = Form::of(2, kept, Some(cloud()), key(true, false));
        assert_eq!((f.step(&none, true), f.step(&none, false), f.step(&typed, true)), (Step::Done, Step::Use, Step::Ask));
    }

    #[test]
    fn the_caret_goes_where_the_person_has_to_write() {
        let own = presets().iter().find(|p| p.group == Group::OwnAddress && p.needs_address()).unwrap();
        assert_eq!((Form::new(1, cloud(), None).caret(), Form::new(1, own, None).caret()), (Some(Place::Key), Some(Place::Address)));
        let mut f = Form::of(1, entry(cloud(), "one", Some("answers")), Some(cloud()), key(true, false));
        assert_eq!(f.caret(), None, "nothing is asked of a connection that works");
        f.changing = true;
        assert_eq!(f.caret(), Some(Place::Key));
        f.doing = Some(Doing::Trying);
        assert_eq!(f.caret(), None);
        let mut f = Form::new(1, cloud(), None);
        f.take(walk(entry(cloud(), "", None), None, Next::Model, vec![model("one", Some(true), Some(true))]), key(false, true));
        assert_eq!(f.caret(), Some(Place::Model));
        let mut f = Form::new(1, cloud(), None);
        f.take(walk(entry(cloud(), "", None), Some(State::KeyRefused), Next::Key, vec![]), key(false, false));
        assert_eq!(f.caret(), Some(Place::Key));
        f.take(walk(entry(cloud(), "one", Some("answers")), Some(State::KeyRefused), Next::Key, vec![]), key(true, false));
        assert_eq!((f.changing, f.caret()), (false, None), "the old key stays");
    }

    #[test]
    fn the_button_names_the_address_that_stands_in_the_field() {
        let own = presets().iter().find(|p| p.group == Group::OwnAddress && p.address_form.is_empty()).unwrap();
        let mut e = entry(own, "one", Some("answers"));
        e.connection.address = "https://a.example/v1".into();
        let f = Form::of(1, e, Some(own), key(true, false));
        let said = |address: &str| f.main(Step::Ask, true, address).unwrap().2;
        assert!(said("https://a.example/v1").contains("a.example") && said("").contains("a.example"));
        assert!(said("https://b.example/v1").contains("b.example"));
        assert!(said("127.0.0.1:8080/v1").contains("127.0.0.1:8080, which is this computer"));
        assert!(f.moved(&Typed { address: "https://b.example/v1".into(), ..Default::default() }));
    }

    #[test]
    fn what_was_turned_away_before_anything_was_kept_stays_in_the_form() {
        let mut f = Form::new(1, cloud(), None);
        f.refuse(walk(entry(cloud(), "", None), Some(State::NoKey), Next::Key, vec![]));
        assert!(f.entry.is_none() && f.doing.is_none(), "it is no connection yet");
        assert_eq!(f.found.as_ref().map(|x| x.said.as_str()), Some("Said."));
        assert_eq!((f.caret(), f.step(&Typed { key: true, ..Default::default() }, false)), (Some(Place::Key), Step::Ask));
    }

    #[test]
    fn a_wrong_key_opens_the_field_and_a_job_in_trouble_asks_to_try_again() {
        let mut f = Form::new(1, cloud(), None);
        f.take(walk(entry(cloud(), "", Some("key_refused")), Some(State::KeyRefused), Next::Key, vec![]), key(false, false));
        assert!(f.changing && !f.answered());
        assert_eq!(f.step(&Typed::default(), false), Step::Key);
        let mut e = entry(cloud(), "one", Some("answers"));
        e.budget.tokens = Some(5);
        e.trouble = serde_json::from_value(serde_json::json!({"at": 2, "state": "no_money", "said": "No credit is left."})).unwrap();
        let f = Form::of(2, e, Some(cloud()), key(true, false));
        assert_eq!((f.step(&Typed::default(), true), f.found.as_ref().unwrap().next), (Step::Try, Next::Service));
    }

    #[test]
    fn another_model_has_to_be_tried_again() {
        let mut f = Form::of(1, entry(cloud(), "one", Some("answers")), Some(cloud()), key(true, false));
        assert!(f.answered());
        f.models = Some(vec![model("two", Some(true), Some(true))]);
        f.pick("two");
        assert_eq!((f.answered(), f.step(&Typed::default(), true)), (false, Step::Try));
        assert!(f.found.is_none(), "what was said of the first model does not stand beside the second");
    }

    #[test]
    fn a_budget_in_money_needs_prices() {
        let mut f = Form::of(1, entry(cloud(), "one", Some("answers")), Some(cloud()), key(true, false));
        (f.tokens, f.money) = (0, 2.);
        assert!(!f.budget_ok() && f.spending().contains("prices are not known"));
        f.price(false, 3.);
        f.price(true, 15.);
        assert!(f.budget_ok() && f.spending().contains("2.00"));
        f.tokens = 100_000;
        assert!(f.at_most().unwrap().contains("1.50"));
        f.money = 0.;
        f.tokens = 0;
        assert!(!f.main(Step::Use, false, "").unwrap().1, "without a budget there is no way to use it");
    }

    #[test]
    fn an_address_of_ones_own_needs_no_key() {
        let own = presets().iter().find(|p| p.group == Group::OwnAddress && p.address_form.is_empty()).unwrap();
        let f = Form::new(1, own, None);
        assert_eq!(f.step(&Typed::default(), false), Step::Address);
        let typed = Typed { address: "http://127.0.0.1:9/v1".into(), key: false };
        assert_eq!(f.step(&typed, false), Step::Ask);
        assert!(f.takes_key() && !f.needs_key());
        let app = preset("Vouy app").map(|p| Form::new(1, p, None));
        assert!(app.is_none_or(|a| a.step(&Typed::default(), false) == Step::Ask && a.main(Step::Ask, false, "").unwrap().0 == "Try it"));
    }

    #[test]
    fn a_long_list_is_found_by_typing() {
        let list: Vec<ModelInfo> = (0..500).map(|i| model(&format!("maker/Model-{i}"), None, None)).collect();
        assert_eq!((found(&list, "").0.len(), found(&list, "").1), (SHOWN, 440));
        assert_eq!(found(&list, "model-49 MAKER").0.len(), 11);
        assert_eq!(found(&list, "nothing").0.len(), 0);
    }
}
