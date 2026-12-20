//! A stroke, either freehand or a shape: the mouse points and the lines that
//! they trace.

use std::f32::consts::{FRAC_PI_4, FRAC_PI_6, PI, TAU};
use std::sync::OnceLock;

use gpui_kit::*;

use crate::drawing::digits::Digits;
use crate::drawing::outline::Outline;
use crate::drawing::pen::{
    Area, Fill, LineStyle, Opacity, Pen, PenColor, PenSetting, PenWidth, lightness,
};
use crate::drawing::tools::Tool;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Freehand,
    Line,
    Arrow,
    DoubleArrow,
    Rectangle,
    Ellipse,
    /// In a filled circle, as wide as the stroke.
    Number(u32),
    /// Made with [`Stroke::text`]. Its letters are as large as the width.
    Text,
    /// Everything else gets painted.
    Spotlight(Area),
}

/// The one of the texts.
pub const FONT: &str = if cfg!(target_os = "macos") {
    "Helvetica"
} else {
    "Segoe UI"
};

/// For letters of `size`.
pub fn line_height(size: Pixels) -> Pixels {
    size * 1.33
}

/// From the top of a line to the bottom of most letters.
pub fn baseline(size: Pixels) -> Pixels {
    size * 1.08
}

#[derive(Clone, Debug, Default)]
struct Text {
    content: SharedString,
    /// The one of the longest line.
    width: Pixels,
}

/// A stroke is painted in layers, from the first to the last.
/// [`Stroke::trace`] gives the geometry of each one.
pub struct Layer {
    part: Part,
    pub ink: Ink,
    pub color: Hsla,
}

pub enum Ink {
    Fill,
    /// With round ends and joins.
    Line {
        width: Pixels,
        /// The lengths of each dash and of the gap after it, in times the width.
        /// None if it is solid.
        dashes: &'static [f32],
    },
    /// There is nothing to trace: see [`Stroke::lines`].
    Text,
}

#[derive(Clone, Copy)]
enum Part {
    Lines,
    Heads,
    /// What [`Part::Lines`] surrounds.
    Inside,
    /// The same, up to the outer side of the lines.
    Whole,
    Circle,
    Digits,
    /// Everything but the area of a spotlight.
    Around,
    Text,
}

/// Receives the lines of a stroke, to paint them with one graphics library or
/// another.
pub trait Tracer {
    fn move_to(&mut self, to: Point<Pixels>);
    fn line_to(&mut self, to: Point<Pixels>);
    fn curve_to(&mut self, to: Point<Pixels>, control: Point<Pixels>);
    fn ellipse(&mut self, center: Point<Pixels>, radii: Point<Pixels>);
    /// Goes back to the last `move_to`.
    fn close(&mut self);
}

/// What a press means, depending on the keys that are down and the previous one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PressMode {
    /// Any tool that draws erases instead, until the button is released.
    pub erase: bool,
    /// What was selected stays so.
    pub extend: bool,
    /// The second one of a double click.
    pub is_double: bool,
}

/// How to draw while dragging, depending on the keys that are down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DragMode {
    /// Shapes come out regular: a square, a circle, or a line or arrow at a
    /// multiple of 45°. Freehand goes on as a straight line, horizontal or vertical.
    pub constrain: bool,
    /// Rectangles and ellipses grow on both sides of where they start.
    pub from_center: bool,
    /// Shapes move along with the mouse, as they are. Freehand ignores it.
    pub is_moving: bool,
}

/// Makes everything this many times as large, but for `anchor`, which stays in place.
/// When negative, it goes to the other side.
#[derive(Clone, Copy, Debug)]
pub struct Resize {
    pub anchor: Point<Pixels>,
    pub x: f32,
    pub y: f32,
}

impl Resize {
    fn apply(self, position: Point<Pixels>) -> Point<Pixels> {
        let from = position - self.anchor;
        self.anchor + point(from.x * self.x, from.y * self.y)
    }
}

#[derive(Clone)]
pub struct Stroke {
    shape: Shape,
    color: Hsla,
    width: Pixels,
    style: LineStyle,
    fill: Fill,
    /// Drawn with the highlighter, which is wider and lets what is below show through.
    is_highlighter: bool,
    /// Only for [`Shape::Text`].
    text: Text,
    /// Where the button was pressed, unless the shape has been moved since.
    origin: Point<Pixels>,
    /// Only for shapes: where the mouse was the last time.
    mouse: Point<Pixels>,
    /// For freehand, the whole path; for the other shapes, the start and end
    /// points.
    points: Vec<Point<Pixels>>,
    /// Only for freehand: the points, by index, where a straight line starts or
    /// ends. The others are smoothed.
    corners: Vec<usize>,
    /// The corner where the straight line in progress starts.
    straight_from: Option<usize>,
    outline: OnceLock<Outline>,
}

impl Stroke {
    pub fn new(shape: Shape, start: Point<Pixels>, color: Hsla, width: Pixels) -> Self {
        Self {
            shape,
            color,
            width,
            style: LineStyle::Solid,
            fill: Fill::Empty,
            is_highlighter: false,
            text: Text::default(),
            origin: start,
            mouse: start,
            points: vec![start],
            corners: Vec::new(),
            straight_from: None,
            outline: OnceLock::new(),
        }
    }

