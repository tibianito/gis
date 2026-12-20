//! The displays and what they show, for the API: an AI sees the screen with
//! [`capture`] and places its annotations with [`screens`].
//!
//! Everything is in physical pixels of the whole desktop: the primary display
//! starts at 0,0, and the others can be at negative coordinates.

use base64::Engine;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Screen {
    /// From 1, left to right, then top to bottom.
    pub number: usize,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// The display's zoom: 1.25 is 125 %.
    pub scale: f32,
    pub primary: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Screenshot {
    pub screen: Screen,
    pub image_width: u32,
    pub image_height: u32,
    /// base64 of a PNG
    pub png: String,
}

/// The longest side of a screenshot, at most.
pub const MAX_SIDE: u32 = 1568;

const UNSUPPORTED: &str = "screenshots only work on Windows for now";

/// The DPI of a display at 100 %.
const DEFAULT_DPI: u32 = 96;

pub fn screens() -> Vec<Screen> {
    numbered(imp::monitors())
}

/// The whole display `number`, scaled down so that its longest side is at most
/// [`MAX_SIDE`].
pub fn capture(number: usize) -> Result<Screenshot, String> {
    if !cfg!(target_os = "windows") {
        return Err(UNSUPPORTED.into());
    }
    let screens = screens();
    let Some(screen) = number.checked_sub(1).and_then(|index| screens.get(index)) else {
        return Err(format!(
            "there is no screen {number}: they go from 1 to {}",
            screens.len()
        ));
    };
    let (width, height) = fitted(screen.width, screen.height, MAX_SIDE);
    let bgra = imp::grab(screen, width, height)?;
    let png = encode_png(&bgra_to_rgb(&bgra), width, height)?;
    Ok(Screenshot {
        screen: screen.clone(),
        image_width: width,
        image_height: height,
        png: base64::engine::general_purpose::STANDARD.encode(png),
    })
}

/// A display as the system describes it, before numbering.
#[derive(Clone, Copy, Debug)]
struct Monitor {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    dpi: u32,
    primary: bool,
}

/// Orders `monitors` left to right, then top to bottom, and numbers them from 1.
fn numbered(mut monitors: Vec<Monitor>) -> Vec<Screen> {
    monitors.sort_by_key(|monitor| (monitor.left, monitor.top));
    monitors
        .into_iter()
        .enumerate()
        .map(|(index, monitor)| Screen {
            number: index + 1,
            x: monitor.left,
            y: monitor.top,
            width: (monitor.right - monitor.left).max(0) as u32,
            height: (monitor.bottom - monitor.top).max(0) as u32,
            scale: monitor.dpi as f32 / DEFAULT_DPI as f32,
            primary: monitor.primary,
        })
        .collect()
}

/// The size of an image of `width` × `height` whose longest side is at most
/// `max`, with the same proportions. Never bigger than the original, and never
/// empty.
fn fitted(width: u32, height: u32, max: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max {
        return (width.max(1), height.max(1));
    }
    let ratio = f64::from(max) / f64::from(longest);
    let side = |length: u32| ((f64::from(length) * ratio).round() as u32).clamp(1, max);
    (side(width), side(height))
}

/// Drops the fourth byte of every pixel and swaps red and blue.
fn bgra_to_rgb(bgra: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(bgra.len() / 4 * 3);
    for pixel in bgra.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
    }
    rgb
}

