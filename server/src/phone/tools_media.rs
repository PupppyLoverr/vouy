use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use base64::Engine as _;
use serde_json::{Value, json};

use super::super::Place;

pub const MOST: usize = 8 << 20;
const READ: usize = 24 << 20;
const AI_ACCOUNTS: &str = "Add one on your phone in Settings, AI accounts.";
const PICK: &str = "on your phone in Settings, How Vouy works";

fn pref(at: &Place, key: &str) -> Option<String> {
    let file = super::super::knows::vouy(at).join("vouy.db");
    if !file.exists() {
        return None;
    }
    let conn = super::super::knows::memory::db(at).ok()?;
    super::super::knows::memory::pref(&conn, key).and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.trim().is_empty())
}

pub fn picture_model(at: &Place) -> String {
    pref(at, "image_model").unwrap_or_else(|| "openai/gpt-image-1".into())
}

pub fn speech_model(at: &Place) -> String {
    pref(at, "audio_model").unwrap_or_else(|| "local/kokoro".into())
}

fn vendor(provider: &str) -> Option<&'static str> {
    match provider {
        "openai" => Some("api.openai.com"),
        "openrouter" => Some("openrouter.ai"),
        "xai" | "grok" => Some("api.x.ai"),
        _ => None,
    }
}

fn account(provider: &str) -> &'static str {
    match provider {
        "openai" => "an OpenAI key",
        "openrouter" => "an OpenRouter key",
        "xai" | "grok" => "an xAI key",
        _ => "a key",
    }
}

pub fn key(at: &Place, provider: &str) -> Option<String> {
    let settings = super::super::knows::read_json(&super::super::knows::vouy(at).join("settings.json"));
    let url = settings["providers"][provider]["base_url"].as_str().unwrap_or_default();
    let for_vendor = url.is_empty() || vendor(provider).is_none_or(|host| url.contains(host));
    let saved = super::super::accounts_store::key(&at.home, provider).filter(|k| for_vendor && k != "signed-in");
    let env = match provider {
        "openai" => "OPENAI_API_KEY",
        "openrouter" => "OPENROUTER_API_KEY",
        "xai" | "grok" => "XAI_API_KEY",
        _ => return saved,
    };
    saved.or_else(|| std::env::var(env).ok().filter(|k| !k.trim().is_empty()))
}

fn base(real: &str) -> String {
    match std::env::var("VOUY_MEDIA_URL").ok().filter(|u| u.starts_with("http://127.0.0.1:") || u.starts_with("http://localhost:")) {
        Some(local) => local.trim_end_matches('/').to_string(),
        None => real.to_string(),
    }
}

pub fn file_name(raw: &str, ext: &str) -> String {
    let slug: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let slug = slug.trim_matches('-');
    let base = if slug.is_empty() { "artifact" } else { &slug[..slug.len().min(40)] };
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{base}-{ts}.{ext}")
}

pub fn out_dir(dir: &Path) -> Result<PathBuf, String> {
    let out = dir.join(".vouy-media");
    match out.symlink_metadata() {
        Ok(m) if m.file_type().is_symlink() || !m.is_dir() => return Err("The .vouy-media folder in this project is a link or a file, so Vouy won't write there.".into()),
        Ok(_) => {}
        Err(_) => std::fs::create_dir(&out).map_err(|e| format!("Could not make the .vouy-media folder: {e}"))?,
    }
    Ok(out)
}

pub fn save(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    if bytes.len() > MOST {
        return Err("The file came back over 8 MB, so Vouy did not keep it.".into());
    }
    let out = out_dir(dir)?;
    let path = out.join(name);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e| format!("Failed to write {name}: {e}"))?;
    if let Err(e) = f.write_all(bytes) {
        let _ = std::fs::remove_file(&path);
        return Err(format!("Failed to write {name}: {e}"));
    }
    Ok(path)
}

