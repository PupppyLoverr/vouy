use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Attached {
    pub name: String,
    pub mime: String,
    pub path: PathBuf,
    pub size: u64,
}

impl Attached {
    pub fn picture(&self) -> bool {
        self.mime.starts_with("image/")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub text: String,
    pub files: Vec<Attached>,
    pub who: Vec<String>,
    pub server: Option<String>,
    pub cwd: Option<String>,
    pub plan: bool,
    pub picks: Vec<(String, String)>,
    pub added: bool,
}

impl Draft {
    pub fn ready(&self) -> bool {
        !self.text.trim().is_empty() || !self.files.is_empty()
    }

    pub fn work_in(&mut self, server: &str, cwd: &str) {
        self.server = Some(server.into());
        self.cwd = Some(cwd.into());
    }

    pub fn give_back(&mut self, old: &Self) {
        if self.text.trim().is_empty() {
            self.text = old.text.clone();
        } else if !old.text.trim().is_empty() && self.text != old.text {
            self.text = format!("{}\n\n{}", old.text.trim_end(), self.text);
        }
        let lost: Vec<Attached> = old.files.iter().filter(|f| !self.files.contains(f)).cloned().collect();
        self.files.splice(0..0, lost);
        self.plan |= old.plan;
    }

    pub fn attach(&mut self, files: &[super::Picked]) {
        for f in files {
            let path = PathBuf::from(&f.path);
            if !self.files.iter().any(|a| a.path == path) {
                self.files.push(Attached { name: f.name.clone(), mime: f.mime.clone(), path, size: f.size });
            }
        }
    }
}
