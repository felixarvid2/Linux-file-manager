//! The agent beside the files: a conversation about what is seen, and its
//! suggestions, which are only done when the user says so.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use cosmic::Element;
use cosmic::iced::advanced::text::Wrapping;
use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::widget::scrollable::{Direction, Scrollbar};
use cosmic::iced::{Background, Border, Color, Length, Subscription};
use cosmic::widget::{self, Id, button, column, container, markdown, row, text, text_input};
use stowfold_core::agent::Setup;
use stowfold_core::ask::{self, Given, Seen};
use stowfold_core::plan::{self, Plan, Step};
use stowfold_core::{Entry, agent, config, items, sv, tags, tr};
use tokio::sync::mpsc::UnboundedSender;

use crate::acp::{self, Command, Event, Permission};
use crate::app::{App, Message, Task, blocking};
use crate::art;
use crate::cmd::Cmd;
use crate::palette::tilde;
use crate::style::{Look, alpha, gap, icon_button, line, mix, rgb, scroll, small};
use crate::tab::Location;
use crate::view::{NARROW, dot, tinted};

#[derive(Debug, Clone)]
pub enum AgentMessage {
    Close,
    Input(String),
    Submit,
    Ask(String),
    /// What goes with a question, by its number, has been made ready.
    Prepared(u64, Box<Result<Given, String>>),
    Event(u64, Event),
    Stop,
    New,
    Answer(bool),
    WithNames(bool),
    WithTexts(bool),
    Choose(usize, usize, bool),
    Do(usize),
    Leave(usize),
    Copy(String),
    Link(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Status {
    /// No connection; the next question makes one.
    #[default]
    Off,
    Connecting,
    Ready,
    Working,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Fate {
    Open,
    Done,
    Left,
}

enum Said {
    /// And what went with it.
    You(String, String),
    Agent {
        all: String,
        shown: usize,
        page: markdown::Content,
    },
    Tool(String, bool),
    Note(String),
    Problem(String),
    Plan(Plan, Fate),
}

pub struct Agent {
    /// This computer has it.
    pub here: bool,
    pub open: bool,
    setup: Result<Setup, String>,
    status: Status,
    /// Which connection; events from older ones are late.
    turn: u64,
    commands: Option<UnboundedSender<Command>>,
    said: Vec<Said>,
    tools: HashMap<String, usize>,
    permission: Option<Permission>,
    input: String,
    names: bool,
    texts: bool,
    /// Asked, and what was seen then, once it has been read.
    asked: Option<(String, Option<Given>)>,
    /// How many there have been: what was read for one that was stopped must
    /// not go with the next.
    asks: u64,
    /// What the agent was last told of, and what its answer is about.
    told: Option<String>,
    given: Given,
    /// It has been given the rules.
    knows: bool,
    /// Opened, and nothing written yet.
    opened: Option<Instant>,
}

impl Agent {
    pub fn new() -> Self {
        Self {
            here: agent::installed(),
            open: false,
            setup: Setup::load(),
            status: Status::Off,
            turn: 0,
            commands: None,
            said: vec![],
            tools: HashMap::new(),
            permission: None,
            input: String::new(),
            names: true,
            texts: true,
            asked: None,
            asks: 0,
            told: None,
            given: Given::default(),
            knows: false,
            opened: None,
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        match &self.setup {
            Ok(s) if self.status != Status::Off => {
                acp::connect(self.turn, s.url.clone()).map(|(turn, e)| Message::Agent(AgentMessage::Event(turn, e)))
            }
            _ => Subscription::none(),
        }
    }

    fn send(&self, c: Command) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(c);
        }
    }

    /// Just opened: what is written is meant for the field, which may not have
    /// got the focus yet on a busy computer.
    pub fn about_to_write(&self) -> bool {
        self.open && self.opened.is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }

    /// Written before the field had got the focus.
    pub fn type_on(&mut self, s: &str) -> Task {
        self.input.push_str(s);
        Task::batch([text_input::focus(input_id()), text_input::move_cursor_to_end(input_id())])
    }

    pub fn busy(&self) -> bool {
        self.asked.is_some() || self.status == Status::Working
    }

    /// Whether question number `ask` is still to be sent.
    fn awaits(&self, ask: u64) -> bool {
        self.asks == ask && self.asked.is_some()
    }

    fn off(&mut self) {
        (self.status, self.commands, self.permission, self.asked) = (Status::Off, None, None, None);
        (self.told, self.knows) = (None, false);
        self.turn += 1;
    }

    /// Asks when there is both a connection and something ready to be sent.
    fn try_ask(&mut self, folders: &str) {
        if self.status != Status::Ready || !matches!(self.asked, Some((_, Some(_)))) {
            return;
        }
        let Some((asked, Some(given))) = self.asked.take() else { return };
        let news = (self.told.as_ref() != Some(&given.about)).then_some(given.about.as_str());
        self.send(Command::Prompt(ask::question(&asked, news, !self.knows, folders)));
        self.told = Some(given.about.clone());
        self.given = given;
        self.knows = true;
        self.status = Status::Working;
    }

    fn write(&mut self, t: &str) {
        if !matches!(self.said.last(), Some(Said::Agent { .. })) {
            self.said.push(Said::Agent { all: String::new(), shown: 0, page: markdown::Content::new() });
        }
        if let Some(Said::Agent { all, shown, page }) = self.said.last_mut() {
            all.push_str(t);
            let now = plan::readable(all);
            if now.len() > *shown {
                page.push_str(&now[*shown..]);
                *shown = now.len();
            }
        }
    }

    /// The suggestion in the answer that just ended.
    fn suggestion(&self) -> Option<Result<Plan, String>> {
        let mut after = self.said.iter().rev().take_while(|s| !matches!(s, Said::You(..)));
        after.find_map(|s| match s {
            Said::Agent { all, .. } => plan::find(all).map(|p| Plan::read(p, &self.given)),
            _ => None,
        })
    }
}

fn say(m: AgentMessage) -> Message {
    Message::Agent(m)
}

fn input_id() -> Id {
    Id::new("agent")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { one.into() } else { many.replace("{}", &n.to_string()) }
}

/// What went with a question, as it turned out.
fn went(g: &Given) -> String {
    let mut with = vec![];
    if !g.names.is_empty() {
        with.push(plural(g.names.len(), tr("1 namn", "1 name"), tr("{} namn", "{} names")));
    }
    if g.texts > 0 {
        with.push(plural(g.texts, tr("texten i 1 fil", "the text of 1 file"), tr("texten i {} filer", "the text of {} files")));
    }
    let mut s = if with.is_empty() { String::new() } else { format!("{} {}", tr("med", "with"), with.join(tr(" och ", " and "))) };
    if g.kept > 0 {
        s.push_str(if s.is_empty() { "" } else { ", " });
        s.push_str(&plural(g.kept, tr("1 undantogs", "1 kept back"), tr("{} undantogs", "{} kept back")));
    }
    s
}

impl App {
    /// What a question would be about now.
    fn seen_by_agent(&self) -> Seen {
        let tab = self.tab();
        let root = match &tab.location {
            Location::Dir(d) => d.clone(),
            Location::Search { root, .. } => root.clone(),
            Location::Recent | Location::Tag(_) => config::home(),
            Location::Home | Location::Trash => return Seen { root: config::home(), ..Seen::default() },
        };
        Seen { root, title: tab.location.title(), entries: tab.shown.clone(), chosen: tab.selected_paths() }
    }

    /// How many names would be sent, and how many files with their text.
    fn would_send(&self) -> (usize, usize) {
        let tab = self.tab();
        if matches!(tab.location, Location::Home | Location::Trash) {
            return (0, 0);
        }
        let shown = |e: &&Entry| self.agent.setup.as_ref().is_ok_and(|s| !s.hides(&e.path));
        let chosen = tab.selection();
        if chosen.is_empty() {
            return (tab.shown.iter().filter(shown).take(ask::MAX_NAMES).count(), 0);
        }
        let chosen: Vec<_> = chosen.into_iter().filter(shown).take(ask::MAX_NAMES).collect();
        (chosen.len(), chosen.iter().filter(|e| ask::has_text(e)).count().min(ask::MAX_TEXTS))
    }

    /// In a narrow window it is shown in place of the files.
    pub fn agent_covers(&self) -> bool {
        let width = self.content.get().width;
        self.agent.open && width > 0.0 && width < NARROW
    }

    /// Opens the agent, goes to its field, or closes it.
    pub fn toggle_agent(&mut self) -> Task {
        if !self.agent.here {
            return Task::none();
        }
        self.agent.open = !self.agent.open;
        if !self.agent.open {
            return Task::none();
        }
        self.agent.opened = Some(Instant::now());
        if self.agent.status == Status::Off {
            self.agent.setup = Setup::load();
        }
        text_input::focus(input_id())
    }

    fn ask_agent(&mut self, question: String) -> Task {
        let question = question.trim().to_string();
        if question.is_empty() || self.agent.busy() || !self.agent.here {
            return Task::none();
        }
        let (names, texts) = self.would_send();
        let was_open = std::mem::replace(&mut self.agent.open, true);
        let a = &mut self.agent;
        // The answer may be to come from somewhere else since it was last seen
        let before = a.setup.as_ref().ok().and_then(|s| s.provider.clone());
        a.setup = Setup::load();
        let setup = match &a.setup {
            Ok(s) => s.clone(),
            Err(e) => {
                let e = e.clone();
                a.said.push(Said::Problem(e));
                return Task::none();
            }
        };
        if setup.provider != before && was_open {
            a.off();
            a.input = question;
            a.said.push(Said::Note(who_note(&setup)));
            return Task::none();
        }
        a.input.clear();
        for s in &mut a.said {
            if let Said::Plan(_, f) = s
                && *f == Fate::Open
            {
                *f = Fate::Left;
            }
        }
        let (with_names, with_texts) = (a.names && names > 0, a.names && a.texts && texts > 0);
        a.said.push(Said::You(question.clone(), String::new()));
        a.asked = Some((question, None));
        if a.status == Status::Off {
            a.turn += 1;
            a.status = Status::Connecting;
        }
        a.asks += 1;
        let ask = a.asks;
        let seen = if with_names { self.seen_by_agent() } else { Seen { root: config::home(), ..Seen::default() } };
        blocking(move || ask::prepare(&seen, with_texts, &setup), move |g| say(AgentMessage::Prepared(ask, Box::new(g))))
    }

    pub fn agent_update(&mut self, m: AgentMessage) -> Task {
        let folders = ask::standard_folders(&self.places);
        let a = &mut self.agent;
        match m {
            AgentMessage::Close => a.open = false,
            AgentMessage::Input(s) => (a.input, a.opened) = (s, None),
            AgentMessage::Submit => {
                let q = a.input.clone();
                return self.ask_agent(q);
            }
            AgentMessage::Ask(q) => {
                let t = self.ask_agent(q);
                return Task::batch([t, text_input::focus(input_id())]);
            }
            AgentMessage::Prepared(ask, g) if a.awaits(ask) => match *g {
                Ok(g) => {
                    if let Some(Said::You(_, with)) = a.said.iter_mut().rfind(|s| matches!(s, Said::You(..))) {
                        *with = went(&g);
                    }
                    if let Some(q) = &mut a.asked {
                        q.1 = Some(g);
                    }
                    a.try_ask(&folders);
                }
                Err(e) => {
                    a.asked = None;
                    a.said.push(Said::Problem(e));
                }
            },
            AgentMessage::Event(turn, e) if turn == a.turn => return self.agent_event(e, &folders),
            AgentMessage::Stop => {
                if let Some(p) = a.permission.take() {
                    a.send(Command::Answer(p, false));
                }
                if a.asked.take().is_some() {
                    a.said.push(Said::Note(tr("Avbrutet", "Stopped").into()));
                }
                a.send(Command::Cancel);
            }
            AgentMessage::New => {
                a.off();
                a.said.clear();
                a.tools.clear();
                return text_input::focus(input_id());
            }
            AgentMessage::Answer(yes) => {
                if let Some(p) = a.permission.take() {
                    let word = if yes { tr("Tilläts en gång", "Allowed once") } else { tr("Nekades", "Denied") };
                    a.said.push(Said::Note(format!("{word}: {}", p.title)));
                    a.send(Command::Answer(p, yes));
                }
            }
            AgentMessage::WithNames(b) => a.names = b,
            AgentMessage::WithTexts(b) => a.texts = b,
            AgentMessage::Choose(i, step, on) => {
                if let Some(Said::Plan(p, Fate::Open)) = a.said.get_mut(i)
                    && let Some(s) = p.steps.get_mut(step)
                {
                    s.1 = on;
                }
            }
            AgentMessage::Leave(i) => {
                if let Some(Said::Plan(_, f)) = a.said.get_mut(i) {
                    *f = Fate::Left;
                }
            }
            AgentMessage::Do(i) => {
                if let Some(Said::Plan(p, f)) = a.said.get_mut(i)
                    && *f == Fate::Open
                    && p.count() > 0
                {
                    *f = Fate::Done;
                    let p = p.clone();
                    return self.new_job(p.summary(), p.summary(), move |progress| p.carry_out(progress));
                }
            }
            AgentMessage::Copy(s) => {
                return Task::batch([cosmic::iced::clipboard::write(s), self.say(tr("Kopierat", "Copied"))]);
            }
            // Not opened: a page can be told things through its address
            AgentMessage::Link(s) => {
                let said = format!("{}: {s}", tr("Adressen är kopierad", "The address is copied"));
                return Task::batch([cosmic::iced::clipboard::write(s), self.say(said)]);
            }
            AgentMessage::Prepared(..) | AgentMessage::Event(..) => {}
        }
        Task::none()
    }

    fn agent_event(&mut self, e: Event, folders: &str) -> Task {
        let a = &mut self.agent;
        let mut call = None;
        match e {
            Event::Ready(tx) => a.commands = Some(tx),
            Event::Open => {
                a.status = Status::Ready;
                a.try_ask(folders);
            }
            Event::Text(t) => a.write(&t),
            Event::Tool { id, title } => {
                a.tools.insert(id, a.said.len());
                a.said.push(Said::Tool(title, false));
            }
            Event::ToolFailed(id) => {
                if let Some(Said::Tool(_, failed)) = a.tools.get(&id).and_then(|i| a.said.get_mut(*i)) {
                    *failed = true;
                }
            }
            Event::Permission(p) => {
                // One at a time: the one not answered is a no
                if let Some(old) = a.permission.replace(p) {
                    a.send(Command::Answer(old, false));
                }
                call = Some(tr("Agenten vill ha ett svar", "The agent wants an answer"));
            }
            Event::Failed(why) => {
                (a.status, a.permission) = (Status::Ready, None);
                // It may not have got the question: tell it everything again
                (a.told, a.knows) = (None, false);
                a.said.push(Said::Problem(why));
            }
            Event::Lost(why) => {
                a.off();
                a.said.push(Said::Problem(why));
            }
            Event::Ended(stopped) => {
                (a.status, a.permission) = (Status::Ready, None);
                if stopped {
                    a.said.push(Said::Note(tr("Avbrutet", "Stopped").into()));
                    return Task::none();
                }
                call = Some(tr("Agenten har svarat", "The agent has answered"));
                match a.suggestion() {
                    None => {}
                    Some(Err(why)) => a.said.push(Said::Problem(why)),
                    Some(Ok(p)) => {
                        let (find, select, root) = (p.find.clone(), p.select.clone(), p.root.clone());
                        if !p.steps.is_empty() || !p.left_out.is_empty() {
                            a.said.push(Said::Plan(p, Fate::Open));
                        }
                        // To look for and to select changes nothing: done at once
                        if a.open && (find.is_some() || !select.is_empty()) {
                            return self.show_found(find, select, &root);
                        }
                    }
                }
            }
        }
        match call {
            Some(c) if !self.agent.open => self.say(c),
            _ => Task::none(),
        }
    }

    fn show_found(&mut self, find: Option<(PathBuf, String)>, select: Vec<PathBuf>, root: &std::path::Path) -> Task {
        if self.agent_covers() {
            self.agent.open = false;
        }
        if let Some((root, query)) = find {
            self.agent.said.push(Said::Note(format!("{} {}: {query}", tr("Sökte i", "Searched"), tilde(&root))));
            return self.find_for(root, query);
        }
        // Only if it is still what is shown
        if self.seen_by_agent().root == root {
            let tab = self.tab_mut();
            let chosen: Vec<usize> = (0..tab.shown.len()).filter(|i| select.contains(&tab.shown[*i].path)).collect();
            if let Some(first) = chosen.first() {
                tab.select_only(*first);
                tab.selected = chosen.iter().map(|i| tab.shown[*i].path.clone()).collect();
                self.agent.said.push(Said::Note(format!("{} {}", tr("Markerade", "Selected"), items(chosen.len()))));
                return self.show_cursor(self.focus);
            }
        }
        Task::none()
    }

    // ── What it looks like ──────────────────────────────────────────────

    pub fn agent_panel(&self) -> Element<'_, Message> {
        let look = Look::now();
        let a = &self.agent;
        let head = row::with_capacity(5)
            .push(tinted("stowfold:agent", 20, look.accent_text))
            .push(
                column::with_capacity(2)
                    .push(text::heading(tr("Agenten", "The agent")))
                    .push(self.who(look))
                    .width(Length::Fill)
                    .spacing(1),
            )
            .push(icon_button(
                look,
                "list-add-symbolic",
                tr("Nytt samtal", "New conversation").into(),
                false,
                (!a.said.is_empty()).then_some(say(AgentMessage::New)),
            ))
            .push(icon_button(look, "window-close-symbolic", tr("Stäng", "Close").into(), false, Some(say(AgentMessage::Close))))
            .spacing(10)
            .align_y(Vertical::Center);
        let body: Element<'_, Message> = if a.said.is_empty() {
            scroll(container(self.beginnings(look)).padding([10, 16, 16, 16])).height(Length::Fill).into()
        } else {
            let mut c = column::with_capacity(a.said.len() + 2).spacing(14);
            let last = a.said.len() - 1;
            for (i, s) in a.said.iter().enumerate() {
                c = c.push(said(look, i, s, i == last && !a.busy()));
            }
            if let Some(p) = &a.permission {
                c = c.push(permission_card(look, p));
            } else if a.busy() && !matches!(a.said.last(), Some(Said::Agent { shown, .. }) if *shown > 0) {
                let doing = match a.status {
                    Status::Connecting => tr("Ansluter…", "Connecting…"),
                    _ => tr("Tänker…", "Thinking…"),
                };
                c = c.push(quiet(look, doing));
            } else if a.busy() && matches!(a.said.last(), Some(Said::Agent { all, shown, .. }) if all.len() > shown + 4) {
                c = c.push(quiet(look, tr("Skriver ett förslag…", "Writing a suggestion…")));
            }
            scroll(container(c).padding([10, 16, 16, 16]).width(Length::Fill)).height(Length::Fill).anchor_bottom().into()
        };
        let c = column::with_capacity(3).push(container(head).padding([12, 10, 8, 18])).push(body).push(self.asking(look));
        container(c).width(Length::Fill).height(Length::Fill).class(look.plate(look.card, look.l)).into()
    }

