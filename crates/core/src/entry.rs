//! Files and folders in a directory: reading, sorting, filtering, and how
//! sizes and dates are written.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::kind::{self, Kind};
use crate::{sv, tr};

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// For display; not always the exact bytes of the file name.
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub mode: u32,
    pub hidden: bool,
    pub symlink: bool,
    /// A symlink whose target is missing.
    pub broken: bool,
    /// Number of entries, for folders that could be read.
    pub children: Option<usize>,
    pub tags: Vec<String>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Folder
    }

    /// Follows symlinks for kind and size, like every file manager does.
    pub fn read(path: &Path) -> io::Result<Self> {
        let link = fs::symlink_metadata(path)?;
        let symlink = link.is_symlink();
        let target = if symlink { fs::metadata(path).ok() } else { None };
        let broken = symlink && target.is_none();
        let meta = target.as_ref().unwrap_or(&link);
        let name = path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        let executable = meta.is_file() && meta.permissions().mode() & 0o111 != 0;
        let kind = if meta.is_dir() { Kind::Folder } else { kind::of_file(&name, executable) };
        Ok(Self {
            hidden: name.starts_with('.'),
            tags: crate::tags::read(path),
            children: None,
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: meta.modified().ok(),
            mode: meta.mode(),
            path: path.to_path_buf(),
            name,
            kind,
            symlink,
            broken,
        })
    }

    pub fn extension(&self) -> String {
        if self.is_dir() { String::new() } else { kind::extension(&self.name) }
    }

    /// The second line under a name: how much is in it.
    pub fn detail(&self) -> String {
        if self.is_dir() { self.children.map_or_else(String::new, crate::i18n::items) } else { human_size(self.size) }
    }
}

