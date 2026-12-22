//! Thumbnails, in the shared cache of the freedesktop.org specification
//! (~/.cache/thumbnails): made by any program, used by all.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, UNIX_EPOCH};

use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use md5::{Digest, Md5};

use crate::kind::{Kind, extension};
use crate::uri;

pub const SIZE: u32 = 512;

/// Kinds that can have a thumbnail. SVG is drawn directly and needs none.
pub fn possible(kind: Kind, path: &Path) -> bool {
    match kind {
        Kind::Image => matches!(
            extension(&path.to_string_lossy()).as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff"
        ),
        Kind::Video | Kind::Pdf | Kind::Audio => true,
        _ => false,
    }
}

fn cache_file(uri: &str) -> PathBuf {
    let hash: String = Md5::digest(uri.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    crate::config::cache_home().join("thumbnails/x-large").join(hash + ".png")
}

fn mtime(path: &Path) -> Option<u64> {
    Some(path.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs())
}

/// The thumbnail, from the cache or made now. Slow; not for the UI thread.
pub fn get(path: &Path, kind: Kind) -> Option<RgbaImage> {
    let path = path.canonicalize().ok()?;
    let (uri, time) = (uri::encode(&path), mtime(&path)?);
    let cached = cache_file(&uri);
    // Thumbnails of thumbnails would fill the cache with themselves
    let in_cache = cached.ancestors().nth(2).is_some_and(|d| path.starts_with(d));
    if !in_cache && let Some(img) = read_cached(&cached, &uri, time) {
        return Some(img);
    }
    let img = make(&path, kind)?;
    if !in_cache {
        write_cached(&cached, &img, &uri, time);
    }
    Some(img)
}

fn read_cached(file: &Path, uri: &str, time: u64) -> Option<RgbaImage> {
    let reader = png::Decoder::new(BufReader::new(File::open(file).ok()?)).read_info().ok()?;
    let text: BTreeMap<_, _> =
        reader.info().uncompressed_latin1_text.iter().map(|t| (t.keyword.as_str(), t.text.as_str())).collect();
    if text.get("Thumb::URI") != Some(&uri) || text.get("Thumb::MTime") != Some(&time.to_string().as_str()) {
        return None;
    }
    drop(reader);
    Some(image::open(file).ok()?.into_rgba8())
}

fn write_cached(file: &Path, img: &RgbaImage, uri: &str, time: u64) {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let Some(dir) = file.parent() else { return };
    let _ = fs::DirBuilder::new().recursive(true).mode(0o700).create(dir);
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let write = || -> Option<()> {
        let f = fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).ok()?;
        let mut e = png::Encoder::new(BufWriter::new(f), img.width(), img.height());
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.set_compression(png::Compression::Fast);
        e.add_text_chunk("Thumb::URI".into(), uri.into()).ok()?;
        e.add_text_chunk("Thumb::MTime".into(), time.to_string()).ok()?;
        e.add_text_chunk("Software".into(), "Hylla".into()).ok()?;
        let mut w = e.write_header().ok()?;
        w.write_image_data(img.as_raw()).ok()?;
        w.finish().ok()
    };
    if write().and_then(|()| fs::rename(&tmp, file).ok()).is_none() {
        let _ = fs::remove_file(&tmp);
    }
}

