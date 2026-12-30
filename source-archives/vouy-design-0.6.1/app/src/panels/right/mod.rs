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
use crate::modes::Mode;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

/// The least width of the panel with room for four tabs.
const FOUR_TABS: f32 = 268.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RightTab {
    #[default]
    Design,
    Prototype,
    Inspect,
    /// The chat with the agents, while it stands at the side.
    Chat,
}

impl RightTab {
    /// The tabs with settings.
    pub const ALL: [(RightTab, &str); 3] = [(RightTab::Design, "Design"), (RightTab::Prototype, "Prototype"), (RightTab::Inspect, "Inspect")];
}

impl Workspace {
    pub fn right_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let chat = self.right_tab == RightTab::Chat;
        let own = if chat { None } else { self.mode_panel(window, cx) };
        let covers = self.chat_covers();
        let design = self.mode == Mode::Design;
        // Beside its chat, a mode with a panel of its own has one tab with its name.
        let mut tabs: Vec<_> = if design {
            RightTab::ALL
                .map(|(tab, name)| {
                    ui::tab(name, name, self.right_tab == tab, cx)
                        .debug_selector(move || format!("tab-{name}"))
                        .cmd_tip(Cmd::RightTab(tab))
                        .on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::RightTab(tab), window, cx)))
                })
                .into()
        } else if self.ai.beside {
            let name = Mode::ALL.iter().find(|(m, _)| *m == self.mode).map_or("", |m| m.1);
            let tab = ui::tab("own-tab", name, !chat, cx).debug_selector(|| "own-tab".into()).on_click(cx.listener(|this, _, _, cx| {
                this.right_tab = RightTab::Design;
                cx.notify();
            }));
            vec![tab]
        } else {
            Vec::new()
        };
        if self.ai.beside || (design && self.panel_width(false) >= FOUR_TABS) {
            let tab = ui::tab("Chat", "Chat", chat, cx)
                .debug_selector(|| "tab-Chat".into())
                .tip("Design with AI")
                .on_click(cx.listener(|this, _, window, cx| this.ai_aside(window, cx)));
            tabs.insert(0, tab);
        }
        let tools = chat.then(|| self.chat_tools(cx));
        let head = (!tabs.is_empty()).then(|| div().h(px(40.)).px(px(8.)).flex().flex_none().items_center().gap(px(2.)).children(tabs).children(tools));
        let root = div().relative().size_full().flex().flex_col().children(head);
        if chat {
            let t = Theme::get(cx);
            return root
                .when(covers, |d| d.bg(t.panel).border_l_1().border_color(t.ring).shadow(t.shadow()))
                .child(self.chat_panel(window, cx))
                .into_any_element();
        }
        let search = (own.is_none() && self.right_tab == RightTab::Design).then(|| self.panel_search(window, cx));
        let body = match own {
            Some(own) => own,
            None => match self.right_tab {
                RightTab::Prototype => self.prototype_tab(window, cx),
                RightTab::Inspect => self.inspect_tab(window, cx),
                RightTab::Design | RightTab::Chat => self.design_tab(window, cx),
            },
        };
        root.children(search)
            .child(ui::scrolls(div().id("inspector"), &self.scrolls.panel).flex_1().min_h_0().pb(px(4.)).flex().flex_col().children(body))
            .child(ui::scroll_bar(&self.scrolls.panel, cx))
            .into_any_element()
    }
}
