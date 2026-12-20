//! The tools that assistants can call, and what they ask the API for.
//!
//! Assistants read positions off their screenshots, which are usually smaller
//! than the screen, so the drawing tools take coordinates of the last screenshot
//! of a screen and turn them into the ones of the whole desktop that the API uses.

use std::collections::HashMap;
use std::f64::consts::FRAC_1_SQRT_2;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::mcp::client::{Api, ApiError};

/// Of the arrows of `point_at` that have no start, in desktop pixels at 100 %.
const ARROW_LENGTH: f64 = 140.0;
/// Between a mark and its label, at 100 %.
const GAP: f64 = 12.0;
/// The overlay decides the size of the text, so these are only roughly those of a
/// line of it, at 100 %. They are enough to put labels to one side or the other.
const CHARACTER_WIDTH: f64 = 11.0;
const LINE_HEIGHT: f64 = 28.0;
/// Of the circle of a step, at 100 %.
const STEP_RADIUS: f64 = 16.0;
/// Labels are kept this far from the edges of their screen, at 100 %.
const MARGIN: f64 = 8.0;

const COORDINATES: &str = "Coordinates: with `screen: n`, they are pixels of your last \
     screenshot of screen n, or physical pixels from its top-left corner if you took none. \
     Without `screen`, they are physical pixels of the whole desktop, as above.";
const NO_SCREENSHOTS: &str = "The user has not allowed screenshots: they can allow them in \
     the settings of gis, General tab. Meanwhile, call screen_info and use coordinates \
     from your own screenshots of the screen.";

/// What is known of the screens, for one assistant.
pub struct Session<A> {
    api: A,
    /// As `/screens` listed them last.
    screens: Vec<Screen>,
    /// The last screenshot of each screen, by its number.
    shots: HashMap<u32, Shot>,
}

/// As in the API: in physical pixels of the desktop.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
struct Screen {
    number: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    #[serde(default = "one")]
    scale: f64,
    #[serde(default)]
    primary: bool,
}

fn one() -> f64 {
    1.0
}

impl Screen {
    fn rect(&self) -> Rect {
        Rect::new(self.x, self.y, self.width, self.height)
    }

    /// To make marks as big on screens with more pixels.
    fn zoom(&self) -> f64 {
        if self.scale.is_finite() && self.scale > 0.0 {
            self.scale
        } else {
            1.0
        }
    }
}

/// The size of a screenshot, and the screen it shows as it was then.
#[derive(Clone, Copy, Debug)]
struct Shot {
    screen: Screen,
    width: f64,
    height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Rect {
    /// Also if the size is negative.
    fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x: x.min(x + width),
            y: y.min(y + height),
            width: width.abs(),
            height: height.abs(),
        }
    }

    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    fn centre(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// 0 if it has the point. The right and bottom edges belong to the next one.
    fn distance(&self, (x, y): (f64, f64)) -> f64 {
        let dx = (self.x - x).max(x - (self.right() - 1.0)).max(0.0);
        let dy = (self.y - y).max(y - (self.bottom() - 1.0)).max(0.0);
        dx.hypot(dy)
    }

    /// Where a box of that size that starts at `x`, `y` goes to be inside, as far
    /// as it fits.
    fn fit(&self, (x, y): (f64, f64), (width, height): (f64, f64), margin: f64) -> (f64, f64) {
        let x = x.min(self.right() - margin - width).max(self.x + margin);
        let y = y.min(self.bottom() - margin - height).max(self.y + margin);
        (x, y)
    }
}

/// Turns the coordinates of a call into ones of the desktop.
struct Frame {
    /// Where (0, 0) is on the desktop.
    origin: (f64, f64),
    /// Desktop pixels per pixel of the call.
    scale: (f64, f64),
    /// The one the call is about, if it said.
    screen: Option<Screen>,
}

impl Frame {
    fn point(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            self.origin.0 + x * self.scale.0,
            self.origin.1 + y * self.scale.1,
        )
    }

    fn size(&self, (width, height): (f64, f64)) -> (f64, f64) {
        (width * self.scale.0, height * self.scale.1)
    }
}

/// The content of a result, or what the assistant has to know to do it right.
type Outcome = Result<Vec<Value>, String>;

impl<A: Api> Session<A> {
    pub fn new(api: A) -> Self {
        Self {
            api,
            screens: Vec::new(),
            shots: HashMap::new(),
        }
    }

    /// The result of `tools/call`, or `None` if there is no such tool.
    pub fn call(&mut self, name: &str, args: &Value) -> Option<Value> {
        let outcome = match name {
            "screen_info" => self.screen_info(),
            "screenshot" => self.screenshot(args),
            "point_at" => self.point_at(args),
            "highlight" => self.highlight(args),
            "step" => self.step(args),
            "write" => self.write(args),
            "spotlight" => self.spotlight(args),
            "clear" => self.clear(),
            _ => return None,
        };
        Some(match outcome {
            Ok(content) => json!({ "content": content, "isError": false }),
            Err(message) => json!({ "content": [text(&message)], "isError": true }),
        })
    }

