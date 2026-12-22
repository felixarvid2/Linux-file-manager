//! Coloured tags. They are stored on the file itself, in the extended
//! attribute `user.xdg.tags`, the same as Dolphin uses, so they follow the
//! file when it is moved and are seen by other programs. A small index of
//! tagged paths makes "show everything tagged X" fast.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const ATTR: &str = "user.xdg.tags";

/// The built-in tags: stored name, Swedish, English, colour.
pub const TAGS: [(&str, &str, &str, [u8; 3]); 7] = [
    ("red", "Röd", "Red", [0xF2, 0x5C, 0x5C]),
    ("orange", "Orange", "Orange", [0xF5, 0x94, 0x3D]),
    ("yellow", "Gul", "Yellow", [0xEB, 0xC2, 0x3B]),
    ("green", "Grön", "Green", [0x4F, 0xBF, 0x6B]),
    ("blue", "Blå", "Blue", [0x4A, 0x9B, 0xF0]),
    ("purple", "Lila", "Purple", [0xA9, 0x76, 0xF0]),
    ("grey", "Grå", "Grey", [0x9A, 0xA0, 0xA8]),
];

pub fn color(tag: &str) -> [u8; 3] {
    TAGS.iter().find(|t| t.0 == tag).map_or([0x9A, 0xA0, 0xA8], |t| t.3)
}

pub fn label(tag: &str) -> &str {
    match TAGS.iter().find(|t| t.0 == tag) {
        Some(t) if crate::sv() => t.1,
        Some(t) => t.2,
        None => tag,
    }
}

pub fn read(path: &Path) -> Vec<String> {
    let mut buf = vec![0u8; 1024];
    let Ok(n) = rustix::fs::getxattr(path, ATTR, &mut buf[..]) else { return Vec::new() };
    String::from_utf8_lossy(&buf[..n])
        .split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(String::from)
        .collect()
}

pub fn write(path: &Path, tags: &[String]) -> io::Result<()> {
    if tags.is_empty() {
        return match rustix::fs::removexattr(path, ATTR) {
            Ok(()) | Err(rustix::io::Errno::NODATA) => Ok(()),
            Err(e) => Err(e.into()),
        };
    }
    rustix::fs::setxattr(path, ATTR, tags.join(",").as_bytes(), rustix::fs::XattrFlags::empty())?;
    Ok(())
}

/// Adds the tag if any of the files lacks it, otherwise removes it from all.
pub fn toggle(paths: &[PathBuf], tag: &str) -> io::Result<()> {
    let add = paths.iter().any(|p| !read(p).iter().any(|t| t == tag));
    for p in paths {
        let mut tags = read(p);
        tags.retain(|t| t != tag);
        if add {
            tags.push(tag.into());
        }
        write(p, &tags)?;
    }
    Ok(())
}

/// Where tagged files were last seen. The attribute on the file decides; an
/// entry that no longer matches is dropped when the tag is shown.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Index {
    file: PathBuf,
    map: BTreeMap<String, BTreeSet<PathBuf>>,
}

impl Index {
    pub fn load(file: PathBuf) -> Self {
        let map = fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, map }
    }

    /// Records the tags a file has now. Returns whether anything changed.
    pub fn note(&mut self, path: &Path, tags: &[String]) -> bool {
        let mut changed = false;
        for (tag, set) in &mut self.map {
            if !tags.contains(tag) {
                changed |= set.remove(path);
            }
        }
        for tag in tags {
            changed |= self.map.entry(tag.clone()).or_default().insert(path.to_path_buf());
        }
        self.map.retain(|_, set| !set.is_empty());
        changed
    }

    pub fn save(&self) {
        crate::config::write_atomic(&self.file, &serde_json::to_vec(&self.map).unwrap_or_default());
    }

    pub fn paths(&self, tag: &str) -> Vec<PathBuf> {
        self.map.get(tag).map(|s| s.iter().cloned().collect()).unwrap_or_default()
    }

    /// Tags in use, in the order of `TAGS` and then others by name.
    pub fn used(&self) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().cloned().collect();
        v.sort_by_key(|t| (TAGS.iter().position(|x| x.0 == t).unwrap_or(99), t.clone()));
        v
    }
}

/// The files that really have the tag.
pub fn existing(paths: Vec<PathBuf>, tag: &str) -> Vec<PathBuf> {
    paths.into_iter().filter(|p| read(p).iter().any(|t| t == tag)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_the_file_and_in_the_index() {
        // tmpfs has user xattrs only since Linux 6.6, so skip where it fails
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        fs::write(&a, "").unwrap();
        fs::write(&b, "").unwrap();
        if write(&a, &["red".into()]).is_err() {
            eprintln!("no xattrs here");
            return;
        }
        assert_eq!(read(&a), ["red"]);
        toggle(&[a.clone(), b.clone()], "red").unwrap(); // b lacked it: both get it
        assert_eq!((read(&a), read(&b)), (vec!["red".to_string()], vec!["red".to_string()]));
        toggle(&[a.clone(), b.clone()], "red").unwrap();
        assert!(read(&a).is_empty() && read(&b).is_empty());
        write(&a, &[]).unwrap(); // removing twice is fine

        let mut ix = Index::load(d.path().join("ix/tags.json"));
        assert!(ix.note(&a, &["blue".into()]));
        assert!(!ix.note(&a, &["blue".into()]));
        ix.save();
        let again = Index::load(d.path().join("ix/tags.json"));
        assert_eq!(again.paths("blue"), [a.clone()]);
        assert!(existing(again.paths("blue"), "blue").is_empty()); // the file has no tag
        assert!(ix.note(&a, &[]));
        assert!(ix.used().is_empty());
    }
}
