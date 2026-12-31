//! Flock: Vouy's low-token, multi-model, multi-provider, multi-CLI swarm engine.
//!
//! Coordinates a roster of specialized agents (Coordinator, Orchestrator, Workers,
//! Verifiers) over a compact shared message board (`#seq` posts with `@mentions`
//! and `[done]` signals). Each agent runs through either Vouy's local CLI bridge
//! (`claude-code`, `antigravity`, `opencode`) or a direct API provider (`anthropic`,
//! `openai`, `gemini`, `openrouter`, or any configured custom provider).

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::cli_bridge::{AGY_PROVIDER, CLAUDE_DEFAULT_MODEL, CLAUDE_PROVIDER, OPENCODE_PROVIDER};

/// Maximum characters included from a single board post in a worker prompt.
const POST_CLIP: usize = 900;
/// Maximum unread posts sliced into a single worker turn.
const MAX_UNREAD_POSTS: usize = 12;

/// 20 distinct, wardrobe-valid character looks (`0..20`) matching `crew::faces`.
pub const CHARACTER_LOOKS: [&str; 20] = [
    "vouy",
    "scout",
    "maker",
    "critic",
    "tester",
    "writer",
    "keeper",
    "fur-gold+bowtie+monocle+tophat",
    "fur-teal+cape+wizard",
    "fur-pink+scarf+flower",
    "fur-cocoa+scarf+beanie",
    "fur-mint+medal+shoes+shades",
    "fur-violet+cape+crown",
    "fur-pink+party",
    "fur-gold+cape+crown",
    "fur-snow+shades",
    "fur-blue+boots+beanie",
    "fur-orange+goggles",
    "fur-red+beret",
    "fur-lime+antenna",
];

pub fn character_look(character_idx: usize) -> &'static str {
    CHARACTER_LOOKS[character_idx % CHARACTER_LOOKS.len()]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlockRole {
    Coordinator,
    Orchestrator,
    Worker,
    Verifier,
}