    fn screen_info(&mut self) -> Outcome {
        self.refresh()?;
        let mut lines = Vec::new();
        for screen in &self.screens {
            let primary = if screen.primary {
                ", the primary one"
            } else {
                ""
            };
            let mut line = format!(
                "Screen {}{primary}: at {}, {} of the desktop, {}x{} physical pixels, scale {}%.",
                screen.number,
                screen.x,
                screen.y,
                screen.width,
                screen.height,
                (screen.zoom() * 100.0).round(),
            );
            if let Some(shot) = self.shots.get(&screen.number) {
                let size = format!(
                    " Your last screenshot of it is {}x{}.",
                    shot.width, shot.height
                );
                line += &size;
            }
            lines.push(line);
        }
        lines.push(COORDINATES.into());
        Ok(vec![text(&lines.join("\n"))])
    }

    fn screenshot(&mut self, args: &Value) -> Outcome {
        let number = match screen_number(args)? {
            Some(number) => number,
            None => {
                let screens = self.all_screens()?;
                let primary = screens.iter().find(|screen| screen.primary);
                primary.unwrap_or(&screens[0]).number
            }
        };
        let answer = match self.api.get(&format!("/screenshot/{number}")) {
            Ok(answer) => answer,
            Err(error) if error.status == Some(403) => return Err(NO_SCREENSHOTS.into()),
            Err(error) => return Err(explain(error)),
        };
        let png = answer["png"].as_str();
        let width = answer["image_width"].as_f64().filter(|width| *width > 0.0);
        let height = answer["image_height"]
            .as_f64()
            .filter(|height| *height > 0.0);
        let screen = serde_json::from_value::<Screen>(answer["screen"].clone()).ok();
        let (Some(png), Some(width), Some(height), Some(screen)) = (png, width, height, screen)
        else {
            return Err("gis sent a screenshot that this does not understand".into());
        };
        self.shots.insert(
            number,
            Shot {
                screen,
                width,
                height,
            },
        );
        let about = format!(
            "Screen {number}. This image is {width}x{height} pixels; the screen is {}x{} \
             physical pixels. To draw on it, pass screen: {number} and use this image's pixel \
             coordinates. It also shows what you have drawn.",
            screen.width, screen.height,
        );
        Ok(vec![
            json!({ "type": "image", "data": png, "mimeType": "image/png" }),
            text(&about),
        ])
    }

    fn point_at(&mut self, args: &Value) -> Outcome {
        let frame = self.frame(args)?;
        let tip = frame.point((number(args, "x")?, number(args, "y")?));
        let from = optional_point(args, "from")?.map(|from| frame.point(from));
        let label = optional_text(args, "label")?;
        let screen = self.screen_of(&frame, tip)?;
        let start = from.unwrap_or_else(|| arrow_start(tip, &screen));
        let mut shapes = vec![json!({ "kind": "arrow", "from": pair(start), "to": pair(tip) })];
        if let Some(label) = label {
            let at = label_beside(&label, start, tip, &screen);
            shapes.push(json!({ "kind": "text", "at": pair(at), "text": label }));
        }
        self.draw(args, shapes)
    }

    fn highlight(&mut self, args: &Value) -> Outcome {
        let frame = self.frame(args)?;
        let area = self.area(&frame, args)?;
        let kind = optional_text(args, "shape")?.map(|kind| kind.to_lowercase());
        let kind = match kind.as_deref() {
            None | Some("rectangle") => "rectangle",
            Some("ellipse") => "ellipse",
            Some(other) => {
                return Err(format!(
                    "`shape` has to be rectangle or ellipse, not {other}"
                ));
            }
        };
        let mut shape = json!({
            "kind": kind,
            "x": int(area.x),
            "y": int(area.y),
            "width": int(area.width.max(1.0)),
            "height": int(area.height.max(1.0)),
        });
        if let Some(filled) = optional_bool(args, "filled")? {
            shape["filled"] = json!(filled);
        }
        let mut shapes = vec![shape];
        if let Some(label) = optional_text(args, "label")? {
            let screen = self.screen_of(&frame, area.centre())?;
            let at = label_under(&label, area, &screen);
            shapes.push(json!({ "kind": "text", "at": pair(at), "text": label }));
        }
        self.draw(args, shapes)
    }

    fn step(&mut self, args: &Value) -> Outcome {
        let frame = self.frame(args)?;
        let at = frame.point((number(args, "x")?, number(args, "y")?));
        let mut shape = json!({ "kind": "number", "at": pair(at) });
        if let Some(value) = optional_number(args, "number")? {
            if value.fract() != 0.0 {
                return Err("`number` has to be a whole number".into());
            }
            shape["value"] = json!(value as i64);
        }
        let mut shapes = vec![shape];
        if let Some(label) = optional_text(args, "label")? {
            let screen = self.screen_of(&frame, at)?;
            let at = label_after(&label, at, &screen);
            shapes.push(json!({ "kind": "text", "at": pair(at), "text": label }));
        }
        self.draw(args, shapes)
    }