fn encode_png(rgb: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    // Screens compress well even like this, and the AI is waiting.
    encoder.set_compression(png::Compression::Fast);
    let error = |error: png::EncodingError| format!("could not encode the screenshot: {error}");
    let mut writer = encoder.write_header().map_err(error)?;
    writer.write_image_data(rgb).map_err(error)?;
    writer.finish().map_err(error)?;
    Ok(bytes)
}

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    use windows_sys::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GdiFlush, GetDC,
        GetMonitorInfoW, HALFTONE, HBITMAP, HDC, HGDIOBJ, HMONITOR, MONITORINFO, ReleaseDC,
        SRCCOPY, SelectObject, SetBrushOrgEx, SetStretchBltMode, StretchBlt,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    use windows_sys::core::BOOL;

    use super::{DEFAULT_DPI, Monitor, Screen};

    /// The displays, in physical pixels: GPUI makes the process aware of the DPI
    /// of each one.
    pub fn monitors() -> Vec<Monitor> {
        let mut monitors = Vec::<Monitor>::new();
        // SAFETY: `monitors` outlives the enumeration, which calls `add_monitor`
        // on this thread before returning.
        unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(add_monitor),
                &mut monitors as *mut Vec<Monitor> as LPARAM,
            );
        }
        monitors
    }

    unsafe extern "system" fn add_monitor(
        monitor: HMONITOR,
        _dc: HDC,
        _rect: *mut RECT,
        monitors: LPARAM,
    ) -> BOOL {
        // SAFETY: `monitors` is the `Vec` that `monitors()` passes, and nothing
        // else uses it during the enumeration.
        let monitors = unsafe { &mut *(monitors as *mut Vec<Monitor>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the pointers are valid for the whole call, and Windows checks
        // the monitor handle.
        unsafe {
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return TRUE;
            }
            let (mut dpi, mut dpi_y) = (DEFAULT_DPI, DEFAULT_DPI);
            if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) < 0 {
                dpi = DEFAULT_DPI;
            }
            monitors.push(Monitor {
                left: info.rcMonitor.left,
                top: info.rcMonitor.top,
                right: info.rcMonitor.right,
                bottom: info.rcMonitor.bottom,
                dpi,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
        TRUE
    }

    /// What GDI hands out for a capture, released when it goes out of scope.
    struct Resources {
        screen: HDC,
        memory: HDC,
        bitmap: HBITMAP,
        /// What `bitmap` replaced in `memory`, to put it back before deleting it.
        previous: HGDIOBJ,
    }

    impl Drop for Resources {
        fn drop(&mut self) {
            // SAFETY: each handle is null or was created by `grab` and not
            // released yet. The bitmap is deselected before deleting it.
            unsafe {
                if !self.previous.is_null() {
                    SelectObject(self.memory, self.previous);
                }
                if !self.bitmap.is_null() {
                    DeleteObject(self.bitmap);
                }
                if !self.memory.is_null() {
                    DeleteDC(self.memory);
                }
                if !self.screen.is_null() {
                    ReleaseDC(ptr::null_mut(), self.screen);
                }
            }
        }
    }

    /// The pixels of `screen` scaled to `width` × `height`, top to bottom, 4
    /// bytes each in BGRA order.
    pub fn grab(screen: &Screen, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let failed = |what: &str| -> Result<Vec<u8>, String> {
            Err(format!("could not capture the screen: {what} failed"))
        };
        let mut resources = Resources {
            screen: ptr::null_mut(),
            memory: ptr::null_mut(),
            bitmap: ptr::null_mut(),
            previous: ptr::null_mut(),
        };
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative, so that the rows go from top to bottom.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = ptr::null_mut();
        // SAFETY: the pointers are valid for the whole calls, `resources`
        // releases every handle on every path, and `bits` points to a buffer of
        // `width` × `height` pixels of 4 bytes (rows of 32 bits need no padding)
        // that lives as long as the bitmap.
        unsafe {
            // The whole desktop, with the coordinates of `Screen`.
            resources.screen = GetDC(ptr::null_mut());
            if resources.screen.is_null() {
                return failed("GetDC");
            }
            resources.memory = CreateCompatibleDC(resources.screen);
            if resources.memory.is_null() {
                return failed("CreateCompatibleDC");
            }
            resources.bitmap = CreateDIBSection(
                resources.screen,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                ptr::null_mut(),
                0,
            );
            if resources.bitmap.is_null() || bits.is_null() {
                return failed("CreateDIBSection");
            }
            resources.previous = SelectObject(resources.memory, resources.bitmap);
            if resources.previous.is_null() {
                return failed("SelectObject");
            }
            // The best quality when scaling down; it needs the brush origin set.
            SetStretchBltMode(resources.memory, HALFTONE);
            SetBrushOrgEx(resources.memory, 0, 0, ptr::null_mut());
            // CAPTUREBLT includes the layered windows, such as the overlay.
            let copied = StretchBlt(
                resources.memory,
                0,
                0,
                width as i32,
                height as i32,
                resources.screen,
                screen.x,
                screen.y,
                screen.width as i32,
                screen.height as i32,
                SRCCOPY | CAPTUREBLT,
            );
            if copied == 0 {
                return failed("StretchBlt");
            }
            // GDI may batch the drawing: finish it before reading the bits.
            GdiFlush();
            let length = width as usize * height as usize * 4;
            Ok(std::slice::from_raw_parts(bits as *const u8, length).to_vec())
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::{Monitor, Screen, UNSUPPORTED};

    // TODO: macOS and Linux.
    pub fn monitors() -> Vec<Monitor> {
        Vec::new()
    }

    pub fn grab(_: &Screen, _: u32, _: u32) -> Result<Vec<u8>, String> {
        Err(UNSUPPORTED.into())
    }
}

#[cfg(test)]
mod tests {
    use base64::Engine;

    use super::*;

    fn monitor(left: i32, top: i32, width: i32, height: i32, dpi: u32) -> Monitor {
        Monitor {
            left,
            top,
            right: left + width,
            bottom: top + height,
            dpi,
            primary: left == 0 && top == 0,
        }
    }

    #[test]
    fn a_wide_screen_is_scaled_to_the_longest_side() {
        assert_eq!(fitted(2560, 1440, MAX_SIDE), (1568, 882));
    }

    #[test]
    fn a_tall_screen_is_scaled_to_the_longest_side() {
        assert_eq!(fitted(1080, 1920, MAX_SIDE), (882, 1568));
    }

    #[test]
    fn a_small_screen_is_not_scaled_up() {
        assert_eq!(fitted(1280, 720, MAX_SIDE), (1280, 720));
    }

    #[test]
    fn a_very_thin_screen_keeps_at_least_one_pixel() {
        assert_eq!(fitted(100_000, 10, MAX_SIDE), (1568, 1));
    }

    #[test]
    fn screens_are_numbered_left_to_right_then_top_to_bottom() {
        let screens = numbered(vec![
            monitor(1920, 0, 1920, 1080, 96),
            monitor(0, 0, 1920, 1080, 120),
            monitor(-1280, 300, 1280, 1024, 96),
            monitor(0, -1080, 1920, 1080, 144),
        ]);
        let order: Vec<_> = screens.iter().map(|s| (s.number, s.x, s.y)).collect();
        assert_eq!(
            order,
            [(1, -1280, 300), (2, 0, -1080), (3, 0, 0), (4, 1920, 0)]
        );
        assert_eq!(
            screens[2],
            Screen {
                number: 3,
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                scale: 1.25,
                primary: true,
            }
        );
        assert_eq!(screens[1].scale, 1.5);
        assert!(!screens[0].primary);
    }

    #[test]
    fn bgra_pixels_become_rgb() {
        let bgra = [1, 2, 3, 255, 10, 20, 30, 0];
        assert_eq!(bgra_to_rgb(&bgra), [3, 2, 1, 30, 20, 10]);
    }

    #[test]
    fn a_tiny_image_encodes_to_a_png_that_survives_base64() {
        let rgb = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
        let png = encode_png(&rgb, 2, 2).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']));
        let engine = base64::engine::general_purpose::STANDARD;
        assert_eq!(engine.decode(engine.encode(&png)).unwrap(), png);
    }

    #[test]
    fn a_screen_that_does_not_exist_is_an_error() {
        assert!(capture(0).is_err());
        assert!(capture(usize::MAX).is_err());
    }

    // Reads the real screen, so it depends on the machine: run it by hand with
    // `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn the_first_screen_can_be_captured() {
        let screenshot = capture(1).unwrap();
        assert!(screenshot.image_width.max(screenshot.image_height) <= MAX_SIDE);
        assert!(!screenshot.png.is_empty());
    }
}
