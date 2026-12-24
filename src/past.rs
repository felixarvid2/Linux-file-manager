//! Earlier versions: a file or folder as it was in the snapshots of the home
//! directory, next to what it is today, and the way back.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cosmic::Element;
use cosmic::iced::advanced::text::Wrapping;
use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::widget::{image, responsive};
use cosmic::iced::{Color, ContentFit, Length};
use cosmic::widget::{button, column, container, row, text};
use stowfold_core::diff::{self, Diff};
use stowfold_core::entry::{human_size, human_time};
use stowfold_core::ops::{self, Outcome};
use stowfold_core::past::{self, Fate, Folder, Version};
use stowfold_core::preview::{self, Body};
use stowfold_core::{Entry, Kind, apps, config, items, thumbs, tr};

use crate::app::{App, Message, Overlay, Task, blocking};
use crate::art;
use crate::cmd::Cmd;
use crate::dialogs::{Dialog, choice, plain, strong};
use crate::palette::tilde;
use crate::pictures::{self, Pixels};
use crate::show::{listing, page};
use crate::style::{Look, alpha, fill, gap, icon_button, line, scroll, small};

#[derive(Debug, Clone)]
pub enum Rows {
    File(Vec<Version>),
    Folder(Vec<Folder>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::File(v) => v.len(),
            Rows::Folder(v) => v.len(),
        }
    }

    fn snapshot(&self, i: usize) -> Option<usize> {
        match self {
            Rows::File(v) => v.get(i).map(|v| v.snapshot),
            Rows::Folder(v) => v.get(i).map(|f| f.snapshot),
        }
    }
}

/// What a file held then, and today.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    body: Body,
    diff: Option<Diff>,
    then: Option<Pixels>,
    now: Option<Pixels>,
}

/// One file or folder that is looked at.
#[derive(Debug, Clone)]
struct Stop {
    /// From the home directory.
    place: PathBuf,
    is_dir: bool,
}

pub struct Past {
    /// Counts what has been asked for, to tell late answers from current ones.
    turn: u64,
    /// The last is the one shown, the others are the way back to them.
    trail: Vec<Stop>,
    title: String,
    where_: String,
    past: Option<Arc<past::Past>>,
    now: Option<Entry>,
    rows: Option<Rows>,
    error: Option<String>,
    at: usize,
    seen: Option<Seen>,
    /// The whole file rather than what differs.
    whole: bool,
    picked: HashSet<String>,
}

#[derive(Debug, Clone)]
pub enum PastMessage {
    Opened(u64, PathBuf, Result<Arc<past::Past>, String>),
    Read(u64, Rows, Option<Box<Entry>>, usize),
    Seen(u64, usize, Box<Seen>),
    Choose(usize),
    Whole(bool),
    Pick(String),
    PickGone,
    Enter(String, bool),
    Back,
    Open,
    Lent(Result<PathBuf, String>),
    Restore,
    Beside,
    Close,
}

fn say(m: PastMessage) -> Message {
    Message::Past(m)
}

/// Not from the shared cache of thumbnails: it goes by the path, and that of
/// an earlier version is only good for a while.
fn picture(e: &Entry) -> Option<Pixels> {
    let i = thumbs::decode(&e.path)?;
    let i = if i.width().max(i.height()) > 1400 { i.thumbnail(1400, 1400) } else { i };
    Some(pictures::rounded(i.into_rgba8(), 1.0 / 110.0))
}

fn look_at(then: &Entry, now: Option<&Entry>, dark: bool) -> Seen {
    let mut s = Seen::default();
    if then.kind == Kind::Image {
        s.then = picture(then);
        s.now = now.and_then(picture);
        return s;
    }
    if let Some(now) = now
        && let (Some(a), Some(b)) = (diff::text(&then.path), diff::text(&now.path))
    {
        s.diff = Some(diff::lines(&a, &b));
    }
    s.body = preview::load(then, dark).body;
    s
}

