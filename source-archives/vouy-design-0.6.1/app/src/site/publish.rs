//! Puts the site into a folder that is a Git checkout and pushes it, which is how GitHub Pages is fed.
//! Only a click followed by a question does this.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui::Context;
use vouy_design_core::site;

use crate::overlays::dialogs::Dialog;
use crate::workspace::Workspace;

/// Git without prompts, hooks or programs that a repository can name.
fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command.arg("-C").arg(folder).env("GIT_TERMINAL_PROMPT", "0");
    for setting in ["core.hooksPath=/dev/null", "core.fsmonitor=false", "protocol.ext.allow=never"] {
        command.args(["-c", setting]);
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let out = command.args(args).output().map_err(|e| format!("Git could not be started. {e}"))?;
    match out.status.success() {
        true => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        false => Err(format!("Git said: {}", String::from_utf8_lossy(&out.stderr).trim())),
    }
}

/// Where a push from the folder goes. The folder has to be the top of a checkout.
pub fn target(folder: &Path) -> Result<String, String> {
    if !folder.join(".git").exists() {
        return Err("Choose the top folder of a Git checkout of your site.".into());
    }
    let branch = git(folder, &["symbolic-ref", "--short", "HEAD"])?;
    let address = git(folder, &["remote", "get-url", "--push", "origin"])?;
    Ok(format!("{branch} on {address}"))
}

/// Writes the files, commits only them and pushes.
pub fn push(made: &site::Site, folder: &Path) -> Result<(), String> {
    site::write(made, folder, true).map_err(|e| e.to_string())?;
    // Keeps GitHub Pages from leaving files out.
    std::fs::write(folder.join(".nojekyll"), b"").map_err(|e| e.to_string())?;
    let mut paths: Vec<&str> = made.files.iter().map(|f| f.path.as_str()).collect();
    paths.push(".nojekyll");
    let with = |first: &[&'static str]| -> Vec<&str> { first.iter().copied().chain(["--"]).chain(paths.iter().copied()).collect() };
    git(folder, &with(&["add", "-f"]))?;
    if !git(folder, &with(&["status", "--porcelain"]))?.is_empty() {
        git(folder, &with(&["commit", "-m", "Publish site"]))?;
    }
    git(folder, &["push", "origin", "HEAD"])?;
    Ok(())
}

impl Workspace {
    /// Asks before anything leaves this computer.
    pub fn ask_publish(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        match target(&folder) {
            Ok(to) => self.dialog = Some(Dialog::SitePublish(folder, to)),
            Err(e) => self.say(e, true, cx),
        }
        cx.notify();
    }

    pub fn publish_site(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.site.busy, true) {
            return;
        }
        let doc = self.ed.doc.clone();
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move { push(&site::export(&doc).map_err(|e| e.to_string())?, &folder) }).await;
            let _ = this.update(cx, |this, cx| {
                this.site.busy = false;
                match done {
                    Ok(()) => this.say("The site is pushed. GitHub Pages shows it in a few minutes.", false, cx),
                    Err(e) => this.say(e, true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vouy_design_core::Editor;

    #[test]
    fn only_the_files_of_the_site_are_pushed() {
        let base = std::env::temp_dir().join(format!("vouy-publish-{}", std::process::id()));
        let (there, here) = (base.join("there.git"), base.join("here"));
        std::fs::create_dir_all(&there).unwrap();
        git(&there, &["init", "--bare", "-b", "main"]).unwrap();
        git(&base, &["clone", there.to_str().unwrap(), "here"]).unwrap();
        git(&here, &["config", "user.name", "Test"]).unwrap();
        git(&here, &["config", "user.email", "test@example.com"]).unwrap();
        git(&here, &["checkout", "-B", "main"]).unwrap();
        std::fs::write(here.join("private.txt"), "mine").unwrap();
        assert!(target(&here).unwrap().starts_with("main on "));
        let mut e = Editor::blank("x");
        e.add_site_start("Home").unwrap();
        let made = site::export(&e.doc).unwrap();
        push(&made, &here).unwrap();
        push(&made, &here).unwrap();
        let listed = git(&there, &["ls-tree", "-r", "--name-only", "main"]).unwrap();
        assert!(listed.contains("index.html") && !listed.contains("private.txt"), "{listed}");
        std::fs::remove_dir_all(base).unwrap();
    }
}
