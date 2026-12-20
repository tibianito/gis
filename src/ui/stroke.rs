//! Strokes painted with GPUI, and what the pens of the user look like.

use std::f32::consts::TAU;

use gpui_kit::component::{ActiveTheme, Icon};
use gpui_kit::prelude::*;
use gpui_kit::*;

use crate::drawing::custom_pen::CustomPen;
use crate::drawing::pen::{Pen, PenColor, Rgb, lightness};
use crate::drawing::stroke::{FONT, Ink, Shape, Stroke, Tracer, line_height};
use crate::drawing::tools::Tool;

pub fn tool_icon(tool: Tool) -> Icon {
    Icon::empty().path(tool.icon())
}

/// As large as the icons of the other tools.
pub fn pen_icon(pen: &CustomPen, cx: &App) -> Div {
    let max_width = match pen.draws {
        Tool::Highlighter => px(3.5),
        // The whole icon.
        Tool::Number => px(16.),
        _ => px(1.8),
    };
    sample(pen, max_width, cx).size(px(18.)).rounded(px(3.))
}

/// What the strokes of `pen` look like, no wider than `max_width`. It fills the
/// element.
pub fn sample(pen: &CustomPen, max_width: Pixels, cx: &App) -> Div {
    let (color, width) = pen.draws.ink(&pen.ink(&Pen::default()));
    let (shape, style, fill) = (pen.draws.shape(), pen.style, pen.fill);
    let width = width.min(max_width);
    let theme = cx.theme();
    let is_visible = (lightness(color) - lightness(theme.background)).abs() > 0.2;
    div()
        .flex_none()
        // Such as white on white.
        .when(!is_visible, |this| this.bg(theme.foreground))
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| {
                    let Some(shape) = shape else { return };
                    let room = bounds.inset(width / 2. + px(1.));
                    let stroke = sample_stroke(shape, room, color, width);
                    let stroke = stroke.with_style(style).with_fill(fill);
                    paint(&build(&stroke), window, cx);
                },
            )
            .size_full(),
        )
}

fn sample_stroke(shape: Shape, room: Bounds<Pixels>, color: Hsla, width: Pixels) -> Stroke {
    let (start, end) = match shape {
        Shape::Freehand => {
            let middle = room.center().y;
            (point(room.left(), middle), point(room.right(), middle))
        }
        Shape::Line | Shape::Arrow | Shape::DoubleArrow => (room.bottom_left(), room.top_right()),
        Shape::Rectangle | Shape::Ellipse | Shape::Spotlight(_) => {
            (room.origin, room.bottom_right())
        }
        Shape::Number(_) | Shape::Text => (room.center(), room.center()),
    };
    let mut stroke = Stroke::new(shape, start, color, width);
    if shape == Shape::Freehand {
        const STEPS: u8 = 32;
        for step in 1..=STEPS {
            let along = f32::from(step) / f32::from(STEPS);
            let height = (along * TAU).sin() * 0.35;
            let position = start + point(room.size.width * along, -room.size.height * height);
            stroke.drag_to(position, Default::default());
        }
    } else {
        stroke.drag_to(end, Default::default());
    }
    stroke
}

/// The layers of a stroke, ready to be painted.
pub type Pieces = Vec<Piece>;

pub enum Piece {
    Path(Path, Hsla),
    Line {
        content: SharedString,
        /// The top left one.
        corner: Point<Pixels>,
        /// Of the letters.
        size: Pixels,
        color: Hsla,
    },
}

