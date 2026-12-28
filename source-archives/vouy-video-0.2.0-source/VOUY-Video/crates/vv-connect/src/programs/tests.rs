use super::*;
use crate::credentials::Store;
use crate::testing::folder;

struct Room {
    home: Home,
    who: Identities,
    start: Start,
}

impl Room {
    fn new(name: &str) -> Room {
        let dir = folder(name);
        let home = Home { system: System::Linux, ..Home::at(dir.join("home")) };
        std::fs::create_dir_all(&home.dir).unwrap();
        Room { home, who: Identities::open(&Store::open_with_key_file(dir.join("vouy"))), start: Start::of("/opt/My apps/vouy-video") }
    }

    fn put(&self, id: &str, text: &str) -> PathBuf {
        let file = (kind(id).unwrap().file)(&self.home).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, text).unwrap();
        file
    }

    fn connect(&self, id: &str) -> Result<Done> {
        apply(&plan(&self.home, id, &self.start, &self.who)?, &self.who)
    }

    fn disconnect(&self, id: &str) -> Result<Done> {
        apply(&plan_undo(&self.home, id, &self.who)?, &self.who)
    }

    fn link(&self, id: &str) -> Link {
        list(&self.home, &self.start, &self.who).into_iter().find(|p| p.id == id).unwrap().link
    }
}

fn text_of(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap()
}

fn beside(file: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(file.parent().unwrap()).unwrap().flatten().map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    all.sort();
    all
}

/// Settings as these programs leave them, with fields this app does not know, comments where the program allows them, and other servers.
const FILES: &[(&str, &str)] = &[
    (
        "claude-code",
        "{\n  \"numStartups\": 214,\n  \"theme\": \"dark\",\n  \"mcpServers\": {\n    \"github\": {\n      \"type\": \"http\",\n      \"url\": \"https://api.example.com/mcp/\",\n      \"headers\": {\n        \"Authorization\": \"Bearer ghp_0123456789abcdefghijklmnop\"\n      }\n    }\n  },\n  \"projects\": {\n    \"/home/me/film\": {\n      \"allowedTools\": [],\n      \"mcpServers\": {},\n      \"hasTrustDialogAccepted\": true\n    }\n  }\n}\n",
    ),
    ("claude-desktop", "{\n  \"globalShortcut\": \"Alt+Space\",\n  \"preferences\": { \"sidebarMode\": \"chat\", \"quickEntryDictationShortcut\": \"off\" }\n}"),
    (
        "codex",
        "# Codex\nmodel = \"gpt-5-codex\"\napproval_policy = \"on-request\" # ask me\n\n[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\n  \"-y\",\n  \"docs-mcp\", # pinned later\n]\n\n[projects.\"/home/me/film\"]\ntrust_level = \"trusted\"\n",
    ),
    ("cursor", "{\"mcpServers\":{\"linear\":{\"url\":\"https://mcp.example.com/sse\"}}}"),
    ("vscode", "{\r\n    \"mcpServers\": {\r\n        \"playwright\": {\r\n            \"type\": \"stdio\",\r\n            \"command\": \"npx\",\r\n            \"args\": [\"-y\", \"@playwright/mcp@latest\"],\r\n            \"tools\": [\"*\"]\r\n        }\r\n    }\r\n}\r\n"),
    ("gemini-cli", "{\n  \"security\": { \"auth\": { \"selectedType\": \"oauth-personal\" } },\n  // what I use for writing\n  \"model\": { \"name\": \"gemini-3-pro\" }\n}\n"),
    (
        "zed",
        "// Zed settings\n//\n// For information on how to configure Zed, see the documentation.\n{\n  \"telemetry\": {\n    \"metrics\": false,\n  },\n  \"context_servers\": {\n    /* off for now */\n    \"docs\": { \"command\": \"docs\", \"args\": [], \"env\": {}, \"enabled\": false, },\n  },\n  \"ui_font_size\": 16, // was 14\n}\n",
    ),
];

