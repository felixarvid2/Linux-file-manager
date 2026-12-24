//! What the window looks like: header, sidebar, the files, and what lies on
//! top of them.

use std::collections::HashMap;
use std::path::Path;

use cosmic::Element;
use cosmic::iced::advanced::text::{Ellipsize, EllipsizeHeightLimit, Wrapping};
use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::widget::{image, opaque, responsive, stack};
use cosmic::iced::{Color, ContentFit, Length, Point, Rectangle, Size, Vector};
use cosmic::widget::{self, button, column, container, mouse_area, row, svg, text, text_input};
use stowfold_core::config::{ICON_SIZES, View};
use stowfold_core::entry::{Entry, SortBy, human_size, human_time};
use stowfold_core::places::Role;
use stowfold_core::{Kind, config, git, items, tags, tr, uri, usage};

use crate::app::{App, Drive, Message, Overlay, arrived, files_id, find_id};
use crate::area::Area;
use crate::art::{self, Rgb};
use crate::cmd::Cmd;
use crate::data::Files;
use crate::geometry::Geometry;
use crate::pictures::Pixels;
use crate::probe::probe;
use crate::style::{Look, alpha, fill, gap, icon_button, line, mix, rgb, scroll, small};
use crate::tab::{FindMode, Location, Tab};

const SIDEBAR: f32 = 236.0;
const PREVIEW: f32 = 308.0;
const AGENT: f32 = 372.0;
/// Below this, only what is most needed is shown.
pub const NARROW: f32 = 780.0;

/// Moved up or down, without taking more or less room.
fn fall<'a>(e: Element<'a, Message>, by: f32) -> Element<'a, Message> {
    probe(e).moved(Vector::new(0.0, if by.abs() < 0.3 { 0.0 } else { by })).into()
}

fn tip(c: Cmd) -> String {
    match c.keys() {
        "" => c.label().into(),
        k => format!("{}  ({k})", c.label()),
    }
}

/// A small icon in a colour of its own.
pub fn tinted<'a, M: 'a>(name: &'static str, size: u16, color: Color) -> Element<'a, M> {
    // Drawn pictures pay no heed to how see-through a colour is
    let color = Look::now().solid(color);
    let class = cosmic::theme::Svg::custom(move |_| svg::Style { color: Some(color) });
    art::icon(name, size).class(class).into()
}

/// The accent colours of light themes are dark, to be read on white. As the
/// colour of a whole folder the same hue is brought up in light.
pub fn lively(c: Color) -> Color {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let (light, spread) = ((max + min) / 2.0, max - min);
    if light >= 0.42 || spread < 0.05 {
        return c;
    }
    // Each part keeps its place between the least and the most
    let (low, high) = (0.24, 0.78);
    let part = |v: f32| low + (v - min) / spread * (high - low);
    Color::from_rgb(part(c.r), part(c.g), part(c.b))
}

pub fn dot<'a, M: 'a>(color: Color, size: f32) -> Element<'a, M> {
    container(gap(size, size)).class(Look::now().plate(color, size / 2.0)).into()
}

fn picture<'a, M: 'a>(p: &Pixels, w: f32, h: f32, opacity: f32) -> Element<'a, M> {
    image(p.handle.clone()).width(w).height(h).content_fit(ContentFit::Cover).opacity(opacity).into()
}

/// What follows the mouse in a drag.
fn drag_icon(kind: Kind, p: Option<Pixels>, name: &str, n: usize, color: Rgb) -> Element<'static, ()> {
    let look = Look::now();
    let icon: Element<'static, ()> = match (&p, kind) {
        (Some(p), _) => {
            let (w, h) = p.fit(44.0, 44.0);
            picture(p, w, h, 1.0)
        }
        (_, Kind::Folder) => stack![
            svg(art::folder_back(color)).width(44.0).height(44.0),
            svg(art::folder_front(color, None, false)).width(44.0).height(44.0)
        ]
        .into(),
        _ => svg(art::file(kind)).width(44.0).height(44.0).into(),
    };
    let label = if n > 1 { items(n) } else { name.to_string() };
    container(row::with_capacity(2).push(icon).push(line(label).width(Length::Shrink)).spacing(10).align_y(Vertical::Center))
        .padding([8, 14, 8, 10])
        .max_width(280.0)
        .class(look.framed(look.float_color(), look.m, look.accent, 1.5))
        .into()
}

impl App {
    pub fn folder_color(&self) -> Rgb {
        let c = lively(Look::now().accent);
        crate::style::bytes(c)
    }

