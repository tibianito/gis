//! Shapes that other apps draw where they say, such as an AI that explains something
//! on the screen: the body of `POST /draw`. They are kept apart from the user's
//! strokes, see [`InkState::draw_apart`].

use gpui_kit::{Context, Pixels, Point, point, px};
use serde::Deserialize;

use crate::drawing::pen::{Area, Fill, LineStyle, Opacity, Pen, Rgb};
use crate::drawing::stroke::{DragMode, Shape, Stroke, line_height};
use crate::drawing::tools::Tool;
use crate::drawing::typing::{Measure, measure};
use crate::state::InkState;
use crate::system::platform;

/// In a single request. More would not be an explanation.
const MAX_SHAPES: usize = 100;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawRequest {
    pub shapes: Vec<ShapeRequest>,
    /// Whether what was drawn before goes away, as when going on to the next step.
    #[serde(default)]
    pub replace: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Arrow,
    Line,
    DoubleArrow,
    Rectangle,
    Ellipse,
    Number,
    Text,
    Spotlight,
}

/// Points are physical pixels of the whole desktop, as a screenshot shows them.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeRequest {
    kind: Kind,
    from: Option<[f32; 2]>,
    to: Option<[f32; 2]>,
    /// The center of a number, or the top left corner of a text.
    at: Option<[f32; 2]>,
    x: Option<f32>,
    y: Option<f32>,
    width: Option<f32>,
    height: Option<f32>,
    /// Of a number. The next one if there is none.
    value: Option<u32>,
    text: Option<String>,
    #[serde(default)]
    filled: bool,
    /// For a spotlight: an ellipse instead of a rectangle.
    #[serde(default)]
    round: bool,
    color: Option<String>,
    opacity: Option<f32>,
}

impl DrawRequest {
    /// Returns the numbers of the strokes, to erase them later.
    pub fn run(
        self,
        state: &mut InkState,
        cx: &mut Context<InkState>,
    ) -> Result<Vec<usize>, String> {
        if self.shapes.is_empty() && !self.replace {
            return Err("there are no shapes".into());
        }
        if self.shapes.len() > MAX_SHAPES {
            return Err(format!("there can be {MAX_SHAPES} shapes at most"));
        }
        let pen = *state.pen();
        // Numbers go on from the ones there are, also when they are replaced.
        let numbers = state.apart().strokes().filter_map(|stroke| stroke.number());
        let mut number = numbers.max().unwrap_or(0).saturating_add(1);
        let measure = measure(cx);
        let mut strokes = Vec::new();
        for (index, shape) in self.shapes.iter().enumerate() {
            let place = |at: [f32; 2]| platform::desktop_to_drawing(at);
            let stroke = shape.stroke(&pen, &mut number, &place, &measure);
            strokes.push(stroke.map_err(|error| format!("shape {}: {error}", index + 1))?);
        }
        let ids = state.draw_apart(strokes, self.replace, cx);
        Ok(ids.into_iter().map(|id| id.number()).collect())
    }
}

impl ShapeRequest {
    /// `place` turns a point of the desktop into one of the drawing.
    fn stroke(
        &self,
        pen: &Pen,
        number: &mut u32,
        place: &impl Fn([f32; 2]) -> Point<Pixels>,
        measure: &impl Measure,
    ) -> Result<Stroke, String> {
        let pen = self.pen(pen)?;
        match self.kind {
            Kind::Arrow | Kind::Line | Kind::DoubleArrow => {
                let tool = match self.kind {
                    Kind::Arrow => Tool::Arrow,
                    Kind::Line => Tool::Line,
                    _ => Tool::DoubleArrow,
                };
                let from = needed(self.from, "from", "[x, y]")?;
                let to = needed(self.to, "to", "[x, y]")?;
                shape(tool, place(from), place(to), &pen)
            }
            Kind::Rectangle | Kind::Ellipse | Kind::Spotlight => {
                let tool = match (self.kind, self.filled) {
                    (Kind::Spotlight, _) => Tool::Spotlight,
                    (Kind::Rectangle, false) => Tool::Rectangle,
                    (Kind::Rectangle, true) => Tool::FilledRectangle,
                    (_, false) => Tool::Ellipse,
                    (_, true) => Tool::FilledEllipse,
                };
                let [x, y, width, height] = self.area()?;
                shape(tool, place([x, y]), place([x + width, y + height]), &pen)
            }
            Kind::Number => {
                let at = needed(self.at, "at", "[x, y]")?;
                let value = self.value.unwrap_or(*number);
                *number = value.saturating_add(1);
                let (color, width) = Tool::Number.ink(&pen);
                Ok(Stroke::new(Shape::Number(value), place(at), color, width))
            }
            Kind::Text => {
                let at = needed(self.at, "at", "[x, y]")?;
                let text = needed(self.text.as_deref(), "text", "\"Click here\"")?.trim_end();
                if text.trim().is_empty() {
                    return Err("`text` is empty".into());
                }
                let (color, size) = Tool::Text.ink(&pen);
                let widths = text.split('\n').map(|line| measure(line, line.len(), size));
                let width = widths.fold(px(0.), Pixels::max);
                let top_left = place(at);
                // A text is placed by the middle of its first line.
                let position = point(top_left.x, top_left.y + line_height(size) / 2.);
                Ok(Stroke::text(
                    position,
                    color,
                    size,
                    text.to_string().into(),
                    width,
                ))
            }
        }
    }

