//! The built-in AI: connections kept as data, and one request to a model at a time. The loop around the requests
//! lives in vv-tools, next to the tools and the permissions. Nothing here contacts a service by itself.

mod anthropic;
pub mod book;
mod completions;
mod eye;
mod fault;
mod gateway;
mod preset;
mod responses;
mod walk;
mod wire;

pub use book::{Book, Budget, Entry, KeyInfo, LinkOptions, Origin, Tried};
pub use fault::{Fault, Next, State};
pub use preset::{Free, Group, Preset, preset, presets};
pub use walk::{Start, Walk};

use crate::credentials::Store;
use crate::{Result, net};
use std::collections::BTreeMap;
use wire::{Patience, Pulse};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// How a service wants to be spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// The Messages API of Anthropic, also behind a gateway.
    AnthropicMessages,
    /// Chat completions as OpenAI made them, which most servers speak.
    ChatCompletions,
    /// The Responses protocol of OpenAI, which its newer models need as soon as they think and use tools.
    OpenaiResponses,
    /// Ollama on this computer or another. Chat completions with its own model list.
    Ollama,
    /// LM Studio. Chat completions with its own model list.
    LmStudio,
    /// The Vouy app as a program on this computer. It runs its own loop and pays for itself.
    VouyApp,
    /// The language model path of the Vouy gateway.
    VouyGateway,
}

impl Protocol {
    pub const ALL: [Protocol; 7] = [
        Protocol::AnthropicMessages,
        Protocol::ChatCompletions,
        Protocol::OpenaiResponses,
        Protocol::Ollama,
        Protocol::LmStudio,
        Protocol::VouyApp,
        Protocol::VouyGateway,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Protocol::AnthropicMessages => "anthropic_messages",
            Protocol::ChatCompletions => "chat_completions",
            Protocol::OpenaiResponses => "openai_responses",
            Protocol::Ollama => "ollama",
            Protocol::LmStudio => "lm_studio",
            Protocol::VouyApp => "vouy_app",
            Protocol::VouyGateway => "vouy_gateway",
        }
    }

    pub fn named(id: &str) -> Option<Protocol> {
        Protocol::ALL.into_iter().find(|p| p.id() == id.trim())
    }

    /// The protocol an address most likely speaks. A guess that trying the connection confirms or not.
    pub fn guess(address: &str) -> Protocol {
        let lower = address.to_ascii_lowercase();
        let host = net::origin(&lower).map(|(_, host)| host).unwrap_or_default();
        if lower.contains("/language-model") {
            Protocol::VouyGateway
        } else if lower.contains("anthropic") || lower.trim_end_matches('/').ends_with("/messages") {
            Protocol::AnthropicMessages
        } else if lower.trim_end_matches('/').ends_with("/responses") {
            Protocol::OpenaiResponses
        } else if host.ends_with(":11434") {
            Protocol::Ollama
        } else if host.ends_with(":1234") {
            Protocol::LmStudio
        } else {
            Protocol::ChatCompletions
        }
    }
}

/// How a connection signs in. A key itself is never part of a connection.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SignIn {
    #[default]
    None,
    /// A key kept where secrets are kept, under this name. Empty means the name of the connection.
    Key {
        #[serde(default)]
        name: String,
    },
    /// A key in an environment variable of this program.
    Env { variable: String },
    /// A program that prints a token. It runs only after the person has tried the connection once.
    Command {
        command: String,
        #[serde(default)]
        args: Vec<String>,
    },
}

/// What a model can do. None means that nobody has said yet.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Abilities {
    pub pictures: Option<bool>,
    pub tools: Option<bool>,
    /// Tokens the model reads at most.
    pub context: Option<u64>,
    /// Tokens the model writes at most in one answer.
    pub output: Option<u64>,
}

/// Prices per million tokens. None means unknown, and unknown is never guessed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prices {
    pub input: Option<f64>,
    pub output: Option<f64>,
    pub cached_input: Option<f64>,
    pub cache_write: Option<f64>,
    /// Empty means US dollars.
    pub currency: String,
    /// Who said so: the person, the link file, or the model list of the service.
    pub source: String,
}

impl Prices {
    /// The source of prices that came with a model list.
    pub const LISTED: &str = "the model list of the service";