    /// `position` is where the first line starts, halfway up, and `width` how long the
    /// longest one is.
    pub fn text(
        position: Point<Pixels>,
        color: Hsla,
        size: Pixels,
        content: SharedString,
        width: Pixels,
    ) -> Self {
        Self {
            text: Text { content, width },
            ..Self::new(Shape::Text, position, color, size)
        }
    }

    pub fn with_style(self, style: LineStyle) -> Self {
        Self { style, ..self }
    }

    /// It only makes a difference in rectangles and ellipses.
    pub fn with_fill(self, fill: Fill) -> Self {
        Self { fill, ..self }
    }

    pub fn with_highlighter(self, is_highlighter: bool) -> Self {
        Self {
            is_highlighter,
            ..self
        }
    }

    /// The one that draws strokes like this.
    pub fn tool(&self) -> Tool {
        match (self.shape, self.fill) {
            (Shape::Freehand, _) if self.is_highlighter => Tool::Highlighter,
            (Shape::Freehand, _) => Tool::Pen,
            (Shape::Line, _) => Tool::Line,
            (Shape::Arrow, _) => Tool::Arrow,
            (Shape::DoubleArrow, _) => Tool::DoubleArrow,
            (Shape::Rectangle, Fill::Solid) => Tool::FilledRectangle,
            (Shape::Rectangle, _) => Tool::Rectangle,
            (Shape::Ellipse, Fill::Solid) => Tool::FilledEllipse,
            (Shape::Ellipse, _) => Tool::Ellipse,
            (Shape::Number(_), _) => Tool::Number,
            (Shape::Text, _) => Tool::Text,
            (Shape::Spotlight(_), _) => Tool::Spotlight,
        }
    }

    /// With the color, the width or the opacity of `pen`. None if it is already like
    /// that, or if it has nothing to do with the pen.
    pub fn with_ink(&self, setting: PenSetting, pen: &Pen) -> Option<Self> {
        let tool = self.tool();
        let (color, width) = tool.ink(pen);
        let color = match setting {
            PenSetting::Color => Hsla {
                a: self.color.a,
                ..color
            },
            PenSetting::Opacity => self.color.alpha(color.a),
            PenSetting::Width => self.color,
        };
        let width = match setting {
            PenSetting::Width => width,
            _ => self.width,
        };
        let has_changed = color != self.color || width != self.width;
        if !has_changed || !tool.uses_ink() {
            return None;
        }
        let mut stroke = self.clone();
        stroke.text.width *= width / self.width;
        stroke.color = color;
        stroke.width = width;
        stroke.outline.take();
        Some(stroke)
    }

    /// The one that comes closest to drawing this, with the rest as in `pen`. None if
    /// it was not drawn with one.
    pub fn pen(&self, pen: &Pen) -> Option<Pen> {
        let tool = self.tool();
        if !tool.uses_ink() {
            return None;
        }
        let whole = tool.ink(&Pen::default()).0.a;
        let widths = (0..PenWidth::COUNT).map(PenWidth::at);
        let distance = |width: &PenWidth| {
            let pen = Pen {
                width: *width,
                ..Pen::default()
            };
            f32::from((tool.ink(&pen).1 - self.width).abs())
        };
        let width = widths.min_by(|a, b| distance(a).total_cmp(&distance(b)));
        Some(Pen {
            color: PenColor::Custom,
            rgb: self.color.into(),
            width: width.unwrap_or_default(),
            opacity: Opacity::new(self.color.a / whole * 100.),
            ..*pen
        })
    }

    pub fn moved(&self, by: Point<Pixels>) -> Self {
        self.map(|position| position + by)
    }

    /// The lines are as wide as before, except in numbers and texts, which have to be
    /// resized by the same amount both ways.
    pub fn resized(&self, resize: Resize) -> Self {
        let mut stroke = self.map(|position| resize.apply(position));
        if self.is_proportional() {
            stroke.width *= resize.x;
            stroke.text.width *= resize.x;
        }
        stroke
    }

    /// Moves one of its [`ends`](Self::ends). With `constrain`, the line is left at a
    /// multiple of 45°.
    pub fn with_end(&self, is_start: bool, by: Point<Pixels>, constrain: bool) -> Self {
        let mut stroke = self.clone();
        let Some([start, end]) = self.ends() else {
            return stroke;
        };
        let (fixed, moved) = if is_start { (end, start) } else { (start, end) };
        let moved = match constrain {
            true => snap_angle(fixed, moved + by),
            false => moved + by,
        };
        // If not, there would be nothing left to see.
        if moved != fixed {
            stroke.points = match is_start {
                true => vec![moved, fixed],
                false => vec![fixed, moved],
            };
            stroke.outline.take();
        }
        stroke
    }

    fn map(&self, map: impl Fn(Point<Pixels>) -> Point<Pixels>) -> Self {
        Self {
            origin: map(self.origin),
            mouse: map(self.mouse),
            points: self.points.iter().copied().map(map).collect(),
            corners: self.corners.clone(),
            text: self.text.clone(),
            outline: OnceLock::new(),
            ..*self
        }
    }

    /// Of a line, with arrow heads or without them.
    pub fn ends(&self) -> Option<[Point<Pixels>; 2]> {
        match (self.shape, &self.points[..]) {
            (Shape::Line | Shape::Arrow | Shape::DoubleArrow, &[start, end]) => Some([start, end]),
            _ => None,
        }
    }

