//! What the window is set up for: drawing, moving, or a website. The canvas and the document stay the same.

use gpui::{AnyElement, Context, FontWeight, Role, Window, div, prelude::*, px};

use crate::commands::Cmd;
use crate::panels::right::RightTab;
use crate::theme::Theme;
use crate::ui::{self, Tips};
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Design,
    Animate,
    Site,
}

impl Mode {
    pub const ALL: [(Mode, &str); 3] = [(Mode::Design, "Design"), (Mode::Animate, "Animate"), (Mode::Site, "Website")];

    fn icon(self) -> &'static str {
        match self {
            Mode::Design => "mode-design",
            Mode::Animate => "mode-animate",
            Mode::Site => "mode-site",
        }
    }
}

impl Workspace {
    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.leave_motion(cx);
        self.mode = mode;
        self.right_tab = RightTab::Design;
        cx.notify();
        self.redraw_canvas(cx);
    }

    /// The switch in the header. A narrow window shows icons.
    pub fn mode_switch(&self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let t = Theme::get(cx);
        let at = Mode::ALL.iter().position(|(mode, _)| *mode == self.mode);
        let parts = Mode::ALL.map(|(mode, name)| {
            let on = self.mode == mode;
            ui::stop(div().id(name))
                .debug_selector(move || format!("mode-{name}"))
                .role(Role::Tab)
                .aria_selected(on)
                .relative()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { t.text } else { t.muted })
                .hover(|s| s.text_color(t.text))
                .cmd_tip(Cmd::Mode(mode))
                .map(|d| if narrow { d.child(ui::icon(mode.icon(), 15., if on { t.text } else { t.muted })) } else { d.child(name) })
                .on_click(cx.listener(move |this, _, window, cx| this.run(Cmd::Mode(mode), window, cx)))
        });
        let card = if t.dark { t.selected } else { t.panel };
        div()
            .relative()
            .w(px(Self::switch_width(narrow)))
            .h(px(30.))
            .p(px(2.))
            .flex()
            .flex_none()
            .rounded(px(9.))
            .bg(t.field)
            .children(ui::knob("mode-knob", at, Mode::ALL.len(), px(7.), card))
            .children(parts)
            .into_any_element()
    }

    pub fn switch_width(narrow: bool) -> f32 {
        if narrow { 112. } else { 238. }
    }

    /// The sections of the right panel in a mode that has its own.
    pub fn mode_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Vec<AnyElement>> {
        match self.mode {
            Mode::Design => None,
            Mode::Animate => Some(self.motion_panel(window, cx)),
            Mode::Site => Some(self.site_panel(window, cx)),
        }
    }
}
