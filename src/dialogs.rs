//! The questions and forms: names, batch renaming, name conflicts,
//! properties, archives, settings.

use std::path::{Path, PathBuf};

use cosmic::Element;
use cosmic::iced::advanced::text::Wrapping;
use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::{Color, Length};
use cosmic::widget::{self, Id, button, column, container, row, text, text_input, toggler};
use stowfold_core::archive::{self, Format};
use stowfold_core::entry::{Entry, full_time, human_size};
use stowfold_core::ops::{self, OnConflict, Outcome};
use stowfold_core::rename::{self, Case, Line, Rule};
use stowfold_core::trashbin::TrashItem;
use stowfold_core::{apps, config, drives, items, preview, sums, tags, tr};

use crate::app::{App, Message, Overlay, Setting, Task, blocking};
use crate::art;
use crate::cmd::Cmd;
use crate::menu::app_icon;
use crate::palette::tilde;
use crate::style::{Look, gap, line, mix, scroll, small};
use crate::tab::Location;
use crate::udisks::{self, Volume};
use crate::view::dot;

#[derive(Debug, Clone)]
pub enum NameFor {
    Folder,
    File,
    Rename(PathBuf),
    Gather(Vec<PathBuf>),
}

pub enum Dialog {
    Name {
        what: NameFor,
        text: String,
        error: Option<String>,
        template: Option<PathBuf>,
    },
    Batch {
        paths: Vec<PathBuf>,
        rule: Rule,
        plan: Result<Vec<Line>, String>,
    },
    Conflict {
        sources: Vec<PathBuf>,
        dest: PathBuf,
        moving: bool,
        taken: Vec<PathBuf>,
    },
    Trash(Vec<PathBuf>),
    Delete(Vec<PathBuf>),
    /// The flag: everything in the trash.
    Purge(Vec<TrashItem>, bool),
    Compress {
        paths: Vec<PathBuf>,
        name: String,
        format: Format,
    },
    Properties {
        entries: Vec<Entry>,
        weight: Option<(u64, usize, usize)>,
        mode: u32,
        sums: Option<Option<(String, String)>>,
        error: Option<String>,
    },
    OpenWith {
        files: Vec<Entry>,
        mime: String,
        query: String,
        suited: Vec<String>,
        always: bool,
    },
    Unlock {
        volume: Volume,
        pass: String,
        error: Option<String>,
        busy: bool,
    },
    Shortcuts,
    Settings,
}

#[derive(Debug, Clone)]
pub enum DialogMessage {
    Close,
    Submit,
    Text(String),
    Template(Option<PathBuf>),
    Find(String),
    Replace(String),
    Pattern(String),
    Regex(bool),
    Case(Case),
    Answer(OnConflict),
    Format(Format),
    Mode(u32),
    Sums,
    Summed(PathBuf, Option<(String, String)>),
    Always(bool),
    Use(String),
    AskEmpty(Vec<TrashItem>),
}

fn field() -> Id {
    Id::new("dialog-field")
}

fn say(m: DialogMessage) -> Message {
    Message::Dialog(m)
}

impl Dialog {
    pub fn name(what: NameFor) -> Self {
        let text = match &what {
            NameFor::Folder | NameFor::Gather(_) => tr("Ny mapp", "New folder").into(),
            NameFor::File => tr("Ny fil.txt", "New file.txt").into(),
            NameFor::Rename(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        };
        Dialog::Name { what, text, error: None, template: None }
    }

    pub fn batch(paths: Vec<PathBuf>) -> Self {
        let rule = Rule::default();
        let plan = rename::plan(&paths, &rule);
        Dialog::Batch { paths, rule, plan }
    }

    pub fn compress(paths: Vec<PathBuf>) -> Self {
        let name = match &paths[..] {
            [one] => one.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
            _ => paths[0]
                .parent()
                .and_then(Path::file_name)
                .map_or_else(|| tr("Arkiv", "Archive").into(), |n| n.to_string_lossy().into_owned()),
        };
        Dialog::Compress { paths, name, format: Format::Zip }
    }

    /// Together with working out how much is in the folders.
    pub fn properties(entries: Vec<Entry>) -> (Self, Task) {
        let mode = entries[0].mode & 0o7777;
        let dirs: Vec<PathBuf> = entries.iter().filter(|e| e.is_dir()).map(|e| e.path.clone()).collect();
        let key = entries[0].path.clone();
        let weigh = if dirs.is_empty() || dirs.iter().any(|d| drives::is_slow(d)) {
            Task::none()
        } else {
            blocking(
                move || {
                    let stop = std::sync::atomic::AtomicBool::new(false);
                    dirs.iter().filter_map(|d| preview::folder_size(d, &stop)).reduce(|a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2))
                },
                move |w| Message::Weighed(key, w),
            )
        };
        (Dialog::Properties { entries, weight: None, mode, sums: None, error: None }, weigh)
    }

    pub fn open_with(all: &[apps::App], defaults: &apps::Defaults, files: Vec<Entry>) -> Self {
        let mime = stowfold_core::mime(&files[0].path, files[0].kind);
        let suited = apps::for_mime(all, defaults, &mime).into_iter().map(|a| a.id.clone()).collect();
        Dialog::OpenWith { files, mime, query: String::new(), suited, always: false }
    }

    pub fn unlock(volume: Volume) -> Self {
        Dialog::Unlock { volume, pass: String::new(), error: None, busy: false }
    }

