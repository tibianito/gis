//! Tool catalog.

use gpui_kit::assets::IconName;
use gpui_kit::{Hsla, Pixels, Point, SharedString, black, hsla, px};
use serde::{Deserialize, Serialize};

use crate::assets::{FILLED_ELLIPSE, FILLED_RECTANGLE};
use crate::drawing::pen::{Area, Fill, Pen, PenSetting};
use crate::drawing::stroke::{Shape, Stroke};
use crate::i18n::Texts;

/// The color of a thinner dot is hard to tell.
const MIN_COLOR_SAMPLE: Pixels = px(16.);

/// Shown for a moment after changing a setting with the mouse wheel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub position: Point<Pixels>,
    pub setting: PenSetting,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tool {
    /// Does not draw: clicks go through to the apps below.
    Pointer,
    /// Chooses finished strokes, to move and change them. See
    /// [`Selection`](crate::drawing::selection::Selection).
    Select,
    #[default]
    Pen,
    Highlighter,
    Line,
    Arrow,
    DoubleArrow,
    Rectangle,
    FilledRectangle,
    Ellipse,
    FilledEllipse,
    /// 1, 2, 3... in circles.
    Number,
    /// See [`Typing`](crate::drawing::typing::Typing).
    Text,
    /// See [`Spotlight`](crate::drawing::pen::Spotlight).
    Spotlight,
    Eraser,
}