    /// Whether its size is its width.
    pub fn is_proportional(&self) -> bool {
        matches!(self.shape, Shape::Number(_) | Shape::Text)
    }

    /// What it covers, approximately.
    pub fn bounds(&self) -> Bounds<Pixels> {
        let outline = self.outline().bounds();
        match self.shape {
            Shape::Text => outline,
            _ => outline.dilate(self.width / 2.),
        }
    }

    /// The same, without the width of the lines: what [`resized`](Self::resized)
    /// changes.
    pub fn content_bounds(&self) -> Bounds<Pixels> {
        match self.shape {
            Shape::Number(_) => self.bounds(),
            Shape::Arrow | Shape::DoubleArrow => Outline::new(self.points.iter().copied()).bounds(),
            _ => self.outline().bounds(),
        }
    }

    /// Takes the stroke to `position`. Returns `false` if nothing changes.
    pub fn drag_to(&mut self, position: Point<Pixels>, mode: DragMode) -> bool {
        let changed = match self.shape {
            Shape::Freehand => self.extend_to(position, mode.constrain),
            Shape::Number(_) | Shape::Text => {
                std::mem::replace(&mut self.points[0], position) != position
            }
            _ => self.reshape_to(position, mode),
        };
        if changed {
            self.outline.take();
        }
        changed
    }

    fn extend_to(&mut self, position: Point<Pixels>, straight: bool) -> bool {
        let last = self.points.len() - 1;
        // What is added replaces everything after this point.
        let (from, position) = if straight {
            let from = *self.straight_from.get_or_insert_with(|| {
                self.corners.push(last);
                last
            });
            (from, snap_axis(self.points[from], position))
        } else {
            if self.straight_from.take().is_some() {
                self.corners.push(last);
            }
            (last, position)
        };
        if self.points[last] == position {
            return false;
        }
        self.points.truncate(from + 1);
        if self.points[from] != position {
            self.points.push(position);
        }
        true
    }

    fn reshape_to(&mut self, position: Point<Pixels>, mode: DragMode) -> bool {
        let moved = position - std::mem::replace(&mut self.mouse, position);
        if mode.is_moving {
            self.origin += moved;
        }
        let origin = self.origin;
        let end = match self.shape {
            Shape::Line | Shape::Arrow | Shape::DoubleArrow if mode.constrain => {
                snap_angle(origin, position)
            }
            _ if mode.constrain && self.is_closed() => snap_square(origin, position),
            _ => position,
        };
        let start = if mode.from_center && self.is_closed() {
            origin + (origin - end)
        } else {
            origin
        };
        let points = [start, end];
        if self.points == points || (self.points == [origin] && end == origin) {
            return false;
        }
        self.points = points.to_vec();
        true
    }

    /// Whether what is drawn ends where the mouse is.
    pub fn follows_mouse(&self) -> bool {
        self.is_freehand() && self.straight_from.is_none()
    }

    pub fn is_freehand(&self) -> bool {
        self.shape == Shape::Freehand
    }

    fn is_closed(&self) -> bool {
        matches!(
            self.shape,
            Shape::Rectangle | Shape::Ellipse | Shape::Spotlight(_)
        )
    }

    /// The one it shows, if it is a number.
    pub fn number(&self) -> Option<u32> {
        match self.shape {
            Shape::Number(number) => Some(number),
            _ => None,
        }
    }

    pub fn is_spotlight(&self) -> bool {
        matches!(self.shape, Shape::Spotlight(_))
    }

    /// The lines of a text, each one with its top left corner.
    pub fn lines(&self) -> impl Iterator<Item = (Point<Pixels>, &str)> {
        let height = line_height(self.width);
        let top = self.points[0] - point(px(0.), height / 2.);
        let lines = self.text.content.split('\n').enumerate();
        lines.map(move |(i, line)| (top + point(px(0.), height * i as f32), line))
    }

    /// A click without dragging leaves a dot when freehand, or a number, but not a
    /// shape.
    pub fn is_empty(&self) -> bool {
        if self.shape == Shape::Text {
            return self.text.content.trim().is_empty();
        }
        let needs_dragging = !self.is_freehand() && self.number().is_none();
        needs_dragging && self.points.last() == self.points.first()
    }

    /// The position, as in [`text`](Self::text), and what it says, if it is a text.
    pub fn as_text(&self) -> Option<(Point<Pixels>, &SharedString)> {
        (self.shape == Shape::Text).then_some((self.points[0], &self.text.content))
    }

    pub fn color(&self) -> Hsla {
        self.color
    }

    pub fn width(&self) -> Pixels {
        self.width
    }