    /// Puts the cursor where one wants to write.
    pub fn start(&self) -> Task {
        match self {
            Dialog::Name { text, what, .. } => {
                let select = match what {
                    // The name without its ending, which one rarely changes
                    NameFor::Rename(p) if p.is_dir() => text_input::select_all(field()),
                    NameFor::Rename(_) | NameFor::File if text[1..].contains('.') => text_input::select_until_last(field(), text, '.'),
                    _ => text_input::select_all(field()),
                };
                Task::batch([text_input::focus(field()), select])
            }
            Dialog::Compress { .. } => Task::batch([text_input::focus(field()), text_input::select_all(field())]),
            Dialog::Batch { .. } | Dialog::OpenWith { .. } | Dialog::Unlock { .. } => text_input::focus(field()),
            _ => Task::none(),
        }
    }

    pub fn weighed(&mut self, p: &Path, w: Option<(u64, usize, usize)>) {
        if let Dialog::Properties { entries, weight, .. } = self
            && entries[0].path == p
        {
            *weight = w;
        }
    }
}

fn matching<'a>(all: &'a [apps::App], suited: &[String], query: &str) -> Vec<&'a apps::App> {
    let q = query.to_lowercase();
    let mut v: Vec<_> = all.iter().filter(|a| a.visible && a.name.to_lowercase().contains(&q)).collect();
    v.sort_by_key(|a| (suited.iter().position(|s| *s == a.id).unwrap_or(usize::MAX), a.name.to_lowercase()));
    v
}

impl App {
    #[allow(clippy::too_many_lines)]
    pub fn dialog_update(&mut self, m: DialogMessage) -> Task {
        match &m {
            DialogMessage::Close => {
                self.overlay = None;
                return Task::none();
            }
            DialogMessage::AskEmpty(v) => {
                if v.is_empty() {
                    return self.say(tr("Papperskorgen är redan tom", "The trash is already empty"));
                }
                self.overlay = Some(Overlay::Dialog(Box::new(Dialog::Purge(v.clone(), true))));
                return Task::none();
            }
            DialogMessage::Submit => return self.submit(),
            _ => {}
        }
        let apps = self.apps.clone();
        let Some(Overlay::Dialog(d)) = &mut self.overlay else { return Task::none() };
        match (&mut **d, m) {
            (Dialog::Name { text, error, .. }, DialogMessage::Text(t)) => {
                *error = if t.is_empty() { None } else { ops::valid_name(&t).err() };
                *text = t;
            }
            (Dialog::Name { text, template, .. }, DialogMessage::Template(t)) => {
                if let Some(n) = t.as_ref().and_then(|t| t.file_name()) {
                    *text = n.to_string_lossy().into_owned();
                }
                *template = t;
            }
            (Dialog::Compress { name, .. }, DialogMessage::Text(t)) => *name = t,
            (Dialog::Compress { format, .. }, DialogMessage::Format(f)) => *format = f,
            (Dialog::Batch { paths, rule, plan }, m) => {
                match m {
                    DialogMessage::Find(t) => rule.find = t,
                    DialogMessage::Replace(t) => rule.replace = t,
                    DialogMessage::Pattern(t) => rule.template = t,
                    DialogMessage::Regex(r) => rule.regex = r,
                    DialogMessage::Case(c) => rule.case = c,
                    _ => {}
                }
                *plan = rename::plan(paths, rule);
            }
            (Dialog::Conflict { .. }, DialogMessage::Answer(policy)) => {
                if let Some(Overlay::Dialog(d)) = self.overlay.take()
                    && let Dialog::Conflict { sources, dest, moving, .. } = *d
                {
                    return self.transfer_now(sources, dest, moving, policy);
                }
            }
            (Dialog::Properties { entries, mode, error, .. }, DialogMessage::Mode(new)) => {
                use std::os::unix::fs::PermissionsExt;
                let r = entries.iter().try_for_each(|e| std::fs::set_permissions(&e.path, std::fs::Permissions::from_mode(new)));
                match r {
                    Ok(()) => (*mode, *error) = (new, None),
                    Err(e) => *error = Some(ops::explain(&e)),
                }
            }
            (Dialog::Properties { entries, sums, .. }, DialogMessage::Sums) => {
                *sums = Some(None);
                let p = entries[0].path.clone();
                return blocking(move || (sums::of(&p).ok(), p), |(s, p)| say(DialogMessage::Summed(p, s)));
            }
            (Dialog::Properties { entries, sums, .. }, DialogMessage::Summed(p, s)) if entries[0].path == p => *sums = s.map(Some),
            (Dialog::OpenWith { query, .. }, DialogMessage::Text(t)) => *query = t,
            (Dialog::OpenWith { always, .. }, DialogMessage::Always(a)) => *always = a,
            (Dialog::OpenWith { files, mime, always, .. }, DialogMessage::Use(id)) => {
                if let Some(a) = apps.iter().find(|a| a.id == id) {
                    let paths: Vec<_> = files.iter().map(|f| f.path.clone()).collect();
                    if *always {
                        apps::set_default(mime, a);
                        self.defaults = apps::Defaults::load();
                    }
                    self.overlay = None;
                    return self.open_with(a, &paths);
                }
            }
            (Dialog::Unlock { pass, .. }, DialogMessage::Text(t)) => *pass = t,
            _ => {}
        }
        Task::none()
    }