impl Tool {
    pub const ALL: [Tool; 15] = [
        Tool::Pointer,
        Tool::Select,
        Tool::Pen,
        Tool::Highlighter,
        Tool::Line,
        Tool::Arrow,
        Tool::DoubleArrow,
        Tool::Rectangle,
        Tool::FilledRectangle,
        Tool::Ellipse,
        Tool::FilledEllipse,
        Tool::Number,
        Tool::Text,
        Tool::Spotlight,
        Tool::Eraser,
    ];

    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Pointer => "tool-pointer",
            Tool::Select => "tool-select",
            Tool::Pen => "tool-pen",
            Tool::Highlighter => "tool-highlighter",
            Tool::Line => "tool-line",
            Tool::Arrow => "tool-arrow",
            Tool::DoubleArrow => "tool-double-arrow",
            Tool::Rectangle => "tool-rectangle",
            Tool::FilledRectangle => "tool-filled-rectangle",
            Tool::Ellipse => "tool-ellipse",
            Tool::FilledEllipse => "tool-filled-ellipse",
            Tool::Number => "tool-number",
            Tool::Text => "tool-text",
            Tool::Spotlight => "tool-spotlight",
            Tool::Eraser => "tool-eraser",
        }
    }

    /// The stroke that starts when pressing the button at `position`, if it
    /// draws. Numbers follow the highest one in `others`, the strokes there are. There
    /// is none for a text, which is typed afterwards.
    pub fn start_stroke<'a>(
        self,
        position: Point<Pixels>,
        pen: &Pen,
        others: impl Iterator<Item = &'a Stroke>,
    ) -> Option<Stroke> {
        let shape = match self.shape()? {
            Shape::Number(_) => {
                let last = others.filter_map(Stroke::number).max();
                Shape::Number(last.unwrap_or(0).saturating_add(1))
            }
            Shape::Text => return None,
            Shape::Spotlight(_) => Shape::Spotlight(pen.spotlight.area),
            shape => shape,
        };
        let (color, width) = self.ink(pen);
        let stroke = Stroke::new(shape, position, color, width);
        let fill = match self {
            Tool::FilledRectangle | Tool::FilledEllipse => Fill::Solid,
            _ if self.has_inside() => pen.fill,
            _ => Fill::Empty,
        };
        let stroke = stroke.with_style(pen.style).with_fill(fill);
        Some(stroke.with_highlighter(self == Tool::Highlighter))
    }

    /// A dot that shows what the strokes are like, or how large the eraser is.
    pub fn sample(self, sample: Sample, pen: &Pen) -> Option<Stroke> {
        let (color, width) = match self {
            Tool::Pointer | Tool::Select | Tool::Spotlight => return None,
            Tool::Text => {
                let (color, size) = self.ink(pen);
                let letters = "Aa".into();
                return Some(Stroke::text(sample.position, color, size, letters, size));
            }
            // It can be seen on both light and dark backgrounds.
            Tool::Eraser => (hsla(0., 0., 0.5, 0.5), pen.eraser.diameter()),
            _ => self.ink(pen),
        };
        let width = match sample.setting {
            PenSetting::Width => width,
            PenSetting::Color | PenSetting::Opacity => width.max(MIN_COLOR_SAMPLE),
        };
        Some(Stroke::new(Shape::Freehand, sample.position, color, width))
    }

    /// The color and width of the strokes.
    pub fn ink(self, pen: &Pen) -> (Hsla, Pixels) {
        match self {
            // Lets what is underneath show through.
            Tool::Highlighter => (pen.hsla().opacity(0.4), pen.width.highlighter()),
            Tool::Number => (pen.hsla(), pen.width.number()),
            Tool::Text => (pen.hsla(), pen.width.text()),
            // The width is only for the eraser to touch its edge.
            Tool::Spotlight => (black().opacity(pen.spotlight.darkness.fraction()), px(2.)),
            _ => (pen.hsla(), pen.width.pixels()),
        }
    }

    /// Whether it makes a difference what there is inside.
    pub fn has_inside(self) -> bool {
        matches!(self, Tool::Rectangle | Tool::Ellipse)
    }

    pub fn draws(self) -> bool {
        self.shape().is_some()
    }

    /// Whether the color, the width and the opacity make a difference.
    pub fn uses_ink(self) -> bool {
        self.draws() && self != Tool::Spotlight
    }

    /// Whether the user can make pens that draw the same.
    pub fn can_be_pen(self) -> bool {
        let is_filled = matches!(self, Tool::FilledRectangle | Tool::FilledEllipse);
        self.uses_ink() && !is_filled && self != Tool::Text
    }

    /// The shape it traces, if it draws.
    pub fn shape(self) -> Option<Shape> {
        match self {
            Tool::Pointer | Tool::Select | Tool::Eraser => None,
            Tool::Pen | Tool::Highlighter => Some(Shape::Freehand),
            Tool::Line => Some(Shape::Line),
            Tool::Arrow => Some(Shape::Arrow),
            Tool::DoubleArrow => Some(Shape::DoubleArrow),
            Tool::Rectangle | Tool::FilledRectangle => Some(Shape::Rectangle),
            Tool::Ellipse | Tool::FilledEllipse => Some(Shape::Ellipse),
            Tool::Text => Some(Shape::Text),
            // The actual ones depend on other things: see `start_stroke`.
            Tool::Number => Some(Shape::Number(1)),
            Tool::Spotlight => Some(Shape::Spotlight(Area::default())),
        }
    }

    /// Its path among the assets.
    pub fn icon(self) -> SharedString {
        let icon = match self {
            Tool::Pointer => IconName::MousePointer2,
            Tool::Select => IconName::SquareDashedMousePointer,
            Tool::Pen => IconName::Pencil,
            Tool::Highlighter => IconName::Highlighter,
            Tool::Line => IconName::Slash,
            Tool::Arrow => IconName::MoveUpRight,
            Tool::DoubleArrow => IconName::MoveDiagonal,
            Tool::Rectangle => IconName::RectangleHorizontal,
            Tool::FilledRectangle => return FILLED_RECTANGLE.into(),
            Tool::Ellipse => IconName::Circle,
            Tool::FilledEllipse => return FILLED_ELLIPSE.into(),
            Tool::Number => IconName::Hash,
            Tool::Text => IconName::Type,
            Tool::Spotlight => IconName::Spotlight,
            Tool::Eraser => IconName::Eraser,
        };
        icon.path()
    }

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            Tool::Pointer => texts.pointer,
            Tool::Select => texts.select,
            Tool::Pen => texts.pen,
            Tool::Highlighter => texts.highlighter,
            Tool::Line => texts.line,
            Tool::Arrow => texts.arrow,
            Tool::DoubleArrow => texts.double_arrow,
            Tool::Rectangle => texts.rectangle,
            Tool::FilledRectangle => texts.filled_rectangle,
            Tool::Ellipse => texts.ellipse,
            Tool::FilledEllipse => texts.filled_ellipse,
            Tool::Number => texts.number,
            Tool::Text => texts.text,
            Tool::Spotlight => texts.spotlight,
            Tool::Eraser => texts.eraser,
        }
    }
}
