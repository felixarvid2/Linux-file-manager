//! file:// addresses, and the two clipboard formats file managers share:
//! `text/uri-list` and `x-special/gnome-copied-files` (which also says if the
//! files were cut or copied).

use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, percent_encode};

const KEEP: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~');

pub const URI_LIST: &str = "text/uri-list";
pub const GNOME: &str = "x-special/gnome-copied-files";

pub fn encode(path: &Path) -> String {
    format!("file://{}", percent_encode(path.as_os_str().as_bytes(), KEEP))
}

/// Only absolute local paths; `file://host/…` for another host is refused.
pub fn decode(uri: &str) -> Option<PathBuf> {
    let rest = uri.trim().strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    if !rest.starts_with('/') {
        return None;
    }
    let bytes: Vec<u8> = percent_decode_str(rest).collect();
    (!bytes.contains(&0)).then(|| PathBuf::from(OsString::from_vec(bytes)))
}

pub fn to_uri_list(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| encode(p) + "\r\n").collect()
}

pub fn to_gnome(paths: &[PathBuf], cut: bool) -> String {
    let mut s = String::from(if cut { "cut" } else { "copy" });
    for p in paths {
        s.push('\n');
        s.push_str(&encode(p));
    }
    s
}

/// The paths, and whether they were cut.
pub fn parse(mime: &str, data: &[u8]) -> Option<(Vec<PathBuf>, bool)> {
    let text = std::str::from_utf8(data).ok()?;
    let mut lines = text.lines().map(|l| l.trim_end_matches(['\r', '\0'])).filter(|l| !l.is_empty());
    let cut = if mime == GNOME { lines.next()? == "cut" } else { false };
    let paths: Vec<_> = lines.filter(|l| !l.starts_with('#')).filter_map(decode).collect();
    (!paths.is_empty()).then_some((paths, cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let odd = PathBuf::from(OsString::from_vec(b"/hem/\xff b#c%?.txt".to_vec()));
        let paths = vec![PathBuf::from("/hem/räksmörgås 1.txt"), odd];
        assert_eq!(parse(URI_LIST, to_uri_list(&paths).as_bytes()), Some((paths.clone(), false)));
        assert_eq!(parse(GNOME, to_gnome(&paths, true).as_bytes()), Some((paths.clone(), true)));
        assert_eq!(parse(GNOME, to_gnome(&paths, false).as_bytes()), Some((paths, false)));
    }

    #[test]
    fn refuses_what_is_not_local() {
        assert_eq!(decode("https://example.com/a"), None);
        assert_eq!(decode("file://server/share"), None);
        assert_eq!(decode("file://localhost/a"), Some("/a".into()));
        assert_eq!(decode("file:///a%00b"), None);
        assert_eq!(parse(URI_LIST, b"# comment\r\n"), None);
    }
}
