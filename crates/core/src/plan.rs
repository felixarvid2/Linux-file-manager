//! What the agent suggests be done with the files: read from its answer,
//! checked, shown, and then carried out as one change that can be undone.
//!
//! Nothing the agent writes is trusted. It can only name files that it was
//! shown, only put them in the folder or under the home folder, never in or
//! as something hidden, and nothing is ever overwritten or deleted.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::ask::Given;
use crate::ops::{self, Outcome, Progress};
use crate::{config, items, kind, tags, tr};

const FENCE: &str = "```stowfold";

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Tag {
        files: Vec<PathBuf>,
        tag: String,
    },
    Folder(PathBuf),
    /// Into a folder, with the names they have.
    Move {
        files: Vec<PathBuf>,
        to: PathBuf,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
    },
    Trash(Vec<PathBuf>),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    pub title: String,
    pub root: PathBuf,
    /// And whether it is to be done.
    pub steps: Vec<(Step, bool)>,
    pub select: Vec<PathBuf>,
    /// Where, and what in the words of the search field.
    pub find: Option<(PathBuf, String)>,
    /// What was not understood or not allowed, and why.
    pub left_out: Vec<String>,
}

/// What there is to read of an answer that is still being written: the
/// suggestion, once it begins, is not for reading.
pub fn readable(answer: &str) -> &str {
    let (mut at, mut code) = (0, false);
    for l in answer.split_inclusive('\n') {
        let t = l.trim();
        // The last line may be about to become one
        let begun = !l.ends_with('\n') && !t.is_empty() && FENCE.starts_with(t);
        if !code && (t.starts_with(FENCE) || begun) {
            return answer[..at].trim_end();
        }
        code ^= t.starts_with("```");
        at += l.len();
    }
    answer
}

/// The suggestion in a finished answer.
pub fn find(answer: &str) -> Option<&str> {
    let mut rest = answer;
    let mut last = None;
    while let Some(i) = rest.find(FENCE) {
        let body = &rest[i + FENCE.len()..];
        let end = body.find("\n```").unwrap_or(body.len());
        last = Some(body[..end].trim());
        rest = &body[end..];
    }
    last
}

fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Where something is to be put.
fn target(root: &Path, text: &str) -> Result<PathBuf, String> {
    let bad = |why: &str| Err(format!("{text}: {why}"));
    let (base, rel) = match text.strip_prefix("~/") {
        Some(r) => (config::home(), r),
        None if text == "~" => return Ok(config::home()),
        None => (root.to_path_buf(), text.strip_prefix("./").unwrap_or(text)),
    };
    let mut p = base.clone();
    for c in Path::new(rel.trim_end_matches('/')).components() {
        let Component::Normal(n) = c else {
            return bad(tr("ligger utanför mappen", "is outside the folder"));
        };
        let n = n.to_string_lossy();
        if n.starts_with('.') {
            return bad(tr("är dold", "is hidden"));
        }
        if ops::valid_name(&n).is_err() || n.chars().any(char::is_control) {
            return bad(tr("är inget namn", "is not a name"));
        }
        p.push(&*n);
    }
    if p == base {
        return bad(tr("är inget namn", "is not a name"));
    }
    if leads_to_hidden(&base, &p) { bad(tr("är dold", "is hidden")) } else { Ok(p) }
}

/// A link on the way may lead to something hidden, such as ~/.ssh, though its
/// own name does not say so. `base` may itself be hidden: it is what is shown.
fn leads_to_hidden(base: &Path, p: &Path) -> bool {
    let Some(real) = p.ancestors().find_map(|a| a.canonicalize().ok()) else { return true };
    let within = |top: &Path| real.strip_prefix(top.canonicalize().ok()?).ok().map(Path::to_path_buf);
    let rest = within(base).or_else(|| within(&config::home())).unwrap_or_else(|| real.clone());
    rest.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
}

/// The new name keeps the ending that tells what kind of file it is.
fn keep_extension(from: &Path, to: PathBuf) -> PathBuf {
    if from.is_dir() {
        return to;
    }
    let norm = |p: &Path| kind::extension(&name(p)).replace("jpeg", "jpg");
    let had = kind::extension(&name(from));
    if had.is_empty() || norm(from) == norm(&to) { to } else { to.with_file_name(format!("{}.{had}", name(&to))) }
}