    /// Enter, or the button that stands out.
    fn submit(&mut self) -> Task {
        let dir = self.dir();
        let apps = self.apps.clone();
        let Some(Overlay::Dialog(d)) = &mut self.overlay else { return Task::none() };
        match &mut **d {
            Dialog::Name { what, text, error, template } => {
                if let Err(e) = ops::valid_name(text) {
                    *error = Some(e);
                    return Task::none();
                }
                let (what, name) = (what.clone(), text.clone());
                if let NameFor::Gather(paths) = what {
                    let Some(dir) = dir else { return Task::none() };
                    self.overlay = None;
                    let done =
                        tr(&format!("Samlade {} i {name}", items(paths.len())), &format!("Gathered {} in {name}", items(paths.len())))
                            .to_string();
                    return self.new_job(tr("Samlar filerna", "Gathering the files"), done, move |p| {
                        ops::gather(&paths, &dir, &name, p).unwrap_or_else(|e| Outcome { errors: vec![e], ..Outcome::default() })
                    });
                }
                let r = match (&what, &dir, template.take()) {
                    (NameFor::Rename(p), ..) => {
                        if p.file_name().is_some_and(|n| n == name.as_str()) {
                            self.overlay = None;
                            return Task::none();
                        }
                        ops::rename(p, &name)
                    }
                    (NameFor::Folder, Some(d), _) => ops::new_folder(d, &name),
                    (_, Some(d), None) => ops::new_file(d, &name),
                    (_, Some(d), Some(t)) => ops::from_template(&t, d, &name),
                    _ => return Task::none(),
                };
                match r {
                    // Said in the form, where the name can be changed
                    Err(e) => *error = Some(e),
                    Ok(o) => {
                        self.overlay = None;
                        let done = match what {
                            NameFor::Rename(_) => tr(&format!("Bytte namn till {name}"), &format!("Renamed to {name}")).to_string(),
                            _ => tr(&format!("Skapade {name}"), &format!("Created {name}")).to_string(),
                        };
                        return self.quick_job(done, Ok(o));
                    }
                }
            }
            Dialog::Batch { plan, .. } => {
                let Ok(plan) = plan else { return Task::none() };
                if plan.iter().any(|l| l.error.is_some()) {
                    return Task::none();
                }
                let v: Vec<_> = plan.iter().filter(|l| l.old != l.new).map(|l| (l.path.clone(), l.new.clone())).collect();
                self.overlay = None;
                if !v.is_empty() {
                    let n = items(v.len());
                    let r = ops::rename_all(&v);
                    return self.quick_job(tr(&format!("Bytte namn på {n}"), &format!("Renamed {n}")), r);
                }
            }
            Dialog::Conflict { .. } => return self.dialog_update(DialogMessage::Answer(OnConflict::KeepBoth)),
            Dialog::Trash(v) => {
                let v = std::mem::take(v);
                self.overlay = None;
                return self.trash(v);
            }
            Dialog::Delete(v) => {
                let v = std::mem::take(v);
                self.overlay = None;
                return self.delete_forever(v);
            }
            Dialog::Purge(v, _) => {
                let v = std::mem::take(v);
                self.overlay = None;
                return self.purge(v);
            }
            Dialog::Compress { paths, name, format } => {
                let full = format!("{name}{}", format.extension());
                if ops::valid_name(&full).is_err() {
                    return Task::none();
                }
                let (paths, format) = (std::mem::take(paths), *format);
                let at = dir.or_else(|| paths[0].parent().map(Path::to_path_buf)).unwrap_or_else(config::home);
                let to = ops::free_name(&at, &full);
                self.overlay = None;
                return self.new_job(
                    tr(&format!("Komprimerar till {full}"), &format!("Compressing to {full}")),
                    tr(&format!("Skapade {full}"), &format!("Created {full}")),
                    move |p| archive::create(&paths, &to, format, p).unwrap_or_else(|e| Outcome { errors: vec![e], ..Outcome::default() }),
                );
            }
            Dialog::OpenWith { suited, query, .. } => {
                if let Some(id) = matching(&apps, suited, query).first().map(|a| a.id.clone()) {
                    return self.dialog_update(DialogMessage::Use(id));
                }
            }
            Dialog::Unlock { volume, pass, error, busy } => {
                if *busy || pass.is_empty() {
                    return Task::none();
                }
                (*busy, *error) = (true, None);
                let (object, pass) = (volume.object.clone(), std::mem::take(pass));
                return cosmic::task::future(async move { cosmic::Action::App(Message::Mounted(udisks::unlock(object, pass).await)) });
            }
            Dialog::Properties { .. } | Dialog::Shortcuts | Dialog::Settings => self.overlay = None,
        }
        Task::none()
    }

    // ── How they look ───────────────────────────────────────────────────

