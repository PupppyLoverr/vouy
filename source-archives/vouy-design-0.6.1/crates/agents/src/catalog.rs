//! The agents that can work on designs.

use std::path::PathBuf;
use std::sync::Arc;

use vouy_design_core::bridge::{self, Vouy};
use zeron_harness::{
    AcpHarness, ClaudeHarness, CodexHarness, CursorHarness, Harness, MuseHarness, OmpHarness, OpencodeHarness, PiHarness, acp_registry, install,
    locks_to_design,
};

use crate::AgentId;

/// In the order of the tabs.
pub const BUILT_IN: [AgentId; 13] = [
    AgentId::Vouy,
    AgentId::ClaudeCode,
    AgentId::Codex,
    AgentId::Cursor,
    AgentId::Opencode,
    AgentId::Grok,
    AgentId::Pi,
    AgentId::Omp,
    AgentId::Muse,
    AgentId::Devin,
    AgentId::Fx,
    AgentId::Hermes,
    AgentId::Antigravity,
];

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    pub installed: bool,
    /// It has no tools but those for designs. The others are asked to keep to them, and what they ask for
    /// beyond is refused, but nothing forces them. They stay off until the person allows them.
    pub locked: bool,
    /// What installing it runs, or `None` when it cannot be installed from here.
    pub install: Option<String>,
    /// How it is installed by hand or signed in to.
    pub hint: Option<String>,
    /// An icon that came with an agent of the registry, as SVG.
    pub icon: Option<String>,
}

pub fn name(id: AgentId) -> String {
    match id {
        AgentId::Vouy => "Vouy".into(),
        AgentId::ClaudeCode => "Claude Code".into(),
        AgentId::Codex => "Codex".into(),
        AgentId::Cursor => "Cursor".into(),
        AgentId::Opencode => "OpenCode".into(),
        AgentId::Grok => "Grok".into(),
        AgentId::Pi => "Pi".into(),
        AgentId::Omp => "Oh My Pi".into(),
        AgentId::Muse => "Muse".into(),
        AgentId::Devin => "Devin".into(),
        AgentId::Fx => "fx".into(),
        AgentId::Hermes => "Hermes".into(),
        AgentId::Antigravity => "Antigravity".into(),
        AgentId::Registry(agent) => acp_registry::record(agent).map_or_else(|| agent.registry_id().to_string(), |r| r.name),
        other => other.as_str().into(),
    }
}

/// The Vouy program that runs without a window.
fn vouy() -> Option<PathBuf> {
    let Vouy::Installed(path) = bridge::vouy() else { return None };
    let inside = path.join("Contents/MacOS/Vouy");
    Some(if inside.is_file() { inside } else { path })
}

pub(crate) fn make(id: AgentId) -> Option<Arc<dyn Harness>> {
    Some(match id {
        AgentId::Vouy => Arc::new(AcpHarness::vouy(vouy())),
        AgentId::ClaudeCode => Arc::new(ClaudeHarness::new()),
        AgentId::Codex => Arc::new(CodexHarness::new()),
        AgentId::Cursor => Arc::new(CursorHarness::new()),
        AgentId::Opencode => Arc::new(OpencodeHarness::new()),
        AgentId::Grok => Arc::new(AcpHarness::grok()),
        AgentId::Pi => Arc::new(PiHarness::new()),
        AgentId::Omp => Arc::new(OmpHarness::new()),
        AgentId::Muse => Arc::new(MuseHarness::new()),
        AgentId::Devin => Arc::new(AcpHarness::devin()),
        AgentId::Fx => Arc::new(AcpHarness::fx()),
        AgentId::Hermes => Arc::new(AcpHarness::hermes()),
        AgentId::Antigravity => Arc::new(AcpHarness::antigravity()),
        AgentId::Registry(agent) => Arc::new(AcpHarness::registry(agent, &name(id))),
        _ => return None,
    })
}

fn hint(id: AgentId) -> Option<String> {
    Some(match id {
        AgentId::Vouy => "Get Vouy at vo.uy.".into(),
        AgentId::Antigravity => "Install it from antigravity.google.".into(),
        _ => install::manual_command(id)?.into(),
    })
}

/// Looks for the programs, so this belongs on a thread of its own.
pub fn all() -> Vec<Agent> {
    let mut out: Vec<Agent> = BUILT_IN
        .into_iter()
        .map(|id| {
            let installed = if id == AgentId::Vouy { vouy().is_some() } else { install::installed(id) };
            Agent {
                id,
                name: name(id),
                installed,
                locked: locks_to_design(id),
                install: if installed || !install::can_install(id) { None } else { install::shown_command(id) },
                hint: hint(id),
                icon: None,
            }
        })
        .collect();
    for record in acp_registry::records() {
        let Some(agent) = zeron_proto::RegistryAgent::new(&record.id) else { continue };
        out.push(Agent {
            id: AgentId::Registry(agent),
            name: record.name.clone(),
            installed: acp_registry::installed(agent),
            locked: false,
            install: None,
            hint: None,
            icon: record.icon_svg.clone(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_can_be_made_and_has_a_name() {
        for id in BUILT_IN {
            assert_eq!(make(id).unwrap().id(), id);
            assert!(!name(id).is_empty() && AgentId::from_slug(id.as_str()) == Some(id));
        }
        assert!(make(AgentId::Mock).is_none());
    }
}
