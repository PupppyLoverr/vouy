//! The signs of the agents.

use gpui::{AnyElement, FontWeight, Image, ImageFormat, ObjectFit, SharedString, div, img, prelude::*, px, rgb, svg};
use std::sync::Arc;
use vouy_design_agents::{Agent, AgentId};

use super::Ai;
use crate::theme::Theme;
use crate::ui;

/// The grey that icons without a colour of their own get. It can be seen in both themes.
const GREY: &str = "#8a8a8a";

/// An icon that came with an agent of the registry.
pub fn icon_of(agent: &Agent) -> Option<Arc<Image>> {
    let source = agent.icon.as_ref()?.replace("currentColor", GREY);
    Some(Arc::new(Image::from_bytes(ImageFormat::Svg, source.into_bytes())))
}

impl Ai {
    pub fn mark(&self, id: AgentId, size: f32, t: &Theme) -> AnyElement {
        let plain =
            |name: &str, color| svg().path(SharedString::from(format!("marks/{name}.svg"))).size(px(size)).flex_none().text_color(color).into_any_element();
        let colored = |name: &'static str| img(name).size(px(size)).flex_none().object_fit(ObjectFit::Contain).into_any_element();
        match id {
            AgentId::Vouy => div().size(px(size)).flex().flex_none().items_center().justify_center().child(ui::mark(size, t.text)).into_any_element(),
            AgentId::ClaudeCode => plain("claude", rgb(0xd97757).into()),
            AgentId::Muse => plain("muse", rgb(0x0081fb).into()),
            AgentId::Codex => plain("openai", t.text),
            AgentId::Cursor => plain("cursor", t.text),
            AgentId::Devin => plain("devin", t.text),
            AgentId::Grok => plain("grok", t.text),
            AgentId::Hermes => plain("hermes", t.text),
            AgentId::Omp => plain("omp", t.text),
            AgentId::Opencode => img("marks/opencode.svg").size(px(size * 0.86)).flex_none().object_fit(ObjectFit::Contain).into_any_element(),
            AgentId::Pi => colored("marks/pi.svg"),
            AgentId::Antigravity => colored("marks/antigravity.svg"),
            AgentId::Fx => {
                div().text_size(px(size * 0.8)).line_height(px(size)).font_weight(FontWeight::SEMIBOLD).text_color(t.text).child("fx").into_any_element()
            }
            _ => match self.icons.get(&id) {
                Some(image) => img(image.clone()).size(px(size)).flex_none().object_fit(ObjectFit::Contain).into_any_element(),
                None => ui::icon("component", size, t.soft).into_any_element(),
            },
        }
    }
}
