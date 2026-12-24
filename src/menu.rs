//! The menus: on files, on places, on the shelf, and the one in the header.

use std::path::{Path, PathBuf};

use cosmic::Element;
use cosmic::iced::alignment::Vertical;
use cosmic::iced::{Color, Length, Padding, Point};
use cosmic::widget::{self, button, column, container, row, text};
use stowfold_core::config::View;
use stowfold_core::entry::SortBy;
use stowfold_core::{Kind, apps, archive, tags, tr};

use crate::app::{App, Message};
use crate::art;
use crate::cmd::Cmd;
use crate::style::{Look, gap, line, rgb, scroll, small};
use crate::tab::Location;
use crate::view::tinted;

#[allow(clippy::large_enum_variant)] // a handful, for as long as the menu is open
pub enum Item {
    Cmd(Cmd),
    /// A command that is on or off.
    Check(Cmd, bool),
    Other {
        label: String,
        icon: Icon,
        on: Option<bool>,
        message: Message,
    },
    Line,
    /// The dots, with the ones all chosen files have.
    Tags(Vec<String>),
}

pub enum Icon {
    Sign(&'static str),
    /// Of a program, from the icon theme.
    App(String),
}

pub struct Menu {
    pub at: Point,
    pub items: Vec<Item>,
}

const WIDTH: f32 = 292.0;
const ROW: f32 = 32.0;
const LINE: f32 = 9.0;
const TAGS: f32 = 42.0;

impl App {
    /// From a point in the window to one in the content.
    fn inside(&self, at: Point) -> Point {
        let c = self.content.get();
        Point::new(at.x - c.x, at.y - c.y)
    }

