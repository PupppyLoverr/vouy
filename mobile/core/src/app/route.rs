use super::{How, Screen};
use crate::screens;

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Welcome,
    Scan,
    Confirm(String),
    Home,
    Tasks,
    Crew,
    More,
    Side,
    Write,
    Who,
    Attach(String),
    Model(String),
    Commands(String),
    Task(String),
    Steps(String, i64),
    TaskMenu(String),
    Plan(String),
    SideChat(String),
    Search,
    Needs,
    History,
    Pages,
    Page(String),
    Voice(Option<String>),
    VoicePick,
    Tides,
    Tide(Option<String>),
    Flock(Option<String>),
    Projects,
    Project(String),
    Worktrees(String),
    Changes(String),
    Review(String),
    Commit(String),
    Undo(String),
    Files(String, String),
    File(String, String),
    Browser(Option<String>),
    Sim,
    Studio,
    Sheet(String),
    Doc(String),
    Board(String),
    Design(String),
    Model3(String),
    Chat(String),
    Everyone,
    Mate(String),
    NewMate,
    Team(String),
    NewTeam,
    Extensions,
    Skills,
    Helpers,
    Hooks,
    Connectors,
    Memory,
    Usage,
    Today,
    Pet,
    Archive,
    Runtime,
    Import,
    Settings,
    CrewLook,
    Backdrop,
    Adjust,
    Colour,
    Photo,
    General,
    Texts,
    Alerts,
    Servers,
    Server(String),
    Providers,
    Own(Option<String>),
    Security,
    About,
    Profile,
    TeamAdmin,
}

impl Route {
    pub fn how(&self) -> How {
        match self {
            Self::Home | Self::Tasks | Self::Crew | Self::More | Self::Welcome => How::Root,
            Self::Side => How::Side,
            Self::Who
            | Self::Attach(_)
            | Self::Model(_)
            | Self::Commands(_)
            | Self::VoicePick
            | Self::Tide(_)
            | Self::Commit(_)
            | Self::NewMate
            | Self::NewTeam
            | Self::Plan(_)
            | Self::SideChat(_) => How::Sheet,
            Self::TaskMenu(_) => How::Menu,
            Self::Voice(_) | Self::Write | Self::Scan => How::Cover,
            _ => How::Push,
        }
    }

    pub fn server(&self) -> Option<String> {
        match self {
            Self::Task(id) | Self::Steps(id, _) | Self::TaskMenu(id) | Self::Plan(id) | Self::SideChat(id) | Self::Undo(id) | Self::Review(id) | Self::Voice(Some(id)) => {
                id.split_once('/').filter(|(s, _)| !s.is_empty()).map(|(s, _)| s.to_string())
            }
            _ => None,
        }
    }

    pub fn build(&self) -> Box<dyn Screen> {
        screens::build(self)
    }
}