    pub fn dialog_view<'a>(&'a self, d: &'a Dialog) -> Element<'a, Message> {
        let look = Look::now();
        let room = self.dialog_room();
        let (width, body): (f32, Element<'a, Message>) = match d {
            Dialog::Name { what, text, error, template } => (430.0, self.name_view(look, what, text, error.as_deref(), template.as_ref())),
            Dialog::Batch { rule, plan, .. } => (680.0, batch_view(look, rule, plan)),
            Dialog::Conflict { dest, moving, taken, .. } => (580.0, self.conflict_view(look, dest, *moving, taken)),
            Dialog::Trash(v) => (
                430.0,
                question(
                    look,
                    tr("Lägga i papperskorgen?", "Move to the trash?").into(),
                    named(v),
                    tr("Lägg i papperskorgen", "Move to trash"),
                    false,
                ),
            ),
            Dialog::Delete(v) => (
                430.0,
                question(
                    look,
                    tr("Radera för alltid?", "Delete forever?").into(),
                    format!("{} {}", named(v), tr("Det går inte att ångra.", "This cannot be undone.")),
                    tr("Radera", "Delete"),
                    true,
                ),
            ),
            Dialog::Purge(v, all) => (
                430.0,
                question(
                    look,
                    if *all { tr("Tömma papperskorgen?", "Empty the trash?") } else { tr("Radera för alltid?", "Delete forever?") }.into(),
                    format!(
                        "{} {}",
                        items(v.len()),
                        tr("raderas för alltid. Det går inte att ångra.", "will be deleted forever. This cannot be undone.")
                    ),
                    if *all { tr("Töm", "Empty") } else { tr("Radera", "Delete") },
                    true,
                ),
            ),
            Dialog::Compress { paths, name, format } => {
                let mut formats = row::with_capacity(4).spacing(2);
                for f in Format::ALL {
                    formats =
                        formats.push(choice(look, f.extension().trim_start_matches('.'), *format == f, say(DialogMessage::Format(f))));
                }
                let note = match format {
                    Format::Zip => tr("Öppnas överallt, även i Windows", "Opens everywhere, Windows included"),
                    Format::TarZst => tr("Snabbt och litet, för Linux", "Fast and small, for Linux"),
                    Format::TarGz => tr("Den klassiska för Linux", "The classic for Linux"),
                    Format::TarXz => tr("Minst, men tar längst tid", "Smallest, but takes the longest"),
                };
                let c = column::with_capacity(5)
                    .push(title(tr(&format!("Komprimera {}", items(paths.len())), &format!("Compress {}", items(paths.len()))).to_string()))
                    .push(input(tr("Namn", "Name"), name, DialogMessage::Text).id(field()))
                    .push(container(formats).padding(2).class(look.plate(look.hover, look.m)))
                    .push(small(note).class(cosmic::theme::Text::Color(look.dim)))
                    .push(buttons(look, tr("Skapa", "Create"), false, !name.is_empty()))
                    .spacing(14);
                (430.0, c.into())
            }
            Dialog::Properties { entries, weight, mode, sums, error } => {
                (470.0, self.properties_view(look, entries, *weight, *mode, sums.as_ref(), error.as_deref()))
            }
            Dialog::OpenWith { files, mime, query, suited, always } => {
                (460.0, self.open_with_view(look, files, mime, query, suited, *always))
            }
            Dialog::Unlock { volume, pass, error, busy } => {
                let mut c = column::with_capacity(5)
                    .push(title(tr(&format!("Lås upp {}", volume.label), &format!("Unlock {}", volume.label)).to_string()))
                    .push(
                        text::body(tr("Enheten är krypterad. Skriv dess lösenord.", "The device is encrypted. Enter its passphrase."))
                            .class(cosmic::theme::Text::Color(look.dim)),
                    )
                    .push(
                        text_input::secure_input(tr("Lösenord", "Passphrase"), pass, None, true)
                            .id(field())
                            .on_input(|s| say(DialogMessage::Text(s)))
                            .on_submit(|_| say(DialogMessage::Submit)),
                    )
                    .spacing(14);
                if let Some(e) = error {
                    c = c.push(small(e.as_str()).class(cosmic::theme::Text::Color(look.danger)));
                }
                let label = if *busy { tr("Låser upp…", "Unlocking…") } else { tr("Lås upp", "Unlock") };
                (430.0, c.push(buttons(look, label, false, !*busy)).into())
            }
            Dialog::Shortcuts => (760.0, shortcuts_view(look, room - 190.0, |c| self.has(c))),
            Dialog::Settings => (520.0, self.settings_view(look, room - 156.0)),
        };
        let card = container(body).padding(24).max_width(width).max_height(room).class(look.floating(look.l));
        // A press on the card itself must not reach what is behind
        container(cosmic::iced::widget::opaque(card)).center(Length::Fill).padding(16).into()
    }

