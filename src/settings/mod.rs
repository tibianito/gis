//! What is kept from one time to the next, and can be changed in the settings
//! window. See `file.rs` for where it is saved.

pub mod file;

use serde::{Deserialize, Serialize};

use crate::api;
use crate::drawing::custom_pen::{CustomPen, PenId, ToolId};
use crate::drawing::pen::{Opacity, PenColor, Rgb, Spotlight};
use crate::drawing::pointer::PointerStyle;
use crate::drawing::tools::Tool;
use crate::i18n::{Language, Texts};
use crate::place::Place;
use crate::system::shortcut::Shortcut;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
// Files from other versions may have more or fewer of them.
#[serde(default)]
pub struct Settings {
    pub language: Language,
    /// Where the toolbar is. `None` until it is known.
    pub toolbar: Option<Place>,
    /// Switches between the pointer and drawing from any app, unless it is off.
    pub shortcut: Option<Shortcut>,
    pub appearance: Appearance,
    /// While the mouse is not on it.
    pub toolbar_opacity: Opacity,
    pub pointer: PointerStyle,
    pub spotlight: Spotlight,
    /// Instead of ready to draw.
    pub starts_with_pointer: bool,
    /// All of them, in the order of the toolbar.
    pub tools: Vec<ToolbarTool>,
    /// Color 1, Color 2 and so on.
    pub colors: Vec<ListedColor>,
    pub pens: Vec<CustomPen>,
    pub custom_color: Rgb,
    /// Whether it is on the toolbar.
    pub shows_custom_color: bool,
    pub swatches: Vec<Rgb>,
    /// Where the API listens, or `null` to turn it off.
    pub api_port: Option<u16>,
    /// Whether apps can ask the API for screenshots, as an AI does to see what it
    /// explains. What they show leaves the computer, so it is off at first.
    pub allows_screenshots: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// As the rest of the apps.
    System,
    #[default]
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> &'static str {
        match self {
            Appearance::System => "appearance-system",
            Appearance::Light => "appearance-light",
            Appearance::Dark => "appearance-dark",
        }
    }

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            Appearance::System => texts.system,
            Appearance::Light => texts.light,
            Appearance::Dark => texts.dark,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolbarTool {
    pub tool: ToolId,
    /// Hidden ones are kept to remember their place.
    pub shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedColor {
    pub color: Rgb,
    /// Whether it is on the toolbar.
    pub shown: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            toolbar: None,
            shortcut: Some(Shortcut::default()),
            appearance: Appearance::default(),
            toolbar_opacity: Opacity::default(),
            pointer: PointerStyle::default(),
            spotlight: Spotlight::default(),
            starts_with_pointer: false,
            tools: default_tools().collect(),
            colors: default_colors(),
            pens: Vec::new(),
            custom_color: Rgb::default(),
            shows_custom_color: true,
            swatches: [0xff7a00, 0x8b3dff, 0xff3d9a, 0x00b8c4]
                .map(Rgb::new)
                .to_vec(),
            api_port: Some(api::DEFAULT_PORT),
            allows_screenshots: false,
        }
    }
}

/// The rest of the tools are there to be added. It has the ones that most people need,
/// so that the toolbar covers as little as possible.
const SHOWN_AT_FIRST: [Tool; 8] = [
    Tool::Pointer,
    Tool::Select,
    Tool::Pen,
    Tool::Highlighter,
    Tool::Arrow,
    Tool::Rectangle,
    Tool::Text,
    Tool::Eraser,
];

fn default_tools() -> impl Iterator<Item = ToolbarTool> {
    Tool::ALL.into_iter().map(|tool| ToolbarTool {
        tool: ToolId::Tool(tool),
        shown: SHOWN_AT_FIRST.contains(&tool),
    })
}

fn default_colors() -> Vec<ListedColor> {
    let shown = [Rgb::BLACK, Rgb::WHITE, Rgb::RED].map(|color| (color, true));
    let hidden = [Rgb::YELLOW, Rgb::GREEN, Rgb::BLUE].map(|color| (color, false));
    let colors = shown.into_iter().chain(hidden);
    colors
        .map(|(color, shown)| ListedColor { color, shown })
        .collect()
}

impl Settings {
    /// The ones that fit in the panel.
    pub const MAX_SWATCHES: usize = 18;
    /// So that the toolbar fits in any display.
    pub const MAX_PENS: usize = 12;
    /// The same, without the custom one.
    pub const MAX_COLORS: usize = 12;