pub fn paint(pieces: &Pieces, window: &mut Window, cx: &mut App) {
    for piece in pieces {
        match piece {
            Piece::Path(path, color) => window.paint_path(path.clone(), *color),
            Piece::Line {
                content,
                corner,
                size,
                color,
            } => {
                let run = TextRun {
                    len: content.len(),
                    font: font(FONT),
                    color: *color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let texts = window.text_system();
                let line = texts.shape_line(content.clone(), *size, &[run], None);
                let height = line_height(*size);
                // It would only leave out something that cannot be seen anyway.
                let _ = line.paint(*corner, height, TextAlign::Left, None, window, cx);
            }
        }
    }
}

/// None if there is nothing to paint.
pub fn build(stroke: &Stroke) -> Pieces {
    let mut pieces = Vec::new();
    for layer in stroke.layers() {
        let color = layer.color;
        let mut builder = match layer.ink {
            Ink::Text => {
                let size = stroke.width();
                pieces.extend(stroke.lines().map(|(corner, line)| Piece::Line {
                    content: line.to_string().into(),
                    corner,
                    size,
                    color,
                }));
                continue;
            }
            Ink::Fill => PathBuilder::fill(),
            Ink::Line { width, dashes } => {
                let options = StrokeOptions {
                    line_width: width.into(),
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                };
                let solid = PathBuilder::stroke(width).with_style(PathStyle::Stroke(options));
                if dashes.is_empty() {
                    solid
                } else {
                    let dashes: Vec<_> = dashes.iter().map(|dash| width * *dash).collect();
                    solid.dash_array(&dashes)
                }
            }
        };
        stroke.trace(&layer, &mut builder);
        if let Ok(path) = builder.build() {
            pieces.push(Piece::Path(path, color));
        }
    }
    pieces
}

impl Tracer for PathBuilder {
    fn move_to(&mut self, to: Point<Pixels>) {
        PathBuilder::move_to(self, to);
    }

    fn line_to(&mut self, to: Point<Pixels>) {
        PathBuilder::line_to(self, to);
    }

    fn curve_to(&mut self, to: Point<Pixels>, control: Point<Pixels>) {
        PathBuilder::curve_to(self, to, control);
    }

    fn ellipse(&mut self, center: Point<Pixels>, radii: Point<Pixels>) {
        let left = point(center.x - radii.x, center.y);
        let right = point(center.x + radii.x, center.y);
        PathBuilder::move_to(self, left);
        self.arc_to(radii, px(0.), false, true, right);
        self.arc_to(radii, px(0.), false, true, left);
        PathBuilder::close(self);
    }

    fn close(&mut self) {
        PathBuilder::close(self);
    }
}

/// What `color` is like. The border sets apart the ones that blend into the background.
pub fn color_dot(color: PenColor, rgb: Rgb, cx: &App) -> Div {
    div()
        .flex_none()
        .size(px(14.))
        .border_1()
        // The one of the theme is too light for white on white.
        .border_color(cx.theme().muted_foreground.opacity(0.5))
        .bg(Hsla::from(rgb))
        .map(|this| match color {
            // Square, like the ones in its panel.
            PenColor::Custom => this.rounded(px(3.)),
            PenColor::Listed(_) => this.rounded_full(),
        })
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::drawing::pen::{Area, Fill, LineStyle};
    use crate::drawing::stroke::{DragMode, Shape, Stroke};
    use gpui_kit::{Pixels, Point, black, point, px};

    const SHAPES: [Shape; 5] = [
        Shape::Line,
        Shape::Arrow,
        Shape::DoubleArrow,
        Shape::Rectangle,
        Shape::Ellipse,
    ];

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn stroke(shape: Shape) -> Stroke {
        Stroke::new(shape, at(10., 10.), black(), px(4.))
    }

    #[test]
    fn freehand_is_visible_with_any_number_of_points() {
        let mut stroke = stroke(Shape::Freehand);
        for i in 1..6 {
            assert!(!build(&stroke).is_empty(), "{i} points");
            stroke.drag_to(
                at(10. + 10. * i as f32, 10. * i as f32),
                DragMode::default(),
            );
        }
    }

    #[test]
    fn shapes_are_visible_in_any_direction_and_even_when_flat() {
        for shape in SHAPES {
            assert!(build(&stroke(shape)).is_empty(), "{shape:?}");
            for end in [
                at(60., 40.),
                at(-60., -40.),
                at(60., 10.),
                at(10., 40.),
                at(11., 10.),
            ] {
                let mut stroke = stroke(shape);
                stroke.drag_to(end, DragMode::default());
                assert!(!build(&stroke).is_empty(), "{shape:?} to {end:?}");
            }
        }
    }

    #[test]
    fn every_style_is_visible() {
        for style in LineStyle::ALL {
            for shape in SHAPES.into_iter().chain([Shape::Freehand]) {
                let mut stroke = stroke(shape).with_style(style);
                stroke.drag_to(at(90., 60.), DragMode::default());
                let is_arrow = matches!(shape, Shape::Arrow | Shape::DoubleArrow);
                // The heads apart.
                let expected = 1 + usize::from(is_arrow && style != LineStyle::Solid);
                assert_eq!(build(&stroke).len(), expected, "{style:?} {shape:?}");
            }
        }
    }

    #[test]
    fn texts_and_spotlights_are_visible() {
        let text = |content: &'static str| {
            let text = Stroke::text(at(10., 10.), black(), px(20.), content.into(), px(50.));
            build(&text).len()
        };
        assert_eq!([text(""), text("a"), text("a\nb")], [0, 1, 2]);
        for area in Area::ALL {
            let mut stroke = stroke(Shape::Spotlight(area));
            stroke.drag_to(at(90., 60.), DragMode::default());
            assert_eq!(build(&stroke).len(), 1, "{area:?}");
        }
    }

    #[test]
    fn numbers_and_the_inside_are_visible() {
        assert_eq!(build(&stroke(Shape::Number(10))).len(), 2);
        for shape in [Shape::Rectangle, Shape::Ellipse] {
            for (fill, expected) in [(Fill::Empty, 1), (Fill::Tinted, 2), (Fill::Solid, 1)] {
                let mut stroke = stroke(shape).with_fill(fill);
                stroke.drag_to(at(90., 60.), DragMode::default());
                assert_eq!(build(&stroke).len(), expected, "{fill:?} {shape:?}");
            }
        }
    }
}
