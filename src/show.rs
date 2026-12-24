//! The preview panel, the quick look, and the first page.

use cosmic::Element;
use cosmic::iced::advanced::text::Wrapping;
use cosmic::iced::alignment::{Horizontal, Vertical};
use cosmic::iced::widget::{image, responsive, stack};
use cosmic::iced::{Color, ContentFit, Length, Size};
use cosmic::widget::{self, button, column, container, row, text};
use stowfold_core::entry::{Entry, full_time, human_size, human_time};
use stowfold_core::places::Role;
use stowfold_core::preview::{Body, folder_size_text};
use stowfold_core::{Kind, config, items, sv, tr, trashbin};

use crate::app::{App, Drive, Message, Shown};
use crate::art;
use crate::cmd::Cmd;
use crate::dialogs::{facts_view, tags_view};
use crate::palette::tilde;
use crate::pictures::Pixels;
use crate::style::{Look, alpha, gap, icon_button, line, mix, rgb, scroll, small};
use crate::tab::Location;
use crate::view::drive_icon;

/// A page of text with its colours.
pub fn page<'a>(lines: &'a [Vec<([u8; 3], String)>], more: bool, size: f32, max: usize) -> Element<'a, Message> {
    let look = Look::now();
    let mut c = column::with_capacity(lines.len().min(max));
    for l in lines.iter().take(max) {
        let spans: Vec<_> = l.iter().map(|(c, s)| cosmic::iced::widget::span(s.as_str()).color(look.readable(rgb(*c)))).collect();
        c = c.push(
            cosmic::iced::widget::rich_text::<(), Message, cosmic::Theme, cosmic::Renderer>(spans)
                .size(size)
                .line_height(1.45)
                .font(cosmic::font::mono())
                .wrapping(Wrapping::None),
        );
    }
    if more || lines.len() > max {
        c = c.push(text::caption("…"));
    }
    c.into()
}

pub fn listing<'a>(look: Look, v: &'a [(String, u64)], more: bool, max: usize) -> Element<'a, Message> {
    let mut c = column::with_capacity(v.len().min(max) + 1).spacing(3);
    for (n, s) in v.iter().take(max) {
        let mut r = row::with_capacity(2).push(small(n.as_str()).width(Length::Fill)).spacing(8);
        if !n.ends_with('/') {
            r = r.push(small(human_size(*s)).width(Length::Shrink).class(cosmic::theme::Text::Color(look.faint)));
        }
        c = c.push(r);
    }
    if more || v.len() > max {
        c = c.push(text::caption("…"));
    }
    c.into()
}

fn whole<'a>(p: &Pixels, w: f32, h: f32) -> Element<'a, Message> {
    let (w, h) = p.fit(w, h);
    image(p.handle.clone()).width(w).height(h).content_fit(ContentFit::Fill).into()
}

/// What quick look shows of a picture, and how large.
fn quick_picture(s: &Shown, room: Size) -> Option<(&Pixels, (f32, f32))> {
    if let Some(p) = &s.large {
        return Some((p, p.fit(room.width, room.height)));
    }
    // As large as it will be when all of it has been read
    if let Some(p) = &s.rough {
        return Some((p, p.fill(room.width, room.height)));
    }
    s.picture.as_ref().map(|p| (p, p.fit(room.width, room.height)))
}

