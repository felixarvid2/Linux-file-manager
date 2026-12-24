//! Installed programs: which can open a file, which is the default, and
//! starting them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::config::{config_home, home};
use crate::{sv, tr, uri};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct App {
    /// The desktop file's name, `org.gnome.gedit.desktop`.
    pub id: String,
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub mimes: Vec<String>,
    pub terminal: bool,
    pub visible: bool,
    pub path: PathBuf,
}

pub fn in_path(program: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(program)).find(|p| p.is_file())
}

fn data_dirs() -> Vec<PathBuf> {
    let mine = std::env::var_os("XDG_DATA_HOME").map_or_else(|| home().join(".local/share"), PathBuf::from);
    let system = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty());
    let system = system.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    std::iter::once(mine).chain(system.split(':').map(PathBuf::from)).collect()
}

/// Every program with a desktop file; the user's own come before the system's.
pub fn installed() -> Vec<App> {
    let (mut out, mut seen) = (Vec::new(), HashSet::new());
    for dir in data_dirs() {
        let dir = dir.join("applications");
        for e in walkdir::WalkDir::new(&dir).follow_links(true).max_depth(4).into_iter().flatten() {
            if e.path().extension().is_none_or(|x| x != "desktop") {
                continue;
            }
            let id = e.path().strip_prefix(&dir).unwrap_or(e.path()).to_string_lossy().replace('/', "-");
            if !seen.insert(id.clone()) {
                continue;
            }
            if let Some(app) = fs::read_to_string(e.path()).ok().and_then(|s| parse(&s)) {
                out.push(App { id, path: e.path().into(), ..app });
            }
        }
    }
    out.sort_by(|a, b| crate::entry::natural_cmp(&a.name, &b.name));
    out
}

fn parse(text: &str) -> Option<App> {
    let mut map: HashMap<&str, &str> = HashMap::new();
    let mut inside = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if inside
            && !line.starts_with('#')
            && let Some((k, v)) = line.split_once('=')
        {
            map.insert(k.trim_end(), v.trim_start());
        }
    }
    let yes = |k| map.get(k).is_some_and(|v| *v == "true");
    if map.get("Type") != Some(&"Application") || yes("Hidden") {
        return None;
    }
    let name = if sv() { map.get("Name[sv]").or(map.get("Name")) } else { map.get("Name") };
    Some(App {
        name: (*name?).into(),
        exec: (*map.get("Exec")?).into(),
        icon: map.get("Icon").copied().unwrap_or_default().into(),
        mimes: map.get("MimeType").map_or_else(Vec::new, |m| m.split(';').filter(|s| !s.is_empty()).map(Into::into).collect()),
        terminal: yes("Terminal"),
        visible: !yes("NoDisplay"),
        ..App::default()
    })
}

/// The user's choices, from every mimeapps.list in the order they count.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Defaults(HashMap<String, Vec<String>>);

impl Defaults {
    pub fn load() -> Self {
        let mut dirs = vec![config_home()];
        let etc = std::env::var("XDG_CONFIG_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
        dirs.extend(etc.split(':').map(PathBuf::from));
        dirs.extend(data_dirs().into_iter().map(|d| d.join("applications")));
        let mut d = Self::default();
        for dir in dirs {
            for file in ["cosmic-mimeapps.list", "mimeapps.list"] {
                d.read(&fs::read_to_string(dir.join(file)).unwrap_or_default());
            }
        }
        d
    }

    fn read(&mut self, text: &str) {
        let mut inside = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                inside = line == "[Default Applications]";
            } else if inside && let Some((mime, ids)) = line.split_once('=') {
                let v = self.0.entry(mime.trim().into()).or_default();
                v.extend(ids.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from));
            }
        }
    }
}

/// Text formats that a plain text editor can open too.
fn is_text(mime: &str) -> bool {
    mime.starts_with("text/") || ["json", "xml", "toml", "yaml", "x-shellscript", "javascript"].iter().any(|t| mime.ends_with(t))
}

