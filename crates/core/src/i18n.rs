//! Swedish when the session's language is Swedish, otherwise English. The
//! same approach as the other programs in the LFS build.

use std::sync::OnceLock;

pub fn sv() -> bool {
    static SV: OnceLock<bool> = OnceLock::new();
    *SV.get_or_init(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .is_some_and(|v| v.starts_with("sv"))
    })
}

pub fn tr(swedish: &'static str, english: &'static str) -> &'static str {
    if sv() { swedish } else { english }
}

/// "3 objekt" / "3 items", with the singular where it differs.
pub fn items(n: usize) -> String {
    match (sv(), n) {
        (true, _) => format!("{n} objekt"),
        (false, 1) => "1 item".into(),
        (false, _) => format!("{n} items"),
    }
}