#[test]
fn each_program_is_connected_and_disconnected_without_a_trace() {
    let room = Room::new("programs-each");
    for (id, old) in FILES {
        let file = room.put(id, old);
        assert_eq!(room.link(id), Link::No, "{id}");
        let change = plan(&room.home, id, &room.start, &room.who).unwrap();
        assert_eq!(text_of(&file), *old, "{id}: a plan writes nothing");
        assert!(room.who.list().is_empty(), "{id}: a plan makes no key");
        assert!(!change.lines.is_empty() && change.lines.iter().any(|l| l.text.contains("/opt/My apps/vouy-video")), "{id}: {:?}", change.lines);
        assert!(change.lines.iter().any(|l| l.text.contains(KEY_VARIABLE) && l.text.contains(KEY_TO_COME)), "{id}: {:?}", change.lines);
        assert!(!format!("{change:?}").contains("ghp_0123456789"), "{id}: the change shows a key of the person");

        let done = apply(&change, &room.who).unwrap();
        let agent = done.agent.clone().unwrap();
        assert_eq!(agent.name, kind(id).unwrap().name);
        let kept = done.kept.unwrap();
        assert_eq!((text_of(&kept).as_str(), kept.parent()), (*old, file.parent()), "{id}");
        let new = text_of(&file);
        let (command, key) = kind(id).unwrap().entry(&new).unwrap().unwrap();
        assert_eq!((command.as_str(), room.who.check(&key)), ("/opt/My apps/vouy-video", Some(agent.clone())), "{id}");
        assert_eq!(room.link(id), Link::Yes { agent: agent.clone() });
        // Every line of the old file is still there, in its order.
        let mut lines = new.lines();
        for line in old.lines().filter(|_| old.contains('\n')) {
            assert!(lines.any(|l| l == line), "{id}: {line:?} is gone from\n{new}");
        }
        let again = plan(&room.home, id, &room.start, &room.who).unwrap();
        assert!(again.lines.is_empty(), "{id}: {:?}", again.lines);
        assert_eq!(apply(&again, &room.who).unwrap().agent, Some(agent.clone()));
        assert_eq!(text_of(&file), new);

        let undo = plan_undo(&room.home, id, &room.who).unwrap();
        assert!(undo.lines.iter().all(|l| l.mark == Mark::Removed || *id == "cursor") && !format!("{:?}", undo.lines).contains(&key[4..]), "{id}: {:?}", undo.lines);
        assert_eq!(apply(&undo, &room.who).unwrap().agent, Some(agent));
        assert_eq!(text_of(&file), *old, "{id}");
        assert!(room.who.check(&key).is_none() && room.who.list().is_empty(), "{id}: the key still works");
        assert!(!beside(&file).iter().any(|n| n.contains("before-") || n.ends_with(".part")), "{id}: {:?}", beside(&file));
        assert!(room.disconnect(id).unwrap_err().to_string().contains("is not connected"));
    }
}

