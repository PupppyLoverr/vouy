//! Known MCP servers that suit video work, offered as one-click entries. They are not connected until the user adds them.
//! Addresses and commands come from docs/research. None of these servers was tried from here.

use crate::{Endpoint, Server};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Suggestion {
    pub server: Server,
    pub about: &'static str,
    pub homepage: &'static str,
    /// What the user must have before it works, and what it may cost.
    pub needs: &'static str,
}

pub fn suggestions() -> Vec<Suggestion> {
    let remote = |name, url: &str, about, homepage, needs| {
        suggest(name, Endpoint::Http { url: url.into(), headers: Default::default(), oauth: true }, about, homepage, needs)
    };
    vec![
        suggest(
            "cc0-library",
            Endpoint::Stdio { command: "npx".into(), args: vec!["-y".into(), "cc0-library-mcp".into()], env: Default::default() },
            "Finds and downloads free pictures, sounds, video and 3D models, and says who declared each one free of rights.",
            "https://github.com/sanghyoLe/cc0-library",
            "Node 20 or later. No account. The first start downloads the program from npm.",
        ),
        remote(
            "runway",
            "https://mcp.runwayml.com/mcp",
            "Makes video and pictures with Runway.",
            "https://help.runwayml.com/hc/en-us/articles/51931843164691-Connecting-to-Runway-MCP",
            "A Runway account. You sign in in the browser. It uses the credits of your plan, not those of an API key.",
        ),
        remote(
            "higgsfield",
            "https://mcp.higgsfield.ai/mcp",
            "Makes video and pictures with Higgsfield.",
            "https://higgsfield.ai/creator-hub/help-center/integrations/how-do-i-connect-higgsfield-to-ai-agent",
            "A paid Higgsfield plan. You sign in in the browser. It uses the credits of your plan, not those of an API key.",
        ),
        remote(
            "luma",
            "https://agents.lumalabs.ai/mcp",
            "Makes video and pictures with Luma.",
            "https://docs.agents.lumalabs.ai/mcp/connect/",
            "A Luma account. You sign in in the browser, or add an Authorization header with an API key.",
        ),
        remote(
            "kling",
            "https://kling.ai/mcp",
            "Makes video and pictures with Kling.",
            "https://kling.ai/app/mcp/guide",
            "A Kling account. You sign in in the browser.",
        ),
        remote(
            "elevenlabs",
            "https://api.elevenlabs.io/v1/mcp-creative",
            "Makes pictures, video, sound effects and music with ElevenLabs. Agents cannot use its voice tools here, because V-O-U-Y VIDEO cannot see whose voice they copy. For speech, add a key under Providers.",
            "https://elevenlabs.io/docs/eleven-creative/mcp.md",
            "An ElevenLabs account. You sign in in the browser. It does not take an API key.",
        ),
        remote(
            "fish-audio",
            "https://api.fish.audio/mcp",
            "Makes pictures and video with Fish Audio. Agents cannot use its voice tools here, because V-O-U-Y VIDEO cannot see whose voice they copy. For speech, add a key under Providers.",
            "https://docs.fish.audio/overview/mcp",
            "A Fish Audio account. You sign in in the browser and choose a team. It uses the credits of your plan. Video needs the Plus plan or a larger one.",
        ),
        remote(
            "fal",
            "https://mcp.fal.ai/mcp-relay",
            "Finds and runs the many picture, video and sound models on fal.",
            "https://fal.ai/mcp",
            "A fal account with credit. You sign in in the browser, or add an Authorization header with \"Key\" and your API key.",
        ),
        remote(
            "hugging-face",
            "https://huggingface.co/mcp?login",
            "Finds models and data on Hugging Face and runs the tools of the Spaces that you choose there.",
            "https://huggingface.co/docs/hub/agents-mcp",
            "A Hugging Face account. You sign in in the browser. You choose the Spaces in the MCP settings of your account.",
        ),
        remote(
            "replicate",
            "https://mcp.replicate.com/sse",
            "Finds and runs the many models on Replicate.",
            "https://mcp.replicate.com/",
            "A Replicate account with billing. You sign in in the browser and give a Replicate API token there.",
        ),
    ]
}

fn suggest(name: &str, endpoint: Endpoint, about: &'static str, homepage: &'static str, needs: &'static str) -> Suggestion {
    Suggestion { server: Server { name: name.into(), endpoint, enabled: true, allowed_tools: vec![] }, about, homepage, needs }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Manager;
    use crate::credentials::Store;
    use crate::testing::folder;
    use std::sync::Arc;

    #[test]
    fn suggestions_can_be_added() {
        let dir = folder("suggestions");
        let manager = Manager::open(dir.join("servers.json"), Arc::new(Store::open_with_key_file(dir.clone()))).unwrap();
        let all = suggestions();
        for s in &all {
            assert!(s.homepage.starts_with("https://") && !s.about.is_empty() && !s.needs.is_empty());
            if let Endpoint::Http { url, .. } = &s.server.endpoint {
                assert!(url.starts_with("https://"));
            }
            manager.save(s.server.clone()).unwrap();
        }
        assert_eq!(manager.servers().len(), all.len());
        // Adding starts nothing. A command waits for the approval of the user.
        assert!(manager.states().iter().all(|s| s.server.is_none()));
        assert!(manager.review("cc0-library").is_some());
    }
}