impl App {
    /// Whether there can be earlier versions of it.
    pub fn has_past(&self, p: &Path) -> bool {
        self.past_here && (p.starts_with(config::home()) || p.canonicalize().is_ok_and(|p| p.starts_with(config::home())))
    }

    pub fn start_past(&mut self, p: PathBuf) -> Task {
        self.past_here = past::here();
        if !self.has_past(&p) {
            return self.say(if self.past_here {
                tr("Bara filer i hemmappen har tidigare versioner", "Only files in the home folder have earlier versions")
            } else {
                tr("Den här datorn sparar inga ögonblicksbilder", "This computer keeps no snapshots")
            });
        }
        let turn = self.next_turn();
        self.overlay = Some(Overlay::Past(Box::new(Past {
            turn,
            trail: vec![],
            title: p.file_name().map_or_else(|| tilde(&p), |n| n.to_string_lossy().into_owned()),
            where_: p.parent().map(tilde).unwrap_or_default(),
            past: None,
            now: None,
            rows: None,
            error: None,
            at: 0,
            seen: None,
            whole: false,
            picked: HashSet::new(),
        })));
        blocking(|| past::Past::open().map(Arc::new), move |r| say(PastMessage::Opened(turn, p, r)))
    }

    pub fn past_update(&mut self, m: PastMessage) -> Task {
        // What needs more than what is shown here
        match &m {
            PastMessage::Close => {
                self.overlay = None;
                return Task::none();
            }
            PastMessage::Lent(r) => {
                return match r {
                    Ok(p) => {
                        self.overlay = None;
                        self.open_lent(p)
                    }
                    Err(e) => self.say(e.clone()),
                };
            }
            PastMessage::Restore => return self.bring_back(false),
            PastMessage::Beside => return self.bring_back(true),
            _ => {}
        }
        let (hidden, turn) = (self.config.show_hidden, self.next_turn());
        let Some(Overlay::Past(p)) = &mut self.overlay else { return Task::none() };
        match m {
            PastMessage::Opened(t, path, r) if t == p.turn => match r {
                Ok(past) => {
                    let Some(place) = past.place(&path) else {
                        p.error = Some(
                            tr("Bara filer i hemmappen har tidigare versioner.", "Only files in the home folder have earlier versions.")
                                .into(),
                        );
                        return Task::none();
                    };
                    p.past = Some(past);
                    p.trail = vec![Stop { place, is_dir: path.is_dir() }];
                    return p.read(turn, None, hidden);
                }
                Err(e) => p.error = Some(e),
            },
            PastMessage::Read(t, rows, now, at) if t == p.turn => {
                (p.rows, p.now, p.at) = (Some(rows), now.map(|e| *e), at);
                return p.look(turn);
            }
            PastMessage::Seen(t, i, s) if t == p.turn && i == p.at => p.seen = Some(*s),
            PastMessage::Choose(i) if i != p.at && p.rows.as_ref().is_some_and(|r| i < r.len()) => {
                p.at = i;
                p.picked.clear();
                return p.look(turn);
            }
            PastMessage::Whole(w) => p.whole = w,
            PastMessage::Pick(name) => {
                if !p.picked.remove(&name) {
                    p.picked.insert(name);
                }
            }
            PastMessage::PickGone => {
                if let Some(Rows::Folder(v)) = &p.rows
                    && let Some(f) = v.get(p.at)
                {
                    p.picked = f.items.iter().filter(|(_, fate)| *fate == Fate::Gone).map(|(e, _)| e.name.clone()).collect();
                }
            }
            PastMessage::Enter(name, is_dir) => {
                let when = p.rows.as_ref().and_then(|r| r.snapshot(p.at));
                let Some(here) = p.trail.last() else { return Task::none() };
                let place = here.place.join(name);
                p.trail.push(Stop { place, is_dir });
                return p.read(turn, when, hidden);
            }
            PastMessage::Back if p.trail.len() > 1 => {
                let when = p.rows.as_ref().and_then(|r| r.snapshot(p.at));
                p.trail.pop();
                return p.read(turn, when, hidden);
            }
            PastMessage::Open => {
                if let (Some(past), Some(Rows::File(v))) = (p.past.clone(), &p.rows)
                    && let Some(v) = v.get(p.at)
                {
                    let (from, name) = (v.entry.path.clone(), dated(&v.entry));
                    return blocking(
                        move || {
                            let r = past::lend(&from, &name).map_err(|e| ops::explain(&e));
                            drop(past); // the path is good until now
                            r
                        },
                        |r| say(PastMessage::Lent(r)),
                    );
                }
            }
            _ => {}
        }
        Task::none()
    }

