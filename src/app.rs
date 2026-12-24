//! What the app knows, and what happens when something is done.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

use cosmic::app::Core;
use cosmic::iced::clipboard::dnd::DndAction;
use cosmic::iced::keyboard::key::Named;
use cosmic::iced::keyboard::{self, Key, Modifiers};
use cosmic::iced::widget::operation;
use cosmic::iced::widget::scrollable::AbsoluteOffset;
use cosmic::iced::{Point, Rectangle, Subscription, event, window};
use cosmic::widget::{Id, text_input};
use cosmic::{Application, ApplicationExt, Element};
use futures::StreamExt;
use stowfold_core::config::{self, Config, FolderView, View};
use stowfold_core::drives::{self, Space};
use stowfold_core::entry::{Entry, SortBy};
use stowfold_core::ops::{self, Change, OnConflict, Outcome, Progress};
use stowfold_core::places::{self, Place};
use stowfold_core::preview::Preview;
use stowfold_core::trashbin::{self, TrashItem};
use stowfold_core::{Kind, actions, apps, archive, frecency, git, items, preview, search, tags, thumbs, tr, usage};

use crate::agent::{Agent, AgentMessage};
use crate::area::AreaEvent;
use crate::cmd::{self, Cmd};
use crate::data::{Files, Picture};
use crate::dialogs::{Dialog, DialogMessage, NameFor};
use crate::geometry::Dir;
use crate::menu::Menu;
use crate::palette::{Palette, PaletteMessage};
use crate::past::{Past, PastMessage};
use crate::pictures::{self, Pictures, Pixels, Want};
use crate::tab::{Find, FindMode, Location, Pane, Tab};
use crate::udisks::{self, Volume};

pub type Task = cosmic::app::Task<Message>;

pub struct Flags {
    pub locations: Vec<Location>,
    pub select: Vec<PathBuf>,
}

/// What reading a place gave.
#[derive(Debug, Clone, Default)]
pub struct Listing {
    /// The folder itself.
    own: Option<Entry>,
    pub entries: Vec<Entry>,
    pub trash: Vec<TrashItem>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Nothing,
    Do(Cmd),
    /// A key; whether something in the window has taken it; and what it
    /// writes, which the key alone does not tell (Shift+7 is / in Swedish).
    Key(Key, Modifiers, bool, Option<String>),
    Go(Location),
    GoTab(Location),
    /// To the folder of a file, with it selected.
    Reveal(PathBuf),
    Open(PathBuf),
    OpenIn(usize, Vec<PathBuf>),
    Files(usize, AreaEvent),
    Column(usize, PathBuf, AreaEvent),
    Shelf(AreaEvent),
    Unshelve(PathBuf),
    Scrolled(usize, f32),
    ColumnScrolled(usize, PathBuf, f32),
    Resized,
    Tab(usize, usize),
    CloseTab(usize, usize),
    Loaded(u64, u64, Result<Listing, String>),
    Git(u64, PathBuf, Option<git::Info>),
    Columns(PathBuf, Vec<Entry>),
    Hits(u64, u64, Vec<search::Hit>),
    SearchDone(u64, u64),
    Usage(u64, u64, Vec<usage::Item>),
    Picture(Want, Option<Pixels>),
    FolderPicture(PathBuf, Option<SystemTime>, Option<cosmic::iced::core::image::Handle>),
    Previewed(PathBuf, Box<Preview>, Option<Pixels>),
    Large(PathBuf, Option<Pixels>),
    Weighed(PathBuf, Option<(u64, usize, usize)>),
    Changed(Vec<PathBuf>),
    Watching(Vec<Volume>),
    Drives(Vec<Drive>, usize),
    Recent(Vec<Entry>, Vec<Entry>),
    /// The next frame of something that moves.
    Frame,
    DragWindow,
    Apps(Arc<Vec<apps::App>>, apps::Defaults),
    Find(String),
    FindMode(FindMode),
    FindNow(u64),
    FindSubmit,
    FindClose,
    Icons(u16),
    IconsDone,
    HideToast(u64),
    UndoToast,
    JobDone(u64, Outcome),
    Cancel(u64),
    Tick,
    Conflicts(Vec<PathBuf>, PathBuf, bool, Vec<PathBuf>),
    Paste(bool, Option<Files>),
    PastePicture(Option<Picture>),
    /// Files let go over a place that is not a view: the sidebar, the path.
    DropOn(Location, String, Vec<u8>, DndAction),
    OverPlace(Option<Location>),
    ToggleTag(String),
    Mounted(Result<PathBuf, String>),
    Mount(Volume),
    Eject(Volume),
    Ejected(String, Result<(), String>),
    SideMenu(Location, Point),
    HeaderMenu,
    CloseMenu,
    Unpin(PathBuf),
    RememberView(bool),
    FoldersFirst(bool),
    Act(actions::Action),
    Palette(PaletteMessage),
    Agent(AgentMessage),
    Dialog(DialogMessage),
    Past(PastMessage),
    Settings(Setting),
    ConfigFile(Config),
}

#[derive(Debug, Clone, Copy)]
pub enum Setting {
    SingleClick(bool),
    ConfirmTrash(bool),
    Thumbnails(bool),
    Git(bool),
    Hidden(bool),
    FoldersFirst(bool),
}

/// Something with room for files: a disk, a stick, a network folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub name: String,
    pub path: Option<PathBuf>,
    pub space: Option<Space>,
    pub network: bool,
    pub volume: Option<Volume>,
}

/// What just happened, in a few words at the bottom of the window.
#[derive(Debug, Clone)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub undo: bool,
}

/// What is going on, with its progress.
pub struct Job {
    pub id: u64,
    pub doing: String,
    /// What to say when it is done; empty for nothing.
    done: String,
    pub progress: Arc<Progress>,
    pub started: Instant,
    way: Way,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    New,
    Undo,
    Redo,
    /// Cannot be undone.
    Final,
}

/// The file shown in the preview, and what is known about it so far.
pub struct Shown {
    pub entry: Entry,
    pub preview: Option<Preview>,
    pub picture: Option<Pixels>,
    pub large: Option<Pixels>,
    /// In its place until it has been read.
    pub rough: Option<Pixels>,
    asked_large: bool,
    pub weight: Option<(u64, usize, usize)>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

pub enum Overlay {
    Menu(Menu),
    Palette(Palette),
    Dialog(Box<Dialog>),
    Quick,
    Past(Box<Past>),
    /// The sidebar, on top of the files in a narrow window.
    Sidebar,
}

pub struct App {
    pub core: Core,
    pub config: Config,
    pub panes: Vec<Pane>,
    pub focus: usize,
    next_id: u64,
    pub pictures: Pictures,
    pub shown: Option<Shown>,
    pub shelf: Vec<Entry>,
    pub shelf_hover: Option<usize>,
    pub shelf_over: bool,
    pub jobs: Vec<Job>,
    undo: Vec<(String, Change)>,
    redo: Vec<(String, Change)>,
    pub toast: Option<Toast>,
    pub places: Vec<Place>,
    pub drives: Vec<Drive>,
    volumes: Vec<Volume>,
    pub trash_count: usize,
    pub tags: tags::Index,
    pub visited: frecency::Frecency,
    /// The files last opened or changed, and the standard folders.
    pub recent: Vec<Entry>,
    pub standard: Vec<Entry>,
    pub apps: Arc<Vec<apps::App>>,
    pub defaults: apps::Defaults,
    pub actions: Vec<actions::Action>,
    pub overlay: Option<Overlay>,
    pub agent: Agent,
    /// This computer has snapshots of the home directory.
    pub past_here: bool,
    /// When what lies on top, and what is said, came up.
    pub opened: Instant,
    pub told: Instant,
    /// Something was on its way at the last update. Asked again only then, so
    /// that what is drawn last is always where it ends.
    moving: bool,
    pace: Pace,
    pub dragging: bool,
    pub over_place: Option<Location>,
    /// Cut and not pasted yet; drawn faded.
    pub cut: HashSet<PathBuf>,
    /// Where in the window the content is.
    pub content: Cell<Rectangle>,
    find_turn: u64,
    pub counted: Arc<AtomicU64>,
    pub mods: Modifiers,
}

/// How long what comes up is on its way.
const MOVE: Duration = Duration::from_millis(170);

/// Whether this computer draws fast enough for things to move. Without a
/// graphics card a frame can take a quarter of a second, and movement would
/// only be in the way.
#[derive(Debug, Default)]
struct Pace {
    last: Option<Instant>,
    slow: u8,
}

impl Pace {
    /// `gap`: from the last frame to this one. True when it is time to stop.
    fn frame(&mut self, gap: Duration) -> bool {
        if gap > Duration::from_millis(90) {
            self.slow += 1;
        } else if gap > Duration::from_millis(6) {
            // Those closer to each other were only waiting in line
            self.slow = self.slow.saturating_sub(1);
        }
        self.slow >= 3
    }
}

static STILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Everything is to be drawn where it ends.
pub fn still() -> bool {
    STILL.load(std::sync::atomic::Ordering::Relaxed)
}

/// From 0 to 1, quickly at first.
pub fn arrived(since: Instant) -> f32 {
    if still() {
        return 1.0;
    }
    let t = (since.elapsed().as_secs_f32() / MOVE.as_secs_f32()).min(1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn files_id(pane: usize) -> Id {
    Id::from(format!("files{pane}"))
}

pub fn find_id() -> Id {
    Id::new("find")
}

pub fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) -> Message + Send + 'static) -> Task {
    cosmic::task::future(async move { cosmic::Action::App(tokio::task::spawn_blocking(f).await.map_or(Message::Nothing, done)) })
}

fn unfocus() -> Task {
    cosmic::iced::runtime::task::widget(cosmic::iced::advanced::widget::operation::focusable::unfocus())
}

fn message(m: Message) -> Task {
    cosmic::task::message(cosmic::Action::App(m))
}

fn same_device(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let dev = |p: &Path| std::fs::symlink_metadata(p).map(|m| m.dev()).ok();
    dev(a) == dev(b)
}

impl Application for App {
    type Executor = cosmic::executor::Default;
    type Flags = Flags;
    type Message = Message;
    const APP_ID: &'static str = "io.github.felixarvid2.Stowfold";

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(mut core: Core, flags: Flags) -> (Self, Task) {
        core.set_keyboard_nav(false);
        // The sidebar is our own, inside the content
        core.nav_bar_set_toggled(false);
        let state = config::state_dir();
        let mut app = App {
            core,
            config: Config::load(),
            panes: vec![],
            focus: 0,
            next_id: 1,
            pictures: Pictures::default(),
            shown: None,
            shelf: vec![],
            shelf_hover: None,
            shelf_over: false,
            jobs: vec![],
            undo: vec![],
            redo: vec![],
            toast: None,
            places: places::standard(),
            drives: vec![],
            volumes: vec![],
            trash_count: 0,
            tags: tags::Index::load(state.join("tags.json")),
            visited: frecency::Frecency::load(state.join("visited.json")),
            recent: vec![],
            standard: vec![],
            opened: Instant::now(),
            told: Instant::now(),
            moving: true,
            pace: Pace::default(),
            apps: Arc::default(),
            defaults: apps::Defaults::default(),
            actions: vec![],
            overlay: None,
            agent: Agent::new(),
            past_here: stowfold_core::past::here(),
            dragging: false,
            over_place: None,
            cut: HashSet::new(),
            content: Cell::default(),
            find_turn: 0,
            counted: Arc::default(),
            mods: Modifiers::empty(),
        };
        let mut tasks = vec![
            app.read_drives(),
            app.read_recent(),
            blocking(|| (Arc::new(apps::installed()), apps::Defaults::load()), |(a, d)| Message::Apps(a, d)),
        ];
        if let Some(t) = app.read_actions() {
            tasks.push(t);
        }
        let mut locations = flags.locations;
        if locations.is_empty() {
            locations.push(Location::Home);
        }
        app.panes.push(Pane { tabs: vec![], active: 0 });
        for l in locations {
            tasks.push(app.new_tab(l));
        }
        app.tab_mut().select_next = flags.select;
        tasks.push(app.settle());
        (app, Task::batch(tasks))
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut dirs: Vec<PathBuf> = self
            .panes
            .iter()
            .flat_map(|p| {
                let t = p.tab();
                let mut v: Vec<_> = t.location.dir().map(Path::to_path_buf).into_iter().collect();
                if t.view == View::Columns {
                    let (left, next) = t.column_dirs();
                    v.extend(left);
                    v.extend(next);
                }
                v
            })
            .collect();
        dirs.sort();
        dirs.dedup();
        let mut all = vec![
            Subscription::run_with(dirs, |d| watch(d.clone())),
            Subscription::run(udisks::watch).map(Message::Watching),
            event::listen_with(|e, status, _| match e {
                cosmic::iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, text, .. }) => {
                    let captured = status == event::Status::Captured;
                    let written = text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control)).map(|t| t.to_string());
                    (!captured || key == Key::Named(Named::Escape)).then_some(Message::Key(key, modifiers, captured, written))
                }
                cosmic::iced::Event::Window(window::Event::Focused) => Some(Message::Changed(vec![])),
                _ => None,
            }),
        ];
        if !self.jobs.is_empty() || self.panes.iter().any(|p| p.tab().map && p.tab().usage.is_none()) {
            all.push(cosmic::iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick));
        }
        all.push(self.agent.subscription());
        if self.moving {
            // In step with the screen; and by the clock, should the screen miss
            all.push(window::frames().map(|_| Message::Frame));
            all.push(cosmic::iced::time::every(Duration::from_millis(40)).map(|_| Message::Frame));
        }
        Subscription::batch(all)
    }

    fn update(&mut self, m: Message) -> Task {
        if matches!(m, Message::Frame) {
            // Drawn again, one step further on
            let now = Instant::now();
            if let Some(last) = self.pace.last.replace(now)
                && self.pace.frame(now - last)
            {
                STILL.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.set_moving();
            return Task::none();
        }
        let kind = |a: &Self| (a.overlay.as_ref().map(std::mem::discriminant), a.toast.as_ref().map(|t| t.id));
        let before = kind(self);
        let task = self.handle(m);
        let after = kind(self);
        if after.0.is_some() && after.0 != before.0 {
            self.opened = Instant::now();
        }
        if after.1.is_some() && after.1 != before.1 {
            self.told = Instant::now();
        }
        let task = Task::batch([task, self.settle()]);
        self.set_moving();
        task
    }

    fn view(&self) -> Element<'_, Message> {
        self.window()
    }

    fn header_start(&self) -> Vec<Element<'_, Message>> {
        self.header_left()
    }

    fn header_end(&self) -> Vec<Element<'_, Message>> {
        self.header_right()
    }
}

