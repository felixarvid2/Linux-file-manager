//! What differs between two versions of a text, line by line.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use similar::{Algorithm, ChangeTag, TextDiff};

const MAX_BYTES: u64 = 1 << 20;
const MAX_LINES: usize = 800;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Same,
    /// Only in the old text.
    Old,
    /// Only in the new text.
    New,
    /// Lines that are the same have been left out here.
    Gap,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Diff {
    pub lines: Vec<(Mark, String)>,
    pub old: usize,
    pub new: usize,
    /// There is more than is shown.
    pub more: bool,
}

/// The text of a file, or None if it is not text or too long to compare.
pub fn text(p: &Path) -> Option<String> {
    let m = p.metadata().ok()?;
    if !m.is_file() || m.len() > MAX_BYTES {
        return None;
    }
    let mut data = Vec::new();
    File::open(p).ok()?.take(MAX_BYTES + 1).read_to_end(&mut data).ok()?;
    if data.contains(&0) { None } else { String::from_utf8(data).ok() }
}

/// With two lines of what is around each change.
pub fn lines(old: &str, new: &str) -> Diff {
    let d = TextDiff::configure().algorithm(Algorithm::Patience).timeout(std::time::Duration::from_secs(2)).diff_lines(old, new);
    let mut out = Diff::default();
    for (i, group) in d.grouped_ops(2).iter().enumerate() {
        if i > 0 {
            out.lines.push((Mark::Gap, String::new()));
        }
        for c in group.iter().flat_map(|op| d.iter_changes(op)) {
            let mark = match c.tag() {
                ChangeTag::Equal => Mark::Same,
                ChangeTag::Delete => Mark::Old,
                ChangeTag::Insert => Mark::New,
            };
            out.old += usize::from(mark == Mark::Old);
            out.new += usize::from(mark == Mark::New);
            if out.lines.len() < MAX_LINES {
                let line: String = c.value().trim_end_matches(['\n', '\r']).chars().take(400).collect();
                out.lines.push((mark, line.replace('\t', "    ")));
            } else {
                out.more = true;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_new_lines_with_a_little_around_them() {
        let old: String = (1..=20).map(|i| format!("rad {i}\n")).collect();
        let new = old.replace("rad 3\n", "rad tre\n").replace("rad 18\n", "rad 18\ntill\n");
        let d = lines(&old, &new);
        assert_eq!((d.old, d.new, d.more), (1, 2, false));
        let marks: Vec<_> = d.lines.iter().map(|l| l.0).collect();
        use Mark::*;
        assert_eq!(marks, [Same, Same, Old, New, Same, Same, Gap, Same, Same, New, Same, Same]);
        assert_eq!(d.lines[2].1, "rad 3");
        assert_eq!(lines(&old, &old), Diff::default());
    }

    #[test]
    fn only_text() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x");
        std::fs::write(&p, "å\n").unwrap();
        assert_eq!(text(&p).as_deref(), Some("å\n"));
        std::fs::write(&p, b"a\0b").unwrap();
        assert_eq!(text(&p), None);
        std::fs::write(&p, vec![b'a'; MAX_BYTES as usize + 1]).unwrap();
        assert_eq!(text(&p), None);
        assert_eq!(text(d.path()), None);
    }
}