    pub fn known(&self) -> bool {
        self.input.is_some() && self.output.is_some()
    }

    pub fn currency(&self) -> &str {
        if self.currency.trim().is_empty() { "USD" } else { self.currency.trim() }
    }
}

/// Where a service differs from the usual way of its protocol. Kept as data, so that a new service needs no new code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quirks {
    /// The header a key goes in, when it is not the usual one. The key stands in it alone.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key_header: String,
    /// Headers sent with every request, such as the id of a workspace. A key never belongs here.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// The field for the longest answer. Empty means `max_tokens`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub limit_field: String,
    /// The service refuses `stream_options`, so it is not asked to count inside the stream.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_stream_options: bool,
    /// The thoughts of the model, `reasoning_content`, have to go back with its answers.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub keep_reasoning: bool,
    /// Pictures go inside the result of a tool and not into a message after it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pictures_in_results: bool,
    /// Most pictures in one request. 0 means that no limit is known.
    #[serde(skip_serializing_if = "nothing")]
    pub most_pictures: u32,
    /// The model list comes without a key too, so it says nothing about the key.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub open_list: bool,
    /// What the service calls a model, when it is not "model".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub model_word: String,
}

fn nothing(n: &u32) -> bool {
    *n == 0
}

/// Everything needed to reach one model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    pub name: String,
    pub protocol: Protocol,
    /// The web address, or for the Vouy app the program. Empty means the usual place of the protocol.
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub sign_in: SignIn,
    /// Empty until the person chooses one.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub abilities: Abilities,
    #[serde(default)]
    pub prices: Prices,
    /// Fields added to the body of every request as they are, for what a service takes beyond the protocol.
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub extra: serde_json::Map<String, Value>,
    #[serde(default, skip_serializing_if = "is_usual")]
    pub quirks: Quirks,
}

fn is_usual(quirks: &Quirks) -> bool {
    *quirks == Quirks::default()
}

/// Headers that carry a key or belong to the request itself.
const NOT_FOR_HEADERS: &[&str] = &["authorization", "proxy-authorization", "x-api-key", "api-key", "x-goog-api-key", "cookie", "host", "content-length", "content-type", "transfer-encoding"];

impl Connection {
    pub fn new(name: &str, protocol: Protocol, address: &str) -> Connection {
        Connection {
            name: name.trim().to_owned(),
            protocol,
            address: address.trim().to_owned(),
            sign_in: SignIn::None,
            model: String::new(),
            abilities: Abilities::default(),
            prices: Prices::default(),
            extra: Default::default(),
            quirks: Quirks::default(),
        }
    }

    /// The address with the usual one of the protocol filled in. An address that names a path the app adds by itself
    /// is cut there, since people copy whole addresses from the pages of a service.
    pub fn base(&self) -> String {
        let mut given = self.address.trim().trim_end_matches('/');
        if !matches!(self.protocol, Protocol::VouyApp | Protocol::VouyGateway) {
            for end in ["/chat/completions", "/responses", "/messages", "/models"] {
                given = given.strip_suffix(end).unwrap_or(given).trim_end_matches('/');
            }
            if self.protocol == Protocol::AnthropicMessages {
                given = given.strip_suffix("/v1").unwrap_or(given).trim_end_matches('/');
            }
        }
        if !given.is_empty() {
            return given.to_owned();
        }
        match self.protocol {
            Protocol::Ollama => "http://127.0.0.1:11434".into(),
            Protocol::LmStudio => "http://127.0.0.1:1234".into(),
            _ => String::new(),
        }
    }

    /// Whether the model runs on this very computer, where nothing is paid and nothing leaves. Another computer of
    /// the same network does not count: what goes there has left this one.
    pub fn local(&self) -> bool {
        self.protocol != Protocol::VouyApp && net::is_loopback(&net::host_of(&self.base()))
    }

    /// The longest answer to ask for: what the caller allows, never more than the model is known to write.
    pub(crate) fn longest(&self, asked: Option<u64>, usual: u64) -> u64 {
        let most = self.abilities.output.filter(|most| *most > 0);
        match (asked, most) {
            (Some(asked), Some(most)) => asked.min(most),
            (Some(asked), None) => asked,
            (None, most) => most.unwrap_or(usual),
        }
        .max(1)
    }

