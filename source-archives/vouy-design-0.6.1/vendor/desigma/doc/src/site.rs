//! What makes a website out of frames: which frames are pages, and what a layer is on them.

use std::collections::BTreeMap;

use crate::NodeId;
use serde::{Deserialize, Serialize};

/// Settings of the whole site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteSettings {
    pub name: String,
    /// Where the site will be, such as `https://example.com/`. Empty when it is not known.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub address: String,
    /// Language of pages that have none, such as `en`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    /// The layer that is drawn for the icon.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<NodeId>,
    /// At this width and below, rows stack. 0 stands for the usual one.
    #[serde(skip_serializing_if = "is_zero")]
    pub narrow: u16,
    /// At this width and below, the tablet style applies. 0 stands for the usual one.
    #[serde(skip_serializing_if = "is_zero")]
    pub tablet: u16,
    /// Whether the pages were chosen. Until then every frame on the first page with frames is one.
    #[serde(skip_serializing_if = "is_false")]
    pub chosen: bool,
    /// Lists of entries that fill cards and pages.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<SiteCollection>,
}

/// Entries read from a file or a folder. They stay in the document, so that it is complete.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteCollection {
    pub name: String,
    /// The file or folder the entries were read from.
    pub source: String,
    /// The address below which the pages of the entries are.
    pub slug: String,
    /// The frame that every entry has a page from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub template: Option<NodeId>,
    pub fields: Vec<String>,
    pub entries: Vec<SiteEntry>,
    /// The picture for each path that the entries name, by its key in the pictures of the document.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteEntry {
    pub slug: String,
    /// One value for each field.
    pub values: Vec<String>,
}

/// A frame that repeats its first card for each entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteList {
    pub collection: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sort: String,
    #[serde(skip_serializing_if = "is_false")]
    pub descending: bool,
    /// 0 shows all.
    #[serde(skip_serializing_if = "is_zero")]
    pub limit: u16,
}

/// The fields of an entry that a layer shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteBind {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture: String,
    /// A field with an address, or `page` for the page of the entry.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub link: String,
}

impl SiteBind {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A frame that is a form.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteForm {
    /// Where the answers go: an `https` address or `mailto:`.
    pub action: String,
    /// Puts the answers into the address.
    #[serde(skip_serializing_if = "is_false")]
    pub get: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteFieldKind {
    #[default]
    Text,
    Email,
    Long,
    Choice,
    Checkbox,
}

/// A layer that is a field of a form.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteField {
    pub kind: SiteFieldKind,
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    #[serde(skip_serializing_if = "is_false")]
    pub required: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

impl SiteSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A frame that is a page of the site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SitePage {
    /// The address below that of the site. The first page has none.
    pub slug: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    /// The layer that is drawn for links to this page in other apps.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<NodeId>,
    /// The frame with this page for tablets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tablet: Option<NodeId>,
    /// The frame with this page for phones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<NodeId>,
    /// Asks search engines to leave the page out.
    #[serde(skip_serializing_if = "is_false")]
    pub noindex: bool,
    /// The page that this one is a translation of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation_of: Option<NodeId>,
}

/// The HTML element of a layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteTag {
    #[default]
    Auto,
    Div,
    Header,
    Nav,
    Section,
    Article,
    Aside,
    Footer,
    List,
    Button,
    H1,
    H2,
    H3,
    P,
}

/// How a layer comes in when it is scrolled to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteReveal {
    #[default]
    None,
    Fade,
    Rise,
    Scale,
    Slide,
    Blur,
    Drop,
    SlideLeft,
    Shrink,
    Wipe,
    Flip,
}

/// What happens under the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteHover {
    #[default]
    None,
    Lift,
    Grow,
    Dim,
    Shadow,
    Brighten,
    Tilt,
}

/// What a row or a layer does on a narrow screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteNarrow {
    #[default]
    Auto,
    Stack,
    /// Stacked with the last layer first.
    Reverse,
    Wrap,
    /// Two next to each other.
    Pairs,
    /// Stays a row that scrolls sideways.
    Scroll,
    Keep,
    /// Behind a menu button.
    Menu,
    Hide,
}

/// What a layer is on the site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SiteProps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<SitePage>,
    pub tag: SiteTag,
    /// What a picture shows, for people who do not see it. Empty text says that it is decoration.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
    /// A mail address or phone number, as `mailto:` or `tel:`. Other links are interactions.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub contact: String,
    pub reveal: SiteReveal,
    pub hover: SiteHover,
    /// Gives way when it is pressed.
    #[serde(skip_serializing_if = "is_false")]
    pub press: bool,
    /// Seconds for one round of a band that keeps moving. 0 stands still.
    #[serde(skip_serializing_if = "is_still")]
    pub marquee: f32,
    /// How far the layer moves against the scrolling, from -1 to 1.
    #[serde(skip_serializing_if = "is_still")]
    pub parallax: f32,
    pub narrow: SiteNarrow,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<SiteList>,
    #[serde(skip_serializing_if = "SiteBind::is_empty")]
    pub bind: SiteBind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<SiteForm>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<SiteField>,
    /// Words that filters show this layer by, with commas between them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tags: String,
    /// Has a box that searches what is in it.
    #[serde(skip_serializing_if = "is_false")]
    pub search: bool,
    /// Has a button for each tag of what is in it.
    #[serde(skip_serializing_if = "is_false")]
    pub filters: bool,
    /// How many of its layers one page of it shows. 0 shows all.
    #[serde(skip_serializing_if = "is_zero")]
    pub per_page: u16,
    /// Opens the picture larger when it is clicked.
    #[serde(skip_serializing_if = "is_false")]
    pub zoom: bool,
}

impl SiteProps {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The layers this names.
    pub fn layers(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.page.iter().flat_map(|p| [p.share, p.tablet, p.phone, p.translation_of]).flatten()
    }

    /// Points what it names at other layers, or at none.
    pub fn map_layers(&mut self, to: impl Fn(NodeId) -> Option<NodeId>) {
        if let Some(p) = &mut self.page {
            for id in [&mut p.share, &mut p.tablet, &mut p.phone, &mut p.translation_of] {
                *id = id.and_then(&to);
            }
        }
    }
}

fn is_zero(v: &u16) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_still(v: &f32) -> bool {
    *v == 0.0
}
