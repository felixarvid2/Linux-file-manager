//! Making, listing and unpacking archives: zip and tar with gzip, xz, zstd or
//! bzip2 by itself, other formats (7z, rar) with bsdtar when it is installed.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;

use crate::kind::extension;
use crate::ops::{Change, Outcome, Progress, free_name};
use crate::tr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    TarGz,
    TarXz,
    TarZst,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Zip, Format::TarZst, Format::TarGz, Format::TarXz];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
        }
    }
}

fn message(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Counts what passes through it, and stops when the user cancels.
struct Counted<'a, T> {
    inner: T,
    progress: &'a Progress,
}

impl<T: Read> Read for Counted<'_, T> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        // Not ErrorKind::Interrupted: std's copy loops would try again
        self.progress.check().map_err(|e| io::Error::other(e.to_string()))?;
        let n = self.inner.read(buf)?;
        self.progress.done.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

/// Packs the files (all in one folder) into a new archive in that folder.
pub fn create(paths: &[PathBuf], dest: &Path, format: Format, progress: &Progress) -> Result<Outcome, String> {
    if dest.symlink_metadata().is_ok() {
        return Err(tr("Filen finns redan.", "The file already exists.").into());
    }
    let mut files = Vec::new();
    for p in paths {
        let base = p.parent().unwrap_or(Path::new("/"));
        for e in walkdir::WalkDir::new(p).sort_by_file_name() {
            let e = e.map_err(message)?;
            let rel = e.path().strip_prefix(base).map_err(message)?.to_path_buf();
            files.push((e.into_path(), rel));
        }
    }
    let size = |p: &Path| p.symlink_metadata().ok().filter(fs::Metadata::is_file).map_or(0, |m| m.len());
    progress.total.store(files.iter().map(|(p, _)| size(p)).sum::<u64>().max(1), Relaxed);
    let tmp = dest.with_file_name(format!(".hylla-{}.arkiv", std::process::id()));
    let result = write(&files, &tmp, format, progress)
        .and_then(|()| crate::ops::rename_noreplace(&tmp, dest).map_err(message));
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return if progress.cancelled.load(Relaxed) { Ok(Outcome::default()) } else { Err(e) };
    }
    Ok(Outcome {
        change: Some(Change::Created(vec![dest.to_path_buf()])),
        errors: vec![],
        results: vec![dest.to_path_buf()],
    })
}

fn write(files: &[(PathBuf, PathBuf)], tmp: &Path, format: Format, progress: &Progress) -> Result<(), String> {
    let out = BufWriter::new(File::create_new(tmp).map_err(message)?);
    match format {
        Format::Zip => write_zip(files, out, progress),
        Format::TarGz => {
            let mut w = flate2::write::GzEncoder::new(out, flate2::Compression::default());
            write_tar(files, &mut w, progress)?;
            w.finish().and_then(|mut w| w.flush()).map_err(message)
        }
        Format::TarXz => {
            let mut w = lzma_rust2::XzWriter::new(out, lzma_rust2::XzOptions::with_preset(6)).map_err(message)?;
            write_tar(files, &mut w, progress)?;
            w.finish().and_then(|mut w| w.flush()).map_err(message)
        }
        Format::TarZst => {
            let mut w = zstd::Encoder::new(out, 9).map_err(message)?;
            write_tar(files, &mut w, progress)?;
            w.finish().and_then(|mut w| w.flush()).map_err(message)
        }
    }
}

fn write_tar(files: &[(PathBuf, PathBuf)], w: &mut impl Write, progress: &Progress) -> Result<(), String> {
    let mut tar = tar::Builder::new(w);
    tar.follow_symlinks(false);
    for (path, rel) in files {
        let meta = path.symlink_metadata().map_err(message)?;
        if meta.is_file() {
            let mut header = tar::Header::new_gnu();
            header.set_metadata(&meta);
            // The size in the header must match what follows it
            let data = Counted { inner: File::open(path).map_err(message)?.take(meta.len()), progress };
            tar.append_data(&mut header, rel, data).map_err(message)?;
        } else if meta.is_dir() || meta.is_symlink() {
            tar.append_path_with_name(path, rel).map_err(message)?;
        }
    }
    tar.into_inner().map(|_| ()).map_err(message)
}