    /// Who will read what is sent.
    fn who(&self, look: Look) -> Element<'_, Message> {
        let (color, words) = match &self.agent.setup {
            Err(_) => (look.warn, tr("Inställningarna gick inte att läsa", "The settings could not be read").to_string()),
            Ok(s) => match &s.provider {
                None => (rgb(tags::color("green")), tr("Svarar på den här datorn", "Answers on this computer").to_string()),
                Some(p) => (rgb(tags::color("blue")), format!("{} {p}", tr("Svarar via", "Answers through"))),
            },
        };
        row::with_capacity(2)
            .push(dot(color, 7.0))
            .push(small(words).class(cosmic::theme::Text::Color(look.dim)))
            .spacing(7)
            .align_y(Vertical::Center)
            .into()
    }

    /// Before anything has been said: what it can do here.
    fn beginnings(&self, look: Look) -> Element<'_, Message> {
        let tab = self.tab();
        let chosen = tab.selection();
        let (names, texts) = self.would_send();
        let ideas: Vec<&'static str> = match chosen[..] {
            _ if names == 0 => vec![
                tr("Hitta pdf-filer från den senaste månaden", "Find PDF files from the last month"),
                tr("Hitta filmer större än 1 GB", "Find films larger than 1 GB"),
                tr("Vad kan du hjälpa till med?", "What can you help with?"),
            ],
            [] => vec![
                tr("Föreslå en ordning i mappen", "Suggest an order for this folder"),
                tr("Vad är det här för mapp?", "What is this folder?"),
                tr("Vilka filer verkar onödiga?", "Which files seem unnecessary?"),
                tr("Föreslå bättre namn på filerna", "Suggest better names for the files"),
            ],
            [_] if texts == 1 => vec![
                tr("Sammanfatta den här", "Summarise this"),
                tr("Föreslå ett bättre namn efter innehållet", "Suggest a better name from what it says"),
                tr("Vad behöver jag göra med den här?", "What do I need to do about this?"),
            ],
            [_] => vec![tr("Vad är det här?", "What is this?"), tr("Föreslå ett bättre namn", "Suggest a better name")],
            _ if texts > 1 => vec![
                tr("Döp om efter innehållet", "Rename by what they say"),
                tr("Vad skiljer dem åt?", "How do they differ?"),
                tr("Sortera i mappar", "Sort into folders"),
            ],
            _ => vec![tr("Föreslå bättre namn", "Suggest better names"), tr("Sortera i mappar", "Sort into folders")],
        };
        let [rest, over, down] = look.raised();
        let mut c = column::with_capacity(8)
            .push(container(tinted("stowfold:agent", 40, alpha(look.accent_text, 0.85))).center_x(Length::Fill).padding([26, 0, 4, 0]))
            .push(container(text::title4(tr("Vad vill du göra?", "What do you want to do?"))).center_x(Length::Fill).padding([0, 0, 10, 0]))
            .spacing(7);
        for i in ideas {
            c = c.push(
                button::custom(text::body(i))
                    .width(Length::Fill)
                    .padding([11, 14])
                    .class(look.colored(rest, over, down, look.text, look.m + 2.0))
                    .on_press(say(AgentMessage::Ask(i.into()))),
            );
        }
        let promise = tr(
            "Agenten kan inte läsa dina filer själv. Den får det som står under fältet, när du frågar. Det den föreslår görs först när du säger ja.",
            "The agent cannot read your files by itself. It gets what is written below the field, when you ask. What it suggests is only done when you say yes.",
        );
        c.push(container(text::caption(promise).class(cosmic::theme::Text::Color(look.dim))).padding([12, 4, 0, 4])).into()
    }

    /// The field, and what goes with the question.
    fn asking(&self, look: Look) -> Element<'_, Message> {
        let a = &self.agent;
        let (names, texts) = self.would_send();
        let field = text_input::text_input(tr("Fråga om det du ser…", "Ask about what you see…"), &a.input)
            .id(input_id())
            .on_input(|s| say(AgentMessage::Input(s)))
            .on_submit(|_| say(AgentMessage::Submit))
            .padding([10, 14])
            .width(Length::Fill);
        let act: Element<'_, Message> = if a.busy() {
            round(look, "media-playback-stop-symbolic", tr("Avbryt", "Stop"), false, Some(say(AgentMessage::Stop)))
        } else {
            let can = !a.input.trim().is_empty();
            round(look, "go-up-symbolic", tr("Fråga  (Enter)", "Ask  (Enter)"), true, can.then_some(say(AgentMessage::Submit)))
        };
        let chip = |icon, words: String, on: bool, m: Message| {
            let ink = if on { look.accent_text } else { look.faint };
            let r = row::with_capacity(2)
                .push(tinted(if on { icon } else { "list-add-symbolic" }, 13, ink))
                .push(small(words).width(Length::Shrink).class(cosmic::theme::Text::Color(if on { look.text } else { look.dim })))
                .spacing(6)
                .align_y(Vertical::Center);
            let b = button::custom(r).padding([4, 10]).class(look.flat(on, 13.0)).on_press(m);
            let hint =
                if on { tr("Klicka för att låta bli", "Click to leave out") } else { tr("Klicka för att ta med", "Click to include") };
            widget::tooltip(b, text::caption(hint), widget::tooltip::Position::Top)
        };
        let mut with = row::with_capacity(3).spacing(6).align_y(Vertical::Center);
        if names == 0 {
            with = with.push(container(quiet(look, tr("Inga filer skickas med", "No files are sent"))).padding([4, 4]));
        } else {
            let words = plural(names, tr("1 namn", "1 name"), tr("{} namn", "{} names"));
            with = with.push(chip("stowfold:list", words, a.names, say(AgentMessage::WithNames(!a.names))));
            if texts > 0 && a.names {
                let words = plural(texts, tr("Texten i filen", "The text of the file"), tr("Texten i {} filer", "The text of {} files"));
                with = with.push(chip("insert-text-symbolic", words, a.texts, say(AgentMessage::WithTexts(!a.texts))));
            }
        }
        let c = column::with_capacity(2)
            .push(row::with_capacity(2).push(field).push(act).spacing(8).align_y(Vertical::Center))
            .push(with)
            .spacing(8);
        container(c).padding([10, 14, 12, 14]).into()
    }
}

