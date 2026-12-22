//! The small pictures of files: which are wanted now, which are being made,
//! and which are kept, within limits.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cosmic::iced::core::image::Handle;
use hylla_core::entry::Entry;
use hylla_core::{Kind, drives, thumbs};

/// How many are made at the same time, and how much memory they may take.
const AT_ONCE: usize = 4;
const MEMORY: usize = 160 << 20;

#[derive(Debug, Clone)]
pub struct Pixels {
    pub handle: Handle,
    pub width: u32,
    pub height: u32,
}

impl Pixels {
    pub fn new(p: image::RgbaImage) -> Self {
        let (width, height) = p.dimensions();
        Self { handle: Handle::from_rgba(width, height, p.into_raw()), width, height }
    }

    /// As large as fits in the box, but never blown up much.
    pub fn fit(&self, w: f32, h: f32) -> (f32, f32) {
        let (pw, ph) = (self.width as f32, self.height as f32);
        let k = (w / pw).min(h / ph).min(2.0);
        ((pw * k).max(1.0), (ph * k).max(1.0))
    }
}

struct Kept {
    modified: Option<SystemTime>,
    limit: u32,
    /// None: there is no picture to be had.
    picture: Option<Pixels>,
    used: Cell<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Want {
    pub path: PathBuf,
    pub kind: Kind,
    pub modified: Option<SystemTime>,
    pub limit: u32,
}

#[derive(Default)]
pub struct Pictures {
    kept: HashMap<PathBuf, Kept>,
    /// The photos that stick out of a folder's icon, put together.
    folders: HashMap<PathBuf, (Option<SystemTime>, Option<Handle>)>,
    making: Vec<PathBuf>,
    clock: Cell<u64>,
}

impl Pictures {
    pub fn get(&self, path: &Path) -> Option<&Pixels> {
        let k = self.kept.get(path)?;
        self.clock.set(self.clock.get() + 1);
        k.used.set(self.clock.get());
        k.picture.as_ref()
    }

    pub fn of_folder(&self, dir: &Path) -> Option<&Handle> {
        self.folders.get(dir)?.1.as_ref()
    }

    /// The next ones to make, of the files that can be seen. `limit`: how
    /// large they are drawn, in pixels.
    pub fn next(&mut self, seen: &[&Entry], limit: u32) -> (Vec<Want>, Vec<(PathBuf, Option<SystemTime>)>) {
        let mut folders = vec![];
        let mut wants: Vec<Want> = vec![];
        for e in seen {
            if e.kind == Kind::Folder {
                let known = self.folders.get(&e.path).is_some_and(|(m, _)| *m == e.modified);
                if !known && !self.making.contains(&e.path) && !drives::is_slow(&e.path) {
                    folders.push((e.path.clone(), e.modified));
                }
            } else if thumbs::possible(e.kind, &e.path) && !e.broken {
                wants.push(Want { path: e.path.clone(), kind: e.kind, modified: e.modified, limit });
            }
        }
        wants.retain(|w| {
            !self.making.contains(&w.path)
                && self
                    .kept
                    .get(&w.path)
                    .is_none_or(|k| k.limit < w.limit || (w.modified.is_some() && k.modified != w.modified))
        });
        wants.truncate(AT_ONCE.saturating_sub(self.making.len()));
        self.making.extend(wants.iter().map(|w| w.path.clone()));
        folders.truncate((2 * AT_ONCE).saturating_sub(self.making.len()));
        self.making.extend(folders.iter().map(|f| f.0.clone()));
        (wants, folders)
    }

    pub fn made(&mut self, w: Want, picture: Option<Pixels>) {
        self.making.retain(|p| *p != w.path);
        self.kept.insert(
            w.path,
            Kept { modified: w.modified, limit: w.limit, picture, used: Cell::new(self.clock.get()) },
        );
        let size = |k: &Kept| k.picture.as_ref().map_or(0, |p| p.width as usize * p.height as usize * 4);
        let mut total: usize = self.kept.values().map(size).sum();
        while total > MEMORY {
            let Some(p) = self.kept.iter().filter(|(_, k)| k.picture.is_some()).min_by_key(|(_, k)| k.used.get()).map(|(p, _)| p.clone())
            else {
                break;
            };
            total -= self.kept.remove(&p).as_ref().map_or(0, size);
        }
    }