/// The programs that can open the type, the default first.
pub fn for_mime<'a>(apps: &'a [App], defaults: &Defaults, mime: &str) -> Vec<&'a App> {
    let mut out: Vec<&App> = Vec::new();
    let mut types = vec![mime];
    if is_text(mime) && mime != "text/plain" {
        types.push("text/plain");
    }
    for t in types {
        let chosen = defaults.0.get(t).into_iter().flatten().filter_map(|id| apps.iter().find(|a| a.id == *id));
        let able = apps.iter().filter(|a| a.mimes.iter().any(|m| m == t));
        for a in chosen.chain(able) {
            if !out.iter().any(|b| b.id == a.id) {
                out.push(a);
            }
        }
    }
    out
}

/// Records the choice in ~/.config/mimeapps.list, keeping everything else.
pub fn set_default(mime: &str, app: &App) {
    let file = config_home().join("mimeapps.list");
    let text = fs::read_to_string(&file).unwrap_or_default();
    crate::config::write_atomic(&file, with_default(&text, mime, &app.id).as_bytes());
}

fn with_default(text: &str, mime: &str, id: &str) -> String {
    let (mut out, mut inside, mut done) = (Vec::new(), false, false);
    let new = format!("{mime}={id}");
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[Default Applications]";
            out.push(line.to_string());
            if inside && !done {
                out.push(new.clone());
                done = true;
            }
        } else if !(inside && t.split_once('=').is_some_and(|(k, _)| k.trim() == mime)) {
            out.push(line.to_string());
        }
    }
    if !done {
        out.push("[Default Applications]".into());
        out.push(new);
    }
    out.join("\n") + "\n"
}

/// Splits like a shell but runs nothing: quotes and backslashes only.
pub fn split(command: &str) -> Vec<String> {
    let (mut out, mut word, mut any) = (Vec::new(), String::new(), false);
    let mut quote = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None | Some('"'), '\\') => word.extend(chars.next()),
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            (None, c) => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

/// The command lines to run: one, or one per file when the program takes
/// only one at a time (%f, %u). File names are always whole arguments.
pub fn expand(exec: &str, files: &[PathBuf], name: &str) -> Vec<Vec<std::ffi::OsString>> {
    let words = split(exec);
    let single = words.iter().any(|w| w.contains("%f") || w.contains("%u"));
    let groups: Vec<&[PathBuf]> = if single && files.len() > 1 { files.chunks(1).collect() } else { vec![files] };
    groups
        .into_iter()
        .map(|files| {
            let mut out: Vec<std::ffi::OsString> = Vec::new();
            for w in &words {
                match w.as_str() {
                    "%F" | "%f" => out.extend(files.iter().map(Into::into)),
                    "%U" | "%u" => out.extend(files.iter().map(|f| uri::encode(f).into())),
                    "%i" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" | "%k" => {}
                    "%c" => out.push(name.into()),
                    w => {
                        let first = files.first();
                        let path = first.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                        let url = first.map(|f| uri::encode(f)).unwrap_or_default();
                        let w = w.replace("%f", &path).replace("%u", &url).replace("%c", name).replace("%%", "%");
                        out.push(w.into());
                    }
                }
            }
            out
        })
        .filter(|v| !v.is_empty())
        .collect()
}

pub fn launch(app: &App, files: &[PathBuf]) -> Result<(), String> {
    for mut args in expand(&app.exec, files, &app.name) {
        if app.terminal {
            let mut t = terminal().ok_or(tr("Ingen terminal hittades.", "No terminal was found."))?;
            t.append(&mut args);
            args = t;
        }
        spawn(&args, None)?;
    }
    Ok(())
}