    /// The keys, while it is shown.
    pub fn past_key(&mut self, named: Option<Named>) -> Task {
        let Some(Overlay::Past(p)) = &self.overlay else { return Task::none() };
        let deep = p.trail.len() > 1;
        match named {
            Some(Named::Escape) => self.past_update(PastMessage::Close),
            Some(Named::Backspace) if deep => self.past_update(PastMessage::Back),
            Some(Named::ArrowDown) => self.past_update(PastMessage::Choose(p.at + 1)),
            Some(Named::ArrowUp) if p.at > 0 => self.past_update(PastMessage::Choose(p.at - 1)),
            _ => Task::none(),
        }
    }

    /// A copy that is only for looking at: not among the recent files.
    fn open_lent(&mut self, p: &Path) -> Task {
        let Ok(e) = Entry::read(p) else { return Task::none() };
        let mime = stowfold_core::mime(p, e.kind);
        match apps::for_mime(&self.apps, &self.defaults, &mime).first() {
            Some(a) => match apps::launch(a, &[p.to_path_buf()]) {
                Ok(()) => Task::none(),
                Err(e) => self.say(e),
            },
            None => {
                let d = Dialog::open_with(&self.apps, &self.defaults, vec![e]);
                self.ask(d)
            }
        }
    }

    /// Puts what is chosen back where it was, or next to what is there.
    fn bring_back(&mut self, beside: bool) -> Task {
        let Some(Overlay::Past(p)) = &self.overlay else { return Task::none() };
        let (Some(past), Some(here)) = (p.past.clone(), p.trail.last()) else { return Task::none() };
        let chosen = p.chosen();
        if chosen.is_empty() {
            return Task::none();
        }
        let pairs: Vec<(PathBuf, PathBuf)> = chosen
            .iter()
            .map(|(e, when)| {
                let place = if here.is_dir { here.place.join(&e.name) } else { here.place.clone() };
                let mut to = past.now(&place);
                if beside {
                    to.set_file_name(past::dated(&e.name, *when));
                    if to.symlink_metadata().is_ok() {
                        to = ops::free_copy_name(&to);
                    }
                }
                (e.path.clone(), to)
            })
            .collect();
        let what = if let [(e, _)] = &chosen[..] { e.name.clone() } else { items(chosen.len()) };
        self.overlay = None;
        let (doing, done) = if beside {
            (
                tr(&format!("Sparar {what} bredvid"), &format!("Saving {what} beside")).to_string(),
                tr(&format!("Sparade {what} bredvid"), &format!("Saved {what} beside")).to_string(),
            )
        } else {
            (
                tr(&format!("Återställer {what}"), &format!("Restoring {what}")).to_string(),
                tr(&format!("Återställde {what}"), &format!("Restored {what}")).to_string(),
            )
        };
        self.new_job(doing, done, move |progress| -> Outcome {
            let o = ops::put_back(&pairs, progress);
            drop(past); // the paths are good until now
            o
        })
    }
}

/// The name of a copy of a version: with the time it was last changed.
fn dated(e: &Entry) -> String {
    e.modified.map_or_else(|| e.name.clone(), |t| past::dated(&e.name, t))
}

