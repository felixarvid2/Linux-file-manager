//! Settings (~/.config/stowfold/config.toml) and what the program remembers by
//! itself (~/.local/state/stowfold).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::entry::Sort;

fn base(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var).map(PathBuf::from) {
        Some(p) if p.is_absolute() => p,
        _ => home().join(fallback),
    }
}

pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from)
}

/// `~/Bilder` instead of the whole path.
pub fn short(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}

pub fn config_home() -> PathBuf {
    base("XDG_CONFIG_HOME", ".config")
}

pub fn config_dir() -> PathBuf {
    config_home().join("stowfold")
}

pub fn state_dir() -> PathBuf {
    base("XDG_STATE_HOME", ".local/state").join("stowfold")
}

/// The program was called Hylla before 0.4.0. What it saved is moved to the
/// new name, once: what is already under the new name is never touched.
pub fn take_over_old_name() {
    for new in [config_dir(), state_dir(), cache_home().join("stowfold")] {
        take_over(&new.with_file_name("hylla"), &new);
    }
}

fn take_over(old: &Path, new: &Path) {
    if old.is_dir()
        && new.symlink_metadata().is_err()
        && let Err(e) = fs::rename(old, new)
    {
        eprintln!("stowfold: {} → {}: {e}", old.display(), new.display());
    }
}

pub fn cache_home() -> PathBuf {
    base("XDG_CACHE_HOME", ".cache")
}

/// Written beside and renamed, so that a crash cannot leave half a file.
pub fn write_atomic(file: &Path, data: &[u8]) {
    let Some(dir) = file.parent() else { return };
    let _ = fs::create_dir_all(dir);
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    let r = fs::File::create(&tmp).and_then(|mut f| f.write_all(data)).and_then(|()| fs::rename(&tmp, file));
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    Grid,
    List,
    Columns,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub view: View,
    pub sort: Sort,
    pub show_hidden: bool,
    /// Icon size in the grid.
    pub icon_size: u16,
    pub show_preview: bool,
    pub show_sidebar: bool,
    pub single_click: bool,
    /// Ask before moving to the trash. Off: it can be undone.
    pub confirm_trash: bool,
    pub thumbnails: bool,
    pub git: bool,
    pub bookmarks: Vec<PathBuf>,
    /// Folders with a view of their own.
    pub folders: BTreeMap<PathBuf, FolderView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FolderView {
    pub view: View,
    pub sort: Sort,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            view: View::Grid,
            sort: Sort::default(),
            show_hidden: false,
            icon_size: 112,
            show_preview: true,
            show_sidebar: true,
            single_click: false,
            confirm_trash: false,
            thumbnails: true,
            git: true,
            bookmarks: Vec::new(),
            folders: BTreeMap::new(),
        }
    }
}

pub const ICON_SIZES: std::ops::RangeInclusive<u16> = 48..=256;

impl Config {
    /// A file that cannot be read gives the defaults, and is kept beside as
    /// config.toml.trasig so that nothing typed by hand is lost.
    pub fn load() -> Self {
        Self::load_from(&config_dir().join("config.toml"))
    }

    fn load_from(file: &Path) -> Self {
        let Ok(text) = fs::read_to_string(file) else { return Self::default() };
        match toml::from_str::<Self>(&text) {
            Ok(mut c) => {
                c.icon_size = c.icon_size.clamp(*ICON_SIZES.start(), *ICON_SIZES.end());
                c
            }
            Err(e) => {
                eprintln!("stowfold: {}: {e}", file.display());
                let _ = fs::copy(file, file.with_extension("toml.trasig"));
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        self.save_to(&config_dir().join("config.toml"));
    }

    fn save_to(&self, file: &Path) {
        if let Ok(s) = toml::to_string_pretty(self) {
            write_atomic(file, s.as_bytes());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_old_name_saved_is_taken_over_once() {
        let d = tempfile::tempdir().unwrap();
        let (old, new) = (d.path().join("hylla"), d.path().join("stowfold"));
        take_over(&old, &new);
        assert!(!new.exists());
        fs::create_dir(&old).unwrap();
        fs::write(old.join("config.toml"), "a").unwrap();
        take_over(&old, &new);
        assert_eq!(fs::read(new.join("config.toml")).unwrap(), b"a");
        assert!(!old.exists());
        // The old program has been started again
        fs::create_dir(&old).unwrap();
        fs::write(old.join("config.toml"), "b").unwrap();
        take_over(&old, &new);
        assert_eq!(fs::read(new.join("config.toml")).unwrap(), b"a");
        assert!(old.exists());
    }

    #[test]
    fn round_trip_and_broken_file() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("x/config.toml");
        assert_eq!(Config::load_from(&f), Config::default());
        let mut c = Config { icon_size: 128, bookmarks: vec!["/å b".into()], ..Config::default() };
        c.folders.insert("/a".into(), FolderView { view: View::Columns, sort: Sort::default() });
        c.save_to(&f);
        assert_eq!(Config::load_from(&f), c);
        fs::write(&f, "icon_size = 5000\nunknown = 1").unwrap();
        assert_eq!(Config::load_from(&f).icon_size, 256);
        fs::write(&f, "icon_size = [").unwrap();
        assert_eq!(Config::load_from(&f), Config::default());
        assert!(d.path().join("x/config.toml.trasig").exists());
    }
}