fn fetch(url: &str, key: &str, body: &Value, seconds: u32) -> Result<(u16, Vec<u8>), String> {
    let mut config = format!("url = \"{}\"\n", url.replace(['"', '\\', '\n'], ""));
    config.push_str(&format!("header = \"Authorization: Bearer {}\"\n", key.replace(['"', '\\', '\n'], "")));
    config.push_str("header = \"Content-Type: application/json\"\n");
    config.push_str(&format!("data = {}\n", serde_json::to_string(&body.to_string()).unwrap_or_default()));
    let mut child = Command::new("curl")
        .args(["-q", "-sS", "--proto", "=http,https", "--max-time", &seconds.to_string(), "-w", "%{stderr}%{http_code}", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "The server has no curl, so it can't reach other sites.".to_string())?;
    child.stdin.take().ok_or("no stdin")?.write_all(config.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let _ = (&mut stdout).take(READ as u64 + 1).read_to_end(&mut out);
    if out.len() > READ {
        let _ = child.kill();
        let _ = child.wait();
        return Err("The provider sent back more than Vouy keeps, so it stopped.".into());
    }
    drop(stdout);
    let done = child.wait_with_output().map_err(|e| e.to_string())?;
    let said = String::from_utf8_lossy(&done.stderr);
    let code: u16 = said.trim().rsplit(|c: char| !c.is_ascii_digit()).next().and_then(|c| c.parse().ok()).unwrap_or(0);
    if code == 0 {
        return Err("The provider did not answer.".into());
    }
    Ok((code, out))
}

pub fn run(at: &Place, args: &Value, dir: &Path) -> Result<String, String> {
    let modality = args["modality"].as_str().unwrap_or("image");
    let prompt = args["prompt"].as_str().unwrap_or("").trim();
    if prompt.is_empty() {
        return Err("Provide a non-empty prompt for media_generate.".into());
    }
    match modality {
        "image_search" => search(prompt),
        "image" => picture(at, prompt, args, dir),
        "audio" => speech(at, prompt, args, dir),
        "video" => video(at, args),
        other => Err(format!("Unsupported media modality '{other}'. Supported: image_search, image, audio, video.")),
    }
}

fn search(query: &str) -> Result<String, String> {
    let output = Command::new("curl")
        .args(["-q", "-fsSG", "--proto", "=https", "--max-time", "12", "--max-filesize", "262144", "-A", concat!("Vouy/", env!("CARGO_PKG_VERSION")),
            "--data-urlencode", &format!("gsrsearch={}", query.chars().take(250).collect::<String>()),
            "https://commons.wikimedia.org/w/api.php?action=query&format=json&generator=search&gsrnamespace=6&gsrlimit=6&prop=imageinfo&iiprop=url%7Cmime&iiurlwidth=600"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|_| "The server has no curl, so it can't reach other sites.".to_string())?;
    if !output.status.success() {
        return Err("Could not reach Wikimedia Commons.".into());
    }
    let data: Value = serde_json::from_slice(&output.stdout).map_err(|_| "Wikimedia Commons sent something Vouy can't read.".to_string())?;
    let results: Vec<Value> = data["query"]["pages"].as_object().into_iter().flat_map(|p| p.values())
        .filter_map(|page| {
            let info = &page["imageinfo"][0];
            if !info["mime"].as_str()?.starts_with("image/") {
                return None;
            }
            Some(json!({"title": page["title"], "preview": info["thumburl"].as_str()?, "source_and_license": info["descriptionurl"], "original": info["url"]}))
        })
        .collect();
    Ok(json!({"images": results}).to_string())
}

pub fn no_key(model: &str, provider: &str) -> String {
    format!("Making pictures with {model} needs {}. {AI_ACCOUNTS} Or pick another picture model {PICK}. Use image_search for existing images if appropriate.", account(provider))
}

fn picture(at: &Place, prompt: &str, args: &Value, dir: &Path) -> Result<String, String> {
    let spec = args["model"].as_str().filter(|s| !s.trim().is_empty()).map(str::to_string).unwrap_or_else(|| picture_model(at));
    let (provider, model) = spec.split_once('/').unwrap_or(("openai", spec.as_str()));
    let size = args["size"].as_str().unwrap_or("1024x1024");
    let (url, body) = match provider {
        "openai" if model.starts_with("gpt-image") => (base("https://api.openai.com") + "/v1/images/generations", json!({"model": model, "prompt": prompt, "size": size, "n": 1})),
        "openai" => (base("https://api.openai.com") + "/v1/images/generations", json!({"model": model, "prompt": prompt, "size": size, "n": 1, "response_format": "b64_json"})),
        "xai" | "grok" => (base("https://api.x.ai") + "/v1/images/generations", json!({"model": model, "prompt": prompt, "n": 1, "response_format": "b64_json"})),
        "openrouter" => (base("https://openrouter.ai") + "/api/v1/chat/completions", json!({"model": model, "messages": [{"role": "user", "content": prompt}], "modalities": ["image", "text"]})),
        _ => return Err(format!("Vouy can't make pictures with {provider} yet. Pick an OpenAI or OpenRouter picture model {PICK}.")),
    };
    let Some(key) = key(at, provider) else { return Err(no_key(&spec, provider)) };
    let (code, raw) = fetch(&url, &key, &body, 90)?;
    let resp: Value = serde_json::from_slice(&raw).map_err(|_| format!("The picture provider answered with something Vouy can't read ({code})."))?;
    if let Some(err) = resp["error"]["message"].as_str() {
        return Err(format!("Image provider error ({provider}/{model}): {}", err.chars().take(300).collect::<String>()));
    }
    let b64 = resp["data"][0]["b64_json"].as_str().or_else(|| resp["choices"][0]["message"]["images"][0]["image_url"]["url"].as_str().and_then(|u| u.split_once("base64,").map(|(_, b)| b)));
    let Some(b64) = b64 else {
        if let Some(img) = resp["data"][0]["url"].as_str() {
            return Ok(json!({"status": "ok", "provider": provider, "model": model, "url": img}).to_string());
        }
        return Err(format!("Provider '{provider}/{model}' returned no image payload."));
    };
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|e| format!("Failed to decode image bytes: {e}"))?;
    let path = save(dir, &file_name(prompt, "png"), &bytes)?;
    Ok(json!({"status": "ok", "provider": provider, "model": model, "path": path.display().to_string(), "bytes": bytes.len()}).to_string())
}

fn speech(at: &Place, prompt: &str, args: &Value, dir: &Path) -> Result<String, String> {
    let spec = args["model"].as_str().filter(|s| !s.trim().is_empty()).map(str::to_string).unwrap_or_else(|| speech_model(at));
    let voice = args["voice"].as_str().unwrap_or("alloy");
    if let Some(model) = spec.strip_prefix("openai/") {
        let Some(key) = key(at, "openai") else {
            return Err(format!("Speech with OpenAI needs an OpenAI key. {AI_ACCOUNTS}"));
        };
        let body = json!({"model": model, "input": prompt, "voice": voice});
        let (code, raw) = fetch(&(base("https://api.openai.com") + "/v1/audio/speech"), &key, &body, 60)?;
        if !(200..300).contains(&code) {
            let why = serde_json::from_slice::<Value>(&raw).ok().and_then(|v| v["error"]["message"].as_str().map(|m| m.chars().take(300).collect::<String>()));
            return Err(why.map_or_else(|| format!("OpenAI TTS request returned an error status ({code})."), |m| format!("OpenAI TTS error: {m}")));
        }
        let path = save(dir, &file_name(prompt, "mp3"), &raw)?;
        return Ok(json!({"status": "ok", "provider": "openai", "model": model, "path": path.display().to_string()}).to_string());
    }
    if prompt.chars().count() > 5000 {
        return Err("Keep speech under 5,000 letters.".into());
    }
    let out = out_dir(dir)?;
    let path = out.join(file_name(prompt, "wav"));
    if path.symlink_metadata().is_ok() {
        return Err("A file with that name is already there.".into());
    }
    let ran = Command::new("espeak-ng").args(["-w"]).arg(&path).arg("--").arg(prompt).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    match ran {
        Ok(s) if s.success() && path.is_file() => {
            if std::fs::metadata(&path).is_ok_and(|m| m.len() > MOST as u64) {
                let _ = std::fs::remove_file(&path);
                return Err("The speech came out over 8 MB. Say less at once.".into());
            }
            Ok(json!({"status": "ok", "provider": "espeak-ng", "path": path.display().to_string()}).to_string())
        }
        _ => Err(format!("Speech on this server needs espeak-ng installed. Or pick OpenAI as the speech model {PICK}.")),
    }
}

fn video(at: &Place, args: &Value) -> Result<String, String> {
    let spec = args["model"].as_str().filter(|s| !s.trim().is_empty()).map(str::to_string).or_else(|| pref(at, "video_model")).unwrap_or_default();
    if spec.trim().is_empty() {
        return Err("No video generation model is configured. Vouy can't make videos from tasks on this server yet.".into());
    }
    let (provider, _) = spec.split_once('/').unwrap_or(("unknown", spec.as_str()));
    if key(at, provider).is_none() {
        return Err(format!("Video generation model '{spec}' needs {}. {AI_ACCOUNTS}", account(provider)));
    }
    Err(format!("Direct async video job polling for '{spec}' is not enabled on this endpoint yet; configure an MCP video connector in Extensions -> MCP Servers."))
}

#[cfg(test)]
mod tests {
    use super::super::tests::temp;
    use super::*;

    #[test]
    fn no_picture_key_says_which_key_and_where() {
        let (at, cwd) = temp("nokey");
        let err = run(&at, &json!({"modality": "image", "prompt": "a red fox", "model": "openrouter/black-forest-labs/flux.2-pro"}), &cwd).unwrap_err();
        assert!(err.contains("an OpenRouter key") && err.contains("Settings, AI accounts"), "{err}");
        assert!(!cwd.join(".vouy-media").exists());
    }

    #[test]
    fn a_link_never_takes_a_file_outside() {
        let (_, cwd) = temp("link");
        let away = cwd.parent().unwrap().join("away");
        std::fs::create_dir_all(&away).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&away, cwd.join(".vouy-media")).unwrap();
        assert!(save(&cwd, "a.png", b"png").is_err());
        assert_eq!(std::fs::read_dir(&away).unwrap().count(), 0);
    }

    #[test]
    fn files_are_new_and_bounded() {
        let (_, cwd) = temp("bounded");
        let first = save(&cwd, "a.png", b"one").unwrap();
        assert!(first.starts_with(cwd.join(".vouy-media")));
        assert!(save(&cwd, "a.png", b"two").is_err());
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert!(save(&cwd, "big.png", &vec![0u8; MOST + 1]).is_err());
    }

    #[test]
    fn refusals_are_plain() {
        let (at, cwd) = temp("refuse");
        assert!(run(&at, &json!({"modality": "image", "prompt": " "}), &cwd).unwrap_err().contains("non-empty prompt"));
        assert!(run(&at, &json!({"modality": "gif", "prompt": "x"}), &cwd).unwrap_err().contains("Unsupported"));
        assert!(run(&at, &json!({"modality": "image", "prompt": "x", "model": "midjourney/v7"}), &cwd).unwrap_err().contains("How Vouy works"));
        assert!(run(&at, &json!({"modality": "video", "prompt": "x"}), &cwd).unwrap_err().contains("No video generation model"));
        let speech = run(&at, &json!({"modality": "audio", "prompt": "hello", "model": "openai/tts-1"}), &cwd);
        if std::env::var("OPENAI_API_KEY").is_err() {
            assert!(speech.unwrap_err().contains("needs an OpenAI key"));
        }
    }

    #[test]
    fn a_key_for_another_address_is_not_sent_to_the_vendor() {
        let (at, _) = temp("vendor");
        std::fs::write(at.home.join(".vouy/settings.json"), r#"{"providers":{"openai":{"base_url":"https://models.office.test/v1"}}}"#).unwrap();
        super::super::super::accounts_store::put_key(&at.home, "openai", Some("sk-office-1234567890")).unwrap();
        if std::env::var("OPENAI_API_KEY").is_err() {
            assert_eq!(key(&at, "openai"), None);
        }
        std::fs::write(at.home.join(".vouy/settings.json"), "{}").unwrap();
        assert_eq!(key(&at, "openai").as_deref(), Some("sk-office-1234567890"));
    }

    #[test]
    fn the_local_stand_in_is_only_for_this_machine() {
        assert_eq!(base("https://api.openai.com"), std::env::var("VOUY_MEDIA_URL").ok().filter(|u| u.starts_with("http://127.0.0.1:") || u.starts_with("http://localhost:")).map_or("https://api.openai.com".to_string(), |u| u.trim_end_matches('/').to_string()));
        assert!(file_name("A red fox!", "png").starts_with("a-red-fox-"));
    }
}
