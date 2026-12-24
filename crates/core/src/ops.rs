//! Copying, moving, renaming, trashing and deleting, with progress, cancel
//! and undo.
//!
//! The rules that keep files safe:
//! - A file is copied to a temporary name and renamed when it is complete,
//!   so a cancelled or failed copy never leaves half a file under its name.
//! - Nothing is overwritten unless `OnConflict::Replace` was chosen, and what
//!   is replaced goes to the trash, so that can be undone too.
//! - Moving to another disk deletes exactly the files that were copied, after
//!   everything has been copied.

use std::fs::{self, File, FileTimes, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;

use crate::trashbin::{self, TrashItem};
use crate::{tags, tr};

/// Shared between the thread doing the work and the progress display.
#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub cancelled: AtomicBool,
    pub current: Mutex<String>,
}

impl Progress {
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed);
    }

    pub fn fraction(&self) -> f32 {
        let total = self.total.load(Relaxed);
        if total == 0 { 0.0 } else { (self.done.load(Relaxed) as f64 / total as f64).min(1.0) as f32 }
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn at(&self, p: &Path) {
        if let (Ok(mut s), Some(n)) = (self.current.lock(), p.file_name()) {
            *s = n.to_string_lossy().into_owned();
        }
    }

    pub(crate) fn check(&self) -> io::Result<()> {
        if self.cancelled.load(Relaxed) { Err(io::Error::new(io::ErrorKind::Interrupted, tr("avbrutet", "cancelled"))) } else { Ok(()) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnConflict {
    Skip,
    Replace,
    KeepBoth,
}

/// What an operation changed. Undoing one gives the change that redoes it.
#[derive(Debug, Clone)]
pub enum Change {
    /// (from, to)
    Moved(Vec<(PathBuf, PathBuf)>),
    Created(Vec<PathBuf>),
    Trashed(Vec<TrashItem>),
    /// The tags that files had before.
    Tagged(Vec<(PathBuf, Vec<String>)>),
    /// In the order they were made.
    Several(Vec<Change>),
}

impl Change {
    fn is_empty(&self) -> bool {
        match self {
            Change::Moved(v) => v.is_empty(),
            Change::Created(v) => v.is_empty(),
            Change::Trashed(v) => v.is_empty(),
            Change::Tagged(v) => v.is_empty(),
            Change::Several(v) => v.iter().all(Change::is_empty),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub change: Option<Change>,
    pub errors: Vec<String>,
    /// The files as they are called now, to be selected in the view.
    pub results: Vec<PathBuf>,
}

/// The names in `dest` that `sources` would collide with.
pub fn conflicts(sources: &[PathBuf], dest: &Path) -> Vec<PathBuf> {
    sources
        .iter()
        .filter_map(|s| Some((s, dest.join(s.file_name()?))))
        .filter(|(s, to)| exists(to) && !same_place(s, to))
        .map(|(_, to)| to)
        .collect()
}

fn exists(p: &Path) -> bool {
    p.symlink_metadata().is_ok()
}

fn same_place(a: &Path, b: &Path) -> bool {
    trashbin::resolve_parent(a) == trashbin::resolve_parent(b)
}

/// `dir` or something in it.
fn is_inside(path: &Path, dir: &Path) -> bool {
    trashbin::resolve_parent(path).starts_with(trashbin::resolve_parent(dir))
}

/// "bild.jpg" → "bild (kopia).jpg", "bild (kopia 2).jpg"… the first free one.
pub fn free_copy_name(path: &Path) -> PathBuf {
    let word = tr("kopia", "copy");
    numbered(path, |stem, n| if n == 1 { format!("{stem} ({word})") } else { format!("{stem} ({word} {n})") })
}

/// "Ny mapp", "Ny mapp 2"…
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if exists(&p) { numbered(&p, |stem, n| format!("{stem} {}", n + 1)) } else { p }
}

fn numbered(path: &Path, f: impl Fn(&str, usize) -> String) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let is_dir = path.is_dir();
    let ext = if is_dir { String::new() } else { crate::kind::extension(&name) };
    let (stem, ext) = if ext.is_empty() { (name.as_ref(), "") } else { name.split_at(name.len() - ext.len() - 1) };
    (1..).map(|n| path.with_file_name(f(stem, n) + ext)).find(|p| !exists(p)).expect("endless")
}

/// Renames without ever replacing something.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // File systems without the flag (some network and FUSE ones)
        Err(Errno::INVAL | Errno::NOSYS | Errno::OPNOTSUPP) => {
            if is_inside(to, from) && !same_place(from, to) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            if exists(to) {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(from, to)
        }
        Err(e) => Err(e.into()),
    }
}

struct Worker<'a> {
    progress: &'a Progress,
    policy: OnConflict,
    /// Files that are the same as those there already are left alone.
    leave_same: bool,
    created: Vec<PathBuf>,
    moved: Vec<(PathBuf, PathBuf)>,
    /// Replaced files that went to the trash.
    replaced: Vec<PathBuf>,
    watch: Option<trashbin::Watch>,
    errors: Vec<String>,
    results: Vec<PathBuf>,
}

impl<'a> Worker<'a> {
    fn new(progress: &'a Progress, policy: OnConflict) -> Self {
        Self {
            progress,
            policy,
            leave_same: false,
            created: Vec::new(),
            moved: Vec::new(),
            replaced: Vec::new(),
            watch: None,
            errors: Vec::new(),
            results: Vec::new(),
        }
    }

    fn fail(&mut self, p: &Path, e: &io::Error) {
        // One line for the cancel, not one per remaining file
        if !(e.kind() == io::ErrorKind::Interrupted && self.progress.cancelled.load(Relaxed)) {
            self.errors.push(format!("{}: {}", p.file_name().unwrap_or(p.as_os_str()).to_string_lossy(), explain(e)));
        }
    }

    fn put_in_trash(&mut self, p: &Path) -> Result<(), String> {
        #[cfg(test)]
        if tests::NO_TRASH.get() {
            return Err("no trash".into());
        }
        self.watch.get_or_insert_with(trashbin::Watch::start);
        trashbin::put(p)?;
        self.replaced.push(p.to_path_buf());
        Ok(())
    }

    /// Makes a folder and those it is in, as far as they are missing.
    fn make_folder(&mut self, p: &Path) -> io::Result<()> {
        if p.is_dir() {
            return Ok(());
        }
        let first = p.ancestors().take_while(|a| !exists(a)).last().unwrap_or(p).to_path_buf();
        fs::create_dir_all(p)?;
        // What is in a new folder comes and goes with it
        if !self.created.iter().any(|c| first.starts_with(c)) {
            self.created.push(first);
        }
        Ok(())
    }

    fn finish(self) -> Outcome {
        let mut parts = Vec::new();
        if let Some(w) = self.watch {
            parts.push(Change::Trashed(w.finish(&self.replaced)));
        }
        parts.push(Change::Created(self.created));
        parts.push(Change::Moved(self.moved));
        parts.retain(|c| !c.is_empty());
        let change = if parts.len() > 1 { Some(Change::Several(parts)) } else { parts.pop() };
        Outcome { change, errors: self.errors, results: self.results }
    }

    /// Where `src` should go, or None to leave it. `merge` is true when both
    /// are folders and the contents should be put together.
    fn target(&mut self, src: &Path, to: PathBuf) -> io::Result<Option<(PathBuf, bool)>> {
        let Ok(there) = to.symlink_metadata() else { return Ok(Some((to, false))) };
        if self.leave_same {
            let m = src.symlink_metadata()?;
            if m.is_file() && there.is_file() && m.len() == there.len() && m.modified().ok() == there.modified().ok() {
                self.progress.done.fetch_add(m.len(), Relaxed);
                return Ok(None);
            }
        } else if same_place(src, &to) {
            return Ok(Some((free_copy_name(&to), false)));
        }
        match self.policy {
            OnConflict::Skip => Ok(None),
            OnConflict::KeepBoth => Ok(Some((free_copy_name(&to), false))),
            OnConflict::Replace => {
                let here_dir = src.symlink_metadata()?.is_dir();
                if here_dir && there.is_dir() {
                    return Ok(Some((to, true)));
                }
                if there.is_dir() {
                    return Err(io::Error::other(tr("en mapp har samma namn", "a folder has the same name")));
                }
                Ok(Some((to, false)))
            }
        }
    }

    /// Puts the finished temporary file in place.
    fn place(&mut self, tmp: &Path, to: &Path) -> io::Result<()> {
        if exists(to) {
            if self.policy != OnConflict::Replace {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            if self.put_in_trash(to).is_err() {
                // No trash on this file system: replace it, as was asked
                return fs::rename(tmp, to);
            }
        }
        rename_noreplace(tmp, to)
    }

    /// Copies one file, link or folder with everything in it to exactly `to`.
    /// `sources` collects what was copied, for a move to delete afterwards.
    fn copy(&mut self, src: &Path, to: &Path, merge: bool, record: bool, sources: &mut Vec<PathBuf>) {
        let result = self.progress.check().and_then(|()| self.copy_inner(src, to, merge, record, sources));
        if let Err(e) = result {
            self.fail(src, &e);
        }
    }

    fn copy_inner(&mut self, src: &Path, to: &Path, merge: bool, record: bool, sources: &mut Vec<PathBuf>) -> io::Result<()> {
        let meta = src.symlink_metadata()?;
        let kind = meta.file_type();
        self.progress.at(src);
        if kind.is_dir() {
            if !merge {
                if exists(to) && self.put_in_trash(to).is_err() {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                fs::create_dir(to)?;
                if record {
                    self.created.push(to.to_path_buf());
                }
            }
            let mut names: Vec<_> = fs::read_dir(src)?.collect::<io::Result<Vec<_>>>()?;
            names.sort_by_key(fs::DirEntry::file_name);
            for item in names {
                let (from, dest) = (item.path(), to.join(item.file_name()));
                if merge {
                    match self.target(&from, dest) {
                        Ok(Some((dest, merge))) => self.copy(&from, &dest, merge, record, sources),
                        Ok(None) => {}
                        Err(e) => self.fail(&from, &e),
                    }
                } else {
                    self.copy(&from, &dest, false, false, sources);
                }
            }
            if !merge {
                copy_xattrs(src, to);
                fs::set_permissions(to, fs::Permissions::from_mode(meta.permissions().mode() & 0o777))?;
                if let (Ok(m), Ok(f)) = (meta.modified(), File::open(to)) {
                    let _ = f.set_modified(m);
                }
            }
            sources.push(src.to_path_buf());
            return Ok(());
        }
        if !kind.is_file() && !kind.is_symlink() {
            return Err(io::Error::other(tr(
                "är en enhet, sockel eller pipe och kopieras inte",
                "is a device, socket or pipe and is not copied",
            )));
        }
        let tmp = temp_name(to);
        let result = if kind.is_symlink() { symlink(fs::read_link(src)?, &tmp) } else { copy_data(src, &tmp, &meta, self.progress) };
        if let Err(e) = result.and_then(|()| self.place(&tmp, to)) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        if record {
            self.created.push(to.to_path_buf());
        }
        sources.push(src.to_path_buf());
        Ok(())
    }

    fn move_to(&mut self, src: &Path, to: &Path, merge: bool) -> io::Result<()> {
        self.progress.check()?;
        self.progress.at(src);
        if merge {
            for item in fs::read_dir(src)?.collect::<io::Result<Vec<_>>>()? {
                let from = item.path();
                let r = self.target(&from, to.join(item.file_name()));
                match r.and_then(|t| t.map_or(Ok(()), |(dest, merge)| self.move_to(&from, &dest, merge))) {
                    Ok(()) => {}
                    Err(e) => self.fail(&from, &e),
                }
            }
            // Stays if something was skipped or failed
            let _ = fs::remove_dir(src);
            return Ok(());
        }
        let is_dir = src.symlink_metadata()?.is_dir();
        // No trash on this file system: the old file is replaced, as was
        // asked, but not before the new one is ready to take its place
        let over = exists(to) && self.policy == OnConflict::Replace && self.put_in_trash(to).is_err();
        if over && is_dir {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let renamed = if over { fs::rename(src, to) } else { rename_noreplace(src, to) };
        match renamed {
            Ok(()) => {
                self.progress.done.fetch_add(tree_size(to), Relaxed);
            }
            Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
                let before = self.errors.len();
                let (mut sources, made) = (Vec::new(), self.created.len());
                self.copy(src, to, false, true, &mut sources);
                let made_it = self.created.len() > made;
                self.created.truncate(made); // it counts as moved, not created
                // A single file is there in full or not at all
                let whole = !is_dir && made_it;
                if self.errors.len() > before || (self.progress.cancelled.load(Relaxed) && !whole) {
                    // Keep the original; take away the incomplete copy, but
                    // only if it is ours
                    if made_it {
                        let _ = remove_tree(to);
                    }
                    self.progress.check()?;
                    return Ok(());
                }
                // A USB drive can be pulled out, or turn out to be full or
                // broken, long after the last write: the original goes only
                // when the copy is really on the disk
                if let Err(e) = File::open(to.parent().unwrap_or(to)).and_then(|d| Ok(rustix::fs::syncfs(&d)?))
                    && e.kind() != io::ErrorKind::PermissionDenied
                {
                    self.created.push(to.to_path_buf());
                    return Err(e);
                }
                // Contents come before their folder in `sources`
                for s in sources {
                    let r = if s.symlink_metadata()?.is_dir() { fs::remove_dir(&s) } else { fs::remove_file(&s) };
                    if let Err(e) = r {
                        self.fail(&s, &e);
                    }
                }
            }
            Err(e) => return Err(e),
        }
        self.moved.push((src.to_path_buf(), to.to_path_buf()));
        Ok(())
    }
}

/// Why it did not work, in words.
pub fn explain(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::PermissionDenied => tr("åtkomst nekad", "permission denied").into(),
        io::ErrorKind::AlreadyExists => tr("finns redan", "already exists").into(),
        io::ErrorKind::NotFound => tr("finns inte", "does not exist").into(),
        io::ErrorKind::StorageFull => tr("disken är full", "the disk is full").into(),
        io::ErrorKind::ReadOnlyFilesystem => tr("disken är skrivskyddad", "the disk is read-only").into(),
        _ => e.to_string(),
    }
}

/// A free hidden name in the same folder.
fn temp_name(to: &Path) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Relaxed);
    to.with_file_name(format!(".stowfold-{}-{n}.part", std::process::id()))
}

