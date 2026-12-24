//! Files as they were: the snapshots of the home directory.
//!
//! The snapshots themselves can only be read by root. A small helper, which
//! the LFS build has as `ai-historyd`, listens on a socket, asks the kernel
//! who is calling and answers with one line of JSON,
//!
//! ```json
//! {"home": "/home/me", "snapshots": [{"id": "…", "time": "2026-12-22T14:00:00+01:00"}]}
//! ```
//!
//! newest first, or `{"error": "…"}`. With the line come the open
//! directories (`SCM_RIGHTS`): the caller's home in each snapshot, in the
//! same order. They are read-only, and their files are only as open as the
//! caller's rights make them. Without the helper there are no earlier
//! versions, and Stowfold says nothing about them.

use std::collections::HashMap;
use std::io::{self, IoSliceMut, Read};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags};

use crate::entry::{self, Entry, SortBy};
use crate::{ops, tr, trashbin};

const SOCKET: &str = "/run/ai-history.sock";
/// What the kernel lets through at once.
const MOST: usize = 253;

fn socket() -> PathBuf {
    std::env::var_os("STOWFOLD_HISTORY_SOCKET").map_or_else(|| SOCKET.into(), PathBuf::from)
}

/// Whether this computer has the helper.
pub fn here() -> bool {
    socket().exists()
}

#[derive(Debug)]
pub struct Snapshot {
    pub id: String,
    pub time: SystemTime,
    home: OwnedFd,
}

/// The snapshots, newest first, for as long as this is kept.
#[derive(Debug)]
pub struct Past {
    home: PathBuf,
    pub snapshots: Vec<Snapshot>,
}

#[derive(serde::Deserialize)]
struct Answer {
    error: Option<String>,
    home: Option<PathBuf>,
    #[serde(default)]
    snapshots: Vec<One>,
}

#[derive(serde::Deserialize)]
struct One {
    id: String,
    time: String,
}

fn receive(s: &mut UnixStream) -> io::Result<(Vec<u8>, Vec<OwnedFd>)> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST))];
    let mut control = RecvAncillaryBuffer::new(&mut space);
    let mut buf = vec![0; 64 << 10];
    let got = rustix::net::recvmsg(&*s, &mut [IoSliceMut::new(&mut buf)], &mut control, RecvFlags::CMSG_CLOEXEC)?;
    let mut fds = Vec::new();
    for m in control.drain() {
        if let RecvAncillaryMessage::ScmRights(r) = m {
            fds.extend(r);
        }
    }
    buf.truncate(got.bytes);
    s.take(1 << 20).read_to_end(&mut buf)?;
    Ok((buf, fds))
}

impl Past {
    /// Asks the helper. Slow; not for the UI thread.
    pub fn open() -> Result<Self, String> {
        Self::from(&socket())
    }

    fn from(socket: &Path) -> Result<Self, String> {
        let no = |e: io::Error| format!("{}: {}", tr("Kan inte läsa ögonblicksbilderna", "Cannot read the snapshots"), ops::explain(&e));
        let mut s = UnixStream::connect(socket).map_err(no)?;
        s.set_read_timeout(Some(Duration::from_secs(15))).map_err(no)?;
        let (line, fds) = receive(&mut s).map_err(no)?;
        let odd = || tr("Obegripligt svar om ögonblicksbilderna.", "The answer about the snapshots makes no sense.").to_string();
        let answer: Answer = serde_json::from_slice(&line).map_err(|_| odd())?;
        if let Some(e) = answer.error {
            return Err(format!("{}: {e}", tr("Kan inte läsa ögonblicksbilderna", "Cannot read the snapshots")));
        }
        let home = answer.home.ok_or_else(odd)?;
        if fds.len() != answer.snapshots.len() {
            return Err(odd());
        }
        let snapshots = answer
            .snapshots
            .into_iter()
            .zip(fds)
            .map(|(s, home)| Some(Snapshot { id: s.id, time: s.time.parse::<jiff::Timestamp>().ok()?.into(), home }))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(odd)?;
        Ok(Self { home: home.canonicalize().unwrap_or(home), snapshots })
    }

    /// Where a file is in the snapshots: its path from the home directory.
    /// None for what is outside it.
    pub fn place(&self, p: &Path) -> Option<PathBuf> {
        let p = if p.canonicalize().is_ok_and(|p| p == self.home) { self.home.clone() } else { trashbin::resolve_parent(p) };
        p.strip_prefix(&self.home).ok().map(Path::to_path_buf)
    }

    /// Where `place` is today.
    pub fn now(&self, place: &Path) -> PathBuf {
        if place.as_os_str().is_empty() { self.home.clone() } else { self.home.join(place) }
    }