fn who_note(s: &Setup) -> String {
    match &s.provider {
        None => tr("Nu svarar den här datorn i stället. Fråga igen.", "Now this computer answers instead. Ask again.").into(),
        Some(p) if sv() => format!("Inget skickades: nu går frågorna till {p}. Fråga igen om det är som du vill."),
        Some(p) => format!("Nothing was sent: questions now go to {p}. Ask again if that is what you want."),
    }
}

fn quiet<'a>(look: Look, s: impl Into<std::borrow::Cow<'a, str>> + 'a) -> Element<'a, Message> {
    text::caption(s).wrapping(Wrapping::WordOrGlyph).class(cosmic::theme::Text::Color(look.dim)).into()
}

fn round<'a>(look: Look, icon: &'static str, tip: &'static str, strong: bool, m: Option<Message>) -> Element<'a, Message> {
    let class = if strong && m.is_some() {
        look.colored(look.accent, mix(look.accent, look.text, 0.15), mix(look.accent, look.text, 0.25), look.on_accent, 19.0)
    } else {
        look.colored(look.hover, look.press, look.press, look.text, 19.0)
    };
    let b = button::custom(container(art::icon(icon, 18)).center(22.0)).padding(8).class(class).on_press_maybe(m);
    widget::tooltip(b, text::caption(tip), widget::tooltip::Position::Top).into()
}