    pub fn file_menu(&self, at: Point) -> Menu {
        let at = self.inside(at);
        let tab = self.tab();
        let chosen = tab.selection();
        let dir = tab.location.dir().is_some();
        let mut v = vec![];
        if tab.location == Location::Trash {
            if chosen.is_empty() {
                v.extend([Item::Cmd(Cmd::SelectAll), Item::Line, Item::Cmd(Cmd::EmptyTrash)]);
            } else {
                v.extend([Item::Cmd(Cmd::Restore), Item::Cmd(Cmd::QuickLook), Item::Line, Item::Cmd(Cmd::Delete)]);
            }
            return Menu { at, items: v };
        }
        if chosen.is_empty() {
            if dir {
                v.extend([Item::Cmd(Cmd::NewFolder), Item::Cmd(Cmd::NewFile), Item::Line]);
                v.extend([Item::Cmd(Cmd::Paste), Item::Cmd(Cmd::PasteLink), Item::Cmd(Cmd::SelectAll), Item::Line]);
                if !self.shelf.is_empty() {
                    v.extend([Item::Cmd(Cmd::ShelfCopy), Item::Cmd(Cmd::ShelfMove), Item::Line]);
                }
            }
            v.extend(sorting(tab.sort.by, tab.sort.descending));
            v.push(Item::Line);
            if self.agent.here && !self.agent.open {
                v.push(Item::Cmd(Cmd::Agent));
            }
            v.push(Item::Check(Cmd::Hidden, self.config.show_hidden));
            if dir {
                v.extend([Item::Cmd(Cmd::Terminal), Item::Cmd(Cmd::Bookmark)]);
                if tab.location.dir().is_some_and(|d| self.has_past(d)) {
                    v.push(Item::Cmd(Cmd::Past));
                }
                v.push(Item::Cmd(Cmd::Properties));
            }
            return Menu { at, items: v };
        }
        let one = (chosen.len() == 1).then(|| chosen[0]);
        let folders = chosen.iter().all(|e| e.is_dir());
        v.push(Item::Cmd(Cmd::Open));
        if folders {
            v.push(Item::Cmd(Cmd::OpenTab));
            if one.is_some() {
                v.push(Item::Cmd(Cmd::OpenOther));
            }
        } else if chosen.iter().all(|e| !e.is_dir()) {
            let mime = stowfold_core::mime(&chosen[0].path, chosen[0].kind);
            let files: Vec<PathBuf> = chosen.iter().map(|e| e.path.clone()).collect();
            for a in apps::for_mime(&self.apps, &self.defaults, &mime).into_iter().take(3) {
                if let Some(i) = self.apps.iter().position(|x| x.id == a.id) {
                    v.push(Item::Other {
                        label: a.name.clone(),
                        icon: Icon::App(a.icon.clone()),
                        on: None,
                        message: Message::OpenIn(i, files.clone()),
                    });
                }
            }
            v.push(Item::Cmd(Cmd::OpenWith));
            if one.is_some_and(|e| e.kind == Kind::Program) {
                v.push(Item::Cmd(Cmd::Run));
            }
        }
        if one.is_some() {
            v.push(Item::Cmd(Cmd::QuickLook));
        }
        if self.agent.here && !self.agent.open {
            v.push(Item::Cmd(Cmd::Agent));
        }
        if !dir && let Some(e) = one {
            v.push(Item::Other {
                label: tr("Visa i sin mapp", "Show in its folder").into(),
                icon: Icon::Sign("folder-open-symbolic"),
                on: None,
                message: Message::Reveal(e.path.clone()),
            });
        }
        v.push(Item::Line);
        v.extend([Item::Cmd(Cmd::Cut), Item::Cmd(Cmd::Copy)]);
        if self.other_dir().is_some() {
            v.extend([Item::Cmd(Cmd::CopyOther), Item::Cmd(Cmd::MoveOther)]);
        }
        v.push(Item::Cmd(Cmd::Shelve));
        v.push(Item::Line);
        v.push(Item::Cmd(Cmd::Rename));
        if dir && chosen.len() > 1 {
            v.push(Item::Cmd(Cmd::Gather));
        }
        v.push(Item::Cmd(Cmd::Compress));
        if dir && chosen.iter().any(|e| archive::can_extract(&e.path)) {
            v.push(Item::Cmd(Cmd::Extract));
        }
        let own: Vec<_> = self.actions.iter().filter(|a| a.applies(&chosen)).cloned().collect();
        for a in own {
            v.push(Item::Other {
                label: a.name.clone(),
                icon: Icon::Sign("application-x-addon-symbolic"),
                on: None,
                message: Message::Act(a),
            });
        }
        v.push(Item::Tags(
            tags::TAGS.iter().map(|t| t.0).filter(|t| chosen.iter().all(|e| e.tags.iter().any(|x| x == t))).map(Into::into).collect(),
        ));
        v.push(Item::Cmd(Cmd::CopyPath));
        if one.is_some_and(|e| self.has_past(&e.path)) {
            v.push(Item::Cmd(Cmd::Past));
        }
        v.extend([Item::Cmd(Cmd::Properties), Item::Line, Item::Cmd(Cmd::Trash)]);
        Menu { at, items: v }
    }

    pub fn place_menu(&self, l: &Location, at: Point) -> Menu {
        let other = |label: &str, icon, message| Item::Other { label: label.into(), icon: Icon::Sign(icon), on: None, message };
        let mut v = vec![other(Cmd::OpenTab.label(), Cmd::OpenTab.icon(), Message::GoTab(l.clone()))];
        if *l == Location::Trash {
            v.push(Item::Cmd(Cmd::EmptyTrash));
        }
        if let Some(p) = l.dir() {
            if self.config.bookmarks.iter().any(|b| b == p) {
                v.push(other(tr("Ta bort härifrån", "Remove from here"), "list-remove-symbolic", Message::Unpin(p.into())));
            }
            if let Some(d) = self.drives.iter().find(|d| d.path.as_deref() == Some(p))
                && let Some(volume) = d.volume.clone().filter(|v| v.ejectable)
            {
                v.push(other(tr("Mata ut", "Eject"), "media-eject-symbolic", Message::Eject(volume)));
            }
        }
        Menu { at: self.inside(at), items: v }
    }