    fn write(&mut self, args: &Value) -> Outcome {
        let frame = self.frame(args)?;
        let at = frame.point((number(args, "x")?, number(args, "y")?));
        let text = optional_text(args, "text")?.ok_or("`text` is missing")?;
        self.draw(
            args,
            vec![json!({ "kind": "text", "at": pair(at), "text": text })],
        )
    }

    fn spotlight(&mut self, args: &Value) -> Outcome {
        let frame = self.frame(args)?;
        let area = self.area(&frame, args)?;
        let mut shape = json!({
            "kind": "spotlight",
            "x": int(area.x),
            "y": int(area.y),
            "width": int(area.width.max(1.0)),
            "height": int(area.height.max(1.0)),
        });
        if let Some(round) = optional_bool(args, "round")? {
            shape["round"] = json!(round);
        }
        self.draw(args, vec![shape])
    }

    fn clear(&mut self) -> Outcome {
        self.api.get("/clear/ai").map_err(explain)?;
        let done = "Erased everything you drew. What the user drew is still there.";
        Ok(vec![text(done)])
    }

    /// With the color and `replace_previous` of the call.
    fn draw(&mut self, args: &Value, mut shapes: Vec<Value>) -> Outcome {
        let color = optional_text(args, "color")?;
        let replace = optional_bool(args, "replace_previous")?.unwrap_or(false);
        if let Some(color) = color {
            for shape in &mut shapes {
                shape["color"] = Value::String(color.clone());
            }
        }
        let body = json!({ "shapes": shapes, "replace": replace });
        let answer = self.api.post("/draw", &body).map_err(explain)?;
        let ids: Vec<String> = match answer["ids"].as_array() {
            Some(ids) => ids.iter().map(|id| id.to_string()).collect(),
            None => Vec::new(),
        };
        let ids = match &ids[..] {
            [] => String::new(),
            [id] => format!(" (id {id})"),
            ids => format!(" (ids {})", ids.join(", ")),
        };
        let drawn = format!("Drawn{ids}. It stays until you clear it or replace it.");
        Ok(vec![text(&drawn)])
    }

    /// From `x`, `y`, `width` and `height`.
    fn area(&self, frame: &Frame, args: &Value) -> Result<Rect, String> {
        let (x, y) = frame.point((number(args, "x")?, number(args, "y")?));
        let (width, height) = frame.size((number(args, "width")?, number(args, "height")?));
        Ok(Rect::new(x, y, width, height))
    }

    fn frame(&mut self, args: &Value) -> Result<Frame, String> {
        let Some(number) = screen_number(args)? else {
            return Ok(Frame {
                origin: (0.0, 0.0),
                scale: (1.0, 1.0),
                screen: None,
            });
        };
        // What the image showed, also if the screen has changed since.
        if let Some(shot) = self.shots.get(&number) {
            let screen = shot.screen;
            return Ok(Frame {
                origin: (screen.x, screen.y),
                scale: (screen.width / shot.width, screen.height / shot.height),
                screen: Some(screen),
            });
        }
        let screen = self.screen(number)?;
        Ok(Frame {
            origin: (screen.x, screen.y),
            scale: (1.0, 1.0),
            screen: Some(screen),
        })
    }

    /// The one of the call, or else the one that has `point` of the desktop.
    fn screen_of(&mut self, frame: &Frame, point: (f64, f64)) -> Result<Screen, String> {
        match frame.screen {
            Some(screen) => Ok(screen),
            None => self.screen_at(point),
        }
    }

    /// The one that has the point of the desktop, or else the closest one.
    fn screen_at(&mut self, point: (f64, f64)) -> Result<Screen, String> {
        let screens = self.all_screens()?;
        let closest = screens.iter().min_by(|a, b| {
            let (a, b) = (a.rect().distance(point), b.rect().distance(point));
            a.total_cmp(&b)
        });
        Ok(*closest.unwrap_or(&screens[0]))
    }

    /// By its number, asking again if it is not known.
    fn screen(&mut self, number: u32) -> Result<Screen, String> {
        if let Some(screen) = self.find(number) {
            return Ok(screen);
        }
        self.refresh()?;
        self.find(number).ok_or_else(|| {
            format!(
                "There is no screen {number}: they go from 1 to {}. Call screen_info to see them.",
                self.screens.len()
            )
        })
    }

    fn find(&self, number: u32) -> Option<Screen> {
        let mut screens = self.screens.iter();
        screens.find(|screen| screen.number == number).copied()
    }

