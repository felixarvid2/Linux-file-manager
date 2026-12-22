//! The folders you visit often and lately, best first. The same idea as in
//! zoxide and Yazi: type a few letters and be there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Visit {
    rank: f64,
    last: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Frecency {
    file: PathBuf,
    map: HashMap<PathBuf, Visit>,
}

const MAX_TOTAL: f64 = 2000.0;

impl Frecency {
    pub fn load(file: PathBuf) -> Self {
        let map = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, map }
    }

    pub fn visit(&mut self, dir: &Path) {
        self.visit_at(dir, now());
    }

    fn visit_at(&mut self, dir: &Path, now: u64) {
        let v = self.map.entry(dir.to_path_buf()).or_insert(Visit { rank: 0.0, last: now });
        v.rank += 1.0;
        v.last = now;
        // Old habits fade
        if self.map.values().map(|v| v.rank).sum::<f64>() > MAX_TOTAL {
            for v in self.map.values_mut() {
                v.rank *= 0.9;
            }
            self.map.retain(|_, v| v.rank >= 1.0);
        }
    }

    pub fn save(&self) {
        crate::config::write_atomic(&self.file, &serde_json::to_vec(&self.map).unwrap_or_default());
    }

    pub fn best(&self) -> Vec<PathBuf> {
        self.best_at(now())
    }

    fn best_at(&self, now: u64) -> Vec<PathBuf> {
        let score = |v: &Visit| {
            let age = now.saturating_sub(v.last);
            v.rank
                * if age < 3600 {
                    4.0
                } else if age < 86_400 {
                    2.0
                } else if age < 604_800 {
                    0.5
                } else {
                    0.25
                }
        };
        let mut v: Vec<_> = self.map.iter().map(|(p, v)| (score(v), p)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        v.into_iter().map(|(_, p)| p.clone()).collect()
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn often_and_lately_first() {
        let mut f = Frecency::default();
        for _ in 0..5 {
            f.visit_at(Path::new("/gammal"), 0);
        }
        f.visit_at(Path::new("/ny"), 1_000_000);
        f.visit_at(Path::new("/ny"), 1_000_000);
        assert_eq!(f.best_at(1_000_010)[0], Path::new("/ny"));
        assert_eq!(f.best_at(10)[0], Path::new("/gammal"));
        for i in 0..3000 {
            f.visit_at(Path::new(&format!("/{}", i % 7)), 5);
        }
        assert!(f.map.values().map(|v| v.rank).sum::<f64>() <= MAX_TOTAL);
    }
}