    /// The one of the user, with what the request changes.
    fn pen(&self, pen: &Pen) -> Result<Pen, String> {
        let mut pen = Pen {
            style: LineStyle::Solid,
            fill: Fill::Empty,
            ..*pen
        };
        if let Some(color) = &self.color {
            pen.rgb = parse_color(color)?;
        }
        if let Some(opacity) = self.opacity {
            let (min, max) = (Opacity::MIN.percentage(), Opacity::MAX.percentage());
            if !(min..=max).contains(&opacity) {
                return Err(format!("`opacity` has to be from {min} to {max}"));
            }
            pen.opacity = Opacity::new(opacity);
        }
        pen.spotlight.area = if self.round {
            Area::Ellipse
        } else {
            Area::Rectangle
        };
        Ok(pen)
    }

    fn area(&self) -> Result<[f32; 4], String> {
        let x = needed(self.x, "x", "a number")?;
        let y = needed(self.y, "y", "a number")?;
        let width = needed(self.width, "width", "a number")?;
        let height = needed(self.height, "height", "a number")?;
        if width <= 0. || height <= 0. {
            return Err("`width` and `height` have to be more than 0".into());
        }
        Ok([x, y, width, height])
    }
}

fn needed<T>(value: Option<T>, name: &str, example: &str) -> Result<T, String> {
    value.ok_or_else(|| format!("it needs `{name}`, as {example}"))
}

/// From `start` to `end`, as if the mouse had dragged.
fn shape(
    tool: Tool,
    start: Point<Pixels>,
    end: Point<Pixels>,
    pen: &Pen,
) -> Result<Stroke, String> {
    let mut stroke = tool
        .start_stroke(start, pen, std::iter::empty())
        .ok_or("this shape cannot be drawn")?;
    stroke.drag_to(end, DragMode::default());
    Ok(stroke)
}

