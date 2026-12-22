//! One field for everything (Ctrl+K): places often visited, files here and
//! below, commands, and whole paths with completion.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use cosmic::Element;
use cosmic::iced::alignment::Vertical;
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::{Color, Length};
use cosmic::widget::{Id, button, column, container, row, text_input};
use hylla_core::entry::{Entry, natural_cmp};
use hylla_core::{config, fuzzy, search, tr};

use crate::agent::AgentMessage;
use crate::app::{App, Message, Overlay, Task, blocking};
use crate::art;
use crate::cmd::Cmd;
use crate::style::{Look, line, small};
use crate::tab::Location;

#[derive(Debug, Clone)]
pub enum PaletteMessage {
    Input(String),
    Pick(usize),
    Submit,
    Found(u64, Vec<Entry>),
    Search(u64),
}

pub struct Palette {
    pub query: String,
    /// Nothing has been written since it was opened.
    pub untouched: bool,
    pub items: Vec<Choice>,
    pub selected: usize,
    turn: u64,
    stop: Arc<AtomicBool>,
}

pub struct Choice {
    pub icon: Sign,
    pub title: String,
    pub more: String,
    pub keys: &'static str,
    pub message: Message,
    /// The text that Tab fills in.
    fill: Option<String>,
}

pub enum Sign {
    Icon(&'static str),
    Entry(Entry),
}

fn input_id() -> Id {
    Id::new("palette")
}

const SHOWN: usize = 9;

pub use hylla_core::config::short as tilde;

fn untilde(s: &str) -> PathBuf {
    match s.strip_prefix('~') {
        Some(rest) => config::home().join(rest.trim_start_matches('/')),
        None => PathBuf::from(s),
    }
}

/// What a path that is being written can become: the folders and files that
/// begin with what is after the last slash.
fn complete(query: &str) -> Vec<Entry> {
    let (dir, start) = query.rsplit_once('/').map_or((query, ""), |(d, s)| (d, s));
    let dir = untilde(if dir.is_empty() { "/" } else { dir });
    let mut v: Vec<Entry> = hylla_core::entry::read_dir(&dir, false).unwrap_or_default();
    let low = start.to_lowercase();
    v.retain(|e| e.name.to_lowercase().starts_with(&low) && (!e.hidden || start.starts_with('.')));
    hylla_core::entry::sort(&mut v, hylla_core::entry::Sort { folders_first: true, ..Default::default() });
    v.truncate(60);
    v
}

impl App {
    pub fn open_palette(&mut self, query: &str) -> Task {
        self.overlay = Some(Overlay::Palette(Palette {
            query: String::new(),
            untouched: true,
            items: vec![],
            selected: 0,
            turn: 0,
            stop: Arc::default(),
        }));
        let t = self.palette_update(PaletteMessage::Input(query.into()));
        if let Some(Overlay::Palette(p)) = &mut self.overlay {
            p.untouched = true;
        }
        // The path is there to be added to or, by just writing, replaced
        Task::batch([t, text_input::focus(input_id()), text_input::select_all(input_id())])
    }

    pub fn palette_write(&mut self, query: String) -> Task {
        let t = self.palette_update(PaletteMessage::Input(query));
        Task::batch([t, text_input::focus(input_id()), text_input::move_cursor_to_end(input_id())])
    }

