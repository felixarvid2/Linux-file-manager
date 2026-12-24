//! Files on the clipboard and in drags, in the formats every other file
//! manager understands.

use std::borrow::Cow;
use std::path::PathBuf;

use cosmic::iced::clipboard::mime::{AllowedMimeTypes, AsMimeTypes};
use stowfold_core::uri;

#[derive(Debug, Clone, PartialEq)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

const TEXT: &str = "text/plain;charset=utf-8";

impl AsMimeTypes for Files {
    fn available(&self) -> Cow<'static, [String]> {
        Cow::Owned(vec![uri::GNOME.into(), uri::URI_LIST.into(), TEXT.into()])
    }

    fn as_bytes(&self, mime: &str) -> Option<Cow<'static, [u8]>> {
        let text = match mime {
            uri::GNOME => uri::to_gnome(&self.paths, self.cut),
            uri::URI_LIST => uri::to_uri_list(&self.paths),
            TEXT => self.paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n"),
            _ => return None,
        };
        Some(Cow::Owned(text.into_bytes()))
    }
}

impl AllowedMimeTypes for Files {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec![uri::GNOME.into(), uri::URI_LIST.into()])
    }
}

impl TryFrom<(Vec<u8>, String)> for Files {
    type Error = ();

    fn try_from((data, mime): (Vec<u8>, String)) -> Result<Self, ()> {
        uri::parse(&mime, &data).map(|(paths, cut)| Self { paths, cut }).ok_or(())
    }
}

/// A picture on the clipboard, from a screenshot for example.
#[derive(Debug, Clone)]
pub struct Picture(pub Vec<u8>);

impl AllowedMimeTypes for Picture {
    fn allowed() -> Cow<'static, [String]> {
        Cow::Owned(vec!["image/png".into()])
    }
}

impl TryFrom<(Vec<u8>, String)> for Picture {
    type Error = ();

    fn try_from((data, _): (Vec<u8>, String)) -> Result<Self, ()> {
        data.starts_with(b"\x89PNG").then_some(Self(data)).ok_or(())
    }
}