    pub fn folder_made(&mut self, dir: PathBuf, modified: Option<SystemTime>, picture: Option<Handle>) {
        self.making.retain(|p| *p != dir);
        self.folders.insert(dir, (modified, picture));
    }
}

/// Up to two photos from a folder, lying a little askew, on the 96 × 96 that
/// the folder's icon is drawn on. Slow; not for the thread that draws.
pub fn make_folder(dir: &Path) -> Option<Handle> {
    let photos: Vec<_> = thumbs::folder_samples(dir).iter().filter_map(|(p, k)| thumbs::get(p, *k)).take(2).collect();
    let places: &[Photo] = match photos.len() {
        0 => return None,
        1 => &[Photo { x: 48.0, y: 39.0, w: 54.0, h: 38.0, turn: -0.05 }],
        _ => &[Photo { x: 34.0, y: 39.0, w: 42.0, h: 32.0, turn: -0.11 }, Photo { x: 60.0, y: 37.5, w: 42.0, h: 32.0, turn: 0.08 }],
    };
    let mut out = image::RgbaImage::new(DESK, DESK);
    for (photo, at) in photos.iter().zip(places) {
        lay(&mut out, photo, at);
    }
    Some(Handle::from_rgba(DESK, DESK, out.into_raw()))
}

const DESK: u32 = 192;

struct Photo {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    turn: f32,
}

/// Puts a photo with a white edge, round corners and a soft shadow on the
/// picture.
fn lay(out: &mut image::RgbaImage, photo: &image::RgbaImage, at: &Photo) {
    const EDGE: f32 = 1.7;
    let k = DESK as f32 / 96.0;
    let (iw, ih) = (at.w - 2.0 * EDGE, at.h - 2.0 * EDGE);
    // The middle of the photo, in the right shape and near the right size
    let (pw, ph) = (photo.width() as f32, photo.height() as f32);
    let part = (pw / iw).min(ph / ih);
    let (cw, ch) = (((part * iw) as u32).max(1), ((part * ih) as u32).max(1));
    let cut = image::imageops::crop_imm(photo, (photo.width() - cw) / 2, (photo.height() - ch) / 2, cw, ch).to_image();
    let small = image::imageops::thumbnail(&cut, (iw * k) as u32, (ih * k) as u32);
    let (sin, cos) = at.turn.sin_cos();
    // How far outside the round rectangle a point is
    let outside = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        let (dx, dy) = (x.abs() - w / 2.0 + r, y.abs() - h / 2.0 + r);
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r
    };
    for (px, py, p) in out.enumerate_pixels_mut() {
        let (dx, dy) = ((px as f32 + 0.5) / k - at.x, (py as f32 + 0.5) / k - at.y);
        let (x, y) = (dx * cos + dy * sin, dy * cos - dx * sin);
        let shade = (1.0 - (outside(x, y - 0.8, at.w, at.h, 3.0) / 3.0).clamp(0.0, 1.0)).powi(2) * 0.30;
        blend(p, [0.0; 3], shade);
        blend(p, [1.0; 3], (0.5 - outside(x, y, at.w, at.h, 3.0) * k).clamp(0.0, 1.0));
        let inner = (0.5 - outside(x, y, iw, ih, 1.8) * k).clamp(0.0, 1.0);
        if inner > 0.0 {
            let u = ((x / iw + 0.5) * small.width() as f32).clamp(0.5, small.width() as f32 - 0.5);
            let v = ((y / ih + 0.5) * small.height() as f32).clamp(0.5, small.height() as f32 - 0.5);
            if let Some(c) = image::imageops::interpolate_bilinear(&small, u - 0.5, v - 0.5) {
                blend(p, [c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0), inner * f32::from(c[3]) / 255.0);
            }
        }
    }
}

fn blend(p: &mut image::Rgba<u8>, c: [f32; 3], a: f32) {
    let under = f32::from(p[3]) / 255.0;
    let all = a + under * (1.0 - a);
    if all <= 0.0 {
        return;
    }
    for i in 0..3 {
        let old = f32::from(p[i]) / 255.0;
        p[i] = ((c[i] * a + old * under * (1.0 - a)) / all * 255.0).round() as u8;
    }
    p[3] = (all * 255.0).round() as u8;
}

/// Makes one. Slow; not for the thread that draws.
pub fn make(w: &Want) -> Option<Pixels> {
    let p = thumbs::get(&w.path, w.kind)?;
    let (pw, ph) = p.dimensions();
    Some(Pixels::new(if pw.max(ph) > w.limit {
        let k = w.limit as f32 / pw.max(ph) as f32;
        let to = |v: u32| ((v as f32 * k).round() as u32).max(1);
        image::imageops::thumbnail(&p, to(pw), to(ph))
    } else {
        p
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_laid_in_their_place() {
        let mut out = image::RgbaImage::new(DESK, DESK);
        let red = image::RgbaImage::from_pixel(300, 100, image::Rgba([255, 0, 0, 255]));
        lay(&mut out, &red, &Photo { x: 48.0, y: 40.0, w: 54.0, h: 38.0, turn: 0.0 });
        assert_eq!(out.get_pixel(96, 80).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(96, 43).0, [255; 4]); // the white edge
        assert_eq!(out.get_pixel(2, 2)[3], 0);
        assert!((1..90).contains(&out.get_pixel(96, 80 + 41)[3])); // the shadow
    }

    #[test]
    fn asks_once_and_a_few_at_a_time() {
        let d = std::env::temp_dir();
        let e: Vec<Entry> = (0..9)
            .map(|i| {
                let p = d.join(format!("hylla-{}-{i}.png", std::process::id()));
                std::fs::write(&p, "x").unwrap();
                let e = Entry::read(&p).unwrap();
                std::fs::remove_file(p).unwrap();
                e
            })
            .collect();
        let seen: Vec<_> = e.iter().collect();
        let mut p = Pictures::default();
        let (first, _) = p.next(&seen, 256);
        assert_eq!(first.len(), AT_ONCE);
        assert!(p.next(&seen, 256).0.is_empty());
        p.made(first[0].clone(), None);
        // A file without a picture is not tried again, until it changes size
        assert_eq!(p.next(&seen, 256).0[0].path, e[4].path);
        for w in first.into_iter().skip(1) {
            p.made(w, None);
        }
        assert_eq!(p.next(&seen, 512).0[0].path, e[0].path);
    }
}