fn act<'a>(look: Look, label: impl Into<std::borrow::Cow<'a, str>> + 'a, strong: bool, m: Option<Message>) -> Element<'a, Message> {
    let class = if strong {
        look.colored(look.accent, mix(look.accent, look.text, 0.15), mix(look.accent, look.text, 0.25), look.on_accent, look.m)
    } else {
        look.colored(look.hover, look.press, look.press, look.text, look.m)
    };
    button::custom(line(label).width(Length::Shrink).font(cosmic::font::semibold())).padding([8, 15]).class(class).on_press_maybe(m).into()
}

/// The agent's own words, with code that can be copied and links that are
/// not followed.
struct Page(Look);

impl<'a> markdown::Viewer<'a, Message, cosmic::Theme, cosmic::Renderer> for Page {
    fn on_link_click(url: markdown::Uri) -> Message {
        say(AgentMessage::Link(url.to_string()))
    }

    fn code_block(&self, _: markdown::Settings, _: Option<&'a str>, code: &'a str, _: &'a [markdown::Text]) -> Element<'a, Message> {
        let code = code.trim_end();
        let shown = cosmic::iced::widget::scrollable(text::monotext(code).size(12).wrapping(Wrapping::None))
            .direction(Direction::Horizontal(Scrollbar::hidden()));
        let copy =
            icon_button(self.0, "edit-copy-symbolic", tr("Kopiera", "Copy").into(), false, Some(say(AgentMessage::Copy(code.into()))));
        container(row::with_capacity(2).push(container(shown).width(Length::Fill)).push(copy).spacing(6).align_y(Vertical::Center))
            .padding([5, 5, 5, 12])
            .width(Length::Fill)
            .class(self.0.plate(self.0.hover, self.0.m))
            .into()
    }
}

fn said<'a>(look: Look, i: usize, s: &'a Said, last: bool) -> Element<'a, Message> {
    match s {
        Said::You(q, with) => {
            let ground = alpha(look.accent, if look.dark { 0.22 } else { 0.18 });
            let bubble = container(text::body(q).wrapping(Wrapping::WordOrGlyph)).padding([9, 14]).class(look.plate(ground, 14.0));
            let mut c = column::with_capacity(2).push(bubble).spacing(4).align_x(Horizontal::Right);
            if !with.is_empty() {
                c = c.push(small(with.as_str()).width(Length::Shrink).size(11.0).class(cosmic::theme::Text::Color(look.faint)));
            }
            container(c).width(Length::Fill).align_x(Horizontal::Right).padding([0, 0, 0, 34]).into()
        }
        Said::Agent { all, page, shown } => {
            let mut c = column::with_capacity(2).push(written(look, page)).spacing(4);
            if last && *shown > 0 {
                let words = all[..*shown].to_string();
                c = c.push(icon_button(
                    look,
                    "edit-copy-symbolic",
                    tr("Kopiera svaret", "Copy the answer").into(),
                    false,
                    Some(say(AgentMessage::Copy(words))),
                ));
            }
            c.into()
        }
        Said::Tool(title, failed) => {
            let (icon, words) = if *failed {
                ("dialog-warning-symbolic", format!("{title} – {}", tr("misslyckades", "failed")))
            } else {
                ("emblem-system-symbolic", title.clone())
            };
            row::with_capacity(2)
                .push(tinted(icon, 14, look.dim))
                .push(small(words).class(cosmic::theme::Text::Color(look.dim)))
                .spacing(8)
                .align_y(Vertical::Center)
                .into()
        }
        Said::Note(n) => quiet(look, n.as_str()),
        Said::Problem(p) => {
            let words = text::body(p).wrapping(Wrapping::WordOrGlyph).width(Length::Fill);
            let r = row::with_capacity(2).push(tinted("dialog-warning-symbolic", 18, look.warn)).push(words).spacing(10);
            container(r).padding([10, 14]).width(Length::Fill).class(look.plate(alpha(look.warn, 0.12), look.m + 2.0)).into()
        }
        Said::Plan(p, fate) => plan_card(look, i, p, *fate),
    }
}