fn write_zip(files: &[(PathBuf, PathBuf)], out: impl Write + io::Seek, progress: &Progress) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut zip = zip::ZipWriter::new(out);
    for (path, rel) in files {
        let meta = path.symlink_metadata().map_err(message)?;
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(meta.len() >= u64::from(u32::MAX))
            .unix_permissions(meta.permissions().mode() & 0o777);
        let name = rel.to_string_lossy();
        if meta.is_dir() {
            zip.add_directory(name, options).map_err(message)?;
        } else if meta.is_symlink() {
            let to = fs::read_link(path).map_err(message)?;
            zip.add_symlink(name, to.to_string_lossy(), options).map_err(message)?;
        } else if meta.is_file() {
            zip.start_file(name, options).map_err(message)?;
            let mut data = Counted { inner: File::open(path).map_err(message)?, progress };
            io::copy(&mut data, &mut zip).map_err(message)?;
        }
    }
    zip.finish().and_then(|mut w| w.flush().map_err(Into::into)).map_err(message)
}

fn tar_reader<'a>(path: &Path, inner: impl Read + 'a) -> Option<Box<dyn Read + 'a>> {
    let r = BufReader::new(inner);
    Some(match extension(&path.file_name()?.to_string_lossy()).as_str() {
        "tar" => Box::new(r),
        "tar.gz" | "tgz" => Box::new(flate2::read::MultiGzDecoder::new(r)),
        "tar.xz" | "txz" => Box::new(lzma_rust2::XzReader::new(r, true)),
        "tar.zst" | "tzst" => Box::new(zstd::Decoder::new(r).ok()?),
        "tar.bz2" | "tbz2" => Box::new(bzip2::read::MultiBzDecoder::new(r)),
        _ => return None,
    })
}

fn bsdtar() -> bool {
    crate::apps::in_path("bsdtar").is_some()
}

pub fn can_extract(path: &Path) -> bool {
    let ext = extension(&path.file_name().unwrap_or_default().to_string_lossy());
    match ext.as_str() {
        "zip" | "jar" | "tar" | "tar.gz" | "tgz" | "tar.xz" | "txz" | "tar.zst" | "tzst" | "tar.bz2" | "tbz2" => true,
        "7z" | "rar" | "cpio" | "iso" => bsdtar(),
        _ => false,
    }
}

/// The names and sizes in an archive, at most `max` of them, and whether
/// there are more.
pub fn list(path: &Path, max: usize) -> Result<(Vec<(String, u64)>, bool), String> {
    let mut out = Vec::new();
    let file = File::open(path).map_err(message)?;
    if let Some(r) = tar_reader(path, &file) {
        for e in tar::Archive::new(r).entries().map_err(message)? {
            if out.len() == max {
                return Ok((out, true));
            }
            let e = e.map_err(message)?;
            out.push((String::from_utf8_lossy(&e.path_bytes()).into_owned(), e.size()));
        }
        return Ok((out, false));
    }
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(message)?;
    for i in 0..zip.len().min(max) {
        let f = zip.by_index_raw(i).map_err(message)?;
        out.push((f.name().map_err(message)?.into_owned(), f.size()));
    }
    Ok((out, zip.len() > max))
}

/// Unpacks into a new folder in `dest`. If the archive has only one thing at
/// the top, that is what ends up in `dest`; otherwise a folder named after
/// the archive holds everything. Nothing can land outside it.
pub fn extract(path: &Path, dest: &Path, progress: &Progress) -> Result<Outcome, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let ext = extension(&name).len();
    let stem = if ext == 0 { &name[..] } else { &name[..name.len() - ext - 1] };
    progress.total.store(path.metadata().map_or(1, |m| m.len()), Relaxed);
    let tmp = dest.join(format!(".hylla-{}-uppackning", std::process::id()));
    fs::create_dir(&tmp).map_err(message)?;
    let result = unpack(path, &tmp, progress).and_then(|()| {
        let top: Vec<_> = fs::read_dir(&tmp).map_err(message)?.flatten().map(|e| e.path()).collect();
        let (from, to) = match &top[..] {
            [] => return Err(tr("Arkivet är tomt.", "The archive is empty.").into()),
            [one] => (one.clone(), free_name(dest, &one.file_name().unwrap_or_default().to_string_lossy())),
            _ => (tmp.clone(), free_name(dest, stem)),
        };
        crate::ops::rename_noreplace(&from, &to).map_err(message)?;
        Ok(to)
    });
    if tmp.exists() {
        let _ = fs::remove_dir_all(&tmp);
    }
    match result {
        Ok(to) => Ok(Outcome { change: Some(Change::Created(vec![to.clone()])), errors: vec![], results: vec![to] }),
        Err(_) if progress.cancelled.load(Relaxed) => Ok(Outcome::default()),
        Err(e) => Err(e),
    }
}

