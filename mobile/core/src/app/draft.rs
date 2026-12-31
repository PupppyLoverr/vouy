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
}