    /// See [`Ink::Line`].
    pub fn dashes(&self) -> &'static [f32] {
        self.style.dashes()
    }

    /// Whether an eraser of radius `radius` touches the stroke on its way from
    /// `from` to `to`. The inside of rectangles and ellipses only counts if it is
    /// painted.
    pub fn is_touched(&self, from: Point<Pixels>, to: Point<Pixels>, radius: Pixels) -> bool {
        let outline = self.outline();
        let is_text = self.shape == Shape::Text;
        let is_filled = is_text || (self.is_closed() && self.fill != Fill::Empty);
        // Its outline already goes around all of it.
        let width = if is_text { px(0.) } else { self.width };
        outline.is_near(from, to, (radius + width / 2.).into())
            || (is_filled && (outline.contains(from) || outline.contains(to)))
    }

    fn outline(&self) -> &Outline {
        self.outline.get_or_init(|| self.build_outline())
    }

    fn build_outline(&self) -> Outline {
        let start = self.points[0];
        let end = *self.points.last().unwrap_or(&start);
        match self.shape {
            Shape::Freehand | Shape::Number(_) => Outline::new(self.points.iter().copied()),
            Shape::Line => Outline::new([start, end]),
            Shape::Arrow | Shape::DoubleArrow => {
                let heads = self.heads();
                // The shaft is gone through again between one head and the other.
                let heads = heads.flat_map(|[left, tip, right]| [tip, left, tip, right, tip]);
                Outline::new([start, end].into_iter().chain(heads))
            }
            Shape::Text => {
                let height = line_height(self.width);
                let top = start - point(px(0.), height / 2.);
                let height = height * self.text.content.split('\n').count() as f32;
                rectangle(top, top + point(self.text.width, height))
            }
            Shape::Rectangle | Shape::Spotlight(Area::Rectangle) => rectangle(start, end),
            Shape::Ellipse | Shape::Spotlight(Area::Ellipse) => {
                const SIDES: usize = 64;
                let center = midpoint(start, end);
                let radii = (end - start) / 2.;
                Outline::new((0..=SIDES).map(|i| {
                    // The last one is exactly the first.
                    let (sin, cos) = ((i % SIDES) as f32 * TAU / SIDES as f32).sin_cos();
                    point(center.x + radii.x * cos, center.y + radii.y * sin)
                }))
            }
        }
    }

    /// What a click without dragging leaves when freehand: a filled circle as
    /// wide as the stroke, with this center.
    pub fn dot(&self) -> Option<Point<Pixels>> {
        match self.points[..] {
            [center] if self.is_freehand() => Some(center),
            _ => None,
        }
    }

    /// What to paint. There is nothing if it is empty.
    pub fn layers(&self) -> Vec<Layer> {
        let color = self.color;
        let layer = |part, ink, color| Layer { part, ink, color };
        let lines = |part, dashes| {
            let width = self.width;
            layer(part, Ink::Line { width, dashes }, color)
        };
        if self.is_empty() {
            return Vec::new();
        }
        if self.dot().is_some() {
            return vec![layer(Part::Circle, Ink::Fill, color)];
        }
        match self.shape {
            Shape::Number(_) => {
                let ink = Ink::Line {
                    width: self.digits().thickness(),
                    dashes: &[],
                };
                vec![
                    layer(Part::Circle, Ink::Fill, color),
                    layer(Part::Digits, ink, readable_on(color)),
                ]
            }
            Shape::Text => vec![layer(Part::Text, Ink::Text, color)],
            Shape::Spotlight(_) => vec![layer(Part::Around, Ink::Fill, color)],
            // An arrow head made of dashes would not look like one.
            Shape::Arrow | Shape::DoubleArrow if !self.dashes().is_empty() => {
                vec![lines(Part::Lines, self.dashes()), lines(Part::Heads, &[])]
            }
            Shape::Rectangle | Shape::Ellipse if self.fill == Fill::Solid => {
                vec![layer(Part::Whole, Ink::Fill, color)]
            }
            Shape::Rectangle | Shape::Ellipse if self.fill == Fill::Tinted => vec![
                layer(Part::Inside, Ink::Fill, color.opacity(TINT)),
                lines(Part::Lines, self.dashes()),
            ],
            _ => vec![lines(Part::Lines, self.dashes())],
        }
    }

    /// Traces one of the [`layers`](Self::layers).
    pub fn trace(&self, layer: &Layer, tracer: &mut impl Tracer) {
        let start = self.points[0];
        let end = self.points[self.points.len() - 1];
        let radius = self.width / 2.;
        match layer.part {
            Part::Circle => tracer.ellipse(start, point(radius, radius)),
            Part::Digits => self.digits().trace(start, tracer),
            Part::Text => {}
            Part::Around => self.trace_around(tracer),
            Part::Heads => self.trace_heads(tracer),
            // Nothing is left inside.
            Part::Inside if start.x == end.x || start.y == end.y => {}
            Part::Whole => {
                let min = point(start.x.min(end.x), start.y.min(end.y));
                let max = point(start.x.max(end.x), start.y.max(end.y));
                if self.shape == Shape::Ellipse {
                    let radii = (max - min) / 2. + point(radius, radius);
                    tracer.ellipse(midpoint(min, max), radii);
                } else {
                    trace_round_rectangle(min, max, radius, tracer);
                }
            }
            Part::Lines | Part::Inside => self.trace_lines(tracer),
        }
    }

    fn trace_lines(&self, tracer: &mut impl Tracer) {
        let [start, rest @ ..] = &self.points[..] else {
            return;
        };
        let [middle @ .., end] = rest else { return };
        let (start, end) = (*start, *end);
        match self.shape {
            Shape::Freehand => {
                tracer.move_to(start);
                // Curves through the midpoints, with each actual point as the
                // control: they smooth the corners between mouse samples.
                for (i, (&control, &next)) in middle.iter().zip(&rest[1..]).enumerate() {
                    // `middle` starts at the second point.
                    if self.corners.contains(&(i + 1)) {
                        tracer.line_to(control);
                    } else {
                        tracer.curve_to(midpoint(control, next), control);
                    }
                }
                tracer.line_to(end);
            }
            Shape::Arrow | Shape::DoubleArrow => {
                tracer.move_to(start);
                tracer.line_to(end);
                // In the same path if it can be, so that a translucent arrow is
                // not darker where they meet.
                if self.dashes().is_empty() {
                    self.trace_heads(tracer);
                }
            }
            Shape::Line => {
                tracer.move_to(start);
                tracer.line_to(end);
            }
            Shape::Rectangle => {
                tracer.move_to(start);
                tracer.line_to(point(end.x, start.y));
                tracer.line_to(end);
                tracer.line_to(point(start.x, end.y));
                tracer.close();
            }
            // So flat that its arcs would have no radius.
            Shape::Ellipse if start.x == end.x || start.y == end.y => {
                tracer.move_to(start);
                tracer.line_to(end);
            }
            Shape::Ellipse => {
                let radii = point((end.x - start.x).abs() / 2., (end.y - start.y).abs() / 2.);
                tracer.ellipse(midpoint(start, end), radii);
            }
            // They have no lines.
            Shape::Number(_) | Shape::Text | Shape::Spotlight(_) => {}
        }
    }

    /// What is inside both figures is left out, as fills go by the even-odd rule.
    fn trace_around(&self, tracer: &mut impl Tracer) {
        /// Beyond any display.
        const FAR: Pixels = px(20_000.);
        /// Of the corners.
        const RADIUS: Pixels = px(8.);
        tracer.move_to(point(-FAR, -FAR));
        tracer.line_to(point(FAR, -FAR));
        tracer.line_to(point(FAR, FAR));
        tracer.line_to(point(-FAR, FAR));
        tracer.close();

        let start = self.points[0];
        let end = self.points[self.points.len() - 1];
        let min = point(start.x.min(end.x), start.y.min(end.y));
        let max = point(start.x.max(end.x), start.y.max(end.y));
        let half = (max - min) / 2.;
        // Nothing is left inside.
        if half.x <= px(0.) || half.y <= px(0.) {
            return;
        }
        if self.shape == Shape::Spotlight(Area::Ellipse) {
            tracer.ellipse(midpoint(min, max), half);
        } else {
            let radius = RADIUS.min(half.x).min(half.y);
            let inset = point(radius, radius);
            trace_round_rectangle(min + inset, max - inset, radius, tracer);
        }
    }

    fn trace_heads(&self, tracer: &mut impl Tracer) {
        for [left, tip, right] in self.heads() {
            tracer.move_to(left);
            tracer.line_to(tip);
            tracer.line_to(right);
        }
    }

    /// The tip of each arrow head, between the ends of its barbs.
    fn heads(&self) -> impl Iterator<Item = [Point<Pixels>; 3]> {
        let start = self.points[0];
        let end = self.points[self.points.len() - 1];
        // How much of the shaft each one can take.
        let (count, share) = match self.shape {
            Shape::Arrow => (1, 1.),
            Shape::DoubleArrow => (2, 0.35),
            _ => (0, 1.),
        };
        let width = self.width;
        let shafts = [(start, end), (end, start)].into_iter().take(count);
        shafts.map(move |(from, tip)| {
            let [left, right] = arrow_head(from, tip, width, share);
            [left, tip, right]
        })
    }

    fn digits(&self) -> Digits {
        Digits::new(self.number().unwrap_or_default(), self.width)
    }
}