fn unpack(path: &Path, to: &Path, progress: &Progress) -> Result<(), String> {
    let file = File::open(path).map_err(message)?;
    if let Some(r) = tar_reader(path, Counted { inner: &file, progress }) {
        let mut tar = tar::Archive::new(r);
        tar.set_preserve_permissions(false);
        tar.set_overwrite(false);
        for e in tar.entries().map_err(message)? {
            let mut e = e.map_err(message)?;
            // Devices and pipes have no place in a home directory
            let t = e.header().entry_type();
            if t.is_block_special() || t.is_character_special() || t.is_fifo() {
                continue;
            }
            // unpack_in refuses .. and following links out of the folder
            e.unpack_in(to).map_err(message)?;
        }
        return Ok(());
    }
    match extension(&path.file_name().unwrap_or_default().to_string_lossy()).as_str() {
        "zip" | "jar" => unpack_zip(file, to, progress),
        _ if bsdtar() => {
            // -P is not given: bsdtar then refuses .. and absolute paths
            let ok = Command::new("bsdtar")
                .arg("-x")
                .arg("-f")
                .arg(path.canonicalize().map_err(message)?)
                .arg("-C")
                .arg(to)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .output()
                .map_err(message)?;
            if ok.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&ok.stderr).trim().into()) }
        }
        _ => Err(tr("Formatet stöds inte.", "The format is not supported.").into()),
    }
}

fn unpack_zip(file: File, to: &Path, progress: &Progress) -> Result<(), String> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).map_err(message)?;
    let total: u64 = (0..zip.len()).filter_map(|i| zip.by_index_raw(i).ok().map(|f| f.size())).sum();
    progress.total.store(total.max(1), Relaxed);
    // Links are made last, so that nothing can be written through them
    let mut links = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(message)?;
        let Some(rel) = f.enclosed_name() else { continue };
        if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let path = to.join(&rel);
        if f.is_dir() {
            fs::create_dir_all(&path).map_err(message)?;
            continue;
        }
        if let Some(d) = path.parent() {
            fs::create_dir_all(d).map_err(message)?;
        }
        if f.is_symlink() {
            let mut target = String::new();
            f.by_ref().take(4096).read_to_string(&mut target).map_err(message)?;
            links.push((rel, target));
            continue;
        }
        let mode = f.unix_mode().map_or(0o644, |m| (m & 0o777) | 0o600);
        let mut out = File::create_new(&path).map_err(message)?;
        io::copy(&mut Counted { inner: &mut f, progress }, &mut out).map_err(message)?;
        let _ = out.set_permissions(fs::Permissions::from_mode(mode));
        if let Some(t) = f.last_modified().and_then(modified) {
            let _ = out.set_modified(t);
        }
    }
    for (rel, target) in links {
        // A link may point elsewhere in the archive but not out of it
        let mut depth = rel.components().count() as i32 - 1;
        let inside = Path::new(&target).components().all(|c| {
            depth += match c {
                Component::Normal(_) => 1,
                Component::ParentDir => -1,
                Component::CurDir => 0,
                _ => -1000,
            };
            depth >= 0
        });
        if inside {
            symlink(&target, to.join(rel)).map_err(message)?;
        }
    }
    Ok(())
}