impl FlockRole {
    pub const ALL: [FlockRole; 4] = [
        FlockRole::Coordinator,
        FlockRole::Orchestrator,
        FlockRole::Worker,
        FlockRole::Verifier,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            FlockRole::Coordinator => "coordinator",
            FlockRole::Orchestrator => "orchestrator",
            FlockRole::Worker => "worker",
            FlockRole::Verifier => "verifier",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "coordinator" => FlockRole::Coordinator,
            "orchestrator" => FlockRole::Orchestrator,
            "verifier" => FlockRole::Verifier,
            _ => FlockRole::Worker,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlockRole::Coordinator => "Coordinator",
            FlockRole::Orchestrator => "Orchestrator",
            FlockRole::Worker => "Worker",
            FlockRole::Verifier => "Verifier",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlockState {
    Working,
    Waiting,
    Done,
    Stopped,
    Error,
}

impl FlockState {
    pub fn as_str(self) -> &'static str {
        match self {
            FlockState::Working => "working",
            FlockState::Waiting => "waiting",
            FlockState::Done => "done",
            FlockState::Stopped => "stopped",
            FlockState::Error => "error",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "working" => FlockState::Working,
            "done" => FlockState::Done,
            "stopped" => FlockState::Stopped,
            "error" => FlockState::Error,
            _ => FlockState::Waiting,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlockState::Working => "Working",
            FlockState::Waiting => "Waiting",
            FlockState::Done => "Done",
            FlockState::Stopped => "Stopped",
            FlockState::Error => "Error",
        }
    }

    /// Animation clip motion name for `crew::faces::Face::moving`.
    pub fn face_motion(self) -> &'static str {
        match self {
            FlockState::Working => "work",
            FlockState::Done => "happy",
            FlockState::Waiting | FlockState::Stopped | FlockState::Error => "idle",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlockStatus {
    Idle,
    Running,
    Paused,
    Done,
    Stopped,
}

impl FlockStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            FlockStatus::Idle => "idle",
            FlockStatus::Running => "running",
            FlockStatus::Paused => "paused",
            FlockStatus::Done => "done",
            FlockStatus::Stopped => "stopped",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "running" => FlockStatus::Running,
            "paused" => FlockStatus::Paused,
            "done" => FlockStatus::Done,
            "stopped" => FlockStatus::Stopped,
            _ => FlockStatus::Idle,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            FlockStatus::Idle => "Idle",
            FlockStatus::Running => "Running",
            FlockStatus::Paused => "Paused",
            FlockStatus::Done => "Done",
            FlockStatus::Stopped => "Stopped",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FlockProvider {
    ClaudeCode,
    Antigravity,
    OpenCode,
    Anthropic,
    OpenAi,
    Gemini,
    OpenRouter,
    Custom(String),
}

impl FlockProvider {
    pub fn as_str(&self) -> &str {
        match self {
            FlockProvider::ClaudeCode => CLAUDE_PROVIDER,
            FlockProvider::Antigravity => AGY_PROVIDER,
            FlockProvider::OpenCode => OPENCODE_PROVIDER,
            FlockProvider::Anthropic => "anthropic",
            FlockProvider::OpenAi => "openai",
            FlockProvider::Gemini => "gemini",
            FlockProvider::OpenRouter => "openrouter",
            FlockProvider::Custom(name) => name.as_str(),
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude-code" | "claude" => FlockProvider::ClaudeCode,
            "antigravity" | "agy" => FlockProvider::Antigravity,
            "opencode" => FlockProvider::OpenCode,
            "anthropic" => FlockProvider::Anthropic,
            "openai" => FlockProvider::OpenAi,
            "gemini" | "google" => FlockProvider::Gemini,
            "openrouter" => FlockProvider::OpenRouter,
            other => FlockProvider::Custom(other.to_string()),
        }
    }

    pub fn label(&self) -> String {
        match self {
            FlockProvider::ClaudeCode => "Claude Code".to_string(),
            FlockProvider::Antigravity => "Antigravity".to_string(),
            FlockProvider::OpenCode => "OpenCode".to_string(),
            FlockProvider::Anthropic => "Anthropic".to_string(),
            FlockProvider::OpenAi => "OpenAI".to_string(),
            FlockProvider::Gemini => "Gemini".to_string(),
            FlockProvider::OpenRouter => "OpenRouter".to_string(),
            FlockProvider::Custom(name) => name.clone(),
        }
    }

    pub fn is_cli(&self) -> bool {
        matches!(
            self,
            FlockProvider::ClaudeCode | FlockProvider::Antigravity | FlockProvider::OpenCode
        )
    }

    pub fn default_model(&self) -> String {
        match self {
            FlockProvider::ClaudeCode => CLAUDE_DEFAULT_MODEL.to_string(),
            FlockProvider::Antigravity => "gemini-2.5-pro".to_string(),
            FlockProvider::OpenCode => "anthropic/claude-sonnet-4-5".to_string(),
            FlockProvider::Anthropic => "claude-sonnet-4-5".to_string(),
            FlockProvider::OpenAi => "gpt-4.1".to_string(),
            FlockProvider::Gemini => "gemini-2.5-pro".to_string(),
            FlockProvider::OpenRouter => "anthropic/claude-sonnet-4.5".to_string(),
            FlockProvider::Custom(_) => "default".to_string(),
        }
    }
}

pub fn provider_label(provider: &str) -> String {
    FlockProvider::from_str(provider).label()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockProviderInfo {
    pub id: String,
    pub label: String,
    pub is_cli: bool,
    pub connected: bool,
    pub default_model: String,
    pub models: Vec<String>,
}

/// Lists CLI bridge providers, direct API providers, and any custom providers configured in Vouy.
pub fn available_providers() -> Vec<FlockProviderInfo> {
    let (_, configured) = crate::config::providers();
    let keys = crate::config::keys();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    // 1. CLI bridge providers
    let cli_specs: [(&str, &str, &str, Vec<String>); 3] = [
        (
            CLAUDE_PROVIDER,
            "Claude Code",
            CLAUDE_DEFAULT_MODEL,
            crate::cli_bridge::claude_models()
                .into_iter()
                .map(|(id, _)| id)
                .collect(),
        ),
        (
            AGY_PROVIDER,
            "Antigravity",
            "gemini-2.5-pro",
            vec![
                "gemini-2.5-pro".to_string(),
                "gemini-2.5-flash".to_string(),
                "claude-sonnet-4-5".to_string(),
            ],
        ),
        (
            OPENCODE_PROVIDER,
            "OpenCode",
            "anthropic/claude-sonnet-4-5",
            vec![
                "anthropic/claude-sonnet-4-5".to_string(),
                "openai/gpt-4.1".to_string(),
            ],
        ),
    ];

    for (id, label, default_model, models) in cli_specs {
        seen.insert(id.to_string());
        let connected = crate::cli_bridge::base_url_for(id).is_some()
            || configured.iter().any(|p| p.name == id && p.connected);
        out.push(FlockProviderInfo {
            id: id.to_string(),
            label: label.to_string(),
            is_cli: true,
            connected,
            default_model: default_model.to_string(),
            models,
        });
    }

    // 2. Direct API providers
    let api_specs: [(&str, &str, &str, &[&str]); 4] = [
        (
            "anthropic",
            "Anthropic",
            "claude-sonnet-4-5",
            &["claude-opus-4-5", "claude-sonnet-4-5", "claude-haiku-4-5"],
        ),
        (
            "openai",
            "OpenAI",
            "gpt-4.1",
            &["gpt-4.1", "gpt-4.1-mini", "o3", "o4-mini"],
        ),
        (
            "gemini",
            "Gemini",
            "gemini-2.5-pro",
            &["gemini-2.5-pro", "gemini-2.5-flash"],
        ),
        (
            "openrouter",
            "OpenRouter",
            "anthropic/claude-sonnet-4.5",
            &[
                "anthropic/claude-sonnet-4.5",
                "openai/gpt-4.1",
                "google/gemini-2.5-pro",
            ],
        ),
    ];

    for (id, label, default_model, fallback_models) in api_specs {
        seen.insert(id.to_string());
        let cfg = configured.iter().find(|p| p.name == id);
        let connected = cfg.is_some_and(|p| p.connected) || keys.contains_key(id);
        let models = cfg
            .filter(|p| !p.models.is_empty())
            .map(|p| p.models.clone())
            .unwrap_or_else(|| fallback_models.iter().map(|s| (*s).to_string()).collect());
        let def_model = cfg
            .and_then(|p| p.model.clone())
            .unwrap_or_else(|| default_model.to_string());
        out.push(FlockProviderInfo {
            id: id.to_string(),
            label: label.to_string(),
            is_cli: false,
            connected,
            default_model: def_model,
            models,
        });
    }

    // 3. Any additional configured custom providers
    for p in configured {
        if seen.contains(&p.name) || p.name == "apple" {
            continue;
        }
        seen.insert(p.name.clone());
        let def_model = p
            .model
            .clone()
            .or_else(|| p.models.first().cloned())
            .unwrap_or_else(|| "default".to_string());
        out.push(FlockProviderInfo {
            id: p.name,
            label: p.label,
            is_cli: false,
            connected: p.connected,
            default_model: def_model,
            models: p.models,
        });
    }

    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockMember {
    pub id: String,
    pub name: String,
    pub role: FlockRole,
    pub provider: String,
    pub model: String,
    pub character_idx: usize,
    pub state: FlockState,
    pub brief: String,
    pub tokens_used: u64,
    pub last_seq: u64,
    pub current_task: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockPost {
    pub seq: u64,
    pub from_id: String,
    pub from_name: String,
    pub mentions: Vec<String>,
    pub text: String,
    pub is_done: bool,
    pub timestamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockThread {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub member_ids: Vec<String>,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlockSession {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub status: FlockStatus,
    pub members: Vec<FlockMember>,
    pub board: Vec<FlockPost>,
    pub threads: Vec<FlockThread>,
    pub total_tokens: u64,
    pub created_at: String,
    pub chat_session_id: Option<String>,
}

/// Splits a chat model selector value (`"provider/model"`) into `(provider, model)`.
pub fn parse_chat_model(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    let (provider, model) = trimmed.split_once('/')?;
    let p = provider.trim();
    let m = model.trim();
    if p.is_empty() || m.is_empty() {
        return None;
    }
    Some((p.to_string(), m.to_string()))
}

/// Syncs coordinator/orchestrator (Team Lead) members to the active chat's selected model
/// when they are not currently running a turn.
pub fn sync_lead_model(session: &mut FlockSession, provider: &str, model: &str) -> bool {
    let p = provider.trim();
    let m = model.trim();
    if p.is_empty() || m.is_empty() {
        return false;
    }
    let mut changed = false;
    for member in &mut session.members {
        if matches!(member.role, FlockRole::Coordinator | FlockRole::Orchestrator)
            && member.state != FlockState::Working
            && (member.provider != p || member.model != m)
        {
            member.provider = p.to_string();
            member.model = m.to_string();
            changed = true;
        }
    }
    changed
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnOutcome {
    pub member_id: String,
    pub post: FlockPost,
    pub tokens_used: u64,
    pub next_member_ids: Vec<String>,
}

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_id(prefix: &str) -> String {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{ts:x}-{seq}")
}

fn now_timestamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn slugify(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if (c == '-' || c == '_' || c.is_whitespace())
            && !out.is_empty()
            && !out.ends_with('-')
        {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "agent".to_string()
    } else {
        trimmed.chars().take(24).collect()
    }
}

fn clip(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => format!("{}...", &s[..idx]),
        None => s.to_string(),
    }
}

/// Parses unique lowercase `@mentions` from a board post (ignoring emails like `a@b.com`).
pub fn parse_mentions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let valid_before = i == 0
                || !bytes[i - 1].is_ascii_alphanumeric()
                    && !matches!(bytes[i - 1], b'_' | b'.' | b'-');
            if valid_before {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'-' | b'_'))
                {
                    end += 1;
                }
                if end > start {
                    let mention = text[start..end].to_ascii_lowercase();
                    if !out.contains(&mention) {
                        out.push(mention);
                    }
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// Returns true if a board post contains a `[done]` completion marker (case-insensitive).
pub fn is_done_post(text: &str) -> bool {
    text.to_ascii_lowercase().contains("[done]")
}

fn post_mentions_member(post: &FlockPost, member: &FlockMember) -> bool {
    let id_low = member.id.to_ascii_lowercase();
    let name_low = member.name.to_ascii_lowercase();
    let slug_low = slugify(&member.name);
    post.mentions
        .iter()
        .any(|m| m == "all" || m == &id_low || m == &name_low || m == &slug_low)
}

/// Returns unread posts (`seq > member.last_seq`) that mention this member or `@all`
/// (excluding the member's own posts).
pub fn unread_posts_for<'a>(session: &'a FlockSession, member: &FlockMember) -> Vec<&'a FlockPost> {
    let mut matched: Vec<&FlockPost> = session
        .board
        .iter()
        .filter(|p| {
            p.seq > member.last_seq && p.from_id != member.id && post_mentions_member(p, member)
        })
        .collect();
    if matched.len() > MAX_UNREAD_POSTS {
        let drop_n = matched.len() - MAX_UNREAD_POSTS;
        matched.drain(..drop_n);
    }
    matched
}

/// Builds a lean, low-token prompt containing only the Flock goal, this member's brief,
/// peer roster handles, and unread board `#seq` posts mentioning this member or `@all`.
pub fn build_worker_prompt(session: &FlockSession, member: &FlockMember) -> String {
    let peers: Vec<String> = session
        .members
        .iter()
        .filter(|m| m.id != member.id)
        .map(|m| format!("@{} ({})", m.id, m.role.label()))
        .collect();

    let unread = unread_posts_for(session, member);
    let mut board_slice = String::new();
    if unread.is_empty() {
        board_slice.push_str("(no unread mentions)\n");
    } else {
        for post in unread {
            let done_tag = if post.is_done { " [done]" } else { "" };
            board_slice.push_str(&format!(
                "#{} @{}{}: {}\n",
                post.seq,
                post.from_id,
                done_tag,
                clip(post.text.trim(), POST_CLIP)
            ));
        }
    }

    format!(
        "You are @{id} ({name}, {role}) in a low-token Flock.\n\
         Goal: {goal}\n\
         Brief: {brief}\n\
         Peers: {peers}\n\
         Unread board posts:\n\
         {board}\
         Rules: Keep replies concise. Reference earlier posts by #seq. \
         Tag only the next peer with @handle (or @all for everyone). \
         Include [done] when your part is complete.",
        id = member.id,
        name = member.name,
        role = member.role.label(),
        goal = clip(session.goal.trim(), 600),
        brief = clip(member.brief.trim(), 400),
        peers = if peers.is_empty() {
            "none".to_string()
        } else {
            peers.join(", ")
        },
        board = board_slice,
    )
}

fn title_from_goal(goal: &str) -> String {
    let clean: String = goal.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        "New Flock".to_string()
    } else {
        clip(&clean, 64)
    }
}

/// Creates a smart default Flock with 1 Coordinator, 2 specialized Workers, and 1 Verifier,
/// each assigned a distinct cute character index (`0..20`).
pub fn create_flock(goal: &str, default_provider: &str, default_model: &str) -> FlockSession {
    let provider = if default_provider.trim().is_empty() {
        CLAUDE_PROVIDER.to_string()
    } else {
        default_provider.trim().to_string()
    };
    let model = if default_model.trim().is_empty() {
        FlockProvider::from_str(&provider).default_model()
    } else {
        default_model.trim().to_string()
    };
    let clean_goal = goal.trim().to_string();
    let title = title_from_goal(&clean_goal);

    let members = vec![
        FlockMember {
            id: "coordinator".to_string(),
            name: "Team Lead".to_string(),
            role: FlockRole::Coordinator,
            provider: provider.clone(),
            model: model.clone(),
            character_idx: 0,
            state: FlockState::Waiting,
            brief: "Break the goal into crisp parallel slices, assign @builder and @scout, and synthesize the final answer.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: "Planning slices".to_string(),
        },
        FlockMember {
            id: "scout".to_string(),
            name: "Scout".to_string(),
            role: FlockRole::Worker,
            provider: provider.clone(),
            model: model.clone(),
            character_idx: 1,
            state: FlockState::Waiting,
            brief: "Inspect relevant files, APIs, and constraints; post concise findings and hand off to @builder.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: String::new(),
        },
        FlockMember {
            id: "builder".to_string(),
            name: "Builder".to_string(),
            role: FlockRole::Worker,
            provider: provider.clone(),
            model: model.clone(),
            character_idx: 2,
            state: FlockState::Waiting,
            brief: "Implement the requested changes cleanly and hand off to @verifier when ready.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: String::new(),
        },
        FlockMember {
            id: "verifier".to_string(),
            name: "Verifier".to_string(),
            role: FlockRole::Verifier,
            provider,
            model,
            character_idx: 4,
            state: FlockState::Waiting,
            brief: "Run targeted checks, verify edge cases, and report @coordinator [done] or concrete defects.".to_string(),
            tokens_used: 0,
            last_seq: 0,
            current_task: String::new(),
        },
    ];

    let threads = vec![
        FlockThread {
            id: next_id("thread"),
            title: "Plan & Research".to_string(),
            goal: "Map files, interfaces, and task slices".to_string(),
            member_ids: vec!["coordinator".to_string(), "scout".to_string()],
            done: false,
        },
        FlockThread {
            id: next_id("thread"),
            title: "Build & Verify".to_string(),
            goal: "Implement changes and validate with tests".to_string(),
            member_ids: vec!["builder".to_string(), "verifier".to_string()],
            done: false,
        },
    ];

    let mut session = FlockSession {
        id: next_id("flock"),
        title,
        goal: clean_goal.clone(),
        status: if clean_goal.is_empty() {
            FlockStatus::Idle
        } else {
            FlockStatus::Running
        },
        members,
        board: Vec::new(),
        threads,
        total_tokens: 0,
        created_at: now_timestamp(),
        chat_session_id: None,
    };

    if !clean_goal.is_empty() {
        post_message(
            &mut session,
            "user",
            "You",
            &format!("@coordinator {clean_goal}"),
        );
    }

    session
}

/// Adds a new member to the Flock with a unique ID and distinct character index.
pub fn add_member(
    session: &mut FlockSession,
    name: &str,
    role: FlockRole,
    provider: &str,
    model: &str,
    brief: &str,
) -> FlockMember {
    let base_id = slugify(name);
    let mut id = base_id.clone();
    let mut suffix = 2usize;
    while session.members.iter().any(|m| m.id == id) {
        id = format!("{base_id}-{suffix}");
        suffix += 1;
    }

    let used_chars: HashSet<usize> = session.members.iter().map(|m| m.character_idx).collect();
    let character_idx = (0..CHARACTER_LOOKS.len())
        .find(|idx| !used_chars.contains(idx))
        .unwrap_or(session.members.len() % CHARACTER_LOOKS.len());

    let prov = if provider.trim().is_empty() {
        CLAUDE_PROVIDER.to_string()
    } else {
        provider.trim().to_string()
    };
    let mdl = if model.trim().is_empty() {
        FlockProvider::from_str(&prov).default_model()
    } else {
        model.trim().to_string()
    };

    let member = FlockMember {
        id,
        name: if name.trim().is_empty() {
            role.label().to_string()
        } else {
            name.trim().to_string()
        },
        role,
        provider: prov,
        model: mdl,
        character_idx,
        state: FlockState::Waiting,
        brief: brief.trim().to_string(),
        tokens_used: 0,
        last_seq: session.board.last().map(|p| p.seq).unwrap_or(0),
        current_task: String::new(),
    };
    session.members.push(member.clone());
    member
}

/// Removes a member by ID and strips them from work threads.
pub fn remove_member(session: &mut FlockSession, member_id: &str) -> bool {
    let before = session.members.len();
    session.members.retain(|m| m.id != member_id);
    if session.members.len() == before {
        return false;
    }
    for thread in &mut session.threads {
        thread.member_ids.retain(|id| id != member_id);
    }
    true
}

/// Switches a member's provider and model in place, keeping its history and board cursor.
pub fn set_member_model(
    session: &mut FlockSession,
    member_id: &str,
    provider: &str,
    model: &str,
) -> bool {
    let Some(member) = session.members.iter_mut().find(|m| m.id == member_id) else {
        return false;
    };
    let prov = provider.trim();
    if !prov.is_empty() {
        member.provider = prov.to_string();
    }
    let mdl = model.trim();
    member.model = if mdl.is_empty() {
        FlockProvider::from_str(&member.provider).default_model()
    } else {
        mdl.to_string()
    };
    true
}

/// Appends a post to the shared message board with parsed `@mentions` and `[done]` detection.
pub fn post_message(
    session: &mut FlockSession,
    from_id: &str,
    from_name: &str,
    text: &str,
) -> FlockPost {
    let seq = session.board.last().map(|p| p.seq + 1).unwrap_or(1);
    let mentions = parse_mentions(text);
    let is_done = is_done_post(text);
    let post = FlockPost {
        seq,
        from_id: from_id.to_string(),
        from_name: from_name.to_string(),
        mentions,
        text: text.trim().to_string(),
        is_done,
        timestamp: now_timestamp(),
    };
    session.board.push(post.clone());

    if is_done {
        if let Some(m) = session.members.iter_mut().find(|m| m.id == from_id) {
            m.state = FlockState::Done;
            m.current_task.clear();
        }
        // Mark any thread whose members are all Done as complete.
        for thread in &mut session.threads {
            if !thread.member_ids.is_empty()
                && thread.member_ids.iter().all(|id| {
                    session
                        .members
                        .iter()
                        .find(|m| m.id == *id)
                        .is_some_and(|m| m.state == FlockState::Done)
                })
            {
                thread.done = true;
            }
        }
    }

    post
}

pub fn pause(session: &mut FlockSession) {
    session.status = FlockStatus::Paused;
    for m in &mut session.members {
        if m.state == FlockState::Working {
            m.state = FlockState::Waiting;
        }
    }
}

pub fn resume(session: &mut FlockSession) {
    session.status = FlockStatus::Running;
    for m in &mut session.members {
        if m.state == FlockState::Stopped {
            m.state = FlockState::Waiting;
        }
    }
}

pub fn stop(session: &mut FlockSession) {
    session.status = FlockStatus::Stopped;
    for m in &mut session.members {
        if matches!(m.state, FlockState::Working | FlockState::Waiting) {
            m.state = FlockState::Stopped;
            m.current_task.clear();
        }
    }
}

/// Returns member IDs that have unread mentions and are eligible to run a turn.
pub fn next_pending_members(session: &FlockSession) -> Vec<String> {
    if matches!(session.status, FlockStatus::Paused | FlockStatus::Stopped) {
        return Vec::new();
    }
    session
        .members
        .iter()
        .filter(|m| {
            !matches!(m.state, FlockState::Working | FlockState::Stopped)
                && !unread_posts_for(session, m).is_empty()
        })
        .map(|m| m.id.clone())
        .collect()
}

// ---------------------------------------------------------------------------
// JSON Serialization & Persistence (`~/.vouy/flocks.json` via write_private)
// ---------------------------------------------------------------------------

fn flocks_path() -> PathBuf {
    crate::config::dir().join("flocks.json")
}

fn member_to_value(m: &FlockMember) -> Value {
    json!({
        "id": m.id,
        "name": m.name,
        "role": m.role.as_str(),
        "provider": m.provider,
        "model": m.model,
        "character_idx": m.character_idx % CHARACTER_LOOKS.len(),
        "state": m.state.as_str(),
        "brief": m.brief,
        "tokens_used": m.tokens_used,
        "last_seq": m.last_seq,
        "current_task": m.current_task,
    })
}

fn member_from_value(v: &Value) -> Option<FlockMember> {
    let id = v["id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    Some(FlockMember {
        id: id.to_string(),
        name: v["name"].as_str().unwrap_or(id).to_string(),
        role: FlockRole::from_str(v["role"].as_str().unwrap_or("worker")),
        provider: v["provider"].as_str().unwrap_or(CLAUDE_PROVIDER).to_string(),
        model: v["model"].as_str().unwrap_or(CLAUDE_DEFAULT_MODEL).to_string(),
        character_idx: (v["character_idx"].as_u64().unwrap_or(0) as usize) % CHARACTER_LOOKS.len(),
        state: FlockState::from_str(v["state"].as_str().unwrap_or("waiting")),
        brief: v["brief"].as_str().unwrap_or("").to_string(),
        tokens_used: v["tokens_used"].as_u64().unwrap_or(0),
        last_seq: v["last_seq"].as_u64().unwrap_or(0),
        current_task: v["current_task"].as_str().unwrap_or("").to_string(),
    })
}

fn post_to_value(p: &FlockPost) -> Value {
    json!({
        "seq": p.seq,
        "from_id": p.from_id,
        "from_name": p.from_name,
        "mentions": p.mentions,
        "text": p.text,
        "is_done": p.is_done,
        "timestamp": p.timestamp,
    })
}

fn post_from_value(v: &Value) -> Option<FlockPost> {
    let seq = v["seq"].as_u64()?;
    let text = v["text"].as_str().unwrap_or("").to_string();
    let mentions = v["mentions"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_else(|| parse_mentions(&text));
    Some(FlockPost {
        seq,
        from_id: v["from_id"].as_str().unwrap_or("user").to_string(),
        from_name: v["from_name"].as_str().unwrap_or("You").to_string(),
        mentions,
        is_done: v["is_done"].as_bool().unwrap_or_else(|| is_done_post(&text)),
        text,
        timestamp: v["timestamp"].as_str().unwrap_or("").to_string(),
    })
}

fn thread_to_value(t: &FlockThread) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "goal": t.goal,
        "member_ids": t.member_ids,
        "done": t.done,
    })
}

fn thread_from_value(v: &Value) -> Option<FlockThread> {
    let id = v["id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    Some(FlockThread {
        id: id.to_string(),
        title: v["title"].as_str().unwrap_or("Thread").to_string(),
        goal: v["goal"].as_str().unwrap_or("").to_string(),
        member_ids: v["member_ids"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        done: v["done"].as_bool().unwrap_or(false),
    })
}

pub fn session_to_value(s: &FlockSession) -> Value {
    json!({
        "id": s.id,
        "title": s.title,
        "goal": s.goal,
        "status": s.status.as_str(),
        "members": s.members.iter().map(member_to_value).collect::<Vec<_>>(),
        "board": s.board.iter().map(post_to_value).collect::<Vec<_>>(),
        "threads": s.threads.iter().map(thread_to_value).collect::<Vec<_>>(),
        "total_tokens": s.total_tokens,
        "created_at": s.created_at,
        "chat_session_id": s.chat_session_id,
    })
}

pub fn session_from_value(v: &Value) -> Option<FlockSession> {
    let id = v["id"].as_str()?.trim();
    if id.is_empty() {
        return None;
    }
    Some(FlockSession {
        id: id.to_string(),
        title: v["title"].as_str().unwrap_or("Flock").to_string(),
        goal: v["goal"].as_str().unwrap_or("").to_string(),
        status: FlockStatus::from_str(v["status"].as_str().unwrap_or("idle")),
        members: v["members"]
            .as_array()
            .map(|a| a.iter().filter_map(member_from_value).collect())
            .unwrap_or_default(),
        board: v["board"]
            .as_array()
            .map(|a| a.iter().filter_map(post_from_value).collect())
            .unwrap_or_default(),
        threads: v["threads"]
            .as_array()
            .map(|a| a.iter().filter_map(thread_from_value).collect())
            .unwrap_or_default(),
        total_tokens: v["total_tokens"].as_u64().unwrap_or(0),
        created_at: v["created_at"].as_str().unwrap_or("").to_string(),
        chat_session_id: v["chat_session_id"].as_str().map(str::to_string),
    })
}

pub fn save_to(path: &Path, sessions: &[FlockSession]) -> Result<(), String> {
    let payload = json!({
        "version": 1,
        "sessions": sessions.iter().map(session_to_value).collect::<Vec<_>>(),
    });
    crate::config::write_private(path, &payload)
}

pub fn load_from(path: &Path) -> Vec<FlockSession> {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    val["sessions"]
        .as_array()
        .or_else(|| val.as_array())
        .map(|arr| arr.iter().filter_map(session_from_value).collect())
        .unwrap_or_default()
}

pub fn save(sessions: &[FlockSession]) -> Result<(), String> {
    save_to(&flocks_path(), sessions)
}

pub fn load() -> Vec<FlockSession> {
    load_from(&flocks_path())
}

// ---------------------------------------------------------------------------
// Live Multi-Provider / Multi-CLI Turn Execution
// ---------------------------------------------------------------------------

enum Endpoint {
    OpenAiCompat {
        url: String,
        api_key: Option<String>,
        is_local: bool,
    },
    Anthropic {
        url: String,
        api_key: String,
    },
    Gemini {
        url: String,
        api_key: String,
    },
}

fn resolve_endpoint(provider: &str, model: &str) -> Result<Endpoint, String> {
    let kind = FlockProvider::from_str(provider);

    // 1. CLI bridge providers (Claude Code, Antigravity, OpenCode)
    if kind.is_cli() {
        let cli_id = kind.as_str();
        if crate::cli_bridge::base_url_for(cli_id).is_none() {
            crate::cli_bridge::start();
        }
        let base = crate::cli_bridge::base_url_for(cli_id)
            .ok_or_else(|| format!("CLI bridge for {} is not running.", kind.label()))?;
        return Ok(Endpoint::OpenAiCompat {
            url: format!("{}/chat/completions", base.trim_end_matches('/')),
            api_key: None,
            is_local: true,
        });
    }

    // 2. Check user's saved provider settings & keys
    let settings = std::fs::read_to_string(crate::config::dir().join("settings.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or(Value::Null);
    let keys = crate::config::keys();
    let saved_prov = &settings["providers"][provider];
    let saved_key = keys
        .get(provider)
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            saved_prov["auth"]["env"]
                .as_str()
                .and_then(|e| std::env::var(e).ok())
        })
        .filter(|k| !k.trim().is_empty());

    if let Some(base_url) = saved_prov["base_url"]
        .as_str()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        let protocol = saved_prov["protocol"].as_str().unwrap_or("");
        let trimmed = base_url.trim_end_matches('/');
        if protocol == "anthropic-messages" || trimmed.contains("api.anthropic.com") {
            let api_key = saved_key
                .ok_or_else(|| format!("No API key configured for {}.", kind.label()))?;
            let url = if trimmed.ends_with("/messages") {
                trimmed.to_string()
            } else {
                format!("{trimmed}/messages")
            };
            return Ok(Endpoint::Anthropic { url, api_key });
        }
        let is_local = trimmed.contains("://127.0.0.1")
            || trimmed.contains("://localhost")
            || trimmed.contains("://[::1]");
        let url = if trimmed.ends_with("/chat/completions") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/chat/completions")
        };
        return Ok(Endpoint::OpenAiCompat {
            url,
            api_key: saved_key,
            is_local,
        });
    }

