//! What strokes are drawn with: the available colors, widths and so on.

use std::fmt;

use gpui_kit::*;
use serde::{Deserialize, Serialize};

use crate::i18n::Texts;

/// What is chosen for the next strokes, and the eraser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pen {
    /// Where `rgb` comes from.
    pub color: PenColor,
    /// Without the opacity.
    pub rgb: Rgb,
    pub width: PenWidth,
    pub opacity: Opacity,
    pub style: LineStyle,
    pub fill: Fill,
    pub eraser: EraserSize,
    /// As the settings say.
    pub spotlight: Spotlight,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            color: PenColor::Custom,
            rgb: Rgb::RED,
            width: PenWidth::default(),
            opacity: Opacity::default(),
            style: LineStyle::default(),
            fill: Fill::default(),
            eraser: EraserSize::default(),
            spotlight: Spotlight::default(),
        }
    }
}

impl Pen {
    pub fn hsla(&self) -> Hsla {
        Hsla::from(self.rgb).opacity(self.opacity.fraction())
    }
}

/// In a file, it is like `#ff7a00`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(u32);

impl Rgb {
    pub const RED: Self = Self(0xff0000);
    pub const YELLOW: Self = Self(0xffd400);
    pub const GREEN: Self = Self(0x00b140);
    pub const BLUE: Self = Self(0x0a7cff);
    pub const BLACK: Self = Self(0x000000);
    pub const WHITE: Self = Self(0xffffff);

    /// The ones that have a name, as other apps know them.
    pub const NAMED: [(&'static str, Self); 6] = [
        ("red", Self::RED),
        ("yellow", Self::YELLOW),
        ("green", Self::GREEN),
        ("blue", Self::BLUE),
        ("black", Self::BLACK),
        ("white", Self::WHITE),
    ];

    pub const fn new(hex: u32) -> Self {
        Self(hex)
    }

    /// The one in [`NAMED`](Self::NAMED), if it is there.
    pub fn name(self) -> Option<&'static str> {
        let mut named = Self::NAMED.into_iter();
        named
            .find(|(_, color)| *color == self)
            .map(|(name, _)| name)
    }

    /// Its name, or its code if it has none.
    pub fn label(self, texts: &Texts) -> String {
        match self {
            Self::RED => texts.red.into(),
            Self::YELLOW => texts.yellow.into(),
            Self::GREEN => texts.green.into(),
            Self::BLUE => texts.blue.into(),
            Self::BLACK => texts.black.into(),
            Self::WHITE => texts.white.into(),
            _ => self.to_string(),
        }
    }
}

impl Default for Rgb {
    fn default() -> Self {
        Self(0xff7a00)
    }
}

impl From<Rgb> for Hsla {
    fn from(color: Rgb) -> Self {
        rgb(color.0).into()
    }
}

/// Without the opacity.
impl From<Hsla> for Rgb {
    fn from(color: Hsla) -> Self {
        let Rgba { r, g, b, .. } = color.into();
        let [r, g, b] = [r, g, b].map(|channel| (channel.clamp(0., 1.) * 255.).round() as u32);
        Self(r << 16 | g << 8 | b)
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "#{:06x}", self.0)
    }
}

impl From<Rgb> for String {
    fn from(color: Rgb) -> Self {
        color.to_string()
    }
}

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        text.strip_prefix('#')
            .filter(|digits| digits.len() == 6 && !digits.starts_with('+'))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(Self)
            .ok_or_else(|| format!("`{text}` is not a color like #ff7a00"))
    }
}

/// One of the colors to choose from. What each one is like is in the
/// [`Settings`](crate::settings::Settings).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenColor {
    /// By its place in the list, from 0.
    Listed(usize),
    /// The one with its own panel on the toolbar.
    Custom,
}

impl PenColor {
    /// Stable identifier, used as the button's `ElementId`. It has the number the user
    /// sees.
    pub fn id(self) -> SharedString {
        match self {
            PenColor::Listed(index) => format!("color-{}", index + 1).into(),
            PenColor::Custom => "color-custom".into(),
        }
    }

