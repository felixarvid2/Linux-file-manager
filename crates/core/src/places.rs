//! The standard folders (Documents, Downloads…) under the names they have.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{config_home, home};
use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    Home,
    Desktop,
    Documents,
    Downloads,
    Music,
    Pictures,
    Videos,
    Public,
    Templates,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub role: Role,
    pub path: PathBuf,
    pub name: String,
}

/// Home, and the XDG folders that exist.
pub fn standard() -> Vec<Place> {
    let text = fs::read_to_string(config_home().join("user-dirs.dirs")).unwrap_or_default();
    let mut v = vec![Place { role: Role::Home, path: home(), name: tr("Hem", "Home").into() }];
    v.extend(parse(&text, &home()).into_iter().filter(|p| p.path.is_dir() && p.path != home()));
    v
}

fn parse(text: &str, home: &Path) -> Vec<Place> {
    [
        ("DESKTOP", Role::Desktop, "Desktop"),
        ("DOCUMENTS", Role::Documents, "Documents"),
        ("DOWNLOAD", Role::Downloads, "Downloads"),
        ("PICTURES", Role::Pictures, "Pictures"),
        ("MUSIC", Role::Music, "Music"),
        ("VIDEOS", Role::Videos, "Videos"),
        ("PUBLICSHARE", Role::Public, "Public"),
        ("TEMPLATES", Role::Templates, "Templates"),
    ]
    .into_iter()
    .map(|(key, role, default)| {
        let line = format!("XDG_{key}_DIR=");
        let path = text
            .lines()
            .filter_map(|l| l.trim().strip_prefix(&line))
            .next_back()
            .map(|v| v.trim_matches('"'))
            .and_then(|v| match v.strip_prefix("$HOME") {
                Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
                None => v.starts_with('/').then(|| PathBuf::from(v)),
            })
            .unwrap_or_else(|| home.join(default));
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Place { role, path, name }
    })
    .collect()
}

/// Files in Templates, offered under "New".
pub fn templates() -> Vec<PathBuf> {
    let Some(dir) = standard().into_iter().find(|p| p.role == Role::Templates) else { return Vec::new() };
    let mut v: Vec<_> = fs::read_dir(dir.path)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swedish_folders() {
        let v = parse(
            "# x\nXDG_DOWNLOAD_DIR=\"$HOME/Hämtningar\"\nXDG_MUSIC_DIR=\"/mnt/Musik\"\nXDG_DESKTOP_DIR=\"$HOME/\"\n",
            Path::new("/home/f"),
        );
        let get = |r| v.iter().find(|p| p.role == r).unwrap();
        assert_eq!(get(Role::Downloads).path, Path::new("/home/f/Hämtningar"));
        assert_eq!(get(Role::Music).name, "Musik");
        assert_eq!(get(Role::Desktop).path, Path::new("/home/f"));
        assert_eq!(get(Role::Videos).path, Path::new("/home/f/Videos"));
    }
}
