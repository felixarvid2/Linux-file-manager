//! Git status for the folder shown: the branch, and a mark on each changed
//! file, as in Dolphin with its Git plugin.
//!
//! `git status` can run programs named in the repository's own configuration
//! (core.fsmonitor, filter.*.clean). A folder that was only downloaded and
//! opened must not be able to run anything, so those repositories get their
//! branch shown but no marks.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    Untracked,
    Added,
    Modified,
    Deleted,
    Conflict,
}

impl Status {
    pub fn letter(self) -> &'static str {
        match self {
            Status::Untracked => "?",
            Status::Added => "A",
            Status::Modified => "M",
            Status::Deleted => "D",
            Status::Conflict => "!",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    pub root: PathBuf,
    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    /// Changed files, and every folder above them.
    pub files: HashMap<PathBuf, Status>,
    pub changed: usize,
}

fn git(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false"])
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}

/// The nearest folder upwards with a .git in it.
pub fn root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|d| d.join(".git").exists()).map(Path::to_path_buf)
}

fn runs_programs(dir: &Path) -> bool {
    // --show-scope tells the repository's settings from the user's own
    let Some(out) = git(dir, &["config", "--list", "--show-scope", "--name-only", "-z"]) else { return true };
    let text = String::from_utf8_lossy(&out).to_lowercase();
    let mut parts = text.split('\0');
    while let (Some(scope), Some(key)) = (parts.next(), parts.next()) {
        if matches!(scope, "local" | "worktree") && (key.starts_with("filter.") || key == "core.fsmonitor") {
            return true;
        }
    }
    false
}

pub fn status(dir: &Path) -> Option<Info> {
    let root = root(dir)?;
    if runs_programs(&root) {
        let head = git(&root, &["symbolic-ref", "--short", "HEAD"])?;
        return Some(Info {
            branch: String::from_utf8_lossy(&head).trim().into(),
            root,
            ..Info::default()
        });
    }
    let out = git(
        &root,
        &["status", "--porcelain=v1", "-z", "--branch", "--untracked-files=normal", "--ignore-submodules=all"],
    )?;
    Some(parse(&root, &out))
}

fn parse(root: &Path, out: &[u8]) -> Info {
    let mut info = Info { root: root.to_path_buf(), ..Info::default() };
    let mut parts = out.split(|b| *b == 0).filter(|p| !p.is_empty());
    while let Some(p) = parts.next() {
        if let Some(head) = p.strip_prefix(b"## ") {
            let head = String::from_utf8_lossy(head).into_owned();
            let name = head.strip_prefix("No commits yet on ").unwrap_or(&head);
            info.branch = name.split("...").next().unwrap_or(name).split(" [").next().unwrap_or(name).to_string();
            let number = |word: &str| {
                let s = head.split(word).nth(1)?;
                s.trim_start().chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
            };
            if head.contains(" [") {
                info.ahead = number("ahead ").unwrap_or(0);
                info.behind = number("behind ").unwrap_or(0);
            }
            continue;
        }
        if p.len() < 4 {
            continue;
        }
        let (x, y) = (p[0], p[1]);
        if matches!(x, b'R' | b'C') {
            parts.next(); // the old name
        }
        let status = match (x, y) {
            (b'?', _) => Status::Untracked,
            (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => Status::Conflict,
            (_, b'D') | (b'D', _) => Status::Deleted,
            (b'A', _) => Status::Added,
            _ => Status::Modified,
        };
        let rel = Path::new(OsStr::from_bytes(p[3..].strip_suffix(b"/").unwrap_or(&p[3..])));
        info.changed += 1;
        info.files.insert(root.join(rel), status);
        for up in rel.ancestors().skip(1).filter(|a| !a.as_os_str().is_empty()) {
            let s = if status == Status::Conflict { status } else { Status::Modified };
            let e = info.files.entry(root.join(up)).or_insert(s);
            *e = (*e).max(s);
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_porcelain() {
        let out = b"## main...origin/main [ahead 2, behind 13]\0 M src/a b.rs\0R  ny.txt\0gammal.txt\0?? mapp/\0UU x\0";
        let i = parse(Path::new("/r"), out);
        assert_eq!((i.branch.as_str(), i.ahead, i.behind, i.changed), ("main", 2, 13, 4));
        assert_eq!(i.files[Path::new("/r/src/a b.rs")], Status::Modified);
        assert_eq!(i.files[Path::new("/r/src")], Status::Modified);
        assert_eq!(i.files[Path::new("/r/mapp")], Status::Untracked);
        assert_eq!(i.files[Path::new("/r/x")], Status::Conflict);
        assert!(!i.files.contains_key(Path::new("/r/gammal.txt")));
        assert_eq!(parse(Path::new("/r"), b"## No commits yet on dev\0").branch, "dev");
    }

    #[test]
    fn a_repository_cannot_run_programs() {
        let d = tempfile::tempdir().unwrap();
        let (r, trap) = (d.path().join("r"), d.path().join("fälla"));
        let run = |a: &[&str]| assert!(Command::new("git").arg("-C").arg(&r).args(a).output().unwrap().status.success());
        std::fs::create_dir(&r).unwrap();
        run(&["init", "-q", "-b", "main"]);
        std::fs::write(r.join("a"), "1").unwrap();
        let i = status(&r).unwrap();
        assert_eq!((i.branch.as_str(), i.changed), ("main", 1));

        run(&["add", "a"]);
        let cmd = format!("touch '{}'; cat", trap.display());
        std::fs::write(r.join(".gitattributes"), "* filter=f\n").unwrap();
        run(&["config", "filter.f.clean", &cmd]);
        std::fs::write(r.join("a"), "2").unwrap();
        assert_eq!(status(&r).unwrap().changed, 0);
        run(&["config", "--remove-section", "filter.f"]);
        run(&["config", "core.fsmonitor", &cmd]);
        status(&r);
        assert!(!trap.exists());
        assert!(status(d.path()).is_none());
    }
}