    fn choices(&self, query: &str) -> Vec<Choice> {
        let q = query.trim();
        if q.starts_with('/') || q.starts_with('~') {
            let mut v: Vec<Choice> = vec![];
            let whole = untilde(q);
            if q.ends_with('/') && whole.is_dir() {
                v.push(Choice {
                    icon: Sign::Icon("go-jump-symbolic"),
                    title: tr("Gå hit", "Go here").into(),
                    more: tilde(&whole),
                    keys: "",
                    message: Message::Go(Location::Dir(whole)),
                    fill: None,
                });
            }
            v.extend(complete(q).into_iter().map(|e| {
                let text = tilde(&e.path);
                Choice {
                    title: e.name.clone(),
                    more: String::new(),
                    keys: "",
                    message: if e.is_dir() { Message::Go(Location::Dir(e.path.clone())) } else { Message::Open(e.path.clone()) },
                    fill: Some(if e.is_dir() { text + "/" } else { text }),
                    icon: Sign::Entry(e),
                }
            }));
            return v;
        }

        let mut scored: Vec<(i32, Choice)> = vec![];
        let place = |icon, l: Location, more: String| Choice {
            icon,
            title: l.title(),
            more,
            keys: "",
            fill: l.dir().map(|d| tilde(d) + "/"),
            message: Message::Go(l),
        };
        // Folders: the ones visited most first, then the standard ones
        let mut dirs = self.visited.best();
        dirs.truncate(400);
        dirs.extend(self.config.bookmarks.iter().cloned());
        dirs.extend(self.places.iter().map(|p| p.path.clone()));
        dirs.extend(self.drives.iter().filter_map(|d| d.path.clone()));
        let mut had = std::collections::HashSet::new();
        dirs.retain(|d| had.insert(d.clone()));
        let here = self.dir();
        for (i, d) in dirs.into_iter().enumerate() {
            if Some(&d) == here.as_ref() {
                continue;
            }
            let l = Location::Dir(d.clone());
            let often = 24 - (i as i32).min(24);
            let icon = self.places.iter().find(|p| p.path == d).map_or("folder-symbolic", |p| crate::view::role_icon(p.role));
            let s = if q.is_empty() {
                Some(1000 - i as i32)
            } else {
                let by_name = fuzzy::score(q, &l.title()).map(|s| s + 30);
                by_name.max(fuzzy::score(q, &tilde(&d))).map(|s| s + often + starts(&l.title(), q))
            };
            if let Some(s) = s {
                scored.push((s, place(Sign::Icon(icon), l, tilde(&d))));
            }
        }
        for l in [Location::Home, Location::Recent, Location::Trash].into_iter().chain(self.tags.used().into_iter().map(Location::Tag)) {
            if let Some(s) = fuzzy::score(q, &l.title()).filter(|_| !q.is_empty()) {
                let more = if matches!(l, Location::Tag(_)) { tr("Etikett", "Tag") } else { "" };
                scored.push((s + 10 + starts(&l.title(), q), place(Sign::Icon(l.icon()), l, more.into())));
            }
        }
        if !q.is_empty() {
            for e in &self.tab().shown {
                if let Some(s) = fuzzy::score(q, &e.name) {
                    scored.push((s + 25 + starts(&e.name, q), entry_choice(e.clone(), tr("Här", "Here").into())));
                }
            }
        }
        for c in Cmd::ALL.into_iter().filter(|c| *c != Cmd::Palette && (*c != Cmd::Agent || self.agent.here)) {
            let s = if q.is_empty() { None } else { fuzzy::score(q, c.label()) };
            if let Some(s) = s {
                scored.push((
                    s + 5 + starts(c.label(), q),
                    Choice {
                        icon: Sign::Icon(c.icon()),
                        title: c.label().into(),
                        more: String::new(),
                        keys: c.keys(),
                        message: Message::Do(c),
                        fill: None,
                    },
                ));
            }
        }
        scored.sort_by_key(|(s, _)| -s);
        scored.truncate(40);
        let mut v: Vec<Choice> = scored.into_iter().map(|(_, c)| c).collect();
        if self.agent.here && q.chars().count() > 2 {
            // First when it reads as a question, else last of those shown
            let ask = Choice {
                icon: Sign::Icon(Cmd::Agent.icon()),
                title: Cmd::Agent.label().into(),
                more: q.into(),
                keys: "",
                message: Message::Agent(AgentMessage::Ask(q.into())),
                fill: None,
            };
            v.insert(if q.ends_with('?') { 0 } else { v.len().min(SHOWN - 1) }, ask);
        }
        v
    }