    /// Fixes what the app relies on. The file may have been written by hand.
    pub fn tidy(mut self) -> Self {
        let mut pens: Vec<CustomPen> = Vec::new();
        for mut pen in self.pens {
            let is_new = pens.iter().all(|other| other.id != pen.id);
            if is_new && pen.draws.can_be_pen() && pens.len() < Self::MAX_PENS {
                pen.name = pen.name.chars().take(CustomPen::MAX_NAME).collect();
                pens.push(pen);
            }
        }
        self.pens = pens;
        let (min, max) = (PointerStyle::MIN_SIZE, PointerStyle::MAX_SIZE);
        self.pointer.size = self.pointer.size.clamp(min, max);

        // The app always saves all of them, so the few that are missing are new in this
        // version. When it is most of them, someone has chosen the rest by hand.
        let is_by_hand = self.tools.len() < Tool::ALL.len() / 2;
        let defaults = default_tools().map(|item| ToolbarTool {
            shown: item.shown && !is_by_hand,
            ..item
        });
        let pens = self.pens.iter().map(|pen| ToolbarTool {
            tool: ToolId::Pen(pen.id),
            shown: false,
        });
        let missing = defaults.chain(pens);
        let mut tools: Vec<ToolbarTool> = Vec::new();
        for item in self.tools.iter().copied().chain(missing) {
            let exists = match item.tool {
                ToolId::Tool(_) => true,
                ToolId::Pen(id) => self.pen(id).is_some(),
            };
            if exists && tools.iter().all(|other| other.tool != item.tool) {
                tools.push(item);
            }
        }
        // With the ones they go with.
        for pair in Tool::ALL.windows(2) {
            let [previous, tool] = [pair[0], pair[1]].map(ToolId::Tool);
            let place = |tools: &[ToolbarTool], id| tools.iter().position(|item| item.tool == id);
            if !self.tools.iter().any(|item| item.tool == tool)
                && let Some(from) = place(&tools, tool)
            {
                let item = tools.remove(from);
                let to = place(&tools, previous).map_or(tools.len(), |index| index + 1);
                tools.insert(to, item);
            }
        }
        self.tools = tools;
        if self.shown_tools().next().is_none() {
            self.restore_tools();
        }
        self.colors.truncate(Self::MAX_COLORS);
        if self.shown_colors().is_empty() {
            self.shows_custom_color = true;
        }
        self
    }

