//! Where vo.uy Design keeps its data and settings on each system.

use std::ffi::OsString;
use std::path::PathBuf;

pub const HOME_VAR: &str = "VOUY_DESIGN_HOME";

#[derive(Clone, Copy, PartialEq)]
enum Os {
    Linux,
    Mac,
    Windows,
}

const OS: Os = if cfg!(windows) {
    Os::Windows
} else if cfg!(target_os = "macos") {
    Os::Mac
} else {
    Os::Linux
};

#[derive(Clone, Copy)]
enum Kind {
    Data,
    Config,
}

/// Recovery copies and the install record. The folder may not exist yet.
pub fn data_dir() -> PathBuf {
    locate(OS, Kind::Data, |k| std::env::var_os(k), std::env::home_dir())
}

/// Preferences. The folder may not exist yet.
pub fn config_dir() -> PathBuf {
    locate(OS, Kind::Config, |k| std::env::var_os(k), std::env::home_dir())
}

/// Where the file dialogs start: the Documents folder, or the home folder without one.
pub fn documents_dir() -> PathBuf {
    documents_in(std::env::home_dir())
}

fn documents_in(home: Option<PathBuf>) -> PathBuf {
    let home = usable(home).unwrap_or_else(std::env::temp_dir);
    let documents = home.join("Documents");
    if documents.is_dir() { documents } else { home }
}

fn usable(dir: Option<PathBuf>) -> Option<PathBuf> {
    dir.filter(|d| !d.as_os_str().is_empty())
}

fn locate(os: Os, kind: Kind, var: impl Fn(&str) -> Option<OsString>, home: Option<PathBuf>) -> PathBuf {
    if let Some(root) = usable(var(HOME_VAR).map(PathBuf::from)) {
        let root = std::path::absolute(&root).unwrap_or(root);
        return root.join(match kind {
            Kind::Data => "data",
            Kind::Config => "config",
        });
    }
    // Without a home folder there is nowhere better than the temporary one.
    let home = usable(home).unwrap_or_else(std::env::temp_dir);
    let absolute = |key: &str| var(key).map(PathBuf::from).filter(|p| p.is_absolute());
    match os {
        Os::Mac => home.join("Library").join("Application Support").join("vo.uy Design"),
        Os::Windows => absolute("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming")).join("vo.uy Design"),
        Os::Linux => match kind {
            Kind::Data => absolute("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")),
            Kind::Config => absolute("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
        }
        .join("vouy-design"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(os: Os, kind: Kind, vars: &[(&str, &str)]) -> PathBuf {
        locate(os, kind, |k| vars.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v)), Some(std::env::temp_dir().join("home")))
    }

    fn home() -> PathBuf {
        std::env::temp_dir().join("home")
    }

    #[test]
    fn each_system_has_its_own_places() {
        assert_eq!(at(Os::Linux, Kind::Data, &[]), home().join(".local/share/vouy-design"));
        assert_eq!(at(Os::Linux, Kind::Config, &[]), home().join(".config/vouy-design"));
        for kind in [Kind::Data, Kind::Config] {
            assert_eq!(at(Os::Mac, kind, &[]), home().join("Library/Application Support/vo.uy Design"));
            assert_eq!(at(Os::Windows, kind, &[]), home().join("AppData/Roaming/vo.uy Design"));
        }
    }

    #[test]
    fn absolute_system_variables_count_and_relative_ones_do_not() {
        let abs = std::env::temp_dir().join("xdg");
        let s = abs.to_str().unwrap();
        assert_eq!(at(Os::Linux, Kind::Data, &[("XDG_DATA_HOME", s)]), abs.join("vouy-design"));
        assert_eq!(at(Os::Linux, Kind::Config, &[("XDG_CONFIG_HOME", s)]), abs.join("vouy-design"));
        assert_eq!(at(Os::Windows, Kind::Data, &[("APPDATA", s)]), abs.join("vo.uy Design"));
        assert_eq!(at(Os::Linux, Kind::Data, &[("XDG_DATA_HOME", "rel")]), home().join(".local/share/vouy-design"));
        assert_eq!(at(Os::Linux, Kind::Data, &[("XDG_DATA_HOME", "")]), home().join(".local/share/vouy-design"));
    }

    #[test]
    fn the_override_moves_both_and_is_made_absolute() {
        let root = std::env::temp_dir().join("own");
        let vars = [(HOME_VAR, root.to_str().unwrap()), ("XDG_DATA_HOME", "/elsewhere")];
        assert_eq!(at(Os::Linux, Kind::Data, &vars), root.join("data"));
        assert_eq!(at(Os::Mac, Kind::Config, &vars), root.join("config"));
        assert!(at(Os::Linux, Kind::Data, &[(HOME_VAR, "rel")]).is_absolute());
        assert_eq!(at(Os::Linux, Kind::Data, &[(HOME_VAR, "")]), home().join(".local/share/vouy-design"));
    }

    #[test]
    fn no_home_still_gives_an_absolute_place() {
        assert!(locate(Os::Linux, Kind::Data, |_| None, None).is_absolute());
        assert!(locate(Os::Linux, Kind::Data, |_| None, Some(PathBuf::new())).is_absolute());
        assert!(documents_in(None).is_absolute());
    }

    #[test]
    fn documents_falls_back_to_home() {
        let dir = std::env::temp_dir().join(format!("vouy-design-docs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(documents_in(Some(dir.clone())), dir);
        std::fs::create_dir(dir.join("Documents")).unwrap();
        assert_eq!(documents_in(Some(dir.clone())), dir.join("Documents"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