impl App {
    pub fn preview_panel(&self) -> Element<'_, Message> {
        let look = Look::now();
        let tab = self.tab();
        let chosen = tab.selection();
        let in_trash = tab.location == Location::Trash;
        let act = |c: Cmd| {
            let r = row::with_capacity(2)
                .push(art::icon(c.icon(), 16))
                .push(line(c.label()).width(Length::Fill))
                .spacing(12)
                .align_y(Vertical::Center);
            button::custom(r)
                .width(Length::Fill)
                .padding([9, 12])
                .class(look.colored(look.hover, look.press, look.press, look.text, look.m))
                .on_press(Message::Do(c))
        };
        let body: Element<'_, Message> = match (&chosen[..], &self.shown) {
            ([one], Some(s)) if s.entry.path == one.path => {
                let mut c = column::with_capacity(3).push(self.about(look, s)).spacing(6);
                if in_trash {
                    c = c.push(act(Cmd::Restore)).push(act(Cmd::Delete));
                }
                c.into()
            }
            ([], _) => {
                let all = &tab.shown;
                let n = all.iter().filter(|e| e.is_dir()).count();
                let bytes: u64 = all.iter().filter(|e| !e.is_dir()).map(|e| e.size).sum();
                let icon: Element<'_, Message> = match &tab.own {
                    Some(e) => self.entry_icon(e, 112.0, false),
                    None => container(art::icon(tab.location.icon(), 48)).center(112.0).into(),
                };
                let facts = vec![
                    (tr("Mappar", "Folders"), n.to_string()),
                    (tr("Filer", "Files"), (all.len() - n).to_string()),
                    (tr("Filernas storlek", "Size of files"), human_size(bytes)),
                ];
                let mut c = column::with_capacity(6)
                    .push(container(icon).center_x(Length::Fill).padding([18, 0, 6, 0]))
                    .push(centred(tab.location.title()))
                    .push(gap(1.0, 4.0))
                    .push(facts_view(look, facts))
                    .spacing(8);
                if in_trash && !all.is_empty() {
                    c = c.push(act(Cmd::EmptyTrash));
                }
                c.into()
            }
            (v, _) if v.len() > 1 => {
                let mut pile = row::with_capacity(4).spacing(6).align_y(Vertical::Center);
                for e in v.iter().take(4) {
                    pile = pile.push(self.entry_icon(e, 58.0, false));
                }
                let bytes: u64 = v.iter().filter(|e| !e.is_dir()).map(|e| e.size).sum();
                let c = column::with_capacity(8)
                    .push(container(pile).center_x(Length::Fill).padding([24, 0, 10, 0]))
                    .push(centred(items(v.len())))
                    .push(
                        container(small(human_size(bytes)).width(Length::Shrink).class(cosmic::theme::Text::Color(look.dim)))
                            .center_x(Length::Fill),
                    )
                    .push(gap(1.0, 6.0))
                    .spacing(6);
                let acts: &[Cmd] = match in_trash {
                    true => &[Cmd::Restore, Cmd::Delete],
                    false => &[Cmd::Shelve, Cmd::Gather, Cmd::Rename, Cmd::Compress],
                };
                acts.iter().fold(c, |c, a| c.push(act(*a))).into()
            }
            _ => gap(1.0, 1.0),
        };
        container(scroll(container(body).padding([4, 18, 18, 18])).height(Length::Fill))
            .height(Length::Fill)
            .width(Length::Fill)
            .class(look.plate(look.card, look.l))
            .into()
    }

    fn about<'a>(&'a self, look: Look, s: &'a Shown) -> Element<'a, Message> {
        let e = &s.entry;
        let head: Element<'a, Message> = match &s.picture {
            Some(p) => whole(p, 268.0, 260.0),
            None => self.entry_icon(e, 128.0, false),
        };
        let mut facts = vec![(tr("Typ", "Type"), e.kind.label().to_string())];
        match (e.is_dir(), s.weight) {
            (true, Some(w)) => facts.push((tr("Innehåll", "Contents"), folder_size_text(w))),
            (true, None) => facts.push((tr("Innehåll", "Contents"), e.detail())),
            _ => facts.push((tr("Storlek", "Size"), human_size(e.size))),
        }
        if let Some(p) = &s.preview {
            facts.extend(p.facts.iter().cloned());
        }
        if let Some(t) = e.modified {
            facts.push((tr("Ändrad", "Modified"), full_time(t)));
        }
        let thrown = self.tab().trash.iter().find(|i| trashbin::stored_path(i).as_ref() == Some(&e.path));
        if let Some(i) = thrown {
            facts.push((tr("Låg i", "Was in"), tilde(&i.original_parent)));
        } else if let Some(d) = e.path.parent().filter(|d| self.dir().as_deref() != Some(d)) {
            facts.push((tr("Plats", "Location"), tilde(d)));
        }
        let mut c = column::with_capacity(8)
            .push(container(head).center_x(Length::Fill).padding([14, 0, 4, 0]))
            .push(centred(e.name.clone()))
            .spacing(10);
        if let Some(t) = tags_view(look, e) {
            c = c.push(container(t).center_x(Length::Fill));
        }
        if thrown.is_none() {
            // What is done most, close at hand
            let [rest, over, down] = look.raised();
            let mut r = row::with_capacity(5).spacing(8);
            for a in [Cmd::Open, Cmd::QuickLook, Cmd::Shelve, Cmd::Rename, Cmd::Trash] {
                let b = button::custom(container(art::icon(a.icon(), 18)).center(22.0))
                    .padding(9)
                    .class(look.colored(rest, over, down, look.text, 20.0))
                    .on_press(Message::Do(a));
                r = r.push(widget::tooltip(b, text::caption(a.label()), widget::tooltip::Position::Bottom));
            }
            c = c.push(container(r).center_x(Length::Fill).padding([2, 0, 6, 0]));
        }
        c = c.push(facts_view(look, facts));
        let body: Option<Element<'a, Message>> = match s.preview.as_ref().map(|p| &p.body) {
            Some(Body::Text(l, more)) if !l.is_empty() => Some(page(l, *more, 11.0, 60)),
            Some(Body::Archive(v, more)) if !v.is_empty() => Some(listing(look, v, *more, 40)),
            _ => None,
        };
        if let Some(b) = body {
            c = c.push(container(b).padding(12).width(Length::Fill).clip(true).class(look.plate(look.hover, look.m)));
        }
        c.into()
    }

    /// Over everything: as large as there is room for.
    pub fn quick_look(&self) -> Element<'_, Message> {
        let look = Look::now();
        let Some(s) = &self.shown else { return gap(1.0, 1.0) };
        let e = &s.entry;
        let tab = self.tab();
        let place = tab.cursor.map(|i| format!("{} / {}", i + 1, tab.shown.len())).unwrap_or_default();
        let head = row::with_capacity(5)
            .push(self.entry_icon(e, 26.0, false))
            .push(line(e.name.as_str()).font(cosmic::font::semibold()).width(Length::Fill))
            .push(
                small(format!("{place}   {}   {}", e.detail(), e.modified.map(human_time).unwrap_or_default()))
                    .width(Length::Shrink)
                    .class(cosmic::theme::Text::Color(look.dim)),
            )
            .push(icon_button(look, Cmd::Open.icon(), Cmd::Open.label().into(), false, Some(Message::Do(Cmd::Open))))
            .push(icon_button(
                look,
                "window-close-symbolic",
                tr("Stäng  (Mellanslag)", "Close  (Space)").into(),
                false,
                Some(Message::Dialog(crate::dialogs::DialogMessage::Close)),
            ))
            .spacing(12)
            .align_y(Vertical::Center);
        let body = responsive(move |size| {
            if let Some((p, (w, h))) = quick_picture(s, size) {
                return container(image(p.handle.clone()).width(w).height(h).content_fit(ContentFit::Fill)).center(Length::Fill).into();
            }
            match s.preview.as_ref().map(|p| &p.body) {
                Some(Body::Text(l, more)) if !l.is_empty() => {
                    let c = container(page(l, *more, 13.0, 600)).padding([10, 18]).width(Length::Fill);
                    container(scroll(c)).height(Length::Fill).class(look.plate(look.hover, look.m)).into()
                }
                Some(Body::Archive(v, more)) if !v.is_empty() => {
                    let c = container(listing(look, v, *more, 300)).padding([14, 18]).width(Length::Fill);
                    container(scroll(c)).height(Length::Fill).class(look.plate(look.hover, look.m)).into()
                }
                _ => {
                    let mut c = column::with_capacity(3)
                        .push(self.entry_icon(e, 160.0, false))
                        .push(text::title4(e.kind.label()))
                        .spacing(12)
                        .align_x(Horizontal::Center);
                    let words = match s.weight {
                        Some(w) => folder_size_text(w),
                        None => e.detail(),
                    };
                    c = c.push(text::body(words).class(cosmic::theme::Text::Color(look.dim)));
                    container(c).center(Length::Fill).into()
                }
            }
        });
        let c = column::with_capacity(2).push(head).push(container(body).height(Length::Fill)).spacing(10);
        // With nothing but its icon to show, a small card is enough
        let empty = match s.preview.as_ref().map(|p| &p.body) {
            Some(Body::Text(l, _)) => l.is_empty(),
            Some(Body::Archive(v, _)) => v.is_empty(),
            Some(_) => true,
            None => e.is_dir(),
        };
        // A picture has the card close around it
        let r = self.content.get();
        let photo = quick_picture(s, Size::new((r.width - 108.0).max(200.0), (r.height - 96.0).max(150.0))).map(|(_, size)| size);
        let little = empty && s.large.is_none() && s.picture.is_none();
        let card = container(c)
            .padding([10, 14, 14, 14])
            .width(Length::Fill)
            .height(match photo {
                Some((_, h)) => Length::Fixed(h + 68.0),
                None if little => Length::Fixed(380.0),
                None => Length::Fill,
            })
            .max_width(match photo {
                Some((w, _)) => (w + 28.0).max(520.0),
                None if little => 560.0,
                None => 900.0,
            })
            .class(look.floating(look.l));
        container(cosmic::iced::widget::opaque(card)).center(Length::Fill).padding([14, 40]).into()
    }

    // ── The first page ──────────────────────────────────────────────────

    pub fn home(&self) -> Element<'_, Message> {
        let look = Look::now();
        let body = responsive(move |size| {
            self.tab().size.set(size);
            let room = (size.width - 64.0).min(1120.0);
            let head = |s: &'static str| container(text::title4(s)).padding([22, 0, 10, 2]);
            let mut c = column::with_capacity(12).width(room);
            c = c.push(gap(1.0, 20.0)).push(self.welcome(look, room));

            // The standard folders, as large as they deserve
            let places: Vec<_> = self.places.iter().filter(|p| !matches!(p.role, Role::Home | Role::Public | Role::Templates)).collect();
            let n = fit(room, 132.0, places.len());
            c = c.push(gap(1.0, 16.0));
            for chunk in places.chunks(n) {
                let mut r = row::with_capacity(n).spacing(10);
                for p in chunk {
                    let known = self.standard.iter().find(|e| e.path == p.path);
                    let e = known.cloned().unwrap_or_else(|| folder(&p.path, &p.name));
                    let inner = column::with_capacity(3)
                        .push(self.entry_icon(&e, 76.0, false))
                        .push(gap(1.0, 4.0))
                        .push(line(p.name.clone()).width(Length::Shrink))
                        .push(small(e.detail()).class(cosmic::theme::Text::Color(look.dim)).width(Length::Shrink))
                        .spacing(1)
                        .width(Length::Fill)
                        .align_x(Horizontal::Center);
                    r = r.push(self.card(look, inner.into(), [14.0, 8.0], Message::Go(Location::Dir(p.path.clone()))));
                }
                c = c.push(pad(r, chunk.len(), n)).push(gap(1.0, 10.0));
            }

            if !self.recent.is_empty() {
                c = c.push(head(tr("Senaste filerna", "Latest files")));
                let n = fit(room, 148.0, 8);
                for chunk in self.recent.chunks(n).take(if n > 4 { 1 } else { 2 }) {
                    let mut r = row::with_capacity(n).spacing(10);
                    for e in chunk {
                        let when = e.path.parent().map(|p| Location::Dir(p.into()).title()).unwrap_or_default();
                        let inner = column::with_capacity(3)
                            .push(container(self.entry_icon(e, 88.0, false)).center_x(Length::Fill))
                            .push(gap(1.0, 6.0))
                            .push(line(e.name.as_str()))
                            .push(small(when).class(cosmic::theme::Text::Color(look.dim)))
                            .width(Length::Fill);
                        r = r.push(self.card(look, inner.into(), [14.0, 12.0], Message::Open(e.path.clone())));
                    }
                    c = c.push(pad(r, chunk.len(), n)).push(gap(1.0, 10.0));
                }
            }

            let standard: Vec<_> = self.places.iter().map(|p| &p.path).collect();
            let often: Vec<_> = self
                .visited
                .best()
                .into_iter()
                .filter(|p| !standard.contains(&p) && *p != std::path::Path::new("/") && p.is_dir())
                .take(6)
                .collect();
            if !often.is_empty() {
                c = c.push(head(tr("Där du ofta är", "Where you often are")));
                let n = fit(room, 250.0, 3);
                for chunk in often.chunks(n) {
                    let mut r = row::with_capacity(n).spacing(10);
                    for p in chunk {
                        let l = Location::Dir(p.clone());
                        let e = folder(p, &l.title());
                        let words = column::with_capacity(2)
                            .push(line(l.title()))
                            .push(small(p.parent().map(tilde).unwrap_or_default()).class(cosmic::theme::Text::Color(look.dim)));
                        let inner =
                            row::with_capacity(2).push(self.entry_icon(&e, 36.0, false)).push(words).spacing(12).align_y(Vertical::Center);
                        r = r.push(self.card(look, inner.into(), [10.0, 14.0], Message::Go(l)));
                    }
                    c = c.push(pad(r, chunk.len(), n)).push(gap(1.0, 10.0));
                }
            }

            if !self.drives.is_empty() {
                c = c.push(head(tr("Enheter", "Devices")));
                let n = fit(room, 300.0, 3);
                for chunk in self.drives.chunks(n) {
                    let mut r = row::with_capacity(n).spacing(10);
                    for d in chunk {
                        let go = match (&d.path, &d.volume) {
                            (Some(p), _) => Message::Go(Location::Dir(p.clone())),
                            (None, Some(v)) => Message::Mount(v.clone()),
                            _ => Message::Nothing,
                        };
                        r = r.push(self.card(look, drive_card(look, d), [12.0, 16.0], go));
                    }
                    c = c.push(pad(r, chunk.len(), n)).push(gap(1.0, 10.0));
                }
            }
            c = c.push(gap(1.0, 20.0));
            scroll(container(c).center_x(Length::Fill)).height(Length::Fill).width(Length::Fill).into()
        });
        container(body).width(Length::Fill).height(Length::Fill).into()
    }

    fn card<'a>(&self, look: Look, e: Element<'a, Message>, pad: [f32; 2], m: Message) -> Element<'a, Message> {
        let [rest, over, down] = look.raised();
        button::custom(e).padding(pad).width(Length::Fill).class(look.colored(rest, over, down, look.text, look.m + 4.0)).on_press(m).into()
    }

    /// Good morning, the day and a way to anything, with a view.
    fn welcome<'a>(&'a self, look: Look, room: f32) -> Element<'a, Message> {
        const HIGH: f32 = 176.0;
        let [card, accent] = [look.card, crate::view::lively(look.accent)].map(crate::style::bytes);
        let hour = stowfold_core::entry::hour_now();
        let view = widget::svg(art::view_out((room, HIGH), look.l + 4.0, card, accent, look.dark, hour)).width(room).height(HIGH);
        let ink = if look.dark { mix(look.text, Color::WHITE, 0.5) } else { look.text };
        let search = row::with_capacity(3)
            .push(art::icon("system-search-symbolic", 16))
            .push(line(tr("Sök eller gå till…", "Search or go to…")).width(Length::Fill))
            .push(small("Ctrl+K").width(Length::Shrink).class(cosmic::theme::Text::Color(look.dim)))
            .spacing(10)
            .align_y(Vertical::Center);
        let glass = |a: f32| alpha(look.float_color(), a);
        let search = button::custom(search)
            .padding([9, 16])
            .width((room - 56.0).min(320.0))
            .class(look.colored(glass(0.78), glass(0.92), glass(1.0), look.text, 19.0))
            .on_press(Message::Do(Cmd::Palette));
        let words = column::with_capacity(4)
            .push(text::title2(greeting()).class(cosmic::theme::Text::Color(ink)))
            .push(line(self.summary()).class(cosmic::theme::Text::Color(alpha(ink, 0.78))))
            .push(gap(1.0, 14.0))
            .push(search)
            .spacing(3);
        stack![view, container(words).padding([0, 28]).center_y(HIGH)].width(room).height(HIGH).into()
    }

    fn summary(&self) -> String {
        let mut v = vec![stowfold_core::entry::long_date()];
        if let Some(s) = self
            .drives
            .iter()
            .filter(|d| d.path.as_ref().is_some_and(|p| config::home().starts_with(p)))
            .max_by_key(|d| d.path.as_ref().map_or(0, |p| p.as_os_str().len()))
            .and_then(|d| d.space)
        {
            v.push(tr(&format!("{} ledigt", human_size(s.free)), &format!("{} free", human_size(s.free))).to_string());
        }
        if self.trash_count > 0 {
            v.push(
                tr(&format!("{} i papperskorgen", items(self.trash_count)), &format!("{} in the trash", items(self.trash_count)))
                    .to_string(),
            );
        }
        v.join("  ·  ")
    }
}

