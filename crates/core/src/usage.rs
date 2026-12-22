//! Disk usage: how much each thing in a folder takes, drawn as a treemap
//! (as in Filelight and Baobab, but where you already are).

use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use crate::kind::{self, Kind};

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    /// What takes the most space in a folder; for files the same as `kind`.
    pub mostly: Kind,
    pub size: u64,
    /// What lies directly in a folder, largest first; not the smallest.
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: String,
    pub folder: bool,
    pub mostly: Kind,
    pub size: u64,
}

/// How many parts of a folder are kept.
const PARTS: usize = 60;

fn largest(kinds: HashMap<Kind, u64>, or: Kind) -> Kind {
    kinds.into_iter().max_by_key(|(k, n)| (*n, *k as u8)).map_or(or, |(k, _)| k)
}

/// The space on disk of everything directly in `dir`, largest first. Hard
/// links count once; other file systems are not entered.
pub fn scan(dir: &Path, stop: &AtomicBool, counted: &AtomicU64) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let Ok(items) = std::fs::read_dir(dir) else { return out };
    let device = dir.metadata().map(|m| m.dev()).ok();
    for item in items.flatten() {
        let path = item.path();
        let Ok(meta) = path.symlink_metadata() else { continue };
        if device.is_some_and(|d| d != meta.dev()) {
            continue;
        }
        let mut size = 0;
        let mut kinds: HashMap<Kind, u64> = HashMap::new();
        // Everything in one part comes before the next
        let mut parts: Vec<(Part, HashMap<Kind, u64>)> = vec![];
        for e in walkdir::WalkDir::new(&path).same_file_system(true).into_iter().flatten() {
            if stop.load(Relaxed) {
                return Vec::new();
            }
            if e.depth() == 1 {
                let folder = e.file_type().is_dir();
                let part = Part { name: e.file_name().to_string_lossy().into_owned(), folder, mostly: Kind::Folder, size: 0 };
                parts.push((part, HashMap::new()));
            }
            let Ok(m) = e.metadata() else { continue };
            if m.nlink() > 1 && !m.is_dir() && !seen.insert((m.dev(), m.ino())) {
                continue;
            }
            let blocks = m.blocks() * 512;
            size += blocks;
            let of = (!m.is_dir() && meta.is_dir()).then(|| kind::of_file(&e.file_name().to_string_lossy(), false));
            if let Some(k) = of {
                *kinds.entry(k).or_default() += blocks;
            }
            if let Some((part, inner)) = parts.last_mut() {
                part.size += blocks;
                if let Some(k) = of {
                    *inner.entry(k).or_default() += blocks;
                }
            }
            counted.fetch_add(1, Relaxed);
        }
        let name = item.file_name().to_string_lossy().into_owned();
        let kind = if meta.is_dir() { Kind::Folder } else { kind::of_file(&name, false) };
        let mostly = largest(kinds, kind);
        let mut parts: Vec<Part> = parts.into_iter().map(|(p, k)| Part { mostly: largest(k, p.mostly), ..p }).collect();
        parts.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        parts.truncate(PARTS);
        out.push(Item { path, name, kind, mostly, size, parts });
    }
    out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Areas in proportion to the sizes (largest first), as square as possible:
/// Bruls, Huizing and van Wijk's squarified treemap.
pub fn treemap(sizes: &[u64], area: Rect) -> Vec<Rect> {
    let total: f64 = sizes.iter().map(|s| *s as f64).sum();
    let mut out = Vec::with_capacity(sizes.len());
    if total <= 0.0 || area.w <= 0.0 || area.h <= 0.0 {
        return out;
    }
    let scale = f64::from(area.w) * f64::from(area.h) / total;
    let areas: Vec<f64> = sizes.iter().map(|s| *s as f64 * scale).collect();
    let (mut x, mut y, mut w, mut h) = (f64::from(area.x), f64::from(area.y), f64::from(area.w), f64::from(area.h));
    let worst = |row: &[f64], side: f64| {
        let sum: f64 = row.iter().sum();
        let (max, min) = row.iter().fold((0f64, f64::MAX), |(a, b), v| (a.max(*v), b.min(*v)));
        (side * side * max / (sum * sum)).max(sum * sum / (side * side * min.max(1e-9)))
    };
    let mut i = 0;
    while i < areas.len() {
        let side = w.min(h).max(1e-6);
        let mut n = 1;
        while i + n < areas.len() && worst(&areas[i..=i + n], side) <= worst(&areas[i..i + n], side) {
            n += 1;
        }
        let row = &areas[i..i + n];
        let thick = row.iter().sum::<f64>() / side;
        let mut along = 0.0;
        for a in row {
            let len = if thick > 0.0 { a / thick } else { 0.0 };
            let (rx, ry, rw, rh) = if w >= h { (x, y + along, thick, len) } else { (x + along, y, len, thick) };
            out.push(Rect { x: rx as f32, y: ry as f32, w: rw as f32, h: rh as f32 });
            along += len;
        }
        if w >= h {
            x += thick;
            w -= thick;
        } else {
            y += thick;
            h -= thick;
        }
        i += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn treemap_fills_the_area() {
        let area = Rect { x: 10.0, y: 5.0, w: 600.0, h: 400.0 };
        let sizes = [600, 600, 400, 300, 200, 200, 100, 0];
        let v = treemap(&sizes, area);
        assert_eq!(v.len(), sizes.len());
        let sum: f32 = v.iter().map(|r| r.w * r.h).sum();
        assert!((sum - 240_000.0).abs() < 10.0);
        for (r, s) in v.iter().zip(sizes) {
            assert!((r.w * r.h - s as f32 * 100.0).abs() < 1.0);
            assert!(r.x >= 9.9 && r.y >= 4.9 && r.x + r.w <= 610.1 && r.y + r.h <= 405.1, "{r:?}");
            if s > 0 {
                assert!((r.w / r.h).max(r.h / r.w) < 4.0, "{r:?}");
            }
        }
        assert!(treemap(&[], area).is_empty() && treemap(&[0, 0], area).is_empty());
    }

    #[test]
    fn folders_say_what_they_hold() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("m/djupt")).unwrap();
        std::fs::create_dir(d.path().join("tom")).unwrap();
        std::fs::write(d.path().join("m/a.txt"), vec![1u8; 9_000]).unwrap();
        std::fs::write(d.path().join("m/djupt/b.mp3"), vec![1u8; 90_000]).unwrap();
        let v = scan(d.path(), &AtomicBool::new(false), &AtomicU64::new(0));
        assert_eq!((v[0].kind, v[0].mostly), (Kind::Folder, Kind::Audio));
        assert_eq!(v[1].mostly, Kind::Folder);
        let parts: Vec<_> = v[0].parts.iter().map(|p| (p.name.as_str(), p.folder, p.mostly)).collect();
        assert_eq!(parts, [("djupt", true, Kind::Audio), ("a.txt", false, Kind::Text)]);
        assert!(v[0].parts.iter().map(|p| p.size).sum::<u64>() <= v[0].size);
        assert!(v[1].parts.is_empty());
    }

    #[test]
    fn hard_links_once() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("m")).unwrap();
        std::fs::write(d.path().join("m/a"), vec![1u8; 100_000]).unwrap();
        std::fs::hard_link(d.path().join("m/a"), d.path().join("m/b")).unwrap();
        let v = scan(d.path(), &AtomicBool::new(false), &AtomicU64::new(0));
        assert_eq!(v.len(), 1);
        assert!((100_000..190_000).contains(&v[0].size), "{}", v[0].size);
    }
}
