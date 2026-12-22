//! Searching a folder and everything under it, by name and by what is in the
//! files. Near folders first, results as they are found.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::Entry;
use crate::entry::matches_filter;
use crate::kind::Kind;

pub const MAX_HITS: usize = 5000;
const MAX_CONTENT: u64 = 4 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub entry: Entry,
    /// The line that matched, when searching contents.
    pub line: Option<(usize, String)>,
}

/// Calls `found` with each result until everything is searched, `stop` is
/// set, or there are too many. Does not follow links to folders.
pub fn run(root: &Path, query: &str, contents: bool, hidden: bool, stop: &AtomicBool, mut found: impl FnMut(Hit)) {
    let query = query.trim();
    if query.is_empty() {
        return;
    }
    let (mut queue, mut hits) = (VecDeque::from([root.to_path_buf()]), 0);
    while let Some(dir) = queue.pop_front() {
        let Ok(items) = fs::read_dir(&dir) else { continue };
        for item in items.flatten() {
            if stop.load(Relaxed) || hits >= MAX_HITS {
                return;
            }
            let name = item.file_name().to_string_lossy().into_owned();
            if !hidden && name.starts_with('.') {
                continue;
            }
            let path = item.path();
            let is_dir = item.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && !system(&path) {
                queue.push_back(path.clone());
            }
            let line = if matches_filter(&name, query) {
                None
            } else if contents && !is_dir {
                match grep(&path, query) {
                    Some(l) => Some(l),
                    None => continue,
                }
            } else {
                continue;
            };
            if let Ok(entry) = Entry::read(&path) {
                hits += 1;
                found(Hit { entry, line });
            }
        }
    }
}

/// Not files on a disk: endless and sometimes harmful to read.
fn system(p: &Path) -> bool {
    ["/proc", "/sys", "/dev"].iter().any(|s| p == Path::new(s))
}

/// The first line with the text, in files that look like text.
fn grep(path: &PathBuf, query: &str) -> Option<(usize, String)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_CONTENT {
        return None;
    }
    let name = path.file_name()?.to_string_lossy();
    if matches!(
        crate::kind::of_file(&name, false),
        Kind::Image | Kind::Video | Kind::Audio | Kind::Archive | Kind::Disk | Kind::Font | Kind::Package
    ) {
        return None;
    }
    let mut data = Vec::new();
    File::open(path).ok()?.take(MAX_CONTENT).read_to_end(&mut data).ok()?;
    if data[..data.len().min(1024)].contains(&0) {
        return None;
    }
    let needle = query.to_lowercase();
    let text = String::from_utf8_lossy(&data);
    text.lines()
        .enumerate()
        .find(|(_, l)| l.to_lowercase().contains(&needle))
        .map(|(i, l)| (i + 1, l.trim().chars().take(200).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_contents() {
        let d = tempfile::tempdir().unwrap();
        let p = |s: &str| d.path().join(s);
        fs::create_dir_all(p("djup/ner")).unwrap();
        fs::create_dir(p(".git")).unwrap();
        fs::write(p("djup/ner/Recept.txt"), "mjöl\n  Socker och SALT\n").unwrap();
        fs::write(p("recept.md"), "").unwrap();
        fs::write(p(".git/recept"), "").unwrap();
        fs::write(p("binär"), b"\0salt").unwrap();
        std::os::unix::fs::symlink(d.path(), p("djup/slinga")).unwrap();
        let go = |q: &str, contents, hidden| {
            let mut v = Vec::new();
            run(d.path(), q, contents, hidden, &AtomicBool::new(false), |h| v.push(h));
            v
        };
        let v = go("recept", false, false);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].entry.name, "recept.md"); // nearest first
        assert_eq!(go("recept", false, true).len(), 3);
        assert_eq!(go("salt", true, false)[0].line, Some((2, "Socker och SALT".into())));
        assert!(go("salt", false, false).is_empty());
        assert!(go(" ", true, true).is_empty());
        let mut n = 0;
        run(d.path(), "recept", false, false, &AtomicBool::new(true), |_| n += 1);
        assert_eq!(n, 0);
    }
}