    /// Never empty.
    fn all_screens(&mut self) -> Result<&[Screen], String> {
        if self.screens.is_empty() {
            self.refresh()?;
        }
        Ok(&self.screens)
    }

    fn refresh(&mut self) -> Result<(), String> {
        let answer = self.api.get("/screens").map_err(explain)?;
        let screens: Vec<Screen> =
            serde_json::from_value(answer["screens"].clone()).map_err(|error| {
                format!("gis listed the screens in a way that this does not understand: {error}")
            })?;
        if screens.is_empty() {
            return Err("gis did not list any screen".into());
        }
        self.screens = screens;
        Ok(())
    }
}

/// What the assistant reads when the API says no.
fn explain(error: ApiError) -> String {
    match error.status {
        None => error.message,
        Some(_) => format!("gis could not do it: {}", error.message),
    }
}

fn text(text: &str) -> Value {
    json!({ "type": "text", "text": text })
}

/// Whole pixels.
fn int(value: f64) -> Value {
    json!(value.round() as i64)
}

fn pair((x, y): (f64, f64)) -> Value {
    json!([int(x), int(y)])
}

/// `ARROW_LENGTH` away from `tip`, towards the centre of its screen, so that it
/// is never off it.
fn arrow_start(tip: (f64, f64), screen: &Screen) -> (f64, f64) {
    let rect = screen.rect();
    let centre = rect.centre();
    let (dx, dy) = (centre.0 - tip.0, centre.1 - tip.1);
    let distance = dx.hypot(dy);
    // From below on the right, if it is the centre.
    let (ux, uy) = if distance < 1.0 {
        (FRAC_1_SQRT_2, FRAC_1_SQRT_2)
    } else {
        (dx / distance, dy / distance)
    };
    let length = ARROW_LENGTH * screen.zoom();
    let start = (tip.0 + ux * length, tip.1 + uy * length);
    rect.fit(start, (0.0, 0.0), MARGIN * screen.zoom())
}

/// Roughly, in desktop pixels.
fn text_size(text: &str, zoom: f64) -> (f64, f64) {
    let characters = text
        .lines()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let lines = text.lines().count().max(1);
    (
        characters as f64 * CHARACTER_WIDTH * zoom,
        lines as f64 * LINE_HEIGHT * zoom,
    )
}

/// Next to the start of an arrow, on the side away from its tip.
fn label_beside(label: &str, start: (f64, f64), tip: (f64, f64), screen: &Screen) -> (f64, f64) {
    let zoom = screen.zoom();
    let (width, height) = text_size(label, zoom);
    let gap = GAP * zoom;
    let (dx, dy) = (start.0 - tip.0, start.1 - tip.1);
    let distance = dx.hypot(dy).max(1.0);
    let (ux, uy) = (dx / distance, dy / distance);
    // Centred on the start across arrows that are almost straight.
    let x = if ux.abs() < 0.4 {
        start.0 - width / 2.0
    } else if ux > 0.0 {
        start.0 + gap
    } else {
        start.0 - gap - width
    };
    let y = if uy.abs() < 0.4 {
        start.1 - height / 2.0
    } else if uy > 0.0 {
        start.1 + gap
    } else {
        start.1 - gap - height
    };
    screen.rect().fit((x, y), (width, height), MARGIN * zoom)
}

/// Below `area`, or above it if it does not fit below on its screen.
fn label_under(label: &str, area: Rect, screen: &Screen) -> (f64, f64) {
    let zoom = screen.zoom();
    let size = text_size(label, zoom);
    let (gap, margin) = (GAP * zoom, MARGIN * zoom);
    let rect = screen.rect();
    let below = area.bottom() + gap;
    let y = if below + size.1 > rect.bottom() - margin {
        area.y - gap - size.1
    } else {
        below
    };
    rect.fit((area.x, y), size, margin)
}

/// To the right of the circle of a step at `at`, or to its left if it does not fit.
fn label_after(label: &str, at: (f64, f64), screen: &Screen) -> (f64, f64) {
    let zoom = screen.zoom();
    let size = text_size(label, zoom);
    let (away, margin) = ((STEP_RADIUS + GAP) * zoom, MARGIN * zoom);
    let rect = screen.rect();
    let x = if at.0 + away + size.0 > rect.right() - margin {
        at.0 - away - size.0
    } else {
        at.0 + away
    };
    rect.fit((x, at.1 - size.1 / 2.0), size, margin)
}

fn screen_number(args: &Value) -> Result<Option<u32>, String> {
    let Some(number) = optional_number(args, "screen")? else {
        return Ok(None);
    };
    if number < 1.0 || number.fract() != 0.0 || number > f64::from(u32::MAX) {
        return Err("`screen` has to be a whole number from 1: see screen_info".into());
    }
    Ok(Some(number as u32))
}

fn number(args: &Value, name: &str) -> Result<f64, String> {
    optional_number(args, name)?.ok_or_else(|| format!("`{name}` is missing"))
}