fn centred<'a>(s: String) -> Element<'a, Message> {
    container(text::heading(s).size(16.0).align_x(Horizontal::Center).wrapping(Wrapping::WordOrGlyph)).center_x(Length::Fill).into()
}

/// A folder to draw, without reading the disk while drawing.
fn folder(path: &std::path::Path, name: &str) -> Entry {
    Entry {
        path: path.to_path_buf(),
        name: name.into(),
        kind: Kind::Folder,
        size: 0,
        modified: None,
        mode: 0,
        hidden: false,
        symlink: false,
        broken: false,
        children: None,
        tags: vec![],
    }
}

/// How many cards of at least this width there is room for in a row.
fn fit(room: f32, least: f32, most: usize) -> usize {
    (((room + 10.0) / (least + 10.0)) as usize).clamp(1, most.max(1))
}

/// Empty room where the last row has fewer cards, so that all are as wide.
fn pad<'a>(mut r: widget::Row<'a, Message, cosmic::Theme>, have: usize, n: usize) -> widget::Row<'a, Message, cosmic::Theme> {
    for _ in have..n {
        r = r.push(widget::space().width(Length::Fill));
    }
    r
}

fn drive_card<'a>(look: Look, d: &Drive) -> Element<'a, Message> {
    let words = match (&d.space, &d.volume) {
        (Some(s), _) => tr(
            &format!("{} ledigt av {}", human_size(s.free), human_size(s.total)),
            &format!("{} free of {}", human_size(s.free), human_size(s.total)),
        )
        .to_string(),
        (None, Some(v)) if v.locked => tr("Låst – klicka för att låsa upp", "Locked – click to unlock").into(),
        (None, Some(v)) => {
            tr(&format!("{} – klicka för att öppna", human_size(v.size)), &format!("{} – click to open", human_size(v.size))).to_string()
        }
        _ => d.path.as_ref().map(|p| tilde(p)).unwrap_or_default(),
    };
    const ROUND: f32 = 58.0;
    let sign = container(crate::view::tinted(drive_icon(d), 22, look.text)).center(ROUND);
    let icon: Element<'a, Message> = match d.space {
        Some(s) => {
            let c = [crate::view::full_color(look, s.used()), look.solid(look.press)];
            let [on, off] = c.map(crate::style::bytes);
            stack![widget::svg(art::ring(s.used(), on, off)).width(ROUND).height(ROUND), sign].into()
        }
        None => sign.class(look.plate(look.press, ROUND / 2.0)).into(),
    };
    let c = column::with_capacity(2)
        .push(line(d.name.clone()).font(cosmic::font::semibold()))
        .push(small(words).class(cosmic::theme::Text::Color(look.dim)))
        .spacing(2);
    row::with_capacity(2).push(icon).push(c.width(Length::Fill)).spacing(14).align_y(Vertical::Center).into()
}

fn greeting() -> String {
    let hour = stowfold_core::entry::hour_now();
    let (s, e) = match hour {
        5..=9 => ("God morgon", "Good morning"),
        10..=17 => ("Hej", "Hello"),
        _ => ("God kväll", "Good evening"),
    };
    if sv() { s.into() } else { e.into() }
}