impl Past {
    /// Reads the times for what is at the end of the trail. `when`: the
    /// snapshot that was looked at, to stay near it.
    fn read(&mut self, turn: u64, when: Option<usize>, hidden: bool) -> Task {
        self.turn = turn;
        (self.rows, self.seen, self.now, self.at) = (None, None, None, 0);
        self.picked.clear();
        let (Some(past), Some(stop)) = (self.past.clone(), self.trail.last().cloned()) else { return Task::none() };
        let now = past.now(&stop.place);
        self.title = now.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.where_ = now.parent().map(tilde).unwrap_or_default();
        blocking(
            move || {
                let rows =
                    if stop.is_dir { Rows::Folder(past.folders(&stop.place, hidden)) } else { Rows::File(past.versions(&stop.place)) };
                // The last one that was there already at that time
                let at = when.map_or(0, |w| (0..rows.len()).rev().find(|i| rows.snapshot(*i).is_some_and(|s| s <= w)).unwrap_or(0));
                (rows, Entry::read(&now).ok().map(Box::new), at)
            },
            move |(rows, now, at)| say(PastMessage::Read(turn, rows, now, at)),
        )
    }

    /// Reads the version that is chosen.
    fn look(&mut self, turn: u64) -> Task {
        self.seen = None;
        let (Some(past), Some(Rows::File(v))) = (self.past.clone(), &self.rows) else { return Task::none() };
        let Some(v) = v.get(self.at) else { return Task::none() };
        self.turn = turn;
        let (i, then, now) = (self.at, v.entry.clone(), self.now.clone().filter(|e| !e.is_dir()));
        let dark = cosmic::theme::active().cosmic().is_dark;
        blocking(
            move || {
                let s = Box::new(look_at(&then, now.as_ref(), dark));
                drop(past); // the path is good until now
                s
            },
            move |s| say(PastMessage::Seen(turn, i, s)),
        )
    }

    /// What is to be brought back, and the time it is from.
    fn chosen(&self) -> Vec<(Entry, std::time::SystemTime)> {
        let Some(past) = &self.past else { return vec![] };
        match &self.rows {
            Some(Rows::File(v)) => {
                v.get(self.at).map(|v| (v.entry.clone(), v.entry.modified.unwrap_or(past.snapshots[v.snapshot].time))).into_iter().collect()
            }
            Some(Rows::Folder(v)) => v
                .get(self.at)
                .into_iter()
                .flat_map(|f| f.items.iter().map(|(e, _)| (e.clone(), past.snapshots[f.snapshot].time)))
                .filter(|(e, _)| self.picked.contains(&e.name))
                .collect(),
            None => vec![],
        }
    }

    // ── How it looks ────────────────────────────────────────────────────