    fn name_view<'a>(
        &'a self,
        look: Look,
        what: &'a NameFor,
        text: &'a str,
        error: Option<&'a str>,
        template: Option<&'a PathBuf>,
    ) -> Element<'a, Message> {
        let (head, ok) = match what {
            NameFor::Folder => (tr("Ny mapp", "New folder").to_string(), tr("Skapa", "Create")),
            NameFor::File => (tr("Ny fil", "New file").to_string(), tr("Skapa", "Create")),
            NameFor::Rename(_) => (tr("Byt namn", "Rename").to_string(), tr("Byt namn", "Rename")),
            NameFor::Gather(v) => {
                let n = items(v.len());
                (tr(&format!("Samla {n} i ny mapp"), &format!("Gather {n} in a new folder")).to_string(), tr("Samla", "Gather"))
            }
        };
        let mut c =
            column::with_capacity(5).push(title(head)).push(input(tr("Namn", "Name"), text, DialogMessage::Text).id(field())).spacing(14);
        if matches!(what, NameFor::File) {
            let all = stowfold_core::places::templates();
            if !all.is_empty() {
                let mut r = widget::flex_row(
                    std::iter::once(
                        choice(look, tr("Tom fil", "Empty file"), template.is_none(), say(DialogMessage::Template(None))).into(),
                    )
                    .chain(all.into_iter().map(|t| {
                        let on = template == Some(&t);
                        let name = t.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                        choice(look, name, on, say(DialogMessage::Template(Some(t)))).into()
                    }))
                    .collect(),
                );
                r = r.spacing(4);
                c = c.push(r);
            }
        }
        if let Some(e) = error {
            c = c.push(small(e).class(cosmic::theme::Text::Color(look.danger)));
        }
        c.push(buttons(look, ok, false, !text.is_empty() && error.is_none())).into()
    }

    fn conflict_view<'a>(&'a self, look: Look, dest: &'a Path, moving: bool, taken: &'a [PathBuf]) -> Element<'a, Message> {
        let n = taken.len();
        let to = Location::Dir(dest.into()).title();
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let head = if let [one] = taken {
            tr(&format!("{} finns redan i {to}", name(one)), &format!("{} already exists in {to}", name(one))).to_string()
        } else {
            tr(&format!("{n} namn finns redan i {to}"), &format!("{n} names already exist in {to}")).to_string()
        };
        let mut c = column::with_capacity(6).push(title(head)).spacing(14);
        if let [one] = taken {
            // The two side by side, to see which one is which
            let there = dest.join(one.file_name().unwrap_or_default());
            let card = |p: &Path, words: &'static str| {
                let e = Entry::read(p).ok();
                let more =
                    e.as_ref().map(|e| format!("{} · {}", e.detail(), e.modified.map(full_time).unwrap_or_default())).unwrap_or_default();
                let icon = e.map(|e| self.entry_icon(&e, 64.0, false)).unwrap_or_else(|| gap(64.0, 64.0));
                container(
                    column::with_capacity(3)
                        .push(icon)
                        .push(text::body(words).font(cosmic::font::semibold()))
                        .push(text::caption(more).class(cosmic::theme::Text::Color(look.dim)).align_x(Horizontal::Center))
                        .spacing(6)
                        .align_x(Horizontal::Center),
                )
                .center_x(Length::Fill)
                .padding(14)
                .class(look.plate(look.hover, look.m))
            };
            c = c.push(
                row::with_capacity(2)
                    .push(card(&there, tr("Den som finns", "The one there")))
                    .push(card(one, tr("Den nya", "The new one")))
                    .spacing(10),
            );
        } else {
            let mut list = column::with_capacity(6).spacing(2);
            for p in taken.iter().take(5) {
                list = list.push(line(name(p)).class(cosmic::theme::Text::Color(look.dim)));
            }
            if n > 5 {
                list = list.push(
                    small(tr(&format!("och {} till", n - 5), &format!("and {} more", n - 5)).to_string())
                        .class(cosmic::theme::Text::Color(look.faint)),
                );
            }
            c = c.push(container(list).padding(12).width(Length::Fill).class(look.plate(look.hover, look.m)));
        }
        c = c.push(
            small(tr("Det som ersätts hamnar i papperskorgen.", "What is replaced goes to the trash."))
                .class(cosmic::theme::Text::Color(look.dim)),
        );
        let other =
            if moving { tr("Flytta bara de andra", "Only move the others") } else { tr("Kopiera bara de andra", "Only copy the others") };
        let r = row::with_capacity(5)
            .push(plain(look, tr("Avbryt", "Cancel"), say(DialogMessage::Close)))
            .push(widget::space().width(Length::Fill));
        let r = if n > 1 { r.push(plain(look, other, say(DialogMessage::Answer(OnConflict::Skip)))) } else { r };
        c.push(
            r.push(plain(look, tr("Ersätt", "Replace"), say(DialogMessage::Answer(OnConflict::Replace))))
                .push(strong(look, tr("Behåll båda", "Keep both"), false, Some(say(DialogMessage::Answer(OnConflict::KeepBoth)))))
                .spacing(8),
        )
        .into()
    }

    #[allow(clippy::too_many_lines)]
    /// What the window leaves for a dialog; the lists in the taller ones
    /// give way.
    fn dialog_room(&self) -> f32 {
        (self.content.get().height - 40.0).max(260.0)
    }

    fn properties_view<'a>(
        &'a self,
        look: Look,
        entries: &'a [Entry],
        weight: Option<(u64, usize, usize)>,
        mode: u32,
        sums: Option<&'a Option<(String, String)>>,
        error: Option<&'a str>,
    ) -> Element<'a, Message> {
        let first = &entries[0];
        let one = entries.len() == 1;
        let head = row::with_capacity(2)
            .push(self.entry_icon(first, 72.0, false))
            .push(
                column::with_capacity(2)
                    .push(text::title4(if one { first.name.clone() } else { items(entries.len()) }).wrapping(Wrapping::WordOrGlyph))
                    .push(
                        text::body(if one {
                            first.kind.label().to_string()
                        } else {
                            named(&entries.iter().map(|e| e.path.clone()).collect::<Vec<_>>())
                        })
                        .class(cosmic::theme::Text::Color(look.dim)),
                    )
                    .spacing(3)
                    .width(Length::Fill),
            )
            .spacing(18)
            .align_y(Vertical::Center);
        let mut facts: Vec<(&'static str, String)> = vec![];
        let files: u64 = entries.iter().filter(|e| !e.is_dir()).map(|e| e.size).sum();
        let has_dirs = entries.iter().any(Entry::is_dir);
        let size = match (has_dirs, weight) {
            (false, _) => format!("{} ({files} byte)", human_size(files)),
            (true, Some((b, f, d))) => preview::folder_size_text((b + files, f, d)),
            (true, None) => "…".into(),
        };
        facts.push((tr("Storlek", "Size"), size));
        facts.push((tr("Plats", "Location"), first.path.parent().map(tilde).unwrap_or_default()));
        if one {
            if let Some(t) = first.modified {
                facts.push((tr("Ändrad", "Modified"), full_time(t)));
            }
            facts.push((tr("Format", "Format"), stowfold_core::mime(&first.path, first.kind)));
            if first.symlink
                && let Ok(t) = std::fs::read_link(&first.path)
            {
                facts.push((tr("Länk till", "Link to"), t.display().to_string()));
            }
            facts.push((tr("Ägare", "Owner"), preview::owner(&first.path)));
        }
        let mut c = column::with_capacity(12).push(head).push(facts_view(look, facts)).spacing(16);
        let mut perms = column::with_capacity(4).spacing(6);
        for (who, shift) in [(tr("Ägaren", "Owner"), 6), (tr("Gruppen", "Group"), 3), (tr("Andra", "Others"), 0)] {
            let bit = |label: &'static str, b: u32| {
                let bit = b << shift;
                let on = mode & bit != 0;
                choice(look, label, on, say(DialogMessage::Mode(mode ^ bit)))
            };
            perms = perms.push(
                row::with_capacity(4)
                    .push(text::body(who).width(110.0).class(cosmic::theme::Text::Color(look.dim)))
                    .push(bit(tr("Läsa", "Read"), 4))
                    .push(bit(tr("Skriva", "Write"), 2))
                    .push(bit(if has_dirs { tr("Gå in", "Enter") } else { tr("Köra", "Execute") }, 1))
                    .spacing(6)
                    .align_y(Vertical::Center),
            );
        }
        perms = perms.push(
            small(format!("{} · {mode:o}", stowfold_core::entry::permissions(mode)))
                .font(cosmic::font::mono())
                .class(cosmic::theme::Text::Color(look.faint)),
        );
        c = c.push(perms);
        if let Some(e) = error {
            c = c.push(small(e).class(cosmic::theme::Text::Color(look.danger)));
        }
        if one && !first.is_dir() {
            c = match sums {
                None => c.push(row::with_capacity(1).push(plain(
                    look,
                    tr("Räkna ut kontrollsummor", "Work out checksums"),
                    say(DialogMessage::Sums),
                ))),
                Some(None) => c.push(small(tr("Räknar…", "Working…")).class(cosmic::theme::Text::Color(look.dim))),
                Some(Some((md5, sha))) => c.push(
                    column::with_capacity(2)
                        .push(widget::selectable_text(format!("MD5  {md5}")).size(11.0).font(cosmic::font::mono()))
                        .push(
                            widget::selectable_text(format!("SHA-256  {sha}"))
                                .size(11.0)
                                .font(cosmic::font::mono())
                                .wrapping(Wrapping::Glyph),
                        )
                        .spacing(4),
                ),
            };
        }
        let done = row::with_capacity(2).push(widget::space().width(Length::Fill)).push(strong(
            look,
            tr("Klar", "Done"),
            false,
            Some(say(DialogMessage::Close)),
        ));
        column::with_capacity(2)
            .push(container(scroll(container(c).padding([0, 14, 0, 0])).height(Length::Shrink)).max_height(self.dialog_room() - 106.0))
            .push(done)
            .spacing(16)
            .into()
    }

    fn open_with_view<'a>(
        &'a self,
        look: Look,
        files: &'a [Entry],
        mime: &'a str,
        query: &'a str,
        suited: &'a [String],
        always: bool,
    ) -> Element<'a, Message> {
        let what = if files.len() == 1 { files[0].name.clone() } else { items(files.len()) };
        let head = tr(&format!("Öppna {what} med"), &format!("Open {what} with")).to_string();
        let mut list = column::with_capacity(16).spacing(1);
        let found = matching(&self.apps, suited, query);
        for a in found.iter().take(60) {
            let good = suited.contains(&a.id);
            let r = row::with_capacity(3)
                .push(app_icon(&a.icon, 28))
                .push(line(a.name.clone()).width(Length::Fill))
                .push(
                    small(if good { tr("passar", "suitable") } else { "" })
                        .class(cosmic::theme::Text::Color(look.faint))
                        .width(Length::Shrink),
                )
                .spacing(12)
                .align_y(Vertical::Center);
            list = list.push(
                button::custom(r)
                    .width(Length::Fill)
                    .padding([6, 10])
                    .class(look.flat(false, look.m))
                    .on_press(say(DialogMessage::Use(a.id.clone()))),
            );
        }
        if found.is_empty() {
            list = list.push(
                container(text::body(tr("Inget program hittades", "No program found")).class(cosmic::theme::Text::Color(look.dim)))
                    .padding(12),
            );
        }
        column::with_capacity(5)
            .push(title(head))
            .push(input(tr("Sök program", "Search programs"), query, DialogMessage::Text).id(field()))
            .push(scroll(list).height(300.0))
            .push(
                row::with_capacity(2)
                    .push(text::body(tr(&format!("Alltid för {mime}"), &format!("Always for {mime}")).to_string()).width(Length::Fill))
                    .push(toggler(always).on_toggle(|b| say(DialogMessage::Always(b))))
                    .align_y(Vertical::Center),
            )
            .push(row::with_capacity(2).push(widget::space().width(Length::Fill)).push(plain(
                look,
                tr("Avbryt", "Cancel"),
                say(DialogMessage::Close),
            )))
            .spacing(14)
            .into()
    }

    fn settings_view(&self, look: Look, room: f32) -> Element<'_, Message> {
        let c = &self.config;
        let set = |head: &'static str, more: &'static str, on: bool, s: fn(bool) -> Setting| {
            row::with_capacity(2)
                .push(
                    column::with_capacity(2)
                        .push(text::body(head))
                        .push(text::caption(more).class(cosmic::theme::Text::Color(look.dim)))
                        .width(Length::Fill),
                )
                .push(toggler(on).on_toggle(move |b| Message::Settings(s(b))))
                .spacing(20)
                .align_y(Vertical::Center)
        };
        let v = column::with_capacity(8)
            .push(set(
                tr("Öppna med ett klick", "Open with a single click"),
                tr("I stället för dubbelklick", "Instead of a double click"),
                c.single_click,
                Setting::SingleClick,
            ))
            .push(set(
                tr("Mappar först", "Folders first"),
                tr("Före filerna när mappen sorteras", "Before the files when sorting"),
                c.sort.folders_first,
                Setting::FoldersFirst,
            ))
            .push(set(
                tr("Visa dolda filer", "Show hidden files"),
                tr("De som börjar med en punkt", "Those that begin with a dot"),
                c.show_hidden,
                Setting::Hidden,
            ))
            .push(set(
                tr("Miniatyrer", "Thumbnails"),
                tr("Bilder av foton, filmer, musik och pdf-filer", "Pictures of photos, films, music and PDF files"),
                c.thumbnails,
                Setting::Thumbnails,
            ))
            .push(set("Git", tr("Märk ändrade filer och visa grenen", "Mark changed files and show the branch"), c.git, Setting::Git))
            .push(set(
                tr("Fråga före papperskorgen", "Ask before the trash"),
                tr("Utan frågan går det ändå att ångra", "Without asking it can still be undone"),
                c.confirm_trash,
                Setting::ConfirmTrash,
            ))
            .push(
                small(tr("Färger och hörn följer skrivbordets utseende.", "Colours and corners follow the desktop's appearance."))
                    .class(cosmic::theme::Text::Color(look.faint)),
            )
            .spacing(16);
        column::with_capacity(3)
            .push(title(tr("Inställningar", "Settings").to_string()))
            .push(container(scroll(container(v).padding([0, 14, 0, 0])).height(Length::Shrink)).max_height(room))
            .push(row::with_capacity(2).push(widget::space().width(Length::Fill)).push(strong(
                look,
                tr("Klar", "Done"),
                false,
                Some(say(DialogMessage::Close)),
            )))
            .spacing(20)
            .into()
    }
}

