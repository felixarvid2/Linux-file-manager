//! Tells where a part of the window is and how large it has become, and at
//! which point in the window the right or middle button was used on it.

use std::cell::Cell;

use cosmic::iced::advanced::widget::{Operation, Tree, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use cosmic::iced::{Event, Length, Point, Rectangle, Size, Vector};
use cosmic::{Element, Renderer, Theme};

pub struct Probe<'a, Message> {
    content: Element<'a, Message>,
    place: Option<&'a Cell<Rectangle>>,
    resized: Option<Message>,
    right: Option<Box<dyn Fn(Point) -> Message + 'a>>,
    middle: Option<Message>,
    moved: Vector,
}

#[derive(Default)]
struct State {
    window: Point,
    size: Size,
}

pub fn probe<'a, Message>(content: impl Into<Element<'a, Message>>) -> Probe<'a, Message> {
    Probe { content: content.into(), place: None, resized: None, right: None, middle: None, moved: Vector::ZERO }
}

impl<'a, Message> Probe<'a, Message> {
    /// Notes the place here every time it is drawn.
    pub fn place(mut self, cell: &'a Cell<Rectangle>) -> Self {
        self.place = Some(cell);
        self
    }

    /// Sent when the size has changed.
    pub fn resized(mut self, m: Message) -> Self {
        self.resized = Some(m);
        self
    }

    pub fn right(mut self, f: impl Fn(Point) -> Message + 'a) -> Self {
        self.right = Some(Box::new(f));
        self
    }

    /// Drawn a bit away from where it is, while it is on its way there.
    pub fn moved(mut self, by: Vector) -> Self {
        self.moved = by;
        self
    }

    pub fn middle(mut self, m: Message) -> Self {
        self.middle = Some(m);
        self
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Probe<'_, Message> {
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        let node = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(node.size(), vec![node])
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], inner(layout), renderer, op);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(&mut tree.children[0], event, inner(layout), cursor, renderer, clipboard, shell, viewport);
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        if let Some(cell) = self.place {
            cell.set(bounds);
        }
        if let Some(m) = &self.resized
            && state.size != bounds.size()
        {
            state.size = bounds.size();
            shell.publish(m.clone());
        }
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => state.window = *position,
            Event::Mouse(mouse::Event::ButtonPressed(b))
                if !shell.is_event_captured() && cursor.is_over(bounds.intersection(viewport).unwrap_or_default()) =>
            {
                let m = match b {
                    mouse::Button::Right => self.right.as_ref().map(|f| f(state.window)),
                    mouse::Button::Middle => self.middle.clone(),
                    _ => None,
                };
                if let Some(m) = m {
                    shell.publish(m);
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], inner(layout), cursor, viewport, renderer)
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
        if let Some(cell) = self.place {
            cell.set(layout.bounds());
        }
        let content = self.content.as_widget();
        if self.moved == Vector::ZERO {
            content.draw(&tree.children[0], renderer, theme, style, inner(layout), cursor, viewport);
        } else {
            use cosmic::iced::advanced::Renderer as _;
            let seen = *viewport - self.moved;
            renderer.with_translation(self.moved, |r| content.draw(&tree.children[0], r, theme, style, inner(layout), cursor, &seen));
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], inner(layout), renderer, viewport, translation)
    }

    fn drag_destinations(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        out: &mut cosmic::iced::advanced::clipboard::DndDestinationRectangles,
    ) {
        self.content.as_widget().drag_destinations(&tree.children[0], inner(layout), renderer, out);
    }
}

fn inner(layout: Layout<'_>) -> Layout<'_> {
    layout.children().next().unwrap_or(layout).with_virtual_offset(layout.virtual_offset())
}

impl<'a, Message: Clone + 'a> From<Probe<'a, Message>> for Element<'a, Message> {
    fn from(p: Probe<'a, Message>) -> Self {
        Element::new(p)
    }
}
