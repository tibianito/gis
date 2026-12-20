//! What other apps can ask for, through the API. Nothing here can do more harm
//! than what `undo` fixes, because the one asking may be anyone in a chat.

use gpui_kit::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::draw::DrawRequest;
use crate::drawing::custom_pen::{CustomPen, ToolId, slug};
use crate::drawing::history::StrokeId;
use crate::drawing::pen::{Opacity, PenColor, PenWidth, Rgb};
use crate::drawing::tools::Tool;
use crate::state::InkState;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Does nothing: the answer to every command is the state.
    State,
    Tool(Tool),
    /// The slug of a pen of the user.
    Pen(String),
    /// One that has a name, also if it is not in the settings.
    Color(Rgb),
    /// By its number, from 1.
    ListedColor(usize),
    Custom,
    /// Changes the custom color and selects it.
    CustomColor(Rgb),
    StepColor(i8),
    Width(PenWidth),
    StepWidth(i8),
    StepEraser(i8),
    Opacity(Opacity),
    /// In percentage points.
    AddOpacity(i8),
    Undo,
    Redo,
    Clear,
    /// As the global shortcut.
    Toggle,
    Show,
    Hide,
    /// What other apps draw, apart from the user's strokes.
    Draw(DrawRequest),
    /// Some of what they drew, by the numbers `Draw` answered.
    Erase(Vec<usize>),
    /// All of what they drew.
    ClearApart,
    Screens,
    /// Of the screen with this number, from 1, if the user allows it.
    Screenshot(usize),
}

/// Why a command was not run, for the status of the answer.
#[derive(Debug, PartialEq)]
pub struct Refusal {
    pub status: &'static str,
    pub message: String,
}

