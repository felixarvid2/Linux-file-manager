//! Your own entries in the right-click menu, as in Thunar and Nemo:
//! ~/.config/stowfold/actions.toml.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::Entry;
use crate::kind::Kind;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub name: String,
    /// The program and its arguments; %F stands for the files, %f for one at
    /// a time. No shell is involved unless you write `sh -c '…' _ %F`.
    pub command: String,
    /// Only for these file extensions; empty means any.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// "files" (default), "folders" or "both".
    #[serde(default)]
    pub on: On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum On {
    #[default]
    Files,
    Folders,
    Both,
}

#[derive(Deserialize)]
struct FileFormat {
    #[serde(default)]
    action: Vec<Action>,
}

pub const EXAMPLE: &str = "\
# Egna val i högerklicksmenyn. Ta bort # framför raderna för att prova.
# %F = alla markerade filer, %f = en i taget (programmet startas en gång per fil).
# on = \"files\", \"folders\" eller \"both\". extensions kan utelämnas.
#
# [[action]]
# name = \"Gör om till WebP\"
# command = \"sh -c 'ffmpeg -n -i \\\"$1\\\" \\\"${1%.*}.webp\\\"' _ %f\"
# extensions = [\"png\", \"jpg\", \"jpeg\"]
#
# [[action]]
# name = \"Öppna i Kladd\"
# command = \"kladd %F\"
# on = \"both\"
";

pub fn file() -> PathBuf {
    crate::config::config_dir().join("actions.toml")
}

pub fn load(file: &Path) -> Result<Vec<Action>, String> {
    let Ok(text) = std::fs::read_to_string(file) else { return Ok(Vec::new()) };
    toml::from_str::<FileFormat>(&text).map(|f| f.action).map_err(|e| e.message().to_string())
}

impl Action {
    pub fn applies(&self, items: &[&Entry]) -> bool {
        !items.is_empty()
            && items.iter().all(|e| {
                let dir = e.kind == Kind::Folder;
                let kind = match self.on {
                    On::Files => !dir,
                    On::Folders => dir,
                    On::Both => true,
                };
                kind && (self.extensions.is_empty()
                    || self.extensions.iter().any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(&e.extension())))
            })
    }

    pub fn run(&self, files: &[PathBuf]) -> Result<(), String> {
        let dir = files.first().and_then(|f| f.parent());
        for args in crate::apps::expand(&self.command, files, &self.name) {
            crate::apps::spawn(&args, dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_is_valid_when_uncommented() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a.toml");
        assert_eq!(load(&f), Ok(vec![]));
        let start = EXAMPLE.find("# [[action]]").unwrap();
        let text: String =
            EXAMPLE[start..].lines().map(|l| l.trim_start_matches("# ").trim_start_matches('#').to_string() + "\n").collect();
        std::fs::write(&f, text).unwrap();
        let v = load(&f).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(crate::apps::split(&v[0].command)[2], "ffmpeg -n -i \"$1\" \"${1%.*}.webp\"");

        std::fs::write(d.path().join("b.PNG"), "").unwrap();
        let png = Entry::read(&d.path().join("b.PNG")).unwrap();
        let dir = Entry::read(d.path()).unwrap();
        assert!(v[0].applies(&[&png]) && !v[0].applies(&[&png, &dir]) && !v[0].applies(&[]));
        assert!(v[1].applies(&[&png, &dir]));
        std::fs::write(&f, "[[action]]\nnamn = 1").unwrap();
        assert!(load(&f).is_err());
    }
}