fn copy_data(src: &Path, tmp: &Path, meta: &fs::Metadata, progress: &Progress) -> io::Result<()> {
    let mut from = File::open(src)?;
    let mut to = OpenOptions::new().write(true).create_new(true).mode(0o600).open(tmp)?;
    // On btrfs and xfs the copy shares its data with the original: at once,
    // and without using space until one of them changes.
    if rustix::fs::ioctl_ficlone(&to, &from).is_ok() {
        progress.done.fetch_add(meta.len(), Relaxed);
    } else {
        let mut buf = vec![0u8; 1 << 20];
        loop {
            progress.check()?;
            let n = match from.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            to.write_all(&buf[..n])?;
            progress.done.fetch_add(n as u64, Relaxed);
        }
    }
    copy_xattrs(src, tmp);
    // FAT and some network disks have neither permissions nor exact times
    let _ = to.set_permissions(fs::Permissions::from_mode(meta.permissions().mode() & 0o777));
    if let Ok(m) = meta.modified() {
        let _ = to.set_times(FileTimes::new().set_modified(m));
    }
    Ok(())
}

/// The user's own attributes, which is where tags are.
fn copy_xattrs(src: &Path, to: &Path) {
    let mut names = vec![0u8; 8192];
    let Ok(n) = rustix::fs::listxattr(src, &mut names[..]) else { return };
    for name in names[..n].split(|b| *b == 0).filter(|n| n.starts_with(b"user.")) {
        let mut value = vec![0u8; 65536];
        if let Ok(n) = rustix::fs::getxattr(src, name, &mut value[..]) {
            let _ = rustix::fs::setxattr(to, name, &value[..n], rustix::fs::XattrFlags::empty());
        }
    }
}