    /// Such as "Color 1".
    pub fn label(self, texts: &Texts) -> String {
        match self {
            PenColor::Listed(index) => (texts.color_number)(index + 1),
            PenColor::Custom => texts.custom.into(),
        }
    }

    /// Also says what `color` is like, as it is the only thing there is on its button.
    pub fn full_label(self, color: Rgb, texts: &Texts) -> String {
        match self {
            PenColor::Listed(_) => format!("{} ({})", self.label(texts), color.label(texts)),
            PenColor::Custom => texts.custom_color.into(),
        }
    }

    /// The one that is `steps` to the right in `colors`, or to the left if
    /// negative. After the last one comes the first. From one that is not there,
    /// the closest is the first or the last.
    pub fn step(self, steps: i32, colors: &[Self]) -> Self {
        let count = colors.len() as i32;
        if count == 0 || steps == 0 {
            return self;
        }
        let index = colors.iter().position(|color| *color == self);
        let index = index.map_or(if steps > 0 { -1 } else { count }, |index| index as i32);
        colors[(index + steps).rem_euclid(count) as usize]
    }
}

/// How the lines are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

impl LineStyle {
    pub const ALL: [LineStyle; 4] = [
        LineStyle::Solid,
        LineStyle::Dashed,
        LineStyle::Dotted,
        LineStyle::DashDot,
    ];

    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> &'static str {
        match self {
            LineStyle::Solid => "style-solid",
            LineStyle::Dashed => "style-dashed",
            LineStyle::Dotted => "style-dotted",
            LineStyle::DashDot => "style-dash-dot",
        }
    }

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            LineStyle::Solid => texts.solid,
            LineStyle::Dashed => texts.dashed,
            LineStyle::Dotted => texts.dotted,
            LineStyle::DashDot => texts.dash_dot,
        }
    }

    /// The lengths of each dash and of the gap after it, in times the width of
    /// the line. None if it is solid. With round ends, each dash is one width
    /// longer than it says here, and each gap one shorter.
    pub fn dashes(self) -> &'static [f32] {
        /// Not zero, because some graphics libraries would leave it out.
        const DOT: f32 = 0.01;
        match self {
            LineStyle::Solid => &[],
            LineStyle::Dashed => &[2.5, 2.5],
            LineStyle::Dotted => &[DOT, 2.],
            LineStyle::DashDot => &[2.5, 2.2, DOT, 2.2],
        }
    }
}

/// What is inside rectangles and ellipses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fill {
    #[default]
    Empty,
    /// The same color as the edge, but much lighter, to highlight what is below.
    Tinted,
    /// The same as the edge, to cover what is below.
    Solid,
}

impl Fill {
    pub const ALL: [Fill; 3] = [Fill::Empty, Fill::Tinted, Fill::Solid];

    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> &'static str {
        match self {
            Fill::Empty => "fill-empty",
            Fill::Tinted => "fill-tinted",
            Fill::Solid => "fill-solid",
        }
    }

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            Fill::Empty => texts.empty,
            Fill::Tinted => texts.tinted,
            Fill::Solid => texts.filled,
        }
    }
}

/// It darkens the screen but for the area that is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spotlight {
    pub area: Area,
    /// How opaque the rest is.
    pub darkness: Opacity,
}

impl Default for Spotlight {
    fn default() -> Self {
        Self {
            area: Area::default(),
            darkness: Opacity(60),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Area {
    #[default]
    Rectangle,
    Ellipse,
}

impl Area {
    pub const ALL: [Area; 2] = [Area::Rectangle, Area::Ellipse];

    /// Stable identifier, used as the button's `ElementId`.
    pub fn id(self) -> &'static str {
        match self {
            Area::Rectangle => "area-rectangle",
            Area::Ellipse => "area-ellipse",
        }
    }

    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            Area::Rectangle => texts.rectangle,
            Area::Ellipse => texts.ellipse,
        }
    }
}

/// From 0 to 1, as the eye sees it.
pub fn lightness(color: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = color.into();
    0.299 * r + 0.587 * g + 0.114 * b
}