/// ”brev.txt”, or how many.
fn named(v: &[PathBuf]) -> String {
    match v {
        [one] => format!("”{}”.", one.file_name().unwrap_or_default().to_string_lossy()),
        _ => format!("{}.", items(v.len())),
    }
}

fn title<'a>(s: String) -> Element<'a, Message> {
    text::title4(s).wrapping(Wrapping::WordOrGlyph).into()
}

fn input<'a>(hint: &'a str, value: &'a str, on: fn(String) -> DialogMessage) -> text_input::TextInput<'a, Message> {
    text_input::text_input(hint, value).on_input(move |s| say(on(s))).on_submit(|_| say(DialogMessage::Submit)).width(Length::Fill)
}

pub fn plain<'a>(look: Look, label: &'a str, m: Message) -> Element<'a, Message> {
    button::custom(line(label).width(Length::Shrink))
        .padding([9, 16])
        .class(look.colored(look.hover, look.press, look.press, look.text, look.m))
        .on_press(m)
        .into()
}

pub fn strong<'a>(look: Look, label: &'a str, danger: bool, m: Option<Message>) -> Element<'a, Message> {
    let (c, ink) = if danger { (Color::from_rgb8(0xC8, 0x32, 0x3C), Color::WHITE) } else { (look.accent, look.on_accent) };
    button::custom(line(label).width(Length::Shrink).font(cosmic::font::semibold()))
        .padding([9, 18])
        .class(look.colored(c, mix(c, look.text, 0.15), mix(c, look.text, 0.25), ink, look.m))
        .on_press_maybe(m)
        .into()
}