    /// The picture of a file, its icon, or a folder with what is in it.
    pub fn entry_icon<'a>(&'a self, e: &Entry, size: f32, faded: bool) -> Element<'a, Message> {
        let opacity = if faded || e.hidden || e.broken { 0.5 } else { 1.0 };
        let sized = |h| svg(h).width(size).height(size).opacity(opacity);
        if e.kind == Kind::Folder {
            let color = e.tags.first().map_or_else(|| self.folder_color(), |t| tags::color(t));
            let role = self.places.iter().find(|p| p.path == e.path).map(|p| p.role);
            let photos = self.pictures.of_folder(&e.path).filter(|_| size >= 40.0 && role != Some(Role::Home));
            let mut layers: Vec<Element<'a, Message>> = vec![sized(art::folder_back(color)).into()];
            if let Some(p) = photos {
                layers.push(image(p.clone()).width(size).height(size).opacity(opacity).into());
            }
            // The sign would only be a smudge on the smallest ones
            let role = role.filter(|_| size >= 32.0);
            layers.push(sized(art::folder_front(color, role, photos.is_some())).into());
            return stack(layers).width(size).height(size).into();
        }
        let Some(p) = self.pictures.get(&e.path) else { return sized(art::file(e.kind)).into() };
        let (w, h) = p.fit(size, size);
        let look = Look::now();
        // Without a frame, a white page would have no edge on a white card
        let round = size.max(1.0) * crate::pictures::ROUND;
        let new = self.pictures.strength(&e.path);
        let shown = picture(p, w, h, opacity * new);
        let frame =
            container(shown).class(if size >= 40.0 { look.photo(round, false) } else { look.framed(look.press, round, look.line, 1.0) });
        let body: Element<'a, Message> = if e.kind == Kind::Video && size >= 40.0 {
            let badge = (size * 0.3).clamp(18.0, 44.0);
            stack![
                frame,
                container(
                    container(tinted("media-playback-start-symbolic", (badge * 0.5) as u16, Color::WHITE))
                        .center(badge)
                        .class(look.plate(alpha(Color::BLACK, 0.55), badge / 2.0))
                )
                .center(Length::Fill)
            ]
            .width(w)
            .height(h)
            .into()
        } else {
            frame.into()
        };
        let body = container(body).center(size);
        if new < 1.0 {
            // The sign for its kind gives way to the picture
            return stack![container(svg(art::file(e.kind)).width(size).height(size).opacity(opacity * (1.0 - new))), body].into();
        }
        body.into()
    }

    // ── The header ──────────────────────────────────────────────────────

    pub fn header_left(&self) -> Vec<Element<'_, Message>> {
        let look = Look::now();
        let tab = self.tab();
        let b = |c: Cmd, on: bool, can: bool| icon_button(look, c.icon(), tip(c), on, can.then_some(Message::Do(c)));
        let narrow = self.content.get().width < NARROW;
        let open = if narrow { matches!(self.overlay, Some(Overlay::Sidebar)) } else { self.config.show_sidebar };
        let buttons = row::with_capacity(4)
            .push(b(Cmd::Sidebar, open, true))
            .push(b(Cmd::Back, false, !tab.back.is_empty()))
            .push(b(Cmd::Forward, false, !tab.forward.is_empty()))
            .push(b(Cmd::Up, false, tab.location.dir().is_some_and(|d| d.parent().is_some())))
            .spacing(4);
        // The path begins where the files do
        let beside = self.config.show_sidebar && !narrow;
        let buttons = container(buttons).width(if beside { Length::Fixed(SIDEBAR + 4.0) } else { Length::Shrink });
        vec![buttons.into(), self.breadcrumbs()]
    }

    pub fn header_right(&self) -> Vec<Element<'_, Message>> {
        let look = Look::now();
        let tab = self.tab();
        let dir = tab.location.dir().is_some();
        let b = |c: Cmd, on: bool| icon_button(look, c.icon(), tip(c), on, Some(Message::Do(c)));
        let view = |c: Cmd, on: bool| {
            let e = button::custom(art::icon(c.icon(), 18)).padding([5, 9]).class(look.flat(on, look.s)).on_press(Message::Do(c));
            Element::from(widget::tooltip(e, text::caption(tip(c)), widget::tooltip::Position::Bottom))
        };
        let width = self.content.get().width;
        let mut v = vec![b(Cmd::Palette, false)];
        if tab.location != Location::Home && width >= NARROW - 120.0 {
            let mut r = row::with_capacity(4)
                .push(view(Cmd::Grid, !tab.map && tab.view == View::Grid))
                .push(view(Cmd::List, !tab.map && tab.view == View::List));
            if dir {
                r = r.push(view(Cmd::Columns, !tab.map && tab.view == View::Columns)).push(view(Cmd::Map, tab.map));
            }
            v.push(container(r.spacing(2)).padding(2).class(look.plate(look.hover, look.m)).into());
        }
        if width >= NARROW {
            v.push(b(Cmd::Split, self.panes.len() > 1));
            if tab.location != Location::Home {
                v.push(b(Cmd::Preview, self.config.show_preview));
            }
        }
        if self.agent.here {
            v.push(b(Cmd::Agent, self.agent.open));
        }
        v.push(icon_button(
            look,
            "open-menu-symbolic",
            tr("Meny", "Menu").into(),
            matches!(&self.overlay, Some(Overlay::Menu(m)) if m.at.y < 60.0),
            Some(Message::HeaderMenu),
        ));
        v
    }

    /// Lets files be dropped on something that stands for a place.
    fn drop_target<'a>(&self, e: impl Into<Element<'a, Message>>, to: Location, id: u64) -> Element<'a, Message> {
        let (enter, finish) = (to.clone(), to);
        widget::dnd_destination(e, vec![uri::URI_LIST.into(), uri::GNOME.into()])
            .drag_id(id)
            .on_enter(move |_, _, _| Message::OverPlace(Some(enter.clone())))
            .on_leave(|| Message::OverPlace(None))
            .on_finish(move |mime, data, action, _, _| Message::DropOn(finish.clone(), mime, data, action))
            .into()
    }

    /// The path as buttons; the space after them turns it into text.
    pub fn breadcrumbs(&self) -> Element<'_, Message> {
        let look = Look::now();
        let l = &self.tab().location;
        let mut crumbs: Vec<(Option<&'static str>, String, Location)> = vec![];
        if let Some(d) = l.dir() {
            let home = config::home();
            for a in d.ancestors() {
                let root = a.parent().is_none();
                let icon = if a == home {
                    Some("user-home-symbolic")
                } else if root {
                    Some("drive-harddisk-system-symbolic")
                } else {
                    None
                };
                crumbs.push((icon, Location::Dir(a.into()).title(), Location::Dir(a.into())));
                if a == home {
                    break;
                }
            }
            crumbs.reverse();
        } else {
            if let Location::Search { root, .. } = l {
                crumbs.push((Some("folder-symbolic"), Location::Dir(root.clone()).title(), Location::Dir(root.clone())));
            }
            crumbs.push((Some(l.icon()), l.title(), l.clone()));
        }
        // As many of the last ones as there is room for
        let width = self.content.get().width;
        let before = if self.config.show_sidebar && width >= NARROW { SIDEBAR + 8.0 } else { 148.0 };
        let views = match l {
            Location::Home => 0.0,
            _ if width < NARROW - 120.0 => 0.0,
            Location::Dir(_) => 162.0,
            _ => 86.0,
        };
        // Search, menu and those of the window; split and preview
        let after = 208.0 + if width >= NARROW { 80.0 } else { 0.0 } + if self.agent.here { 40.0 } else { 0.0 };
        let room = (width - before - views - after).max(110.0);
        let width =
            |c: &(Option<&str>, String, Location)| c.1.chars().count().min(28) as f32 * 7.6 + if c.0.is_some() { 58.0 } else { 34.0 };
        let mut used = 40.0;
        let keep = crumbs
            .iter()
            .rev()
            .take_while(|c| {
                used += width(c);
                used <= room
            })
            .count()
            .max(1);
        let hidden = crumbs.len() - keep;
        let mut r = row::with_capacity(12).align_y(Vertical::Center);
        let sep = || container(tinted("go-next-symbolic", 10, look.faint)).padding([0, 1]);
        if hidden > 0 {
            let (_, _, to) = &crumbs[hidden - 1];
            r = r
                .push(
                    button::custom(line("…").width(Length::Shrink))
                        .padding([5, 8])
                        .class(look.flat(false, look.s))
                        .on_press(Message::Go(to.clone())),
                )
                .push(sep());
        }
        let last = crumbs.len() - 1;
        for (i, (icon, name, to)) in crumbs.into_iter().enumerate().skip(hidden) {
            let here = i == last;
            let mut inner = row::with_capacity(2).spacing(7).align_y(Vertical::Center);
            if let Some(icon) = icon {
                inner = inner.push(art::icon(icon, 16));
            }
            let short = if name.chars().count() > 28 { name.chars().take(27).chain(['…']).collect() } else { name };
            let mut t = text::body(short).wrapping(Wrapping::None);
            if here {
                t = t.font(cosmic::font::semibold());
            }
            inner = inner.push(t);
            let over = self.over_place.as_ref() == Some(&to);
            let b = button::custom(inner).padding([4, 9]).class(look.flat(over, look.s)).on_press(Message::Go(to.clone()));
            r = r.push(self.drop_target(b, to, 2000 + i as u64));
            if !here {
                r = r.push(sep());
            }
        }
        // Pressed, the path is to be written; dragged, the window follows
        let rest =
            mouse_area(container(tinted("edit-symbolic", 15, look.faint)).align_right(Length::Fill).center_y(Length::Fill).padding([0, 9]))
                .on_drag(Message::DragWindow)
                .on_release(Message::Do(Cmd::Path));
        let rest = widget::tooltip(rest, text::caption(tip(Cmd::Path)), widget::tooltip::Position::Bottom);
        container(r.push(rest)).width(Length::Fill).height(32.0).padding(2).class(look.plate(look.hover, look.m)).into()
    }

    // ── The window ──────────────────────────────────────────────────────

    pub fn window(&self) -> Element<'_, Message> {
        let narrow = self.content.get().width > 0.0 && self.content.get().width < NARROW;
        let mut main = row::with_capacity(4).spacing(8);
        if self.config.show_sidebar && !narrow {
            main = main.push(self.sidebar());
        }
        if self.agent_covers() {
            main = main.push(self.agent_panel());
        } else {
            for i in 0..self.panes.len() {
                main = main.push(self.pane(i));
            }
        }
        if self.agent.open && !narrow {
            main = main.push(container(self.agent_panel()).width(AGENT).height(Length::Fill));
        } else if self.panel_seen() {
            main = main.push(container(self.preview_panel()).width(PREVIEW).height(Length::Fill));
        }
        let mut above = vec![main.height(Length::Fill).into()];
        if let Some(t) = &self.toast {
            above.push(self.toast_view(t));
        }
        let mut all = column::with_capacity(2).spacing(8).push(stack(above).width(Length::Fill).height(Length::Fill));
        if let Some(d) = self.dock() {
            all = all.push(d);
        }
        let mut layers: Vec<Element<'_, Message>> = vec![container(all).padding([0, 0, 8, 0]).into()];
        if let Some(o) = &self.overlay {
            layers.push(self.over(o));
        }
        probe(stack(layers).width(Length::Fill).height(Length::Fill)).place(&self.content).resized(Message::Resized).into()
    }

    fn panel_seen(&self) -> bool {
        self.config.show_preview && self.content.get().width >= NARROW && self.tab().location != Location::Home
    }

    /// Just above the status line.
    fn toast_view<'a>(&'a self, t: &'a crate::app::Toast) -> Element<'a, Message> {
        let look = Look::now();
        let mut r = row::with_capacity(3)
            .push(container(text::body(&t.text)).max_width(620.0).padding([0, 8, 0, 0]))
            .spacing(6)
            .align_y(Vertical::Center);
        if t.undo {
            let undo = text::body(tr("Ångra", "Undo")).font(cosmic::font::semibold()).class(cosmic::theme::Text::Color(look.accent_text));
            r = r.push(button::custom(undo).padding([6, 12]).class(look.flat(false, look.m)).on_press(Message::UndoToast));
        }
        r = r.push(icon_button(look, "window-close-symbolic", tr("Stäng", "Close").into(), false, Some(Message::HideToast(t.id))));
        let card = container(r).padding([6, 8, 6, 18]).class(look.floating(look.l));
        container(opaque(card))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Horizontal::Center)
            .align_y(Vertical::Bottom)
            .padding([0.0, 12.0, 26.0 + 20.0 * arrived(self.told), 12.0])
            .into()
    }

    fn over<'a>(&'a self, o: &'a Overlay) -> Element<'a, Message> {
        let look = Look::now();
        let t = arrived(self.opened);
        let dim = |e: Element<'a, Message>, close: Message, strength: f32| {
            let strength = strength * t;
            opaque(stack![
                mouse_area(
                    container(gap(1.0, 1.0))
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .class(look.plate(alpha(Color::BLACK, strength), look.m))
                )
                .on_press(close.clone())
                .on_right_press(close),
                e
            ])
        };
        match o {
            Overlay::Menu(m) => dim(fall(self.menu(m), -6.0 * (1.0 - t)), Message::CloseMenu, 0.0),
            Overlay::Palette(p) => {
                dim(fall(self.palette_view(p), -14.0 * (1.0 - t)), Message::Dialog(crate::dialogs::DialogMessage::Close), 0.28)
            }
            Overlay::Dialog(d) => dim(fall(self.dialog_view(d), 14.0 * (1.0 - t)), Message::Nothing, 0.35),
            Overlay::Sidebar => dim(
                opaque(container(self.sidebar()).padding([8.0, 0.0, 8.0, 8.0]).height(Length::Fill).class(look.floating(look.l))),
                Message::Dialog(crate::dialogs::DialogMessage::Close),
                0.35,
            ),
            Overlay::Past(p) => dim(fall(p.view(self), 14.0 * (1.0 - t)), Message::Dialog(crate::dialogs::DialogMessage::Close), 0.45),
            Overlay::Quick => dim(fall(self.quick_look(), 18.0 * (1.0 - t)), Message::Dialog(crate::dialogs::DialogMessage::Close), 0.62),
        }
    }

    // ── The sidebar ─────────────────────────────────────────────────────

    fn sidebar(&self) -> Element<'_, Message> {
        let look = Look::now();
        let here = &self.tab().location;
        let mut id = 1000;
        let mut v = column::with_capacity(32).spacing(2).padding([4, 12, 12, 0]);
        let head = |s: &'static str| {
            container(small(s).class(cosmic::theme::Text::Color(look.faint)).font(cosmic::font::semibold())).padding([14, 10, 4, 12])
        };
        let mut item = |icon: Element<'static, Message>,
                        name: String,
                        to: Location,
                        extra: Option<Element<'static, Message>>,
                        below: Option<Element<'static, Message>>| {
            id += 1;
            let on = *here == to || self.over_place.as_ref() == Some(&to);
            let mut label = line(name).width(Length::Fill);
            if *here == to {
                label = label.font(cosmic::font::semibold());
            }
            let mut r = row::with_capacity(3).push(icon).push(label).spacing(11).align_y(Vertical::Center);
            if let Some(e) = extra {
                r = r.push(e);
            }
            let mut c = column::with_capacity(2).push(r).spacing(6);
            if let Some(b) = below {
                c = c.push(b);
            }
            let b = button::custom(c).width(Length::Fill).padding([7, 12]).class(look.flat(on, look.m)).on_press(Message::Go(to.clone()));
            let menu = to.clone();
            let p = probe(b).right(move |at| Message::SideMenu(menu.clone(), at)).middle(Message::GoTab(to.clone()));
            self.drop_target(p, to, id)
        };
        let sign = |n: &'static str| Element::from(art::icon(n, 18));

        v = v.push(item(sign("go-home-symbolic"), Location::Home.title(), Location::Home, None, None));
        v = v.push(item(sign("document-open-recent-symbolic"), Location::Recent.title(), Location::Recent, None, None));
        let count =
            (self.trash_count > 0).then(|| small(self.trash_count.to_string()).class(cosmic::theme::Text::Color(look.faint)).into());
        let bin = if self.trash_count > 0 { "user-trash-full-symbolic" } else { "user-trash-symbolic" };
        v = v.push(item(sign(bin), Location::Trash.title(), Location::Trash, count, None));

        v = v.push(head(tr("Platser", "Places")));
        for p in self.places.iter().filter(|p| !matches!(p.role, Role::Public | Role::Templates)) {
            v = v.push(item(sign(role_icon(p.role)), p.name.clone(), Location::Dir(p.path.clone()), None, None));
        }
        if !self.config.bookmarks.is_empty() {
            v = v.push(head(tr("Fästa", "Pinned")));
            for b in &self.config.bookmarks {
                let l = Location::Dir(b.clone());
                v = v.push(item(sign("folder-symbolic"), l.title(), l, None, None));
            }
        }
        if !self.drives.is_empty() {
            v = v.push(head(tr("Enheter", "Devices")));
        }
        for d in &self.drives {
            let icon = sign(drive_icon(d));
            let Some(path) = &d.path else {
                let Some(volume) = d.volume.clone() else { continue };
                let r = row::with_capacity(3)
                    .push(icon)
                    .push(line(d.name.clone()).width(Length::Fill).class(cosmic::theme::Text::Color(look.dim)))
                    .push(small(human_size(volume.size)).class(cosmic::theme::Text::Color(look.faint)))
                    .spacing(11)
                    .align_y(Vertical::Center);
                v = v.push(
                    button::custom(r).width(Length::Fill).padding([7, 12]).class(look.flat(false, look.m)).on_press(Message::Mount(volume)),
                );
                continue;
            };
            let eject = d.volume.clone().filter(|v| v.ejectable).map(|v| {
                button::custom(art::icon("media-eject-symbolic", 14))
                    .padding(3)
                    .class(look.flat(false, look.s))
                    .on_press(Message::Eject(v))
                    .into()
            });
            let bar = d.space.map(|s| meter(look, s.used(), 4.0));
            v = v.push(item(icon, d.name.clone(), Location::Dir(path.clone()), eject, bar));
        }
        let used = self.tags.used();
        if !used.is_empty() {
            v = v.push(head(tr("Etiketter", "Tags")));
            for t in used {
                let round = container(dot(rgb(tags::color(&t)), 11.0)).center(18.0);
                v = v.push(item(round.into(), tags::label(&t).into(), Location::Tag(t), None, None));
            }
        }
        scroll(v).width(SIDEBAR).height(Length::Fill).into()
    }

    // ── A pane ──────────────────────────────────────────────────────────

    fn pane(&self, i: usize) -> Element<'_, Message> {
        let look = Look::now();
        let pane = &self.panes[i];
        let tab = pane.tab();
        let split = self.panes.len() > 1;
        let mut c = column::with_capacity(5);
        if pane.tabs.len() > 1 || split {
            c = c.push(self.tab_bar(i));
        }
        if i == self.focus && tab.find.is_some() {
            c = c.push(self.find_bar(tab));
        }
        c = c.push(match tab.location {
            Location::Home => self.home(),
            _ => self.content(i, tab),
        });
        if tab.location != Location::Home {
            c = c.push(self.status(tab));
        }
        let active = split && i == self.focus;
        let border = if active { alpha(look.accent, 0.75) } else { Color::TRANSPARENT };
        container(c)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(1.5)
            .class(look.framed(look.card, look.l, border, if border.a > 0.0 { 1.5 } else { 0.0 }))
            .into()
    }

    fn tab_bar(&self, pane: usize) -> Element<'_, Message> {
        let look = Look::now();
        let p = &self.panes[pane];
        let mut r = row::with_capacity(p.tabs.len() + 1).spacing(4).align_y(Vertical::Center);
        for (i, t) in p.tabs.iter().enumerate() {
            let on = i == p.active;
            let name = line(t.location.title()).width(Length::Fill);
            let name = if on { name.font(cosmic::font::semibold()) } else { name.class(cosmic::theme::Text::Color(look.dim)) };
            let mut inner = row::with_capacity(3).push(art::icon(t.location.icon(), 14)).push(name).spacing(8).align_y(Vertical::Center);
            if p.tabs.len() > 1 || self.panes.len() > 1 {
                inner = inner.push(
                    button::custom(art::icon("window-close-symbolic", 12))
                        .padding(4)
                        .class(look.flat(false, look.s))
                        .on_press(Message::CloseTab(pane, i)),
                );
            }
            let (rest, over) = if on { (look.press, look.press) } else { (Color::TRANSPARENT, look.hover) };
            let b = button::custom(inner)
                .width(Length::Fill)
                .padding([4, 6, 4, 11])
                .class(look.colored(rest, over, look.press, look.text, look.m))
                .on_press(Message::Tab(pane, i));
            let b = probe(b).middle(Message::CloseTab(pane, i));
            r = r.push(container(self.drop_target(b, t.location.clone(), 3000 + (pane * 100 + i) as u64)).max_width(260.0));
        }
        if pane == self.focus {
            r = r.push(icon_button(look, "list-add-symbolic", tip(Cmd::NewTab), false, Some(Message::Do(Cmd::NewTab))));
        }
        container(r.height(34.0)).padding([7, 8, 1, 8]).height(44.0).width(Length::Fill).into()
    }

    fn find_bar<'a>(&'a self, tab: &'a Tab) -> Element<'a, Message> {
        let look = Look::now();
        let Some(f) = &tab.find else { return gap(0.0, 0.0) };
        let mode = |m: FindMode, s: &'static str| {
            button::custom(small(s).width(Length::Shrink))
                .padding([6, 12])
                .class(look.flat(f.mode == m, look.s))
                .on_press(Message::FindMode(m))
        };
        let input = text_input::search_input(
            match f.mode {
                FindMode::Contents => tr("Sök efter text i filerna", "Search for text in the files"),
                FindMode::Names => tr("Sök efter namn", "Search for a name"),
                FindMode::Filter => tr("Visa bara det som innehåller…", "Only show what contains…"),
            },
            &f.text,
        )
        .id(find_id())
        .on_input(Message::Find)
        .on_submit(|_| Message::FindSubmit)
        .width(Length::Fill);
        let mut r = row::with_capacity(4).push(input).spacing(10).align_y(Vertical::Center);
        if tab.location.dir().is_some() || matches!(tab.location, Location::Search { .. }) {
            let modes = row::with_capacity(3)
                .push(mode(FindMode::Filter, tr("Här", "Here")))
                .push(mode(FindMode::Names, tr("Undermappar", "Subfolders")))
                .push(mode(FindMode::Contents, tr("Innehåll", "Contents")))
                .spacing(2);
            r = r.push(container(modes).padding(2).class(look.plate(look.hover, look.m)));
        }
        r = r.push(icon_button(look, "window-close-symbolic", tr("Stäng  (Esc)", "Close  (Esc)").into(), false, Some(Message::FindClose)));
        container(r).padding([10, 12, 4, 12]).into()
    }

    fn content<'a>(&'a self, i: usize, tab: &'a Tab) -> Element<'a, Message> {
        let look = Look::now();
        let heads = tab.view == View::List && !tab.map && !tab.shown.is_empty();
        let body = responsive(move |size| {
            tab.size.set(size);
            if let Some(e) = &tab.error {
                return self.empty("dialog-warning-symbolic", tr("Mappen går inte att visa", "The folder cannot be shown"), e.clone());
            }
            if tab.map && tab.usage.is_none() {
                let n = self.counted.load(std::sync::atomic::Ordering::Relaxed);
                return self.empty("stowfold:map", tr("Räknar ihop…", "Adding up…"), format!("{} {}", n, tr("filer", "files")));
            }
            if tab.view == View::Columns && !tab.map && tab.location.dir().is_some() {
                return self.columns(i, tab, size);
            }
            let empty = tab.shown.is_empty() && !tab.loading;
            let area = self.area(i, tab, size);
            if !empty {
                return area;
            }
            // Clicks and drops go to the area behind the words
            let (icon, title, more) = empty_words(tab, self.config.show_hidden);
            stack![self.empty(icon, title, more), area].width(Length::Fill).height(Length::Fill).into()
        });
        let mut c = column::with_capacity(2);
        if heads {
            c = c.push(list_head(look, tab, self.panes[i].tab().size.get().width));
        }
        c = c.push(container(body).width(Length::Fill).height(Length::Fill)).height(Length::Fill);
        // A veil in the colour of the card lifts from what has just come
        let left = tab.came.map_or(0.0, |t| 1.0 - arrived(t));
        let veil = container(gap(1.0, 1.0)).width(Length::Fill).height(Length::Fill).class(look.plate(alpha(look.card, left), look.l));
        stack![c, veil].into()
    }

    fn empty<'a>(&'a self, icon: &'static str, title: &'a str, more: String) -> Element<'a, Message> {
        let look = Look::now();
        let sign: Element<'a, Message> = if icon == "folder-symbolic" {
            let folder = |h| svg(h).width(92.0).height(92.0);
            stack![folder(art::folder_back(self.folder_color())), folder(art::folder_front(self.folder_color(), None, false))].into()
        } else {
            tinted(icon, 60, look.accent_text)
        };
        container(
            column::with_capacity(3)
                .push(stack![
                    svg(art::nowhere(crate::style::bytes(look.card), self.folder_color(), look.dark)).width(168.0).height(168.0),
                    container(sign).center(168.0)
                ])
                .push(gap(1.0, 4.0))
                .push(text::title4(title).align_x(Horizontal::Center))
                .push(text::body(more).class(cosmic::theme::Text::Color(look.dim)).align_x(Horizontal::Center))
                .spacing(6)
                .max_width(420.0)
                .align_x(Horizontal::Center),
        )
        .center(Length::Fill)
        .into()
    }

    fn drag_files(&self, tab: &Tab, held: &Path) -> Files {
        let paths = match tab.location {
            Location::Trash => vec![],
            _ => tab.held_with(held).iter().map(|e| e.path.clone()).collect(),
        };
        Files { paths, cut: false }
    }

    /// Grid, list or map: the files that can be seen, in the widget that
    /// takes the mouse.
    fn area<'a>(&'a self, i: usize, tab: &'a Tab, size: Size) -> Element<'a, Message> {
        let look = Look::now();
        let g = tab.geometry(self.config.icon_size);
        let n = tab.shown.len();
        let seen = if tab.map { 0..n } else { g.visible(tab.scroll, size.height, n) };
        let used: HashMap<_, _> = tab.usage.iter().flatten().map(|u| (u.path.as_path(), u)).collect();
        let drawn = seen
            .map(|k| {
                let e = &tab.shown[k];
                let r = g.rect(k);
                let s = State {
                    selected: tab.selected.contains(&e.path),
                    hovered: tab.hovered == Some(k),
                    drop: tab.drop == Some(Some(k)) && e.is_dir(),
                    cut: self.cut.contains(&e.path),
                };
                let e = if tab.map {
                    self.tile(e, used.get(e.path.as_path()).copied(), r, s)
                } else if tab.view == View::Grid {
                    self.grid_item(tab, e, r, s)
                } else {
                    self.list_item(tab, e, r, s)
                };
                (k, e)
            })
            .collect();
        let first = move |held: &Path| {
            let v = tab.held_with(held);
            let e = v.first().copied();
            drag_icon(
                e.map_or(Kind::Other, |e| e.kind),
                e.and_then(|e| self.pictures.get(&e.path)).cloned(),
                e.map_or("", |e| &e.name),
                v.len(),
                self.folder_color(),
            )
        };
        let area = Area::new(drawn, g, n, 100 + i as u128 * 16, move |e| Message::Files(i, e))
            .min_height(size.height)
            .band_color(look.accent)
            .tick(tab.view == View::Grid && !tab.map)
            .drag(|i| tab.shown.get(i).map(|e| e.path.clone()), move |p| self.drag_files(tab, p), first);
        let list = scroll(area)
            .id(files_id(i))
            .width(Length::Fill)
            .height(Length::Fill)
            .on_scroll(move |v| Message::Scrolled(i, v.absolute_offset().y));
        if tab.drop == Some(None) {
            let frame = look.framed(alpha(look.accent, 0.06), look.l, look.accent, 2.0);
            return stack![list, container(gap(1.0, 1.0)).width(Length::Fill).height(Length::Fill).class(frame)].into();
        }
        list.into()
    }

    fn grid_item<'a>(&'a self, tab: &'a Tab, e: &'a Entry, r: Rectangle, s: State) -> Element<'a, Message> {
        let look = Look::now();
        let size = f32::from(self.config.icon_size);
        let mut under = row::with_capacity(4).spacing(5).align_y(Vertical::Center);
        for t in e.tags.iter().take(4) {
            under = under.push(dot(rgb(tags::color(t)), 8.0));
        }
        if let Some(g) = git_mark(look, tab, &e.path) {
            under = under.push(g);
        }
        under = under.push(small(e.detail()).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink));
        let name = text::body(e.name.as_str())
            .wrapping(Wrapping::WordOrGlyph)
            .ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(2)))
            .align_x(Horizontal::Center)
            .width(Length::Fill);
        let body = column::with_capacity(4)
            .push(self.entry_icon(e, size, s.cut))
            .push(gap(1.0, 5.0))
            .push(name)
            .push(container(under).max_width(r.width - 12.0))
            .align_x(Horizontal::Center)
            .width(Length::Fill);
        // As high as what is in it: one line of name or two
        let card = container(body).padding([10, 6, 8, 6]).width(r.width).max_height(r.height).class(s.class(look, look.m + 2.0));
        if !(s.hovered || s.selected) || self.dragging {
            return container(card).height(r.height).into();
        }
        let mark: Element<'a, Message> = if s.selected {
            container(tinted("object-select-symbolic", 12, look.on_accent)).center(20.0).class(look.plate(look.accent, 10.0)).into()
        } else {
            container(gap(20.0, 20.0)).class(look.framed(alpha(look.card, 0.8), 10.0, look.faint, 1.5)).into()
        };
        container(stack![card, container(mark).padding(7)]).height(r.height).into()
    }

    fn list_item<'a>(&'a self, tab: &'a Tab, e: &'a Entry, r: Rectangle, s: State) -> Element<'a, Message> {
        let look = Look::now();
        let dim = cosmic::theme::Text::Color(look.dim);
        let cols = ListColumns::of(r.width + 16.0);
        let mut name = row::with_capacity(6).push(self.entry_icon(e, 26.0, s.cut)).spacing(12).align_y(Vertical::Center);
        if let Some((n, l)) = tab.lines.get(&e.path) {
            // Found by what is in it: the line is what matters
            name = name
                .push(line(e.name.as_str()).width(Length::Fixed((r.width * 0.3).max(120.0))))
                .push(small(format!("{n}: {}", l.trim())).font(cosmic::font::mono()).class(dim).width(Length::Fill));
        } else {
            let places = matches!(tab.location, Location::Search { .. } | Location::Recent | Location::Tag(_));
            name = name.push(line(e.name.as_str()).width(if places { Length::FillPortion(3) } else { Length::Fill }));
            if places {
                name = name.push(small(short_dir(&e.path, &tab.location)).class(dim).width(Length::FillPortion(2)));
            }
        }
        for t in &e.tags {
            name = name.push(dot(rgb(tags::color(t)), 9.0));
        }
        if let Some(g) = git_mark(look, tab, &e.path) {
            name = name.push(g);
        }
        let cell = |t: String, w: f32| small(t).class(dim).width(w);
        let mut row = row::with_capacity(4).push(container(name).width(Length::Fill)).spacing(LIST_GAP).align_y(Vertical::Center);
        if cols.size {
            row = row.push(cell(e.detail(), SIZE_W).align_x(Horizontal::Right));
        }
        if cols.kind {
            row = row.push(cell(e.kind.label().into(), KIND_W));
        }
        if cols.modified {
            row = row.push(cell(e.modified.map(human_time).unwrap_or_default(), TIME_W));
        }
        container(row).padding([0, 12]).width(r.width).height(r.height).align_y(Vertical::Center).class(s.row(look)).into()
    }

    /// A piece of the map of what takes up space.
    fn tile<'a>(&'a self, e: &'a Entry, of: Option<&'a usage::Item>, r: Rectangle, s: State) -> Element<'a, Message> {
        let look = Look::now();
        let color = |k: Kind| rgb(if k == Kind::Folder { self.folder_color() } else { art::kind_color(k) });
        let base = color(of.map_or(e.kind, |u| u.mostly));
        let ground = if look.dark { mix(base, Color::BLACK, 0.46) } else { mix(base, Color::WHITE, 0.66) };
        let ground = if s.hovered { mix(ground, base, 0.4) } else { ground };
        let to = mix(ground, if look.dark { Color::BLACK } else { base }, 0.22);
        let ink = if look.dark { Color::WHITE } else { mix(base, Color::BLACK, 0.72) };
        let mut words = column::with_capacity(2);
        if r.width > 54.0 && r.height > 26.0 {
            let large = r.width > 160.0 && r.height > 90.0;
            let name = line(e.name.as_str()).class(cosmic::theme::Text::Color(ink)).font(cosmic::font::semibold()).size(if large {
                16.0
            } else {
                13.0
            });
            let mut head = row::with_capacity(2).spacing(7).align_y(Vertical::Center);
            if e.is_dir() && r.width > 90.0 {
                head = head.push(tinted("folder-symbolic", if large { 16 } else { 13 }, ink));
            }
            words = words.push(head.push(name));
        }
        if r.width > 54.0 && r.height > 46.0 {
            words = words.push(small(human_size(e.size)).class(cosmic::theme::Text::Color(alpha(ink, 0.75))));
        }
        let (w, h) = ((r.width - 3.0).max(1.0), (r.height - 3.0).max(1.0));
        let tile = container(words).padding([7, 10]).width(w).height(h).class(look.shaded(
            ground,
            to,
            look.m.min(r.width / 4.0).min(r.height / 4.0),
        ));
        let mut layers: Vec<Element<'a, Message>> = vec![tile.into()];
        // What is in the folder, below its name
        const TOP: f32 = 48.0;
        if let Some(u) = of.filter(|u| u.parts.len() > 1 && w > 110.0 && h > 104.0) {
            let area = usage::Rect { x: 6.0, y: TOP, w: w - 10.0, h: h - TOP - 4.0 };
            // The smallest are not known one by one; their room is left empty
            let rest = u.size.saturating_sub(u.parts.iter().map(|p| p.size).sum());
            let sizes: Vec<u64> = u.parts.iter().map(|p| p.size).chain([rest]).collect();
            for (p, q) in u.parts.iter().zip(usage::treemap(&sizes, area)) {
                let (qw, qh) = (q.w - 2.0, q.h - 2.0);
                if qw < 3.0 || qh < 3.0 {
                    continue;
                }
                let own = color(p.mostly);
                let ground = if look.dark { mix(own, Color::BLACK, 0.22) } else { mix(own, Color::WHITE, 0.26) };
                let ground = alpha(ground, if s.hovered { 1.0 } else { 0.85 });
                let ink = if look.dark { Color::WHITE } else { mix(own, Color::BLACK, 0.78) };
                let name =
                    (qw > 64.0 && qh > 24.0).then(|| line(p.name.as_str()).size(12.0).class(cosmic::theme::Text::Color(alpha(ink, 0.9))));
                let part = container(name.map_or_else(|| gap(1.0, 1.0), Into::into))
                    .padding(if qw > 64.0 && qh > 24.0 { [4, 7] } else { [0, 0] })
                    .width(qw)
                    .height(qh)
                    .class(look.plate(ground, look.s.min(qw / 4.0).min(qh / 4.0)));
                layers.push(cosmic::iced::widget::pin(part).x(q.x).y(q.y).width(w).height(h).into());
            }
        }
        if s.selected || s.drop {
            let frame = look.framed(Color::TRANSPARENT, look.m, look.accent, 3.0);
            layers.push(container(gap(w, h)).class(frame).into());
        }
        stack(layers).width(w).height(h).into()
    }

    /// Miller columns: the folders above to the left, what is in the chosen
    /// folder to the right.
    fn columns<'a>(&'a self, i: usize, tab: &'a Tab, size: Size) -> Element<'a, Message> {
        let look = Look::now();
        let w = tab.column_width();
        let (left, next) = tab.column_dirs();
        let here = tab.location.dir();
        let mut r = row::with_capacity(8);
        let edge = || container(gap(1.0, 1.0)).width(1.0).height(Length::Fill).class(look.plate(look.line, 0.0));
        let side = |k: usize, dir: &'a Path, entries: &'a [Entry], chosen: Option<&Path>| {
            let g = Geometry::list(w - 1.0, crate::tab::COLUMN_ROW);
            let y = tab.column_scroll.get(dir).copied().unwrap_or(0.0);
            let drawn = g
                .visible(y, size.height, entries.len())
                .map(|k| {
                    let e = &entries[k];
                    let s = State { selected: false, hovered: chosen == Some(&*e.path), drop: false, cut: self.cut.contains(&e.path) };
                    (k, self.column_item(tab, e, g.rect(k), s))
                })
                .collect();
            let (a, b) = (dir.to_path_buf(), dir.to_path_buf());
            let area = Area::new(drawn, g, entries.len(), 101 + i as u128 * 16 + k as u128, move |e| Message::Column(i, a.clone(), e))
                .min_height(size.height);
            scroll(area)
                .width(w - 1.0)
                .height(Length::Fill)
                .on_scroll(move |v| Message::ColumnScrolled(i, b.clone(), v.absolute_offset().y))
        };
        let read = |d: &Path| tab.columns.get_key_value(d);
        for (k, d) in left.iter().enumerate() {
            let child = left.get(k + 1).map(|p| &**p).or(here);
            if let Some((d, v)) = read(d) {
                r = r.push(side(k, d, v, child));
            } else {
                r = r.push(gap(w - 1.0, 1.0));
            }
            r = r.push(edge());
        }
        let area = {
            let g = tab.geometry(0);
            let n = tab.shown.len();
            let drawn = g
                .visible(tab.scroll, size.height, n)
                .map(|k| {
                    let e = &tab.shown[k];
                    let s = State {
                        selected: tab.selected.contains(&e.path),
                        hovered: tab.hovered == Some(k),
                        drop: tab.drop == Some(Some(k)) && e.is_dir(),
                        cut: self.cut.contains(&e.path),
                    };
                    (k, self.column_item(tab, e, g.rect(k), s))
                })
                .collect();
            let icon = move |held: &Path| {
                let v = tab.held_with(held);
                let e = v.first().copied();
                drag_icon(e.map_or(Kind::Other, |e| e.kind), None, e.map_or("", |e| &e.name), v.len(), self.folder_color())
            };
            Area::new(drawn, g, n, 100 + i as u128 * 16, move |e| Message::Files(i, e))
                .min_height(size.height)
                .band_color(look.accent)
                .drag(|i| tab.shown.get(i).map(|e| e.path.clone()), move |p| self.drag_files(tab, p), icon)
        };
        r = r.push(
            scroll(area)
                .id(files_id(i))
                .width(w - 1.0)
                .height(Length::Fill)
                .on_scroll(move |v| Message::Scrolled(i, v.absolute_offset().y)),
        );
        if let Some((d, v)) = next.as_deref().and_then(read) {
            r = r.push(edge()).push(side(left.len(), d, v, None));
        } else if tab.size.get().width - w * (left.len() + 1) as f32 > 40.0 && !self.panel_seen() {
            r = r.push(edge()).push(container(self.column_preview(tab)).center_x(w - 1.0).padding([24, 16]));
        }
        r.height(Length::Fill).into()
    }

    /// Where the next column would be, when a file is chosen.
    fn column_preview<'a>(&'a self, tab: &'a Tab) -> Element<'a, Message> {
        let look = Look::now();
        let v = tab.selection();
        let [one] = v[..] else { return gap(1.0, 1.0) };
        let size = (tab.column_width() - 60.0).clamp(64.0, 190.0);
        column::with_capacity(4)
            .push(self.entry_icon(one, size, false))
            .push(gap(1.0, 8.0))
            .push(text::heading(one.name.clone()).align_x(Horizontal::Center).wrapping(Wrapping::WordOrGlyph))
            .push(
                small(format!("{} · {}", one.kind.label(), one.detail())).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink),
            )
            .push(small(one.modified.map(human_time).unwrap_or_default()).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink))
            .spacing(3)
            .align_x(Horizontal::Center)
            .into()
    }

    fn column_item<'a>(&'a self, tab: &'a Tab, e: &'a Entry, r: Rectangle, s: State) -> Element<'a, Message> {
        let look = Look::now();
        let mut row = row::with_capacity(6)
            .push(self.entry_icon(e, 22.0, s.cut))
            .push(line(e.name.as_str()).width(Length::Fill))
            .spacing(9)
            .align_y(Vertical::Center);
        for t in e.tags.iter().take(3) {
            row = row.push(dot(rgb(tags::color(t)), 8.0));
        }
        if let Some(g) = git_mark(look, tab, &e.path) {
            row = row.push(g);
        }
        if e.is_dir() {
            row = row.push(tinted("go-next-symbolic", 10, look.faint));
        }
        container(row).padding([0, 9]).width(r.width).height(r.height).align_y(Vertical::Center).class(s.row(look)).into()
    }

    // ── Below ───────────────────────────────────────────────────────────

    fn status<'a>(&'a self, tab: &'a Tab) -> Element<'a, Message> {
        let look = Look::now();
        let dim = cosmic::theme::Text::Color(look.dim);
        let chosen = tab.selection();
        let words = if chosen.is_empty() {
            // Nothing is counted before it has been read
            let waits = tab.loading && tab.shown.is_empty();
            let mut s = if waits { String::new() } else { items(tab.shown.len()) };
            if tab.map {
                s = format!("{s} · {}", human_size(tab.shown.iter().map(|e| e.size).sum()));
            }
            if tab.loading && matches!(tab.location, Location::Search { .. }) {
                s = format!("{s} · {}", tr("söker…", "searching…"));
            }
            s
        } else {
            let bytes: u64 = chosen.iter().filter(|e| tab.map || !e.is_dir()).map(|e| e.size).sum();
            let n = chosen.len();
            let of = tab.shown.len();
            let mut s = tr(&format!("{n} av {of} markerade"), &format!("{n} of {of} selected")).to_string();
            if bytes > 0 {
                s = format!("{s} · {}", human_size(bytes));
            }
            s
        };
        let mut r = row::with_capacity(8).push(small(words).class(dim).width(Length::Fill)).spacing(14).align_y(Vertical::Center);
        let width = tab.size.get().width;
        if tab.map && width > 420.0 {
            // What the colours mean, with what takes the most space first
            let mut kinds: Vec<(Kind, u64)> = vec![];
            for u in tab.usage.iter().flatten().filter(|u| u.size > 0) {
                match kinds.iter_mut().find(|(k, _)| *k == u.mostly) {
                    Some((_, n)) => *n += u.size,
                    None => kinds.push((u.mostly, u.size)),
                }
            }
            kinds.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            for (k, _) in kinds.into_iter().take(((width - 300.0) / 95.0) as usize) {
                let c = if k == Kind::Folder { self.folder_color() } else { art::kind_color(k) };
                r = r.push(
                    row::with_capacity(2)
                        .push(dot(rgb(c), 9.0))
                        .push(small(k.label()).class(dim).width(Length::Shrink))
                        .spacing(5)
                        .align_y(Vertical::Center),
                );
            }
        }
        if let Some(g) = &tab.git
            && !tab.map
            && width > 420.0
        {
            let mut s = g.branch.clone();
            if g.changed > 0 {
                s = format!("{s} · {} {}", g.changed, tr("ändrade", "changed"));
            }
            if g.ahead > 0 {
                s = format!("{s} ↑{}", g.ahead);
            }
            if g.behind > 0 {
                s = format!("{s} ↓{}", g.behind);
            }
            r = r.push(
                row::with_capacity(2)
                    .push(tinted("stowfold:branch", 13, look.dim))
                    .push(small(s).class(dim).width(Length::Shrink))
                    .spacing(5)
                    .align_y(Vertical::Center),
            );
        }
        let space = tab.location.dir().and_then(|d| {
            self.drives
                .iter()
                .filter(|x| x.path.as_ref().is_some_and(|p| d.starts_with(p)))
                .max_by_key(|x| x.path.as_ref().map_or(0, |p| p.as_os_str().len()))?
                .space
        });
        if let Some(s) = space
            && width > 560.0
        {
            r = r.push(small(format!("{} {}", human_size(s.free), tr("ledigt", "free"))).class(dim).width(Length::Shrink));
        }
        if tab.view == View::Grid && !tab.map && width > 360.0 {
            r = r.push(
                widget::slider(ICON_SIZES, self.config.icon_size, Message::Icons).step(8u16).on_release(Message::IconsDone).width(96.0),
            );
        }
        container(r).padding([0, 16]).height(34.0).align_y(Vertical::Center).into()
    }

    /// The shelf, and what is being done.
    fn dock(&self) -> Option<Element<'_, Message>> {
        let look = Look::now();
        let mut parts: Vec<Element<'_, Message>> = vec![];
        if !self.shelf.is_empty() || self.dragging {
            parts.push(self.shelf_view());
        }
        for j in self.jobs.iter().filter(|j| !j.doing.is_empty() && j.started.elapsed().as_millis() > 300) {
            let p = j.progress.fraction();
            let head = row::with_capacity(3)
                .push(line(j.doing.clone()).font(cosmic::font::semibold()).width(Length::Fill))
                .push(small(format!("{:.0} %", p * 100.0)).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink))
                .push(icon_button(look, "window-close-symbolic", tr("Avbryt", "Cancel").into(), false, Some(Message::Cancel(j.id))))
                .spacing(10)
                .align_y(Vertical::Center);
            let c = column::with_capacity(3)
                .push(head)
                .push(meter_in(look, p, 6.0, look.accent))
                .push(small(j.progress.current()).class(cosmic::theme::Text::Color(look.dim)))
                .spacing(5);
            parts.push(container(c).padding([8, 16, 10, 16]).class(look.framed(look.card, look.l, look.line, 1.0)).into());
        }
        (!parts.is_empty()).then(|| column::with_children(parts).spacing(8).into())
    }

    fn shelf_view(&self) -> Element<'_, Message> {
        const CHIP: f32 = 168.0;
        let look = Look::now();
        let n = self.shelf.len();
        let g = Geometry::Free((0..n).map(|i| Rectangle::new(Point::new(i as f32 * (CHIP + 6.0), 4.0), Size::new(CHIP, 48.0))).collect());
        let drawn = self
            .shelf
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let over = self.shelf_hover == Some(i);
                let r = row::with_capacity(2)
                    .push(self.entry_icon(e, 34.0, false))
                    .push(
                        column::with_capacity(2).push(line(e.name.as_str())).push(
                            small(e.path.parent().map(|p| Location::Dir(p.into()).title()).unwrap_or_default())
                                .size(11.0)
                                .class(cosmic::theme::Text::Color(look.dim)),
                        ),
                    )
                    .spacing(9)
                    .align_y(Vertical::Center);
                let chip = container(r)
                    .padding([0, 10])
                    .width(CHIP)
                    .height(48.0)
                    .align_y(Vertical::Center)
                    .class(look.plate(if over { look.press } else { look.hover }, look.m));
                let e: Element<'_, Message> = if over {
                    let x = container(tinted("window-close-symbolic", 10, look.card)).center(17.0).class(look.plate(look.text, 8.5));
                    stack![chip, container(x).padding(3)].into()
                } else {
                    chip.into()
                };
                (i, e)
            })
            .collect();
        let files = move |_: &Path| Files { paths: self.shelf.iter().map(|e| e.path.clone()).collect(), cut: false };
        let icon = move |_: &Path| {
            let e = self.shelf.first();
            drag_icon(
                e.map_or(Kind::Other, |e| e.kind),
                e.and_then(|e| self.pictures.get(&e.path)).cloned(),
                e.map_or("", |e| &e.name),
                n,
                self.folder_color(),
            )
        };
        let area = Area::new(drawn, g, n, 90, Message::Shelf).min_height(56.0).tick(true).drag(
            |i| self.shelf.get(i).map(|e| e.path.clone()),
            files,
            icon,
        );
        let strip: Element<'_, Message> = if n == 0 {
            let words =
                tr("Släpp filer här, så ligger de kvar medan du letar upp nästa", "Drop files here to keep them while you find the next");
            stack![container(small(words).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink)).center(Length::Fill), area]
                .width(Length::Fill)
                .height(56.0)
                .into()
        } else {
            let width = n as f32 * (CHIP + 6.0);
            widget::scrollable::horizontal(container(area).width(width)).width(Length::Fill).height(56.0).into()
        };
        let title = row::with_capacity(2)
            .push(tinted("stowfold:shelf", 20, look.accent_text))
            .push(
                column::with_capacity(2)
                    .push(text::heading(tr("Hyllan", "The shelf")))
                    .push(small(items(n)).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink)),
            )
            .spacing(11)
            .align_y(Vertical::Center);
        let can = self.tab().location.dir().is_some();
        let act = |label: &'static str, c: Cmd, strong: bool| {
            let class = if strong {
                look.colored(look.accent, mix(look.accent, look.text, 0.15), mix(look.accent, look.text, 0.25), look.on_accent, look.m)
            } else {
                look.colored(look.hover, look.press, look.press, look.text, look.m)
            };
            button::custom(line(label).width(Length::Shrink)).padding([8, 14]).class(class).on_press_maybe(can.then_some(Message::Do(c)))
        };
        let mut r = row::with_capacity(6).push(title).push(strip).spacing(16).align_y(Vertical::Center);
        if n > 0 {
            r = r
                .push(act(tr("Kopiera hit", "Copy here"), Cmd::ShelfCopy, false))
                .push(act(tr("Flytta hit", "Move here"), Cmd::ShelfMove, true))
                .push(icon_button(
                    look,
                    "window-close-symbolic",
                    Cmd::ShelfClear.label().into(),
                    false,
                    Some(Message::Do(Cmd::ShelfClear)),
                ));
        }
        let (ground, border) = if self.shelf_over {
            (mix(look.card, look.accent, 0.12), look.accent)
        } else {
            (look.card, if n == 0 { alpha(look.accent, 0.5) } else { look.line })
        };
        container(r)
            .padding([6, 12, 6, 18])
            .width(Length::Fill)
            .class(look.framed(ground, look.l, border, if self.shelf_over { 2.0 } else { 1.0 }))
            .into()
    }
}

