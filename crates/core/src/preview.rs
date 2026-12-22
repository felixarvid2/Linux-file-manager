//! What the preview panel shows: highlighted text, the contents of archives,
//! and facts such as image size and song title.

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use syntect::easy::HighlightLines;
use syntect::parsing::SyntaxSet;

use crate::entry::{Entry, human_size};
use crate::kind::{Kind, extension};
use crate::tr;

const MAX_BYTES: u64 = 96 << 10;
const MAX_LINES: usize = 600;

/// A coloured piece of a line.
pub type Span = ([u8; 3], String);

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Body {
    #[default]
    None,
    /// The file is longer when the flag is set.
    Text(Vec<Vec<Span>>, bool),
    /// Names and sizes.
    Archive(Vec<(String, u64)>, bool),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Preview {
    pub body: Body,
    pub facts: Vec<(&'static str, String)>,
}

/// Who owns a file, by name when it is known.
pub fn owner(p: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = p.symlink_metadata() else { return String::new() };
    let name = |file: &str, id: u32| {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        text.lines()
            .map(|l| l.split(':').collect::<Vec<_>>())
            .find(|f| f.get(2) == Some(&&*id.to_string()))
            .map_or_else(|| id.to_string(), |f| f[0].to_string())
    };
    format!("{} : {}", name("/etc/passwd", m.uid()), name("/etc/group", m.gid()))
}

/// Slow; not for the UI thread. `dark` chooses the colours of code.
pub fn load(e: &Entry, dark: bool) -> Preview {
    let mut p = Preview::default();
    match e.kind {
        Kind::Text | Kind::Code => p.body = text(&e.path, dark),
        Kind::Other if e.size > 0 => p.body = text(&e.path, dark),
        Kind::Sheet if matches!(e.extension().as_str(), "csv" | "tsv") => p.body = text(&e.path, dark),
        Kind::Archive if e.size < 2 << 30 => {
            if let Ok((v, more)) = crate::archive::list(&e.path, 300) {
                p.body = Body::Archive(v, more);
            }
        }
        Kind::Image => {
            if let Some((w, h)) = image_size(&e.path) {
                p.facts.push((tr("Mått", "Dimensions"), format!("{w} × {h}")));
            }
        }
        Kind::Audio => p.facts = song(&e.path),
        _ => {}
    }
    p
}

fn image_size(p: &Path) -> Option<(u32, u32)> {
    image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.into_dimensions().ok()
}

fn song(p: &Path) -> Vec<(&'static str, String)> {
    use lofty::file::{AudioFile, TaggedFileExt};
    use lofty::tag::Accessor;
    let mut v = Vec::new();
    let Some(f) = lofty::probe::Probe::open(p).ok().and_then(|f| f.guess_file_type().ok()).and_then(|f| f.read().ok())
    else {
        return v;
    };
    if let Some(t) = f.primary_tag().or_else(|| f.first_tag()) {
        v.extend(t.title().map(|s| (tr("Titel", "Title"), s.into_owned())));
        v.extend(t.artist().map(|s| (tr("Artist", "Artist"), s.into_owned())));
        v.extend(t.album().map(|s| (tr("Album", "Album"), s.into_owned())));
    }
    let s = f.properties().duration().as_secs();
    v.push((tr("Längd", "Length"), format!("{}:{:02}", s / 60, s % 60)));
    v
}

fn syntaxes() -> &'static SyntaxSet {
    static S: OnceLock<SyntaxSet> = OnceLock::new();
    S.get_or_init(two_face::syntax::extra_newlines)
}

fn text(p: &Path, dark: bool) -> Body {
    let mut data = Vec::new();
    // A pipe would never end; a changed file could be anything
    if !p.metadata().is_ok_and(|m| m.is_file()) {
        return Body::None;
    }
    let Ok(f) = File::open(p) else { return Body::None };
    if f.take(MAX_BYTES + 1).read_to_end(&mut data).is_err() || data.contains(&0) {
        return Body::None;
    }
    let mut more = data.len() as u64 > MAX_BYTES;
    data.truncate(MAX_BYTES as usize);
    let text = match std::str::from_utf8(&data) {
        Ok(s) => s.to_string(),
        // Cut in the middle of a letter
        Err(e) if more && e.valid_up_to() + 4 > data.len() => String::from_utf8_lossy(&data[..e.valid_up_to()]).into(),
        // Latin-1, or not text at all
        Err(_) if data.iter().filter(|b| **b < 32 && !matches!(b, b'\n' | b'\r' | b'\t' | 27)).count() == 0 => {
            data.iter().map(|b| *b as char).collect()
        }
        Err(_) => return Body::None,
    };
    let set = syntaxes();
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    let syntax = set
        .find_syntax_by_extension(&extension(&name))
        .or_else(|| set.find_syntax_by_extension(&name))
        .or_else(|| set.find_syntax_by_first_line(&text))
        .unwrap_or_else(|| set.find_syntax_plain_text());
    static THEMES: OnceLock<two_face::theme::EmbeddedLazyThemeSet> = OnceLock::new();
    let themes = THEMES.get_or_init(two_face::theme::extra);
    let theme = themes.get(if dark {
        two_face::theme::EmbeddedThemeName::OneHalfDark
    } else {
        two_face::theme::EmbeddedThemeName::OneHalfLight
    });
    let mut h = HighlightLines::new(syntax, theme);
    let mut lines = Vec::new();
    for line in text.split_inclusive('\n') {
        if lines.len() == MAX_LINES {
            more = true;
            break;
        }
        // Very long lines (minified files) are cut and not coloured
        let line: String = if line.len() > 2000 { line.chars().take(400).collect::<String>() + "\n" } else { line.into() };
        let spans = h.highlight_line(&line, set).unwrap_or_default();
        lines.push(
            spans
                .into_iter()
                .map(|(s, t)| {
                    let c = s.foreground;
                    ([c.r, c.g, c.b], t.trim_end_matches(['\n', '\r']).replace('\t', "    "))
                })
                .filter(|(_, t)| !t.is_empty())
                .collect(),
        );
    }
    Body::Text(lines, more)
}

/// Size, files and folders under `dir`, counted until `stop`.
pub fn folder_size(dir: &Path, stop: &AtomicBool) -> Option<(u64, usize, usize)> {
    let (mut size, mut files, mut dirs) = (0, 0, 0);
    for e in walkdir::WalkDir::new(dir).min_depth(1).same_file_system(true).into_iter().flatten() {
        if stop.load(Relaxed) {
            return None;
        }
        if e.file_type().is_dir() {
            dirs += 1;
        } else {
            files += 1;
            size += e.metadata().map_or(0, |m| m.len());
        }
    }
    Some((size, files, dirs))
}

/// "1,2 GB, 340 filer"
pub fn folder_size_text((size, files, _): (u64, usize, usize)) -> String {
    let word = if files == 1 { tr("fil", "file") } else { tr("filer", "files") };
    format!("{}, {files} {word}", human_size(size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn load_text(name: &str, data: &[u8]) -> Body {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(name);
        fs::write(&p, data).unwrap();
        load(&Entry::read(&p).unwrap(), true).body
    }

    #[test]
    fn colours_code() {
        for (name, code) in [("a.rs", "fn main() { let x = \"å\"; }\n"), ("b.toml", "[a]\nb = 1\n"), ("Makefile", "all:\n\techo hej\n")] {
            let Body::Text(lines, false) = load_text(name, code.as_bytes()) else { panic!("{name}") };
            let colours: std::collections::HashSet<_> = lines.iter().flatten().map(|s| s.0).collect();
            assert!(colours.len() > 1, "{name}");
            let all: String = lines[0].iter().map(|s| s.1.as_str()).collect();
            assert_eq!(all, code.lines().next().unwrap());
        }
    }

    #[test]
    fn odd_files() {
        assert_eq!(load_text("a.txt", b"a\0b"), Body::None);
        assert!(matches!(load_text("latin.txt", b"r\xe4ksm\xf6rg\xe5s"), Body::Text(l, false) if l[0][0].1 == "räksmörgås"));
        assert!(matches!(load_text("lång.txt", "å\n".repeat(90_000).as_bytes()), Body::Text(l, true) if l.len() == MAX_LINES));
        // cut exactly inside a two-byte letter
        let mut v = vec![b'a'; MAX_BYTES as usize - 1];
        v.extend("åååå".as_bytes());
        assert!(matches!(load_text("kant.txt", &v), Body::Text(_, true)));
        assert!(matches!(load_text("tom.txt", b""), Body::Text(l, false) if l.is_empty()));
    }

    #[test]
    fn counts_folders() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("a")).unwrap();
        fs::write(d.path().join("a/b"), "12345").unwrap();
        assert_eq!(folder_size(d.path(), &AtomicBool::new(false)), Some((5, 1, 1)));
        assert_eq!(folder_size(d.path(), &AtomicBool::new(true)), None);
    }
}
