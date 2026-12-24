//! The widget around the files in a view. It turns the mouse into what was
//! meant: select, open, menu, rubber band, zoom, drag out and drop in. The
//! items themselves only draw; the geometry says where they are, and only
//! the ones that can be seen are given.

use std::path::{Path, PathBuf};

use cosmic::iced::advanced::widget::{Tree, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, clipboard, layout, mouse, renderer};
use cosmic::iced::clipboard::dnd::{DndAction, DndDestinationRectangle, DndEvent, OfferEvent, SourceEvent};
use cosmic::iced::keyboard::{self, Modifiers};
use cosmic::iced::{Border, Color, Event, Length, Point, Rectangle, Size, Vector};
use cosmic::{Element, Renderer, Theme};
use stowfold_core::uri;

use crate::data::Files;
use crate::geometry::Geometry;

#[derive(Debug, Clone)]
pub enum AreaEvent {
    /// The left button went down, on an item or beside them. `corner`: on
    /// the tick mark in the item's corner.
    Press {
        item: Option<usize>,
        mods: Modifiers,
        corner: bool,
    },
    /// It came up without a drag in between.
    Release {
        item: Option<usize>,
        mods: Modifiers,
    },
    Open(usize),
    Middle(usize),
    /// At a point in the window.
    Menu {
        item: Option<usize>,
        at: Point,
    },
    Band {
        items: Vec<usize>,
        mods: Modifiers,
    },
    Hover(Option<usize>),
    Zoom(bool),
    Back,
    Forward,
    DragStart,
    DragEnd,
    /// Something is dragged over an item, or over the folder itself.
    DropHover(Option<Option<usize>>),
    Drop {
        item: Option<usize>,
        mime: String,
        data: Vec<u8>,
        action: DndAction,
    },
}

/// Something that depends on which file is held.
type Of<'a, T> = Box<dyn Fn(&Path) -> T + 'a>;

pub struct Area<'a, Message> {
    /// The number of each item, and what it looks like.
    items: Vec<(usize, Element<'a, Message>)>,
    height: f32,
    geometry: Geometry,
    count: usize,
    /// Different for every area in the window.
    drag_id: u128,
    on: Box<dyn Fn(AreaEvent) -> Message + 'a>,
    /// The files to drag, and what follows the mouse.
    drag: Option<Of<'a, Files>>,
    icon: Option<Of<'a, Element<'static, ()>>>,
    /// Which file an item is. It is noted when the button goes down: before
    /// the drag begins the items may have changed places.
    path: Option<Box<dyn Fn(usize) -> Option<PathBuf> + 'a>>,
    band_color: Color,
    tick: bool,
}

#[derive(Default)]
struct State {
    mods: Modifiers,
    /// Where in the window the mouse is; the cursor given to widgets inside
    /// a scrollable is moved.
    window: Point,
    pressed: Option<(Point, Option<usize>)>,
    band: Option<Rectangle>,
    hovered: Option<usize>,
    click: Option<mouse::Click>,
    dragging: bool,
    over: Option<Option<usize>>,
    /// Copy or move, as the compositor and the keys held down decided.
    action: Option<DndAction>,
    /// Where it was let go. The data comes after the drag has left.
    let_go: Option<usize>,
    /// The file that was pressed.
    held: Option<PathBuf>,
}

const DRAG_AFTER: f32 = 8.0;