/// How an item is drawn.
#[derive(Clone, Copy)]
struct State {
    selected: bool,
    hovered: bool,
    drop: bool,
    cut: bool,
}

impl State {
    fn class(self, look: Look, radius: f32) -> crate::style::Class {
        if self.drop {
            return look.framed(alpha(look.accent, 0.26), radius, look.accent, 2.0);
        }
        if self.selected {
            let a = if look.dark { 0.20 } else { 0.16 };
            return look.framed(alpha(look.accent, if self.hovered { a + 0.06 } else { a }), radius, alpha(look.accent, 0.45), 1.0);
        }
        look.plate(if self.hovered { look.hover } else { Color::TRANSPARENT }, radius)
    }

    /// In a list, where frames would become stripes when many are selected.
    fn row(self, look: Look) -> crate::style::Class {
        if self.selected && !self.drop {
            let a = if look.dark { 0.24 } else { 0.18 };
            return look.plate(alpha(look.accent, if self.hovered { a + 0.06 } else { a }), look.s);
        }
        self.class(look, look.s)
    }
}

fn empty_words(tab: &Tab, hidden: bool) -> (&'static str, &'static str, String) {
    if let Some(f) = tab.find.as_ref().filter(|f| !f.text.is_empty()) {
        return (
            "edit-find-symbolic",
            tr("Inga träffar", "No matches"),
            tr(&format!("Inget här matchar ”{}”", f.text), &format!("Nothing here matches “{}”", f.text)).into(),
        );
    }
    match &tab.location {
        Location::Trash => ("user-trash-symbolic", tr("Papperskorgen är tom", "The trash is empty"), String::new()),
        Location::Recent => (
            "document-open-recent-symbolic",
            tr("Inget öppnat än", "Nothing opened yet"),
            tr("Filer du öppnar samlas här", "Files you open are gathered here").into(),
        ),
        Location::Dir(_) => {
            let n = tab.all.iter().filter(|e| e.hidden).count();
            let more = if n > 0 && !hidden {
                tr(&format!("{n} dolda visas med Ctrl+H"), &format!("{n} hidden, shown with Ctrl+H")).to_string()
            } else {
                tr("Släpp filer här, eller högerklicka för att skapa något", "Drop files here, or right-click to make something").into()
            };
            ("folder-symbolic", tr("Mappen är tom", "The folder is empty"), more)
        }
        _ => ("edit-find-symbolic", tr("Inget här", "Nothing here"), String::new()),
    }
}