/// A name, as `red`, or a code, as `#ff7a00`.
fn parse_color(text: &str) -> Result<Rgb, String> {
    let name = text.trim().to_lowercase();
    if let Some((_, rgb)) = Rgb::NAMED.iter().find(|(named, _)| *named == name) {
        return Ok(*rgb);
    }
    Rgb::try_from(format!("#{}", name.trim_start_matches('#'))).map_err(|_| {
        let names: Vec<_> = Rgb::NAMED.iter().map(|(name, _)| *name).collect();
        format!(
            "`color` has to be one of {} or a code like #ff7a00",
            names.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{DrawRequest, Kind, ShapeRequest, parse_color};
    use crate::drawing::pen::{Pen, Rgb};
    use crate::drawing::stroke::Stroke;
    use crate::drawing::tools::Tool;
    use gpui_kit::{Pixels, Point, point, px};

    fn request(json: &str) -> Result<DrawRequest, serde_json::Error> {
        serde_json::from_str(json)
    }

    fn place(at: [f32; 2]) -> Point<Pixels> {
        point(px(at[0]), px(at[1]))
    }

    fn measure(line: &str, index: usize, _size: Pixels) -> Pixels {
        px(line[..index].chars().count() as f32 * 10.)
    }

    fn stroke(json: &str) -> Result<Stroke, String> {
        let shape: ShapeRequest = serde_json::from_str(json).unwrap();
        shape.stroke(&Pen::default(), &mut 1, &place, &measure)
    }

    #[test]
    fn requests_are_understood() {
        let draw = request(
            r#"{"shapes": [
                {"kind": "arrow", "from": [0, 0], "to": [100, 50], "color": "blue"},
                {"kind": "double-arrow", "from": [0, 0], "to": [100, 50]},
                {"kind": "rectangle", "x": 10, "y": 10, "width": 50, "height": 20, "filled": true},
                {"kind": "number", "at": [5, 5]},
                {"kind": "text", "at": [5, 5], "text": "Here"},
                {"kind": "spotlight", "x": 0, "y": 0, "width": 10, "height": 10, "round": true}
            ], "replace": true}"#,
        )
        .unwrap();
        assert!(draw.replace);
        let kinds: Vec<_> = draw.shapes.iter().map(|shape| shape.kind).collect();
        assert_eq!(kinds[1], Kind::DoubleArrow);
        assert_eq!(kinds.len(), 6);
        assert!(!request(r#"{"shapes": []}"#).unwrap().replace);
    }

    #[test]
    fn typos_are_not_ignored() {
        assert!(request(r#"{"shapes": [{"kind": "arow"}]}"#).is_err());
        assert!(request(r#"{"shapes": [{"kind": "arrow", "colour": "red"}]}"#).is_err());
        assert!(request(r#"{"shape": []}"#).is_err());
    }

    #[test]
    fn each_shape_comes_out_as_the_tool_would_draw_it() {
        let arrow = stroke(r#"{"kind": "arrow", "from": [10, 20], "to": [110, 70]}"#).unwrap();
        assert_eq!(arrow.tool(), Tool::Arrow);
        assert_eq!(arrow.ends(), Some([place([10., 20.]), place([110., 70.])]));
        let filled =
            r#"{"kind": "ellipse", "x": 0, "y": 0, "width": 40, "height": 20, "filled": true}"#;
        assert_eq!(stroke(filled).unwrap().tool(), Tool::FilledEllipse);
        let spotlight = r#"{"kind": "spotlight", "x": 0, "y": 0, "width": 40, "height": 20}"#;
        assert!(stroke(spotlight).unwrap().is_spotlight());
        let text = stroke(r#"{"kind": "text", "at": [0, 0], "text": "Two\nlines"}"#).unwrap();
        assert_eq!(text.tool(), Tool::Text);
        assert_eq!(text.lines().count(), 2);
    }

    #[test]
    fn numbers_go_on_unless_one_is_given() {
        let shape = |json: &str| serde_json::from_str::<ShapeRequest>(json).unwrap();
        let (next, given) = (
            shape(r#"{"kind": "number", "at": [0, 0]}"#),
            shape(r#"{"kind": "number", "at": [0, 0], "value": 7}"#),
        );
        let mut number = 3;
        let mut value = |shape: &ShapeRequest| {
            let stroke = shape.stroke(&Pen::default(), &mut number, &place, &measure);
            stroke.unwrap().number()
        };
        assert_eq!(value(&next), Some(3));
        assert_eq!(value(&given), Some(7));
        assert_eq!(value(&next), Some(8));
    }

    #[test]
    fn mistakes_are_explained() {
        for (json, error) in [
            (
                r#"{"kind": "arrow", "to": [1, 1]}"#,
                "it needs `from`, as [x, y]",
            ),
            (
                r#"{"kind": "rectangle", "x": 0, "y": 0, "width": 0, "height": 5}"#,
                "`width` and `height` have to be more than 0",
            ),
            (
                r#"{"kind": "text", "at": [0, 0], "text": "  "}"#,
                "`text` is empty",
            ),
            (
                r#"{"kind": "line", "from": [0, 0], "to": [1, 1], "opacity": 300}"#,
                "`opacity` has to be from 10 to 100",
            ),
        ] {
            assert_eq!(stroke(json).err().as_deref(), Some(error), "{json}");
        }
    }

    #[test]
    fn colors_have_names_or_codes() {
        assert_eq!(parse_color("Blue"), Ok(Rgb::BLUE));
        assert_eq!(parse_color("#ff7a00"), Ok(Rgb::new(0xff7a00)));
        assert_eq!(parse_color("ff7a00"), Ok(Rgb::new(0xff7a00)));
        assert!(parse_color("pink").is_err());
    }
}