    pub fn shelf_menu(&self, e: Option<PathBuf>, at: Point) -> Menu {
        let mut v = vec![];
        if let Some(p) = e {
            let other = |label: &str, icon, message| Item::Other { label: label.into(), icon: Icon::Sign(icon), on: None, message };
            v.push(other(tr("Visa i sin mapp", "Show in its folder"), "folder-open-symbolic", Message::Reveal(p.clone())));
            v.push(other(tr("Ta ner från hyllan", "Take off the shelf"), "list-remove-symbolic", Message::Unshelve(p)));
            v.push(Item::Line);
        }
        v.extend([Item::Cmd(Cmd::ShelfCopy), Item::Cmd(Cmd::ShelfMove), Item::Cmd(Cmd::ShelfClear)]);
        Menu { at: self.inside(at), items: v }
    }

    pub fn main_menu(&self) -> Menu {
        let tab = self.tab();
        let dir = tab.location.dir();
        let mut v = vec![];
        if dir.is_some() {
            v.extend([Item::Cmd(Cmd::NewFolder), Item::Cmd(Cmd::NewFile), Item::Cmd(Cmd::Paste), Item::Line]);
        }
        v.extend([Item::Cmd(Cmd::NewTab), Item::Cmd(Cmd::NewWindow), Item::Line]);
        if self.content.get().width < crate::view::NARROW && tab.location != Location::Home {
            // Not in the header when it is narrow
            v.extend([Item::Cmd(Cmd::Grid), Item::Cmd(Cmd::List), Item::Cmd(Cmd::Columns), Item::Cmd(Cmd::Map), Item::Line]);
        }
        if tab.location != Location::Home {
            v.extend(sorting(tab.sort.by, tab.sort.descending));
            v.push(Item::Other {
                label: tr("Mappar först", "Folders first").into(),
                icon: Icon::Sign("folder-symbolic"),
                on: Some(tab.sort.folders_first),
                message: Message::FoldersFirst(!tab.sort.folders_first),
            });
            if let Some(d) = dir {
                let own = self.config.folders.contains_key(d);
                v.push(Item::Other {
                    label: tr("Egen vy för den här mappen", "Own view for this folder").into(),
                    icon: Icon::Sign(match tab.view {
                        View::Grid => "stowfold:grid",
                        View::List => "stowfold:list",
                        View::Columns => "stowfold:columns",
                    }),
                    on: Some(own),
                    message: Message::RememberView(!own),
                });
            }
            v.push(Item::Check(Cmd::Hidden, self.config.show_hidden));
            v.push(Item::Line);
        }
        v.extend([Item::Cmd(Cmd::Undo), Item::Cmd(Cmd::Redo), Item::Line]);
        v.extend([Item::Cmd(Cmd::Actions), Item::Cmd(Cmd::Shortcuts), Item::Cmd(Cmd::Settings)]);
        Menu { at: Point::new(self.content.get().width - WIDTH - 96.0, 0.0), items: v }
    }