/// Everything in a folder, unsorted. Counting what is in each subfolder is
/// skipped on network and FUSE mounts by the caller (`count = false`).
pub fn read_dir(dir: &Path, count: bool) -> io::Result<Vec<Entry>> {
    // Names listed in a .hidden file are hidden, as in Nautilus and Dolphin
    let also_hidden: HashSet<String> = fs::read_to_string(dir.join(".hidden"))
        .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();
    let mut out = Vec::new();
    for item in fs::read_dir(dir)? {
        // One that disappeared or cannot be read must not hide the others
        let Ok(item) = item else { continue };
        let Ok(mut e) = Entry::read(&item.path()) else { continue };
        e.hidden |= also_hidden.contains(&e.name);
        if count && e.is_dir() {
            e.children = fs::read_dir(&e.path).ok().map(Iterator::count);
        }
        out.push(e);
    }
    Ok(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortBy {
    #[default]
    Name,
    Size,
    Modified,
    Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sort {
    pub by: SortBy,
    pub descending: bool,
    pub folders_first: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self { by: SortBy::Name, descending: false, folders_first: true }
    }
}

pub fn sort(entries: &mut [Entry], s: Sort) {
    entries.sort_by(|a, b| {
        if s.folders_first && a.is_dir() != b.is_dir() {
            return b.is_dir().cmp(&a.is_dir());
        }
        let by_name = || natural_cmp(&a.name, &b.name);
        let ord = match s.by {
            SortBy::Name => by_name(),
            SortBy::Size => (a.size, a.children.unwrap_or(0)).cmp(&(b.size, b.children.unwrap_or(0))).then_with(by_name),
            SortBy::Modified => a.modified.cmp(&b.modified).then_with(by_name),
            SortBy::Kind => (a.kind, a.extension()).cmp(&(b.kind, b.extension())).then_with(by_name),
        };
        if s.descending { ord.reverse() } else { ord }
    });
}

/// "file2" before "file10", ignoring case; å, ä and ö last, as in Swedish.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn key(c: char) -> u32 {
        match c {
            'å' => 0x10_0001,
            'ä' | 'æ' => 0x10_0002,
            'ö' | 'ø' => 0x10_0003,
            'é' | 'è' | 'ê' | 'ë' => 'e' as u32,
            'á' | 'à' | 'â' => 'a' as u32,
            'ü' | 'ú' | 'ù' => 'u' as u32,
            c if c.is_alphanumeric() => c as u32,
            // punctuation before letters and digits
            c => (c as u32) % 0x30,
        }
    }
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (la.chars().peekable(), lb.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let run = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s
                };
                let (m, n) = (run(&mut x), run(&mut y));
                let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let ord = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(p), Some(q)) => {
                let ord = key(p).cmp(&key(q));
                if ord != Ordering::Equal {
                    return ord;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The filter bar: plain text matches anywhere in the name, `*` and `?` make
/// it a pattern for the whole name.
pub fn matches_filter(name: &str, filter: &str) -> bool {
    let (name, filter) = (name.to_lowercase(), filter.trim().to_lowercase());
    if filter.is_empty() {
        return true;
    }
    if filter.contains(['*', '?']) { glob(&filter, &name) } else { name.contains(&filter) }
}

fn glob(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j, mut star) = (0, 0, None);
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) && p[i] != '*' {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some((i, j));
            i += 1;
        } else if let Some((si, sj)) = star {
            i = si + 1;
            j = sj + 1;
            star = Some((si, j));
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Decimal units, as disks are sold and as COSMIC Files writes them.
pub fn human_size(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let (mut v, mut unit) = (bytes as f64 / 1000.0, 0);
    let units = ["kB", "MB", "GB", "TB", "PB"];
    while v >= 999.5 && unit + 1 < units.len() {
        v /= 1000.0;
        unit += 1;
    }
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    let s = if sv() { s.replace('.', ",") } else { s };
    format!("{s} {}", units[unit])
}

const MONTHS_SV: [&str; 12] = ["jan", "feb", "mars", "apr", "maj", "juni", "juli", "aug", "sep", "okt", "nov", "dec"];
const MONTHS_EN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "idag 14:03", "igår 09:12", "3 mars", "3 mars 2024".
pub fn human_time(t: SystemTime) -> String {
    let now = jiff::Zoned::now();
    human_time_at(t, &now)
}

fn human_time_at(t: SystemTime, now: &jiff::Zoned) -> String {
    let Some(z) = zoned(t, now.time_zone().clone()) else { return String::new() };
    let days = (now.date() - z.date()).get_days();
    let clock = format!("{:02}:{:02}", z.hour(), z.minute());
    if z.date() == now.date() {
        return format!("{} {clock}", tr("idag", "today"));
    }
    if days == 1 && now.date() > z.date() {
        return format!("{} {clock}", tr("igår", "yesterday"));
    }
    let month = if sv() { MONTHS_SV } else { MONTHS_EN }[z.month() as usize - 1];
    if z.year() == now.year() { format!("{} {month} {clock}", z.day()) } else { format!("{} {month} {}", z.day(), z.year()) }
}

/// For a file name: "22 dec 14.03".
pub fn short_time(t: SystemTime) -> String {
    let Some(z) = zoned(t, jiff::tz::TimeZone::system()) else { return String::new() };
    let month = if sv() { MONTHS_SV } else { MONTHS_EN }[z.month() as usize - 1];
    format!("{} {} {:02}.{:02}", z.day(), month.to_lowercase(), z.hour(), z.minute())
}

/// The full date for the details panel: 2026-12-22 14:03.
pub fn full_time(t: SystemTime) -> String {
    zoned(t, jiff::tz::TimeZone::system())
        .map_or_else(String::new, |z| format!("{:04}-{:02}-{:02} {:02}:{:02}", z.year(), z.month(), z.day(), z.hour(), z.minute()))
}

fn zoned(t: SystemTime, tz: jiff::tz::TimeZone) -> Option<jiff::Zoned> {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    Some(jiff::Timestamp::from_second(i64::try_from(d.as_secs()).ok()?).ok()?.to_zoned(tz))
}

/// For a greeting that fits the time of day.
pub fn hour_now() -> i8 {
    jiff::Zoned::now().hour()
}

/// "tisdag 22 december", "Tuesday 22 December".
pub fn long_date() -> String {
    long_date_of(jiff::Zoned::now().date(), sv())
}

fn long_date_of(d: jiff::civil::Date, sv: bool) -> String {
    let (days, months) = if sv {
        (
            ["måndag", "tisdag", "onsdag", "torsdag", "fredag", "lördag", "söndag"],
            ["januari", "februari", "mars", "april", "maj", "juni", "juli", "augusti", "september", "oktober", "november", "december"],
        )
    } else {
        (
            ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
            ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        )
    };
    let day = days[d.weekday().to_monday_zero_offset() as usize];
    format!("{day} {} {}", d.day(), months[d.month() as usize - 1])
}

/// rwxr-xr-x
pub fn permissions(mode: u32) -> String {
    (0..9).map(|i| if mode & (0o400 >> i) != 0 { ['r', 'w', 'x'][i % 3] } else { '-' }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_words() {
        let d = jiff::civil::date(2026, 12, 22);
        assert_eq!(long_date_of(d, true), "tisdag 22 december");
        assert_eq!(long_date_of(d, false), "Tuesday 22 December");
        assert_eq!(long_date_of(jiff::civil::date(2027, 1, 3), true), "söndag 3 januari");
    }

    fn names(v: &[Entry]) -> Vec<&str> {
        v.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn natural_order() {
        let mut v = vec!["fil10", "Fil2", "ö", "a", "å", "Z", "fil1", "ä", "fil02b"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["a", "fil1", "Fil2", "fil02b", "fil10", "Z", "å", "ä", "ö"]);
    }

    #[test]
    fn natural_order_is_total() {
        // sort_by panics on an inconsistent order; also check antisymmetry
        let v = ["a", "A", "a1", "a01", "a001", "", "1", "01", "å", "_", "-", ".", "a-1", "a_1", "a 1"];
        for x in v {
            for y in v {
                assert_eq!(natural_cmp(x, y), natural_cmp(y, x).reverse(), "{x:?} {y:?}");
            }
        }
    }

    #[test]
    fn filter() {
        assert!(matches_filter("Semesterbild.JPG", "bild"));
        assert!(matches_filter("Semesterbild.JPG", "*.jpg"));
        assert!(!matches_filter("Semesterbild.JPG", "*.png"));
        assert!(matches_filter("a1.txt", "a?.t*"));
        assert!(!matches_filter("a12.txt", "a?.t*"));
        assert!(matches_filter("x", "  "));
        assert!(matches_filter("aXbXc", "a*b*c"));
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(999), "999 B");
        assert_eq!(human_size(1500).replace(',', "."), "1.5 kB");
        assert_eq!(human_size(999_900), "1.0 MB".replace('.', if sv() { "," } else { "." }));
        assert_eq!(human_size(42_000_000), "42 MB");
    }

    #[test]
    fn mode_text() {
        assert_eq!(permissions(0o100_755), "rwxr-xr-x");
        assert_eq!(permissions(0o640), "rw-r-----");
    }

    #[test]
    fn reads_sorts_and_hides() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path();
        fs::create_dir(p.join("mapp")).unwrap();
        fs::write(p.join("mapp/x"), "1").unwrap();
        fs::write(p.join("b.txt"), "12345").unwrap();
        fs::write(p.join("a.txt"), "1").unwrap();
        fs::write(p.join(".dold"), "").unwrap();
        fs::write(p.join("hemlig"), "").unwrap();
        fs::write(p.join(".hidden"), "hemlig\n").unwrap();
        std::os::unix::fs::symlink("saknas", p.join("trasig")).unwrap();
        let mut v = read_dir(p, true).unwrap();
        sort(&mut v, Sort::default());
        assert_eq!(names(&v)[0], "mapp");
        assert_eq!(v[0].children, Some(1));
        let hidden: Vec<_> = v.iter().filter(|e| e.hidden).map(|e| e.name.as_str()).collect();
        assert_eq!(hidden, [".dold", ".hidden", "hemlig"]);
        assert!(v.iter().find(|e| e.name == "trasig").unwrap().broken);
        v.retain(|e| !e.hidden && !e.broken);
        sort(&mut v, Sort { by: SortBy::Size, descending: true, folders_first: false });
        assert_eq!(names(&v), ["b.txt", "a.txt", "mapp"]);
    }
}
