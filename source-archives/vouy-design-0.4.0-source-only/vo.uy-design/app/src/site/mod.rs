//! The Website mode: what a frame is on the site, its address, and writing the files.

mod entries;
mod make;
mod menus;
mod panel;
mod publish;

use std::collections::HashMap;
use std::sync::Arc;

use gpui::RenderImage;
use vouy_design_core::doc::*;
use vouy_design_core::site::{Problem, SiteLink, link_of, props_of};

use crate::workspace::Workspace;

/// The text fields of this mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteText {
    Name,
    Address,
    Language,
    Narrow,
    Tablet,
    Translate(NodeId),
    Tags(NodeId),
    PerPage(NodeId),
    Slug(NodeId),
    Title(NodeId),
    Description(NodeId),
    Alt(NodeId),
    Url(NodeId),
    EntrySlug(NodeId),
    Limit(NodeId),
    SendTo(NodeId),
    Label(NodeId),
    Placeholder(NodeId),
    Options(NodeId),
}

impl SiteText {
    /// What a screen reader calls the field.
    pub fn name(self) -> &'static str {
        match self {
            SiteText::Name => "Name of the site",
            SiteText::Address => "Address of the site",
            SiteText::Language => "Language of the site",
            SiteText::Narrow => "Width below which rows stack",
            SiteText::Tablet => "Width below which the tablet style applies",
            SiteText::Translate(_) => "Language to translate the page into",
            SiteText::Tags(_) => "Tags with commas between them",
            SiteText::PerPage(_) => "How many are seen at once",
            SiteText::Slug(_) => "Address of the page",
            SiteText::Title(_) => "Title of the page",
            SiteText::Description(_) => "Description of the page",
            SiteText::Alt(_) => "What the picture shows",
            SiteText::Url(_) => "Address of the link",
            SiteText::EntrySlug(_) => "Address above the pages of the entries",
            SiteText::Limit(_) => "How many entries the list shows",
            SiteText::SendTo(_) => "Where the form sends the answers",
            SiteText::Label(_) => "What the field is called",
            SiteText::Placeholder(_) => "Example in the empty field",
            SiteText::Options(_) => "Options with commas between them",
        }
    }
}

/// The lists of this mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SitePick {
    Icon,
    Phone(NodeId),
    Tablet(NodeId),
    Share(NodeId),
    Link(NodeId),
    Part(NodeId),
    Tag,
    Narrow,
    Reveal,
    Hover,
    Band,
    Drift,
    /// The collection that has its pages from a frame.
    EntryPage(NodeId),
    Entries(NodeId),
    Sort(NodeId),
    BindText(NodeId),
    BindPicture(NodeId),
    BindLink(NodeId),
    Method(NodeId),
    Field(NodeId),
    NewField(NodeId),
}

/// What the Website mode remembers while the window is open.
#[derive(Default)]
pub struct Site {
    /// What is missing, for the state of the document it was looked up in.
    problems: Option<(u64, Vec<Problem>)>,
    /// How the ready sections look. `None` until they are drawn for the first time.
    pictures: Option<HashMap<&'static str, Arc<RenderImage>>>,
    /// The site is being written.
    pub busy: bool,
}

impl Workspace {
    fn site_common<T: PartialEq>(&self, f: impl Fn(&SiteProps) -> T) -> crate::panels::right::Common<T> {
        self.common(|n| Some(f(&props_of(&self.ed.doc, n.id))))
    }

    fn link_kind(&self, id: NodeId) -> &'static str {
        match link_of(&self.ed.doc, id) {
            None => "No link",
            Some(SiteLink::Page(_)) => "A page",
            Some(SiteLink::Layer(_)) => "A part of this page",
            Some(SiteLink::Web(_)) => "A web address",
            Some(SiteLink::Contact(_)) => "Mail or phone",
        }
    }
}
