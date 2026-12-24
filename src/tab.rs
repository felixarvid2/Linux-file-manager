//! A tab: where it is, what is there, and what is selected.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use cosmic::iced::Size;
use cosmic::iced::keyboard::Modifiers;
use stowfold_core::config::{Config, View};
use stowfold_core::entry::{self, Entry, Sort};
use stowfold_core::trashbin::TrashItem;
use stowfold_core::{git, tr, usage};

use crate::geometry::Geometry;

pub const ROW: f32 = 38.0;
pub const COLUMN_ROW: f32 = 34.0;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Location {
    #[default]
    Home,
    Dir(PathBuf),
    Recent,
    Trash,
    Tag(String),
    Search {
        root: PathBuf,
        query: String,
        contents: bool,
    },
}

impl Location {
    pub fn dir(&self) -> Option<&Path> {
        match self {
            Location::Dir(p) => Some(p),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Location::Home => tr("Översikt", "Overview").into(),
            Location::Dir(p) if *p == stowfold_core::config::home() => tr("Hem", "Home").into(),
            Location::Dir(p) => p.file_name().map_or_else(|| tr("Dator", "Computer").into(), |n| n.to_string_lossy().into_owned()),
            Location::Recent => tr("Senaste", "Recent").into(),
            Location::Trash => tr("Papperskorgen", "Trash").into(),
            Location::Tag(t) => stowfold_core::tags::label(t).into(),
            Location::Search { query, .. } => format!("”{query}”"),
        }
    }