    pub fn menu<'a>(&'a self, m: &'a Menu) -> Element<'a, Message> {
        let look = Look::now();
        let mut c = column::with_capacity(m.items.len());
        let mut height = 12.0;
        for i in &m.items {
            let (e, h) = item(look, i);
            c = c.push(e);
            height += h;
        }
        // Within the window, whatever was clicked
        let room = self.content.get().size();
        let x = m.at.x.min(room.width - WIDTH - 8.0).max(4.0);
        let y = m.at.y.min(room.height - height - 8.0).max(4.0);
        let high = height > room.height - 12.0;
        let body: Element<'a, Message> = if high { scroll(c).into() } else { c.into() };
        let card = container(body).padding(6).width(WIDTH).max_height(room.height - 12.0).class(look.floating(look.m + 4.0));
        container(card).padding(Padding { top: y, left: x, right: 0.0, bottom: 0.0 }).into()
    }
}

fn sorting(by: SortBy, descending: bool) -> [Item; 4] {
    [SortBy::Name, SortBy::Size, SortBy::Modified, SortBy::Kind].map(|s| {
        let label = match s {
            SortBy::Name => tr("Efter namn", "By name"),
            SortBy::Size => tr("Efter storlek", "By size"),
            SortBy::Modified => tr("Efter ändrad", "By modified"),
            SortBy::Kind => tr("Efter typ", "By type"),
        };
        let icon = if by == s && descending { "view-sort-descending-symbolic" } else { "view-sort-ascending-symbolic" };
        Item::Other { label: label.into(), icon: Icon::Sign(icon), on: Some(by == s), message: Message::Do(Cmd::Sort(s)) }
    })
}

/// The icon of a program: a name in the theme or a path.
pub fn app_icon<'a>(name: &str, size: u16) -> Element<'a, Message> {
    if name.starts_with('/') {
        return widget::icon::icon(widget::icon::from_path(Path::new(name).into())).size(size).into();
    }
    let name = if name.is_empty() { "application-default" } else { name };
    widget::icon::from_name(name.to_string())
        .size(size)
        .fallback(Some(widget::icon::IconFallback::Names(vec!["application-default".into()])))
        .icon()
        .into()
}

fn item<'a>(look: Look, i: &'a Item) -> (Element<'a, Message>, f32) {
    let entry = |icon: Element<'a, Message>, label: &'a str, keys: &'static str, on: Option<bool>, danger: bool, m: Message| {
        let mut r = row::with_capacity(4)
            .push(container(icon).center_x(18.0))
            .push(line(label).width(Length::Fill))
            .spacing(11)
            .align_y(Vertical::Center);
        if !keys.is_empty() {
            r = r.push(small(keys).width(Length::Shrink).class(cosmic::theme::Text::Color(look.faint)));
        }
        if on == Some(true) {
            r = r.push(tinted("object-select-symbolic", 14, look.accent_text));
        }
        let ink = if danger { look.danger } else { look.text };
        let b = button::custom(container(r).height(ROW).align_y(Vertical::Center))
            .width(Length::Fill)
            .padding([0, 10])
            .class(look.colored(Color::TRANSPARENT, look.hover, look.press, ink, look.s))
            .on_press(m);
        (b.into(), ROW)
    };
    match i {
        Item::Cmd(c) => {
            let danger = matches!(c, Cmd::Delete | Cmd::EmptyTrash);
            entry(art::icon(c.icon(), 16).into(), c.label(), c.keys(), None, danger, Message::Do(*c))
        }
        Item::Check(c, on) => entry(art::icon(c.icon(), 16).into(), c.label(), c.keys(), Some(*on), false, Message::Do(*c)),
        Item::Other { label, icon, on, message } => {
            let icon = match icon {
                Icon::Sign(s) => art::icon(s, 16).into(),
                Icon::App(a) => app_icon(a, 18),
            };
            entry(icon, label, "", *on, false, message.clone())
        }
        Item::Line => (
            container(container(gap(1.0, 1.0)).width(Length::Fill).height(1.0).class(look.plate(look.line, 0.0))).padding([4, 6]).into(),
            LINE,
        ),
        Item::Tags(on) => {
            let mut r = row::with_capacity(7).spacing(5);
            for (t, ..) in tags::TAGS {
                let c = rgb(tags::color(t));
                let has = on.iter().any(|x| x == t);
                let inner: Element<'a, Message> = if has { tinted("object-select-symbolic", 11, Color::WHITE) } else { gap(11.0, 11.0) };
                let round =
                    container(inner).center(20.0).class(look.framed(c, 10.0, if has { look.text } else { Color::TRANSPARENT }, 1.5));
                let b = button::custom(round).padding(5).class(look.flat(false, 15.0)).on_press(Message::ToggleTag(t.into()));
                r = r.push(widget::tooltip(b, text::caption(tags::label(t)), widget::tooltip::Position::Bottom));
            }
            (container(r).padding([6, 8]).height(TAGS).into(), TAGS)
        }
    }
}