/// One of several, or something that is on or off.
pub fn choice<'a>(look: Look, label: impl Into<std::borrow::Cow<'a, str>> + 'a, on: bool, m: Message) -> button::Button<'a, Message> {
    button::custom(line(label).width(Length::Shrink)).padding([6, 13]).class(look.flat(on, look.s)).on_press(m)
}

fn buttons<'a>(look: Look, ok: &'a str, danger: bool, can: bool) -> Element<'a, Message> {
    row::with_capacity(3)
        .push(widget::space().width(Length::Fill))
        .push(plain(look, tr("Avbryt", "Cancel"), say(DialogMessage::Close)))
        .push(strong(look, ok, danger, can.then(|| say(DialogMessage::Submit))))
        .spacing(8)
        .into()
}

fn question<'a>(look: Look, head: String, body: String, ok: &'a str, danger: bool) -> Element<'a, Message> {
    column::with_capacity(3)
        .push(title(head))
        .push(text::body(body).class(cosmic::theme::Text::Color(look.dim)))
        .push(gap(1.0, 4.0))
        .push(buttons(look, ok, danger, true))
        .spacing(12)
        .into()
}

/// What is known about a file, in two columns.
pub fn facts_view<'a>(look: Look, facts: Vec<(&'static str, String)>) -> Element<'a, Message> {
    let mut c = column::with_capacity(facts.len()).spacing(7);
    for (k, v) in facts.into_iter().filter(|f| !f.1.is_empty()) {
        c = c.push(
            row::with_capacity(2)
                .push(text::caption(k).size(12.5).width(92.0).class(cosmic::theme::Text::Color(look.dim)))
                .push(text::caption(v).size(12.5).width(Length::Fill).wrapping(Wrapping::WordOrGlyph))
                .spacing(10),
        );
    }
    c.into()
}