    /// Whether pictures go to this model. Unknown counts as no, so that nothing is sent that cannot be read.
    pub fn sees(&self) -> bool {
        self.abilities.pictures == Some(true)
    }

    pub(crate) fn who(&self) -> &str {
        if self.name.trim().is_empty() { "The model" } else { self.name.trim() }
    }

    /// Where the key is kept, for a connection that keeps one.
    pub fn key_slot(&self) -> Option<String> {
        match &self.sign_in {
            SignIn::Key { name } if name.trim().is_empty() => Some(book::key_name(&self.name)),
            SignIn::Key { name } => Some(name.trim().to_owned()),
            _ => None,
        }
    }

    /// What a person does when the program on this computer reads too little at once. Empty for services elsewhere.
    pub fn read_more(&self) -> &'static str {
        match self.protocol {
            Protocol::Ollama => " Raise the context length in the settings of Ollama to 64,000, or start it with OLLAMA_CONTEXT_LENGTH=64000, then try again.",
            Protocol::LmStudio => " Load the model again in LM Studio with a longer context, then try again.",
            _ => "",
        }
    }

    pub fn model_word(&self) -> &str {
        if self.quirks.model_word.trim().is_empty() { "model" } else { self.quirks.model_word.trim() }
    }

    /// The address of a path, refused when it would send a key or the film without encryption.
    pub(crate) fn url(&self, path: &str) -> Got<String> {
        let (base, who) = (self.base(), self.who());
        let wrong = |state: State, said: String| Err(Fault { here: true, ..Fault::new(state, who, said) });
        if base.is_empty() {
            return wrong(State::NoAddress, format!("{who} has no address yet. Enter one first."));
        }
        let Some((_, host)) = net::origin(&base) else {
            return wrong(State::AddressWrong, format!("The address of {who} must start with https:// or http://."));
        };
        if host.contains(['<', '>', '{', '}', '@', ' ']) || base.contains(char::is_whitespace) {
            return wrong(State::AddressWrong, format!("The address of {who} is not complete. Put your own name in the place that is left open, and nothing else."));
        }
        if base.contains(['?', '#']) {
            return wrong(State::AddressWrong, format!("The address of {who} must end before any ? or #. Paste a key into its own field."));
        }
        if base.starts_with("http://") && !net::is_local(&net::host_of(&base)) {
            return wrong(State::NotEncrypted, format!("The address of {who} uses http:// without encryption, so others could read your key. Use an https:// address."));
        }
        Ok(format!("{base}{path}"))
    }

    /// Whether the headers of the connection can be sent. A key in them would lie in a plain file.
    pub(crate) fn check_headers(&self) -> Got<()> {
        let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        let names = self.quirks.headers.keys().map(String::as_str).chain([self.quirks.key_header.as_str()].into_iter().filter(|h| !h.is_empty()));
        for name in names {
            if !plain(name) {
                return Err(Fault { here: true, ..Fault::new(State::Refused, self.who(), format!("The header name \"{name}\" of {} cannot be used.", self.who())) });
            }
        }
        for (name, value) in &self.quirks.headers {
            let secret = NOT_FOR_HEADERS.iter().any(|h| name.eq_ignore_ascii_case(h)) || crate::redact::redact(value) != *value;
            if secret || value.chars().any(|c| c.is_control() || !c.is_ascii()) {
                return Err(Fault { here: true, ..Fault::new(State::Refused, self.who(), format!("The header {name} of {} cannot be set here. Give a key as the key of the connection.", self.who())) });
            }
        }
        Ok(())
    }
}

/// Tokens as the service counted them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// Tokens read at the full price.
    pub input: u64,
    pub output: u64,
    /// Tokens read again from what the service kept, at a lower price.
    pub cached_input: u64,
    pub cache_write: u64,
    /// Pictures sent.
    pub pictures: u64,
    pub requests: u64,
    /// True when the service reported nothing and the app counted by length.
    pub estimated: bool,
}

impl Usage {
    pub fn add(&mut self, more: &Usage) {
        self.input += more.input;
        self.output += more.output;
        self.cached_input += more.cached_input;
        self.cache_write += more.cache_write;
        self.pictures += more.pictures;
        self.requests += more.requests;
        self.estimated |= more.estimated;
    }

