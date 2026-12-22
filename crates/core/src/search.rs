//! Searching a folder and everything under it, by name and by what is in the
//! files. Near folders first, results as they are found.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::SystemTime;

use crate::entry::matches_filter;
use crate::kind::Kind;
use crate::{Entry, tr};

pub const MAX_HITS: usize = 5000;
const MAX_CONTENT: u64 = 4 << 20;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub entry: Entry,
    /// The line that matched, when searching contents.
    pub line: Option<(usize, String)>,
}

/// What is written in the search field: words for the name (or the contents),
/// and `typ:pdf`, `efter:2026-06`, `före:2026`, `större:5MB`, `mindre:1GB`,
/// in Swedish or English.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub words: String,
    kinds: Vec<Kind>,
    extensions: Vec<String>,
    after: Option<SystemTime>,
    before: Option<SystemTime>,
    larger: Option<u64>,
    smaller: Option<u64>,
}

const KINDS: [(&str, Kind); 26] = [
    ("mapp", Kind::Folder),
    ("folder", Kind::Folder),
    ("bild", Kind::Image),
    ("image", Kind::Image),
    ("foto", Kind::Image),
    ("video", Kind::Video),
    ("film", Kind::Video),
    ("ljud", Kind::Audio),
    ("musik", Kind::Audio),
    ("audio", Kind::Audio),
    ("music", Kind::Audio),
    ("pdf", Kind::Pdf),
    ("dokument", Kind::Document),
    ("document", Kind::Document),
    ("kalkylblad", Kind::Sheet),
    ("spreadsheet", Kind::Sheet),
    ("presentation", Kind::Slides),
    ("arkiv", Kind::Archive),
    ("archive", Kind::Archive),
    ("kod", Kind::Code),
    ("code", Kind::Code),
    ("text", Kind::Text),
    ("typsnitt", Kind::Font),
    ("font", Kind::Font),
    ("program", Kind::Program),
    ("paket", Kind::Package),
];

/// The beginning of a day, month or year: 2026-06-01, 2026-06 or 2026.
fn date(s: &str) -> Option<SystemTime> {
    let full = match s.len() {
        4 => format!("{s}-01-01"),
        7 => format!("{s}-01"),
        _ => s.to_string(),
    };
    let d: jiff::civil::Date = full.parse().ok()?;
    Some(d.to_zoned(jiff::tz::TimeZone::system()).ok()?.timestamp().into())
}

fn size(s: &str) -> Option<u64> {
    let s = s.to_lowercase().replace(',', ".");
    let end = s.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(s.len());
    let unit = match s[end..].trim_end_matches('b') {
        "" => 1.0,
        "k" => 1e3,
        "m" => 1e6,
        "g" => 1e9,
        "t" => 1e12,
        _ => return None,
    };
    Some((s[..end].parse::<f64>().ok()? * unit) as u64)
}

impl Query {
    /// What is not understood is a word like others.
    pub fn parse(text: &str) -> Self {
        let mut q = Self::default();
        let mut words = vec![];
        for w in text.split_whitespace() {
            let Some((key, v)) = w.split_once(':').filter(|(_, v)| !v.is_empty()) else {
                words.push(w);
                continue;
            };
            let ok = match key.to_lowercase().as_str() {
                "typ" | "type" => {
                    for k in v.split(',').map(str::to_lowercase).filter(|k| !k.is_empty()) {
                        match KINDS.iter().find(|x| x.0 == k) {
                            Some(x) => q.kinds.push(x.1),
                            None => q.extensions.push(k.trim_start_matches('.').into()),
                        }
                    }
                    true
                }
                "efter" | "after" => set(&mut q.after, date(v)),
                "före" | "before" => set(&mut q.before, date(v)),
                "större" | "larger" => set(&mut q.larger, size(v)),
                "mindre" | "smaller" => set(&mut q.smaller, size(v)),
                _ => false,
            };
            if !ok {
                words.push(w);
            }
        }
        q.words = words.join(" ");
        q
    }

    fn is_empty(&self) -> bool {
        self.words.is_empty() && !self.picky()
    }

    fn picky(&self) -> bool {
        *self != Self { words: self.words.clone(), ..Self::default() }
    }

    fn suits(&self, e: &Entry) -> bool {
        let kind =
            self.kinds.is_empty() && self.extensions.is_empty() || self.kinds.contains(&e.kind) || self.extensions.contains(&e.extension());
        kind && self.after.is_none_or(|t| e.modified.is_some_and(|m| m >= t))
            && self.before.is_none_or(|t| e.modified.is_some_and(|m| m < t))
            && self.larger.is_none_or(|n| !e.is_dir() && e.size >= n)
            && self.smaller.is_none_or(|n| !e.is_dir() && e.size <= n)
    }

    /// How to write it, for the empty field.
    pub fn hint() -> &'static str {
        tr("typ:pdf  efter:2026-06  större:5MB", "type:pdf  after:2026-06  larger:5MB")
    }
}

fn set<T>(to: &mut Option<T>, v: Option<T>) -> bool {
    let ok = v.is_some();
    if ok {
        *to = v;
    }
    ok
}

/// Calls `found` with each result until everything is searched, `stop` is
/// set, or there are too many. Does not follow links to folders.
pub fn run(root: &Path, query: &str, contents: bool, hidden: bool, stop: &AtomicBool, mut found: impl FnMut(Hit)) {
    let wanted = Query::parse(query);
    let (query, picky) = (wanted.words.as_str(), wanted.picky());
    if wanted.is_empty() {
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
            if picky && !Entry::read(&path).is_ok_and(|e| wanted.suits(&e)) {
                continue;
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
    text.lines().enumerate().find(|(_, l)| l.to_lowercase().contains(&needle)).map(|(i, l)| (i + 1, l.trim().chars().take(200).collect()))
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
        assert_eq!(go("typ:md recept", false, false).len(), 1);
        assert_eq!(go("type:text större:3b", false, false)[0].entry.name, "Recept.txt");
        assert!(go("typ:txt före:2001", false, false).is_empty());
        assert_eq!(go("typ:txt efter:2001-02-03 salt", true, false).len(), 1);
        assert_eq!(go("typ:mapp", false, false).len(), 3);
        let q = Query::parse("möte 12:30 efter:snart större:2,5MB typ:bild,heic");
        assert_eq!((q.words.as_str(), q.larger, q.kinds.len(), q.extensions.len()), ("möte 12:30 efter:snart", Some(2_500_000), 1, 1));
        let mut n = 0;
        run(d.path(), "recept", false, false, &AtomicBool::new(true), |_| n += 1);
        assert_eq!(n, 0);
    }
}