fn optional_number(args: &Value, name: &str) -> Result<Option<f64>, String> {
    match &args[name] {
        Value::Null => Ok(None),
        value => as_number(value)
            .map(Some)
            .ok_or_else(|| format!("`{name}` has to be a number")),
    }
}

/// Also if it comes as text, as some assistants send them.
fn as_number(value: &Value) -> Option<f64> {
    let number = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    number.filter(|number| number.is_finite())
}

fn optional_point(args: &Value, name: &str) -> Result<Option<(f64, f64)>, String> {
    let error = || format!("`{name}` has to be two numbers, as in [100, 200]");
    match &args[name] {
        Value::Null => Ok(None),
        Value::Array(items) if items.len() == 2 => {
            let x = as_number(&items[0]).ok_or_else(error)?;
            let y = as_number(&items[1]).ok_or_else(error)?;
            Ok(Some((x, y)))
        }
        _ => Err(error()),
    }
}

/// `None` if it is empty.
fn optional_text(args: &Value, name: &str) -> Result<Option<String>, String> {
    match &args[name] {
        Value::Null => Ok(None),
        Value::String(text) if text.trim().is_empty() => Ok(None),
        Value::String(text) => Ok(Some(text.trim().to_string())),
        Value::Number(number) => Ok(Some(number.to_string())),
        _ => Err(format!("`{name}` has to be text")),
    }
}

fn optional_bool(args: &Value, name: &str) -> Result<Option<bool>, String> {
    match &args[name] {
        Value::Null => Ok(None),
        Value::Bool(value) => Ok(Some(*value)),
        Value::String(text) if text == "true" => Ok(Some(true)),
        Value::String(text) if text == "false" => Ok(Some(false)),
        _ => Err(format!("`{name}` has to be true or false")),
    }
}

/// For `tools/list`.
pub fn list() -> Value {
    let x = json!({ "type": "number", "description": "Horizontal position. See `screen`." });
    let y = json!({ "type": "number", "description": "Vertical position. See `screen`." });
    let width = json!({ "type": "number", "description": "In the same pixels as x and y." });
    let height = json!({ "type": "number", "description": "In the same pixels as x and y." });
    let label = |what: &str| {
        json!({
            "type": "string",
            "description": format!("A few words, {what}."),
        })
    };
    let mut tools = vec![
        tool(
            "screen_info",
            "List the screens",
            "Lists the user's screens: their numbers, where they are on the desktop and their \
             size in physical pixels, and their scale. Call it, or screenshot, before drawing, \
             to know where things are.",
            json!({}),
            &[],
        ),
        tool(
            "screenshot",
            "Take a screenshot",
            "Takes a picture of one of the user's screens, including what you have drawn on \
             it. Then pass its number as `screen` to the drawing tools and use the pixel \
             coordinates of this image. The user may not allow it: then use screen_info.",
            json!({
                "screen": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Its number, as in screen_info. By default, the primary one.",
                },
            }),
            &[],
        ),
        drawing(
            "point_at",
            "Point at something",
            "Draws an arrow on the user's screen whose tip is at x, y, to show them something \
             such as a button, with an optional short label at its tail. The arrow comes from \
             the middle of the screen, unless you give `from`.",
            json!({
                "x": x,
                "y": y,
                "from": {
                    "type": "array",
                    "items": { "type": "number" },
                    "minItems": 2,
                    "maxItems": 2,
                    "description": "Where the arrow starts, as [x, y]. By default, about 140 \
                                    pixels away, towards the middle of the screen.",
                },
                "label": label("written at the tail of the arrow"),
            }),
            &["x", "y"],
        ),
        drawing(
            "highlight",
            "Highlight an area",
            "Draws a rectangle or an ellipse around something on the user's screen, with an \
             optional short label below it. Leave a margin of about 10 pixels around the thing, \
             so that the mark does not cover it.",
            json!({
                "x": { "type": "number", "description": "Left edge. See `screen`." },
                "y": { "type": "number", "description": "Top edge. See `screen`." },
                "width": width,
                "height": height,
                "shape": {
                    "type": "string",
                    "enum": ["rectangle", "ellipse"],
                    "description": "By default, rectangle.",
                },
                "filled": {
                    "type": "boolean",
                    "description": "Filled with a translucent color instead of only its outline.",
                },
                "label": label("written below the area"),
            }),
            &["x", "y", "width", "height"],
        ),
        drawing(
            "step",
            "Number a step",
            "Draws a numbered circle centred at x, y, for the steps of a tutorial, with an \
             optional short label to its right.",
            json!({
                "x": x,
                "y": y,
                "number": {
                    "type": "integer",
                    "description": "By default, the one after the last step you drew.",
                },
                "label": label("written to the right of the circle"),
            }),
            &["x", "y"],
        ),
        drawing(
            "write",
            "Write a note",
            "Writes a short note on the user's screen, with its top-left corner at x, y.",
            json!({
                "x": x,
                "y": y,
                "text": { "type": "string", "description": "Short: a few words or a line." },
            }),
            &["x", "y", "text"],
        ),
        tool(
            "spotlight",
            "Spotlight an area",
            "Darkens all of the user's screens except one area, so that they look at it. \
             There is only one spotlight at a time.",
            with_place(json!({
                "x": { "type": "number", "description": "Left edge. See `screen`." },
                "y": { "type": "number", "description": "Top edge. See `screen`." },
                "width": width,
                "height": height,
                "round": {
                    "type": "boolean",
                    "description": "An ellipse instead of a rectangle.",
                },
            })),
            &["x", "y", "width", "height"],
        ),
        tool(
            "clear",
            "Clear the marks",
            "Erases everything you have drawn; what the user drew stays. Call it when you are \
             done explaining, or when the user moves on.",
            json!({}),
            &[],
        ),
    ];
    for tool in &mut tools[..2] {
        tool["annotations"] = json!({ "readOnlyHint": true });
    }
    Value::Array(tools)
}