    pub fn tokens(&self) -> u64 {
        self.input + self.output + self.cached_input + self.cache_write
    }

    /// What this cost, or None when a price is not known.
    pub fn cost(&self, prices: &Prices) -> Option<f64> {
        let (input, output) = (prices.input?, prices.output?);
        let million = 1_000_000.0;
        Some(
            self.input as f64 * input / million
                + self.output as f64 * output / million
                + self.cached_input as f64 * prices.cached_input.unwrap_or(input) / million
                + self.cache_write as f64 * prices.cache_write.unwrap_or(input) / million,
        )
    }

    /// The cost in words, which is "unknown" when a price is not known.
    pub fn cost_text(&self, prices: &Prices) -> String {
        match self.cost(prices) {
            Some(cost) if cost == 0.0 => format!("0 {}", prices.currency()),
            Some(cost) if cost < 0.01 => format!("under 0.01 {}", prices.currency()),
            Some(cost) => format!("about {cost:.2} {}", prices.currency()),
            None => "unknown".into(),
        }
    }
}

/// The key under which arguments that were not a JSON object come back, so that the loop can say so to the model.
pub const BROKEN: &str = "INVALID_JSON";

/// Tokens a picture of this size costs, by the rule of one token for each patch of 28 by 28 pixels.
/// Services differ, so this is an estimate until the service reports its own count.
pub fn picture_tokens(width: u32, height: u32) -> u64 {
    (u64::from(width.max(1)).div_ceil(28) * u64::from(height.max(1)).div_ceil(28)).min(4784)
}

/// Width and height of a JPEG or PNG picture.
pub fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let be = |at: usize, n: usize| bytes.get(at..at + n).map(|b| b.iter().fold(0u32, |all, b| all << 8 | u32::from(*b)));
    if bytes.starts_with(b"\x89PNG") {
        return Some((be(16, 4)?, be(20, 4)?));
    }
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xff {
            return None;
        }
        let marker = bytes[at + 1];
        // The frame headers hold the size. 0xc4, 0xc8 and 0xcc are tables, not frames.
        if (0xc0..=0xcf).contains(&marker) && !matches!(marker, 0xc4 | 0xc8 | 0xcc) {
            return Some((be(at + 7, 2)?, be(at + 5, 2)?));
        }
        at += 2 + be(at + 2, 2)? as usize;
    }
    None
}

/// Tokens of a text when nothing better is known: about one for every three and a half characters.
pub fn text_tokens(chars: usize) -> u64 {
    (chars as u64 * 2).div_ceil(7)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

/// One piece of a turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    /// A picture as base64, with its size so that its cost is known.
    Picture {
        mime: String,
        data: String,
        width: u32,
        height: u32,
    },
    /// The model asks for a tool.
    Call {
        id: String,
        tool: String,
        input: Value,
    },
    /// What the tool answered. `content` holds texts and pictures.
    Result {
        id: String,
        tool: String,
        failed: bool,
        content: Vec<Part>,
    },
    /// Something only its own model understands, such as its thoughts with their seal. It goes back unchanged or not at all.
    Kept {
        model: String,
        value: Value,
    },
}

impl Part {
    pub fn text(text: impl Into<String>) -> Part {
        Part::Text { text: text.into() }
    }

    /// A picture from its bytes. The size is read from the file, so that its cost can be counted.
    pub fn picture(bytes: &[u8], mime: &str) -> Part {
        use base64::{Engine, prelude::BASE64_STANDARD};
        let (width, height) = picture_size(bytes).unwrap_or((1024, 1024));
        Part::Picture { mime: mime.to_owned(), data: BASE64_STANDARD.encode(bytes), width, height }
    }