/// Waits for changes in the folders that are shown, and tells of them when
/// they have calmed down.
fn watch(dirs: Vec<PathBuf>) -> impl futures::Stream<Item = Message> {
    use notify::{RecursiveMode, Watcher};
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
    let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
        let Ok(e) = e else { return };
        if matches!(e.kind, notify::EventKind::Access(_)) {
            return;
        }
        for p in e.paths {
            let _ = tx.send(p);
        }
    })
    .ok()
    .map(|mut w| {
        for d in &dirs {
            let _ = w.watch(d, RecursiveMode::NonRecursive);
        }
        w
    });
    futures::stream::unfold((rx, watcher, dirs), |(mut rx, watcher, dirs)| async move {
        let mut found = HashSet::from([rx.recv().await?]);
        let limit = Instant::now() + Duration::from_millis(900);
        while Instant::now() < limit {
            match tokio::time::timeout(Duration::from_millis(120), rx.recv()).await {
                Ok(Some(p)) => found.insert(p),
                _ => break,
            };
        }
        let changed = dirs.iter().filter(|d| found.iter().any(|p| p == *d || p.parent() == Some(d.as_path()))).cloned().collect();
        Some((Message::Changed(changed), (rx, watcher, dirs)))
    })
}

impl App {
    pub fn tab(&self) -> &Tab {
        self.panes[self.focus].tab()
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        self.panes[self.focus].tab_mut()
    }

    fn find_tab(&mut self, id: u64, generation: u64) -> Option<&mut Tab> {
        self.panes.iter_mut().flat_map(|p| &mut p.tabs).find(|t| t.id == id && t.generation == generation)
    }

    pub fn next_turn(&mut self) -> u64 {
        self.id()
    }

    /// Whether there is anything for a command to work with on this computer.
    pub fn has(&self, c: Cmd) -> bool {
        match c {
            Cmd::Agent => self.agent.here,
            Cmd::Past => self.past_here,
            _ => true,
        }
    }

    fn id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    /// The other pane's folder, when there are two.
    pub fn other_dir(&self) -> Option<PathBuf> {
        (self.panes.len() > 1).then(|| self.panes[1 - self.focus].tab().location.dir().map(Path::to_path_buf))?
    }

    pub fn dir(&self) -> Option<PathBuf> {
        self.tab().location.dir().map(Path::to_path_buf)
    }

    /// The trash items behind selected files in the trash.
    fn chosen_trash(&self) -> Vec<TrashItem> {
        let t = self.tab();
        t.trash.iter().filter(|i| trashbin::stored_path(i).is_some_and(|p| t.selected.contains(&p))).cloned().collect()
    }

    pub fn say(&mut self, text: impl Into<String>) -> Task {
        self.toast(text.into(), false, 5)
    }

    fn toast(&mut self, text: String, undo: bool, seconds: u64) -> Task {
        let id = self.id();
        self.toast = Some(Toast { id, text, undo });
        cosmic::task::future(async move {
            tokio::time::sleep(Duration::from_secs(seconds)).await;
            Message::HideToast(id)
        })
    }

    fn say_errors(&mut self, errors: &[String]) -> Task {
        let Some(first) = errors.first() else { return Task::none() };
        let text = match errors.len() {
            1 => first.clone(),
            n => format!("{first} {}", tr(&format!("(och {} fel till)", n - 1), &format!("(and {} more errors)", n - 1))),
        };
        self.toast(text, false, 12)
    }

    // ── Places ──────────────────────────────────────────────────────────

    fn new_tab(&mut self, l: Location) -> Task {
        let id = self.id();
        let tab = Tab::new(id, Location::Home);
        tab.size.set(self.panes[self.focus].tabs.first().map_or_else(Default::default, |t| t.size.get()));
        let pane = &mut self.panes[self.focus];
        let at = (pane.active + 1).min(pane.tabs.len());
        pane.tabs.insert(at, tab);
        pane.active = at;
        self.enter(l)
    }

    /// Goes there in the current tab, without touching the history.
    fn enter(&mut self, l: Location) -> Task {
        let config = self.config.clone();
        if let Some(d) = l.dir() {
            self.visited.visit(d);
            self.visited.save();
        }
        let tab = self.tab_mut();
        tab.enter(l, &config);
        // A column already read is shown at once
        if let Some(v) = tab.location.dir().and_then(|d| tab.columns.get(d)).cloned() {
            tab.all = v;
            tab.refresh(config.show_hidden);
        }
        Task::batch([self.load(self.focus), self.retitle(), unfocus()])
    }

    fn retitle(&mut self) -> Task {
        let title = format!("{} — Stowfold", self.tab().location.title());
        match self.core.main_window_id() {
            Some(id) => self.set_window_title(title, id),
            None => Task::none(),
        }
    }

    pub fn go(&mut self, l: Location) -> Task {
        if self.tab().location == l {
            return Task::batch([self.load(self.focus), unfocus()]);
        }
        let tab = self.tab_mut();
        let was = (tab.location.clone(), tab.scroll);
        // What was searched for is not worth a step of its own
        if !(matches!(was.0, Location::Search { .. }) && matches!(l, Location::Search { .. })) {
            tab.back.push(was);
        }
        tab.forward.clear();
        self.enter(l)
    }

    fn step_history(&mut self, back: bool) -> Task {
        let tab = self.tab_mut();
        let from = if back { &mut tab.back } else { &mut tab.forward };
        let Some((l, scroll)) = from.pop() else { return Task::none() };
        let here = (tab.location.clone(), tab.scroll);
        let came_from = tab.location.dir().map(Path::to_path_buf);
        if back {
            tab.forward.push(here)
        } else {
            tab.back.push(here)
        }
        let t = self.enter(l);
        let tab = self.tab_mut();
        tab.scroll = scroll;
        tab.select_next = came_from.into_iter().collect();
        t
    }