#[test]
fn the_entry_has_the_form_each_program_documents() {
    let room = Room::new("programs-form");
    for (id, _) in FILES.iter().filter(|(id, _)| *id != "codex") {
        room.connect(id).unwrap();
        let file = (kind(id).unwrap().file)(&room.home).unwrap();
        let value: Value = serde_json::from_str(&text_of(&file)).unwrap();
        let entry = &value[kind(id).unwrap().list()][SERVER];
        assert_eq!((&entry["command"], &entry["args"]), (&json!("/opt/My apps/vouy-video"), &json!(["mcp"])), "{id}");
        assert!(entry["env"][KEY_VARIABLE].as_str().unwrap().starts_with(KEY_PREFIX), "{id}");
        assert_eq!(entry["type"] == "stdio", ["claude-code", "cursor", "vscode"].contains(id), "{id}");
    }
    let file = |id: &str| (kind(id).unwrap().file)(&room.home).unwrap().strip_prefix(&room.home.dir).unwrap().to_path_buf();
    assert_eq!(file("claude-code"), Path::new(".claude.json"));
    assert_eq!(file("claude-desktop"), Path::new(".config/Claude/claude_desktop_config.json"));
    assert_eq!(file("codex"), Path::new(".codex/config.toml"));
    assert_eq!(file("cursor"), Path::new(".cursor/mcp.json"));
    assert_eq!(file("vscode"), Path::new(".copilot/mcp-config.json"));
    assert_eq!(file("gemini-cli"), Path::new(".gemini/settings.json"));
    assert_eq!(file("zed"), Path::new(".config/zed/settings.json"));
    let shown = text_of(&room.home.dir.join(".copilot/mcp-config.json"));
    assert!(shown.starts_with("{\n  \"mcpServers\": {\n    \"vouy-video\": {\n      \"type\": \"stdio\",\n      \"command\": \"/opt/My apps/vouy-video\",\n      \"args\": [\"mcp\"],\n      \"tools\": [\"*\"],\n      \"env\": {\n"), "{shown}");
    // The places on other systems.
    let mac = Home { system: System::Mac, ..room.home.clone() };
    let windows = Home { system: System::Windows, places: BTreeMap::from([("APPDATA".into(), PathBuf::from("/roaming"))]), ..room.home.clone() };
    let at = |id: &str, home: &Home| (kind(id).unwrap().file)(home).unwrap();
    assert_eq!(at("claude-desktop", &mac), room.home.dir.join("Library/Application Support/Claude/claude_desktop_config.json"));
    assert_eq!(at("claude-desktop", &windows), Path::new("/roaming/Claude/claude_desktop_config.json"));
    assert_eq!(at("zed", &mac), room.home.dir.join(".config/zed/settings.json"));
    assert_eq!(at("zed", &windows), Path::new("/roaming/Zed/settings.json"));
    let moved = Home { places: BTreeMap::from([("CODEX_HOME".into(), PathBuf::from("/c")), ("COPILOT_HOME".into(), PathBuf::from("/p")), ("XDG_CONFIG_HOME".into(), PathBuf::from("/x"))]), ..room.home.clone() };
    assert_eq!((at("codex", &moved), at("vscode", &moved)), (PathBuf::from("/c/config.toml"), PathBuf::from("/p/mcp-config.json")));
    assert_eq!(at("claude-desktop", &moved), Path::new("/x/Claude/claude_desktop_config.json"));
}

#[test]
fn a_program_without_a_file_gets_one_that_goes_away_again() {
    let room = Room::new("programs-new");
    let all = list(&room.home, &room.start, &room.who);
    assert!(all.iter().all(|p| !p.found && p.link == Link::No), "nothing is here yet");
    std::fs::create_dir_all(room.home.dir.join(".cursor")).unwrap();
    let change = plan(&room.home, "Cursor", &room.start, &room.who).unwrap();
    assert!(change.whole_file && !change.notes.iter().any(|n| n.contains("not found")));
    let done = apply(&change, &room.who).unwrap();
    assert_eq!(done.kept, None);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&done.file).unwrap().permissions().mode() & 0o777, 0o600, "the file holds a key");
    }
    assert!(list(&room.home, &room.start, &room.who).iter().any(|p| p.id == "cursor" && p.found));
    let undo = plan_undo(&room.home, "cursor", &room.who).unwrap();
    assert!(undo.whole_file);
    apply(&undo, &room.who).unwrap();
    assert!(!done.file.exists());
    assert!(plan(&room.home, "zed", &room.start, &room.who).unwrap().notes.iter().any(|n| n.contains("Zed was not found")));
}