impl Refusal {
    pub fn bad(message: impl Into<String>) -> Self {
        Self {
            status: "400 Bad Request",
            message: message.into(),
        }
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self {
            status: "403 Forbidden",
            message: message.into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EraseRequest {
    ids: Vec<usize>,
}

impl Command {
    /// From something like `color/blue`.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim_matches('/').to_lowercase();
        let (name, value) = match text.split_once('/') {
            Some((name, value)) => (name.trim(), Some(value.trim())),
            None => (text.trim(), None),
        };
        let command = match (name, value) {
            ("state", None) => Self::State,
            ("screens", None) => Self::Screens,
            ("clear", Some("ai")) => Self::ClearApart,
            ("screenshot", Some(value)) => match value.parse::<usize>() {
                Ok(number) if number > 0 => Self::Screenshot(number),
                _ => return Err("the screen has to be a number from 1, as `screenshot/1`".into()),
            },
            ("draw" | "erase", _) => {
                return Err(format!("`{name}` is a POST request with a JSON body"));
            }
            ("undo", None) => Self::Undo,
            ("redo", None) => Self::Redo,
            ("clear", None) => Self::Clear,
            ("toggle", None) => Self::Toggle,
            ("show", None) => Self::Show,
            ("hide", None) => Self::Hide,
            ("tool", Some(value)) => Self::parse_tool(value)?,
            ("pen", Some(value)) => Self::Pen(slug(value)),
            ("color", Some(value)) => Self::parse_color(value)?,
            ("width", Some(value)) => Self::parse_width(value)?,
            ("eraser", Some(value)) => Self::StepEraser(
                parse_steps(value).ok_or("the eraser size has to be like +1 or -1")?,
            ),
            ("opacity", Some(value)) => Self::parse_opacity(value)?,
            ("tool" | "pen" | "color" | "width" | "eraser" | "opacity", None) => {
                return Err(format!("`{name}` needs a value, as in `{name}/...`"));
            }
            _ => return Err("there is no such command".into()),
        };
        Ok(command)
    }

    fn parse_tool(value: &str) -> Result<Self, String> {
        let names = Tool::ALL.map(|tool| (tool.id(), tool));
        find("tool-", &names, value).map(Self::Tool)
    }

    fn parse_color(value: &str) -> Result<Self, String> {
        match value {
            "next" => return Ok(Self::StepColor(1)),
            "previous" => return Ok(Self::StepColor(-1)),
            _ => {}
        }
        // In an address, what follows a `#` is not sent.
        let hex = format!("#{}", value.trim_start_matches('#'));
        if let Ok(color) = Rgb::try_from(hex) {
            return Ok(Self::CustomColor(color));
        }
        if value == "custom" {
            return Ok(Self::Custom);
        }
        // The codes, which may also be only digits, are longer.
        if let Ok(number) = value.parse::<u8>()
            && number > 0
        {
            return Ok(Self::ListedColor(number.into()));
        }
        find("", &Rgb::NAMED, value)
            .map(Self::Color)
            .map_err(|error| {
                format!("{error}, custom, next, previous, a number like 1 or a code like ff7a00")
            })
    }

    fn parse_width(value: &str) -> Result<Self, String> {
        if let Some(steps) = parse_steps(value) {
            return Ok(Self::StepWidth(steps));
        }
        let names = PenWidth::PRESETS.map(|(width, id)| (id, width));
        find("width-", &names, value)
            .map(Self::Width)
            .map_err(|error| format!("{error}, +1 or -1"))
    }

    fn parse_opacity(value: &str) -> Result<Self, String> {
        if let Some(points) = parse_steps(value) {
            return Ok(Self::AddOpacity(points));
        }
        let (min, max) = (Opacity::MIN.percentage(), Opacity::MAX.percentage());
        let percentage = value.trim_end_matches('%').parse::<u8>().ok();
        percentage
            .map(f32::from)
            .filter(|percentage| (min..=max).contains(percentage))
            .map(|percentage| Self::Opacity(Opacity::new(percentage)))
            .ok_or_else(|| format!("the opacity has to be from {min} to {max}, or like +10 or -10"))
    }

    /// It only fails if it is about a pen that does not exist.
    /// From a `POST` to `path`, such as `draw`, with `body`.
    pub fn parse_post(path: &str, body: &[u8]) -> Result<Self, Refusal> {
        let invalid =
            |error: serde_json::Error| Refusal::bad(format!("the body is not valid: {error}"));
        match path.trim_matches('/').to_lowercase().as_str() {
            "draw" => serde_json::from_slice(body)
                .map(Self::Draw)
                .map_err(invalid),
            "erase" => serde_json::from_slice::<EraseRequest>(body)
                .map(|request| Self::Erase(request.ids))
                .map_err(invalid),
            _ => Err(Refusal {
                status: "405 Method Not Allowed",
                message: "only `draw` and `erase` take POST; the rest are GET".into(),
            }),
        }
    }

    /// Runs it, and says what it gives: the state after it, unless it is about what
    /// other apps draw or about the screens. For a screenshot, it only says that it
    /// can be taken.
    pub fn answer(
        self,
        state: &mut InkState,
        cx: &mut Context<InkState>,
    ) -> Result<Value, Refusal> {
        match self {
            Self::Draw(request) => {
                let ids = request.run(state, cx).map_err(Refusal::bad)?;
                Ok(json!({ "ids": ids }))
            }
            Self::Erase(ids) => {
                let ids: Vec<_> = ids.into_iter().map(StrokeId::from_number).collect();
                state.erase_apart(&ids, cx);
                Ok(json!({ "ids": [] }))
            }
            Self::ClearApart => {
                state.clear_apart(cx);
                Ok(json!({ "ids": [] }))
            }
            Self::Screens => Ok(json!({ "screens": crate::system::screen::screens() })),
            Self::Screenshot(_) if !state.settings().allows_screenshots => Err(Refusal::forbidden(
                "the user has not allowed screenshots: it is in the settings of gis",
            )),
            Self::Screenshot(_) => Ok(Value::Null),
            command => {
                command.run(state, cx).map_err(Refusal::bad)?;
                Ok(json!(Report::new(state)))
            }
        }
    }

    pub fn run(self, state: &mut InkState, cx: &mut Context<InkState>) -> Result<(), String> {
        match self {
            Self::State => {}
            Self::Draw(_)
            | Self::Erase(_)
            | Self::ClearApart
            | Self::Screens
            | Self::Screenshot(_) => {
                return Err("this one has an answer of its own: see `answer`".into());
            }
            Self::Tool(tool) => {
                // Otherwise it would draw without being seen.
                if tool != Tool::Pointer {
                    state.set_hidden(false, cx);
                }
                state.set_tool(tool, cx);
            }
            Self::Pen(name) => {
                let pens = &state.settings().pens;
                let Some(pen) = pens.iter().find(|pen| pen.slug() == name) else {
                    let names: Vec<_> = pens.iter().map(CustomPen::slug).collect();
                    return Err(match names[..] {
                        [] => "there are no pens: they are made in the settings".into(),
                        _ => format!("the pen has to be one of: {}", names.join(", ")),
                    });
                };
                let id = pen.id;
                state.set_hidden(false, cx);
                state.set_pen(id, cx);
            }
            Self::Color(color) => state.set_rgb(color, cx),
            Self::ListedColor(number) => {
                let count = state.settings().colors.len();
                if number > count {
                    return Err(match count {
                        0 => "there are no colors with a number: they are in the settings".into(),
                        _ => format!("the number of the color has to be from 1 to {count}"),
                    });
                }
                state.set_color(PenColor::Listed(number - 1), cx);
            }
            Self::Custom => state.set_color(PenColor::Custom, cx),
            Self::CustomColor(color) => {
                // Its panel would go on showing the previous one.
                state.close_panel(cx);
                state.set_custom_color(color, cx);
            }
            Self::StepColor(steps) => state.step_color(steps.into(), cx),
            Self::Width(width) => state.set_width(width, cx),
            Self::StepWidth(steps) => state.step_width(steps.into(), cx),
            Self::StepEraser(steps) => state.set_eraser(state.pen().eraser.step(steps.into()), cx),
            Self::Opacity(opacity) => state.set_opacity(opacity, cx),
            Self::AddOpacity(points) => {
                let percentage = state.pen().opacity.percentage() + f32::from(points);
                state.set_opacity(Opacity::new(percentage), cx);
            }
            Self::Undo => state.undo(cx),
            Self::Redo => state.redo(cx),
            Self::Clear => state.clear(cx),
            Self::Toggle => state.toggle_pointer(cx),
            Self::Show => state.set_hidden(false, cx),
            Self::Hide => state.set_hidden(true, cx),
        }
        Ok(())
    }
}

/// The one whose identifier is `prefix` and `value`.
fn find<T: Copy>(prefix: &str, options: &[(&str, T)], value: &str) -> Result<T, String> {
    let name = |id: &&str| id.trim_start_matches(prefix).to_string();
    options
        .iter()
        .find(|(id, _)| name(id) == value)
        .map(|(_, option)| *option)
        .ok_or_else(|| {
            let names: Vec<_> = options.iter().map(|(id, _)| name(id)).collect();
            format!("it has to be one of: {}", names.join(", "))
        })
}

/// With a sign, to tell them from a value.
fn parse_steps(value: &str) -> Option<i8> {
    value.starts_with(['+', '-']).then(|| value.parse().ok())?
}

/// The answer to every command. Other apps rely on these names.
#[derive(Debug, PartialEq, Serialize)]
pub struct Report {
    pub tool: String,
    /// The slug of the pen of the user, if it is one.
    pub pen: Option<String>,
    /// Its name, or `custom` if it has none.
    pub color: String,
    /// From 1, unless it is not in the list of the settings.
    pub color_number: Option<usize>,
    /// Its code.
    pub hex: Rgb,
    /// In pixels, of the strokes of `tool` or of what is selected.
    pub width: u32,
    /// In pixels.
    pub eraser: u32,
    /// A percentage.
    pub opacity: u32,
    pub hidden: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl Report {
    pub fn new(state: &InkState) -> Self {
        let (tool, pen, history) = (state.tool(), state.pen(), state.history());
        Self {
            tool: tool.id().trim_start_matches("tool-").into(),
            pen: match state.tool_id() {
                ToolId::Pen(_) => state.custom_pen().map(CustomPen::slug),
                ToolId::Tool(_) => None,
            },
            color: pen.rgb.name().unwrap_or("custom").into(),
            color_number: match pen.color {
                PenColor::Listed(index) => Some(index + 1),
                PenColor::Custom => None,
            },
            hex: pen.rgb,
            width: f32::from(state.width()).round() as u32,
            eraser: f32::from(pen.eraser.diameter()) as u32,
            opacity: pen.opacity.percentage() as u32,
            hidden: state.is_hidden(),
            can_undo: history.can_undo(),
            can_redo: history.can_redo(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, Report};
    use crate::drawing::pen::{Opacity, PenWidth, Rgb};
    use crate::drawing::tools::Tool;
    use crate::settings::Settings;
    use crate::state::InkState;
    use gpui_kit::{AppContext as _, Entity, TestAppContext};

    #[test]
    fn commands_are_understood() {
        let orange = Command::CustomColor(Rgb::new(0xff7a00));
        for (text, command) in [
            ("/state", Command::State),
            ("/clear/", Command::Clear),
            ("/tool/pen", Command::Tool(Tool::Pen)),
            ("/Tool/ Highlighter ", Command::Tool(Tool::Highlighter)),
            ("/pen/Red dashes", Command::Pen("red-dashes".into())),
            ("/pen/red-dashes", Command::Pen("red-dashes".into())),
            ("/color/blue", Command::Color(Rgb::BLUE)),
            ("/color/custom", Command::Custom),
            ("/color/2", Command::ListedColor(2)),
            ("/color/000000", Command::CustomColor(Rgb::BLACK)),
            ("/color/FF7A00", orange.clone()),
            ("/color/#ff7a00", orange),
            ("/color/previous", Command::StepColor(-1)),
            ("/width/thick", Command::Width(PenWidth::THICK)),
            ("/width/+2", Command::StepWidth(2)),
            ("/eraser/-1", Command::StepEraser(-1)),
            ("/opacity/50", Command::Opacity(Opacity::new(50.))),
            ("/opacity/-10", Command::AddOpacity(-10)),
        ] {
            assert_eq!(Command::parse(text), Ok(command), "{text}");
        }
        for tool in Tool::ALL {
            let text = tool.id().replacen('-', "/", 1);
            assert_eq!(Command::parse(&text), Ok(Command::Tool(tool)));
        }
    }

    #[test]
    fn anything_else_is_an_error() {
        for text in [
            "",
            "/",
            "/quit",
            "/tool",
            "/tool/",
            "/tool/pen/1",
            "/tool/tool-pen",
            "/color/ff7a0",
            "/color/0",
            "/color/-1",
            "/color/300",
            "/color/ñandú",
            "/width/5",
            "/width/+1000",
            "/eraser/5",
            "/opacity/5",
            "/opacity/300",
            "/undo/2",
        ] {
            assert!(Command::parse(text).is_err(), "{text}");
        }
    }

    #[gpui_kit::test]
    fn commands_change_the_state(cx: &mut TestAppContext) {
        let state = cx.new(|_| InkState::new(Settings::default()));
        let mut run = |text: &str| {
            let command = Command::parse(text).unwrap();
            state.update(cx, |state, cx| {
                command.run(state, cx).unwrap();
                Report::new(state)
            })
        };
        assert_eq!(run("state").tool, "pen");
        let report = run("color/123456");
        assert_eq!((&*report.color, report.color_number), ("custom", None));
        assert_eq!(report.hex, Rgb::new(0x123456));
        assert_eq!(run("color/next").color, "black");
        let report = run("color/2");
        assert_eq!((&*report.color, report.color_number), ("white", Some(2)));
        assert_eq!(run("color/custom").hex, Rgb::new(0x123456));
        assert_eq!(run("width/thick").width, 10);
        assert_eq!(run("width/-127").width, 1);
        assert_eq!(run("eraser/+127").eraser, 140);
        assert_eq!(run("opacity/55").opacity, 55);
        assert_eq!(run("opacity/+100").opacity, 100);

        assert!(run("hide").hidden);
        // Another color does not show it, but a tool does.
        assert!(run("color/blue").hidden);
        let report = run("tool/arrow");
        assert_eq!((report.tool.as_str(), report.hidden), ("arrow", false));
        assert_eq!(run("toggle").tool, "pointer");
        assert_eq!(run("toggle").tool, "arrow");
    }

    #[gpui_kit::test]
    fn colors_are_not_changed_by_their_name(cx: &mut TestAppContext) {
        let state = cx.new(|_| InkState::new(Settings::default()));
        let mut run = |text| try_run(&state, text, cx);
        assert_eq!(run("color/blue").unwrap().color_number, Some(6));
        let error = run("color/7").unwrap_err();
        assert_eq!(error, "the number of the color has to be from 1 to 6");
        state.update(cx, |state, cx| {
            state.edit_settings(cx, |settings| settings.remove_color(5));
        });
        let mut run = |text| try_run(&state, text, cx);
        run("color/red").unwrap();
        let report = run("color/blue").unwrap();
        assert_eq!((&*report.color, report.color_number), ("blue", None));
        state.read_with(cx, |state, _| {
            assert_eq!(state.settings().custom_color, Rgb::default());
        });
    }

    #[gpui_kit::test]
    fn pens_are_called_by_their_name(cx: &mut TestAppContext) {
        let state = cx.new(|_| InkState::default());
        assert!(try_run(&state, "pen/red-dashes", cx).is_err());
        state.update(cx, |state, cx| {
            state.edit_settings(cx, |settings| {
                let id = settings.add_pen().unwrap();
                let pen = settings.pen_mut(id).unwrap();
                pen.name = "Red dashes".into();
                pen.draws = Tool::Line;
            });
        });
        let mut run = |text| try_run(&state, text, cx);
        let report = run("pen/red-dashes").unwrap();
        assert_eq!(report.tool, "line");
        assert_eq!(report.pen.as_deref(), Some("red-dashes"));
        assert_eq!(run("toggle").unwrap().pen, None, "with the pointer");
        assert_eq!(run("tool/line").unwrap().pen, None);
        let error = run("pen/blue").unwrap_err();
        assert_eq!(error, "the pen has to be one of: red-dashes");
    }

    fn try_run(
        state: &Entity<InkState>,
        text: &str,
        cx: &mut TestAppContext,
    ) -> Result<Report, String> {
        let command = Command::parse(text).unwrap();
        state.update(cx, |state, cx| {
            command.run(state, cx).map(|()| Report::new(state))
        })
    }

    #[test]
    fn what_other_apps_draw_is_understood() {
        assert_eq!(Command::parse("/screens"), Ok(Command::Screens));
        assert_eq!(Command::parse("/clear/ai"), Ok(Command::ClearApart));
        assert_eq!(Command::parse("/screenshot/2"), Ok(Command::Screenshot(2)));
        for text in [
            "/screenshot/0",
            "/screenshot",
            "/draw",
            "/erase",
            "/clear/all",
        ] {
            assert!(Command::parse(text).is_err(), "{text}");
        }
        let erase = Command::parse_post("/erase", br#"{"ids": [3, 4]}"#);
        assert_eq!(erase, Ok(Command::Erase(vec![3, 4])));
        let draw = Command::parse_post("draw", br#"{"shapes": [], "replace": true}"#);
        assert!(matches!(draw, Ok(Command::Draw(_))));
        let refusal = Command::parse_post("draw", b"{").unwrap_err();
        assert_eq!(refusal.status, "400 Bad Request");
        let refusal = Command::parse_post("undo", b"").unwrap_err();
        assert_eq!(refusal.status, "405 Method Not Allowed");
    }

    #[gpui_kit::test]
    fn what_other_apps_draw_is_apart(cx: &mut TestAppContext) {
        let state = cx.new(|_| InkState::new(Settings::default()));
        let ask = |command, cx: &mut TestAppContext| {
            state.update(cx, |state, cx| Command::answer(command, state, cx))
        };
        let draw = |json: &str| Command::parse_post("draw", json.as_bytes()).unwrap();
        ask(Command::Hide, cx).unwrap();
        let arrow = r#"{"kind": "arrow", "from": [0, 0], "to": [50, 50]}"#;
        let ids = ask(draw(&format!(r#"{{"shapes": [{arrow}, {arrow}]}}"#)), cx).unwrap();
        assert_eq!(ids["ids"].as_array().unwrap().len(), 2);
        let replace = format!(r#"{{"shapes": [{arrow}], "replace": true}}"#);
        ask(draw(&replace), cx).unwrap();
        state.read_with(cx, |state, _| {
            assert_eq!(state.apart().strokes().count(), 1);
            assert_eq!(state.strokes().count(), 1);
            assert!(!state.is_hidden(), "it shows the app");
            assert_eq!(state.tool(), Tool::Pointer, "and leaves the mouse alone");
            assert!(
                !state.history().can_undo(),
                "the user's undo does not touch it"
            );
        });
        let number = ask(
            draw(r#"{"shapes": [{"kind": "number", "at": [9, 9]}]}"#),
            cx,
        );
        let id = number.unwrap()["ids"][0].as_u64().unwrap() as usize;
        ask(Command::Erase(vec![id]), cx).unwrap();
        state.read_with(cx, |state, _| {
            assert_eq!(state.apart().strokes().count(), 1)
        });
        ask(Command::ClearApart, cx).unwrap();
        state.read_with(cx, |state, _| assert_eq!(state.strokes().count(), 0));

        let error = ask(draw(r#"{"shapes": [{"kind": "number"}]}"#), cx).unwrap_err();
        assert_eq!(error.message, "shape 1: it needs `at`, as [x, y]");
        let error = ask(Command::Screenshot(1), cx).unwrap_err();
        assert_eq!(error.status, "403 Forbidden");
    }

    #[gpui_kit::test]
    fn clearing_also_clears_what_other_apps_drew(cx: &mut TestAppContext) {
        let state = cx.new(|_| InkState::new(Settings::default()));
        let draw = br#"{"shapes": [{"kind": "line", "from": [0, 0], "to": [9, 9]}]}"#;
        let draw = Command::parse_post("draw", draw).unwrap();
        state.update(cx, |state, cx| {
            draw.answer(state, cx).unwrap();
            Command::Clear.answer(state, cx).unwrap();
            assert_eq!(state.strokes().count(), 0);
        });
    }
}