fn batch_view<'a>(look: Look, rule: &'a Rule, plan: &'a Result<Vec<Line>, String>) -> Element<'a, Message> {
    let label = |s: &'static str| text::body(s).width(96.0).class(cosmic::theme::Text::Color(look.dim));
    let mut cases = row::with_capacity(4).spacing(2);
    for (c, s) in [
        (Case::Keep, tr("Som det är", "As it is")),
        (Case::Lower, tr("gemener", "lower")),
        (Case::Upper, tr("VERSALER", "UPPER")),
        (Case::Title, tr("Stor Först", "Title Case")),
    ] {
        cases = cases.push(choice(look, s, rule.case == c, say(DialogMessage::Case(c))));
    }
    let form = column::with_capacity(4)
        .push(
            row::with_capacity(4)
                .push(label(tr("Byt ut", "Replace")))
                .push(input(tr("det här", "this"), &rule.find, DialogMessage::Find).id(field()))
                .push(text::body(tr("mot", "with")).class(cosmic::theme::Text::Color(look.dim)))
                .push(input(tr("det här", "this"), &rule.replace, DialogMessage::Replace))
                .spacing(10)
                .align_y(Vertical::Center),
        )
        .push(
            row::with_capacity(2)
                .push(label(tr("Mönster", "Pattern")))
                .push(input("{namn}", &rule.template, DialogMessage::Pattern))
                .spacing(10)
                .align_y(Vertical::Center),
        )
        .push(
            row::with_capacity(2)
                .push(label(""))
                .push(
                    small(tr(
                        "{namn} det gamla namnet · {nn} löpnummer · {datum} när den ändrades",
                        "{name} the old name · {nn} a number · {date} when it was changed",
                    ))
                    .class(cosmic::theme::Text::Color(look.faint)),
                )
                .spacing(10),
        )
        .push(
            row::with_capacity(4)
                .push(label(tr("Bokstäver", "Letters")))
                .push(container(cases).padding(2).class(look.plate(look.hover, look.m)))
                .push(widget::space().width(Length::Fill))
                .push(choice(look, tr("Reguljärt uttryck", "Regular expression"), rule.regex, say(DialogMessage::Regex(!rule.regex))))
                .spacing(10)
                .align_y(Vertical::Center),
        )
        .spacing(10);
    let mut can = false;
    let list: Element<'a, Message> = match plan {
        Err(e) => container(text::body(e.as_str()).class(cosmic::theme::Text::Color(look.danger))).padding(14).into(),
        Ok(lines) => {
            can = lines.iter().any(|l| l.old != l.new) && lines.iter().all(|l| l.error.is_none());
            let mut c = column::with_capacity(lines.len().min(200)).spacing(1);
            for l in lines.iter().take(200) {
                let same = l.old == l.new;
                let ink = if l.error.is_some() {
                    look.danger
                } else if same {
                    look.faint
                } else {
                    look.text
                };
                let new = l.error.as_deref().map_or_else(|| l.new.clone(), |e| format!("{} – {e}", l.new));
                c = c.push(
                    row::with_capacity(3)
                        .push(line(l.old.as_str()).width(Length::FillPortion(1)).class(cosmic::theme::Text::Color(look.dim)))
                        .push(crate::view::tinted("go-next-symbolic", 11, look.faint))
                        .push(line(new).width(Length::FillPortion(1)).class(cosmic::theme::Text::Color(ink)))
                        .spacing(12)
                        .padding([5, 14])
                        .align_y(Vertical::Center),
                );
            }
            scroll(c).into()
        }
    };
    let head = plan.as_ref().map_or(0, Vec::len);
    column::with_capacity(4)
        .push(title(tr(&format!("Byt namn på {}", items(head)), &format!("Rename {}", items(head))).to_string()))
        .push(form)
        .push(container(list).height(230.0).width(Length::Fill).padding([8, 0]).class(look.plate(look.hover, look.m)))
        .push(buttons(look, tr("Byt namn", "Rename"), false, can))
        .spacing(16)
        .into()
}

fn shortcuts_view<'a>(look: Look, room: f32, has: impl Fn(Cmd) -> bool) -> Element<'a, Message> {
    let all: Vec<Cmd> = Cmd::ALL.into_iter().chain([Cmd::Shortcuts]).filter(|c| !c.keys().is_empty() && has(*c)).collect();
    let half = all.len().div_ceil(2);
    let part = |v: &[Cmd]| {
        let mut c = column::with_capacity(v.len()).spacing(5).width(Length::Fill);
        for k in v {
            c = c.push(
                row::with_capacity(3)
                    .push(art::icon(k.icon(), 14))
                    .push(line(k.label()).width(Length::Fill))
                    .push(container(small(k.keys()).width(Length::Shrink)).padding([2, 8]).class(look.plate(look.press, look.s)))
                    .spacing(10)
                    .align_y(Vertical::Center),
            );
        }
        c
    };
    let more = tr(
        "Skriv i en mapp för att filtrera den. Ctrl och hjulet ändrar storleken på ikonerna.",
        "Type in a folder to filter it. Ctrl and the wheel change the size of the icons.",
    );
    column::with_capacity(4)
        .push(title(Cmd::Shortcuts.label().to_string()))
        .push(
            container(
                scroll(row::with_capacity(2).push(part(&all[..half])).push(part(&all[half..])).spacing(32).padding([0, 14, 0, 0]))
                    .height(Length::Shrink),
            )
            .max_height(room),
        )
        .push(small(more).class(cosmic::theme::Text::Color(look.dim)))
        .push(row::with_capacity(2).push(widget::space().width(Length::Fill)).push(strong(
            look,
            tr("Klar", "Done"),
            false,
            Some(say(DialogMessage::Close)),
        )))
        .spacing(16)
        .into()
}

/// The dots and names of a file's tags.
pub fn tags_view<'a>(look: Look, e: &Entry) -> Option<Element<'a, Message>> {
    if e.tags.is_empty() {
        return None;
    }
    let mut r = row::with_capacity(e.tags.len()).spacing(6);
    for t in &e.tags {
        let c = crate::style::rgb(tags::color(t));
        r = r.push(
            container(
                row::with_capacity(2)
                    .push(dot(c, 8.0))
                    .push(small(tags::label(t).to_string()).width(Length::Shrink))
                    .spacing(6)
                    .align_y(Vertical::Center),
            )
            .padding([3, 10])
            .class(look.plate(crate::style::alpha(c, 0.16), 11.0)),
        );
    }
    Some(r.into())
}
