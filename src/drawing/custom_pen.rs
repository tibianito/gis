//! The pens the user makes: a tool with its own color, width, style and so on.

use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};

use crate::drawing::pen::{Fill, LineStyle, Opacity, Pen, PenColor, PenWidth, Rgb};
use crate::drawing::tools::Tool;
use crate::i18n::{ENGLISH, Texts};

/// Never the one of another pen, also if they have the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PenId(pub u32);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CustomPen {
    pub id: PenId,
    pub name: String,
    /// What it draws, as one of the tools that do.
    pub draws: Tool,
    #[serde(default)]
    pub style: LineStyle,
    /// Only for some of the tools.
    #[serde(default)]
    pub fill: Fill,
    #[serde(default)]
    pub color: Rgb,
    #[serde(default)]
    pub width: PenWidth,
    #[serde(default)]
    pub opacity: Opacity,
}

impl CustomPen {
    /// In characters.
    pub const MAX_NAME: usize = 24;

    pub fn new(id: PenId) -> Self {
        Self {
            id,
            name: String::new(),
            draws: Tool::Pen,
            style: LineStyle::Dashed,
            fill: Fill::default(),
            color: Rgb::default(),
            width: PenWidth::default(),
            opacity: Opacity::default(),
        }
    }

    /// The name, or something to tell it apart if it has none.
    pub fn label(&self, texts: &Texts) -> String {
        match self.name.trim() {
            "" => (texts.pen_name)(self.id.0),
            name => name.into(),
        }
    }

    /// How it is called in an address, such as `red-dashes`.
    pub fn slug(&self) -> String {
        slug(&self.label(&ENGLISH))
    }

    /// What it draws with. The rest stays as in `pen`.
    pub fn ink(&self, pen: &Pen) -> Pen {
        Pen {
            color: PenColor::Custom,
            rgb: self.color,
            width: self.width,
            opacity: self.opacity,
            style: self.style,
            fill: self.fill,
            eraser: pen.eraser,
            spotlight: pen.spotlight,
        }
    }
}

/// In lowercase, and with hyphens instead of spaces and punctuation.
pub fn slug(text: &str) -> String {
    let words = text.split(|letter: char| !letter.is_alphanumeric());
    let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
    words.join("-").to_lowercase()
}

/// Something to draw with: one of the app, or a pen of the user. In a file, it is
/// the name of the first or the number of the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ToolId {
    Tool(Tool),
    Pen(PenId),
}

impl ToolId {
    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> SharedString {
        match self {
            ToolId::Tool(tool) => tool.id().into(),
            ToolId::Pen(PenId(id)) => format!("pen-{id}").into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{PenId, ToolId, slug};
    use crate::drawing::tools::Tool;

    #[test]
    fn slugs_have_no_spaces() {
        assert_eq!(slug("  Red dashes (thick) "), "red-dashes-thick");
        assert_eq!(slug("Línea 2"), "línea-2");
        assert_eq!(slug("red-dashes"), "red-dashes");
    }

    #[test]
    fn tools_and_pens_can_be_told_apart_in_a_file() {
        let tools = [ToolId::Tool(Tool::Arrow), ToolId::Pen(PenId(3))];
        let json = serde_json::to_string(&tools).unwrap();
        assert_eq!(json, r#"["arrow",3]"#);
        assert_eq!(serde_json::from_str::<[ToolId; 2]>(&json).unwrap(), tools);
    }
}