fn make(path: &Path, kind: Kind) -> Option<RgbaImage> {
    let img = match kind {
        Kind::Image => decode(path)?,
        Kind::Audio => cover(path)?,
        Kind::Pdf => from_tool(|out| {
            let mut c = Command::new("pdftoppm");
            c.args(["-png", "-singlefile", "-f", "1", "-l", "1", "-scale-to", "512"]);
            c.arg(path).arg(out.with_extension("")); // it adds .png itself
            c
        })?,
        Kind::Video => from_tool(|out| {
            let mut c = Command::new("ffmpeg");
            c.args(["-v", "error", "-nostdin", "-threads", "1", "-ss", "3", "-noaccurate_seek", "-i"]);
            c.arg(path);
            c.args(["-frames:v", "1", "-vf", "thumbnail=20,scale=512:512:force_original_aspect_ratio=decrease", "-y"]);
            c.arg(out);
            c
        })
        // shorter than three seconds
        .or_else(|| {
            from_tool(|out| {
                let mut c = Command::new("ffmpeg");
                c.args(["-v", "error", "-nostdin", "-threads", "1", "-i"]).arg(path);
                c.args(["-frames:v", "1", "-vf", "scale=512:512:force_original_aspect_ratio=decrease", "-y"]);
                c.arg(out);
                c
            })
        })?,
        _ => return None,
    };
    Some(shrink(img))
}

fn shrink(img: DynamicImage) -> RgbaImage {
    if img.width() > SIZE || img.height() > SIZE {
        img.thumbnail(SIZE, SIZE).into_rgba8()
    } else {
        img.into_rgba8()
    }
}

/// Decodes with a limit on memory, and turned the way the camera was held.
pub fn decode(path: &Path) -> Option<DynamicImage> {
    let mut r = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(768 << 20);
    r.limits(limits);
    let mut d = r.into_decoder().ok()?;
    let turn = d.orientation().ok();
    let mut img = DynamicImage::from_decoder(d).ok()?;
    if let Some(t) = turn {
        img.apply_orientation(t);
    }
    Some(img)
}

fn cover(path: &Path) -> Option<DynamicImage> {
    use lofty::file::TaggedFileExt;
    let f = lofty::probe::Probe::open(path).ok()?.guess_file_type().ok()?.read().ok()?;
    let data = f.tags().iter().find_map(|t| t.pictures().first())?.data().to_vec();
    let mut r = ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(256 << 20);
    r.limits(limits);
    r.decode().ok()
}

/// Runs a program that writes a PNG, for at most 15 seconds.
fn from_tool(command: impl Fn(&Path) -> Command) -> Option<DynamicImage> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::config::cache_home().join("hylla");
    fs::create_dir_all(&dir).ok()?;
    let out = dir.join(format!("{}-{n}.png", std::process::id()));
    let mut child =
        command(&out).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(15) => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let img = image::open(&out).ok();
    let _ = fs::remove_file(&out);
    img
}

/// Up to three pictures in a folder, shown peeking out of its icon.
pub fn folder_samples(dir: &Path) -> Vec<(PathBuf, Kind)> {
    let Ok(items) = fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<_> = items
        .flatten()
        .take(500)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter_map(|p| {
            let name = p.file_name()?.to_string_lossy().into_owned();
            let kind = crate::kind::of_file(&name, false);
            (matches!(kind, Kind::Image | Kind::Video) && possible(kind, &p) && !name.starts_with('.'))
                .then_some((p, kind))
        })
        .collect();
    v.sort();
    v.truncate(3);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_cache_format() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("cache/x.png");
        let img = RgbaImage::from_pixel(20, 10, image::Rgba([1, 2, 3, 255]));
        write_cached(&file, &img, "file:///a", 7);
        assert_eq!(read_cached(&file, "file:///a", 7), Some(img));
        assert_eq!(read_cached(&file, "file:///a", 8), None); // changed since
        assert_eq!(read_cached(&file, "file:///b", 7), None);
        // The example in the specification
        assert!(
            cache_file("file:///home/jens/photos/me.png").ends_with("x-large/c6ee772d9e49320e97ec29a7eb5b1697.png")
        );
    }

    #[test]
    fn makes_them_small() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("stor.png");
        RgbaImage::new(1600, 400).save(&p).unwrap();
        assert_eq!(make(&p, Kind::Image).unwrap().dimensions(), (512, 128));
        fs::write(d.path().join("falsk.png"), "nej").unwrap();
        assert!(make(&d.path().join("falsk.png"), Kind::Image).is_none());
        assert_eq!(folder_samples(d.path()).len(), 2);
    }
}