    /// Characters of text and pictures in this part and inside it.
    pub fn weight(&self) -> (usize, u64) {
        match self {
            Part::Text { text } => (text.chars().count(), 0),
            Part::Picture { .. } => (0, 1),
            Part::Call { tool, input, .. } => (tool.len() + input.to_string().len(), 0),
            Part::Result { content, .. } => content.iter().map(Part::weight).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)),
            Part::Kept { value, .. } => (value.to_string().len(), 0),
        }
    }

    /// Tokens this part is likely to cost when read.
    pub fn tokens(&self) -> u64 {
        match self {
            Part::Picture { width, height, .. } => picture_tokens(*width, *height),
            Part::Result { content, .. } => content.iter().map(Part::tokens).sum(),
            other => text_tokens(other.weight().0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub role: Role,
    pub parts: Vec<Part>,
}

impl Turn {
    pub fn user(text: impl Into<String>) -> Turn {
        Turn { role: Role::User, parts: vec![Part::text(text)] }
    }

    pub fn tokens(&self) -> u64 {
        self.parts.iter().map(Part::tokens).sum()
    }
}

/// A tool as the model is told about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// One request.
pub struct Ask<'a> {
    pub system: &'a str,
    pub turns: &'a [Turn],
    pub tools: &'a [Tool],
    /// Turns before this one lost their kept parts, because the tools or the start of the talk changed since.
    pub kept_from: usize,
    /// Longest answer in tokens, or None for what the model allows.
    pub longest: Option<u64>,
}

impl Ask<'_> {
    /// Characters this request carries, pictures not counted, as a measure that does not depend on the service.
    pub fn chars(&self) -> usize {
        let tools: usize = self.tools.iter().map(|t| t.name.len() + t.description.len() + t.schema.to_string().len()).sum();
        let turns: usize = self.turns.iter().flat_map(|t| &t.parts).map(|p| p.weight().0).sum();
        self.system.chars().count() + tools + turns
    }

    /// Tokens the request is likely to cost when read, before the service says.
    pub fn tokens(&self) -> u64 {
        let tools: usize = self.tools.iter().map(|t| t.name.len() + t.description.len() + t.schema.to_string().len()).sum();
        text_tokens(self.system.chars().count() + tools) + self.turns.iter().map(Turn::tokens).sum::<u64>()
    }
}

/// Why an answer ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    End,
    /// The model waits for the results of its calls.
    Tools,
    /// The answer hit its length limit.
    Length,
    /// The service paused a long turn. Send the answer back to go on.
    Paused,
    /// The talk no longer fits into the model.
    Context,
    /// The model or a filter declined, with the reason if one was given.
    Refused(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub parts: Vec<Part>,
    pub stop: Stop,
    pub usage: Usage,
}

impl Answer {
    pub fn text(&self) -> String {
        let texts: Vec<&str> = self.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect();
        texts.join("\n\n")
    }
}

/// What a model is, as its service lists it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub abilities: Abilities,
    pub prices: Prices,
}