fn git_mark<'a>(look: Look, tab: &Tab, p: &Path) -> Option<Element<'a, Message>> {
    let s = *tab.git.as_ref()?.files.get(p)?;
    let c = match s {
        git::Status::Untracked | git::Status::Added => rgb([0x4F, 0xBF, 0x6B]),
        git::Status::Modified => rgb([0xF0, 0xA0, 0x40]),
        git::Status::Deleted | git::Status::Conflict => look.danger,
    };
    let c = if look.dark { c } else { mix(c, Color::BLACK, 0.3) };
    Some(
        container(text::caption(s.letter()).size(10.0).font(cosmic::font::bold()).class(cosmic::theme::Text::Color(c)))
            .center_x(16.0)
            .center_y(16.0)
            .class(look.plate(alpha(c, 0.18), 4.0))
            .into(),
    )
}

/// Where a file is, as short as can be.
fn short_dir(p: &Path, l: &Location) -> String {
    let dir = p.parent().unwrap_or(p);
    if let Location::Search { root, .. } = l {
        return dir.strip_prefix(root).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    }
    match dir.strip_prefix(config::home()) {
        Ok(r) if r.as_os_str().is_empty() => "~".into(),
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => dir.to_string_lossy().into_owned(),
    }
}

const SIZE_W: f32 = 84.0;
const KIND_W: f32 = 108.0;
const TIME_W: f32 = 118.0;
const LIST_GAP: f32 = 22.0;