    /// A path to read `place` by, as it was. Good for as long as `self` is.
    pub fn path(&self, snapshot: usize, place: &Path) -> PathBuf {
        let dir = PathBuf::from(format!("/proc/self/fd/{}", self.snapshots[snapshot].home.as_raw_fd()));
        if place.as_os_str().is_empty() { dir } else { dir.join(place) }
    }

    /// The file as it was, once for each time it was changed, newest first.
    /// What it is today is not among them.
    pub fn versions(&self, place: &Path) -> Vec<Version> {
        let mut last = Entry::read(&self.now(place)).ok().filter(|e| !e.is_dir()).map(|e| mark(&e));
        let mut out = Vec::new();
        for i in 0..self.snapshots.len() {
            let Ok(e) = Entry::read(&self.path(i, place)) else { continue };
            if e.is_dir() || last == Some(mark(&e)) {
                continue;
            }
            last = Some(mark(&e));
            out.push(Version { snapshot: i, entry: e });
        }
        out
    }

    /// The folder as it was, at each time when something in it was not as in
    /// the snapshot after, newest first. Those with nothing that is missing
    /// or different today are left out.
    pub fn folders(&self, place: &Path, hidden: bool) -> Vec<Folder> {
        let look = |p: &Path| -> Option<Vec<Entry>> {
            let mut v = entry::read_dir(p, false).ok()?;
            v.retain(|e| hidden || !e.hidden);
            v.sort_by(|a, b| a.name.cmp(&b.name));
            Some(v)
        };
        let now: HashMap<String, Mark> =
            look(&self.now(place)).unwrap_or_default().into_iter().map(|e| (e.name.clone(), mark(&e))).collect();
        let mut last: Option<Vec<(String, Mark)>> = None;
        let mut out = Vec::new();
        for i in 0..self.snapshots.len() {
            let Some(entries) = look(&self.path(i, place)) else { continue };
            let marks: Vec<_> = entries.iter().map(|e| (e.name.clone(), mark(e))).collect();
            if last.as_ref() == Some(&marks) {
                continue;
            }
            last = Some(marks);
            let mut f = Folder { snapshot: i, items: Vec::with_capacity(entries.len()), gone: 0, changed: 0 };
            for e in entries {
                let fate = match now.get(&e.name) {
                    None => Fate::Gone,
                    Some(m) if *m == mark(&e) => Fate::Same,
                    Some(_) => Fate::Changed,
                };
                f.gone += usize::from(fate == Fate::Gone);
                f.changed += usize::from(fate == Fate::Changed);
                f.items.push((e, fate));
            }
            if f.gone + f.changed > 0 {
                let mut order: Vec<Entry> = f.items.iter().map(|x| x.0.clone()).collect();
                entry::sort(&mut order, entry::Sort { by: SortBy::Name, ..entry::Sort::default() });
                let at: HashMap<_, _> = order.iter().enumerate().map(|(i, e)| (e.name.clone(), i)).collect();
                f.items.sort_by_key(|(e, fate)| (*fate, at[&e.name]));
                out.push(f);
            }
        }
        out
    }
}

/// What tells one version of a file from another without reading it.
type Mark = (bool, u64, Option<SystemTime>);

fn mark(e: &Entry) -> Mark {
    (e.is_dir(), e.size, e.modified)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// The newest snapshot that has it.
    pub snapshot: usize,
    pub entry: Entry,
}

/// What has become of a file since, in the order they are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    Gone,
    Changed,
    Same,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Folder {
    pub snapshot: usize,
    pub items: Vec<(Entry, Fate)>,
    pub gone: usize,
    pub changed: usize,
}

/// "brev.odt" from 14:03 on 22 December → "brev (22 dec 14.03).odt": a name
/// for an earlier version that is put next to the one there is.
pub fn dated(name: &str, t: SystemTime) -> String {
    let when = entry::short_time(t);
    let ext = crate::kind::extension(name);
    let (stem, ext) = if ext.is_empty() { (name, "") } else { name.split_at(name.len() - ext.len() - 1) };
    format!("{stem} ({when}){ext}")
}

/// Copies for looking at in other programs, which cannot be handed what is
/// open here. Those from earlier are taken away.
pub fn lend(from: &Path, name: &str) -> io::Result<PathBuf> {
    lend_in(&crate::config::cache_home().join("stowfold/tidigare"), from, name)
}