/// What the mouse wheel changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PenSetting {
    /// With the eraser, its size.
    Width,
    Color,
    Opacity,
}

impl PenSetting {
    /// Depending on the keys that are down. `ctrl` is Cmd on macOS.
    pub fn of_wheel(ctrl: bool, shift: bool) -> Self {
        match (ctrl, shift) {
            (true, _) => Self::Color,
            (false, true) => Self::Opacity,
            (false, false) => Self::Width,
        }
    }
}

/// One of the steps the mouse wheel goes through. The toolbar only has buttons
/// for the ones in [`PenWidth::PRESETS`].
/// In a file, it is the width of the pen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "f32", into = "f32")]
pub struct PenWidth(usize);

/// In pixels.
struct Widths {
    pen: f32,
    /// It is meant to cover a line of text, not to underline it.
    highlighter: f32,
    /// The diameter of the circle of the numbers.
    number: f32,
    /// The size of the letters.
    text: f32,
}

const fn widths(pen: f32, highlighter: f32, number: f32, text: f32) -> Widths {
    Widths {
        pen,
        highlighter,
        number,
        text,
    }
}

const WIDTHS: [Widths; 10] = [
    widths(1., 8., 22., 14.),
    widths(2., 12., 26., 18.),
    widths(3., 16., 30., 22.),
    widths(4., 20., 34., 28.),
    widths(6., 24., 40., 36.),
    widths(8., 28., 46., 44.),
    widths(10., 32., 54., 56.),
    widths(14., 40., 66., 72.),
    widths(18., 48., 80., 96.),
    widths(24., 60., 100., 128.),
];

impl Default for PenWidth {
    fn default() -> Self {
        Self::MEDIUM
    }
}

/// The closest one there is.
impl From<f32> for PenWidth {
    fn from(pixels: f32) -> Self {
        let distance = |index: &usize| (WIDTHS[*index].pen - pixels).abs();
        let closest = (0..WIDTHS.len()).min_by(|a, b| distance(a).total_cmp(&distance(b)));
        Self(closest.unwrap_or_default())
    }
}

impl From<PenWidth> for f32 {
    fn from(width: PenWidth) -> Self {
        WIDTHS[width.0].pen
    }
}

impl PenWidth {
    /// How many steps there are.
    pub const COUNT: usize = WIDTHS.len();

    /// From 0 to [`COUNT`](Self::COUNT) - 1.
    pub fn index(self) -> usize {
        self.0
    }

    pub fn at(index: usize) -> Self {
        Self(index.min(Self::COUNT - 1))
    }

    pub const THIN: Self = Self(1);
    pub const MEDIUM: Self = Self(3);
    pub const THICK: Self = Self(6);

    /// With a stable identifier, used as the button's `ElementId`.
    pub const PRESETS: [(Self, &'static str); 3] = [
        (Self::THIN, "width-thin"),
        (Self::MEDIUM, "width-medium"),
        (Self::THICK, "width-thick"),
    ];

    /// For the ones in [`PRESETS`](Self::PRESETS).
    pub fn label(self, texts: &Texts) -> &'static str {
        match self {
            Self::THIN => texts.thin,
            Self::MEDIUM => texts.medium,
            _ => texts.thick,
        }
    }

    /// `steps` wider, or narrower if negative, as far as possible.
    pub fn step(self, steps: i32) -> Self {
        let last = WIDTHS.len() - 1;
        Self(self.0.saturating_add_signed(steps as isize).min(last))
    }

    pub fn pixels(self) -> Pixels {
        px(WIDTHS[self.0].pen)
    }

    pub fn highlighter(self) -> Pixels {
        px(WIDTHS[self.0].highlighter)
    }

    pub fn number(self) -> Pixels {
        px(WIDTHS[self.0].number)
    }

    pub fn text(self) -> Pixels {
        px(WIDTHS[self.0].text)
    }
}

/// A percentage, never so low that nothing can be seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "f32", into = "u8")]
pub struct Opacity(u8);

impl Default for Opacity {
    fn default() -> Self {
        Self::MAX
    }
}