fn remove_tree(p: &Path) -> io::Result<()> {
    if p.symlink_metadata()?.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) }
}

fn tree_size(p: &Path) -> u64 {
    walkdir::WalkDir::new(p)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

fn run(
    sources: &[PathBuf],
    dest: &Path,
    policy: OnConflict,
    progress: &Progress,
    each: impl Fn(&mut Worker, &Path, PathBuf) -> io::Result<()>,
) -> Outcome {
    progress.total.store(sources.iter().map(|s| tree_size(s)).sum::<u64>().max(1), Relaxed);
    let mut w = Worker::new(progress, policy);
    for src in sources {
        if progress.cancelled.load(Relaxed) {
            break;
        }
        let Some(name) = src.file_name() else { continue };
        let is_dir = src.symlink_metadata().is_ok_and(|m| m.is_dir());
        if is_dir && is_inside(&dest.join(name), src) && !same_place(&dest.join(name), src) {
            w.errors.push(format!(
                "{}: {}",
                name.to_string_lossy(),
                tr("en mapp kan inte läggas i sig själv", "a folder cannot be put inside itself")
            ));
            continue;
        }
        if let Err(e) = each(&mut w, src, dest.join(name)) {
            w.fail(src, &e);
        }
    }
    w.finish()
}

pub fn copy(sources: &[PathBuf], dest: &Path, policy: OnConflict, progress: &Progress) -> Outcome {
    run(sources, dest, policy, progress, |w, src, to| {
        if let Some((to, merge)) = w.target(src, to)? {
            w.copy(src, &to, merge, true, &mut Vec::new());
            if exists(&to) {
                w.results.push(to);
            }
        }
        Ok(())
    })
}

/// Copies each earlier version to exactly the path it is to have, and makes
/// the folder it was in if that is gone. What is there goes to the trash;
/// what is in a folder besides the earlier files stays.
pub fn put_back(items: &[(PathBuf, PathBuf)], progress: &Progress) -> Outcome {
    progress.total.store(items.iter().map(|i| tree_size(&i.0)).sum::<u64>().max(1), Relaxed);
    let mut w = Worker::new(progress, OnConflict::Replace);
    w.leave_same = true;
    for (src, to) in items {
        if progress.cancelled.load(Relaxed) {
            break;
        }
        let r = to.parent().map_or(Ok(()), |d| w.make_folder(d)).and_then(|()| w.target(src, to.clone()));
        match r {
            Ok(Some((to, merge))) => {
                w.copy(src, &to, merge, true, &mut Vec::new());
                if exists(&to) {
                    w.results.push(to);
                }
            }
            Ok(None) => w.results.push(to.clone()),
            Err(e) => w.fail(to, &e),
        }
    }
    w.finish()
}

pub fn move_files(sources: &[PathBuf], dest: &Path, policy: OnConflict, progress: &Progress) -> Outcome {
    run(sources, dest, policy, progress, |w, src, to| {
        if same_place(src, &to) {
            return Ok(()); // already there
        }
        if let Some((to, merge)) = w.target(src, to)? {
            w.move_to(src, &to, merge)?;
            if exists(&to) {
                w.results.push(to);
            }
        }
        Ok(())
    })
}

/// Links to the files, made in `dest`.
pub fn link(sources: &[PathBuf], dest: &Path) -> Outcome {
    let mut out = Outcome::default();
    let mut made = Vec::new();
    for src in sources {
        let Some(name) = src.file_name() else { continue };
        let mut to = dest.join(name);
        if exists(&to) {
            to = numbered(&to, |stem, n| {
                let word = tr("länk", "link");
                if n == 1 { format!("{stem} ({word})") } else { format!("{stem} ({word} {n})") }
            });
        }
        match symlink(src, &to) {
            Ok(()) => made.push(to),
            Err(e) => out.errors.push(format!("{}: {}", name.to_string_lossy(), explain(&e))),
        }
    }
    out.results = made.clone();
    out.change = (!made.is_empty()).then_some(Change::Created(made));
    out
}

pub fn trash(paths: &[PathBuf], progress: &Progress) -> Outcome {
    progress.total.store(paths.len() as u64, Relaxed);
    let mut w = Worker::new(progress, OnConflict::Skip);
    for p in paths {
        if progress.cancelled.load(Relaxed) {
            break;
        }
        progress.at(p);
        if let Err(e) = w.put_in_trash(p) {
            w.errors.push(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy()));
        }
        progress.done.fetch_add(1, Relaxed);
    }
    w.finish()
}