struct Reader<'a> {
    given: &'a Given,
    plan: Plan,
    /// Moved, renamed or trashed already.
    used: HashSet<PathBuf>,
    taken: HashSet<PathBuf>,
}

impl Reader<'_> {
    fn no(&mut self, what: &str, why: &str) {
        self.plan.left_out.push(format!("{what}: {why}"));
    }

    fn files(&mut self, v: &Value) -> Vec<PathBuf> {
        let one = [v.clone()];
        let mut found = vec![];
        for n in v.as_array().map_or(&one[..], |a| &a[..]) {
            let Some(n) = n.as_str() else { continue };
            let plain = n.strip_prefix("./").unwrap_or(n).trim_end_matches('/');
            match self.given.names.iter().find(|g| g.0 == plain) {
                Some((_, p)) if p.symlink_metadata().is_err() => self.no(n, tr("finns inte längre", "is gone")),
                Some((_, p)) if !found.contains(p) => found.push(p.clone()),
                Some(_) => {}
                None => self.no(n, tr("har agenten inte fått se", "has not been shown to the agent")),
            }
        }
        found
    }

    /// Those that nothing else is to be done with.
    fn once(&mut self, files: Vec<PathBuf>) -> Vec<PathBuf> {
        files
            .into_iter()
            .filter(|f| {
                let new = !self.used.iter().any(|u| f.starts_with(u) || u.starts_with(f));
                if new {
                    self.used.insert(f.clone());
                } else {
                    self.no(&name(f), tr("är med två gånger", "is there twice"));
                }
                new
            })
            .collect()
    }

    /// Whether `from` can be put at `to`.
    fn free(&mut self, from: &Path, to: &Path) -> bool {
        if from == to {
            return false; // it is there
        }
        if to.starts_with(from) {
            self.no(&name(from), tr("en mapp kan inte läggas i sig själv", "a folder cannot be put inside itself"));
        } else if to.symlink_metadata().is_ok() {
            self.no(&config::short(to), tr("finns redan", "already exists"));
        } else if !self.taken.insert(to.to_path_buf()) {
            self.no(&config::short(to), tr("skulle bli två", "would become two"));
        } else {
            return true;
        }
        false
    }

    fn folder(&mut self, v: Option<&Value>) -> Option<PathBuf> {
        let r = target(&self.given.root, v?.as_str()?.trim());
        match r {
            Ok(p) if p.symlink_metadata().is_ok() && !p.is_dir() => {
                self.no(&config::short(&p), tr("är ingen mapp", "is not a folder"));
                None
            }
            Ok(p) => Some(p),
            Err(e) => {
                self.plan.left_out.push(e);
                None
            }
        }
    }

    fn step(&mut self, s: &Value) {
        let step = if let Some(v) = s.get("move") {
            let Some(to) = self.folder(s.get("to")) else { return };
            let files = self.files(v);
            let files = self.once(files);
            let files: Vec<_> = files.into_iter().filter(|f| f.file_name().is_some_and(|n| self.free(f, &to.join(n)))).collect();
            if files.is_empty() {
                return;
            }
            Step::Move { files, to }
        } else if let Some(v) = s.get("rename") {
            let (files, to) = (self.files(v), s.get("to").and_then(Value::as_str).unwrap_or_default().trim());
            let [from] = &files[..] else { return };
            // Only a name: it stays in its folder, wherever that is
            let base = if to.contains('/') { self.given.root.clone() } else { from.parent().unwrap_or(from).to_path_buf() };
            let to = match target(&base, to) {
                Ok(p) => keep_extension(from, p),
                Err(e) => return self.plan.left_out.push(e),
            };
            if from == &to || self.once(files.clone()).is_empty() || !self.free(from, &to) {
                return;
            }
            Step::Rename { from: from.clone(), to }
        } else if let Some(v) = s.get("trash") {
            let files = self.files(v);
            let files = self.once(files);
            if files.is_empty() {
                return;
            }
            Step::Trash(files)
        } else if let Some(v) = s.get("folder") {
            let Some(p) = self.folder(Some(v)) else { return };
            if p.is_dir() {
                return;
            }
            Step::Folder(p)
        } else if let Some(v) = s.get("tag") {
            let word = s.get("with").and_then(Value::as_str).unwrap_or_default().to_lowercase();
            let Some(tag) = tags::TAGS.iter().find(|t| [t.0, t.1, t.2].iter().any(|n| n.to_lowercase() == word)) else {
                return self.no(&word, tr("är ingen etikett", "is not a tag"));
            };
            let mut files = self.files(v);
            files.retain(|f| !tags::read(f).iter().any(|t| t == tag.0));
            if files.is_empty() {
                return;
            }
            Step::Tag { files, tag: tag.0.into() }
        } else if let Some(v) = s.get("select") {
            let files = self.files(v);
            self.plan.select.extend(files);
            return;
        } else if let Some(q) = s.get("find").and_then(Value::as_str) {
            let at = s.get("in").and_then(Value::as_str).unwrap_or("~").trim();
            let root = if matches!(at, "." | "./" | "") { Ok(self.given.root.clone()) } else { target(&self.given.root, at) };
            let q: String = q.chars().filter(|c| !c.is_control()).take(200).collect();
            match root {
                Ok(r) if r.is_dir() && !q.trim().is_empty() => self.plan.find = Some((r, q)),
                Ok(r) => self.no(&config::short(&r), tr("finns inte", "does not exist")),
                Err(e) => self.plan.left_out.push(e),
            }
            return;
        } else {
            return self.no(&s.to_string().chars().take(80).collect::<String>(), tr("förstods inte", "was not understood"));
        };
        self.plan.steps.push((step, true));
    }
}