    pub fn view<'a>(&'a self, app: &'a App) -> Element<'a, Message> {
        let look = Look::now();
        let room = app.content.get();
        let narrow = room.width > 0.0 && room.width < 720.0;
        let dim = |t: cosmic::widget::Text<'a, cosmic::Theme, cosmic::Renderer>| t.class(cosmic::theme::Text::Color(look.dim));

        let mut head = row::with_capacity(5).spacing(12).align_y(Vertical::Center);
        if self.trail.len() > 1 {
            head = head.push(icon_button(look, "go-previous-symbolic", tr("Tillbaka", "Back").into(), false, Some(say(PastMessage::Back))));
        }
        head = head
            .push(container(art::icon(Cmd::Past.icon(), 22)).padding([0, 4]))
            .push(
                column::with_capacity(2)
                    .push(line(self.title.as_str()).size(17.0).font(cosmic::font::semibold()))
                    .push(dim(small(format!("{}  ·  {}", tr("Tidigare versioner", "Earlier versions"), self.where_))))
                    .width(Length::Fill),
            )
            .push(icon_button(
                look,
                "window-close-symbolic",
                tr("Stäng  (Esc)", "Close  (Esc)").into(),
                false,
                Some(say(PastMessage::Close)),
            ));

        let body: Element<'a, Message> = match (&self.error, &self.rows) {
            (Some(e), _) => nothing(look, "dialog-warning-symbolic", e.clone(), String::new()),
            (None, None) => {
                nothing(look, Cmd::Past.icon(), tr("Letar i ögonblicksbilderna…", "Looking in the snapshots…").into(), String::new())
            }
            (None, Some(r)) if r.len() == 0 => nothing(look, Cmd::Past.icon(), self.unchanged(), self.since()),
            (None, Some(r)) => {
                let list = container(scroll(self.times(look, r)).height(Length::Fill)).class(look.plate(look.hover, look.m));
                let content = container(self.content(app, look, r)).width(Length::Fill).height(Length::Fill);
                if narrow {
                    column::with_capacity(2).push(list.height(150.0).width(Length::Fill)).push(content).spacing(10).into()
                } else {
                    row::with_capacity(2).push(list.width(230.0).height(Length::Fill)).push(content).spacing(12).into()
                }
            }
        };
        let mut c = column::with_capacity(3).push(head).push(container(body).height(Length::Fill)).spacing(14);
        if let Some(r) = self.rows.as_ref().filter(|r| r.len() > 0) {
            c = c.push(self.buttons(look, r));
        }
        let card =
            container(c).padding([14, 16, 16, 16]).max_width(1040.0).max_height(760.0).height(Length::Fill).class(look.floating(look.l));
        container(cosmic::iced::widget::opaque(card)).center(Length::Fill).padding([14, if narrow { 10 } else { 32 }]).into()
    }

    fn unchanged(&self) -> String {
        let Some(past) = self.past.as_ref().filter(|p| !p.snapshots.is_empty()) else {
            return tr("Det finns inga ögonblicksbilder än", "There are no snapshots yet").into();
        };
        let _ = past;
        if self.trail.last().is_some_and(|t| t.is_dir) {
            tr("Inget här har ändrats eller tagits bort", "Nothing here has been changed or removed").into()
        } else {
            tr("Filen har ingen tidigare version", "The file has no earlier version").into()
        }
    }

    /// How far back one can look.
    fn since(&self) -> String {
        let oldest = self.past.as_ref().and_then(|p| p.snapshots.last()).map(|s| human_time(s.time));
        oldest.map_or_else(
            || tr("De tas varje timme.", "They are taken every hour.").into(),
            |t| tr(&format!("Den äldsta ögonblicksbilden är från {t}."), &format!("The oldest snapshot is from {t}.")).into(),
        )
    }

    fn times<'a>(&'a self, look: Look, rows: &'a Rows) -> Element<'a, Message> {
        let mut c = column::with_capacity(rows.len() + 2).spacing(2).padding(6);
        let card = |a: String, b: String| {
            column::with_capacity(2)
                .push(line(a).font(cosmic::font::semibold()))
                .push(small(b).class(cosmic::theme::Text::Color(look.dim)))
                .spacing(1)
        };
        if let Rows::File(_) = rows {
            let (a, b) = match &self.now {
                Some(e) if !e.is_dir() => (tr("Idag", "Now").to_string(), about(e)),
                _ => (tr("Finns inte längre", "No longer there").to_string(), String::new()),
            };
            c = c
                .push(container(card(a, b)).padding([7, 12]))
                .push(container(gap(1.0, 1.0)).width(Length::Fill).height(1.0).class(look.plate(look.line, 0.0)));
        }
        let one = |i: usize, a: String, b: String| {
            button::custom(card(a, b))
                .width(Length::Fill)
                .padding([7, 12])
                .class(look.flat(i == self.at, look.m))
                .on_press(say(PastMessage::Choose(i)))
        };
        match rows {
            Rows::File(v) => {
                for (i, v) in v.iter().enumerate() {
                    c = c.push(one(i, v.entry.modified.map(human_time).unwrap_or_default(), human_size(v.entry.size)));
                }
            }
            Rows::Folder(v) => {
                for (i, f) in v.iter().enumerate() {
                    let when = self.past.as_ref().map(|p| human_time(p.snapshots[f.snapshot].time)).unwrap_or_default();
                    c = c.push(one(i, when, tally(f)));
                }
            }
        }
        c.push(
            container(text::caption(self.since()).size(11.0).wrapping(Wrapping::Word).class(cosmic::theme::Text::Color(look.faint)))
                .padding([8, 12]),
        )
        .into()
    }

    fn content<'a>(&'a self, app: &'a App, look: Look, rows: &'a Rows) -> Element<'a, Message> {
        match rows {
            Rows::Folder(v) => v.get(self.at).map_or_else(|| gap(1.0, 1.0), |f| self.folder(app, look, f)),
            Rows::File(v) => v.get(self.at).map_or_else(|| gap(1.0, 1.0), |v| self.file(app, look, &v.entry)),
        }
    }

    fn folder<'a>(&'a self, app: &'a App, look: Look, f: &'a Folder) -> Element<'a, Message> {
        let mut c = column::with_capacity(f.items.len()).spacing(1).padding(6);
        for (e, fate) in f.items.iter().take(400) {
            let on = self.picked.contains(&e.name);
            let (word, color) = match fate {
                Fate::Gone => (tr("borttagen", "removed"), look.danger),
                Fate::Changed => (tr("ändrad", "changed"), look.warn),
                Fate::Same => ("", look.faint),
            };
            let tick =
                container(if on { art::icon("object-select-symbolic", 14).into() } else { gap(14.0, 14.0) }).padding(3).class(look.framed(
                    if on { alpha(look.accent, 0.35) } else { Color::TRANSPARENT },
                    look.s,
                    if on { look.accent } else { look.faint },
                    1.0,
                ));
            let ink = if *fate == Fate::Same { look.dim } else { look.text };
            let r = row::with_capacity(6)
                .push(app.entry_icon(e, 24.0, *fate == Fate::Same))
                .push(line(e.name.as_str()).width(Length::Fill).class(cosmic::theme::Text::Color(ink)))
                .push(small(word).width(70.0).class(cosmic::theme::Text::Color(color)))
                .push(
                    small(if e.is_dir() { String::new() } else { human_size(e.size) })
                        .width(64.0)
                        .align_x(Horizontal::Right)
                        .class(cosmic::theme::Text::Color(look.dim)),
                )
                .push(small(e.modified.map(human_time).unwrap_or_default()).width(118.0).class(cosmic::theme::Text::Color(look.dim)))
                .push(art::icon("go-next-symbolic", 14))
                .spacing(10)
                .align_y(Vertical::Center);
            c = c.push(
                row::with_capacity(2)
                    .push(button::custom(tick).padding(5).class(look.flat(false, look.m)).on_press(say(PastMessage::Pick(e.name.clone()))))
                    .push(
                        button::custom(r)
                            .width(Length::Fill)
                            .padding([6, 10])
                            .class(look.flat(false, look.m))
                            .on_press(say(PastMessage::Enter(e.name.clone(), e.is_dir()))),
                    )
                    .spacing(2)
                    .align_y(Vertical::Center),
            );
        }
        container(scroll(c)).height(Length::Fill).class(look.plate(look.hover, look.m)).into()
    }

    fn file<'a>(&'a self, app: &'a App, look: Look, e: &'a Entry) -> Element<'a, Message> {
        let Some(s) = &self.seen else { return container(gap(1.0, 1.0)).into() };
        let plate = |c: Element<'a, Message>| -> Element<'a, Message> {
            container(scroll(container(c).padding([10, 14]).width(Length::Fill)))
                .height(Length::Fill)
                .width(Length::Fill)
                .class(look.plate(look.hover, look.m))
                .into()
        };
        if let Some(then) = &s.then {
            let one = |p: &'a Pixels, words: String| {
                column::with_capacity(2)
                    .push(small(words).width(Length::Fill).align_x(Horizontal::Center).class(cosmic::theme::Text::Color(look.dim)))
                    .push(responsive(move |size| {
                        let (w, h) = p.fit(size.width, size.height);
                        container(image(p.handle.clone()).width(w).height(h).content_fit(ContentFit::Fill)).center(Length::Fill).into()
                    }))
                    .spacing(8)
                    .width(Length::Fill)
            };
            let mut r = row::with_capacity(2).push(one(then, e.modified.map(human_time).unwrap_or_default())).spacing(12);
            if let Some(now) = &s.now {
                r = r.push(one(now, tr("Idag", "Now").into()));
            }
            return container(r).padding(12).height(Length::Fill).class(look.plate(look.hover, look.m)).into();
        }
        if let Some(d) = &s.diff {
            let words = if d.old + d.new == 0 {
                tr("Samma innehåll som idag", "The same contents as now").to_string()
            } else {
                tr(&format!("− {} borta sedan dess     + {} nya", d.old, d.new), &format!("− {} gone since     + {} new", d.old, d.new))
                    .to_string()
            };
            let toggle = container(
                row::with_capacity(2)
                    .push(choice(look, tr("Skillnad", "Difference"), !self.whole, say(PastMessage::Whole(false))))
                    .push(choice(look, tr("Hela filen", "Whole file"), self.whole, say(PastMessage::Whole(true))))
                    .spacing(2),
            )
            .padding(2)
            .class(look.plate(look.hover, look.m));
            let bar = row::with_capacity(2)
                .push(small(words).width(Length::Fill).class(cosmic::theme::Text::Color(look.dim)))
                .push(toggle)
                .spacing(10)
                .align_y(Vertical::Center);
            let shown = if self.whole { None } else { Some(changes(look, d)) };
            let text = shown.unwrap_or_else(|| match &s.body {
                Body::Text(l, more) => page(l, *more, 12.5, 600),
                _ => gap(1.0, 1.0),
            });
            return column::with_capacity(2).push(bar).push(plate(text)).spacing(8).into();
        }
        match &s.body {
            Body::Text(l, more) if !l.is_empty() => plate(page(l, *more, 12.5, 600)),
            Body::Archive(v, more) if !v.is_empty() => plate(listing(look, v, *more, 300)),
            _ => {
                let c = column::with_capacity(4)
                    .push(app.entry_icon(e, 112.0, false))
                    .push(text::title4(e.kind.label()))
                    .push(text::body(about(e)).class(cosmic::theme::Text::Color(look.dim)))
                    .push(
                        small(tr("Öppna den för att se vad som stod i den.", "Open it to see what was in it."))
                            .width(Length::Shrink)
                            .class(cosmic::theme::Text::Color(look.faint)),
                    )
                    .spacing(10)
                    .align_x(Horizontal::Center);
                container(c).center(Length::Fill).class(look.plate(look.hover, look.m)).into()
            }
        }
    }

    fn buttons<'a>(&'a self, look: Look, rows: &'a Rows) -> Element<'a, Message> {
        let mut r = row::with_capacity(6).spacing(8).align_y(Vertical::Center);
        let (can, there) = match rows {
            Rows::File(_) => {
                r = r.push(plain(look, tr("Öppna en kopia", "Open a copy"), say(PastMessage::Open)));
                (true, self.now.is_some())
            }
            Rows::Folder(v) => {
                let gone = v.get(self.at).map_or(0, |f| f.gone);
                if gone > 0 {
                    r = r.push(plain(look, tr("Markera det borttagna", "Select what was removed"), say(PastMessage::PickGone)));
                }
                if !self.picked.is_empty() {
                    let n = items(self.picked.len());
                    r = r.push(
                        small(tr(&format!("{n} valda"), &format!("{n} chosen")).to_string())
                            .width(Length::Shrink)
                            .class(cosmic::theme::Text::Color(look.dim)),
                    );
                }
                let there = v.get(self.at).is_some_and(|f| f.items.iter().any(|(e, t)| *t != Fate::Gone && self.picked.contains(&e.name)));
                (!self.picked.is_empty(), there)
            }
        };
        r = r.push(fill());
        if there && can {
            r = r.push(plain(look, tr("Spara bredvid", "Save beside"), say(PastMessage::Beside)));
        }
        r.push(strong(look, tr("Återställ", "Restore"), false, can.then(|| say(PastMessage::Restore)))).into()
    }
}

