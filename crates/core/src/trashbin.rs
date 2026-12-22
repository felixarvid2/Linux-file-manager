//! The trash can, on top of the `trash` crate (the freedesktop.org
//! specification, so it is shared with every other file manager).

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub use trash::TrashItem;
use trash::os_limited;

/// What is in the trash, newest first.
pub fn list() -> Result<Vec<TrashItem>, String> {
    let mut v = os_limited::list().map_err(|e| e.to_string())?;
    v.sort_by_key(|i| std::cmp::Reverse(i.time_deleted));
    Ok(v)
}

pub fn count() -> usize {
    os_limited::list().map_or(0, |v| v.len())
}

/// Remembers what was already in the trash, so that afterwards the items
/// this program put there can be told apart (the crate does not say).
pub struct Watch(HashSet<OsString>);

impl Watch {
    pub fn start() -> Self {
        Self(os_limited::list().map(|v| v.into_iter().map(|i| i.id).collect()).unwrap_or_default())
    }

    /// The items trashed since the start that came from these paths.
    pub fn finish(self, paths: &[PathBuf]) -> Vec<TrashItem> {
        let wanted: HashSet<PathBuf> = paths.iter().map(|p| resolve_parent(p)).collect();
        os_limited::list()
            .unwrap_or_default()
            .into_iter()
            .filter(|i| !self.0.contains(&i.id) && wanted.contains(&resolve_parent(&i.original_path())))
            .collect()
    }
}

/// The path with symlinks resolved in the folder but not in the last part:
/// that is how the trash records where something came from.
pub fn resolve_parent(p: &Path) -> PathBuf {
    match (p.parent().and_then(|d| d.canonicalize().ok()), p.file_name()) {
        (Some(d), Some(n)) => d.join(n),
        _ => p.to_path_buf(),
    }
}

/// Where the trashed file itself lies (for its icon and preview).
pub fn stored_path(item: &TrashItem) -> Option<PathBuf> {
    let info = Path::new(&item.id);
    Some(info.parent()?.parent()?.join("files").join(info.file_stem()?))
}

pub fn put(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|e| e.to_string())
}

/// Puts items back. Never overwrites: what is in the way is an error.
pub fn restore(items: Vec<TrashItem>) -> (Vec<PathBuf>, Vec<String>) {
    let (mut done, mut errors) = (Vec::new(), Vec::new());
    for item in items {
        let to = item.original_path();
        if to.symlink_metadata().is_ok() {
            errors.push(format!("{}: {}", to.display(), crate::tr("finns redan", "already exists")));
            continue;
        }
        if let Some(d) = to.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match os_limited::restore_all([item]) {
            Ok(()) => done.push(to),
            Err(e) => errors.push(format!("{}: {e}", to.display())),
        }
    }
    (done, errors)
}

pub fn purge(items: Vec<TrashItem>) -> Result<(), String> {
    os_limited::purge_all(items).map_err(|e| e.to_string())
}