/// Gone for good. Cannot be undone.
pub fn delete(paths: &[PathBuf], progress: &Progress) -> Outcome {
    progress.total.store(paths.len() as u64, Relaxed);
    let mut out = Outcome::default();
    for p in paths {
        if progress.cancelled.load(Relaxed) {
            break;
        }
        progress.at(p);
        if let Err(e) = remove_tree(p) {
            out.errors.push(format!("{}: {}", p.file_name().unwrap_or_default().to_string_lossy(), explain(&e)));
        }
        progress.done.fetch_add(1, Relaxed);
    }
    out
}

pub fn new_folder(dir: &Path, name: &str) -> Result<Outcome, String> {
    valid_name(name)?;
    let p = dir.join(name);
    fs::create_dir(&p).map_err(|e| explain(&e))?;
    Ok(Outcome { change: Some(Change::Created(vec![p.clone()])), errors: vec![], results: vec![p] })
}

pub fn new_file(dir: &Path, name: &str) -> Result<Outcome, String> {
    valid_name(name)?;
    let p = dir.join(name);
    OpenOptions::new().write(true).create_new(true).open(&p).map_err(|e| explain(&e))?;
    Ok(Outcome { change: Some(Change::Created(vec![p.clone()])), errors: vec![], results: vec![p] })
}