/// The columns there is room for.
struct ListColumns {
    size: bool,
    kind: bool,
    modified: bool,
}

impl ListColumns {
    fn of(width: f32) -> Self {
        Self { size: width > 380.0, modified: width > 540.0, kind: width > 720.0 }
    }
}

fn list_head(look: Look, tab: &Tab, width: f32) -> Element<'static, Message> {
    let cols = ListColumns::of(width);
    let sortable = !matches!(tab.location, Location::Recent | Location::Search { .. });
    let cell = |s: &'static str, by: SortBy, w: Length, right: bool| {
        let on = sortable && tab.sort.by == by;
        let ink = if on { look.text } else { look.dim };
        let mut r = row::with_capacity(3).spacing(5).align_y(Vertical::Center);
        if right {
            r = r.push(fill());
        }
        r = r.push(small(s).width(Length::Shrink).class(cosmic::theme::Text::Color(ink)).font(cosmic::font::semibold()));
        if on {
            r = r.push(tinted(if tab.sort.descending { "pan-down-symbolic" } else { "pan-up-symbolic" }, 10, ink));
        }
        button::custom(r)
            .padding([6, 0])
            .width(w)
            .class(look.colored(Color::TRANSPARENT, Color::TRANSPARENT, Color::TRANSPARENT, look.text, look.s))
            .on_press_maybe(sortable.then_some(Message::Do(Cmd::Sort(by))))
    };
    let mut r = row::with_capacity(4).push(cell(tr("Namn", "Name"), SortBy::Name, Length::Fill, false)).spacing(LIST_GAP);
    if cols.size {
        r = r.push(cell(tr("Storlek", "Size"), SortBy::Size, Length::Fixed(SIZE_W), true));
    }
    if cols.kind {
        r = r.push(cell(tr("Typ", "Type"), SortBy::Kind, Length::Fixed(KIND_W), false));
    }
    if cols.modified {
        r = r.push(cell(tr("Ändrad", "Modified"), SortBy::Modified, Length::Fixed(TIME_W), false));
    }
    column::with_capacity(2)
        .push(container(r).padding([4, 20, 2, 58]))
        .push(container(container(gap(1.0, 1.0)).width(Length::Fill).height(1.0).class(look.plate(look.line, 0.0))).padding([0, 12]))
        .into()
}