#[test]
fn what_the_person_changed_since_then_stays() {
    let room = Room::new("programs-later");
    for (id, old) in FILES {
        let file = room.put(id, old);
        room.connect(id).unwrap();
        // The program itself writes to its file too.
        let (from, to) = match *id {
            "claude-code" => ("\"numStartups\": 214", "\"numStartups\": 215"),
            "claude-desktop" => ("Alt+Space", "Alt+S"),
            "codex" => ("on-request", "never"),
            "cursor" => ("/sse", "/mcp"),
            "vscode" => ("@latest", "@1.2"),
            "gemini-cli" => ("gemini-3-pro", "gemini-4"),
            _ => ("was 14", "was 13"),
        };
        std::fs::write(&file, text_of(&file).replace(from, to)).unwrap();
        let done = room.disconnect(id).unwrap();
        let left = text_of(&file);
        assert!(!left.contains(SERVER) && !left.contains(KEY_PREFIX), "{id}: {left}");
        let wanted = old.replace(from, to);
        match *id {
            // The list that was made for the entry stays, empty.
            "claude-desktop" | "gemini-cli" => assert_eq!(left.replacen("\n  \"mcpServers\": {},", "", 1), wanted, "{id}"),
            _ => assert_eq!(left, wanted, "{id}"),
        }
        assert!(text_of(&done.kept.unwrap()).contains(SERVER), "{id}: the file from before is kept");
        assert!(room.who.list().is_empty());
    }
}

#[test]
fn a_file_that_cannot_be_changed_safely_is_left_alone() {
    let room = Room::new("programs-broken");
    for (id, text, part) in [
        ("claude-code", "{\n  \"numStartups\": 3,\n  \"mcpServers\": {\n}\n", "mistake in line 5"),
        ("gemini-cli", "{\n  \"mcpServers\": [\"x\"]\n}\n", "without a risk"),
        ("codex", "mcp_servers = { docs = { command = \"x\" } }\n", "without a risk"),
        ("codex", "model = \"x\n", "mistake in line 1"),
    ] {
        let file = room.put(id, text);
        let error = plan(&room.home, id, &room.start, &room.who).unwrap_err().to_string();
        assert!(error.contains(part) && error.contains("Nothing was changed."), "{id}: {error}");
        assert!(matches!(room.link(id), Link::Blocked { .. }));
        assert_eq!((text_of(&file).as_str(), beside(&file).len()), (text, beside(&file).iter().filter(|n| !n.contains("before")).count()));
    }
    // Changed between the look and the yes.
    let file = room.put("zed", FILES[6].1);
    let change = plan(&room.home, "zed", &room.start, &room.who).unwrap();
    std::fs::write(&file, "{}").unwrap();
    assert!(apply(&change, &room.who).unwrap_err().to_string().contains("changed in the meantime"));
    assert_eq!(text_of(&file), "{}");
    assert!(room.who.list().is_empty(), "no key without a file that holds it");
    assert!(plan(&room.home, "windsurf", &room.start, &room.who).unwrap_err().to_string().contains("text to copy"));
    assert!(plan(&room.home, "notepad", &room.start, &room.who).unwrap_err().to_string().contains("claude-code"));
}

#[test]
fn an_entry_that_was_put_in_by_hand_is_taken_over() {
    let room = Room::new("programs-hand");
    let old = "{\n  \"mcpServers\": {\n    \"vouy-video\": {\n      \"command\": \"/old/vouy-video\",\n      \"args\": [\"mcp\"],\n      \"disabled\": false,\n      \"env\": { \"LANG\": \"de\" }\n    }\n  }\n}\n";
    let file = room.put("claude-desktop", old);
    assert!(matches!(room.link("claude-desktop"), Link::Stale { why } if why.contains("/old/vouy-video")));
    room.connect("claude-desktop").unwrap();
    let new = text_of(&file);
    let value: Value = serde_json::from_str(&new).unwrap();
    let entry = &value["mcpServers"][SERVER];
    assert_eq!((&entry["command"], &entry["disabled"], &entry["env"]["LANG"]), (&json!("/opt/My apps/vouy-video"), &json!(false), &json!("de")));
    // The key was made somewhere else and ended there. Connecting once more repairs that, and the agent stays the same.
    let Link::Yes { agent } = room.link("claude-desktop") else { panic!() };
    room.who.renew(&agent.name).unwrap();
    assert!(matches!(room.link("claude-desktop"), Link::Stale { why } if why.contains("key")));
    let change = plan(&room.home, "claude-desktop", &room.start, &room.who).unwrap();
    assert!(change.notes.iter().any(|n| n.contains("known already")), "{:?}", change.notes);
    apply(&change, &room.who).unwrap();
    assert_eq!(room.link("claude-desktop"), Link::Yes { agent });
    room.disconnect("claude-desktop").unwrap();
    assert_eq!(text_of(&file), old, "back to the file of before the first time");
}