fn written(look: Look, page: &markdown::Content) -> Element<'_, Message> {
    let style = markdown::Style {
        font: cosmic::font::default(),
        inline_code_highlight: markdown::Highlight {
            background: Background::Color(look.press),
            border: Border { radius: 4.0.into(), ..Border::default() },
        },
        inline_code_padding: [0, 3].into(),
        inline_code_color: look.text,
        inline_code_font: cosmic::font::mono(),
        code_block_font: cosmic::font::mono(),
        link_color: look.accent_text,
    };
    let sizes = markdown::Settings {
        h1_size: 18.into(),
        h2_size: 16.into(),
        h3_size: 15.into(),
        h4_size: 14.into(),
        h5_size: 14.into(),
        h6_size: 14.into(),
        code_size: 12.into(),
        spacing: 9.into(),
        ..markdown::Settings::with_text_size(14, style)
    };
    markdown::view_with(page.items(), sizes, &Page(look))
}

fn permission_card(look: Look, p: &Permission) -> Element<'_, Message> {
    let mut c = column::with_capacity(4)
        .push(quiet(look, tr("Agenten vill använda", "The agent wants to use")))
        .push(text::heading(&p.title).wrapping(Wrapping::WordOrGlyph))
        .spacing(5);
    if !p.arguments.is_empty() {
        // All of it, however long: this is what is being agreed to
        let all = scroll(text::monotext(&p.arguments).size(12).wrapping(Wrapping::WordOrGlyph));
        c = c.push(
            container(all.height(Length::Shrink))
                .max_height(180.0)
                .padding([8, 10])
                .width(Length::Fill)
                .class(look.plate(look.hover, look.s)),
        );
    }
    let r = row::with_capacity(2)
        .push(act(look, tr("Neka", "Deny"), false, Some(say(AgentMessage::Answer(false)))))
        .push(act(look, tr("Tillåt en gång", "Allow once"), true, Some(say(AgentMessage::Answer(true)))))
        .spacing(8);
    c = c.push(container(r).padding([6, 0, 0, 0]));
    container(c).padding(14).width(Length::Fill).class(look.framed(look.hover, look.m + 4.0, alpha(look.accent, 0.6), 1.0)).into()
}