impl ModelInfo {
    /// Whether the model can edit with pictures, as far as anyone has said: true when it sees and uses tools, false
    /// when one of the two is missing or it reads too little, None when it was not said.
    pub fn fits(&self) -> Option<bool> {
        match (self.abilities.tools, self.abilities.pictures) {
            _ if self.cannot_edit() => Some(false),
            (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        }
    }

    /// Whether anything said about the model keeps it from editing at all.
    pub fn cannot_edit(&self) -> bool {
        self.abilities.tools == Some(false) || self.too_small()
    }

    fn too_small(&self) -> bool {
        self.abilities.context.is_some_and(|c| c < book::LEAST)
    }

    /// What is known about the model, in a few short sentences. Empty when nothing is.
    pub fn line(&self) -> String {
        let a = &self.abilities;
        let mut out = vec![];
        match a.pictures {
            Some(true) => out.push("Sees pictures.".to_owned()),
            Some(false) => out.push("No pictures.".into()),
            None => {}
        }
        match a.tools {
            Some(true) => out.push("Uses tools.".into()),
            Some(false) => out.push("No tools, so it cannot edit.".into()),
            None => {}
        }
        if let Some(context) = a.context {
            out.push(format!("Reads {} tokens{}.", thousands(context), if self.too_small() { ", too few to edit" } else { "" }));
        }
        if let (Some(input), Some(output)) = (self.prices.input, self.prices.output) {
            out.push(if input == 0.0 && output == 0.0 { "No price.".into() } else { format!("{input:.2} {0} in and {output:.2} {0} out for a million tokens.", self.prices.currency()) });
        }
        out.join(" ")
    }
}

/// A number with a comma between thousands.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What a request gives, or the fault that says why it gave nothing.
pub type Got<T> = std::result::Result<T, Fault>;

/// Sends one request and returns the whole answer. Words are passed to `heard` as they arrive, and an empty word comes
/// now and then while nothing arrives. `heard` returns false to stop.
pub fn ask(connection: &Connection, store: &Store, ask: &Ask, heard: &dyn Fn(&str) -> bool) -> Got<Answer> {
    ask_and_tell(connection, store, ask, heard, &|_, _| {})
}

/// As [`ask`]. `waits` hears each time a busy service is given some seconds before it is asked again.
pub fn ask_and_tell(connection: &Connection, store: &Store, ask: &Ask, heard: &dyn Fn(&str) -> bool, waits: &dyn Fn(&Fault, u64)) -> Got<Answer> {
    send(connection, store, ask, &Pulse::new(heard, waits, Patience::JOB))
}

fn send(connection: &Connection, store: &Store, ask: &Ask, pulse: &Pulse) -> Got<Answer> {
    let who = connection.who();
    if connection.model.trim().is_empty() && connection.protocol != Protocol::VouyApp {
        return Err(Fault::new(State::NoModel, who, format!("Choose a {} for {who} first.", connection.model_word())));
    }
    connection.check_headers()?;
    let answer = match connection.protocol {
        Protocol::AnthropicMessages => anthropic::ask(connection, store, ask, pulse),
        Protocol::ChatCompletions | Protocol::Ollama | Protocol::LmStudio => completions::ask(connection, store, ask, pulse),
        Protocol::OpenaiResponses => responses::ask(connection, store, ask, pulse),
        Protocol::VouyGateway => gateway::ask(connection, store, ask, pulse),
        Protocol::VouyApp => Err(Fault::new(State::Refused, who, "The Vouy app runs its own steps and cannot be asked for one request.")),
    };
    let mut answer = match answer {
        Ok(answer) => answer,
        Err(mut fault) => {
            // The service may have counted what never arrived whole, so it is counted here too, as an estimate.
            fault.usage = pulse.lost(ask.tokens());
            return Err(fault);
        }
    };
    answer.usage.requests = 1;
    if answer.usage.input + answer.usage.cached_input + answer.usage.cache_write == 0 && answer.usage.output == 0 {
        let said: usize = answer.parts.iter().map(|p| p.weight().0).sum();
        answer.usage = Usage { input: ask.tokens(), output: text_tokens(said), requests: 1, estimated: true, ..Usage::default() };
    }
    Ok(answer)
}

/// The models a service lists, with what it says about each.
pub fn models(connection: &Connection, store: &Store) -> Result<Vec<ModelInfo>> {
    Ok(list_models(connection, store, &|| true)?)
}

/// As [`models`], with the fault as a value. `go` returns false to stop.
pub fn list_models(connection: &Connection, store: &Store, go: &dyn Fn() -> bool) -> Got<Vec<ModelInfo>> {
    connection.check_headers()?;
    match connection.protocol {
        Protocol::AnthropicMessages => anthropic::models(connection, store, go),
        Protocol::ChatCompletions | Protocol::OpenaiResponses | Protocol::Ollama | Protocol::LmStudio => completions::models(connection, store, go),
        Protocol::VouyGateway => gateway::models(connection, store, go),
        Protocol::VouyApp => Err(Fault::new(State::Refused, connection.who(), "Choose the model in Vouy itself.")),
    }
}

/// The smallest answer every service takes a limit for. Some refuse to be asked for less.
const SMALLEST: u64 = 16;

/// The smallest request that proves the connection: one short message and a very short answer.
/// Returns what the service counted for it. [`Book::finish`] proves more: that the model can use tools too.
pub fn smallest(connection: &Connection, store: &Store) -> Result<Usage> {
    Ok(smallest_request(connection, store)?)
}

/// As [`smallest`], with the fault as a value.
pub fn smallest_request(connection: &Connection, store: &Store) -> Got<Usage> {
    let turns = [Turn::user("Hi")];
    let small = Ask { system: "", turns: &turns, tools: &[], kept_from: 0, longest: Some(SMALLEST) };
    match connection.protocol {
        Protocol::VouyApp => vouy_app(store).map(|()| Usage::default()),
        _ => ask(connection, store, &small, &|_| true).map(|answer| answer.usage),
    }
}

/// Asks the Vouy app of this computer whether it is there.
fn vouy_app(store: &Store) -> Got<()> {
    let app = crate::providers::all(std::sync::Arc::new(store.same())).into_iter().find(|p| p.info().id == "vouy");
    let app = app.ok_or_else(|| Fault::new(State::NotRunning, "Vouy", "Vouy was not found on this computer."))?;
    app.check().map(|_| ()).map_err(|e| Fault::here("Vouy", e))
}

/// Whether one word is more likely a key than a name or an address. Keys hold a long run of letters and digits.
pub fn like_a_key(typed: &str) -> bool {
    let word = typed.trim().trim_matches(['"', '\'', '`']);
    let run = |r: &str| r.len() >= 16 && r.contains(|c: char| c.is_ascii_digit()) && r.contains(|c: char| c.is_ascii_alphabetic());
    !word.contains(['.', '/', ':', ' ']) && word.len() >= 20 && (word.starts_with("sk-") || word.split(['-', '_']).any(run))
}

/// A pasted key without what people copy along with it, or what is wrong with it. Nothing is sent to find out.
pub fn clean_key(pasted: &str) -> std::result::Result<String, String> {
    let mut key = pasted.trim();
    key = key.strip_prefix("export ").unwrap_or(key).trim();
    // A line of a settings file, such as SOME_API_KEY=...
    if let Some((name, value)) = key.split_once('=')
        && !name.is_empty()
        && !value.trim().is_empty()
        && name.trim().chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    {
        key = value.trim();
    }
    for (open, close) in [('"', '"'), ('\'', '\''), ('`', '`'), ('\u{201c}', '\u{201d}')] {
        key = key.strip_prefix(open).and_then(|k| k.strip_suffix(close)).unwrap_or(key).trim();
    }
    if key.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("bearer ")) {
        key = key[7..].trim();
    }
    if key.is_empty() {
        return Err("Paste your key first.".into());
    }
    if key.contains("://") {
        return Err("This is an address, not a key.".into());
    }
    if key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("This is not a key: it has a space or a line break in it. Copy only the key.".into());
    }
    if !key.is_ascii() || key.contains(['*', '\u{2022}']) {
        return Err("This is not the whole key: parts of it are hidden or replaced. Copy it again where it was made.".into());
    }
    Ok(key.to_owned())
}