/// How opaque [`Fill::Tinted`] is.
const TINT: f32 = 0.25;

/// Black or white, as translucent as `color`.
fn readable_on(color: Hsla) -> Hsla {
    let digits = if lightness(color) > 0.65 {
        black()
    } else {
        white()
    };
    digits.opacity(color.a)
}

/// What a rectangle from `min` to `max` covers when its lines are twice as wide as
/// `radius`.
fn trace_round_rectangle(
    min: Point<Pixels>,
    max: Point<Pixels>,
    radius: Pixels,
    tracer: &mut impl Tracer,
) {
    let (left, top) = (min.x - radius, min.y - radius);
    let (right, bottom) = (max.x + radius, max.y + radius);
    tracer.move_to(point(min.x, top));
    tracer.line_to(point(max.x, top));
    tracer.curve_to(point(right, min.y), point(right, top));
    tracer.line_to(point(right, max.y));
    tracer.curve_to(point(max.x, bottom), point(right, bottom));
    tracer.line_to(point(min.x, bottom));
    tracer.curve_to(point(left, max.y), point(left, bottom));
    tracer.line_to(point(left, min.y));
    tracer.curve_to(point(min.x, top), point(left, top));
    tracer.close();
}

fn rectangle(start: Point<Pixels>, end: Point<Pixels>) -> Outline {
    Outline::new([
        start,
        point(end.x, start.y),
        end,
        point(start.x, end.y),
        start,
    ])
}

fn midpoint(a: Point<Pixels>, b: Point<Pixels>) -> Point<Pixels> {
    point((a.x + b.x) / 2., (a.y + b.y) / 2.)
}