    // 3. Built-in defaults for direct API providers
    match kind {
        FlockProvider::Anthropic => {
            let api_key = saved_key
                .or_else(|| std::env::var("ANTHROPIC_API_KEY").ok())
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| "No API key configured for Anthropic.".to_string())?;
            Ok(Endpoint::Anthropic {
                url: "https://api.anthropic.com/v1/messages".to_string(),
                api_key,
            })
        }
        FlockProvider::OpenAi => {
            let api_key = saved_key
                .or_else(|| std::env::var("OPENAI_API_KEY").ok())
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| "No API key configured for OpenAI.".to_string())?;
            Ok(Endpoint::OpenAiCompat {
                url: "https://api.openai.com/v1/chat/completions".to_string(),
                api_key: Some(api_key),
                is_local: false,
            })
        }
        FlockProvider::OpenRouter => {
            let api_key = saved_key
                .or_else(|| std::env::var("OPENROUTER_API_KEY").ok())
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| "No API key configured for OpenRouter.".to_string())?;
            Ok(Endpoint::OpenAiCompat {
                url: "https://openrouter.ai/api/v1/chat/completions".to_string(),
                api_key: Some(api_key),
                is_local: false,
            })
        }
        FlockProvider::Gemini => {
            let api_key = saved_key
                .or_else(|| std::env::var("GEMINI_API_KEY").ok())
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| "No API key configured for Gemini.".to_string())?;
            let clean_model = model.strip_prefix("models/").unwrap_or(model);
            Ok(Endpoint::Gemini {
                url: format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{clean_model}:generateContent"
                ),
                api_key,
            })
        }
        _ => Err(format!(
            "Provider '{provider}' is not configured. Connect it in Settings -> Providers."
        )),
    }
}

