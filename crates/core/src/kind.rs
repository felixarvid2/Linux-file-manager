//! What sort of thing a file is: decides its icon, colour and preview.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    Image,
    Video,
    Audio,
    Pdf,
    Document,
    Sheet,
    Slides,
    Archive,
    Code,
    Text,
    Font,
    Disk,
    Package,
    Program,
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        use crate::tr;
        match self {
            Kind::Folder => tr("Mapp", "Folder"),
            Kind::Image => tr("Bild", "Image"),
            Kind::Video => tr("Video", "Video"),
            Kind::Audio => tr("Ljud", "Audio"),
            Kind::Pdf => "PDF",
            Kind::Document => tr("Dokument", "Document"),
            Kind::Sheet => tr("Kalkylblad", "Spreadsheet"),
            Kind::Slides => tr("Presentation", "Presentation"),
            Kind::Archive => tr("Arkiv", "Archive"),
            Kind::Code => tr("Kod", "Code"),
            Kind::Text => tr("Text", "Text"),
            Kind::Font => tr("Typsnitt", "Font"),
            Kind::Disk => tr("Diskavbild", "Disk image"),
            Kind::Package => tr("Paket", "Package"),
            Kind::Program => tr("Program", "Program"),
            Kind::Other => tr("Fil", "File"),
        }
    }
}

/// The extension in lower case; `.tar.gz` and friends count as one.
pub fn extension(name: &str) -> String {
    let lower = name.to_lowercase();
    for double in ["tar.gz", "tar.xz", "tar.zst", "tar.bz2"] {
        if lower.ends_with(&format!(".{double}")) {
            return double.into();
        }
    }
    match lower.trim_start_matches('.').rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_string(),
        _ => String::new(),
    }
}

pub fn of_file(name: &str, executable: bool) -> Kind {
    let ext = extension(name);
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "svg" | "svgz"
        | "avif" | "heic" | "jxl" | "xcf" | "psd" | "kra" | "raw" | "cr2" | "nef" | "arw" | "dng" => {
            Kind::Image
        }
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "mpg" | "mpeg" | "wmv" | "flv" | "ogv" | "m2ts" => {
            Kind::Video
        }
        "mp3" | "flac" | "ogg" | "oga" | "opus" | "wav" | "m4a" | "aac" | "wma" | "aiff" | "mid" | "midi" => {
            Kind::Audio
        }
        "pdf" => Kind::Pdf,
        "doc" | "docx" | "odt" | "rtf" | "epub" | "mobi" | "pages" => Kind::Document,
        "xls" | "xlsx" | "ods" | "csv" | "tsv" | "numbers" => Kind::Sheet,
        "ppt" | "pptx" | "odp" | "key" => Kind::Slides,
        "zip" | "tar" | "tar.gz" | "tgz" | "tar.xz" | "txz" | "tar.zst" | "tzst" | "tar.bz2" | "tbz2" | "gz"
        | "xz" | "zst" | "bz2" | "7z" | "rar" | "cpio" | "jar" => Kind::Archive,
        "iso" | "img" | "qcow2" | "vmdk" | "vdi" | "raw.xz" => Kind::Disk,
        "deb" | "rpm" | "flatpak" | "flatpakref" | "appimage" | "apk" | "snap" => Kind::Package,
        "ttf" | "otf" | "woff" | "woff2" | "ttc" => Kind::Font,
        "rs" | "py" | "js" | "mjs" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "cc" | "hpp" | "go" | "java"
        | "kt" | "rb" | "php" | "pl" | "lua" | "sh" | "bash" | "zsh" | "fish" | "html" | "htm" | "css" | "scss"
        | "json" | "jsonc" | "toml" | "yaml" | "yml" | "xml" | "ron" | "sql" | "swift" | "zig" | "hs" | "ml"
        | "ex" | "exs" | "r" | "jl" | "nix" | "cmake" | "mk" | "patch" | "diff" | "vue" | "svelte" | "asm"
        | "s" | "glsl" | "wgsl" | "proto" | "qml" | "vala" | "cs" | "dart" => Kind::Code,
        "txt" | "md" | "markdown" | "rst" | "org" | "log" | "ini" | "conf" | "cfg" | "desktop" | "service"
        | "timer" | "socket" | "rules" | "tex" | "srt" | "nfo" | "env" | "lock" => Kind::Text,
        _ => match name {
            "Makefile" | "Dockerfile" | "Containerfile" | "justfile" | "Justfile" | "CMakeLists.txt"
            | "meson.build" => Kind::Code,
            "README" | "LICENSE" | "COPYING" | "NEWS" | "AUTHORS" | "ChangeLog" | ".gitignore" | ".bashrc"
            | ".profile" | ".bash_profile" | ".zshrc" | ".gitconfig" => Kind::Text,
            _ if executable => Kind::Program,
            _ => Kind::Other,
        },
    }
}

/// The MIME type, from the name; folders and unknown text are handled here
/// since mime_guess only knows extensions.
pub fn mime(path: &Path, kind: Kind) -> String {
    if kind == Kind::Folder {
        return "inode/directory".into();
    }
    let ext = extension(&path.file_name().unwrap_or_default().to_string_lossy());
    // Where mime_guess and shared-mime-info (which .desktop files use) differ
    let fixed = match ext.as_str() {
        "rs" => "text/rust",
        "ts" => "text/vnd.trolltech.linguist",
        "md" | "markdown" => "text/markdown",
        "toml" => "application/toml",
        "sh" | "bash" => "application/x-shellscript",
        "py" => "text/x-python",
        "flac" => "audio/flac",
        "mkv" => "video/x-matroska",
        "zip" => "application/zip",
        "tar.gz" | "tgz" => "application/x-compressed-tar",
        "tar.xz" | "txz" => "application/x-xz-compressed-tar",
        "tar.zst" | "tzst" => "application/x-zstd-compressed-tar",
        "tar.bz2" | "tbz2" => "application/x-bzip-compressed-tar",
        "iso" => "application/x-cd-image",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.into();
    }
    match mime_guess::from_path(path).first_raw() {
        Some(m) => m.into(),
        None if matches!(kind, Kind::Text | Kind::Code) => "text/plain".into(),
        None if kind == Kind::Program => "application/x-executable".into(),
        None => "application/octet-stream".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(extension("a.TXT"), "txt");
        assert_eq!(extension("linux-7.3.tar.xz"), "tar.xz");
        assert_eq!(extension(".bashrc"), "");
        assert_eq!(extension(".config.toml"), "toml");
        assert_eq!(extension("noext"), "");
        assert_eq!(extension("å.ä.ö"), "ö");
    }

    #[test]
    fn kinds() {
        assert_eq!(of_file("a.JPG", false), Kind::Image);
        assert_eq!(of_file("Makefile", false), Kind::Code);
        assert_eq!(of_file("hylla", true), Kind::Program);
        assert_eq!(of_file("run.sh", true), Kind::Code);
        assert_eq!(of_file("what", false), Kind::Other);
    }
}
