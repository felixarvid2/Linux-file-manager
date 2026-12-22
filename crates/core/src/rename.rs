//! Renaming many files at once, with a preview of every new name.

use std::path::{Path, PathBuf};

use crate::kind::extension;
use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Case {
    #[default]
    Keep,
    Lower,
    Upper,
    /// First letter of every word
    Title,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub find: String,
    pub replace: String,
    pub regex: bool,
    /// `{namn}` or `{name}`: the old name. `{n}`, `{nn}`, `{nnn}`: a number
    /// with that many digits. `{datum}` or `{date}`: when it was changed.
    pub template: String,
    pub start: usize,
    pub case: Case,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            regex: false,
            template: tr("{namn}", "{name}").into(),
            start: 1,
            case: Case::Keep,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub path: PathBuf,
    pub old: String,
    pub new: String,
    pub error: Option<String>,
}

/// The new names. The extension is never touched. An error for a line means
/// that nothing should be renamed until it is fixed.
pub fn plan(paths: &[PathBuf], rule: &Rule) -> Result<Vec<Line>, String> {
    let pattern = if rule.find.is_empty() {
        None
    } else {
        let text = if rule.regex { rule.find.clone() } else { regex::escape(&rule.find) };
        Some(regex::Regex::new(&text).map_err(|_| tr("Ogiltigt reguljärt uttryck", "Invalid regular expression"))?)
    };
    // "$2_$1" means group 2, "_", group 1 to everyone but the regex crate,
    // which would look for a group called "2_"
    let replace = regex::Regex::new(r"\$(\d+)").expect("valid").replace_all(&rule.replace, "$${$1}").into_owned();
    let mut lines: Vec<Line> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let old = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let ext_len = if p.is_dir() { 0 } else { extension(&old).len() };
            let (stem, ext) = if ext_len == 0 { (&old[..], "") } else { old.split_at(old.len() - ext_len - 1) };
            let mut s = stem.to_string();
            if let Some(re) = &pattern {
                s = if rule.regex {
                    re.replace_all(&s, replace.as_str()).into_owned()
                } else {
                    re.replace_all(&s, regex::NoExpand(&rule.replace)).into_owned()
                };
            }
            s = match rule.case {
                Case::Keep => s,
                Case::Lower => s.to_lowercase(),
                Case::Upper => s.to_uppercase(),
                Case::Title => title(&s),
            };
            let new = fill(&rule.template, &s, rule.start + i, p) + ext;
            let error = crate::ops::valid_name(&new).err();
            Line { path: p.clone(), old, new, error }
        })
        .collect();
    // Two that would get the same name, or one that is taken by another file
    for i in 0..lines.len() {
        if lines[i].error.is_some() {
            continue;
        }
        let to = lines[i].path.with_file_name(&lines[i].new);
        let twice = lines.iter().enumerate().any(|(j, l)| j != i && l.path.with_file_name(&l.new) == to);
        let taken = to != lines[i].path && to.symlink_metadata().is_ok() && !lines.iter().any(|l| l.path == to);
        if twice {
            lines[i].error = Some(tr("samma namn som en annan", "same name as another").into());
        } else if taken {
            lines[i].error = Some(tr("finns redan", "already exists").into());
        }
    }
    Ok(lines)
}

fn title(s: &str) -> String {
    let mut start = true;
    s.chars()
        .flat_map(|c| {
            let v: Vec<char> = if start { c.to_uppercase().collect() } else { c.to_lowercase().collect() };
            start = !c.is_alphanumeric() && c != '\'';
            v
        })
        .collect()
}

fn fill(template: &str, name: &str, number: usize, path: &Path) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find('}') else { break };
        let token = &rest[1..end];
        match token {
            "namn" | "name" => out.push_str(name),
            "datum" | "date" => {
                let t = path.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                out.push_str(crate::entry::full_time(t).get(..10).unwrap_or_default());
            }
            t if !t.is_empty() && t.bytes().all(|b| b == b'n') => {
                out.push_str(&format!("{number:0width$}", width = t.len()));
            }
            _ => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(files: &[&str], rule: Rule) -> Vec<String> {
        let paths: Vec<_> = files.iter().map(|f| PathBuf::from("/finns/inte").join(f)).collect();
        plan(&paths, &rule).unwrap().into_iter().map(|l| l.new).collect()
    }

    #[test]
    fn numbering_and_replacing() {
        let r = Rule { template: "Semester {nnn}".into(), start: 9, ..Rule::default() };
        assert_eq!(names(&["a.jpg", "b.tar.gz"], r), ["Semester 009.jpg", "Semester 010.tar.gz"]);
        let r = Rule { find: "IMG_".into(), replace: "$1".into(), ..Rule::default() };
        assert_eq!(names(&["IMG_1.jpg"], r), ["$11.jpg"]);
        let r = Rule {
            find: r"(\d+)-(\d+)".into(),
            replace: "$2_$1".into(),
            regex: true,
            template: "{name} {okänd}".into(),
            ..Rule::default()
        };
        assert_eq!(names(&["1-2.txt"], r), ["2_1 {okänd}.txt"]);
    }

    #[test]
    fn letter_case() {
        let r = |case| Rule { case, ..Rule::default() };
        assert_eq!(names(&["åsas FEST.PNG"], r(Case::Title)), ["Åsas Fest.PNG"]);
        assert_eq!(names(&["Åsa.PNG"], r(Case::Lower)), ["åsa.PNG"]);
    }

    #[test]
    fn finds_problems() {
        let d = tempfile::tempdir().unwrap();
        for f in ["a.txt", "b.txt", "x.txt"] {
            std::fs::write(d.path().join(f), "").unwrap();
        }
        let two = [d.path().join("a.txt"), d.path().join("b.txt")];
        let l = plan(&two, &Rule { template: "samma".into(), ..Rule::default() }).unwrap();
        assert!(l.iter().all(|l| l.error.is_some()));
        let l = plan(&two[..1], &Rule { template: "x".into(), ..Rule::default() }).unwrap();
        assert!(l[0].error.is_some());
        let l = plan(&two[..1], &Rule { template: "a/b".into(), ..Rule::default() }).unwrap();
        assert!(l[0].error.is_some());
        assert!(plan(&two, &Rule { find: "(".into(), regex: true, ..Rule::default() }).is_err());
        assert!(plan(&two, &Rule { find: "(".into(), ..Rule::default() }).is_ok());
        // swapping a and b is allowed: both are being renamed
        let r = Rule { template: "{n}".into(), ..Rule::default() };
        assert!(plan(&two, &r).unwrap().iter().all(|l| l.error.is_none()));
    }
}