    /// In the chosen language.
    pub fn texts(&self) -> &'static Texts {
        self.language.texts()
    }

    pub fn pen(&self, id: PenId) -> Option<&CustomPen> {
        self.pens.iter().find(|pen| pen.id == id)
    }

    pub fn pen_mut(&mut self, id: PenId) -> Option<&mut CustomPen> {
        self.pens.iter_mut().find(|pen| pen.id == id)
    }

    /// Makes a pen and adds it to the toolbar, unless there are too many.
    pub fn add_pen(&mut self) -> Option<PenId> {
        if self.pens.len() >= Self::MAX_PENS {
            return None;
        }
        let last = self.pens.iter().map(|pen| pen.id.0).max();
        let id = PenId(last.unwrap_or(0).checked_add(1)?);
        let name = (self.texts().pen_name)(id.0);
        self.pens.push(CustomPen {
            name,
            ..CustomPen::new(id)
        });
        let item = ToolbarTool {
            tool: ToolId::Pen(id),
            shown: true,
        };
        // With the rest of the ones that draw.
        let eraser = ToolId::Tool(Tool::Eraser);
        let before = self.tools.iter().position(|item| item.tool == eraser);
        self.tools.insert(before.unwrap_or(self.tools.len()), item);
        Some(id)
    }

    pub fn remove_pen(&mut self, id: PenId) {
        self.pens.retain(|pen| pen.id != id);
        self.tools.retain(|item| item.tool != ToolId::Pen(id));
        if self.shown_tools().next().is_none() {
            self.restore_tools();
        }
    }

    /// The ones on the toolbar.
    pub fn shown_tools(&self) -> impl Iterator<Item = ToolId> {
        let shown = self.tools.iter().filter(|item| item.shown);
        shown.map(|item| item.tool)
    }

    /// Adds `tool` to the toolbar or removes it, but never the last one.
    pub fn show_tool(&mut self, tool: ToolId, shown: bool) {
        if !shown && self.shown_tools().all(|other| other == tool) {
            return;
        }
        if let Some(item) = self.tools.iter_mut().find(|item| item.tool == tool) {
            item.shown = shown;
        }
    }

    /// Exchanges `tool` with the next one or the previous one, if there is.
    pub fn move_tool(&mut self, tool: ToolId, forward: bool) {
        let index = self.tools.iter().position(|item| item.tool == tool);
        let other = index.and_then(|index| match forward {
            true => Some(index + 1),
            false => index.checked_sub(1),
        });
        if let (Some(index), Some(other)) = (index, other)
            && other < self.tools.len()
        {
            self.tools.swap(index, other);
        }
    }

    /// The tools there were at first. The pens stay, at the end.
    pub fn restore_tools(&mut self) {
        let pens = self.pens.iter().map(|pen| ToolId::Pen(pen.id));
        let is_shown = |tool| self.shown_tools().any(|shown| shown == tool);
        let pens = pens.map(|tool| ToolbarTool {
            tool,
            shown: is_shown(tool),
        });
        self.tools = default_tools().chain(pens).collect();
    }

    /// The ones on the toolbar.
    pub fn shown_colors(&self) -> Vec<PenColor> {
        let listed = self.colors.iter().enumerate();
        let shown = listed.filter(|(_, item)| item.shown);
        let shown = shown.map(|(index, _)| PenColor::Listed(index));
        let custom = self.shows_custom_color.then_some(PenColor::Custom);
        shown.chain(custom).collect()
    }

    /// Adds `color` to the toolbar or removes it, but never the last one.
    pub fn show_color(&mut self, color: PenColor, shown: bool) {
        if !shown && self.shown_colors().iter().all(|other| *other == color) {
            return;
        }
        match color {
            PenColor::Custom => self.shows_custom_color = shown,
            PenColor::Listed(index) => {
                if let Some(item) = self.colors.get_mut(index) {
                    item.shown = shown;
                }
            }
        }
    }

    /// What `color` is like.
    pub fn rgb(&self, color: PenColor) -> Rgb {
        let listed = match color {
            PenColor::Listed(index) => self.colors.get(index),
            PenColor::Custom => None,
        };
        listed.map_or(self.custom_color, |item| item.color)
    }

    pub fn set_color(&mut self, color: PenColor, rgb: Rgb) {
        match color {
            PenColor::Custom => self.custom_color = rgb,
            PenColor::Listed(index) => {
                if let Some(item) = self.colors.get_mut(index) {
                    item.color = rgb;
                }
            }
        }
    }

    /// The one of the list that is like `rgb`, or else the custom one.
    pub fn color_of(&self, rgb: Rgb) -> PenColor {
        let find = |shown| {
            let wanted = ListedColor { color: rgb, shown };
            self.colors.iter().position(|item| *item == wanted)
        };
        // The one on the toolbar if there are two.
        let index = find(true).or_else(|| find(false));
        index.map_or(PenColor::Custom, PenColor::Listed)
    }

    /// The one to start with: red, as it is easy to see on almost anything, unless it
    /// is not on the toolbar.
    pub fn first_color(&self) -> PenColor {
        let shown = self.shown_colors();
        let red = shown.iter().find(|color| self.rgb(**color) == Rgb::RED);
        let first = red.or(shown.first()).copied();
        first.unwrap_or(PenColor::Custom)
    }

    /// Adds another one to the list and to the toolbar, unless there are too many.
    pub fn add_color(&mut self) -> Option<PenColor> {
        if self.colors.len() >= Self::MAX_COLORS {
            return None;
        }
        // One that is not there yet, to tell it apart.
        let named = Rgb::NAMED.into_iter().map(|(_, color)| color);
        let mut others = self.swatches.iter().copied().chain(named);
        let is_new = |color: &Rgb| self.color_of(*color) == PenColor::Custom;
        let color = others.find(is_new).unwrap_or(self.custom_color);
        self.colors.push(ListedColor { color, shown: true });
        Some(PenColor::Listed(self.colors.len() - 1))
    }

    /// The ones after it take the previous number.
    pub fn remove_color(&mut self, index: usize) {
        if index < self.colors.len() {
            self.colors.remove(index);
        }
        if self.shown_colors().is_empty() {
            self.shows_custom_color = true;
        }
    }

    /// The list there was at first. What the custom color is like stays.
    pub fn restore_colors(&mut self) {
        self.colors = default_colors();
        self.shows_custom_color = true;
    }
}

#[cfg(test)]
mod tests {
    use super::{ListedColor, SHOWN_AT_FIRST, Settings, ToolbarTool, default_tools};
    use crate::drawing::custom_pen::{CustomPen, PenId, ToolId};
    use crate::drawing::pen::{PenColor, Rgb};
    use crate::drawing::tools::Tool;

    const PEN: ToolId = ToolId::Tool(Tool::Pen);
    const POINTER: ToolId = ToolId::Tool(Tool::Pointer);
    const SELECT: ToolId = ToolId::Tool(Tool::Select);

    fn shown(settings: &Settings) -> Vec<ToolId> {
        settings.shown_tools().collect()
    }

    #[test]
    fn tools_keep_their_place_when_hidden() {
        let mut settings = Settings::default();
        let before = shown(&settings);
        settings.show_tool(PEN, false);
        assert_eq!(shown(&settings).len(), before.len() - 1);
        settings.show_tool(PEN, true);
        assert_eq!(shown(&settings), before);

        settings.move_tool(SELECT, false);
        assert_eq!(shown(&settings)[..2], [SELECT, POINTER]);
        settings.move_tool(SELECT, false);
        assert_eq!(shown(&settings)[..2], [SELECT, POINTER], "it is the first");
        settings.move_tool(SELECT, true);
        assert_eq!(shown(&settings), before);
        settings.move_tool(ToolId::Tool(Tool::Eraser), true);
        assert_eq!(shown(&settings), before, "it is the last");
    }

