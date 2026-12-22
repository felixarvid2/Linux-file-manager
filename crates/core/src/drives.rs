//! Mounted disks and network folders, and how full they are.

use std::ffi::OsString;
use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub device: String,
    pub path: PathBuf,
    pub fs: String,
    pub network: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Space {
    pub total: u64,
    pub free: u64,
}

impl Space {
    pub fn used(self) -> f32 {
        if self.total == 0 { 0.0 } else { 1.0 - self.free as f32 / self.total as f32 }
    }
}

const NETWORK: [&str; 9] =
    ["nfs", "nfs4", "cifs", "smb3", "fuse.sshfs", "fuse.rclone", "fuse.davfs", "davfs", "9p"];
const DISKS: [&str; 13] = [
    "ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "vfat", "exfat", "ntfs3", "fuseblk", "iso9660", "udf", "bcachefs",
];

pub fn mounts() -> Vec<Mount> {
    let mut v = parse(&fs::read("/proc/self/mountinfo").unwrap_or_default());
    // What gvfs has mounted (smb://, sftp://, phones) is shown here by FUSE
    let gvfs = format!("/run/user/{}/gvfs", rustix::process::getuid().as_raw());
    if let Ok(dir) = fs::read_dir(gvfs) {
        v.extend(dir.flatten().map(|e| Mount {
            device: String::new(),
            path: e.path(),
            fs: "gvfs".into(),
            network: true,
        }));
    }
    v
}

/// Only what a person thinks of as a disk: the root, what is mounted under
/// /mnt, /media and /run/media, and network folders.
fn parse(mountinfo: &[u8]) -> Vec<Mount> {
    let mut out: Vec<Mount> = Vec::new();
    for line in mountinfo.split(|b| *b == b'\n') {
        let fields: Vec<&[u8]> = line.split(|b| *b == b' ').collect();
        let Some(sep) = fields.iter().position(|f| *f == b"-") else { continue };
        let (Some(at), Some(fs), Some(dev)) = (fields.get(4), fields.get(sep + 1), fields.get(sep + 2)) else {
            continue;
        };
        let (path, fs) = (unescape(at), String::from_utf8_lossy(fs).into_owned());
        let network = NETWORK.contains(&fs.as_str());
        let shown = path == Path::new("/")
            || ["/mnt", "/media", "/run/media"].iter().any(|p| path.starts_with(p));
        if network || (DISKS.contains(&fs.as_str()) && shown) {
            out.retain(|m| m.path != path); // mounted over: the last one is seen
            out.push(Mount { device: unescape(dev).to_string_lossy().into_owned(), path, fs, network });
        }
    }
    out
}

/// Spaces and backslashes are written \040 and so on.
fn unescape(b: &[u8]) -> PathBuf {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = b.get(i + 1..i + 4).and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| u8::from_str_radix(d, 8).ok());
        match (b[i], code) {
            (b'\\', Some(c)) => {
                out.push(c);
                i += 4;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    OsString::from_vec(out).into()
}

pub fn space(p: &Path) -> Option<Space> {
    let s = rustix::fs::statvfs(p).ok()?;
    (s.f_blocks > 0).then(|| Space { total: s.f_blocks * s.f_frsize, free: s.f_bavail * s.f_frsize })
}

/// Counting files in every subfolder is too slow over a network.
pub fn is_slow(p: &Path) -> bool {
    p.starts_with("/run/user") || mounts().iter().any(|m| m.network && p.starts_with(&m.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_disks() {
        let v = parse(
            b"22 1 0:20 /@ / rw,noatime shared:1 - btrfs /dev/nvme0n1p2 rw,subvol=/@\n\
              23 22 0:20 /@home /home rw shared:2 - btrfs /dev/nvme0n1p2 rw\n\
              24 22 0:5 / /proc rw - proc proc rw\n\
              25 22 8:1 / /run/media/f/Mitt\\040USB rw shared:3 master:1 - vfat /dev/sda1 rw\n\
              26 22 0:9 / /srv/nas rw - cifs //nas/delat rw\n\
              garbage\n",
        );
        let paths: Vec<_> = v.iter().map(|m| m.path.to_str().unwrap()).collect();
        assert_eq!(paths, ["/", "/run/media/f/Mitt USB", "/srv/nas"]);
        assert!(v[2].network && !v[1].network);
    }

    #[test]
    fn root_has_space() {
        let s = space(Path::new("/")).unwrap();
        assert!(s.total > s.free && (0.0..=1.0).contains(&s.used()));
    }
}