    /// Reads what is in the tab that is shown in a pane.
    fn load(&mut self, pane: usize) -> Task {
        let hidden = self.config.show_hidden;
        let use_git = self.config.git;
        let tagged = match &self.panes[pane].tab().location {
            Location::Tag(t) => self.tags.paths(t),
            _ => vec![],
        };
        let tab = self.panes[pane].tab_mut();
        let (id, generation) = (tab.id, tab.generation);
        let done = move |r| Message::Loaded(id, generation, r);
        match tab.location.clone() {
            Location::Home => self.read_recent(),
            Location::Dir(d) => {
                let map = tab.map;
                let read = {
                    let d = d.clone();
                    blocking(
                        move || {
                            let count = !drives::is_slow(&d);
                            stowfold_core::entry::read_dir(&d, count)
                                .map(|entries| Listing { entries, own: Entry::read(&d).ok(), ..Listing::default() })
                                .map_err(|e| ops::explain(&e))
                        },
                        done,
                    )
                };
                let state = if use_git {
                    blocking(move || (if drives::is_slow(&d) { None } else { git::status(&d) }, d), move |(g, d)| Message::Git(id, d, g))
                } else {
                    Task::none()
                };
                let weigh = if map { self.weigh(pane) } else { Task::none() };
                Task::batch([read, state, weigh])
            }
            Location::Recent => blocking(
                || {
                    let entries = apps::recent(300).iter().filter_map(|p| Entry::read(p).ok()).collect();
                    Ok(Listing { entries, ..Listing::default() })
                },
                done,
            ),
            Location::Tag(tag) => blocking(
                move || {
                    let entries = tags::existing(tagged, &tag).iter().filter_map(|p| Entry::read(p).ok()).collect();
                    Ok(Listing { entries, ..Listing::default() })
                },
                done,
            ),
            Location::Trash => blocking(
                || {
                    let trash = trashbin::list()?;
                    let entries = trash
                        .iter()
                        .filter_map(|i| {
                            let mut e = Entry::read(&trashbin::stored_path(i)?).ok()?;
                            e.name = i.name.to_string_lossy().into_owned();
                            e.modified = u64::try_from(i.time_deleted).ok().map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s));
                            Some(e)
                        })
                        .collect();
                    Ok(Listing { entries, trash, own: None })
                },
                done,
            ),
            Location::Search { root, query, contents } => {
                let stop = tab.stop.clone();
                let (tx, rx) = futures::channel::mpsc::unbounded();
                tokio::task::spawn_blocking(move || {
                    search::run(&root, &query, contents, hidden, &stop, |h| {
                        let _ = tx.unbounded_send(h);
                    });
                });
                let hits = rx
                    .ready_chunks(200)
                    .map(move |h| Message::Hits(id, generation, h))
                    .chain(futures::stream::once(async move { Message::SearchDone(id, generation) }));
                cosmic::task::stream(hits.map(cosmic::Action::App))
            }
        }
    }

    /// Finds out what takes up space, for the map.
    fn weigh(&mut self, pane: usize) -> Task {
        self.counted = Arc::default();
        let counted = self.counted.clone();
        let tab = self.panes[pane].tab_mut();
        let (id, generation, stop) = (tab.id, tab.generation, tab.stop.clone());
        let Some(d) = tab.location.dir().map(Path::to_path_buf) else { return Task::none() };
        blocking(move || usage::scan(&d, &stop, &counted), move |v| Message::Usage(id, generation, v))
    }

    fn reload(&mut self, dirs: &[PathBuf]) -> Task {
        let hit: Vec<usize> = (0..self.panes.len())
            .filter(|i| match &self.panes[*i].tab().location {
                Location::Dir(d) => dirs.contains(d),
                Location::Trash | Location::Tag(_) => true,
                _ => false,
            })
            .collect();
        for p in &mut self.panes {
            for t in &mut p.tabs {
                for d in dirs {
                    t.columns.remove(d);
                }
            }
        }
        Task::batch(hit.into_iter().map(|i| self.load(i)).collect::<Vec<_>>())
    }

    fn set_moving(&mut self) {
        let new = |t: Instant| t.elapsed() < MOVE;
        let came = self.panes.iter().any(|p| p.tab().came.is_some_and(new));
        let moving = !still() && (came || self.pictures.fading() || new(self.opened) || new(self.told));
        if moving && !self.moving {
            self.pace.last = Some(Instant::now());
        }
        self.moving = moving;
    }

    fn read_recent(&self) -> Task {
        blocking(
            || {
                let mut files: Vec<Entry> = apps::recent(18).iter().filter_map(|p| Entry::read(p).ok()).collect();
                let mut folders = vec![];
                let mut newest = vec![];
                for p in places::standard().iter().filter(|p| p.role != places::Role::Home) {
                    let Ok(mut e) = Entry::read(&p.path) else { continue };
                    if !drives::is_slow(&p.path)
                        && let Ok(v) = stowfold_core::entry::read_dir(&p.path, false)
                    {
                        e.children = Some(v.len());
                        if matches!(p.role, places::Role::Public | places::Role::Templates) {
                            continue;
                        }
                        newest.extend(v.into_iter().filter(|e| !e.is_dir() && !e.hidden && !e.broken));
                    }
                    folders.push(e);
                }
                // Those that nobody has opened yet are found by their age
                newest.sort_by_key(|e| std::cmp::Reverse(e.modified));
                for e in newest {
                    if files.len() >= 12 {
                        break;
                    }
                    if files.iter().all(|f| f.path != e.path) {
                        files.push(e);
                    }
                }
                (files, folders)
            },
            |(files, folders)| Message::Recent(files, folders),
        )
    }

    fn read_drives(&self) -> Task {
        let volumes = self.volumes.clone();
        blocking(
            move || {
                let mut out: Vec<Drive> = vec![];
                for m in drives::mounts() {
                    let volume = volumes.iter().find(|v| v.mounted.as_deref() == Some(&*m.path)).cloned();
                    let space = if m.network { None } else { drives::space(&m.path) };
                    let name = match (&volume, m.path.to_str()) {
                        (Some(v), _) => v.label.clone(),
                        (_, Some("/")) => tr("Systemet", "System").into(),
                        (_, Some("/home")) => tr("Hemkatalogerna", "Home folders").into(),
                        _ => m.path.file_name().map_or_else(|| m.device.clone(), |n| n.to_string_lossy().into_owned()),
                    };
                    out.push(Drive { name, path: Some(m.path), space, network: m.network, volume });
                }
                for v in &volumes {
                    // Those that UDisks knows but that are not in the list of mounts
                    if !out.iter().any(|d| d.volume.as_ref() == Some(v)) {
                        let space = v.mounted.as_deref().and_then(drives::space);
                        out.push(Drive { name: v.label.clone(), path: v.mounted.clone(), space, network: false, volume: Some(v.clone()) });
                    }
                }
                (out, trashbin::count())
            },
            |(d, n)| Message::Drives(d, n),
        )
    }

    fn read_actions(&mut self) -> Option<Task> {
        match actions::load(&actions::file()) {
            Ok(a) => {
                self.actions = a;
                None
            }
            Err(e) => Some(self.say_errors(&[e])),
        }
    }

    // ── Work ────────────────────────────────────────────────────────────

    fn job(
        &mut self,
        doing: impl Into<String>,
        done: impl Into<String>,
        way: Way,
        f: impl FnOnce(&Progress) -> Outcome + Send + 'static,
    ) -> Task {
        let id = self.id();
        let progress = Arc::new(Progress::default());
        let (doing, done) = (doing.into(), done.into());
        self.jobs.push(Job { id, doing, done, progress: progress.clone(), started: Instant::now(), way });
        cosmic::task::future(async move {
            let o = tokio::task::spawn_blocking(move || f(&progress)).await.unwrap_or_else(|_| Outcome {
                errors: vec![tr("Något gick fel i Stowfold.", "Something went wrong in Stowfold.").into()],
                ..Outcome::default()
            });
            cosmic::Action::App(Message::JobDone(id, o))
        })
    }

    pub fn new_job(
        &mut self,
        doing: impl Into<String>,
        done: impl Into<String>,
        f: impl FnOnce(&Progress) -> Outcome + Send + 'static,
    ) -> Task {
        self.job(doing, done, Way::New, f)
    }

    /// Something quick that either works or says why not.
    pub fn quick_job(&mut self, done: impl Into<String>, r: Result<Outcome, String>) -> Task {
        self.job("", done, Way::New, move |_| r.unwrap_or_else(|e| Outcome { errors: vec![e], ..Outcome::default() }))
    }

    /// Copies or moves, after asking about names that are taken.
    pub fn transfer(&mut self, sources: Vec<PathBuf>, dest: PathBuf, moving: bool) -> Task {
        let mut sources = sources;
        if moving {
            sources.retain(|s| s.parent() != Some(&*dest));
        }
        sources.retain(|s| *s != dest);
        if sources.is_empty() {
            return Task::none();
        }
        blocking(move || (ops::conflicts(&sources, &dest), sources, dest), move |(c, s, d)| Message::Conflicts(s, d, moving, c))
    }

    pub fn transfer_now(&mut self, sources: Vec<PathBuf>, dest: PathBuf, moving: bool, policy: OnConflict) -> Task {
        let n = items(sources.len());
        let to = Location::Dir(dest.clone()).title();
        if moving {
            self.new_job(
                tr(&format!("Flyttar {n} till {to}"), &format!("Moving {n} to {to}")),
                tr(&format!("Flyttade {n} till {to}"), &format!("Moved {n} to {to}")),
                move |p| ops::move_files(&sources, &dest, policy, p),
            )
        } else {
            self.new_job(
                tr(&format!("Kopierar {n} till {to}"), &format!("Copying {n} to {to}")),
                tr(&format!("Kopierade {n} till {to}"), &format!("Copied {n} to {to}")),
                move |p| ops::copy(&sources, &dest, policy, p),
            )
        }
    }

    pub fn trash(&mut self, paths: Vec<PathBuf>) -> Task {
        let n = items(paths.len());
        self.new_job(
            tr("Lägger i papperskorgen", "Moving to trash"),
            tr(&format!("{n} i papperskorgen"), &format!("{n} in the trash")),
            move |p| ops::trash(&paths, p),
        )
    }

    pub fn delete_forever(&mut self, paths: Vec<PathBuf>) -> Task {
        let n = items(paths.len());
        self.job(
            tr(&format!("Raderar {n}"), &format!("Deleting {n}")),
            tr(&format!("Raderade {n}"), &format!("Deleted {n}")),
            Way::Final,
            move |p| ops::delete(&paths, p),
        )
    }

    pub fn purge(&mut self, what: Vec<TrashItem>) -> Task {
        let n = items(what.len());
        self.job(
            tr(&format!("Raderar {n}"), &format!("Deleting {n}")),
            tr(&format!("Raderade {n}"), &format!("Deleted {n}")),
            Way::Final,
            move |_| Outcome { errors: trashbin::purge(what).err().into_iter().collect(), ..Outcome::default() },
        )
    }

    fn undo_redo(&mut self, back: bool) -> Task {
        let Some((what, change)) = (if back { self.undo.pop() } else { self.redo.pop() }) else {
            return self.say(if back { tr("Inget att ångra", "Nothing to undo") } else { tr("Inget att göra om", "Nothing to redo") });
        };
        let (way, doing) = if back { (Way::Undo, tr("Ångrar", "Undoing")) } else { (Way::Redo, tr("Gör om", "Redoing")) };
        self.job(format!("{doing}: {what}"), what, way, move |p| ops::undo(change, p))
    }

    fn job_done(&mut self, id: u64, o: Outcome) -> Task {
        let Some(at) = self.jobs.iter().position(|j| j.id == id) else { return Task::none() };
        let job = self.jobs.remove(at);
        let mut tasks = vec![self.say_errors(&o.errors)];
        let undoable = o.change.is_some() && job.way == Way::New;
        if let Some(c) = o.change {
            match job.way {
                Way::Undo => self.redo.push((job.done.clone(), c)),
                Way::New => {
                    self.redo.clear();
                    self.undo.push((job.done.clone(), c));
                }
                Way::Redo => self.undo.push((job.done.clone(), c)),
                Way::Final => {}
            }
            self.undo.drain(..self.undo.len().saturating_sub(100));
        }
        let text = match job.way {
            Way::Undo => format!("{}: {}", tr("Ångrat", "Undone"), job.done),
            Way::Redo => format!("{}: {}", tr("Gjort om", "Redone"), job.done),
            _ if job.progress.cancelled.load(Relaxed) => tr("Avbrutet", "Cancelled").into(),
            _ => job.done.clone(),
        };
        if !job.done.is_empty() && (undoable || (o.errors.is_empty() && job.way != Way::New)) {
            tasks.push(self.toast(text, undoable && job.way != Way::Undo, 7));
        }
        // What was on the shelf follows along when it is moved
        self.shelf.retain(|e| e.path.symlink_metadata().is_ok());
        for p in &mut self.panes {
            let tab = p.tab_mut();
            if o.results.iter().any(|r| r.parent() == tab.location.dir()) {
                tab.select_next.clone_from(&o.results);
            }
        }
        let dirs: Vec<_> = self.panes.iter().filter_map(|p| p.tab().location.dir()).map(Path::to_path_buf).collect();
        tasks.push(self.reload(&dirs));
        tasks.push(self.read_drives());
        Task::batch(tasks)
    }

    // ── Opening ─────────────────────────────────────────────────────────

    pub fn open(&mut self, paths: &[PathBuf]) -> Task {
        let entries: Vec<Entry> = paths.iter().filter_map(|p| Entry::read(p).ok()).collect();
        if self.tab().location == Location::Trash {
            return self.say(tr("Återställ filen först, så går den att öppna", "Restore the file first, then it can be opened"));
        }
        if let [one] = &entries[..]
            && one.is_dir()
        {
            return self.go(Location::Dir(one.path.clone()));
        }
        let (dirs, files): (Vec<_>, Vec<_>) = entries.into_iter().partition(Entry::is_dir);
        let mut tasks: Vec<Task> = dirs.into_iter().map(|d| self.new_tab(Location::Dir(d.path))).collect();
        // Each program gets all its files at once
        let mut groups: Vec<(apps::App, Vec<PathBuf>)> = vec![];
        let mut without = vec![];
        for f in files {
            let mime = stowfold_core::mime(&f.path, f.kind);
            match apps::for_mime(&self.apps, &self.defaults, &mime).first() {
                Some(a) => {
                    apps::note_recent(&f.path, &mime);
                    match groups.iter_mut().find(|g| g.0.id == a.id) {
                        Some(g) => g.1.push(f.path),
                        None => groups.push(((*a).clone(), vec![f.path])),
                    }
                }
                None => without.push(f),
            }
        }
        for (a, f) in groups {
            if let Err(e) = apps::launch(&a, &f) {
                tasks.push(self.say_errors(&[e]));
            }
        }
        if !without.is_empty() {
            let dialog = Dialog::open_with(&self.apps, &self.defaults, without);
            tasks.push(self.ask(dialog));
        }
        tasks.push(self.read_recent());
        Task::batch(tasks)
    }

    pub fn open_with(&mut self, app: &apps::App, files: &[PathBuf]) -> Task {
        for f in files {
            apps::note_recent(f, &stowfold_core::mime(f, Entry::read(f).map_or(Kind::Other, |e| e.kind)));
        }
        match apps::launch(app, files) {
            Ok(()) => self.read_recent(),
            Err(e) => self.say_errors(&[e]),
        }
    }

    pub fn ask(&mut self, d: Dialog) -> Task {
        let t = d.start();
        self.overlay = Some(Overlay::Dialog(Box::new(d)));
        t
    }

    // ── What is needed for what is shown ────────────────────────────────

    /// The entries on screen in every pane.
    fn seen(&self) -> Vec<&Entry> {
        let mut v = vec![];
        for p in &self.panes {
            let t = p.tab();
            if t.location == Location::Home {
                v.extend(&self.recent);
                v.extend(&self.standard);
                continue;
            }
            if t.map {
                continue;
            }
            let height = t.size.get().height;
            v.extend(&t.shown[t.geometry(self.config.icon_size).visible(t.scroll, height, t.shown.len())]);
            if t.view == View::Columns {
                let (left, next) = t.column_dirs();
                for (d, c) in left.into_iter().chain(next).filter_map(|d| t.columns.get(&d).map(|c| (d, c))) {
                    let y = t.column_scroll.get(&d).copied().unwrap_or(0.0);
                    v.extend(&c[t.geometry(0).visible(y, height, c.len())]);
                }
            }
        }
        v.extend(&self.shelf);
        v
    }

    /// After everything that happens: asks for what is missing to draw what
    /// should be seen now. Asking again for something on its way is free.
    fn settle(&mut self) -> Task {
        let mut tasks = vec![];
        if self.config.thumbnails {
            let icon = f32::from(self.config.icon_size) * self.core.scale_factor();
            let limit = if icon > 256.0 { thumbs::SIZE } else { 256 };
            let seen: Vec<Entry> = self.seen().into_iter().cloned().collect();
            let (wants, folders) = self.pictures.next(&seen.iter().collect::<Vec<_>>(), limit);
            for w in wants {
                tasks.push(blocking(move || (pictures::make(&w), w), |(p, w)| Message::Picture(w, p)));
            }
            for (dir, modified) in folders {
                tasks.push(blocking(move || (pictures::make_folder(&dir), dir), move |(p, dir)| Message::FolderPicture(dir, modified, p)));
            }
        }
        for p in &mut self.panes {
            let t = p.tab_mut();
            if t.view == View::Columns && !t.map {
                let (left, next) = t.column_dirs();
                for d in left.into_iter().chain(next).filter(|d| !t.columns.contains_key(d)).collect::<Vec<_>>() {
                    // Empty until it has been read, so that it is only read once
                    t.columns.insert(d.clone(), vec![]);
                    let hidden = self.config.show_hidden;
                    let sort = self.config.folders.get(&d).map_or(self.config.sort, |f| f.sort);
                    tasks.push(blocking(
                        move || {
                            let mut v = stowfold_core::entry::read_dir(&d, false).unwrap_or_default();
                            v.retain(|e| hidden || !e.hidden);
                            stowfold_core::entry::sort(&mut v, sort);
                            (d, v)
                        },
                        |(d, v)| Message::Columns(d, v),
                    ));
                }
            }
        }
        tasks.push(self.settle_preview());
        Task::batch(tasks)
    }

    pub fn quick(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Quick))
    }

    fn settle_preview(&mut self) -> Task {
        let quick = self.quick();
        let wanted = (quick || self.config.show_preview)
            .then(|| match self.tab().selection()[..] {
                [one] => Some(one.clone()),
                _ => None,
            })
            .flatten();
        let same = match (&wanted, &self.shown) {
            (Some(w), Some(s)) => w.path == s.entry.path && w.modified == s.entry.modified && w.size == s.entry.size,
            (None, None) => true,
            _ => false,
        };
        let mut tasks = vec![];
        if !same {
            if let Some(s) = self.shown.take() {
                s.stop.store(true, Relaxed);
            }
            if let Some(entry) = wanted {
                let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let dark = cosmic::theme::active().cosmic().is_dark;
                let picture = self.pictures.get(&entry.path).cloned();
                let e = entry.clone();
                tasks.push(blocking(
                    move || {
                        let p = Box::new(preview::load(&e, dark));
                        let picture = (thumbs::possible(e.kind, &e.path) && !drives::is_slow(&e.path))
                            .then(|| thumbs::get(&e.path, e.kind))
                            .flatten()
                            .map(|p| pictures::rounded(p, 1.0 / 24.0));
                        (e.path, p, picture)
                    },
                    |(path, p, picture)| Message::Previewed(path, p, picture),
                ));
                if entry.is_dir() && !drives::is_slow(&entry.path) {
                    let (p, stop) = (entry.path.clone(), stop.clone());
                    tasks.push(blocking(move || (preview::folder_size(&p, &stop), p), |(w, p)| Message::Weighed(p, w)));
                }
                self.shown =
                    Some(Shown { entry, preview: None, picture, large: None, rough: None, asked_large: false, weight: None, stop });
            }
        }
        if quick
            && let Some(s) = &mut self.shown
            && !s.asked_large
        {
            s.asked_large = true;
            if s.entry.kind == Kind::Image {
                s.rough = s.picture.as_ref().filter(|p| p.width.max(p.height) > 200).and_then(Pixels::inner);
                let p = s.entry.path.clone();
                tasks.push(blocking(
                    move || {
                        let i = thumbs::decode(&p)
                            .map(|i| if i.width().max(i.height()) > 2400 { i.thumbnail(2400, 2400) } else { i }.into_rgba8());
                        (p, i.map(|i| pictures::rounded(i, 1.0 / 110.0)))
                    },
                    |(p, i)| Message::Large(p, i),
                ));
            }
        }
        Task::batch(tasks)
    }

    // ── Messages ────────────────────────────────────────────────────────

    #[allow(clippy::too_many_lines)]
    fn handle(&mut self, m: Message) -> Task {
        match m {
            Message::Nothing | Message::Tick | Message::Resized => {}
            Message::Do(c) => {
                self.close_menu();
                return self.run(c);
            }
            Message::Key(k, m, captured, text) => return self.key(&k, m, captured, text),
            Message::Go(l) => {
                self.overlay = None;
                return self.go(l);
            }
            Message::GoTab(l) => {
                self.overlay = None;
                return self.new_tab(l);
            }
            Message::Reveal(p) => {
                self.overlay = None;
                let Some(dir) = p.parent().map(Path::to_path_buf) else { return Task::none() };
                let t = self.go(Location::Dir(dir));
                self.tab_mut().select_next = vec![p];
                return t;
            }
            Message::Open(p) => {
                self.overlay = None;
                return self.open(&[p]);
            }
            Message::OpenIn(app, files) => {
                self.close_menu();
                if let Some(a) = self.apps.clone().get(app) {
                    return self.open_with(a, &files);
                }
            }
            Message::Files(pane, e) => return self.files(pane, e),
            Message::Column(pane, dir, e) => return self.column(pane, dir, e),
            Message::Shelf(e) => return self.on_shelf(e),
            Message::Unshelve(p) => {
                self.close_menu();
                self.shelf.retain(|e| e.path != p);
            }
            Message::Scrolled(pane, y) => {
                if let Some(p) = self.panes.get_mut(pane) {
                    p.tab_mut().scroll = y;
                }
            }
            Message::ColumnScrolled(pane, dir, y) => {
                if let Some(p) = self.panes.get_mut(pane) {
                    p.tab_mut().column_scroll.insert(dir, y);
                }
            }
            Message::Tab(pane, i) => {
                if let Some(p) = self.panes.get_mut(pane) {
                    self.focus = pane;
                    p.active = i.min(p.tabs.len() - 1);
                    return Task::batch([self.back_to_scroll(pane), self.load(pane), self.retitle(), unfocus()]);
                }
            }
            Message::CloseTab(pane, i) => return self.close_tab(pane, i),
            Message::Loaded(id, generation, r) => return self.loaded(id, generation, r),
            Message::Git(id, dir, info) => {
                for t in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
                    if t.id == id && t.location.dir() == Some(&*dir) {
                        t.git.clone_from(&info);
                    }
                }
            }
            Message::Columns(dir, v) => {
                for t in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
                    if let Some(c) = t.columns.get_mut(&dir) {
                        c.clone_from(&v);
                    }
                }
            }
            Message::Hits(id, generation, hits) => {
                let hidden = self.config.show_hidden;
                if let Some(t) = self.find_tab(id, generation) {
                    for h in hits {
                        if let Some(l) = h.line {
                            t.lines.insert(h.entry.path.clone(), l);
                        }
                        t.all.push(h.entry);
                    }
                    t.refresh(hidden);
                }
            }
            Message::SearchDone(id, generation) => {
                if let Some(t) = self.find_tab(id, generation) {
                    t.loading = false;
                }
            }
            Message::Usage(id, generation, v) => {
                let hidden = self.config.show_hidden;
                if let Some(t) = self.find_tab(id, generation) {
                    if t.usage.is_none() {
                        t.came = Some(Instant::now());
                    }
                    t.usage = Some(v);
                    t.refresh(hidden);
                }
            }
            Message::Picture(w, p) => self.pictures.made(w, p),
            Message::FolderPicture(dir, modified, p) => self.pictures.folder_made(dir, modified, p),
            Message::Previewed(path, p, picture) => {
                if let Some(s) = self.shown.as_mut().filter(|s| s.entry.path == path) {
                    s.preview = Some(*p);
                    s.picture = picture.or(s.picture.take());
                }
            }
            Message::Large(path, p) => {
                if let Some(s) = self.shown.as_mut().filter(|s| s.entry.path == path) {
                    s.large = p;
                }
            }
            Message::Weighed(path, w) => {
                if let Some(s) = self.shown.as_mut().filter(|s| s.entry.path == path) {
                    s.weight = w;
                }
                if let Some(Overlay::Dialog(d)) = &mut self.overlay {
                    d.weighed(&path, w);
                }
            }
            Message::Changed(dirs) => {
                // No folder: the window came to the front, and what is not
                // watched may have changed
                if dirs.is_empty() {
                    let config = Config::load();
                    let changed = config != self.config;
                    let again = if changed { message(Message::ConfigFile(config)) } else { Task::none() };
                    return Task::batch([self.read_drives(), self.read_recent(), again]);
                }
                return self.reload(&dirs);
            }
            Message::ConfigFile(c) => {
                self.config = c;
                return self.refresh_all();
            }
            Message::Watching(v) => {
                self.volumes = v;
                return self.read_drives();
            }
            Message::Drives(d, trashed) => {
                self.drives = d;
                self.trash_count = trashed;
            }
            Message::Recent(r, s) => (self.recent, self.standard) = (r, s),
            Message::Frame => {}
            Message::DragWindow => return self.core.drag(None),
            Message::Apps(a, d) => (self.apps, self.defaults) = (a, d),
            Message::Find(text) => return self.find_text(text),
            Message::FindMode(mode) => {
                if let Some(f) = &mut self.tab_mut().find {
                    f.mode = mode;
                    let text = f.text.clone();
                    return Task::batch([self.find_text(text), text_input::focus(find_id())]);
                }
            }
            Message::FindNow(turn) => {
                if turn == self.find_turn {
                    return self.find_now();
                }
            }
            Message::FindSubmit => {
                let tab = self.tab_mut();
                if tab.shown.is_empty() {
                    return Task::none();
                }
                let only = tab.shown.len() == 1;
                tab.select_only(0);
                if only {
                    let p = self.tab().selected_paths();
                    return self.open(&p);
                }
                return unfocus();
            }
            Message::FindClose => return self.close_find(),
            Message::Icons(s) => self.config.icon_size = s.clamp(*config::ICON_SIZES.start(), *config::ICON_SIZES.end()),
            Message::IconsDone => self.config.save(),
            Message::HideToast(id) => {
                self.toast.take_if(|t| t.id == id);
            }
            Message::UndoToast => {
                self.toast = None;
                return self.undo_redo(true);
            }
            Message::JobDone(id, o) => return self.job_done(id, o),
            Message::Cancel(id) => {
                if let Some(j) = self.jobs.iter().find(|j| j.id == id) {
                    j.progress.cancel();
                }
            }
            Message::Conflicts(sources, dest, moving, taken) => {
                // Copying something to where it is makes a duplicate
                let here = !moving && sources.iter().all(|s| s.parent() == Some(&*dest));
                if taken.is_empty() || here {
                    let policy = if here { OnConflict::KeepBoth } else { OnConflict::Skip };
                    return self.transfer_now(sources, dest, moving, policy);
                }
                return self.ask(Dialog::Conflict { sources, dest, moving, taken });
            }
            Message::Paste(link, files) => return self.paste(link, files),
            Message::PastePicture(p) => {
                if let (Some(p), Some(dir)) = (p, self.dir()) {
                    let name = tr("Inklistrad bild.png", "Pasted picture.png");
                    let to = ops::free_name(&dir, name);
                    let done = tr("Klistrade in en bild", "Pasted a picture");
                    let r = std::fs::write(&to, &p.0).map_err(|e| ops::explain(&e)).map(|()| Outcome {
                        change: Some(Change::Created(vec![to.clone()])),
                        results: vec![to],
                        errors: vec![],
                    });
                    return self.quick_job(done, r);
                }
            }
            Message::DropOn(l, mime, data, action) => {
                self.over_place = None;
                self.dragging = false;
                if let Some((paths, _)) = stowfold_core::uri::parse(&mime, &data) {
                    return self.dropped(&l, paths, action);
                }
            }
            Message::OverPlace(l) => self.over_place = l,
            Message::ToggleTag(tag) => return self.toggle_tag(&tag),
            Message::Mount(v) => {
                if v.locked {
                    return self.ask(Dialog::unlock(v));
                }
                return cosmic::task::future(async move { cosmic::Action::App(Message::Mounted(udisks::mount(v.object).await)) });
            }
            Message::Mounted(r) => match r {
                Ok(p) => {
                    self.overlay = None;
                    return self.go(Location::Dir(p));
                }
                Err(e) => {
                    if let Some(Overlay::Dialog(d)) = &mut self.overlay
                        && let Dialog::Unlock { error, busy, .. } = &mut **d
                    {
                        (*error, *busy) = (Some(e), false);
                    } else {
                        return self.say_errors(&[e]);
                    }
                }
            },
            Message::Eject(v) => {
                self.close_menu();
                // Nothing of ours may stand in the way
                let inside = |l: &Location| l.dir().is_some_and(|d| v.mounted.as_ref().is_some_and(|m| d.starts_with(m)));
                let mut tasks = vec![];
                let was = self.focus;
                for i in 0..self.panes.len() {
                    if inside(&self.panes[i].tab().location) {
                        self.focus = i;
                        tasks.push(self.go(Location::Home));
                    }
                }
                self.focus = was;
                let name = v.label.clone();
                tasks.push(cosmic::task::future(async move {
                    // The watching of its folders ends when the view is gone
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    cosmic::Action::App(Message::Ejected(name, udisks::eject(v).await))
                }));
                return Task::batch(tasks);
            }
            Message::Ejected(name, r) => {
                return match r {
                    Ok(()) => self.say(tr(&format!("{name} kan tas ut nu"), &format!("{name} can be removed now"))),
                    Err(e) => self.say_errors(&[format!("{name}: {e}")]),
                };
            }
            Message::SideMenu(l, at) => {
                self.overlay = Some(Overlay::Menu(self.place_menu(&l, at)));
            }
            Message::HeaderMenu => {
                self.overlay = match self.overlay {
                    Some(Overlay::Menu(_)) => None,
                    _ => Some(Overlay::Menu(self.main_menu())),
                };
            }
            Message::CloseMenu => self.close_menu(),
            Message::Unpin(p) => {
                self.close_menu();
                self.config.bookmarks.retain(|b| *b != p);
                self.config.save();
            }
            Message::RememberView(on) => {
                self.close_menu();
                if let Some(d) = self.dir() {
                    let t = self.tab();
                    let own = FolderView { view: t.view, sort: t.sort };
                    if on {
                        self.config.folders.insert(d, own);
                    } else {
                        self.config.folders.remove(&d);
                    }
                    self.config.save();
                }
            }
            Message::FoldersFirst(on) => {
                self.close_menu();
                let mut s = self.tab().sort;
                s.folders_first = on;
                self.set_sort(s);
            }
            Message::Act(a) => {
                self.close_menu();
                let files = self.tab().selected_paths();
                if let Err(e) = a.run(&files) {
                    return self.say_errors(&[e]);
                }
            }
            Message::Palette(m) => return self.palette_update(m),
            Message::Agent(m) => return self.agent_update(m),
            Message::Dialog(m) => return self.dialog_update(m),
            Message::Past(m) => return self.past_update(m),
            Message::Settings(s) => {
                match s {
                    Setting::SingleClick(v) => self.config.single_click = v,
                    Setting::ConfirmTrash(v) => self.config.confirm_trash = v,
                    Setting::Thumbnails(v) => {
                        self.config.thumbnails = v;
                        if !v {
                            self.pictures = Pictures::default();
                        }
                    }
                    Setting::Git(v) => self.config.git = v,
                    Setting::Hidden(v) => self.config.show_hidden = v,
                    Setting::FoldersFirst(v) => self.config.sort.folders_first = v,
                }
                self.config.save();
                if !self.config.git {
                    for t in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
                        t.git = None;
                    }
                }
                return self.refresh_all();
            }
        }
        Task::none()
    }

    fn close_menu(&mut self) {
        if matches!(self.overlay, Some(Overlay::Menu(_))) {
            self.overlay = None;
        }
    }

    /// After a change of settings: everything is sorted and filtered again.
    fn refresh_all(&mut self) -> Task {
        let config = self.config.clone();
        for t in self.panes.iter_mut().flat_map(|p| &mut p.tabs) {
            t.columns.clear();
            if t.location.dir().is_none_or(|d| !config.folders.contains_key(d)) {
                t.sort.folders_first = config.sort.folders_first;
            }
            t.refresh(config.show_hidden);
        }
        Task::batch((0..self.panes.len()).map(|i| self.load(i)).collect::<Vec<_>>())
    }

    fn back_to_scroll(&self, pane: usize) -> Task {
        let y = self.panes[pane].tab().scroll;
        operation::scroll_to(files_id(pane), AbsoluteOffset { x: None, y: Some(y) })
    }

    fn loaded(&mut self, id: u64, generation: u64, r: Result<Listing, String>) -> Task {
        let hidden = self.config.show_hidden;
        let Some(tab) = self.find_tab(id, generation) else { return Task::none() };
        let first = tab.loading;
        tab.loading = false;
        if first && tab.view != View::Columns {
            tab.came = Some(Instant::now());
        }
        match r {
            Ok(l) => {
                tab.error = None;
                tab.all = l.entries;
                tab.trash = l.trash;
                tab.own = l.own;
            }
            Err(e) => {
                tab.all.clear();
                tab.error = Some(e);
            }
        }
        tab.refresh(hidden);
        let next = std::mem::take(&mut tab.select_next);
        let selected = !next.is_empty();
        if selected {
            tab.select_paths(&next);
            if tab.selected.is_empty() {
                // Not there yet: it may come with the next reading
                tab.select_next = if first { next } else { vec![] };
            }
        }
        let seen: Vec<(PathBuf, Vec<String>)> =
            tab.all.iter().filter(|_| tab.location.dir().is_some()).map(|e| (e.path.clone(), e.tags.clone())).collect();
        let mut news = false;
        for (p, t) in seen {
            news |= self.tags.note(&p, &t);
        }
        if news {
            self.tags.save();
        }
        let Some(pane) = self.panes.iter().position(|p| p.tab().id == id) else { return Task::none() };
        if selected {
            return self.show_cursor(pane);
        }
        if first { self.back_to_scroll(pane) } else { Task::none() }
    }

    fn files(&mut self, pane: usize, e: AreaEvent) -> Task {
        if pane >= self.panes.len() {
            return Task::none();
        }
        let mut tasks = vec![];
        if !matches!(e, AreaEvent::Hover(_) | AreaEvent::DropHover(_)) && self.focus != pane {
            self.focus = pane;
            tasks.push(self.retitle());
        }
        let single = self.config.single_click;
        let tab = self.panes[pane].tab_mut();
        match e {
            AreaEvent::Press { item, mods, corner } => {
                tab.press(item, mods, corner);
                tasks.push(unfocus());
            }
            AreaEvent::Release { item, mods } => {
                tab.release(item, mods);
                if single && mods.is_empty() && item.is_some() {
                    let p = tab.selected_paths();
                    tasks.push(self.open(&p));
                }
            }
            AreaEvent::Open(i) => {
                if let Some(e) = tab.shown.get(i) {
                    let p = e.path.clone();
                    tasks.push(self.open(&[p]));
                }
            }
            AreaEvent::Middle(i) => {
                if let Some(e) = tab.shown.get(i) {
                    let (p, dir) = (e.path.clone(), e.is_dir());
                    tasks.push(if dir { self.new_tab(Location::Dir(p)) } else { self.open(&[p]) });
                }
            }
            AreaEvent::Menu { item, at } => {
                match item {
                    Some(i) if !tab.is_selected(i) => tab.select_only(i),
                    None => tab.clear_selection(),
                    _ => {}
                }
                self.overlay = Some(Overlay::Menu(self.file_menu(at)));
            }
            AreaEvent::Band { items, .. } => tab.band(&items),
            AreaEvent::Hover(i) => tab.hovered = i,
            AreaEvent::Zoom(up) => tasks.push(self.run(if up { Cmd::ZoomIn } else { Cmd::ZoomOut })),
            AreaEvent::Back => tasks.push(self.run(Cmd::Back)),
            AreaEvent::Forward => tasks.push(self.run(Cmd::Forward)),
            AreaEvent::DragStart => self.dragging = true,
            AreaEvent::DragEnd => (self.dragging, self.shelf_over, self.over_place) = (false, false, None),
            AreaEvent::DropHover(o) => tab.drop = o,
            AreaEvent::Drop { item, mime, data, action } => {
                tab.drop = None;
                self.dragging = false;
                let onto = item.and_then(|i| tab.shown.get(i)).filter(|e| e.is_dir()).map(|e| Location::Dir(e.path.clone()));
                let to = onto.unwrap_or_else(|| tab.location.clone());
                if let Some((paths, _)) = stowfold_core::uri::parse(&mime, &data) {
                    tasks.push(self.dropped(&to, paths, action));
                }
            }
        }
        Task::batch(tasks)
    }

    /// In a column that is not the current one: whatever is done there makes
    /// it the current one first.
    fn column(&mut self, pane: usize, dir: PathBuf, e: AreaEvent) -> Task {
        let Some(p) = self.panes.get(pane) else { return Task::none() };
        let entries = p.tab().columns.get(&dir).cloned().unwrap_or_default();
        let at = |i: usize| entries.get(i).cloned();
        match e {
            AreaEvent::Press { item, .. } => {
                self.focus = pane;
                let chosen = item.and_then(at).map(|e| e.path);
                let scroll = self.tab().column_scroll.get(&dir).copied().unwrap_or(0.0);
                let t = self.go(Location::Dir(dir));
                let tab = self.tab_mut();
                tab.scroll = scroll;
                if let Some(p) = chosen {
                    tab.select_paths(std::slice::from_ref(&p));
                    tab.select_next = vec![p];
                }
                t
            }
            AreaEvent::Open(i) | AreaEvent::Middle(i) => at(i).map_or_else(Task::none, |e| self.open(&[e.path])),
            AreaEvent::Drop { item, mime, data, action } => {
                self.dragging = false;
                let to = item.and_then(at).filter(Entry::is_dir).map_or(dir, |e| e.path);
                match stowfold_core::uri::parse(&mime, &data) {
                    Some((paths, _)) => self.dropped(&Location::Dir(to), paths, action),
                    None => Task::none(),
                }
            }
            AreaEvent::DragEnd => {
                self.dragging = false;
                Task::none()
            }
            AreaEvent::Back => self.run(Cmd::Back),
            AreaEvent::Forward => self.run(Cmd::Forward),
            _ => Task::none(),
        }
    }

    fn on_shelf(&mut self, e: AreaEvent) -> Task {
        match e {
            AreaEvent::Press { item: Some(i), corner: true, .. } | AreaEvent::Middle(i) => {
                if i < self.shelf.len() {
                    self.shelf.remove(i);
                    self.shelf_hover = None;
                }
            }
            AreaEvent::Open(i) => {
                if let Some(e) = self.shelf.get(i) {
                    return message(Message::Reveal(e.path.clone()));
                }
            }
            AreaEvent::Hover(i) => self.shelf_hover = i,
            AreaEvent::DragStart => self.dragging = true,
            AreaEvent::DragEnd => (self.dragging, self.shelf_over) = (false, false),
            AreaEvent::DropHover(o) => self.shelf_over = o.is_some(),
            AreaEvent::Drop { mime, data, .. } => {
                (self.dragging, self.shelf_over) = (false, false);
                if let Some((paths, _)) = stowfold_core::uri::parse(&mime, &data) {
                    self.shelve(paths);
                }
            }
            AreaEvent::Menu { item, at } => {
                let e = item.and_then(|i| self.shelf.get(i)).map(|e| e.path.clone());
                self.overlay = Some(Overlay::Menu(self.shelf_menu(e, at)));
            }
            _ => {}
        }
        Task::none()
    }

    fn shelve(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            if !self.shelf.iter().any(|e| e.path == p)
                && let Ok(e) = Entry::read(&p)
            {
                self.shelf.push(e);
            }
        }
    }

    fn dropped(&mut self, to: &Location, paths: Vec<PathBuf>, action: DndAction) -> Task {
        match to {
            Location::Dir(d) => {
                // The same rule as elsewhere: moved on the same disk, copied
                // to another; the keys held down decide otherwise
                let far = paths.first().is_some_and(|p| !same_device(p, d));
                let moving = !action.contains(DndAction::Copy) && !far;
                self.transfer(paths, d.clone(), moving)
            }
            Location::Trash => self.trash(paths),
            Location::Tag(t) => {
                let have = paths.iter().all(|p| tags::read(p).contains(t));
                if have { Task::none() } else { self.tag(&paths, t) }
            }
            _ => Task::none(),
        }
    }

    fn toggle_tag(&mut self, tag: &str) -> Task {
        let paths = self.tab().selected_paths();
        self.close_menu();
        self.tag(&paths, tag)
    }

    fn tag(&mut self, paths: &[PathBuf], tag: &str) -> Task {
        let r = tags::toggle(paths, tag);
        for p in paths {
            self.tags.note(p, &tags::read(p));
        }
        self.tags.save();
        let failed = match r {
            Ok(()) => Task::none(),
            Err(e) => self.say_errors(&[format!("{} ({e})", tr("Filsystemet kan inte ha etiketter", "The file system cannot hold tags"))]),
        };
        let all = (0..self.panes.len()).map(|i| self.load(i)).collect::<Vec<_>>();
        Task::batch([failed, Task::batch(all)])
    }

    fn paste(&mut self, link: bool, files: Option<Files>) -> Task {
        let Some(dir) = self.dir() else { return Task::none() };
        let Some(f) = files else {
            return cosmic::iced::clipboard::read_data::<Picture>().map(|p| cosmic::Action::App(Message::PastePicture(p)));
        };
        if link {
            let n = items(f.paths.len());
            return self.new_job("", tr(&format!("Länkade {n}"), &format!("Linked {n}")), move |_| ops::link(&f.paths, &dir));
        }
        if f.cut {
            self.cut.clear();
        }
        let clear = if f.cut { cosmic::iced::clipboard::write(String::new()) } else { Task::none() };
        Task::batch([self.transfer(f.paths, dir, f.cut), clear])
    }

    fn close_tab(&mut self, pane: usize, i: usize) -> Task {
        let Some(p) = self.panes.get_mut(pane).filter(|p| i < p.tabs.len()) else { return Task::none() };
        if p.tabs.len() > 1 {
            let t = p.tabs.remove(i);
            t.stop.store(true, Relaxed);
            if p.active > i || p.active == p.tabs.len() {
                p.active -= 1;
            }
            return Task::batch([self.back_to_scroll(pane), self.load(pane), self.retitle()]);
        }
        if self.panes.len() > 1 {
            self.panes.remove(pane);
            self.focus = 0;
            return self.retitle();
        }
        self.core.main_window_id().map_or_else(Task::none, window::close)
    }

    // ── Finding ─────────────────────────────────────────────────────────

    fn start_find(&mut self, text: &str, mode: FindMode) -> Task {
        let tab = self.tab_mut();
        if tab.location == Location::Home {
            return self.open_palette("");
        }
        let dir = tab.location.dir().is_some() || matches!(tab.location, Location::Search { .. });
        let mode = if dir { mode } else { FindMode::Filter };
        let old = tab.find.take();
        let had = old.is_some();
        tab.find = Some(Find { text: old.map_or_else(|| text.into(), |f| f.text + text), mode });
        let typed = tab.find.as_ref().map(|f| f.text.clone()).unwrap_or_default();
        let find = if had || !text.is_empty() { self.find_text(typed) } else { Task::none() };
        Task::batch([find, text_input::focus(find_id()), text_input::move_cursor_to_end(find_id())])
    }

    fn find_text(&mut self, text: String) -> Task {
        let hidden = self.config.show_hidden;
        self.find_turn += 1;
        let turn = self.find_turn;
        let tab = self.tab_mut();
        let Some(f) = &mut tab.find else { return Task::none() };
        f.text = text;
        if f.mode == FindMode::Filter {
            if let Location::Search { root, .. } = &tab.location {
                // Back from searching below to only this folder
                let (root, find) = (root.clone(), tab.find.clone());
                let t = self.step_back_to(root);
                self.tab_mut().find = find;
                return t;
            }
            tab.scroll = 0.0;
            tab.refresh(hidden);
            return Task::none();
        }
        cosmic::task::future(async move {
            tokio::time::sleep(Duration::from_millis(220)).await;
            cosmic::Action::App(Message::FindNow(turn))
        })
    }

    /// Searches for something that was not written in the field, but could be.
    pub fn find_for(&mut self, root: PathBuf, query: String) -> Task {
        let t = self.go(Location::Search { root, query: query.clone(), contents: false });
        self.tab_mut().find = Some(Find { text: query, mode: FindMode::Names });
        t
    }

    fn step_back_to(&mut self, root: PathBuf) -> Task {
        let tab = self.tab_mut();
        if tab.back.last().is_some_and(|b| b.0.dir() == Some(&*root)) {
            tab.back.pop();
        }
        self.enter(Location::Dir(root))
    }

    fn find_now(&mut self) -> Task {
        let tab = self.tab();
        let Some(f) = tab.find.clone() else { return Task::none() };
        let root = match &tab.location {
            Location::Dir(d) => d.clone(),
            Location::Search { root, .. } => root.clone(),
            _ => return Task::none(),
        };
        if f.text.trim().is_empty() {
            return Task::none();
        }
        let l = Location::Search { root, query: f.text.clone(), contents: f.mode == FindMode::Contents };
        if self.tab().location == l {
            return Task::none();
        }
        let t = self.go(l);
        self.tab_mut().find = Some(f);
        // `enter` let go of the field, which is still being written in
        Task::batch([t, text_input::focus(find_id())])
    }

    fn close_find(&mut self) -> Task {
        let hidden = self.config.show_hidden;
        let tab = self.tab_mut();
        tab.find = None;
        if let Location::Search { root, .. } = &tab.location {
            let root = root.clone();
            return self.step_back_to(root);
        }
        tab.refresh(hidden);
        Task::batch([unfocus(), self.show_cursor(self.focus)])
    }

    // ── The keyboard ────────────────────────────────────────────────────

    fn key(&mut self, key: &Key, m: Modifiers, captured: bool, text: Option<String>) -> Task {
        self.mods = m;
        let text = text.filter(|_| !captured && !m.control() && !m.alt() && !m.logo());
        let named = match key {
            Key::Named(n) => Some(*n),
            _ => None,
        };
        let space = matches!(key, Key::Character(c) if c == " ");
        match &self.overlay {
            Some(Overlay::Menu(_)) => {
                self.overlay = None;
                if named == Some(Named::Escape) {
                    return Task::none();
                }
            }
            Some(Overlay::Palette(p)) => {
                // Written before the field had got the focus
                if let Some(c) = text {
                    let query = if p.untouched { c } else { format!("{}{c}", p.query) };
                    return self.palette_write(query);
                }
                return self.palette_key(named);
            }
            Some(Overlay::Dialog(_)) => {
                return match named {
                    Some(Named::Escape) => {
                        self.overlay = None;
                        Task::none()
                    }
                    Some(Named::Tab) if m.shift() => operation::focus_previous(),
                    Some(Named::Tab) => operation::focus_next(),
                    Some(Named::Enter) => self.dialog_update(DialogMessage::Submit),
                    _ => Task::none(),
                };
            }
            Some(Overlay::Past(_)) => return self.past_key(named),
            Some(Overlay::Quick) if named == Some(Named::Escape) || space => {
                self.overlay = None;
                return Task::none();
            }
            _ => {}
        }
        if self.agent_covers() {
            // Nothing is done with files that cannot be seen
            if named == Some(Named::Escape) {
                self.agent.open = false;
                return Task::none();
            }
            return match (cmd::for_key(key, m, false).filter(|c| c.without_files()), text) {
                (Some(c), _) => self.run(c),
                (None, Some(c)) if named.is_none() || space => self.agent.type_on(&c),
                _ => Task::none(),
            };
        }
        if let Some(c) = text.as_ref().filter(|_| self.agent.about_to_write() && (named.is_none() || space)) {
            return self.agent.type_on(c);
        }
        if named == Some(Named::Escape) {
            if self.tab().find.is_some() {
                return self.close_find();
            }
            if !captured {
                self.tab_mut().clear_selection();
            }
            return Task::none();
        }
        if m.is_empty() || m == Modifiers::SHIFT {
            let columns = self.tab().view == View::Columns && !self.tab().map && self.dir().is_some();
            let dir = match named {
                Some(Named::ArrowLeft) if columns => return self.run(Cmd::Up),
                Some(Named::ArrowRight) if columns => {
                    return match self.tab().selection()[..] {
                        [one] if one.is_dir() => {
                            let p = one.path.clone();
                            let t = self.go(Location::Dir(p));
                            let tab = self.tab_mut();
                            if tab.shown.is_empty() {
                                // Selected when it has been read
                            } else {
                                tab.select_only(0);
                                tab.select_next = tab.selected_paths();
                            }
                            t
                        }
                        _ => Task::none(),
                    };
                }
                Some(Named::ArrowLeft) => Some(Dir::Left),
                Some(Named::ArrowRight) => Some(Dir::Right),
                Some(Named::ArrowUp) => Some(Dir::Up),
                Some(Named::ArrowDown) => Some(Dir::Down),
                Some(Named::Home) => Some(Dir::Home),
                Some(Named::End) => Some(Dir::End),
                Some(Named::PageUp) => Some(Dir::PageUp),
                Some(Named::PageDown) => Some(Dir::PageDown),
                _ => None,
            };
            if let Some(d) = dir {
                let icon = self.config.icon_size;
                let tab = self.tab_mut();
                if let Some(i) = tab.geometry(icon).step(tab.cursor, d, tab.size.get().height, tab.shown.len()) {
                    if m.shift() { tab.extend_to(i, false) } else { tab.select_only(i) }
                }
                return self.show_cursor(self.focus);
            }
        }
        if text.as_deref() == Some("/") {
            return self.run(Cmd::Filter);
        }
        if let Some(c) = cmd::for_key(key, m, self.panes.len() > 1) {
            return self.run(c);
        }
        // Just typing finds things
        if let Some(c) = text {
            return self.start_find(&c, FindMode::Filter);
        }
        Task::none()
    }

    /// Scrolls so that the current file can be seen.
    pub fn show_cursor(&mut self, pane: usize) -> Task {
        let icon = self.config.icon_size;
        let tab = self.panes[pane].tab_mut();
        let Some(i) = tab.cursor else { return Task::none() };
        let r = tab.geometry(icon).rect(i);
        let h = tab.size.get().height;
        if tab.map || h <= 0.0 {
            return Task::none();
        }
        if r.y < tab.scroll + 12.0 {
            tab.scroll = (r.y - 12.0).max(0.0);
        } else if r.y + r.height > tab.scroll + h - 12.0 {
            tab.scroll = r.y + r.height + 12.0 - h;
        } else {
            return Task::none();
        }
        self.back_to_scroll(pane)
    }

    fn set_sort(&mut self, s: stowfold_core::entry::Sort) {
        let hidden = self.config.show_hidden;
        let dir = self.dir();
        let tab = self.tab_mut();
        tab.sort = s;
        tab.columns.clear();
        tab.refresh(hidden);
        match dir.and_then(|d| self.config.folders.get_mut(&d)) {
            Some(own) => own.sort = s,
            None => self.config.sort = s,
        }
        self.config.save();
    }

    fn set_view(&mut self, v: View) -> Task {
        let dir = self.dir();
        let tab = self.tab_mut();
        let left_map = std::mem::take(&mut tab.map);
        if tab.view != v || left_map {
            tab.came = Some(Instant::now());
        }
        tab.view = v;
        match dir.and_then(|d| self.config.folders.get_mut(&d)) {
            Some(own) => own.view = v,
            None => self.config.view = v,
        }
        self.config.save();
        // The sizes in the map are those of whole folders
        let again = if left_map { self.load(self.focus) } else { Task::none() };
        Task::batch([again, self.show_cursor(self.focus)])
    }

    // ── Commands ────────────────────────────────────────────────────────

    #[allow(clippy::too_many_lines)]
    pub fn run(&mut self, c: Cmd) -> Task {
        let chosen = self.tab().selected_paths();
        let in_trash = self.tab().location == Location::Trash;
        match c {
            Cmd::Open if !chosen.is_empty() => {
                if self.quick() {
                    self.overlay = None;
                }
                return self.open(&chosen);
            }
            Cmd::OpenTab => {
                let dirs: Vec<_> = self.tab().selection().iter().filter(|e| e.is_dir()).map(|e| e.path.clone()).collect();
                return Task::batch(dirs.into_iter().map(|d| self.new_tab(Location::Dir(d))).collect::<Vec<_>>());
            }
            Cmd::OpenOther => {
                if let [one] = &chosen[..]
                    && one.is_dir()
                {
                    let l = Location::Dir(one.clone());
                    let mut tasks = vec![];
                    if self.panes.len() < 2 {
                        tasks.push(self.run(Cmd::Split));
                    } else {
                        self.focus = 1 - self.focus;
                    }
                    tasks.push(self.go(l));
                    return Task::batch(tasks);
                }
            }
            Cmd::OpenWith if !chosen.is_empty() => {
                let files = self.tab().selection().into_iter().cloned().collect();
                let d = Dialog::open_with(&self.apps, &self.defaults, files);
                return self.ask(d);
            }
            Cmd::Run => {
                if let [one] = &chosen[..]
                    && let Err(e) = apps::spawn(&[one.clone().into_os_string()], one.parent())
                {
                    return self.say_errors(&[e]);
                }
            }
            Cmd::Back => return self.step_history(true),
            Cmd::Forward => return self.step_history(false),
            Cmd::Up => {
                let up = match &self.tab().location {
                    Location::Dir(d) => d.parent().map(Path::to_path_buf).map(|p| (p, d.clone())),
                    Location::Search { root, .. } => {
                        let r = root.clone();
                        return self.go(Location::Dir(r));
                    }
                    _ => None,
                };
                if let Some((up, from)) = up {
                    let t = self.go(Location::Dir(up));
                    let tab = self.tab_mut();
                    tab.select_paths(std::slice::from_ref(&from));
                    tab.select_next = vec![from];
                    return t;
                }
            }
            Cmd::Home => return self.go(Location::Home),
            Cmd::Reload => {
                self.tab_mut().columns.clear();
                let actions = self.read_actions().unwrap_or_else(Task::none);
                return Task::batch([self.load(self.focus), self.read_drives(), actions]);
            }
            Cmd::Palette => return self.open_palette(""),
            Cmd::Path => {
                let mut p = crate::palette::tilde(&self.dir().unwrap_or_else(config::home));
                if !p.ends_with('/') {
                    p.push('/');
                }
                return self.open_palette(&p);
            }
            Cmd::Find => return self.start_find("", FindMode::Names),
            Cmd::Filter => return self.start_find("", FindMode::Filter),
            Cmd::NewFolder if self.dir().is_some() => return self.ask(Dialog::name(NameFor::Folder)),
            Cmd::NewFile if self.dir().is_some() => return self.ask(Dialog::name(NameFor::File)),
            Cmd::Gather if self.dir().is_some() && !chosen.is_empty() => {
                return self.ask(Dialog::name(NameFor::Gather(chosen)));
            }
            Cmd::Rename if !in_trash => {
                return match &chosen[..] {
                    [] => Task::none(),
                    [one] => self.ask(Dialog::name(NameFor::Rename(one.clone()))),
                    _ => self.ask(Dialog::batch(chosen)),
                };
            }
            Cmd::Cut | Cmd::Copy if !chosen.is_empty() => {
                let cut = c == Cmd::Cut;
                self.cut = if cut { chosen.iter().cloned().collect() } else { HashSet::new() };
                return cosmic::iced::clipboard::write_data(Files { paths: chosen, cut });
            }
            Cmd::Paste | Cmd::PasteLink => {
                let link = c == Cmd::PasteLink;
                return cosmic::iced::clipboard::read_data::<Files>().map(move |f| cosmic::Action::App(Message::Paste(link, f)));
            }
            Cmd::CopyPath => {
                let v = if chosen.is_empty() { self.dir().into_iter().collect() } else { chosen };
                let text = v.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n");
                return Task::batch([cosmic::iced::clipboard::write(text), self.say(tr("Sökvägen är kopierad", "The path is copied"))]);
            }
            Cmd::Trash if !chosen.is_empty() => {
                if in_trash {
                    return self.run(Cmd::Delete);
                }
                if self.config.confirm_trash {
                    return self.ask(Dialog::Trash(chosen));
                }
                return self.trash(chosen);
            }
            Cmd::Delete if !chosen.is_empty() => {
                return self.ask(if in_trash { Dialog::Purge(self.chosen_trash(), false) } else { Dialog::Delete(chosen) });
            }
            Cmd::Undo => return self.undo_redo(true),
            Cmd::Redo => return self.undo_redo(false),
            Cmd::SelectAll => {
                let t = self.tab_mut();
                t.selected = t.shown.iter().map(|e| e.path.clone()).collect();
            }
            Cmd::Invert => {
                let t = self.tab_mut();
                t.selected = t.shown.iter().map(|e| e.path.clone()).filter(|p| !t.selected.contains(p)).collect();
            }
            Cmd::Compress if !chosen.is_empty() && !in_trash => return self.ask(Dialog::compress(chosen)),
            Cmd::Extract => {
                let Some(dir) = self.dir() else { return Task::none() };
                let files: Vec<_> = chosen.into_iter().filter(|p| archive::can_extract(p)).collect();
                return Task::batch(
                    files
                        .into_iter()
                        .map(|f| {
                            let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            let dir = dir.clone();
                            self.new_job(
                                tr(&format!("Packar upp {name}"), &format!("Extracting {name}")),
                                tr(&format!("Packade upp {name}"), &format!("Extracted {name}")),
                                move |p| {
                                    archive::extract(&f, &dir, p).unwrap_or_else(|e| Outcome { errors: vec![e], ..Outcome::default() })
                                },
                            )
                        })
                        .collect::<Vec<_>>(),
                );
            }
            Cmd::Properties => {
                let v: Vec<Entry> = if chosen.is_empty() {
                    self.dir().and_then(|d| Entry::read(&d).ok()).into_iter().collect()
                } else {
                    self.tab().selection().into_iter().cloned().collect()
                };
                if !v.is_empty() {
                    let (d, t) = Dialog::properties(v);
                    return Task::batch([self.ask(d), t]);
                }
            }
            Cmd::Past => {
                let p = match &chosen[..] {
                    _ if in_trash => None,
                    [one] => Some(one.clone()),
                    [] => self.dir(),
                    _ => None,
                };
                if let Some(p) = p {
                    return self.start_past(p);
                }
            }
            Cmd::QuickLook => {
                let tab = self.tab_mut();
                if tab.selected.is_empty() && !tab.shown.is_empty() {
                    tab.select_only(tab.cursor.unwrap_or(0).min(tab.shown.len() - 1));
                }
                if self.tab().selected.len() == 1 {
                    self.overlay = Some(Overlay::Quick);
                }
            }
            Cmd::Terminal => {
                let at = match &chosen[..] {
                    [one] if one.is_dir() => Some(one.clone()),
                    _ => self.dir(),
                };
                if let Err(e) = apps::open_terminal(&at.unwrap_or_else(config::home)) {
                    return self.say_errors(&[e]);
                }
            }
            Cmd::Bookmark => {
                let at = match &chosen[..] {
                    [one] if one.is_dir() => Some(one.clone()),
                    _ => self.dir(),
                };
                if let Some(p) = at {
                    let b = &mut self.config.bookmarks;
                    let had = b.contains(&p);
                    if had {
                        b.retain(|x| *x != p)
                    } else {
                        b.push(p.clone())
                    }
                    self.config.save();
                    let name = Location::Dir(p).title();
                    return self.say(if had {
                        tr(&format!("{name} är inte längre fäst"), &format!("{name} is no longer pinned")).to_string()
                    } else {
                        tr(&format!("{name} är fäst i sidofältet"), &format!("{name} is pinned to the sidebar")).to_string()
                    });
                }
            }
            Cmd::Shelve if !in_trash => self.shelve(chosen),
            Cmd::ShelfCopy | Cmd::ShelfMove => {
                let v: Vec<_> = self.shelf.iter().map(|e| e.path.clone()).collect();
                if let Some(d) = self.dir()
                    && !v.is_empty()
                {
                    let moving = c == Cmd::ShelfMove;
                    if moving {
                        self.shelf.clear();
                    }
                    return self.transfer(v, d, moving);
                }
            }
            Cmd::ShelfClear => self.shelf.clear(),
            Cmd::NewTab => {
                let l = self.tab().location.clone();
                return self.new_tab(if matches!(l, Location::Dir(_)) { l } else { Location::Home });
            }
            Cmd::CloseTab => return self.close_tab(self.focus, self.panes[self.focus].active),
            Cmd::NextTab | Cmd::PrevTab => {
                let p = &self.panes[self.focus];
                let n = p.tabs.len();
                let i = (p.active + if c == Cmd::NextTab { 1 } else { n - 1 }) % n;
                return message(Message::Tab(self.focus, i));
            }
            Cmd::NewWindow => {
                let mut args = vec![std::env::current_exe().unwrap_or_else(|_| "stowfold".into()).into_os_string()];
                args.extend(self.dir().map(PathBuf::into_os_string));
                if let Err(e) = apps::spawn(&args, None) {
                    return self.say_errors(&[e]);
                }
            }
            Cmd::Split => {
                if self.panes.len() > 1 {
                    self.panes.remove(1 - self.focus);
                    self.focus = 0;
                } else {
                    let l = self.tab().location.clone();
                    self.panes.push(Pane { tabs: vec![], active: 0 });
                    self.focus = 1;
                    return self.new_tab(l);
                }
            }
            Cmd::SwitchPane if self.panes.len() > 1 => {
                self.focus = 1 - self.focus;
                let tab = self.tab_mut();
                if tab.selected.is_empty() && !tab.shown.is_empty() {
                    tab.select_only(tab.cursor.unwrap_or(0).min(tab.shown.len() - 1));
                }
                return self.retitle();
            }
            Cmd::CopyOther | Cmd::MoveOther if !chosen.is_empty() => {
                if let Some(d) = self.other_dir() {
                    return self.transfer(chosen, d, c == Cmd::MoveOther);
                }
            }
            Cmd::Grid => return self.set_view(View::Grid),
            Cmd::List => return self.set_view(View::List),
            Cmd::Columns if self.dir().is_some() => return self.set_view(View::Columns),
            Cmd::Map if self.dir().is_some() => {
                let tab = self.tab_mut();
                if tab.map {
                    let v = tab.view;
                    return self.set_view(v);
                }
                tab.map = true;
                tab.usage = None;
                return self.weigh(self.focus);
            }
            Cmd::ZoomIn | Cmd::ZoomOut => {
                let s = self.config.icon_size;
                self.config.icon_size = if c == Cmd::ZoomIn { s + 16 } else { s.saturating_sub(16) }
                    .clamp(*config::ICON_SIZES.start(), *config::ICON_SIZES.end());
                self.config.save();
            }
            Cmd::Sort(by) => {
                let mut s = self.tab().sort;
                s.descending = if s.by == by { !s.descending } else { matches!(by, SortBy::Size | SortBy::Modified) };
                s.by = by;
                self.set_sort(s);
            }
            Cmd::Hidden => return self.handle(Message::Settings(Setting::Hidden(!self.config.show_hidden))),
            Cmd::Sidebar if self.content.get().width < crate::view::NARROW => {
                self.overlay = if matches!(self.overlay, Some(Overlay::Sidebar)) { None } else { Some(Overlay::Sidebar) };
            }
            Cmd::Sidebar => {
                self.config.show_sidebar = !self.config.show_sidebar;
                self.config.save();
            }
            Cmd::Preview => {
                self.config.show_preview = !self.config.show_preview;
                self.config.save();
            }
            Cmd::Restore if in_trash => {
                let v = self.chosen_trash();
                if !v.is_empty() {
                    let n = items(v.len());
                    return self.job("", tr(&format!("Återställde {n}"), &format!("Restored {n}")), Way::New, move |_| {
                        let (paths, errors) = trashbin::restore(v);
                        Outcome { change: (!paths.is_empty()).then(|| Change::Created(paths.clone())), errors, results: paths }
                    });
                }
            }
            Cmd::EmptyTrash => return blocking(|| trashbin::list().unwrap_or_default(), |v| Message::Dialog(DialogMessage::AskEmpty(v))),
            Cmd::Actions => {
                let f = actions::file();
                if !f.exists() {
                    config::write_atomic(&f, actions::EXAMPLE.as_bytes());
                }
                return Task::batch([
                    self.open(&[f]),
                    self.say(tr("Spara filen och tryck Ctrl+R, så syns menyvalen", "Save the file and press Ctrl+R to see the entries")),
                ]);
            }
            Cmd::Agent => return self.toggle_agent(),
            Cmd::Settings => return self.ask(Dialog::Settings),
            Cmd::Shortcuts => return self.ask(Dialog::Shortcuts),
            _ => {}
        }
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_drawing_ends_the_movement() {
        let ms = Duration::from_millis;
        let mut p = Pace::default();
        // One slow frame, when a window opens, is nothing
        assert!(!p.frame(ms(400)));
        assert!((0..100).all(|_| !p.frame(ms(16))));
        assert!(!p.frame(ms(200)) && !p.frame(ms(1)) && !p.frame(ms(250)));
        assert!(p.frame(ms(200)));
    }
}