    #[test]
    fn something_always_remains() {
        let mut settings = Settings::default();
        for tool in Tool::ALL {
            settings.show_tool(ToolId::Tool(tool), false);
        }
        assert_eq!(shown(&settings).len(), 1);
        for color in settings.shown_colors() {
            settings.show_color(color, false);
        }
        assert_eq!(settings.shown_colors(), [PenColor::Custom]);
        settings.show_color(PenColor::Listed(0), true);
        settings.show_color(PenColor::Custom, false);
        settings.remove_color(0);
        assert_eq!(settings.shown_colors(), [PenColor::Custom]);
        settings.restore_tools();
        settings.restore_colors();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn colors_are_numbered_by_their_place() {
        let mut settings = Settings::default();
        let [black, red, yellow] = [0, 2, 3].map(PenColor::Listed);
        let shown = [black, PenColor::Listed(1), red, PenColor::Custom];
        assert_eq!(settings.shown_colors(), shown);
        assert_eq!(settings.first_color(), red);
        assert_eq!(settings.color_of(Rgb::YELLOW), yellow);
        assert_eq!(settings.color_of(Rgb::new(0x123456)), PenColor::Custom);

        settings.remove_color(0);
        assert_eq!(settings.rgb(black), Rgb::WHITE);
        assert_eq!(settings.color_of(Rgb::YELLOW), red);
        settings.show_color(PenColor::Listed(1), false);
        assert_eq!(settings.first_color(), black, "red is not there");
        // Of two that are the same, the one on the toolbar.
        settings.set_color(red, Rgb::WHITE);
        settings.show_color(black, false);
        settings.show_color(red, true);
        assert_eq!(settings.color_of(Rgb::WHITE), red);

        while settings.add_color().is_some() {}
        assert_eq!(settings.colors.len(), Settings::MAX_COLORS);
        assert_eq!(settings, settings.clone().tidy(), "nothing to fix");
    }

    #[test]
    fn pens_go_to_the_toolbar() {
        let mut settings = Settings::default();
        let pens: Vec<_> = std::iter::from_fn(|| settings.add_pen()).collect();
        assert_eq!(pens.len(), Settings::MAX_PENS);
        assert_eq!(settings, settings.clone().tidy(), "nothing to fix");
        let tools = shown(&settings);
        assert_eq!(tools.last(), Some(&ToolId::Tool(Tool::Eraser)));
        assert!(tools.contains(&ToolId::Pen(pens[0])));

        settings.restore_tools();
        assert!(shown(&settings).contains(&ToolId::Pen(pens[0])));
        // If the last one on the toolbar is removed, the default ones return.
        for tool in Tool::ALL {
            settings.show_tool(ToolId::Tool(tool), false);
        }
        for pen in pens {
            settings.remove_pen(pen);
        }
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn mistakes_are_fixed() {
        let pen = CustomPen::new(PenId(1));
        let eraser = CustomPen {
            id: PenId(2),
            draws: Tool::Eraser,
            ..pen.clone()
        };
        let shown_tool = |tool| ToolbarTool { tool, shown: true };
        let unknown = ToolId::Pen(PenId(9));
        let settings = Settings {
            pens: vec![pen.clone(), eraser, pen.clone()],
            tools: [PEN, unknown, PEN].map(shown_tool).to_vec(),
            colors: vec![
                ListedColor {
                    color: Rgb::RED,
                    shown: false
                };
                Settings::MAX_COLORS + 1
            ],
            shows_custom_color: false,
            ..Default::default()
        }
        .tidy();
        assert_eq!(settings.pens, std::slice::from_ref(&pen));
        assert_eq!(shown(&settings), [PEN]);
        // The rest are there to be added.
        assert_eq!(settings.tools.len(), Tool::ALL.len() + 1);
        assert_eq!(settings.colors.len(), Settings::MAX_COLORS);
        assert_eq!(settings.shown_colors(), [PenColor::Custom]);

        // The new tools go where they would have been.
        let mut old = Settings::default();
        let is_new = |tool| match tool {
            ToolId::Tool(tool) => tool == Tool::Text || !SHOWN_AT_FIRST.contains(&tool),
            ToolId::Pen(_) => false,
        };
        old.tools.retain(|item| !is_new(item.tool));
        assert_eq!(old.tidy(), Settings::default());

        let empty = Settings {
            tools: Vec::new(),
            ..Default::default()
        };
        assert_eq!(empty.tidy().tools, default_tools().collect::<Vec<_>>());
    }
}