fn terminal() -> Option<Vec<std::ffi::OsString>> {
    // The LFS build's own first
    let known = ["ai-terminal", "cosmic-term", "ghostty", "alacritty", "kitty", "foot", "konsole", "gnome-terminal", "xterm"];
    let name = known.into_iter().find(|n| in_path(n).is_some())?;
    Some(match name {
        "gnome-terminal" => vec![name.into(), "--".into()],
        "kitty" | "foot" => vec![name.into()],
        _ => vec![name.into(), "-e".into()],
    })
}

pub fn open_terminal(dir: &Path) -> Result<(), String> {
    let t = terminal().ok_or(tr("Ingen terminal hittades.", "No terminal was found."))?;
    let mut args = vec![t[0].clone()];
    if t[0] == "cosmic-term" {
        args.extend(["--working-directory".into(), dir.into()]);
    }
    spawn(&args, Some(dir))
}

/// Starts a program that goes on when this one is closed.
pub fn spawn(args: &[std::ffi::OsString], dir: Option<&Path>) -> Result<(), String> {
    let mut c = Command::new(&args[0]);
    c.args(&args[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let mut child = c.spawn().map_err(|e| format!("{}: {e}", args[0].to_string_lossy()))?;
    std::thread::spawn(move || child.wait()); // so that it does not become a zombie
    Ok(())
}

/// Adds the file to the list of recently used that the desktop keeps.
pub fn note_recent(path: &Path, mime: &str) {
    let file = data_dirs()[0].join("recently-used.xbel");
    let now = jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let text = fs::read_to_string(&file).unwrap_or_default();
    if let Some(new) = with_recent(&text, &uri::encode(path), mime, &now) {
        let tmp = file.with_extension(format!("stowfold{}", std::process::id()));
        let ok = fs::File::create(&tmp).and_then(|mut f| f.write_all(new.as_bytes())).is_ok();
        if !ok || fs::rename(&tmp, &file).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
}

fn with_recent(text: &str, uri: &str, mime: &str, now: &str) -> Option<String> {
    let uri = uri.replace('&', "&amp;");
    let entry = format!(
        "  <bookmark href=\"{uri}\" added=\"{now}\" modified=\"{now}\" visited=\"{now}\">\n    <info>\n      \
         <metadata owner=\"http://freedesktop.org\">\n        <mime:mime-type type=\"{mime}\"/>\n        \
         <bookmark:applications>\n          <bookmark:application name=\"Stowfold\" exec=\"&apos;stowfold %u&apos;\" \
         modified=\"{now}\" count=\"1\"/>\n        </bookmark:applications>\n      </metadata>\n    </info>\n  </bookmark>\n"
    );
    if text.trim().is_empty() {
        return Some(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xbel version=\"1.0\"\n      \
             xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\"\n      \
             xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\"\n>\n{entry}</xbel>\n"
        ));
    }
    // The old entry for the same file goes, the new one is last. If the file
    // is not as expected it is left alone.
    let mut text = text.to_string();
    if let Some(i) = text.find(&format!("<bookmark href=\"{uri}\"")) {
        let end = i + text[i..].find("</bookmark>")? + "</bookmark>".len();
        let start = text[..i].rfind('\n').map_or(i, |n| n + 1);
        let end = end + usize::from(text[end..].starts_with('\n'));
        text.replace_range(start..end, "");
    }
    let end = text.rfind("</xbel>")?;
    text.insert_str(end, &entry);
    Some(text)
}

/// Recently used files that still exist, newest first.
pub fn recent(max: usize) -> Vec<PathBuf> {
    let text = fs::read_to_string(data_dirs()[0].join("recently-used.xbel")).unwrap_or_default();
    let mut v = parse_recent(&text);
    v.retain(|p| p.is_file());
    v.truncate(max);
    v
}

fn parse_recent(text: &str) -> Vec<PathBuf> {
    let attr = |tag: &str, name: &str| {
        let s = tag.split_once(&format!(" {name}=\""))?.1;
        Some(s.split_once('"')?.0.replace("&amp;", "&").replace("&apos;", "'"))
    };
    let mut v: Vec<(String, PathBuf)> = text
        .split("<bookmark ")
        .skip(1)
        .filter_map(|b| {
            let tag = format!(" {}", b.split_once('>')?.0);
            let time = attr(&tag, "visited").max(attr(&tag, "modified")).unwrap_or_default();
            Some((time, uri::decode(&attr(&tag, "href")?)?))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_files() {
        let a = parse("[Desktop Entry]\nType=Application\nName=Kladd\nExec=kladd %F\nMimeType=text/plain;text/markdown;\n[Desktop Action x]\nName=Fel\nExec=fel\n").unwrap();
        assert_eq!((a.name.as_str(), a.exec.as_str(), a.mimes.len(), a.visible), ("Kladd", "kladd %F", 2, true));
        assert!(parse("[Desktop Entry]\nType=Link\nName=x\nExec=y").is_none());
        assert!(parse("[Desktop Entry]\nType=Application\nHidden=true\nName=x\nExec=y").is_none());
    }

    #[test]
    fn names_are_never_commands() {
        let evil = PathBuf::from("/a/; rm -rf $HOME \"x\".txt");
        let v = expand("prog --open \"a b\" %F", &[evil.clone(), "/b".into()], "P");
        assert_eq!(v, [vec!["prog".into(), "--open".into(), "a b".into(), evil.clone().into_os_string(), "/b".into()]]);
        assert_eq!(expand("p %f", &[evil, "/b".into()], "P").len(), 2);
        assert_eq!(expand("p %u", &["/å b".into()], "P")[0][1], "file:///%C3%A5%20b");
        assert_eq!(expand("p --x=%f 100%%", &["/b".into()], "P")[0], ["p", "--x=/b", "100%"]);
        assert_eq!(expand("p", &["/b".into()], "P")[0], ["p"]);
        assert_eq!(split(r#"a 'b c' "d\"e" f\ g """#), ["a", "b c", "d\"e", "f g", ""]);
    }

    #[test]
    fn defaults_come_first() {
        let app = |id: &str, m: &[&str]| App { id: id.into(), mimes: m.iter().map(|s| (*s).into()).collect(), ..App::default() };
        let apps = [app("a.desktop", &["text/plain"]), app("b.desktop", &["text/plain", "image/png"]), app("r.desktop", &["text/rust"])];
        let mut d = Defaults::default();
        d.read("[Added Associations]\ntext/plain=a.desktop\n[Default Applications]\ntext/plain=saknas.desktop;b.desktop\n");
        let ids = |m: &str| for_mime(&apps, &d, m).iter().map(|a| a.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids("text/plain"), ["b.desktop", "a.desktop"]);
        assert_eq!(ids("text/rust"), ["r.desktop", "b.desktop", "a.desktop"]);
        assert!(ids("video/mp4").is_empty());
        let t = with_default("[Default Applications]\ntext/plain=a.desktop\nx/y=z\n[Other]\ntext/plain=q\n", "text/plain", "b.desktop");
        assert_eq!(t, "[Default Applications]\ntext/plain=b.desktop\nx/y=z\n[Other]\ntext/plain=q\n");
        assert_eq!(with_default("", "a/b", "c"), "[Default Applications]\na/b=c\n");
    }

    #[test]
    fn recent_files() {
        let one = with_recent("", "file:///a&b", "text/plain", "2026-01-01T00:00:00Z").unwrap();
        let two = with_recent(&one, "file:///c", "text/plain", "2026-01-02T00:00:00Z").unwrap();
        assert_eq!(parse_recent(&two), [Path::new("/c"), Path::new("/a&b")]);
        let again = with_recent(&two, "file:///a&b", "text/plain", "2026-01-03T00:00:00Z").unwrap();
        assert_eq!(parse_recent(&again), [Path::new("/a&b"), Path::new("/c")]);
        assert_eq!(again.matches("<bookmark ").count(), 2);
        assert!(with_recent("not xml", "file:///c", "x", "y").is_none());
    }
}
