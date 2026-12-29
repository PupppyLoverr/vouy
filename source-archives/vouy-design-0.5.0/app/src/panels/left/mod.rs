//! The left panel: layers, components, variables, search and comments.

pub mod assets;
pub mod blocks;
mod comments;
pub mod find;
pub mod layers;
pub mod libraries;
pub mod review;
pub mod variables;

use gpui::{AnyElement, Context, Role, Window, div, prelude::*, px};

use crate::commands::Cmd;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LeftTab {
    #[default]
    Layers,
    Assets,
    Variables,
    Find,
    Comments,
    /// Opens from the menu and the command list, so it has no icon in the row.
    Review,
}

impl LeftTab {
    fn name(self) -> &'static str {
        match self {
            LeftTab::Layers => "Layers",
            LeftTab::Assets => "Assets",
            LeftTab::Variables => "Variables",
            LeftTab::Find => "Find",
            LeftTab::Comments => "Comments",
            LeftTab::Review => "Review",
        }
    }

    /// Every tab with its icon.
    pub const ALL: [(LeftTab, &str); 5] = [
        (LeftTab::Layers, "layers"),
        (LeftTab::Assets, "component"),
        (LeftTab::Variables, "variable"),
        (LeftTab::Find, "search"),
        (LeftTab::Comments, "comment"),
    ];
}

impl Workspace {
    pub fn left_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        self.connect_libraries(cx);
        let news = self.has_library_news();
        // The two that are used most are words where there is room.
        let named = self.panel_width(true) >= 224.;
        let tabs = LeftTab::ALL.map(|(tab, icon)| {
            let on = self.left_tab == tab;
            let word = named && matches!(tab, LeftTab::Layers | LeftTab::Assets);
            let button = if word { ui::tab(icon, tab.name(), on, cx) } else { ui::tool(icon, icon, on, true, cx) };
            button
                .when(tab == LeftTab::Variables, |d| d.ml_auto())
                .role(Role::Tab)
                .aria_selected(on)
                .debug_selector(|| format!("tab-{icon}"))
                .when(news && tab == LeftTab::Assets, |d| {
                    d.relative().child(div().absolute().top(px(4.)).right(px(3.)).size(px(6.)).rounded_full().bg(crate::theme::COMPONENT))
                })
                .cmd_tip(Cmd::Tab(tab))
                .on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::Tab(tab), window, cx)))
        });
        let body = match self.left_tab {
            LeftTab::Layers => self.layers_tab(window, cx),
            LeftTab::Assets => self.assets_tab(window, cx),
            LeftTab::Variables => self.variables_tab(window, cx),
            LeftTab::Find => self.find_tab(window, cx),
            LeftTab::Comments => self.comments_tab(window, cx),
            LeftTab::Review => self.review_tab(cx),
        };
        div()
            .size_full()
            .px(px(8.))
            .flex()
            .flex_col()
            .child(div().h(px(40.)).flex().flex_none().items_center().gap(px(2.)).children(tabs))
            .child(body)
            .into_any_element()
    }
}