/// The ends of the two barbs, at 30° from the shaft and never longer than its
/// `share`.
fn arrow_head(
    start: Point<Pixels>,
    end: Point<Pixels>,
    width: Pixels,
    share: f32,
) -> [Point<Pixels>; 2] {
    let (length, angle) = to_polar(start, end);
    let size = (f32::from(width) * 4.).max(14.).min(length * share);
    [-1., 1.].map(|side: f32| from_polar(end, size, angle + PI + side * FRAC_PI_6))
}

/// Along the axis it has moved the most on.
fn snap_axis(start: Point<Pixels>, end: Point<Pixels>) -> Point<Pixels> {
    if (end.x - start.x).abs() >= (end.y - start.y).abs() {
        point(end.x, start.y)
    } else {
        point(start.x, end.y)
    }
}

fn snap_angle(start: Point<Pixels>, end: Point<Pixels>) -> Point<Pixels> {
    let (length, angle) = to_polar(start, end);
    from_polar(start, length, (angle / FRAC_PI_4).round() * FRAC_PI_4)
}

/// The side is the longer of the two, keeping the drag direction.
fn snap_square(start: Point<Pixels>, end: Point<Pixels>) -> Point<Pixels> {
    let (dx, dy) = (f32::from(end.x - start.x), f32::from(end.y - start.y));
    let side = dx.abs().max(dy.abs());
    point(
        start.x + px(side.copysign(dx)),
        start.y + px(side.copysign(dy)),
    )
}

fn to_polar(origin: Point<Pixels>, to: Point<Pixels>) -> (f32, f32) {
    let (dx, dy) = (f32::from(to.x - origin.x), f32::from(to.y - origin.y));
    (dx.hypot(dy), dy.atan2(dx))
}

fn from_polar(origin: Point<Pixels>, length: f32, angle: f32) -> Point<Pixels> {
    point(
        origin.x + px(length * angle.cos()),
        origin.y + px(length * angle.sin()),
    )
}

#[cfg(test)]
mod tests {
    // No globs: `gpui_kit::*` brings its own `test`, which would shadow
    // `#[test]`.
    use super::{DragMode, Shape, Stroke, Tracer, arrow_head};
    use crate::drawing::pen::{Fill, Opacity, Pen, PenSetting, PenWidth, Rgb};
    use crate::drawing::tools::Tool;
    use gpui_kit::{Hsla, Pixels, Point, black, point, px, white};

    const SHAPES: [Shape; 5] = [
        Shape::Line,
        Shape::Arrow,
        Shape::DoubleArrow,
        Shape::Rectangle,
        Shape::Ellipse,
    ];

    const PLAIN: DragMode = DragMode {
        constrain: false,
        from_center: false,
        is_moving: false,
    };
    const SHIFT: DragMode = DragMode {
        constrain: true,
        ..PLAIN
    };
    const ALT: DragMode = DragMode {
        from_center: true,
        ..PLAIN
    };

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn stroke(shape: Shape) -> Stroke {
        Stroke::new(shape, at(10., 10.), black(), px(4.))
    }

    /// Where a shape starting at (10, 10) ends when dragged with Shift.
    fn constrained_end(shape: Shape, to: Point<Pixels>) -> (f32, f32) {
        let mut stroke = stroke(shape);
        stroke.drag_to(to, SHIFT);
        let end = stroke.points[1];
        (f32::from(end.x).round(), f32::from(end.y).round())
    }

    #[test]
    fn a_click_leaves_a_freehand_dot_but_not_a_shape() {
        assert_eq!(stroke(Shape::Freehand).dot(), Some(at(10., 10.)));
        assert!(!stroke(Shape::Freehand).is_empty());
        for shape in SHAPES {
            assert_eq!(stroke(shape).dot(), None, "{shape:?}");
            assert!(stroke(shape).is_empty(), "{shape:?}");
        }
    }

    #[test]
    fn ignores_repeated_points() {
        let mut stroke = stroke(Shape::Freehand);
        assert!(!stroke.drag_to(at(10., 10.), PLAIN));
        assert!(stroke.drag_to(at(20., 10.), PLAIN));
        assert_eq!(stroke.points.len(), 2);
    }

    #[test]
    fn shapes_only_keep_start_and_end() {
        for shape in SHAPES {
            let mut stroke = stroke(shape);
            stroke.drag_to(at(50., 50.), PLAIN);
            stroke.drag_to(at(90., 30.), PLAIN);
            assert_eq!(stroke.points, [at(10., 10.), at(90., 30.)]);
        }
    }

    /// Whether an eraser of radius 5 touches a shape from (10, 10) to (110,
    /// 60).
    fn touched(shape: Shape, from: Point<Pixels>, to: Point<Pixels>) -> bool {
        let mut stroke = stroke(shape);
        stroke.drag_to(at(110., 60.), PLAIN);
        stroke.is_touched(from, to, px(5.))
    }