fn tool(name: &str, title: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
    })
}

/// With a color.
fn drawing(
    name: &str,
    title: &str,
    description: &str,
    properties: Value,
    required: &[&str],
) -> Value {
    let mut properties = with_place(properties);
    properties["color"] = json!({
        "type": "string",
        "description": "red, yellow, green, blue, black, white or a code like #ff7a00. By \
                        default, the one the user has selected.",
    });
    tool(name, title, description, properties, required)
}

/// With `screen` and `replace_previous`.
fn with_place(mut properties: Value) -> Value {
    properties["screen"] = json!({
        "type": "integer",
        "minimum": 1,
        "description": "The screen the coordinates are on, as in screen_info. With it, they \
                        are pixels of your last screenshot of that screen, or physical pixels \
                        from its top-left corner if you took none. Without it, physical pixels \
                        of the whole desktop.",
    });
    properties["replace_previous"] = json!({
        "type": "boolean",
        "description": "First erase everything you drew before. Use it to go to the next step.",
    });
    properties
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Session, list};
    use crate::mcp::client::{Api, ApiError};

    /// Records the requests. Draws anything.
    struct Fake {
        screens: Value,
        /// The answer to `/screenshot/...`.
        screenshot: Result<Value, ApiError>,
        /// The path, and the body if it is a `POST`.
        requests: Vec<(String, Option<Value>)>,
    }

    impl Api for Fake {
        fn get(&mut self, path: &str) -> Result<Value, ApiError> {
            self.requests.push((path.into(), None));
            if path == "/screens" {
                Ok(json!({ "screens": self.screens }))
            } else if path.starts_with("/screenshot/") {
                self.screenshot.clone()
            } else {
                Ok(json!({ "ids": [] }))
            }
        }

        fn post(&mut self, path: &str, body: &Value) -> Result<Value, ApiError> {
            self.requests.push((path.into(), Some(body.clone())));
            let count = body["shapes"].as_array().map_or(0, Vec::len);
            Ok(json!({ "ids": (1..=count).collect::<Vec<_>>() }))
        }
    }

    /// One on the left of the primary one, at another scale.
    fn left_screen() -> Value {
        json!({ "number": 1, "x": -1920, "y": 0, "width": 1920, "height": 1080,
                "scale": 1.0, "primary": false })
    }

    fn primary_screen() -> Value {
        json!({ "number": 2, "x": 0, "y": 0, "width": 2560, "height": 1440,
                "scale": 1.25, "primary": true })
    }

    fn session() -> Session<Fake> {
        Session::new(Fake {
            screens: json!([left_screen(), primary_screen()]),
            screenshot: Ok(json!({
                "screen": primary_screen(),
                "image_width": 1568,
                "image_height": 882,
                "png": "AAAA",
            })),
            requests: Vec::new(),
        })
    }

    /// The result, which has to be a success.
    fn call(session: &mut Session<Fake>, name: &str, args: Value) -> Value {
        let result = session.call(name, &args).unwrap();
        assert_eq!(result["isError"], false, "{result}");
        result
    }

    /// The message of the result, which has to be an error.
    fn fail(session: &mut Session<Fake>, name: &str, args: Value) -> String {
        let result = session.call(name, &args).unwrap();
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    /// Of the last `/draw`.
    fn drawn(session: &Session<Fake>) -> Value {
        let (path, body) = session.api.requests.last().unwrap();
        assert_eq!(path, "/draw");
        body.clone().unwrap()
    }

    fn shapes(session: &Session<Fake>) -> Vec<Value> {
        drawn(session)["shapes"].as_array().unwrap().clone()
    }

    fn point(value: &Value) -> (f64, f64) {
        (value[0].as_f64().unwrap(), value[1].as_f64().unwrap())
    }

    #[test]
    fn coordinates_of_a_smaller_screenshot_are_scaled_to_the_screen() {
        let mut session = session();
        let result = call(&mut session, "screenshot", json!({ "screen": 2 }));
        let content = &result["content"];
        assert_eq!(
            content[0],
            json!({ "type": "image", "data": "AAAA", "mimeType": "image/png" })
        );
        let about = content[1]["text"].as_str().unwrap();
        assert!(
            about.contains("1568x882") && about.contains("screen: 2"),
            "{about}"
        );

        let args = json!({ "screen": 2, "x": 784, "y": 441, "width": 98, "height": 49 });
        call(&mut session, "highlight", args);
        let drawn = shapes(&session);
        let [shape] = &drawn[..] else {
            panic!("{drawn:?}");
        };
        let expected = json!({ "kind": "rectangle", "x": 1280, "y": 720, "width": 160,
                               "height": 80 });
        assert_eq!(*shape, expected);
    }

    #[test]
    fn without_a_screenshot_coordinates_start_at_the_corner_of_the_screen() {
        let mut session = session();
        call(
            &mut session,
            "write",
            json!({ "screen": 1, "x": 100, "y": 50, "text": "Hi" }),
        );
        assert_eq!(shapes(&session)[0]["at"], json!([-1820, 50]));
        call(
            &mut session,
            "write",
            json!({ "x": 100, "y": 50, "text": "Hi" }),
        );
        assert_eq!(shapes(&session)[0]["at"], json!([100, 50]));
    }

    #[test]
    fn a_screenshot_is_of_the_primary_screen_by_default() {
        let mut session = session();
        call(&mut session, "screenshot", json!({}));
        let paths: Vec<_> = session.api.requests.iter().map(|(path, _)| path).collect();
        assert_eq!(paths, ["/screens", "/screenshot/2"]);
    }

    #[test]
    fn a_point_on_the_left_screen_gets_an_arrow_from_its_centre() {
        let mut session = session();
        call(
            &mut session,
            "point_at",
            json!({ "screen": 1, "x": 100, "y": 50 }),
        );
        let drawn = shapes(&session);
        let [arrow] = &drawn[..] else {
            panic!("{drawn:?}");
        };
        assert_eq!(arrow["kind"], "arrow");
        assert_eq!(arrow["to"], json!([-1820, 50]));
        let (x, y) = point(&arrow["from"]);
        // Towards (-960, 540), 140 pixels away.
        assert!((-1720.0..-1680.0).contains(&x), "{x}");
        assert!((100.0..140.0).contains(&y), "{y}");
    }

    #[test]
    fn arrows_at_the_corners_start_on_the_screen() {
        let mut session = session();
        for (x, y, left, right, bottom) in [
            (2559, 1439, 0.0, 2560.0, 1440.0),
            (0, 0, 0.0, 2560.0, 1440.0),
            (-1920, 0, -1920.0, 0.0, 1080.0),
            (-1, 1079, -1920.0, 0.0, 1080.0),
        ] {
            call(&mut session, "point_at", json!({ "x": x, "y": y }));
            let (start_x, start_y) = point(&shapes(&session)[0]["from"]);
            assert!(left < start_x && start_x < right, "{x}, {y}: {start_x}");
            assert!(0.0 < start_y && start_y < bottom, "{x}, {y}: {start_y}");
        }
    }

    #[test]
    fn a_given_start_is_kept() {
        let mut session = session();
        let args = json!({ "screen": 2, "x": 784, "y": 441, "from": [0, 0] });
        call(&mut session, "screenshot", json!({ "screen": 2 }));
        call(&mut session, "point_at", args);
        let arrow = &shapes(&session)[0];
        assert_eq!(arrow["from"], json!([0, 0]));
        assert_eq!(arrow["to"], json!([1280, 720]));
    }

    #[test]
    fn labels_of_arrows_go_on_the_side_away_from_the_tip() {
        let mut session = session();
        // The arrow comes from below on the right.
        call(
            &mut session,
            "point_at",
            json!({ "x": 100, "y": 100, "label": "Menu" }),
        );
        let shapes_ = shapes(&session);
        let (start, at) = (point(&shapes_[0]["from"]), point(&shapes_[1]["at"]));
        assert_eq!(shapes_[1]["text"], "Menu");
        assert!(at.0 > start.0 && at.1 > start.1, "{start:?} {at:?}");

        // From above on the left.
        call(
            &mut session,
            "point_at",
            json!({ "x": 2400, "y": 1300, "label": "Menu" }),
        );
        let shapes_ = shapes(&session);
        let (start, at) = (point(&shapes_[0]["from"]), point(&shapes_[1]["at"]));
        assert!(
            at.0 + 40.0 < start.0 && at.1 + 30.0 < start.1,
            "{start:?} {at:?}"
        );
    }

    #[test]
    fn a_label_goes_above_an_area_at_the_bottom_of_its_screen() {
        let mut session = session();
        let args = json!({ "screen": 2, "x": 100, "y": 1380, "width": 200, "height": 50,
                           "label": "Here" });
        call(&mut session, "highlight", args);
        let (_, y) = point(&shapes(&session)[1]["at"]);
        assert!(y < 1380.0, "{y}");

        let args = json!({ "screen": 2, "x": 100, "y": 100, "width": 200, "height": 50,
                           "label": "Here", "shape": "Ellipse" });
        call(&mut session, "highlight", args);
        let shapes = shapes(&session);
        assert_eq!(shapes[0]["kind"], "ellipse");
        let (x, y) = point(&shapes[1]["at"]);
        assert!(y > 150.0 && x == 100.0, "{x}, {y}");
    }

    #[test]
    fn screenshots_that_are_not_allowed_are_explained() {
        let mut session = session();
        session.api.screenshot = Err(ApiError {
            status: Some(403),
            message: "screenshots are not allowed".into(),
        });
        let message = fail(&mut session, "screenshot", json!({ "screen": 1 }));
        assert!(message.contains("General tab"), "{message}");
        assert!(message.contains("screen_info"), "{message}");
    }

    #[test]
    fn replace_previous_and_the_color_are_passed_on() {
        let mut session = session();
        let args = json!({ "x": 1, "y": 2, "label": "Two", "replace_previous": true,
                           "color": "blue" });
        let result = call(&mut session, "step", args);
        assert_eq!(
            result["content"][0]["text"],
            "Drawn (ids 1, 2). It stays until you clear it or replace it."
        );
        let body = drawn(&session);
        assert_eq!(body["replace"], true);
        assert_eq!(body["shapes"][0]["kind"], "number");
        assert_eq!(body["shapes"][0]["color"], "blue");
        assert_eq!(body["shapes"][1]["color"], "blue");

        call(&mut session, "step", json!({ "x": 1, "y": 2, "number": 3 }));
        let body = drawn(&session);
        assert_eq!(body["replace"], false);
        assert_eq!(body["shapes"][0]["value"], 3);
        assert_eq!(body["shapes"][0]["color"], Value::Null);
    }

    #[test]
    fn mistakes_in_the_arguments_are_explained_without_asking_the_app() {
        let mut session = session();
        assert_eq!(fail(&mut session, "point_at", json!({})), "`x` is missing");
        let message = fail(&mut session, "point_at", json!({ "x": "left", "y": 1 }));
        assert_eq!(message, "`x` has to be a number");
        let message = fail(
            &mut session,
            "point_at",
            json!({ "x": 1, "y": 1, "screen": 0 }),
        );
        assert!(message.contains("`screen`"), "{message}");
        let args = json!({ "x": 1, "y": 1, "width": 1, "height": 1, "shape": "star" });
        assert!(fail(&mut session, "highlight", args).contains("rectangle or ellipse"));
        assert!(session.api.requests.is_empty());
        // Numbers in text are understood.
        call(
            &mut session,
            "write",
            json!({ "x": "10", "y": 20.4, "text": "Hi" }),
        );
        assert_eq!(shapes(&session)[0]["at"], json!([10, 20]));
    }

    #[test]
    fn an_unknown_screen_is_asked_for_again_and_then_explained() {
        let mut session = session();
        let args = json!({ "screen": 5, "x": 1, "y": 1, "text": "Hi" });
        let message = fail(&mut session, "write", args.clone());
        assert!(message.contains("from 1 to 2"), "{message}");
        fail(&mut session, "write", args);
        assert_eq!(session.api.requests.len(), 2);
    }

    #[test]
    fn screen_info_lists_the_screens_and_the_rules() {
        let mut session = session();
        let result = call(&mut session, "screen_info", json!({}));
        let info = result["content"][0]["text"].as_str().unwrap();
        assert!(
            info.contains("Screen 1: at -1920, 0 of the desktop, 1920x1080"),
            "{info}"
        );
        assert!(info.contains("Screen 2, the primary one"), "{info}");
        assert!(info.contains("scale 125%"), "{info}");
        assert!(info.contains("Coordinates"), "{info}");
    }

    #[test]
    fn clear_only_erases_what_the_assistant_drew() {
        let mut session = session();
        call(&mut session, "clear", json!({}));
        assert_eq!(session.api.requests, [("/clear/ai".to_string(), None)]);
    }

    #[test]
    fn every_listed_tool_can_be_called() {
        let tools = list();
        let tools = tools.as_array().unwrap();
        assert_eq!(tools.len(), 8);
        let mut session = session();
        for tool in tools {
            let name = tool["name"].as_str().unwrap();
            assert!(session.call(name, &json!({})).is_some(), "{name}");
            assert_eq!(tool["inputSchema"]["type"], "object");
            let description = tool["description"].as_str().unwrap();
            assert!(!description.is_empty());
        }
        assert!(session.call("draw", &json!({})).is_none());
    }
}