    pub fn palette_update(&mut self, m: PaletteMessage) -> Task {
        match m {
            PaletteMessage::Input(q) => {
                let items = self.choices(&q);
                let Some(Overlay::Palette(p)) = &mut self.overlay else { return Task::none() };
                p.stop.store(true, Relaxed);
                p.stop = Arc::default();
                p.turn += 1;
                let turn = p.turn;
                (p.query, p.items, p.selected, p.untouched) = (q, items, 0, false);
                if p.query.trim().chars().count() > 1 && !p.query.starts_with(['/', '~']) {
                    return cosmic::task::future(async move {
                        tokio::time::sleep(Duration::from_millis(160)).await;
                        cosmic::Action::App(Message::Palette(PaletteMessage::Search(turn)))
                    });
                }
            }
            PaletteMessage::Search(turn) => {
                // Where you are first, then everything of yours
                let (here, home) = (self.dir(), config::home());
                let Some(Overlay::Palette(p)) = &mut self.overlay else { return Task::none() };
                if p.turn != turn {
                    return Task::none();
                }
                let (stop, query) = (p.stop.clone(), p.query.clone());
                return blocking(
                    move || {
                        let mut v: Vec<Entry> = vec![];
                        let enough = |v: &Vec<Entry>| v.len() >= 30;
                        for root in here.iter().chain((here.as_ref() != Some(&home)).then_some(&home)) {
                            let full = v.len();
                            search::run(root, &query, false, false, &stop, |h| {
                                let old = v[..full].iter().any(|e| e.path == h.entry.path);
                                if !old && h.entry.path.parent() != here.as_deref() {
                                    v.push(h.entry);
                                }
                                if enough(&v) {
                                    stop.store(true, Relaxed);
                                }
                            });
                        }
                        v
                    },
                    move |v| Message::Palette(PaletteMessage::Found(turn, v)),
                );
            }
            PaletteMessage::Found(turn, mut found) => {
                // Near before far, and then by name
                found.sort_by(|a, b| {
                    let depth = |e: &Entry| e.path.components().count();
                    depth(a).cmp(&depth(b)).then_with(|| natural_cmp(&a.name, &b.name))
                });
                if let Some(Overlay::Palette(p)) = &mut self.overlay
                    && p.turn == turn
                {
                    let known: Vec<PathBuf> = p
                        .items
                        .iter()
                        .filter_map(|c| match &c.message {
                            Message::Go(Location::Dir(d)) => Some(d.clone()),
                            _ => None,
                        })
                        .collect();
                    p.items.extend(found.into_iter().filter(|e| !known.contains(&e.path)).map(|e| {
                        let dir = e.path.parent().map(tilde).unwrap_or_default();
                        entry_choice(e, dir)
                    }));
                }
            }
            PaletteMessage::Pick(i) => {
                let Some(Overlay::Palette(p)) = self.overlay.take() else { return Task::none() };
                p.stop.store(true, Relaxed);
                if let Some(c) = p.items.into_iter().nth(i) {
                    return cosmic::task::message(cosmic::Action::App(c.message));
                }
            }
            PaletteMessage::Submit => {
                let Some(Overlay::Palette(p)) = &self.overlay else { return Task::none() };
                // A path written to the end wins over what is suggested
                let whole = untilde(p.query.trim());
                if p.query.starts_with(['/', '~']) && p.selected == 0 && whole.exists() {
                    self.overlay = None;
                    let m = if whole.is_dir() { Message::Go(Location::Dir(whole)) } else { Message::Reveal(whole) };
                    return cosmic::task::message(cosmic::Action::App(m));
                }
                let i = p.selected;
                return self.palette_update(PaletteMessage::Pick(i));
            }
        }
        Task::none()
    }