/// The key or token of a connection, or None when it needs none.
pub(crate) fn token(connection: &Connection, store: &Store) -> Got<Option<String>> {
    let who = connection.who();
    let none = |said: String| Fault::new(State::NoKey, who, said);
    let known = |key: String| {
        crate::redact::remember(&key);
        Some(key)
    };
    match &connection.sign_in {
        SignIn::None => Ok(None),
        SignIn::Key { name } => {
            let name = if name.trim().is_empty() { book::key_name(&connection.name) } else { name.trim().to_owned() };
            let key = store.get(&name).map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
            key.map(Some).ok_or_else(|| match store.problem() {
                Some(problem) => none(format!("The key of {who} could not be read. {problem}")),
                None => none(format!("{who} has no key yet. Enter one first.")),
            })
        }
        SignIn::Env { variable } => {
            let key = std::env::var(variable).ok().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
            key.map(known).ok_or_else(|| none(format!("{who} takes its key from the variable {variable}, which is not set.")))
        }
        SignIn::Command { command, args } => run_for_token(who, command, args).map(known),
    }
}

const TOKEN_WAIT: Duration = Duration::from_secs(20);

fn run_for_token(who: &str, command: &str, args: &[String]) -> Got<String> {
    use std::process::{Command, Stdio};
    let failed = |why: String| Fault::new(State::NoKey, who, format!("{who} could not sign in with the program {command}: {why}"));
    let mut child =
        Command::new(command).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| failed(e.to_string()))?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > TOKEN_WAIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(failed("it took too long.".into()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(failed(e.to_string())),
        }
    }
    let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
    let token = String::from_utf8_lossy(&output.stdout).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_owned();
    if !output.status.success() || token.is_empty() {
        return Err(failed("it printed no token.".into()));
    }
    Ok(token)
}