fn lend_in(all: &Path, from: &Path, name: &str) -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let old = |p: &Path| p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 24 * 3600));
    for d in std::fs::read_dir(all).into_iter().flatten().flatten().filter(|d| old(&d.path())) {
        let _ = std::fs::remove_dir_all(d.path());
    }
    let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = all.join(id.to_string());
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let to = dir.join(name);
    let o = ops::put_back(&[(from.to_path_buf(), to.clone())], &ops::Progress::default());
    if let Some(e) = o.errors.into_iter().next() {
        return Err(io::Error::other(e));
    }
    // Read-only, so that nobody writes in a copy that will be taken away
    std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o400))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::os::unix::net::UnixListener;

    use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};

    /// Answers once, as the helper does.
    fn helper(socket: &Path, line: String, dirs: Vec<PathBuf>) -> std::thread::JoinHandle<()> {
        let l = UnixListener::bind(socket).unwrap();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let files: Vec<_> = dirs.iter().map(|d| fs::File::open(d).unwrap()).collect();
            let fds: Vec<_> = files.iter().map(std::os::fd::AsFd::as_fd).collect();
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MOST))];
            let mut control = SendAncillaryBuffer::new(&mut space);
            if !fds.is_empty() {
                assert!(control.push(SendAncillaryMessage::ScmRights(&fds)));
            }
            // In two parts, as a long answer can come
            let (a, b) = line.as_bytes().split_at(line.len() / 2);
            rustix::net::sendmsg(&s, &[io::IoSlice::new(a)], &mut control, SendFlags::empty()).unwrap();
            s.write_all(b).unwrap();
        })
    }

    struct Made {
        d: tempfile::TempDir,
        past: Past,
    }

    impl Made {
        fn home(&self) -> PathBuf {
            self.d.path().join("home")
        }
    }

    fn at(p: &Path, text: &str, secs: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
        fs::File::options().write(true).open(p).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    /// Three snapshots, 3 the newest, and the home directory as it is now.
    fn made() -> Made {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        for (s, plan) in [("1", "ett\n"), ("2", "två\n"), ("3", "två\n"), ("home", "tre\n")] {
            let time = match plan {
                "ett\n" => 100,
                "två\n" => 200,
                _ => 300,
            };
            at(&p.join(s).join("Dokument/plan.txt"), plan, time);
            at(&p.join(s).join("Dokument/lika.txt"), "lika", 50);
        }
        at(&p.join("1/Dokument/borta.txt"), "borta", 90);
        at(&p.join("2/Dokument/borta.txt"), "borta", 90);
        at(&p.join("2/Dokument/.dold"), "x", 90);
        at(&p.join("1/Gammal/brev.txt"), "brev", 10);
        for s in ["1", "2", "3", "home"] {
            // So that only what is in them tells them apart
            fs::File::open(p.join(s).join("Dokument")).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
        }
        let line = format!(
            r#"{{"home": "{}", "snapshots": [{{"id": "3", "time": "2026-12-22T14:00:00+01:00"}},
            {{"id": "2", "time": "2026-12-22T13:00:00+01:00"}}, {{"id": "1", "time": "2026-12-21T13:00:00+01:00"}}]}}"#,
            p.join("home").display()
        )
        .replace('\n', " ")
            + "\n";
        let socket = p.join("s");
        let t = helper(&socket, line, ["3", "2", "1"].iter().map(|s| p.join(s)).collect());
        let past = Past::from(&socket).unwrap();
        t.join().unwrap();
        Made { d, past }
    }

    #[test]
    fn versions_of_a_file() {
        let m = made();
        assert_eq!(m.past.snapshots.len(), 3);
        assert!(m.past.snapshots[0].time > m.past.snapshots[1].time);
        let place = m.past.place(&m.home().join("Dokument/plan.txt")).unwrap();
        assert_eq!(place, Path::new("Dokument/plan.txt"));
        let v = m.past.versions(&place);
        // "två" is in two snapshots but is one version; "tre" is there today
        assert_eq!(v.iter().map(|v| v.snapshot).collect::<Vec<_>>(), [0, 2]);
        assert_eq!(fs::read_to_string(&v[1].entry.path).unwrap(), "ett\n");
        assert!(m.past.versions(Path::new("Dokument/lika.txt")).is_empty());
        // Gone today
        assert_eq!(m.past.versions(Path::new("Dokument/borta.txt")).len(), 1);
        assert_eq!(m.past.versions(Path::new("finns/inte")), []);
    }

    #[test]
    fn a_folder_as_it_was() {
        let m = made();
        let f = m.past.folders(Path::new("Dokument"), false);
        let short: Vec<_> = f.iter().map(|f| (f.snapshot, f.gone, f.changed)).collect();
        assert_eq!(short, [(0, 0, 1), (1, 1, 1), (2, 1, 1)]);
        let names: Vec<_> = f[1].items.iter().map(|(e, fate)| (e.name.as_str(), *fate)).collect();
        assert_eq!(names, [("borta.txt", Fate::Gone), ("plan.txt", Fate::Changed), ("lika.txt", Fate::Same)]);
        assert_eq!(m.past.folders(Path::new("Dokument"), true)[1].gone, 2);
        // The home directory itself, and a folder that is gone
        let home = m.past.place(&m.home()).unwrap();
        assert_eq!(home, Path::new(""));
        assert_eq!(m.past.now(&home), m.home().canonicalize().unwrap());
        assert_eq!(m.past.folders(&home, false).last().unwrap().items[0].0.name, "Gammal");
        assert_eq!(m.past.folders(Path::new("Gammal"), false)[0].gone, 1);
    }

    #[test]
    fn only_what_is_in_the_home_directory() {
        let m = made();
        assert_eq!(m.past.place(Path::new("/etc/passwd")), None);
        assert_eq!(m.past.place(&m.d.path().join("homer/x")), None);
        // By way of a link in it to another folder in it
        std::os::unix::fs::symlink("Dokument", m.home().join("genväg")).unwrap();
        assert_eq!(m.past.place(&m.home().join("genväg/plan.txt")).unwrap(), Path::new("Dokument/plan.txt"));
    }

    #[test]
    fn what_the_helper_says_no_to() {
        let d = tempfile::tempdir().unwrap();
        for (n, line, words) in [("a", r#"{"error": "ai is not a person's account"}"#, "not a person"), ("b", "hej", ""), ("c", "{}", "")] {
            let socket = d.path().join(n);
            let t = helper(&socket, format!("{line}\n"), vec![]);
            assert!(Past::from(&socket).unwrap_err().contains(words));
            t.join().unwrap();
        }
        // More times than directories
        let line = r#"{"home": "/home/x", "snapshots": [{"id": "1", "time": "2026-12-22T14:00:00+01:00"}]}"#;
        let t = helper(&d.path().join("d"), format!("{line}\n"), vec![]);
        assert!(Past::from(&d.path().join("d")).is_err());
        t.join().unwrap();
        assert!(Past::from(&d.path().join("ingen")).is_err());
    }

    #[test]
    fn put_back_and_undone() {
        let _home = ops::tests::trash_home();
        let m = made();
        let place = Path::new("Dokument/plan.txt");
        let now = m.past.now(place);
        let o = ops::put_back(&[(m.past.path(2, place), now.clone())], &ops::Progress::default());
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert_eq!(fs::read_to_string(&now).unwrap(), "ett\n");
        assert_eq!(o.results, std::slice::from_ref(&now));
        // The snapshot is as it was, and undo takes back today's file
        assert_eq!(fs::read_to_string(m.d.path().join("1/Dokument/plan.txt")).unwrap(), "ett\n");
        let o = ops::undo(o.change.unwrap(), &ops::Progress::default());
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        assert_eq!(fs::read_to_string(&now).unwrap(), "tre\n");
    }

    #[test]
    fn a_whole_folder_put_back() {
        let _home = ops::tests::trash_home();
        let m = made();
        fs::write(m.home().join("Dokument/ny.txt"), "ny").unwrap();
        let same = m.home().join("Dokument/lika.txt").metadata().unwrap();
        // One that is there, one whose folder is gone
        let list = [Path::new("Dokument"), Path::new("Gammal/brev.txt")].map(|p| (m.past.path(2, p), m.past.now(p)));
        let o = ops::put_back(&list, &ops::Progress::default());
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        let text = |p: &str| fs::read_to_string(m.home().join(p)).unwrap();
        assert_eq!((text("Dokument/plan.txt"), text("Dokument/borta.txt")), ("ett\n".into(), "borta".into()));
        assert_eq!((text("Dokument/ny.txt"), text("Gammal/brev.txt")), ("ny".into(), "brev".into()));
        // What had not changed was left alone
        use std::os::unix::fs::MetadataExt;
        assert_eq!(m.home().join("Dokument/lika.txt").metadata().unwrap().ino(), same.ino());
        ops::undo(o.change.unwrap(), &ops::Progress::default());
        assert_eq!(text("Dokument/plan.txt"), "tre\n");
        assert!(!m.home().join("Dokument/borta.txt").exists() && !m.home().join("Gammal").exists());
        assert_eq!(text("Dokument/ny.txt"), "ny");
    }

    #[test]
    fn names_with_a_date() {
        let t = SystemTime::now();
        let n = dated("brev.odt", t);
        assert!(n.starts_with("brev (") && n.ends_with(").odt") && !n.contains([':', '/']), "{n}");
        assert!(dated("Makefile", t).starts_with("Makefile ("));
        assert!(dated(".bashrc", t).starts_with(".bashrc ("));
    }

    #[test]
    fn lent_copies_are_closed_and_cleared_away() {
        let m = made();
        let all = m.d.path().join("lån");
        let old = all.join("1");
        fs::create_dir_all(&old).unwrap();
        fs::File::open(&old).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
        let p = lend_in(&all, &m.past.path(2, Path::new("Dokument/plan.txt")), "plan (igår).txt").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "ett\n");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o400);
        assert_eq!(p.parent().unwrap().metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert!(!old.exists());
    }
}
