//! The right panel. Every tab is a list of sections for what is selected.

pub mod bind;
pub mod design;
mod exact;
mod fx;
pub mod inspect;
mod props;
pub mod prototype;
mod relative;
mod values;

pub use design::{Part, PartKey, style_icon};
pub use exact::Exact;
pub use fx::*;
pub use props::*;

use gpui::{AnyElement, Context, Window, div, prelude::*, px};

use crate::commands::Cmd;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RightTab {
    #[default]
    Design,
    Prototype,
    Inspect,
}

impl RightTab {
    pub const ALL: [(RightTab, &str); 3] = [(RightTab::Design, "Design"), (RightTab::Prototype, "Prototype"), (RightTab::Inspect, "Inspect")];
}

impl Workspace {
    pub fn right_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let own = self.mode_panel(window, cx);
        let tabs = own.is_none().then(|| {
            RightTab::ALL.map(|(tab, name)| {
                ui::tab(name, name, self.right_tab == tab, cx)
                    .debug_selector(move || format!("tab-{name}"))
                    .cmd_tip(Cmd::RightTab(tab))
                    .on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::RightTab(tab), window, cx)))
            })
        });
        let search = (own.is_none() && self.right_tab == RightTab::Design).then(|| self.panel_search(window, cx));
        let body = match own {
            Some(own) => own,
            None => match self.right_tab {
                RightTab::Design => self.design_tab(window, cx),
                RightTab::Prototype => self.prototype_tab(window, cx),
                RightTab::Inspect => self.inspect_tab(window, cx),
            },
        };
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .children(tabs.map(|tabs| div().h(px(40.)).px(px(8.)).flex().flex_none().items_center().gap(px(2.)).children(tabs)))
            .children(search)
            .child(ui::scrolls(div().id("inspector"), &self.scrolls.panel).flex_1().min_h_0().pb(px(4.)).flex().flex_col().children(body))
            .child(ui::scroll_bar(&self.scrolls.panel, cx))
            .into_any_element()
    }
}