impl Plan {
    /// Reads and checks. Looks at the disk; quick, but not for every frame.
    pub fn read(text: &str, given: &Given) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|_| tr("Förslaget gick inte att läsa.", "The suggestion could not be read."))?;
        let title: String =
            v.get("title").and_then(Value::as_str).unwrap_or_default().chars().filter(|c| !c.is_control()).take(80).collect();
        let plan = Plan { title, root: given.root.clone(), ..Plan::default() };
        let mut r = Reader { given, plan, used: HashSet::new(), taken: HashSet::new() };
        for s in v.get("steps").and_then(Value::as_array).map_or(&[][..], |a| &a[..]) {
            r.step(s);
        }
        // Into what is itself on its way somewhere else
        let used = r.used;
        let mut plan = r.plan;
        plan.steps.retain(|(s, _)| {
            let to = match s {
                Step::Move { to, .. } | Step::Rename { to, .. } | Step::Folder(to) => to,
                _ => return true,
            };
            let ok = !used.iter().any(|u| to.starts_with(u));
            if !ok {
                plan.left_out.push(format!("{}: {}", config::short(to), tr("flyttas själv", "is itself moved")));
            }
            ok
        });
        Ok(plan)
    }

    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.select.is_empty() && self.find.is_none()
    }

    /// How many files and folders it does something with.
    pub fn count(&self) -> usize {
        let on = self.steps.iter().filter(|s| s.1);
        on.map(|(s, _)| match s {
            Step::Tag { files, .. } | Step::Move { files, .. } | Step::Trash(files) => files.len(),
            Step::Folder(_) | Step::Rename { .. } => 1,
        })
        .sum()
    }

    pub fn summary(&self) -> String {
        if self.title.is_empty() { items(self.count()) } else { self.title.clone() }
    }

    /// Does what is chosen. Slow; not for the UI thread.
    pub fn carry_out(&self, progress: &Progress) -> Outcome {
        let on = || self.steps.iter().filter(|s| s.1).map(|s| &s.0);
        let (mut tagged, mut folders, mut moves, mut trash) = (vec![], vec![], vec![], vec![]);
        for s in on() {
            match s {
                Step::Tag { files, tag } => tagged.extend(files.iter().map(|f| (f.clone(), tag.clone()))),
                Step::Folder(p) => folders.push(p.clone()),
                Step::Move { files, to } => {
                    moves.extend(files.iter().filter_map(|f| Some((f.clone(), to.join(f.file_name()?)))));
                }
                Step::Rename { from, to } => moves.push((from.clone(), to.clone())),
                Step::Trash(files) => trash.extend(files.iter().cloned()),
            }
        }
        ops::arrange(&tagged, &folders, &moves, &trash, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn given(root: &Path, names: &[&str]) -> Given {
        for n in names {
            let p = root.join(n);
            if let Some(d) = n.strip_suffix('/') {
                fs::create_dir_all(root.join(d)).unwrap();
            } else {
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, n).unwrap();
            }
        }
        let names = names.iter().map(|n| n.trim_end_matches('/')).map(|n| (n.into(), root.join(n))).collect();
        Given { root: root.into(), names, ..Given::default() }
    }

    #[test]
    fn the_suggestion_is_not_read_aloud() {
        let a = "Så här.\n\n```stowfold\n{\"steps\": []}\n```\n";
        assert_eq!(readable(a), "Så här.");
        assert_eq!(readable("Så här.\n``"), "Så här.");
        assert_eq!(readable("Så här.\n```st"), "Så här.");
        assert_eq!(readable("Kod:\n```sh\nls\n```"), "Kod:\n```sh\nls\n```");
        // Could still become either, and then it is not ours
        assert_eq!(readable("Kod:\n```s"), "Kod:");
        assert_eq!(readable("Kod:\n```sh"), "Kod:\n```sh");
        assert_eq!(find(a), Some("{\"steps\": []}"));
        assert_eq!(find("```stowfold\n{}"), Some("{}"));
        assert_eq!(find("```json\n{}\n```"), None);
    }

    #[test]
    fn only_what_is_allowed() {
        let d = tempfile::tempdir().unwrap();
        let g = given(d.path(), &["a.jpg", "b.jpg", "c.pdf", "x.tmp", "Bilder/", "Bilder/b.jpg", "Arkiv/"]);
        let g = Given { names: g.names.into_iter().filter(|n| !n.0.starts_with("Bilder/")).collect(), ..g };
        fs::write(d.path().join("hemlig"), "").unwrap();
        let read = |s: &str| Plan::read(&format!("{{\"title\": \"T\", \"steps\": [{s}]}}"), &g).unwrap();
        let at = |s: &str| d.path().join(s);

        let p = read(r#"{"move": ["a.jpg", "b.jpg", "hemlig"], "to": "Bilder/"}"#);
        assert_eq!(p.steps, [(Step::Move { files: vec![at("a.jpg")], to: at("Bilder") }, true)]);
        assert_eq!(p.left_out.len(), 2); // b.jpg is there, hemlig was never shown

        for bad in ["../ut", "/etc", "Bilder/../../ut", ".dold", "~/.ssh", "~/../x", "", "a.jpg", "."] {
            let p = read(&format!(r#"{{"move": ["a.jpg"], "to": "{bad}"}}"#));
            assert!(p.is_empty() && p.left_out.len() == 1, "{bad}: {p:?}");
        }
        for bad in ["../a", ".bashrc", "/etc/x.pdf", "a/../../x.pdf", "", "a\\u0000b"] {
            let p = read(&format!(r#"{{"rename": "c.pdf", "to": "{bad}"}}"#));
            assert!(p.is_empty() && p.left_out.len() == 1, "{bad}: {p:?}");
        }
        // Nor by way of a link
        fs::create_dir_all(at(".gömd/i")).unwrap();
        for (link, to) in [("Länk", ".gömd"), ("Djup", ".gömd/i"), ("Bra", "Arkiv")] {
            std::os::unix::fs::symlink(at(to), at(link)).unwrap();
        }
        for (to, ok) in [("Länk", false), ("Länk/Ny", false), ("Djup", false), ("Bra", true), ("Bra/Ny", true)] {
            let p = read(&format!(r#"{{"move": ["a.jpg"], "to": "{to}"}}"#));
            assert_eq!((p.steps.len(), p.left_out.len()), if ok { (1, 0) } else { (0, 1) }, "{to}: {p:?}");
        }
        // The ending is kept, and a name alone stays in the folder
        let to = |s: &str| match &read(&format!(r#"{{"rename": "c.pdf", "to": "{s}"}}"#)).steps[0].0 {
            Step::Rename { to, .. } => to.clone(),
            s => panic!("{s:?}"),
        };
        assert_eq!(
            [to("Hyra"), to("Hyra.PDF"), to("Hyra.exe"), to("Ny/Hyra.pdf")],
            ["Hyra.pdf", "Hyra.PDF", "Hyra.exe.pdf", "Ny/Hyra.pdf"].map(at)
        );

        // Each file once, and nothing into what is itself moved
        let p = read(
            r#"{"trash": "x.tmp"}, {"move": "x.tmp", "to": "Ny"}, {"move": "Arkiv", "to": "Bilder"}, {"move": "a.jpg", "to": "Arkiv"}"#,
        );
        assert_eq!((p.steps.len(), p.left_out.len()), (2, 2), "{p:?}");
        let p = read(
            r#"{"move": "Arkiv", "to": "Arkiv/Ny"}, {"rename": "a.jpg", "to": "z.jpg"}, {"rename": "b.jpg", "to": "z.jpg"}, {"x": 1}"#,
        );
        assert_eq!((p.steps.len(), p.left_out.len()), (1, 3), "{p:?}");

        let p = read(r#"{"select": ["a.jpg", "a.jpg"]}, {"find": "typ:pdf hyra", "in": "."}"#);
        assert_eq!((p.select.len(), p.find.clone()), (1, Some((d.path().into(), "typ:pdf hyra".into()))));
        assert!(Plan::read("inte json", &g).is_err());
        assert!(Plan::read("[]", &g).unwrap().is_empty());
    }

    #[test]
    fn done_and_undone_as_one() {
        let _turn = ops::tests::trash_home();
        let d = tempfile::tempdir().unwrap();
        let g = given(d.path(), &["a.jpg", "b.jpg", "scan.pdf", "x.tmp"]);
        let all = || {
            let mut v: Vec<_> = walkdir::WalkDir::new(d.path())
                .min_depth(1)
                .into_iter()
                .flatten()
                .map(|e| e.path().strip_prefix(d.path()).unwrap().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        let before = all();
        let text = r#"{"title": "Städa", "steps": [{"tag": ["a.jpg"], "with": "Röd"}, {"move": ["a.jpg", "b.jpg"], "to": "Bilder/Resa"},
            {"folder": "Bilder/Tom"}, {"rename": "scan.pdf", "to": "Papper/Hyra.pdf"}, {"trash": ["x.tmp"]}]}"#;
        let mut p = Plan::read(text, &g).unwrap();
        assert!(p.left_out.is_empty() && p.steps.len() == 5, "{p:?}");
        // The file system of the tests may lack tags
        let tags = tags::write(&d.path().join("b.jpg"), &["red".into()]).is_ok();
        if !tags {
            p.steps.remove(0);
        }
        let done = p.carry_out(&Progress::default());
        assert!(done.errors.is_empty(), "{:?}", done.errors);
        let after = ["Bilder", "Bilder/Resa", "Bilder/Resa/a.jpg", "Bilder/Resa/b.jpg", "Bilder/Tom", "Papper", "Papper/Hyra.pdf"];
        assert_eq!(all(), after);
        assert_eq!(tags::read(&d.path().join("Bilder/Resa/a.jpg")).len(), usize::from(tags));
        let back = ops::undo(done.change.unwrap(), &Progress::default());
        assert!(back.errors.is_empty(), "{:?}", back.errors);
        assert_eq!(all(), before);
        assert!(tags::read(&d.path().join("a.jpg")).is_empty());
        let again = ops::undo(back.change.unwrap(), &Progress::default());
        assert!(again.errors.is_empty(), "{:?}", again.errors);
        assert_eq!(all(), after);
        // Turned off is not done
        ops::undo(again.change.unwrap(), &Progress::default());
        p.steps.iter_mut().for_each(|s| s.1 = false);
        assert!(p.carry_out(&Progress::default()).change.is_none() && p.count() == 0);
    }
}