fn curl_post(url: &str, headers: &str, body: &[u8], is_local: bool) -> Result<Vec<u8>, String> {
    let mut cmd = crate::engine::silent_cmd("curl");
    if is_local {
        cmd.args(["--noproxy", "*"]);
    } else {
        cmd.envs(crate::engine::proxy_env());
    }
    let body_file = crate::config::dir()
        .join("cache")
        .join(format!("flock-req-{}.json", next_id("body")));
    if let Some(parent) = body_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&body_file, body).map_err(|e| format!("Could not stage request body: {e}"))?;

    let body_arg = format!("@{}", body_file.display());
    let mut child = cmd
        .args([
            "-sS",
            "--max-time",
            "180",
            "-X",
            "POST",
            "-H",
            "@-",
            "--data-binary",
            &body_arg,
            url,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            let _ = std::fs::remove_file(&body_file);
            format!("Failed to launch curl: {e}")
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(headers.as_bytes());
    }
    let out = child.wait_with_output().map_err(|e| {
        let _ = std::fs::remove_file(&body_file);
        format!("HTTP request failed: {e}")
    })?;
    let _ = std::fs::remove_file(&body_file);

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "Provider request failed.".to_string()
        } else {
            err
        });
    }
    Ok(out.stdout)
}

/// Parses either a standard JSON completion response or an OpenAI-style SSE stream.
fn parse_completion_response(raw: &[u8]) -> Result<(String, u64), String> {
    let text = String::from_utf8_lossy(raw);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("Empty response from provider.".to_string());
    }

    // 1. Try direct JSON response
    if trimmed.starts_with('{') {
        let v: Value = serde_json::from_str(trimmed)
            .map_err(|e| format!("Invalid JSON from provider: {e}"))?;
        if let Some(err) = v["error"]["message"]
            .as_str()
            .or_else(|| v["error"].as_str())
        {
            return Err(err.to_string());
        }
        // OpenAI / CLI bridge format
        if let Some(content) = v["choices"][0]["message"]["content"].as_str() {
            let tokens = v["usage"]["total_tokens"]
                .as_u64()
                .or_else(|| {
                    Some(
                        v["usage"]["prompt_tokens"].as_u64().unwrap_or(0)
                            + v["usage"]["completion_tokens"].as_u64().unwrap_or(0),
                    )
                })
                .filter(|&t| t > 0)
                .unwrap_or_else(|| estimate_tokens(content));
            return Ok((content.trim().to_string(), tokens));
        }
        // Anthropic Messages format
        if let Some(blocks) = v["content"].as_array() {
            let reply = blocks
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let tokens = v["usage"]["input_tokens"].as_u64().unwrap_or(0)
                + v["usage"]["output_tokens"].as_u64().unwrap_or(0);
            let tokens = if tokens > 0 {
                tokens
            } else {
                estimate_tokens(&reply)
            };
            return Ok((reply.trim().to_string(), tokens));
        }
        // Gemini generateContent format
        if let Some(parts) = v["candidates"][0]["content"]["parts"].as_array() {
            let reply = parts
                .iter()
                .filter_map(|p| p["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let tokens = v["usageMetadata"]["totalTokenCount"]
                .as_u64()
                .filter(|&t| t > 0)
                .unwrap_or_else(|| estimate_tokens(&reply));
            return Ok((reply.trim().to_string(), tokens));
        }
        return Err("Unrecognized provider response format.".to_string());
    }

    // 2. Parse SSE stream (`data: {...}`)
    let mut assembled = String::new();
    let mut tokens = 0u64;
    for line in trimmed.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data.is_empty() || data == "[DONE]" {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(err) = v["error"]["message"].as_str() {
            return Err(err.to_string());
        }
        if let Some(delta) = v["choices"][0]["delta"]["content"].as_str() {
            assembled.push_str(delta);
        } else if let Some(full) = v["choices"][0]["message"]["content"].as_str() {
            assembled.push_str(full);
        }
        if let Some(total) = v["usage"]["total_tokens"].as_u64().filter(|&t| t > 0) {
            tokens = total;
        } else {
            let sum = v["usage"]["prompt_tokens"].as_u64().unwrap_or(0)
                + v["usage"]["completion_tokens"].as_u64().unwrap_or(0);
            if sum > 0 {
                tokens = sum;
            }
        }
    }
    if assembled.trim().is_empty() {
        return Err("Provider stream returned no text.".to_string());
    }
    if tokens == 0 {
        tokens = estimate_tokens(&assembled);
    }
    Ok((assembled.trim().to_string(), tokens))
}

fn estimate_tokens(text: &str) -> u64 {
    ((text.len() as u64) / 4).max(1)
}

fn invoke_provider(
    provider: &str,
    model: &str,
    prompt: &str,
    cwd: Option<&str>,
) -> Result<(String, u64), String> {
    let endpoint = resolve_endpoint(provider, model)?;
    let system_ctx = match cwd.filter(|c| !c.trim().is_empty()) {
        Some(dir) => format!("<vouy-turn-context>\ncurrent_directory: {dir}\n</vouy-turn-context>"),
        None => String::new(),
    };

    let (url, headers, body, is_local) = match endpoint {
        Endpoint::OpenAiCompat {
            url,
            api_key,
            is_local,
        } => {
            let mut msgs = Vec::new();
            if !system_ctx.is_empty() {
                msgs.push(json!({"role": "system", "content": system_ctx}));
            }
            msgs.push(json!({"role": "user", "content": prompt}));
            let payload = json!({
                "model": model,
                "messages": msgs,
                "stream": false,
            });
            let mut hdr = String::from("Content-Type: application/json\nAccept: application/json\n");
            if let Some(k) = api_key {
                hdr.push_str(&format!("Authorization: Bearer {k}\n"));
            }
            let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
            (url, hdr, bytes, is_local)
        }
        Endpoint::Anthropic { url, api_key } => {
            let payload = json!({
                "model": model,
                "max_tokens": 1024,
                "messages": [{"role": "user", "content": prompt}],
            });
            let hdr = format!(
                "Content-Type: application/json\nAccept: application/json\nx-api-key: {api_key}\nanthropic-version: 2023-06-01\n"
            );
            let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
            (url, hdr, bytes, false)
        }
        Endpoint::Gemini { url, api_key } => {
            let payload = json!({
                "contents": [{"parts": [{"text": prompt}]}],
            });
            let hdr = format!(
                "Content-Type: application/json\nAccept: application/json\nx-goog-api-key: {api_key}\n"
            );
            let bytes = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
            (url, hdr, bytes, false)
        }
    };

    let raw = curl_post(&url, &headers, &body, is_local)?;
    parse_completion_response(&raw)
}

/// Executes a single member's turn against its configured provider/CLI, posts the result
/// back to the shared board with real token counts, and returns the next mentioned members.
pub fn run_member_turn(
    session: &mut FlockSession,
    member_id: &str,
    cwd: Option<&str>,
) -> Result<TurnOutcome, String> {
    let member_snapshot = session
        .members
        .iter()
        .find(|m| m.id == member_id)
        .cloned()
        .ok_or_else(|| format!("Flock member '{member_id}' not found."))?;

    let prompt = build_worker_prompt(session, &member_snapshot);
    let prompt_tokens_est = estimate_tokens(&prompt);
    let latest_seq_before = session.board.last().map(|p| p.seq).unwrap_or(0);

    if let Some(m) = session.members.iter_mut().find(|m| m.id == member_id) {
        m.state = FlockState::Working;
        m.current_task = format!("Running on {}", provider_label(&m.provider));
    }
    session.status = FlockStatus::Running;

    let result = invoke_provider(
        &member_snapshot.provider,
        &member_snapshot.model,
        &prompt,
        cwd,
    );

    match result {
        Ok((reply, reported_tokens)) => {
            let tokens_used = reported_tokens.max(prompt_tokens_est);
            let post = post_message(
                session,
                &member_snapshot.id,
                &member_snapshot.name,
                &reply,
            );
            if let Some(m) = session.members.iter_mut().find(|m| m.id == member_id) {
                m.tokens_used = m.tokens_used.saturating_add(tokens_used);
                m.last_seq = post.seq.max(latest_seq_before);
                m.state = if post.is_done {
                    FlockState::Done
                } else {
                    FlockState::Waiting
                };
                m.current_task.clear();
            }
            session.total_tokens = session.total_tokens.saturating_add(tokens_used);

            let next_member_ids: Vec<String> = session
                .members
                .iter()
                .filter(|m| {
                    m.id != member_id
                        && !matches!(m.state, FlockState::Stopped)
                        && post_mentions_member(&post, m)
                })
                .map(|m| m.id.clone())
                .collect();

            if next_member_ids.is_empty()
                && session
                    .members
                    .iter()
                    .all(|m| matches!(m.state, FlockState::Done | FlockState::Stopped))
            {
                session.status = FlockStatus::Done;
            }

            Ok(TurnOutcome {
                member_id: member_id.to_string(),
                post,
                tokens_used,
                next_member_ids,
            })
        }
        Err(err) => {
            if let Some(m) = session.members.iter_mut().find(|m| m.id == member_id) {
                m.state = FlockState::Error;
                m.current_task = clip(&err, 80);
            }
            Err(err)
        }
    }
}

/// Dispatches `run_member_turn` on a background thread so the UI never blocks.
pub fn dispatch_flock_turn(
    mut session: FlockSession,
    member_id: String,
    cwd: Option<String>,
    on_done: impl FnOnce(Result<(FlockSession, TurnOutcome), (FlockSession, String)>) + Send + 'static,
) {
    std::thread::spawn(move || {
        match run_member_turn(&mut session, &member_id, cwd.as_deref()) {
            Ok(outcome) => on_done(Ok((session, outcome))),
            Err(err) => on_done(Err((session, err))),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mentions_and_ignores_emails() {
        assert_eq!(
            parse_mentions("@builder please check #2 and ask @Verifier, cc test@example.com"),
            vec!["builder", "verifier"]
        );
        assert_eq!(
            parse_mentions("@all [done] @all shipped"),
            vec!["all"]
        );
        assert!(parse_mentions("email me at dev@vouy.app").is_empty());
        assert!(is_done_post("@coordinator [done] finished tests"));
        assert!(is_done_post("All set [DONE]!"));
        assert!(!is_done_post("Still working on it"));
    }

    #[test]
    fn creates_default_flock_with_distinct_characters() {
        let s = create_flock("Build the auth flow", CLAUDE_PROVIDER, "sonnet");
        assert_eq!(s.members.len(), 4);
        assert_eq!(s.members[0].role, FlockRole::Coordinator);
        assert_eq!(s.members[1].role, FlockRole::Worker);
        assert_eq!(s.members[2].role, FlockRole::Worker);
        assert_eq!(s.members[3].role, FlockRole::Verifier);
        assert_eq!(s.status, FlockStatus::Running);
        assert_eq!(s.board.len(), 1);
        assert_eq!(s.board[0].mentions, vec!["coordinator"]);

        let unique_chars: HashSet<usize> = s.members.iter().map(|m| m.character_idx).collect();
        assert_eq!(unique_chars.len(), 4);
        for look in CHARACTER_LOOKS {
            assert!(crate::wardrobe::valid(look), "invalid look {look}");
        }
    }

    #[test]
    fn low_token_prompt_slices_only_unread_mentions() {
        let mut s = create_flock("Ship Flock", CLAUDE_PROVIDER, "sonnet");
        // #1 is @coordinator Ship Flock
        post_message(&mut s, "coordinator", "Coordinator", "@scout inspect cli_bridge.rs");
        post_message(&mut s, "scout", "Scout", "@builder found base_url_for in cli_bridge.rs");
        post_message(&mut s, "coordinator", "Coordinator", "@all keep replies under 3 lines");

        let builder = s.members.iter().find(|m| m.id == "builder").cloned().unwrap();
        let prompt = build_worker_prompt(&s, &builder);
        assert!(!prompt.contains("#1"), "should not include coordinator-only #1");
        assert!(!prompt.contains("#2"), "should not include scout-only #2");
        assert!(prompt.contains("#3 @scout"), "should include @builder post #3");
        assert!(prompt.contains("#4 @coordinator"), "should include @all post #4");

        // Advance builder's cursor past #3; now only #4 is unread.
        let builder_mut = s.members.iter_mut().find(|m| m.id == "builder").unwrap();
        builder_mut.last_seq = 3;
        let builder_after = builder_mut.clone();
        let prompt2 = build_worker_prompt(&s, &builder_after);
        assert!(!prompt2.contains("#3 @scout"));
        assert!(prompt2.contains("#4 @coordinator"));
    }

    #[test]
    fn member_add_switch_model_and_remove() {
        let mut s = create_flock("Test roster", CLAUDE_PROVIDER, "sonnet");
        let added = add_member(
            &mut s,
            "Designer",
            FlockRole::Orchestrator,
            AGY_PROVIDER,
            "gemini-2.5-pro",
            "Own visual hierarchy",
        );
        assert_eq!(added.id, "designer");
        assert_eq!(added.provider, AGY_PROVIDER);
        assert_eq!(s.members.len(), 5);

        assert!(set_member_model(&mut s, "designer", "openai", "gpt-4.1"));
        let updated = s.members.iter().find(|m| m.id == "designer").unwrap();
        assert_eq!(updated.provider, "openai");
        assert_eq!(updated.model, "gpt-4.1");

        assert!(remove_member(&mut s, "designer"));
        assert!(!remove_member(&mut s, "designer"));
        assert_eq!(s.members.len(), 4);
    }

    #[test]
    fn persistence_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("vouy-flock-test-{}.json", next_id("rt")));
        let mut s = create_flock("Persist me", OPENCODE_PROVIDER, "anthropic/claude-sonnet-4-5");
        post_message(&mut s, "coordinator", "Coordinator", "@verifier [done] ready");
        s.total_tokens = 1234;

        save_to(&tmp, std::slice::from_ref(&s)).expect("save_to failed");
        let loaded = load_from(&tmp);
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], s);
    }

    #[test]
    fn parse_chat_model_and_sync_lead() {
        assert_eq!(
            parse_chat_model("anthropic/claude-sonnet-4-5"),
            Some(("anthropic".to_string(), "claude-sonnet-4-5".to_string()))
        );
        assert_eq!(
            parse_chat_model("openrouter/anthropic/claude-sonnet-4.5"),
            Some(("openrouter".to_string(), "anthropic/claude-sonnet-4.5".to_string()))
        );
        assert_eq!(parse_chat_model("no-slash"), None);
        assert_eq!(parse_chat_model("/model"), None);
        assert_eq!(parse_chat_model("provider/"), None);

        let mut s = create_flock("Lead sync", "anthropic", "claude-sonnet-4-5");
        s.chat_session_id = Some("chat-123".to_string());
        assert_eq!(s.members[0].name, "Team Lead");
        assert!(sync_lead_model(&mut s, "antigravity", "gemini-2.5-pro"));
        assert_eq!(s.members[0].provider, "antigravity");
        assert_eq!(s.members[0].model, "gemini-2.5-pro");
        // Workers keep their original model
        assert_eq!(s.members[1].provider, "anthropic");

        // Working lead is not mutated mid-turn
        s.members[0].state = FlockState::Working;
        assert!(!sync_lead_model(&mut s, "openai", "gpt-4.1"));
        assert_eq!(s.members[0].provider, "antigravity");

        // Round-trip chat_session_id through JSON
        let val = session_to_value(&s);
        let back = session_from_value(&val).unwrap();
        assert_eq!(back.chat_session_id.as_deref(), Some("chat-123"));
        // Missing chat_session_id stays backward compatible
        let mut legacy = val;
        legacy.as_object_mut().unwrap().remove("chat_session_id");
        assert_eq!(session_from_value(&legacy).unwrap().chat_session_id, None);
    }

    #[test]
    fn parses_openai_anthropic_gemini_and_sse_responses() {
        let openai = br#"{"choices":[{"message":{"content":"@verifier [done] ok"}}],"usage":{"total_tokens":42}}"#;
        assert_eq!(
            parse_completion_response(openai).unwrap(),
            ("@verifier [done] ok".to_string(), 42)
        );

        let anthropic = br#"{"content":[{"type":"text","text":"@builder fix line 10"}],"usage":{"input_tokens":15,"output_tokens":10}}"#;
        assert_eq!(
            parse_completion_response(anthropic).unwrap(),
            ("@builder fix line 10".to_string(), 25)
        );

        let gemini = br#"{"candidates":[{"content":{"parts":[{"text":"@all ready"}]}}],"usageMetadata":{"totalTokenCount":33}}"#;
        assert_eq!(
            parse_completion_response(gemini).unwrap(),
            ("@all ready".to_string(), 33)
        );

        let sse = b"data: {\"choices\":[{\"delta\":{\"content\":\"@scout \"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"check\"}}],\"usage\":{\"total_tokens\":19}}\n\ndata: [DONE]\n";
        assert_eq!(
            parse_completion_response(sse).unwrap(),
            ("@scout check".to_string(), 19)
        );
    }
}