impl From<f32> for Opacity {
    fn from(percentage: f32) -> Self {
        Self::new(percentage)
    }
}

impl From<Opacity> for u8 {
    fn from(opacity: Opacity) -> Self {
        opacity.0
    }
}

impl Opacity {
    pub const MIN: Self = Self(10);
    pub const MAX: Self = Self(100);
    pub const STEP: u8 = 10;

    /// The closest one there is.
    pub fn new(percentage: f32) -> Self {
        let (min, max) = (Self::MIN.percentage(), Self::MAX.percentage());
        Self(percentage.clamp(min, max).round() as u8)
    }

    /// `steps` more opaque, or less if negative, as far as possible.
    pub fn step(self, steps: i32) -> Self {
        Self::new(self.percentage() + steps as f32 * f32::from(Self::STEP))
    }

    pub fn percentage(self) -> f32 {
        self.0.into()
    }

    pub fn fraction(self) -> f32 {
        self.percentage() / 100.
    }
}

/// One of the steps the mouse wheel goes through with the eraser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EraserSize(usize);

/// In pixels.
const ERASER_DIAMETERS: [f32; 8] = [8., 16., 24., 36., 50., 70., 100., 140.];

impl Default for EraserSize {
    fn default() -> Self {
        Self(1)
    }
}

impl EraserSize {
    /// `steps` larger, or smaller if negative, as far as possible.
    pub fn step(self, steps: i32) -> Self {
        let last = ERASER_DIAMETERS.len() - 1;
        Self(self.0.saturating_add_signed(steps as isize).min(last))
    }

    pub fn diameter(self) -> Pixels {
        px(ERASER_DIAMETERS[self.0])
    }
}

#[cfg(test)]
mod tests {
    use super::{Opacity, PenColor, PenWidth, Rgb, WIDTHS};
    use gpui_kit::Hsla;

    #[test]
    fn colors_go_around() {
        let [first, second] = [PenColor::Listed(1), PenColor::Custom];
        let colors = [first, second];
        assert_eq!(first.step(1, &colors), second);
        assert_eq!(second.step(1, &colors), first);
        assert_eq!(first.step(-1, &colors), second);
        assert_eq!(first.step(2, &colors), first);
        // From one that is not among them.
        let other = PenColor::Listed(0);
        assert_eq!(other.step(1, &colors), first);
        assert_eq!(other.step(-1, &colors), second);
        assert_eq!(other.step(1, &[]), other);
    }

    #[test]
    fn widths_survive_being_saved() {
        for index in 0..PenWidth::COUNT {
            let width = PenWidth::at(index);
            assert_eq!(PenWidth::from(f32::from(width)), width);
        }
        assert_eq!(PenWidth::from(5.1), PenWidth::from(6.));
        assert_eq!(PenWidth::from(1000.).index(), PenWidth::COUNT - 1);
    }

    #[test]
    fn colors_survive_being_converted() {
        for hex in [0x000000, 0xffffff, 0xff7a00, 0x123456, 0x0a7cff] {
            let color = Rgb::new(hex);
            assert_eq!(Rgb::from(Hsla::from(color)), color);
            assert_eq!(Rgb::try_from(color.to_string()), Ok(color));
        }
        for text in ["", "#fff", "ff7a00", "#ff7a0g", "#+f7a00"] {
            assert!(Rgb::try_from(text.to_string()).is_err(), "{text}");
        }
    }

    #[test]
    fn something_can_always_be_seen() {
        assert_eq!(Opacity::MAX.step(1), Opacity::MAX);
        assert_eq!(Opacity::MAX.step(-5), Opacity::new(50.));
        assert_eq!(Opacity::MAX.step(-100), Opacity::MIN);
    }

    #[test]
    fn widths_stop_at_the_ends() {
        let medium = PenWidth::MEDIUM;
        assert_eq!(medium.step(3), PenWidth::THICK);
        assert_eq!(medium.step(-2), PenWidth::THIN);
        assert_eq!(medium.step(-100), PenWidth(0));
        assert_eq!(medium.step(100), PenWidth(WIDTHS.len() - 1));
    }
}
