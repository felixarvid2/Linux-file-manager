//! Where every file is in the view. The same functions place the items, find
//! what the mouse points at, say which rows are visible (only those are
//! built, so a folder with 50 000 files is as quick as one with 50), and
//! move with the arrow keys.

use std::ops::Range;

use cosmic::iced::{Point, Rectangle, Size};

#[derive(Debug, Clone, PartialEq)]
pub enum Geometry {
    Grid {
        cols: usize,
        cell: Size,
        gap: f32,
        pad: f32,
    },
    List {
        row: f32,
        width: f32,
        pad: f32,
    },
    /// Any rectangles: the disk usage map.
    Free(Vec<Rectangle>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

impl Geometry {
    pub fn grid(width: f32, icon: f32) -> Self {
        let (gap, pad) = (6.0, 12.0);
        let min = (icon + 40.0).max(104.0);
        let room = (width - 2.0 * pad).max(min);
        let cols = (((room + gap) / (min + gap)).floor() as usize).max(1);
        let w = (room - gap * (cols - 1) as f32) / cols as f32;
        Geometry::Grid { cols, cell: Size::new(w.floor(), icon + 78.0), gap, pad }
    }

    pub fn list(width: f32, row: f32) -> Self {
        Geometry::List { row, width, pad: 8.0 }
    }

    pub fn rect(&self, i: usize) -> Rectangle {
        match self {
            Geometry::Grid { cols, cell, gap, pad } => Rectangle::new(
                Point::new(pad + (i % cols) as f32 * (cell.width + gap), pad + (i / cols) as f32 * (cell.height + gap)),
                *cell,
            ),
            Geometry::List { row, width, pad } => {
                Rectangle::new(Point::new(*pad, pad + i as f32 * row), Size::new((width - 2.0 * pad).max(1.0), *row))
            }
            Geometry::Free(v) => v.get(i).copied().unwrap_or_default(),
        }
    }

    /// The height of everything.
    pub fn height(&self, count: usize) -> f32 {
        match self {
            _ if count == 0 => 0.0,
            Geometry::Grid { pad, .. } => {
                let r = self.rect(count - 1);
                r.y + r.height + pad
            }
            Geometry::List { row, pad, .. } => count as f32 * row + 2.0 * pad,
            Geometry::Free(v) => v.iter().map(|r| r.y + r.height).fold(0.0, f32::max),
        }
    }

    pub fn hit(&self, p: Point, count: usize) -> Option<usize> {
        let i = match self {
            Geometry::Grid { cols, cell, gap, pad } => {
                if p.x < *pad || p.y < *pad {
                    return None;
                }
                let col = ((p.x - pad) / (cell.width + gap)) as usize;
                if col >= *cols {
                    return None;
                }
                ((p.y - pad) / (cell.height + gap)) as usize * cols + col
            }
            Geometry::List { row, pad, .. } => {
                if p.y < *pad {
                    return None;
                }
                ((p.y - pad) / row) as usize
            }
            Geometry::Free(v) => return v.iter().take(count).position(|r| r.contains(p)),
        };
        (i < count && self.rect(i).contains(p)).then_some(i)
    }

    /// The items to build when `height` is seen from `top`, whole rows, with
    /// a little to spare in both directions.
    pub fn visible(&self, top: f32, height: f32, count: usize) -> Range<usize> {
        let (step, cols, pad) = match self {
            Geometry::Grid { cols, cell, gap, pad } => (cell.height + gap, *cols, *pad),
            Geometry::List { row, pad, .. } => (*row, 1, *pad),
            Geometry::Free(_) => return 0..count,
        };
        let first = (((top - pad) / step).floor().max(0.0) as usize).saturating_sub(1);
        let last = ((top + height - pad) / step).ceil().max(0.0) as usize + 1;
        let start = (first * cols).min(count);
        start..(last * cols).clamp(start, count)
    }

    /// The items a rubber band touches.
    pub fn inside(&self, band: Rectangle, count: usize) -> Vec<usize> {
        self.visible(band.y, band.height, count).filter(|i| self.rect(*i).intersection(&band).is_some()).collect()
    }

    /// Where an arrow key leads from `from`.
    pub fn step(&self, from: Option<usize>, dir: Dir, page: f32, count: usize) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let Some(i) = from.map(|i| i.min(last)) else {
            return Some(if matches!(dir, Dir::End | Dir::Up) { last } else { 0 });
        };
        let (cols, step) = match self {
            Geometry::Grid { cols, cell, gap, .. } => (*cols, cell.height + gap),
            Geometry::List { row, .. } => (1, *row),
            Geometry::Free(_) => (1, f32::MAX),
        };
        let rows = ((page / step) as usize).max(1) * cols;
        Some(match dir {
            Dir::Left => i.saturating_sub(1),
            Dir::Right => (i + 1).min(last),
            Dir::Up => i.checked_sub(cols).unwrap_or(i),
            // From the next to last row down to a last row that is shorter
            Dir::Down if i + cols > last && i / cols < last / cols => last,
            Dir::Down => {
                if i + cols > last {
                    i
                } else {
                    i + cols
                }
            }
            Dir::Home => 0,
            Dir::End => last,
            Dir::PageUp => {
                if i >= rows {
                    i - rows
                } else {
                    i % cols
                }
            }
            Dir::PageDown => {
                if i + rows > last {
                    last
                } else {
                    i + rows
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometries() -> Vec<Geometry> {
        vec![Geometry::grid(800.0, 96.0), Geometry::grid(50.0, 256.0), Geometry::list(500.0, 36.0)]
    }

    #[test]
    fn points_find_their_items() {
        for g in geometries() {
            for i in 0..57 {
                assert_eq!(g.hit(g.rect(i).center(), 57), Some(i), "{g:?}");
            }
            assert_eq!(g.hit(g.rect(57).center(), 57), None);
            assert_eq!(g.hit(Point::new(-1.0, 5.0), 57), None);
            assert_eq!(g.hit(Point::new(1.0, 1.0), 0), None);
        }
    }

    #[test]
    fn everything_seen_is_built() {
        for g in geometries() {
            let n = 5000;
            for top in [0.0, 1.0, 333.0, 7000.0, g.height(n) - 600.0, 1e9] {
                let v = g.visible(top, 600.0, n);
                let view = Rectangle::new(Point::new(0.0, top), Size::new(2000.0, 600.0));
                for i in 0..n {
                    if g.rect(i).intersection(&view).is_some() {
                        assert!(v.contains(&i), "{g:?} {top} {i}");
                    }
                }
                assert!(v.len() < 200);
                if let Geometry::Grid { cols, .. } = g {
                    assert_eq!(v.start % cols, 0);
                }
            }
            assert_eq!(g.visible(0.0, 600.0, 0), 0..0);
        }
    }

    #[test]
    fn arrows() {
        let g = Geometry::grid(800.0, 96.0);
        let Geometry::Grid { cols, .. } = g else { panic!() };
        assert_eq!(cols, 5);
        let go = |i, d| g.step(Some(i), d, 600.0, 12).unwrap();
        assert_eq!((go(0, Dir::Down), go(0, Dir::Up), go(0, Dir::Left)), (5, 0, 0));
        assert_eq!((go(8, Dir::Down), go(11, Dir::Down), go(11, Dir::Right)), (11, 11, 11));
        assert_eq!((go(3, Dir::End), go(9, Dir::Home), go(1, Dir::PageDown)), (11, 0, 11));
        assert_eq!(g.step(None, Dir::Down, 600.0, 12), Some(0));
        assert_eq!(g.step(None, Dir::Down, 600.0, 0), None);
        assert_eq!(g.step(Some(99), Dir::Left, 600.0, 3), Some(1));
    }

    #[test]
    fn rubber_band() {
        let g = Geometry::list(500.0, 36.0);
        let band = Rectangle::new(Point::new(20.0, 48.0), Size::new(5.0, 40.0));
        assert_eq!(g.inside(band, 100), [1, 2]);
        assert_eq!(g.inside(band, 2), [1]);
    }
}