fn modified(t: zip::DateTime) -> Option<std::time::SystemTime> {
    let d = jiff::civil::DateTime::new(
        i16::try_from(t.year()).ok()?,
        t.month() as i8,
        t.day() as i8,
        t.hour() as i8,
        t.minute() as i8,
        t.second() as i8,
        0,
    )
    .ok()?;
    let s = d.to_zoned(jiff::tz::TimeZone::system()).ok()?.timestamp().as_second();
    std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(u64::try_from(s).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn every_format_there_and_back() {
        let d = tempfile::tempdir().unwrap();
        let p = |s: &str| d.path().join(s);
        fs::create_dir_all(p("in/mäpp/tom")).unwrap();
        fs::write(p("in/mäpp/a.sh"), "x".repeat(100_000)).unwrap();
        fs::set_permissions(p("in/mäpp/a.sh"), fs::Permissions::from_mode(0o755)).unwrap();
        symlink("a.sh", p("in/mäpp/länk")).unwrap();
        fs::write(p("in/b"), "b").unwrap();
        for f in Format::ALL {
            let (file, out) = (p(&format!("two.{}", f.extension())), p(f.extension()));
            fs::create_dir(&out).unwrap();
            create(&[p("in/mäpp"), p("in/b")], &file, f, &Progress::default()).unwrap();
            assert!(create(&[p("in/b")], &file, f, &Progress::default()).is_err());
            let (names, more) = list(&file, 100).unwrap();
            assert!(names.iter().any(|n| n.0 == "mäpp/a.sh" && n.1 == 100_000) && !more);
            assert!(list(&file, 2).unwrap().1);
            // Several at the top: a folder of its own
            let o = extract(&file, &out, &Progress::default()).unwrap();
            assert_eq!(o.results, [out.join("two")]);
            let a = out.join("two/mäpp/a.sh");
            assert_eq!(fs::metadata(&a).unwrap().len(), 100_000);
            assert_eq!(fs::metadata(&a).unwrap().permissions().mode() & 0o777, 0o755);
            assert_eq!(fs::read_link(out.join("two/mäpp/länk")).unwrap(), Path::new("a.sh"));
            assert!(out.join("two/mäpp/tom").is_dir());
            // One at the top: no extra folder, and never over what is there
            let file = p(&format!("one.{}", f.extension()));
            create(&[p("in/mäpp")], &file, f, &Progress::default()).unwrap();
            assert_eq!(extract(&file, &out, &Progress::default()).unwrap().results, [out.join("mäpp")]);
            assert_eq!(extract(&file, &out, &Progress::default()).unwrap().results, [out.join("mäpp 2")]);
            assert_eq!(fs::read_dir(&out).unwrap().count(), 3); // no temporary ones left
        }
    }

    #[test]
    fn nothing_lands_outside() {
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("ut");
        fs::create_dir(&out).unwrap();
        // zip: .., an absolute path, and a link out with a file through it
        let file = d.path().join("ond.zip");
        let mut z = zip::ZipWriter::new(File::create(&file).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for n in ["../smitare", "/tmp/hylla-smitare", "snäll"] {
            z.start_file(n, o).unwrap();
            z.write_all(b"x").unwrap();
        }
        z.add_symlink("ut", "../..", o).unwrap();
        z.add_symlink("abs", "/etc", o).unwrap();
        z.finish().unwrap();
        extract(&file, &out, &Progress::default()).unwrap();
        // tar: the same by hand, since the crate refuses to write it
        let file = d.path().join("ond.tar");
        let mut t = tar::Builder::new(File::create(&file).unwrap());
        for (name, kind, link) in [
            (&b"../smitare2"[..], tar::EntryType::Regular, ""),
            (b"l", tar::EntryType::Symlink, "../.."),
            (b"l/smitare3", tar::EntryType::Regular, ""),
            (b"ok", tar::EntryType::Regular, ""),
            (b"pipe", tar::EntryType::Fifo, ""),
        ] {
            let mut h = tar::Header::new_gnu();
            h.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name);
            h.set_entry_type(kind);
            if !link.is_empty() {
                h.set_link_name(link).unwrap();
            }
            h.set_size(0);
            h.set_mode(0o644);
            h.set_cksum();
            t.append(&h, io::empty()).unwrap();
        }
        t.finish().unwrap();
        let _ = extract(&file, &out, &Progress::default());
        let outside: Vec<_> = walkdir::WalkDir::new(d.path())
            .into_iter()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("smitare") && !e.path().starts_with(&out))
            .collect();
        assert!(outside.is_empty(), "{outside:?}");
        assert!(!Path::new("/tmp/hylla-smitare").exists());
        assert!(!out.join("ut").exists());
    }

    #[test]
    fn broken_and_cancelled_leave_nothing() {
        let d = tempfile::tempdir().unwrap();
        for ext in ["zip", "tar.gz", "tar.xz", "tar.zst", "tar.bz2", "tar"] {
            let f = d.path().join(format!("x.{ext}"));
            fs::write(&f, "detta är inget arkiv alls").unwrap();
            assert!(extract(&f, d.path(), &Progress::default()).is_err(), "{ext}");
            fs::remove_file(f).unwrap();
        }
        fs::write(d.path().join("a"), "a").unwrap();
        let p = Progress::default();
        p.cancel();
        let o = create(&[d.path().join("a")], &d.path().join("a.zip"), Format::Zip, &p).unwrap();
        assert!(o.change.is_none());
        assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