fn nothing<'a>(look: Look, icon: &'static str, head: String, more: String) -> Element<'a, Message> {
    let c = column::with_capacity(3)
        .push(art::icon(icon, 44))
        .push(text::title4(head).align_x(Horizontal::Center))
        .push(text::body(more).align_x(Horizontal::Center).class(cosmic::theme::Text::Color(look.dim)))
        .spacing(10)
        .align_x(Horizontal::Center);
    container(c).center(Length::Fill).into()
}

fn about(e: &Entry) -> String {
    format!("{} · {}", e.modified.map(human_time).unwrap_or_default(), human_size(e.size))
}

/// "2 borttagna, 1 ändrad"
fn tally(f: &Folder) -> String {
    let mut v = vec![];
    if f.gone > 0 {
        let word = if f.gone == 1 { tr("borttagen", "removed") } else { tr("borttagna", "removed") };
        v.push(format!("{} {word}", f.gone));
    }
    if f.changed > 0 {
        let word = if f.changed == 1 { tr("ändrad", "changed") } else { tr("ändrade", "changed") };
        v.push(format!("{} {word}", f.changed));
    }
    v.join(", ")
}

fn changes<'a>(look: Look, d: &'a Diff) -> Element<'a, Message> {
    let green: Color = cosmic::theme::active().cosmic().success_text_color().into();
    let mut c = column::with_capacity(d.lines.len() + 1);
    for (mark, words) in &d.lines {
        let (sign, ink, ground) = match mark {
            diff::Mark::Same => (" ", look.dim, Color::TRANSPARENT),
            diff::Mark::Old => ("−", look.danger, alpha(look.danger, 0.12)),
            diff::Mark::New => ("+", green, alpha(green, 0.12)),
            diff::Mark::Gap => ("⋯", look.faint, Color::TRANSPARENT),
        };
        let mono = |s: &'a str, ink: Color| {
            text::body(s)
                .size(12.5)
                .line_height(1.45)
                .font(cosmic::font::mono())
                .wrapping(Wrapping::None)
                .class(cosmic::theme::Text::Color(ink))
        };
        let r = row::with_capacity(2)
            .push(mono(sign, ink).width(16.0))
            .push(mono(words, if *mark == diff::Mark::Same { look.dim } else { look.text }));
        c = c.push(container(r).width(Length::Fill).padding([0, 6]).clip(true).class(look.plate(ground, 0.0)));
    }
    if d.more {
        c = c.push(text::caption("…"));
    }
    c.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_differs_is_only_shown_for_what_is_there() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a.txt"), d.path().join("b.txt"));
        std::fs::write(&a, "ett\ntvå\n").unwrap();
        std::fs::write(&b, "ett\ntre\n").unwrap();
        let (a, b) = (Entry::read(&a).unwrap(), Entry::read(&b).unwrap());
        let s = look_at(&a, Some(&b), true);
        assert_eq!(s.diff.map(|d| (d.old, d.new)), Some((1, 1)));
        assert!(matches!(&s.body, Body::Text(l, false) if l.len() == 2));
        assert!(look_at(&a, None, true).diff.is_none());
    }

    #[test]
    fn counts_in_words() {
        let f = |gone, changed| tally(&Folder { snapshot: 0, items: vec![], gone, changed });
        assert_eq!(f(1, 0).split(' ').count(), 2);
        assert!(f(2, 1).contains(", "));
    }
}
