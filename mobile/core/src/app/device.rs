use crate::ui::{Drag, Patch};

#[uniffi::export(with_foreign)]
pub trait Host: Send + Sync {
    fn wake(&self);
    fn measure(&self, text: String, mono: bool, size: f32) -> f32;
    fn key_get(&self, name: String) -> Option<String>;
    fn key_set(&self, name: String, value: String) -> bool;
    fn key_remove(&self, name: String);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Record)]
pub struct Room {
    pub w: f32,
    pub h: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
    pub text: f32,
    pub bold: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum How {
    Root,
    #[default]
    Push,
    Sheet,
    Menu,
    Side,
    Cover,
}

impl How {
    pub fn over(self) -> bool {
        matches!(self, Self::Sheet | Self::Menu | Self::Side)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Need {
    Camera,
    Microphone,
    Speech,
    Photos,
    Notifications,
    FaceId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Source {
    Photos,
    Camera,
    Files,
    Scan,
    Paste,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Tap {
    Light,
    Medium,
    Heavy,
    Select,
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum WebStep {
    Back,
    Forward,
    Reload,
    Stop,
    Snapshot,
    Pick,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ZoneTurn {
    pub at: i64,
    pub before: i32,
    pub after: i32,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Picked {
    pub name: String,
    pub mime: String,
    pub path: String,
    pub size: u64,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum Did {
    Tap,
    TapAt { x: f32, y: f32 },
    Hold,
    Swipe { n: u8 },
    More { n: u8 },
    Drag { drag: Drag },
    Pinch { drag: Drag },
    Text { text: String },
    Submit,
    Focus { on: bool },
    Toggle { on: bool },
    Roll { at: f32, hand: bool },
    Top,
    End,
    Pull,
    Scan { text: String },
    Page { url: String, title: String, loading: bool, back: bool, forward: bool, night: bool },
    Broke { url: String, code: i32 },
    Console { level: String, text: String },
    Snapshot { path: String },
    Part { path: String, text: String },
    Link { url: String },
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum Event {
    Start { room: Room, dark: bool, still: bool, tablet: bool, zone: i32, screen: Option<String> },
    Zone { seconds: i32 },
    Turns { turns: Vec<ZoneTurn> },
    Room { room: Room },
    Dark { on: bool },
    Still { on: bool },
    Keyboard { h: f32 },
    Woke,
    Front,
    Back,
    Did { surface: u32, item: u64, what: Did },
    Peek { surface: u32 },
    Gone { surface: u32 },
    Url { url: String },
    Note { id: String, action: String, text: String },
    Token { token: String, sandbox: bool },
    LiveToken { task: String, token: String },
    Allowed { need: Need, yes: bool },
    Files { files: Vec<Picked> },
    Signed { url: String },
    Heard { text: String, done: bool },
    HeardError { reason: String },
    Spoke,
    Unlocked { yes: bool },
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum Cmd {
    Open { surface: u32, how: How, dark: bool, swipe: bool },
    Close { surface: u32 },
    Root { surface: u32, dark: bool },
    Bars { surface: u32, dark: bool },
    Draw { surface: u32, patch: Patch },
    ScrollTo { surface: u32, item: u64, at: f32, ease: bool },
    Blur,
    Pulled { surface: u32 },
    Haptic { tap: Tap },
    Toast { text: String, bad: bool },
    Announce { text: String },
    Copy { text: String },
    Share { text: Option<String>, url: Option<String>, path: Option<String> },
    Visit { url: String },
    Settings,
    SignIn { url: String, scheme: String },
    Pick { source: Source, many: bool },
    Ask { need: Need },
    Unlock { reason: String },
    Hide { on: bool },
    Speak { text: String, voice: String, rate: f32 },
    Hush,
    Play { path: String },
    Listen { on: bool },
    Call { on: bool, speaker: bool },
    Badge { n: u32 },
    Notify { id: String, title: String, body: String, thread: String, actions: bool },
    Unnotify { id: String },
    Live { json: Option<String> },
    Widgets { json: String },
    Web { surface: u32, item: u64, step: WebStep },
    Theme { dark: Option<bool> },
    Awake { on: bool },
    Still { on: bool },
}