    pub fn icon(&self) -> &'static str {
        match self {
            Location::Home => "go-home-symbolic",
            Location::Dir(p) if *p == stowfold_core::config::home() => "user-home-symbolic",
            Location::Dir(_) => "folder-symbolic",
            Location::Recent => "document-open-recent-symbolic",
            Location::Trash => "user-trash-symbolic",
            Location::Tag(_) => "emblem-favorite-symbolic",
            Location::Search { .. } => "edit-find-symbolic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindMode {
    Filter,
    Names,
    Contents,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Find {
    pub text: String,
    pub mode: FindMode,
}

#[derive(Default)]
pub struct Tab {
    pub id: u64,
    pub location: Location,
    /// Everything read, and what is shown of it: filtered and sorted.
    /// The folder itself, once it has been read.
    pub own: Option<Entry>,
    pub all: Vec<Entry>,
    pub shown: Vec<Entry>,
    pub selected: HashSet<PathBuf>,
    pub cursor: Option<usize>,
    anchor: Option<usize>,
    /// What was selected when a rubber band with Ctrl began.
    band_base: Option<HashSet<PathBuf>>,
    pub hovered: Option<usize>,
    pub drop: Option<Option<usize>>,
    pub back: Vec<(Location, f32)>,
    pub forward: Vec<(Location, f32)>,
    pub find: Option<Find>,
    pub scroll: f32,
    /// The room for the files, noted when they are drawn.
    pub size: Cell<Size>,
    pub view: View,
    pub sort: Sort,
    pub map: bool,
    pub usage: Option<Vec<usage::Item>>,
    pub loading: bool,
    /// When what is shown came, for it to fade in.
    pub came: Option<Instant>,
    pub error: Option<String>,
    pub git: Option<git::Info>,
    pub trash: Vec<TrashItem>,
    /// The matching line of files found by their contents.
    pub lines: HashMap<PathBuf, (usize, String)>,
    /// The other columns: the folders above and the selected one.
    pub columns: HashMap<PathBuf, Vec<Entry>>,
    pub column_scroll: HashMap<PathBuf, f32>,
    /// To be selected when the folder has been read.
    pub select_next: Vec<PathBuf>,
    /// Counts loads, so that late answers can be told from current ones.
    pub generation: u64,
    pub stop: Arc<AtomicBool>,
}

impl Tab {
    pub fn new(id: u64, location: Location) -> Self {
        Self { id, location, ..Self::default() }
    }

    /// Goes somewhere else; the content is filled in by a load.
    pub fn enter(&mut self, location: Location, config: &Config) {
        self.stop.store(true, Relaxed);
        self.stop = Arc::new(AtomicBool::new(false));
        self.generation += 1;
        let own = location.dir().and_then(|d| config.folders.get(d));
        (self.view, self.sort) = own.map_or((config.view, config.sort), |f| (f.view, f.sort));
        if location == Location::Trash || location == Location::Recent {
            self.view = if self.view == View::Columns { View::List } else { self.view };
        }
        self.location = location;
        self.own = None;
        self.all.clear();
        self.shown.clear();
        self.lines.clear();
        self.trash.clear();
        self.clear_selection();
        self.hovered = None;
        self.drop = None;
        self.error = None;
        self.usage = None;
        // Going deeper in the map of what takes up space stays in the map
        self.map = self.map && self.location.dir().is_some();
        self.scroll = 0.0;
        self.loading = self.location != Location::Home;
        if !matches!(self.location, Location::Search { .. }) {
            self.find = None;
        }
        if self.git.as_ref().is_some_and(|g| self.location.dir().is_none_or(|d| !d.starts_with(&g.root))) {
            self.git = None;
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.cursor = None;
        self.anchor = None;
        self.band_base = None;
    }

    /// Filters and sorts again, keeping the selection.
    pub fn refresh(&mut self, hidden: bool) {
        let filter = match &self.find {
            Some(f) if f.mode == FindMode::Filter => f.text.as_str(),
            _ => "",
        };
        let at = self.cursor.and_then(|i| self.shown.get(i)).map(|e| e.path.clone());
        let anchor = self.anchor.and_then(|i| self.shown.get(i)).map(|e| e.path.clone());
        self.shown = self
            .all
            .iter()
            .filter(|e| (hidden || !e.hidden || self.location == Location::Trash) && entry::matches_filter(&e.name, filter))
            .cloned()
            .collect();
        if !matches!(self.location, Location::Recent | Location::Search { .. }) {
            entry::sort(&mut self.shown, self.sort);
        }
        if self.map
            && let Some(items) = &self.usage
        {
            let order: HashMap<_, _> = items.iter().enumerate().map(|(i, x)| (x.path.as_path(), (i, x.size))).collect();
            self.shown.retain_mut(|e| match order.get(e.path.as_path()) {
                Some((_, size)) if *size > 0 => {
                    e.size = *size;
                    true
                }
                _ => false,
            });
            self.shown.sort_by_key(|e| order[e.path.as_path()].0);
        }
        let there: HashSet<_> = self.shown.iter().map(|e| e.path.as_path()).collect();
        self.selected.retain(|p| there.contains(p.as_path()));
        let find = |p: Option<PathBuf>| p.and_then(|p| self.shown.iter().position(|e| e.path == p));
        (self.cursor, self.anchor) = (find(at), find(anchor));
        self.hovered = None;
    }

    pub fn geometry(&self, icon: u16) -> Geometry {
        let size = self.size.get();
        if self.map {
            let area = usage::Rect { x: 8.0, y: 8.0, w: size.width - 16.0, h: size.height - 16.0 };
            let sizes: Vec<u64> = self.shown.iter().map(|e| e.size).collect();
            let v = usage::treemap(&sizes, area);
            return Geometry::Free(v.into_iter().map(|r| cosmic::iced::Rectangle { x: r.x, y: r.y, width: r.w, height: r.h }).collect());
        }
        match self.view {
            View::Grid => Geometry::grid(size.width, f32::from(icon)),
            View::List => Geometry::list(size.width, ROW),
            View::Columns => Geometry::list(self.column_width(), COLUMN_ROW),
        }
    }

    pub fn is_selected(&self, i: usize) -> bool {
        self.shown.get(i).is_some_and(|e| self.selected.contains(&e.path))
    }

    /// In the order they are shown.
    pub fn selection(&self) -> Vec<&Entry> {
        if self.selected.is_empty() {
            return Vec::new();
        }
        self.shown.iter().filter(|e| self.selected.contains(&e.path)).collect()
    }

    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.selection().into_iter().map(|e| e.path.clone()).collect()
    }

    /// What a drag that begins at `held` takes along: everything selected
    /// if it is one of them, otherwise only that.
    pub fn held_with(&self, held: &Path) -> Vec<&Entry> {
        if self.selected.contains(held) {
            return self.selection();
        }
        self.shown.iter().filter(|e| e.path == held).collect()
    }

    pub fn select_only(&mut self, i: usize) {
        self.selected.clear();
        if let Some(e) = self.shown.get(i) {
            self.selected.insert(e.path.clone());
        }
        self.cursor = Some(i);
        self.anchor = Some(i);
    }

    pub fn toggle(&mut self, i: usize) {
        if let Some(e) = self.shown.get(i) {
            if !self.selected.remove(&e.path) {
                self.selected.insert(e.path.clone());
            }
            self.cursor = Some(i);
            self.anchor = Some(i);
        }
    }

    /// From where the selection began to `i`.
    pub fn extend_to(&mut self, i: usize, keep: bool) {
        let from = self.anchor.or(self.cursor).unwrap_or(i).min(self.shown.len().saturating_sub(1));
        if !keep {
            self.selected.clear();
        }
        let (a, b) = (from.min(i), from.max(i));
        for e in self.shown.iter().take(b + 1).skip(a) {
            self.selected.insert(e.path.clone());
        }
        self.anchor = Some(from);
        self.cursor = Some(i);
    }

    /// The mouse went down. A click on something already selected waits for
    /// the release, since it may be the start of dragging all of it.
    pub fn press(&mut self, item: Option<usize>, m: Modifiers, corner: bool) {
        self.band_base = m.control().then(|| self.selected.clone());
        match item {
            Some(i) if m.shift() => self.extend_to(i, m.control()),
            Some(i) if m.control() || corner => self.toggle(i),
            Some(i) if self.is_selected(i) => self.cursor = Some(i),
            Some(i) => self.select_only(i),
            None if m.control() || m.shift() => {}
            None => self.clear_selection(),
        }
    }

    pub fn release(&mut self, item: Option<usize>, m: Modifiers) {
        self.band_base = None;
        if let Some(i) = item
            && !m.control()
            && !m.shift()
            && self.is_selected(i)
        {
            self.select_only(i);
        }
    }

    pub fn band(&mut self, items: &[usize]) {
        self.selected = self.band_base.clone().unwrap_or_default();
        for e in items.iter().filter_map(|i| self.shown.get(*i)) {
            self.selected.insert(e.path.clone());
        }
        self.cursor = items.last().copied();
        self.anchor = items.first().copied();
    }

    pub fn select_paths(&mut self, paths: &[PathBuf]) {
        self.clear_selection();
        for (i, e) in self.shown.iter().enumerate() {
            if paths.contains(&e.path) {
                self.selected.insert(e.path.clone());
                self.cursor.get_or_insert(i);
                self.anchor.get_or_insert(i);
            }
        }
    }

    fn column_room(&self) -> usize {
        ((self.size.get().width / 230.0) as usize).clamp(1, 5)
    }

    pub fn column_width(&self) -> f32 {
        let above = self.location.dir().map_or(0, |d| d.ancestors().count() - 1);
        let room = self.column_room();
        self.size.get().width / (above.min(room.saturating_sub(2)) + 1 + usize::from(room > 1)) as f32
    }

    /// The folders shown as columns to the left of the current one, as many
    /// as there is room for, and the one to the right.
    pub fn column_dirs(&self) -> (Vec<PathBuf>, Option<PathBuf>) {
        let Some(dir) = self.location.dir() else { return Default::default() };
        let room = self.column_room();
        let next = match self.selection()[..] {
            [one] if one.is_dir() && room > 1 => Some(one.path.clone()),
            _ => None,
        };
        // Always a place for the next column, so that nothing jumps
        let above = room.saturating_sub(2);
        let mut left: Vec<_> = dir.ancestors().skip(1).take(above).map(Path::to_path_buf).collect();
        left.reverse();
        (left, next)
    }
}

pub struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Pane {
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(names: &[&str]) -> Tab {
        let mut t = Tab::new(1, Location::Dir("/x".into()));
        t.all = names
            .iter()
            .map(|n| Entry {
                path: Path::new("/x").join(n),
                name: (*n).into(),
                kind: stowfold_core::Kind::Text,
                size: 1,
                modified: None,
                mode: 0,
                hidden: n.starts_with('.'),
                symlink: false,
                broken: false,
                children: None,
                tags: vec![],
            })
            .collect();
        t.refresh(false);
        t
    }

    fn picked(t: &Tab) -> Vec<&str> {
        t.selection().iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn clicking() {
        let (none, ctrl, shift) = (Modifiers::empty(), Modifiers::CTRL, Modifiers::SHIFT);
        let mut t = tab(&["a", "b", "c", "d", ".e"]);
        assert_eq!(t.shown.len(), 4);
        t.press(Some(1), none, false);
        t.release(Some(1), none);
        t.press(Some(3), shift, false);
        t.release(Some(3), shift);
        assert_eq!(picked(&t), ["b", "c", "d"]);
        t.press(Some(0), shift, false); // from the same start, the other way
        assert_eq!(picked(&t), ["a", "b"]);
        t.press(Some(3), ctrl, false);
        t.release(Some(3), ctrl);
        assert_eq!(picked(&t), ["a", "b", "d"]);
        // Pressing on one of several keeps them (a drag); letting go picks it
        t.press(Some(1), none, false);
        assert_eq!(picked(&t).len(), 3);
        t.release(Some(1), none);
        assert_eq!(picked(&t), ["b"]);
        t.press(Some(2), none, true); // the tick mark
        assert_eq!(picked(&t), ["b", "c"]);
        t.press(None, none, false);
        assert!(picked(&t).is_empty());
    }

    #[test]
    fn bands() {
        let mut t = tab(&["a", "b", "c", "d"]);
        t.press(Some(0), Modifiers::empty(), false);
        t.press(None, Modifiers::CTRL, false);
        t.band(&[2, 3]);
        t.band(&[2]);
        assert_eq!(picked(&t), ["a", "c"]);
        t.press(None, Modifiers::empty(), false);
        t.band(&[1]);
        assert_eq!(picked(&t), ["b"]);
    }

    #[test]
    fn a_drag_takes_what_was_held() {
        let mut t = tab(&["a", "b", "c"]);
        t.select_paths(&["/x/a".into(), "/x/b".into()]);
        let names = |t: &Tab, p: &str| t.held_with(Path::new(p)).iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&t, "/x/b"), ["a", "b"]);
        // The selection has not caught up with the press
        assert_eq!(names(&t, "/x/c"), ["c"]);
        assert!(names(&t, "/x/gone").is_empty());
    }

    #[test]
    fn selection_survives_a_refresh() {
        let mut t = tab(&["a", "b", "c", "d"]);
        t.press(Some(2), Modifiers::empty(), false);
        t.all.remove(0);
        t.refresh(false);
        assert_eq!((picked(&t), t.cursor), (vec!["c"], Some(1)));
        t.find = Some(Find { text: "d".into(), mode: FindMode::Filter });
        t.refresh(false);
        assert!(picked(&t).is_empty() && t.cursor.is_none());
    }
}