impl<'a, Message> Area<'a, Message> {
    pub fn new(
        items: Vec<(usize, Element<'a, Message>)>,
        geometry: Geometry,
        count: usize,
        drag_id: u128,
        on: impl Fn(AreaEvent) -> Message + 'a,
    ) -> Self {
        Self {
            items,
            height: geometry.height(count),
            geometry,
            count,
            drag_id,
            on: Box::new(on),
            drag: None,
            icon: None,
            path: None,
            band_color: Color::BLACK,
            tick: false,
        }
    }

    pub fn drag(
        mut self,
        path: impl Fn(usize) -> Option<PathBuf> + 'a,
        files: impl Fn(&Path) -> Files + 'a,
        icon: impl Fn(&Path) -> Element<'static, ()> + 'a,
    ) -> Self {
        self.path = Some(Box::new(path));
        self.drag = Some(Box::new(files));
        self.icon = Some(Box::new(icon));
        self
    }

    /// Empty space below the items also takes clicks and drops.
    pub fn min_height(mut self, height: f32) -> Self {
        self.height = self.height.max(height);
        self
    }

    pub fn band_color(mut self, c: Color) -> Self {
        self.band_color = c;
        self
    }

    /// Items have a tick mark in the upper left corner.
    pub fn tick(mut self, tick: bool) -> Self {
        self.tick = tick;
        self
    }

    fn hit(&self, p: Point) -> Option<usize> {
        self.geometry.hit(p, self.count)
    }

    fn in_corner(&self, p: Point, item: Option<usize>) -> bool {
        self.tick
            && item.is_some_and(|i| {
                let r = self.geometry.rect(i);
                p.x - r.x < 30.0 && p.y - r.y < 30.0
            })
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Area<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(|(_, e)| Tree::new(e)).collect()
    }

    fn diff(&mut self, tree: &mut Tree) {
        let mut items: Vec<_> = self.items.iter_mut().map(|(_, e)| e).collect();
        tree.diff_children(&mut items);
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let children = self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .map(|((i, e), tree)| {
                let r = self.geometry.rect(*i);
                e.as_widget_mut().layout(tree, renderer, &layout::Limits::new(Size::ZERO, r.size())).move_to(r.position())
            })
            .collect();
        layout::Node::with_children(Size::new(limits.max().width, self.height), children)
    }

    #[allow(clippy::too_many_lines)]
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let seen = bounds.intersection(viewport).unwrap_or_default();
        // The point among the items, and only while it is seen
        let point = cursor.position_over(seen).map(|p| p - Vector::new(bounds.x, bounds.y));

        match event {
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => state.mods = *m,
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                state.window = *position;
                if let Some((from, item)) = state.pressed
                    && let Some(now) = cursor.position().map(|p| p - Vector::new(bounds.x, bounds.y))
                {
                    let far = from.distance(now) > DRAG_AFTER;
                    if item.is_some() {
                        if far && let (Some(files), Some(path)) = (&self.drag, state.held.take()) {
                            let files = files(&path);
                            state.pressed = None;
                            if !files.paths.is_empty() {
                                state.dragging = true;
                                shell.publish((self.on)(AreaEvent::DragStart));
                                let icon = self.icon.as_ref().map(|f| {
                                    let e = f(&path);
                                    let s = e.as_widget().state();
                                    clipboard::IconSurface::new(e, s, Vector::new(-12.0, -12.0))
                                });
                                clipboard::start_dnd(
                                    clipboard,
                                    false,
                                    Some(clipboard::DndSource::Widget(cosmic::widget::Id::new("stowfold-drag"))),
                                    icon,
                                    Box::new(files),
                                    DndAction::Copy | DndAction::Move,
                                );
                            }
                        }
                    } else if far || state.band.is_some() {
                        let band = Rectangle::new(
                            Point::new(from.x.min(now.x), from.y.min(now.y)),
                            Size::new((from.x - now.x).abs(), (from.y - now.y).abs()),
                        );
                        state.band = Some(band);
                        let items = self.geometry.inside(band, self.count);
                        shell.publish((self.on)(AreaEvent::Band { items, mods: state.mods }));
                        shell.request_redraw();
                        shell.capture_event();
                    }
                }
                let over = point.and_then(|p| self.hit(p));
                if over != state.hovered && state.band.is_none() {
                    state.hovered = over;
                    shell.publish((self.on)(AreaEvent::Hover(over)));
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) if state.hovered.is_some() => {
                state.hovered = None;
                shell.publish((self.on)(AreaEvent::Hover(None)));
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                let Some(p) = point else { return };
                if shell.is_event_captured() {
                    return;
                }
                let item = self.hit(p);
                let event = match button {
                    mouse::Button::Left => {
                        let click = mouse::Click::new(p, mouse::Button::Left, state.click);
                        state.click = Some(click);
                        let corner = self.in_corner(p, item);
                        match item {
                            Some(i) if click.kind() == mouse::click::Kind::Double && !corner => {
                                state.pressed = None;
                                AreaEvent::Open(i)
                            }
                            _ => {
                                state.pressed = Some((p, item));
                                state.held = item.and_then(|i| self.path.as_ref()?(i));
                                AreaEvent::Press { item, mods: state.mods, corner }
                            }
                        }
                    }
                    mouse::Button::Right => AreaEvent::Menu { item, at: state.window },
                    mouse::Button::Middle => match item {
                        Some(i) => AreaEvent::Middle(i),
                        None => return,
                    },
                    mouse::Button::Back => AreaEvent::Back,
                    mouse::Button::Forward => AreaEvent::Forward,
                    mouse::Button::Other(_) => return,
                };
                shell.publish((self.on)(event));
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let band = state.band.take().is_some();
                if band {
                    shell.request_redraw();
                }
                if let Some((from, item)) = state.pressed.take()
                    && !band
                    && !self.in_corner(from, item)
                {
                    shell.publish((self.on)(AreaEvent::Release { item, mods: state.mods }));
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if state.mods.control() && point.is_some() => {
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. } => *y,
                };
                if y != 0.0 {
                    shell.publish((self.on)(AreaEvent::Zoom(y > 0.0)));
                }
                shell.capture_event();
            }
            Event::Dnd(DndEvent::Source(SourceEvent::Finished | SourceEvent::Cancelled)) if state.dragging => {
                state.dragging = false;
                shell.publish((self.on)(AreaEvent::DragEnd));
            }
            Event::Dnd(DndEvent::Offer(id, offer)) => {
                let mine = *id == Some(self.drag_id);
                match offer {
                    OfferEvent::Enter { x, y, .. } | OfferEvent::Motion { x, y } if mine => {
                        let p = Point::new(*x as f32, *y as f32) - Vector::new(bounds.x, bounds.y);
                        let over = Some(self.hit(p));
                        if over != state.over {
                            state.over = over;
                            shell.publish((self.on)(AreaEvent::DropHover(over)));
                        }
                        shell.capture_event();
                    }
                    OfferEvent::Leave | OfferEvent::LeaveDestination if state.over.is_some() => {
                        state.over = None;
                        shell.publish((self.on)(AreaEvent::DropHover(None)));
                    }
                    OfferEvent::SelectedAction(a) if mine => state.action = Some(*a),
                    OfferEvent::Drop if mine => state.let_go = state.over.flatten(),
                    OfferEvent::Data { data, mime_type } if mine => {
                        state.over = None;
                        let item = state.let_go.take();
                        shell.publish((self.on)(AreaEvent::Drop {
                            item,
                            mime: mime_type.clone(),
                            data: data.clone(),
                            action: state.action.take().unwrap_or(DndAction::Move),
                        }));
                        shell.capture_event();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<State>().dragging { mouse::Interaction::Grabbing } else { mouse::Interaction::None }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use cosmic::iced::advanced::Renderer as _;
        for (((_, e), tree), layout) in self.items.iter().zip(&tree.children).zip(layout.children()) {
            if layout.bounds().intersection(viewport).is_some() {
                e.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
            }
        }
        if let Some(band) = tree.state.downcast_ref::<State>().band {
            let b = layout.bounds();
            let Some(bounds) = (band + Vector::new(b.x, b.y)).intersection(viewport) else { return };
            renderer.with_layer(*viewport, |r| {
                r.fill_quad(
                    renderer::Quad {
                        bounds,
                        border: Border { color: self.band_color, width: 1.0, radius: 6.0.into() },
                        ..renderer::Quad::default()
                    },
                    Color { a: 0.16, ..self.band_color },
                );
            });
        }
    }

    fn drag_destinations(&self, _tree: &Tree, layout: Layout<'_>, _renderer: &Renderer, out: &mut clipboard::DndDestinationRectangles) {
        let b = layout.bounds();
        out.push(DndDestinationRectangle {
            id: self.drag_id,
            rectangle: cosmic::iced::clipboard::dnd::Rectangle {
                x: f64::from(b.x),
                y: f64::from(b.y),
                width: f64::from(b.width),
                height: f64::from(b.height),
            },
            mime_types: vec![uri::URI_LIST.into(), uri::GNOME.into()],
            actions: DndAction::Copy | DndAction::Move,
            preferred: DndAction::Move,
        });
    }
}

impl<'a, Message: 'a> From<Area<'a, Message>> for Element<'a, Message> {
    fn from(a: Area<'a, Message>) -> Self {
        Element::new(a)
    }
}