/// A new file with the contents of a template, but not its permissions or age.
pub fn from_template(template: &Path, dir: &Path, name: &str) -> Result<Outcome, String> {
    let mut from = File::open(template).map_err(|e| explain(&e))?;
    let made = new_file(dir, name)?;
    let to = &made.results[0];
    let r = OpenOptions::new().write(true).open(to).and_then(|mut f| io::copy(&mut from, &mut f));
    if let Err(e) = r {
        let _ = fs::remove_file(to);
        return Err(explain(&e));
    }
    Ok(made)
}

/// A new folder with the files moved into it.
pub fn gather(paths: &[PathBuf], dir: &Path, name: &str, progress: &Progress) -> Result<Outcome, String> {
    let made = new_folder(dir, name)?;
    let folder = made.results[0].clone();
    let moved = move_files(paths, &folder, OnConflict::KeepBoth, progress);
    let parts: Vec<_> = made.change.into_iter().chain(moved.change).collect();
    Ok(Outcome { change: Some(Change::Several(parts)), errors: moved.errors, results: vec![folder] })
}

pub fn valid_name(name: &str) -> Result<(), String> {
    let bad = if name.trim().is_empty() {
        tr("Skriv ett namn.", "Type a name.")
    } else if name.contains(['/', '\0']) {
        tr("Namnet kan inte innehålla /.", "The name cannot contain /.")
    } else if name == "." || name == ".." {
        tr("Det namnet är upptaget av systemet.", "That name is reserved.")
    } else if name.len() > 255 {
        tr("Namnet är för långt.", "The name is too long.")
    } else {
        return Ok(());
    };
    Err(bad.into())
}

pub fn rename(path: &Path, name: &str) -> Result<Outcome, String> {
    rename_all(&[(path.to_path_buf(), name.to_string())])
}

/// Renames several files at once. Names may be swapped between them: then
/// all get a temporary name first. If one fails, everything is put back.
pub fn rename_all(items: &[(PathBuf, String)]) -> Result<Outcome, String> {
    let mut pairs = Vec::new();
    for (path, name) in items {
        valid_name(name).map_err(|e| format!("{name:?}: {e}"))?;
        let to = path.with_file_name(name);
        if to != *path {
            pairs.push((path.clone(), to));
        }
    }
    let targets: std::collections::HashSet<_> = pairs.iter().map(|p| &p.1).collect();
    if targets.len() != pairs.len() {
        return Err(tr("Flera filer skulle få samma namn.", "Several files would get the same name.").into());
    }
    let crossing = pairs.iter().any(|(from, _)| targets.contains(from));
    let mut done: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut step = |from: &Path, to: &Path| -> Result<(), String> {
        match rename_noreplace(from, to) {
            Ok(()) => {
                done.push((from.to_path_buf(), to.to_path_buf()));
                Ok(())
            }
            Err(e) => {
                for (from, to) in done.iter().rev() {
                    let _ = rename_noreplace(to, from);
                }
                Err(format!("{}: {}", to.file_name().unwrap_or_default().to_string_lossy(), explain(&e)))
            }
        }
    };
    if crossing {
        let temps: Vec<_> = pairs.iter().map(|(from, _)| temp_name(from)).collect();
        for ((from, _), tmp) in pairs.iter().zip(&temps) {
            step(from, tmp)?;
        }
        for ((_, to), tmp) in pairs.iter().zip(&temps) {
            step(tmp, to)?;
        }
    } else {
        for (from, to) in &pairs {
            step(from, to)?;
        }
    }
    let results = items.iter().map(|(p, n)| p.with_file_name(n)).collect();
    let change = (!pairs.is_empty()).then_some(Change::Moved(pairs));
    Ok(Outcome { change, errors: vec![], results })
}

/// Several things at once, undone as one: tags put on, folders made, files put
/// at exactly the given paths (or beside, if there is something), and files
/// thrown away.
pub fn arrange(
    tagged: &[(PathBuf, String)],
    folders: &[PathBuf],
    moves: &[(PathBuf, PathBuf)],
    trash: &[PathBuf],
    progress: &Progress,
) -> Outcome {
    progress.total.store(moves.iter().map(|m| tree_size(&m.0)).sum::<u64>().max(1), Relaxed);
    let mut w = Worker::new(progress, OnConflict::KeepBoth);
    let mut had: Vec<(PathBuf, Vec<String>)> = vec![];
    for (p, tag) in tagged {
        let old = tags::read(p);
        let mut new = old.clone();
        new.push(tag.clone());
        match tags::write(p, &new) {
            Ok(()) if had.iter().any(|h| h.0 == *p) => {}
            Ok(()) => had.push((p.clone(), old)),
            Err(e) => w.fail(p, &e),
        }
    }
    for f in folders {
        if let Err(e) = w.make_folder(f) {
            w.fail(f, &e);
        }
    }
    for (from, to) in moves {
        let r = progress.check().and_then(|()| w.make_folder(to.parent().unwrap_or(to))).and_then(|()| w.target(from, to.clone()));
        let r = r.and_then(|t| match t {
            Some((to, merge)) => w.move_to(from, &to, merge).map(|()| w.results.push(to)),
            None => Ok(()),
        });
        if let Err(e) = r {
            w.fail(from, &e);
        }
    }
    for p in trash {
        if progress.cancelled.load(Relaxed) {
            break;
        }
        if let Err(e) = w.put_in_trash(p) {
            w.errors.push(format!("{}: {e}", p.file_name().unwrap_or_default().to_string_lossy()));
        }
    }
    let mut out = w.finish();
    if !had.is_empty() {
        let rest = out.change.take();
        out.change = Some(Change::Several([Some(Change::Tagged(had)), rest].into_iter().flatten().collect()));
    }
    out
}