#[cfg(unix)]
#[test]
fn a_linked_file_stays_a_link_and_keeps_its_rights() {
    use std::os::unix::fs::PermissionsExt;
    let room = Room::new("programs-link");
    let target = room.home.dir.join("dotfiles/mcp.json");
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, "{\n  \"mcpServers\": {}\n}\n").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
    std::fs::create_dir_all(room.home.dir.join(".cursor")).unwrap();
    let file = room.home.dir.join(".cursor/mcp.json");
    std::os::unix::fs::symlink(&target, &file).unwrap();
    room.connect("cursor").unwrap();
    assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink() && text_of(&target).contains(SERVER));
    assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode() & 0o777, 0o640);
    room.disconnect("cursor").unwrap();
    assert!(std::fs::symlink_metadata(&file).unwrap().is_symlink());
    assert_eq!(text_of(&target), "{\n  \"mcpServers\": {}\n}\n");
}

#[test]
fn the_text_to_copy_starts_this_app() {
    let room = Room::new("programs-text");
    for program in list(&room.home, &room.start, &room.who) {
        assert!(program.text.contains("/opt/My apps/vouy-video") && program.text.contains("\"mcp\"") && !program.text.contains("env"), "{}", program.text);
        assert!(!program.by_hand.is_empty());
        let (with_key, _) = text(&program.id, &room.start, Some("vvk_0123")).unwrap();
        assert!(with_key.contains(KEY_VARIABLE) && with_key.contains("vvk_0123"));
    }
    let start = Start { env: BTreeMap::from([("VOUY_VIDEO_HOME".into(), "/x".into())]), ..Start::of("C:\\Apps\\vouy-video.exe") };
    let (json_text, _) = text("claude desktop", &start, None).unwrap();
    let value: Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!((&value["mcpServers"][SERVER]["command"], &value["mcpServers"][SERVER]["env"]["VOUY_VIDEO_HOME"]), (&json!("C:\\Apps\\vouy-video.exe"), &json!("/x")));
    assert!(text("codex", &start, None).unwrap().0.starts_with("[mcp_servers.vouy-video]\ncommand = \"C:\\\\Apps\\\\vouy-video.exe\"\nargs = [\"mcp\"]\n"));
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_written_leaves_the_old_key_alone() {
    let room = Room::new("programs-key");
    let (_, key) = room.who.add("Gemini CLI").unwrap();
    // The folder of its settings leads nowhere.
    std::os::unix::fs::symlink("/proc/nothing/here", room.home.dir.join(".gemini")).unwrap();
    let change = plan(&room.home, "gemini-cli", &room.start, &room.who).unwrap();
    let e = apply(&change, &room.who).unwrap_err().to_string();
    assert!(e.contains("Nothing was changed"), "{e}");
    assert!(room.who.check(&key).is_some(), "the old key ended although nothing was written");
}

#[cfg(unix)]
#[test]
fn a_link_to_a_file_that_is_not_there_yet_stays_a_link() {
    let room = Room::new("programs-link-ahead");
    let real = room.home.dir.join("dotfiles/mcp.json");
    let link = room.home.dir.join(".cursor/mcp.json");
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("../dotfiles/mcp.json", &link).unwrap();
    room.connect("cursor").unwrap();
    assert!(link.is_symlink() && text_of(&real).contains("vouy-video"));
    room.disconnect("cursor").unwrap();
    assert!(link.is_symlink() && !real.exists());
}
