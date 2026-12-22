//! Checksums, to compare a download with what its web page says.

use std::fmt::Write;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use md5::Md5;
use sha2::{Digest, Sha256};

/// MD5 and SHA-256 in one reading.
pub fn of(path: &Path) -> io::Result<(String, String)> {
    let mut f = File::open(path)?;
    let (mut a, mut b) = (Md5::new(), Sha256::new());
    let mut buf = vec![0; 1 << 18];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok((hex(&a.finalize()), hex(&b.finalize())));
        }
        a.update(&buf[..n]);
        b.update(&buf[..n]);
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

/// A few letters that stand for a text.
pub fn short(text: &str) -> String {
    hex(&Md5::digest(text))[..12].to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_sums() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x");
        std::fs::write(&p, "abc").unwrap();
        let (md5, sha) = super::of(&p).unwrap();
        assert_eq!(md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(sha, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