    #[test]
    fn the_eraser_touches_the_edge_of_shapes_and_not_their_inside() {
        let center = at(60., 35.);
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let top = at(60., 10.);
            assert!(touched(shape, top, top), "{shape:?}");
            assert!(!touched(shape, center, center), "{shape:?}");
        }
        let corner = at(110., 10.);
        assert!(touched(Shape::Rectangle, corner, corner));
        assert!(!touched(Shape::Ellipse, corner, corner));
        assert!(touched(Shape::Arrow, center, center));
        assert!(!touched(Shape::Arrow, corner, corner));
    }

    #[test]
    fn the_eraser_touches_the_inside_if_it_is_painted() {
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            for fill in Fill::ALL {
                let mut stroke = stroke(shape).with_fill(fill);
                stroke.drag_to(at(210., 110.), PLAIN);
                let touched = |x, y| stroke.is_touched(at(x, y), at(x, y), px(5.));
                assert_eq!(touched(110., 60.), fill != Fill::Empty, "{shape:?}");
                assert!(!touched(230., 60.) && !touched(110., 130.), "{shape:?}");
            }
        }
    }

    #[test]
    fn both_ends_of_a_double_arrow_can_be_erased() {
        for (shape, expected) in [(Shape::Arrow, false), (Shape::DoubleArrow, true)] {
            let mut arrow = stroke(shape);
            arrow.drag_to(at(110., 10.), PLAIN);
            let touched = |point| arrow.is_touched(point, point, px(1.));
            assert!(touched(at(97., 17.)), "{shape:?}");
            assert_eq!(touched(at(23., 17.)), expected, "{shape:?}");
            assert!(!touched(at(60., 17.)), "{shape:?}");
        }
    }

    #[test]
    fn numbers_go_where_the_mouse_goes() {
        let mut number = stroke(Shape::Number(12));
        assert!(!number.is_empty(), "a click is enough");
        for mode in [PLAIN, SHIFT, ALT] {
            assert!(!number.drag_to(number.points[0], mode));
            assert!(number.drag_to(number.points[0] + at(5., 2.), mode));
        }
        assert_eq!(number.points, [at(25., 16.)]);
        assert_eq!(number.number(), Some(12));
    }

    #[test]
    fn digits_can_be_read_and_stay_in_the_circle() {
        let digits = |color: Hsla| Stroke::new(Shape::Number(1), at(0., 0.), color, px(30.));
        assert_eq!(digits(black()).layers()[1].color, white());
        assert_eq!(digits(white()).layers()[1].color, black());

        for number in [1, 20, 88, 100, 12345] {
            let stroke = Stroke::new(Shape::Number(number), at(0., 0.), black(), px(100.));
            let mut lines = Lines::default();
            stroke.trace(&stroke.layers()[1], &mut lines);
            for end in lines.0 {
                assert!(f32::from(end.x).hypot(end.y.into()) < 40., "{number}");
            }
        }
    }

    #[test]
    fn the_eraser_does_not_skip_strokes_when_moving_fast() {
        // Crosses the line from side to side between two mouse events.
        assert!(touched(Shape::Freehand, at(60., -500.), at(60., 500.)));
        assert!(!touched(Shape::Freehand, at(200., -500.), at(200., 500.)));
    }

    #[test]
    fn the_eraser_touches_a_single_dot_counting_its_width() {
        // Eraser radius of 5 plus 2 for half the width.
        let dot = stroke(Shape::Freehand);
        assert!(dot.is_touched(at(16., 10.), at(16., 10.), px(5.)));
        assert!(!dot.is_touched(at(18., 10.), at(18., 10.), px(5.)));
    }

    #[test]
    fn shift_makes_squares_and_circles_in_the_drag_direction() {
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            assert_eq!(constrained_end(shape, at(50., 20.)), (50., 50.));
            assert_eq!(constrained_end(shape, at(0., 40.)), (-20., 40.));
        }
    }

    #[test]
    fn alt_draws_from_the_center() {
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            let mut stroke = stroke(shape);
            stroke.drag_to(at(30., 15.), ALT);
            assert_eq!(stroke.points, [at(-10., 5.), at(30., 15.)]);
            // Along with Shift, the same on every side.
            let both = DragMode {
                constrain: true,
                from_center: true,
                ..PLAIN
            };
            stroke.drag_to(at(30., 15.), both);
            assert_eq!(stroke.points, [at(-10., -10.), at(30., 30.)]);
            // It can be released halfway.
            assert!(stroke.drag_to(at(30., 15.), PLAIN));
            assert_eq!(stroke.points, [at(10., 10.), at(30., 15.)]);
            stroke.drag_to(at(10., 10.), ALT);
            assert!(stroke.is_empty());
        }
        let mut arrow = stroke(Shape::Arrow);
        arrow.drag_to(at(30., 15.), ALT);
        assert_eq!(arrow.points, [at(10., 10.), at(30., 15.)]);
    }

    #[test]
    fn space_moves_shapes() {
        let moving = |mode| DragMode {
            is_moving: true,
            ..mode
        };
        for shape in [Shape::Arrow, Shape::Rectangle, Shape::Ellipse] {
            let mut stroke = stroke(shape);
            stroke.drag_to(at(30., 15.), PLAIN);
            assert!(stroke.drag_to(at(35., 5.), moving(PLAIN)));
            assert!(!stroke.drag_to(at(35., 5.), moving(PLAIN)));
            assert_eq!(stroke.points, [at(15., 0.), at(35., 5.)]);
            // It goes on from there.
            stroke.drag_to(at(50., 50.), PLAIN);
            assert_eq!(stroke.points, [at(15., 0.), at(50., 50.)]);
        }

        // The size does not change with the other keys either.
        for mode in [SHIFT, ALT] {
            let mut stroke = stroke(Shape::Rectangle);
            stroke.drag_to(at(30., 15.), mode);
            let size = stroke.points[1] - stroke.points[0];
            let end = stroke.points[1];
            stroke.drag_to(at(130., 215.), moving(mode));
            assert_eq!(stroke.points[1] - stroke.points[0], size);
            assert_eq!(stroke.points[1], end + at(100., 200.));
        }

        let mut freehand = stroke(Shape::Freehand);
        freehand.drag_to(at(30., 15.), moving(PLAIN));
        assert_eq!(freehand.points, [at(10., 10.), at(30., 15.)]);
    }

    #[test]
    fn shift_makes_freehand_horizontal_or_vertical() {
        let mut stroke = stroke(Shape::Freehand);
        for (to, end) in [
            (at(50., 15.), at(50., 10.)),
            (at(-40., 30.), at(-40., 10.)),
            (at(30., 90.), at(10., 90.)),
            (at(60., 12.), at(60., 10.)),
        ] {
            assert!(stroke.drag_to(to, SHIFT));
            assert_eq!(stroke.points, [at(10., 10.), end]);
        }
        // Back to the start, it is a dot again.
        assert!(stroke.drag_to(at(10., 10.), SHIFT));
        assert_eq!(stroke.dot(), Some(at(10., 10.)));
    }

    #[test]
    fn shift_can_be_pressed_and_released_halfway() {
        let mut stroke = stroke(Shape::Freehand);
        stroke.drag_to(at(20., 20.), PLAIN);
        assert!(stroke.follows_mouse());
        stroke.drag_to(at(60., 25.), SHIFT);
        stroke.drag_to(at(90., 25.), SHIFT);
        assert!(!stroke.follows_mouse());
        stroke.drag_to(at(95., 40.), PLAIN);
        stroke.drag_to(at(99., 60.), PLAIN);
        assert!(stroke.follows_mouse());
        let freehand_and_back = [
            at(10., 10.),
            at(20., 20.),
            at(90., 20.),
            at(95., 40.),
            at(99., 60.),
        ];
        assert_eq!(stroke.points, freehand_and_back);

        // The straight line is not smoothed.
        let mut lines = Lines::default();
        stroke.trace(&stroke.layers()[0], &mut lines);
        assert_eq!(lines.0, [at(20., 20.), at(90., 20.), at(99., 60.)]);
    }

    /// The ends of the straight lines of a stroke.
    #[derive(Default)]
    struct Lines(Vec<Point<Pixels>>);

    impl Tracer for Lines {
        fn move_to(&mut self, _: Point<Pixels>) {}

        fn line_to(&mut self, to: Point<Pixels>) {
            self.0.push(to);
        }

        fn curve_to(&mut self, _: Point<Pixels>, _: Point<Pixels>) {}

        fn ellipse(&mut self, _: Point<Pixels>, _: Point<Pixels>) {}

        fn close(&mut self) {}
    }

    #[test]
    fn shift_straightens_arrows() {
        assert_eq!(constrained_end(Shape::Arrow, at(110., 15.)), (110., 10.));
        assert_eq!(constrained_end(Shape::Arrow, at(12., 60.)), (10., 60.));
        let (x, y) = constrained_end(Shape::Arrow, at(60., 55.));
        assert_eq!(x, y);
    }

    #[test]
    fn the_barbs_are_behind_the_tip_and_on_each_side() {
        let [a, b] = arrow_head(at(0., 0.), at(100., 0.), px(4.), 1.);
        assert!(a.x < px(100.) && b.x < px(100.));
        assert!((f32::from(a.y) + f32::from(b.y)).abs() < 0.01);
        assert!(a.y != b.y);
    }

    #[test]
    fn the_ink_can_change_afterwards() {
        let pen = Pen {
            opacity: Opacity::new(50.),
            width: PenWidth::THICK,
            ..Pen::default()
        };
        let blue = Pen {
            rgb: Rgb::BLUE,
            ..Pen::default()
        };
        for tool in Tool::ALL.into_iter().filter(|tool| tool.uses_ink()) {
            let stroke = match tool.start_stroke(at(0., 0.), &pen, std::iter::empty()) {
                Some(stroke) => stroke,
                None => {
                    let (color, size) = tool.ink(&pen);
                    Stroke::text(at(0., 0.), color, size, "a".into(), px(30.))
                }
            };
            assert_eq!(stroke.tool(), tool);
            assert_eq!(stroke.pen(&Pen::default()), Some(pen), "{tool:?}");
            assert!(stroke.with_ink(PenSetting::Width, &pen).is_none());

            let changed = stroke.with_ink(PenSetting::Color, &blue).unwrap();
            let expected = Pen {
                rgb: blue.rgb,
                ..pen
            };
            assert_eq!(changed.pen(&Pen::default()), Some(expected), "{tool:?}");
            let changed = changed.with_ink(PenSetting::Opacity, &blue).unwrap();
            let changed = changed.with_ink(PenSetting::Width, &blue).unwrap();
            assert_eq!(changed.pen(&Pen::default()), Some(blue), "{tool:?}");
        }
        let spotlight = stroke(Shape::Spotlight(Default::default()));
        assert!(spotlight.with_ink(PenSetting::Color, &blue).is_none());
        assert!(spotlight.pen(&pen).is_none());
    }
}