    pub fn palette_key(&mut self, k: Option<Named>) -> Task {
        let Some(Overlay::Palette(p)) = &mut self.overlay else { return Task::none() };
        let n = p.items.len();
        match k {
            Some(Named::Escape) => self.overlay = None,
            Some(Named::ArrowDown) if n > 0 => p.selected = (p.selected + 1) % n,
            Some(Named::ArrowUp) if n > 0 => p.selected = (p.selected + n - 1) % n,
            Some(Named::Tab) => {
                let here = p.items.get(p.selected).and_then(|c| c.fill.clone());
                // With a path begun, ”go here” is first: the next one is meant
                let fill = here.or_else(|| p.items.get(1).and_then(|c| c.fill.clone()));
                if let Some(f) = fill {
                    let t = self.palette_update(PaletteMessage::Input(f));
                    return Task::batch([t, text_input::focus(input_id()), text_input::move_cursor_to_end(input_id())]);
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub fn palette_view<'a>(&'a self, p: &'a Palette) -> Element<'a, Message> {
        let look = Look::now();
        let input = text_input::search_input(tr("Mapp, fil, kommando eller sökväg", "Folder, file, command or path"), &p.query)
            .id(input_id())
            .on_input(|s| Message::Palette(PaletteMessage::Input(s)))
            .on_submit(|_| Message::Palette(PaletteMessage::Submit))
            .always_active()
            .size(16)
            .padding([11, 14])
            .width(Length::Fill);
        let mut c = column::with_capacity(SHOWN + 2).push(input);
        // The chosen one is always among those shown
        let first = p.selected.saturating_sub(SHOWN - 2).min(p.items.len().saturating_sub(SHOWN));
        let mut list = column::with_capacity(SHOWN).spacing(1);
        for (i, it) in p.items.iter().enumerate().skip(first).take(SHOWN) {
            let on = i == p.selected;
            let icon: Element<'a, Message> = match &it.icon {
                Sign::Icon(n) => container(art::icon(n, 18)).center(28.0).into(),
                Sign::Entry(e) => self.entry_icon(e, 28.0, false),
            };
            let mut r = row::with_capacity(4)
                .push(icon)
                .push(line(it.title.as_str()).width(if it.more.is_empty() { Length::Fill } else { Length::FillPortion(3) }))
                .spacing(12)
                .align_y(Vertical::Center);
            if !it.more.is_empty() {
                r = r.push(small(it.more.as_str()).class(cosmic::theme::Text::Color(look.dim)).width(Length::FillPortion(2)));
            }
            if !it.keys.is_empty() {
                r = r.push(small(it.keys).class(cosmic::theme::Text::Color(look.faint)).width(Length::Shrink));
            }
            list = list.push(
                button::custom(container(r).height(42.0).align_y(Vertical::Center))
                    .width(Length::Fill)
                    .padding([0, 12])
                    .class(look.flat(on, look.m))
                    .on_press(Message::Palette(PaletteMessage::Pick(i))),
            );
        }
        if p.items.is_empty() {
            list =
                list.push(container(small(tr("Inga träffar", "No matches")).class(cosmic::theme::Text::Color(look.dim))).padding([12, 14]));
        }
        c = c.push(container(list).padding([8, 0, 0, 0]));
        let hint = tr("↑↓ välj   Enter öppna   Tab fyll i   Esc stäng", "↑↓ choose   Enter open   Tab fill in   Esc close");
        c = c.push(container(small(hint).class(cosmic::theme::Text::Color(look.faint))).padding([8, 14, 2, 14]));
        let card = container(c).padding(10).max_width(640.0).class(look.floating(look.l));
        container(card).center_x(Length::Fill).padding([36, 16]).class(look.plate(Color::TRANSPARENT, 0.0)).into()
    }
}

/// A name that begins with what was written is most likely the one meant.
fn starts(name: &str, query: &str) -> i32 {
    if name.to_lowercase().starts_with(&query.to_lowercase()) { 40 } else { 0 }
}

fn entry_choice(e: Entry, more: String) -> Choice {
    Choice {
        title: e.name.clone(),
        more,
        keys: "",
        message: if e.is_dir() { Message::Go(Location::Dir(e.path.clone())) } else { Message::Reveal(e.path.clone()) },
        fill: Some(tilde(&e.path) + if e.is_dir() { "/" } else { "" }),
        icon: Sign::Entry(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_paths() {
        let d = std::env::temp_dir().join(format!("hylla-palett-{}", std::process::id()));
        for n in ["Bilder", "bild.png", ".bi", "Annat"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        let names = |q: String| complete(&q).into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!(names(format!("{}/bi", d.display())), ["bild.png", "Bilder"]);
        assert_eq!(names(format!("{}/", d.display())).len(), 3);
        assert_eq!(names(format!("{}/.", d.display())), [".bi"]);
        assert_eq!(untilde("~/x"), config::home().join("x"));
        assert_eq!(tilde(&config::home().join("x")), "~/x");
        assert_eq!(tilde(&config::home()), "~");
        std::fs::remove_dir_all(d).unwrap();
    }
}