/// Undoes a change. The outcome's own change is the one that redoes it.
pub fn undo(change: Change, progress: &Progress) -> Outcome {
    match change {
        Change::Created(paths) => {
            let there: Vec<_> = paths.into_iter().filter(|p| exists(p)).collect();
            trash(&there, progress)
        }
        Change::Trashed(items) => {
            let (paths, errors) = trashbin::restore(items);
            let change = (!paths.is_empty()).then(|| Change::Created(paths.clone()));
            Outcome { change, errors, results: paths }
        }
        Change::Tagged(files) => {
            let mut out = Outcome::default();
            let mut now = vec![];
            for (p, tags) in files {
                let had = tags::read(&p);
                match tags::write(&p, &tags) {
                    Ok(()) => now.push((p, had)),
                    Err(e) => out.errors.push(format!("{}: {}", p.file_name().unwrap_or_default().to_string_lossy(), explain(&e))),
                }
            }
            out.change = (!now.is_empty()).then_some(Change::Tagged(now));
            out
        }
        Change::Moved(pairs) => {
            // Renames may have swapped names: then the same two steps back
            let from: std::collections::HashSet<_> = pairs.iter().map(|p| &p.0).collect();
            if pairs.iter().any(|(_, to)| from.contains(to)) {
                let back: Vec<_> =
                    pairs.iter().filter_map(|(a, b)| Some((b.clone(), a.file_name()?.to_string_lossy().into_owned()))).collect();
                return rename_all(&back).unwrap_or_else(|e| Outcome { errors: vec![e], ..Outcome::default() });
            }
            let mut w = Worker::new(progress, OnConflict::Skip);
            for (from, to) in pairs.iter().rev() {
                if let Some(d) = from.parent() {
                    let _ = fs::create_dir_all(d);
                }
                match w.move_to(to, from, false) {
                    Ok(()) => w.results.push(from.clone()),
                    Err(e) => w.fail(to, &e),
                }
            }
            w.finish()
        }
        Change::Several(parts) => {
            let mut out = Outcome::default();
            let mut redo = Vec::new();
            for part in parts.into_iter().rev() {
                let o = undo(part, progress);
                redo.extend(o.change);
                out.errors.extend(o.errors);
                out.results.extend(o.results);
            }
            out.change = (!redo.is_empty()).then_some(Change::Several(redo));
            out
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::MutexGuard;

    thread_local! {
        /// As on a file system without a trash.
        pub(super) static NO_TRASH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// The trash of these tests is in a temporary directory: XDG_DATA_HOME
    /// is one per process, so the tests that use it take turns.
    pub(crate) fn trash_home() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        static HOME: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
        let guard = LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        HOME.get_or_init(|| {
            let d = tempfile::tempdir().unwrap();
            // SAFETY: only set here, once, before any test reads it through
            // the trash; the other tests do not read the environment for it.
            unsafe { std::env::set_var("XDG_DATA_HOME", d.path()) };
            d
        });
        guard
    }

    fn tree(p: &Path) -> Vec<String> {
        let mut v: Vec<_> = walkdir::WalkDir::new(p)
            .min_depth(1)
            .into_iter()
            .flatten()
            .map(|e| {
                let name = e.path().strip_prefix(p).unwrap().to_string_lossy().into_owned();
                match fs::read_to_string(e.path()) {
                    Ok(s) if e.file_type().is_file() => format!("{name}={s}"),
                    _ => name,
                }
            })
            .collect();
        v.sort();
        v
    }

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        fs::create_dir_all(a.join("mapp/under")).unwrap();
        fs::create_dir(&b).unwrap();
        fs::write(a.join("mapp/ett"), "1").unwrap();
        fs::write(a.join("mapp/under/två"), "2").unwrap();
        symlink("ett", a.join("mapp/länk")).unwrap();
        fs::write(a.join("fil.txt"), "ny").unwrap();
        (d, a, b)
    }

    fn go(change: Option<Change>) -> Outcome {
        undo(change.unwrap(), &Progress::default())
    }

    #[test]
    fn copies_a_tree_with_links_modes_and_times() {
        let (_d, a, b) = setup();
        fs::set_permissions(a.join("mapp/ett"), fs::Permissions::from_mode(0o750)).unwrap();
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        File::open(a.join("mapp/ett")).unwrap().set_modified(old).unwrap();
        let p = Progress::default();
        let o = copy(&[a.join("mapp"), a.join("fil.txt")], &b, OnConflict::Skip, &p);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert_eq!(tree(&b), ["fil.txt=ny", "mapp", "mapp/ett=1", "mapp/länk", "mapp/under", "mapp/under/två=2"]);
        assert_eq!(fs::read_link(b.join("mapp/länk")).unwrap(), Path::new("ett"));
        let m = fs::metadata(b.join("mapp/ett")).unwrap();
        assert_eq!((m.permissions().mode() & 0o777, m.modified().unwrap()), (0o750, old));
        assert!((p.fraction() - 1.0).abs() < f32::EPSILON);
        assert_eq!(o.results.len(), 2);
    }

    #[test]
    fn copy_in_the_same_folder_gets_a_new_name() {
        let (_d, a, _) = setup();
        for _ in 0..2 {
            let o = copy(&[a.join("fil.txt")], &a, OnConflict::Replace, &Progress::default());
            assert!(o.errors.is_empty());
        }
        let word = tr("kopia", "copy");
        assert!(a.join(format!("fil ({word}).txt")).exists());
        assert!(a.join(format!("fil ({word} 2).txt")).exists());
        assert_eq!(fs::read_to_string(a.join("fil.txt")).unwrap(), "ny");
    }

    #[test]
    fn a_folder_cannot_go_into_itself() {
        let (_d, a, _) = setup();
        let inside = a.join("mapp/under");
        let before = tree(&a);
        for f in [copy, move_files] {
            let o = f(&[a.join("mapp")], &inside, OnConflict::Replace, &Progress::default());
            assert_eq!(o.errors.len(), 1);
            assert!(o.change.is_none());
        }
        // The same through a symlink to the folder
        symlink(&inside, a.join("genväg")).unwrap();
        let o = copy(&[a.join("mapp")], &a.join("genväg"), OnConflict::Skip, &Progress::default());
        assert_eq!(o.errors.len(), 1);
        fs::remove_file(a.join("genväg")).unwrap();
        assert_eq!(tree(&a), before);
        // but a sibling whose name only starts the same is fine
        fs::create_dir(a.join("mapp2")).unwrap();
        let o = copy(&[a.join("mapp")], &a.join("mapp2"), OnConflict::Skip, &Progress::default());
        assert!(o.errors.is_empty());
    }

    #[test]
    fn conflict_policies() {
        let _g = trash_home();
        let (_d, a, b) = setup();
        fs::write(b.join("fil.txt"), "gammal").unwrap();
        let src = [a.join("fil.txt")];
        assert_eq!(conflicts(&src, &b), [b.join("fil.txt")]);
        assert!(conflicts(&src, &a).is_empty());

        let o = copy(&src, &b, OnConflict::Skip, &Progress::default());
        assert!(o.change.is_none() && o.errors.is_empty());
        assert_eq!(tree(&b), ["fil.txt=gammal"]);

        let o = copy(&src, &b, OnConflict::KeepBoth, &Progress::default());
        assert_eq!(tree(&b).len(), 2);
        go(o.change);
        assert_eq!(tree(&b), ["fil.txt=gammal"]);

        let o = copy(&src, &b, OnConflict::Replace, &Progress::default());
        assert_eq!(tree(&b), ["fil.txt=ny"]);
        let redo = go(o.change); // the replaced file comes back
        assert!(redo.errors.is_empty(), "{:?}", redo.errors);
        assert_eq!(tree(&b), ["fil.txt=gammal"]);
        go(redo.change);
        assert_eq!(tree(&b), ["fil.txt=ny"]);
    }

    #[test]
    fn merging_folders() {
        let _g = trash_home();
        let (_d, a, b) = setup();
        fs::create_dir(b.join("mapp")).unwrap();
        fs::write(b.join("mapp/ett"), "gammal").unwrap();
        fs::write(b.join("mapp/egen"), "kvar").unwrap();
        let (before_a, before_b) = (tree(&a), tree(&b));
        for f in [copy, move_files] {
            let o = f(&[a.join("mapp")], &b, OnConflict::Replace, &Progress::default());
            assert!(o.errors.is_empty(), "{:?}", o.errors);
            assert_eq!(tree(&b), ["mapp", "mapp/egen=kvar", "mapp/ett=1", "mapp/länk", "mapp/under", "mapp/under/två=2"]);
            let back = go(o.change);
            assert!(back.errors.is_empty(), "{:?}", back.errors);
            assert_eq!((tree(&a), tree(&b)), (before_a.clone(), before_b.clone()));
        }
    }

    #[test]
    fn a_file_never_replaces_a_folder() {
        let (_d, a, b) = setup();
        fs::create_dir(b.join("fil.txt")).unwrap();
        fs::write(b.join("fil.txt/viktig"), "x").unwrap();
        for f in [copy, move_files] {
            let o = f(&[a.join("fil.txt")], &b, OnConflict::Replace, &Progress::default());
            assert_eq!(o.errors.len(), 1);
            assert!(b.join("fil.txt/viktig").exists() && a.join("fil.txt").exists());
        }
    }

    #[test]
    fn move_and_undo_and_redo() {
        let (_d, a, b) = setup();
        let before = tree(&a);
        let o = move_files(&[a.join("mapp"), a.join("fil.txt")], &b, OnConflict::Skip, &Progress::default());
        assert!(tree(&a).is_empty());
        assert_eq!(tree(&b), before);
        let redo = go(o.change);
        assert_eq!(tree(&a), before);
        go(redo.change);
        assert_eq!(tree(&b), before);
    }

    #[test]
    fn move_to_another_file_system() {
        let (_d, a, _) = setup();
        let Ok(other) = tempfile::tempdir_in("/dev/shm") else { return };
        use std::os::unix::fs::MetadataExt;
        if fs::metadata(other.path()).unwrap().dev() == fs::metadata(&a).unwrap().dev() {
            return;
        }
        let before = tree(&a);
        let o = move_files(&[a.join("mapp"), a.join("fil.txt")], other.path(), OnConflict::Skip, &Progress::default());
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert!(tree(&a).is_empty());
        assert_eq!(tree(other.path()), before);
        let o = go(o.change);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert_eq!(tree(&a), before);
        assert!(tree(other.path()).is_empty());

        // Cancelled half-way: the original is whole, nothing half-done left
        let p = Progress::default();
        p.cancel();
        move_files(&[a.join("mapp")], other.path(), OnConflict::Skip, &p);
        assert_eq!(tree(&a), before);
        assert!(tree(other.path()).is_empty());
    }

    /// Some network disks have no trash: what is replaced there is gone, but
    /// not until the new file is in place.
    #[test]
    fn replacing_without_a_trash() {
        let (d, a, b) = setup();
        let mut places = vec![b.clone()];
        let other = tempfile::tempdir_in("/dev/shm").ok();
        places.extend(other.as_ref().map(|o| o.path().to_path_buf()));
        NO_TRASH.set(true);
        for dest in places {
            let (one, big) = (d.path().join("one.txt"), d.path().join("big.txt"));
            fs::write(&one, "new").unwrap();
            fs::write(&big, "new").unwrap();
            fs::write(dest.join("one.txt"), "old").unwrap();
            fs::write(dest.join("big.txt"), "old").unwrap();
            let out = move_files(std::slice::from_ref(&one), &dest, OnConflict::Replace, &Progress::default());
            assert!(out.errors.is_empty(), "{:?}", out.errors);
            assert!(!one.exists());
            assert_eq!(fs::read_to_string(dest.join("one.txt")).unwrap(), "new");

            // Stopped before it began: both are still there
            let stopped = Progress::default();
            stopped.cancelled.store(true, Relaxed);
            move_files(std::slice::from_ref(&big), &dest, OnConflict::Replace, &stopped);
            assert_eq!(fs::read_to_string(&big).unwrap(), "new");
            assert_eq!(fs::read_to_string(dest.join("big.txt")).unwrap(), "old");

            // A folder does not replace a file there is no way back to
            let folder = d.path().join("clash");
            fs::create_dir(&folder).unwrap();
            fs::write(dest.join("clash"), "old").unwrap();
            let out = move_files(std::slice::from_ref(&folder), &dest, OnConflict::Replace, &Progress::default());
            assert_eq!(out.errors.len(), 1);
            assert!(folder.is_dir());
            assert_eq!(fs::read_to_string(dest.join("clash")).unwrap(), "old");
            fs::remove_dir(&folder).unwrap();
            assert!(!fs::read_dir(&dest).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".part")));
        }
        NO_TRASH.set(false);
        drop(a);
    }

    #[test]
    fn special_files_are_refused_not_read() {
        let (_d, a, b) = setup();
        let s = std::os::unix::net::UnixListener::bind(a.join("sockel")).unwrap();
        let o = copy(&[a.join("sockel"), a.join("fil.txt")], &b, OnConflict::Skip, &Progress::default());
        drop(s);
        assert_eq!(o.errors.len(), 1);
        assert_eq!(tree(&b), ["fil.txt=ny"]);
    }

    #[test]
    fn trash_and_back() {
        let _g = trash_home();
        let (_d, a, _) = setup();
        let before = tree(&a);
        let o = trash(&[a.join("mapp"), a.join("fil.txt")], &Progress::default());
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert!(tree(&a).is_empty());
        assert!(matches!(&o.change, Some(Change::Trashed(v)) if v.len() == 2));
        // Something new took the name: it stays, and the trashed one too
        fs::write(a.join("fil.txt"), "annan").unwrap();
        let back = go(o.change);
        assert_eq!(back.errors.len(), 1);
        assert_eq!(fs::read_to_string(a.join("fil.txt")).unwrap(), "annan");
        assert_eq!(tree(&a).len(), before.len());
    }

    #[test]
    fn renames_with_swaps_and_rollback() {
        let d = tempfile::tempdir().unwrap();
        let p = |n: &str| d.path().join(n);
        for n in ["a", "b", "c"] {
            fs::write(p(n), n).unwrap();
        }
        let o = rename_all(&[(p("a"), "b".into()), (p("b"), "a".into())]).unwrap();
        assert_eq!(tree(d.path()), ["a=b", "b=a", "c=c"]);
        let redo = go(o.change);
        assert!(redo.errors.is_empty());
        assert_eq!(tree(d.path()), ["a=a", "b=b", "c=c"]);
        // c is in the way: nothing is renamed
        assert!(rename_all(&[(p("a"), "x".into()), (p("b"), "c".into())]).is_err());
        assert_eq!(tree(d.path()), ["a=a", "b=b", "c=c"]);
        assert!(rename_all(&[(p("a"), "x".into()), (p("b"), "x".into())]).is_err());
        for bad in ["", " ", "a/b", "..", "."] {
            assert!(rename(&p("a"), bad).is_err(), "{bad:?}");
        }
        assert!(rename(&p("a"), "a").unwrap().change.is_none());
    }

    #[test]
    fn new_things() {
        let _g = trash_home();
        let (_d, a, _) = setup();
        let o = gather(&[a.join("fil.txt")], &a, "Samlat", &Progress::default()).unwrap();
        assert!(a.join("Samlat/fil.txt").exists());
        go(o.change);
        assert!(a.join("fil.txt").exists() && !a.join("Samlat").exists());
        assert!(new_folder(&a, "mapp").is_err());
        assert_eq!(free_name(&a, "mapp"), a.join("mapp 2"));
        assert_eq!(free_name(&a, "fil.txt"), a.join("fil 2.txt"));
        assert!(new_file(&a, "fil.txt").is_err());
        assert_eq!(fs::read_to_string(a.join("fil.txt")).unwrap(), "ny");
    }

    #[test]
    fn cancelled_copy_leaves_nothing() {
        let (_d, a, b) = setup();
        let p = Progress::default();
        p.cancel();
        let o = copy(&[a.join("mapp")], &b, OnConflict::Skip, &p);
        assert!(o.errors.is_empty() && tree(&b).is_empty());
    }
}