/// The folder as it is meant from where the files are.
fn place(root: &std::path::Path, p: &std::path::Path) -> String {
    match p.strip_prefix(root) {
        Ok(r) if !r.as_os_str().is_empty() => r.display().to_string(),
        _ => tilde(p),
    }
}

fn plan_card<'a>(look: Look, i: usize, p: &'a Plan, fate: Fate) -> Element<'a, Message> {
    const NAMES: usize = 6;
    let open = fate == Fate::Open;
    let ink = if fate == Fate::Left { look.faint } else { look.text };
    let words = move |s: String, c: Color| small(s).size(13.0).class(cosmic::theme::Text::Color(c));
    let name = |f: &std::path::Path| f.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut c = column::with_capacity(p.steps.len() + 4).spacing(4);
    let title = if p.title.is_empty() { tr("Förslag", "Suggestion") } else { &p.title };
    c = c.push(container(text::heading(title).class(cosmic::theme::Text::Color(ink))).padding([0, 0, 4, 2]));
    for (n, (s, on)) in p.steps.iter().enumerate() {
        let faded = |c: Color| if *on && fate != Fate::Left { c } else { alpha(c, c.a * 0.45) };
        let list = |mut col: widget::Column<'a, Message, cosmic::Theme>, files: &'a [PathBuf]| {
            for f in files.iter().take(NAMES) {
                col = col.push(words(place(&p.root, f), faded(look.dim)));
            }
            if files.len() > NAMES {
                let more = files.len() - NAMES;
                let all = files.iter().skip(NAMES).take(40).map(|f| place(&p.root, f)).collect::<Vec<_>>().join("\n");
                let r = words(plural(more, tr("och 1 till", "and 1 more"), tr("och {} till", "and {} more")), faded(look.dim))
                    .width(Length::Shrink);
                col = col.push(widget::tooltip(r, text::caption(all), widget::tooltip::Position::Left));
            }
            col
        };
        let col = column::with_capacity(NAMES + 2).spacing(1).width(Length::Fill);
        let (icon, color, col) = match s {
            Step::Move { files, to } => {
                let to = format!("{} {}/", tr("Till", "To"), place(&p.root, to));
                (
                    "folder-visiting-symbolic",
                    look.accent_text,
                    list(col.push(line(to).class(cosmic::theme::Text::Color(faded(look.text)))), files),
                )
            }
            Step::Rename { from, to } => {
                let new = if from.parent() == to.parent() { name(to) } else { place(&p.root, to) };
                let col = col
                    .push(text::body(new).wrapping(Wrapping::WordOrGlyph).class(cosmic::theme::Text::Color(faded(look.text))))
                    .push(words(place(&p.root, from), faded(look.dim)));
                ("edit-symbolic", look.accent_text, col)
            }
            Step::Folder(f) => {
                let new = format!("{}: {}/", Cmd::NewFolder.label(), place(&p.root, f));
                ("folder-new-symbolic", look.accent_text, col.push(line(new).class(cosmic::theme::Text::Color(faded(look.text)))))
            }
            Step::Tag { files, tag } => {
                let head = format!("{}: {}", tr("Etikett", "Tag"), tags::label(tag));
                (
                    "emblem-favorite-symbolic",
                    rgb(tags::color(tag)),
                    list(col.push(line(head).class(cosmic::theme::Text::Color(faded(look.text)))), files),
                )
            }
            Step::Trash(files) => {
                let head = tr("Till papperskorgen", "To the trash");
                (
                    "user-trash-symbolic",
                    look.danger,
                    list(col.push(line(head).class(cosmic::theme::Text::Color(faded(look.danger)))), files),
                )
            }
        };
        let mark: Element<'a, Message> = if open {
            let inner: Element<'a, Message> = if *on { tinted("object-select-symbolic", 11, look.on_accent) } else { gap(11.0, 11.0) };
            let ground = if *on { look.accent } else { Color::TRANSPARENT };
            container(inner).center(18.0).class(look.framed(ground, 5.0, if *on { look.accent } else { look.faint }, 1.5)).into()
        } else {
            tinted(icon, 16, faded(color))
        };
        let mut r = row::with_capacity(3).push(container(mark).padding([1, 0, 0, 0])).push(col).spacing(10);
        if open {
            r = r.push(tinted(icon, 15, faded(color)));
        }
        let b = button::custom(r).width(Length::Fill).padding([7, 9]).class(look.colored(
            Color::TRANSPARENT,
            look.hover,
            look.press,
            look.text,
            look.s,
        ));
        // What cannot be pressed still looks the same
        c = c.push(if open { Element::from(b.on_press(say(AgentMessage::Choose(i, n, !on)))) } else { container(col_of(b)).into() });
    }
    if !p.left_out.is_empty() {
        let n = p.left_out.len();
        let head = plural(n, tr("1 sak togs inte med", "1 thing was left out"), tr("{} saker togs inte med", "{} things were left out"));
        let mut why = p.left_out.iter().take(4).cloned().collect::<Vec<_>>().join("\n");
        if n > 4 {
            why.push_str("\n…");
        }
        c = c.push(container(quiet(look, format!("{head}:\n{why}"))).padding([6, 4, 2, 4]));
    }
    let foot: Option<Element<'a, Message>> = match fate {
        _ if p.steps.is_empty() => None,
        Fate::Open => {
            let n = p.count();
            let go = tr("Gör det", "Do it");
            let label = if n > 1 { format!("{go}  ({n})") } else { go.into() };
            let strong = act(look, label, n > 0, (n > 0).then_some(say(AgentMessage::Do(i))));
            Some(
                row::with_capacity(2)
                    .push(strong)
                    .push(act(look, tr("Nej tack", "No thanks"), false, Some(say(AgentMessage::Leave(i)))))
                    .spacing(8)
                    .into(),
            )
        }
        Fate::Done => Some(
            row::with_capacity(2)
                .push(tinted("object-select-symbolic", 14, look.accent_text))
                .push(quiet(look, tr("Godkänt. Ctrl+Z ångrar.", "Approved. Ctrl+Z undoes it.")))
                .spacing(8)
                .align_y(Vertical::Center)
                .into(),
        ),
        Fate::Left => Some(quiet(look, tr("Gjordes inte", "Not done"))),
    };
    if let Some(f) = foot {
        c = c.push(container(f).padding([8, 0, 0, 2]));
    }
    let edge = if open { alpha(look.accent, 0.6) } else { look.line };
    container(c).padding(12).width(Length::Fill).class(look.framed(look.hover, look.m + 4.0, edge, 1.0)).into()
}

fn col_of(b: button::Button<'_, Message>) -> Element<'_, Message> {
    b.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_read_goes_with_its_own_question() {
        let mut a = Agent::new();
        (a.asks, a.asked) = (1, Some(("Ett".into(), None)));
        assert!(a.awaits(1));
        // Stopped while the files were being read, and something else asked
        a.asked = None;
        assert!(!a.awaits(1));
        (a.asks, a.asked) = (2, Some(("Två".into(), None)));
        assert!(!a.awaits(1) && a.awaits(2));
    }
}