pub fn role_icon(r: Role) -> &'static str {
    match r {
        Role::Home => "user-home-symbolic",
        Role::Desktop => "video-display-symbolic",
        Role::Documents => "folder-documents-symbolic",
        Role::Downloads => "folder-download-symbolic",
        Role::Music => "folder-music-symbolic",
        Role::Pictures => "folder-pictures-symbolic",
        Role::Videos => "folder-videos-symbolic",
        Role::Public => "folder-publicshare-symbolic",
        Role::Templates => "folder-templates-symbolic",
    }
}

pub fn drive_icon(d: &Drive) -> &'static str {
    match &d.volume {
        Some(v) if v.locked => "system-lock-screen-symbolic",
        Some(v) if v.ejectable => "drive-removable-media-symbolic",
        _ if d.network => "folder-remote-symbolic",
        _ => "drive-harddisk-system-symbolic",
    }
}

/// How full something is: accent, and a warning colour near the end.
pub fn meter<'a>(look: Look, part: f32, height: f32) -> Element<'a, Message> {
    meter_in(look, part, height, full_color(look, part))
}

pub fn full_color(look: Look, part: f32) -> Color {
    if part > 0.95 {
        look.danger
    } else if part > 0.85 {
        look.warn
    } else {
        look.accent
    }
}

pub fn meter_in<'a>(look: Look, part: f32, height: f32, color: Color) -> Element<'a, Message> {
    let k = (part.clamp(0.0, 1.0) * 1000.0).round() as u16;
    let bar = |p: u16, c: Color| {
        container(gap(1.0, height)).width(Length::FillPortion(p.max(1))).height(height).class(look.plate(c, height / 2.0))
    };
    let mut r = row::with_capacity(2);
    if k > 0 {
        r = r.push(bar(k, color));
    }
    if k < 1000 {
        r = r.push(container(gap(1.0, 1.0)).width(Length::FillPortion(1000 - k)));
    }
    container(r).width(Length::Fill).height(height).class(look.plate(look.press, height / 2.0)).into()
}
