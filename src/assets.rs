//! The icons: the ones the components use, plus the ones of the app.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

// Only these, because the whole catalog would add 1 MB to the executable.
gpui_kit::assets::icon_assets!(
    ToolbarIcons,
    [
        Blend,
        ChevronDown,
        ChevronUp,
        Circle,
        Eraser,
        GripVertical,
        Hash,
        Highlighter,
        MousePointer2,
        MoveDiagonal,
        MoveUpRight,
        Pencil,
        Plus,
        RectangleHorizontal,
        Redo2,
        Settings,
        Slash,
        Spotlight,
        SquareDashedMousePointer,
        Trash,
        Type,
        Undo2,
        X
    ]
);

/// Like the ones of the empty shapes, in the same style.
pub const FILLED_RECTANGLE: &str = "icons/filled-rectangle.svg";
pub const FILLED_ELLIPSE: &str = "icons/filled-ellipse.svg";

const OURS: [(&str, &str); 2] = [
    (
        FILLED_RECTANGLE,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="22" height="14" x="1" y="5" rx="3" fill="currentColor"/></svg>"#,
    ),
    (
        FILLED_ELLIPSE,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="11" fill="currentColor"/></svg>"#,
    ),
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, icon)) = OURS.iter().find(|(ours, _)| *ours == path) {
            return Ok(Some(icon.as_bytes().into()));
        }
        match ToolbarIcons.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        paths.extend(ToolbarIcons.list(path)?);
        let ours = OURS.iter().filter(|(ours, _)| ours.starts_with(path));
        paths.extend(ours.map(|(ours, _)| SharedString::from(*ours)));
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
