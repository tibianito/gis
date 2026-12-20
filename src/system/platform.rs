//! What GPUI does not offer and has to be requested from the system directly.

#[cfg(target_os = "windows")]
pub use imp::hwnd;
pub use imp::{
    desktop_to_drawing, display_under_mouse, is_system_in_spanish, keep_above, move_window,
    remove_frame, return_focus, set_visible, track_focus,
};

#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicPtr, Ordering};

    use gpui_kit::{App, Bounds, DisplayId, Pixels, Point, Window, point, px};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    use windows_sys::Win32::Graphics::Gdi::{
        ClientToScreen, HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EVENT_SYSTEM_FOREGROUND, GWL_STYLE, GWLP_HWNDPARENT, GetClientRect, GetCursorPos,
        GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNA,
        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SendMessageW, SetForegroundWindow,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, USER_DEFAULT_SCREEN_DPI,
        WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_SETTINGCHANGE, WS_CAPTION, WS_POPUP,
        WS_SYSMENU, WS_THICKFRAME,
    };

    pub fn hwnd(window: &Window) -> Option<HWND> {
        // Fully qualified: `Window` has another `window_handle` of its own.
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
            _ => None,
        }
    }

    /// Shows or hides `window`, without giving it focus.
    pub fn set_visible(window: &Window, visible: bool, cx: &App) {
        let Some(hwnd) = hwnd(window) else { return };
        let command = if visible { SW_SHOWNA } else { SW_HIDE };
        // Deferred for the same reason as in `return_focus`.
        cx.spawn(async move |_| {
            // SAFETY: Windows checks the window handle.
            unsafe { ShowWindow(hwnd, command) };
        })
        .detach();
    }

    pub fn display_under_mouse() -> Option<DisplayId> {
        let mut mouse = POINT::default();
        // SAFETY: `mouse` is valid for the whole call.
        unsafe {
            (GetCursorPos(&mut mouse) != 0).then(|| {
                let monitor = MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST);
                // On Windows, GPUI identifies displays by their monitor handle.
                DisplayId::new(monitor as u64)
            })
        }
    }

    /// Moves `window` so that its content fills `bounds`, given in the logical
    /// pixels of `display`.
    pub fn move_window(window: &Window, bounds: Bounds<Pixels>, display: DisplayId, cx: &App) {
        let (mut dpi, mut dpi_y) = (USER_DEFAULT_SCREEN_DPI, 0);
        // SAFETY: the pointers are valid for the whole call, and an invalid
        // monitor only makes it fail.
        unsafe {
            let monitor = u64::from(display) as HMONITOR;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        }
        let scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32;
        let to_device = |pixels: Pixels| (f32::from(pixels) * scale).round() as i32;
        place_window(
            window,
            to_device(bounds.left()),
            to_device(bounds.top()),
            to_device(bounds.size.width),
            to_device(bounds.size.height),
            cx,
        );
    }

    /// GPUI hides the frame of the windows, but Windows 10 still paints a square line
    /// around it, which does not go with the round corners. The content stays where it
    /// is.
    pub fn remove_frame(window: &Window, cx: &App) {
        /// With a value, GPUI measures the frame again, and this one is for nothing else.
        const NO_SETTING: usize = usize::MAX;
        let Some(hwnd) = hwnd(window) else { return };
        // Deferred for the same reason as in `return_focus`.
        cx.spawn(async move |_| {
            let mut client = RECT::default();
            let mut origin = POINT::default();
            // SAFETY: the pointers are valid for the whole call, and Windows checks the
            // window handle.
            unsafe {
                GetClientRect(hwnd, &mut client);
                ClientToScreen(hwnd, &mut origin);
                let frame = WS_CAPTION | WS_THICKFRAME | WS_SYSMENU;
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & !frame;
                SetWindowLongPtrW(hwnd, GWL_STYLE, (style | WS_POPUP) as isize);
                SetWindowPos(
                    hwnd,
                    ptr::null_mut(),
                    origin.x,
                    origin.y,
                    client.right,
                    client.bottom,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
                SendMessageW(hwnd, WM_SETTINGCHANGE, NO_SETTING, 0);
            }
        })
        .detach();
    }

    /// A point of the desktop, in physical pixels, as a point of the drawing: the
    /// overlay covers every display, with the scale of the system (see
    /// `direct2d/window.rs`).
    pub fn desktop_to_drawing([x, y]: [f32; 2]) -> Point<Pixels> {
        // The tests draw on a window of their own, as macOS and Linux.
        if cfg!(test) {
            return point(px(x), px(y));
        }
        // SAFETY: takes no pointers.
        let (left, top, dpi) = unsafe {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            (left, GetSystemMetrics(SM_YVIRTUALSCREEN), GetDpiForSystem())
        };
        let scale = dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32;
        point(px((x - left as f32) / scale), px((y - top as f32) / scale))
    }

    /// Places the content of `window`, in physical pixels.
    fn place_window(window: &Window, x: i32, y: i32, width: i32, height: i32, cx: &App) {
        let Some(hwnd) = hwnd(window) else { return };
        // Deferred for the same reason as in `return_focus`.
        cx.spawn(async move |_| {
            // Twice, because on entering a display with another scale GPUI
            // resizes the window, and its frame changes size too.
            for _ in 0..2 {
                let (mut frame, mut client) = (RECT::default(), RECT::default());
                let mut origin = POINT::default();
                // SAFETY: the pointers are valid for the whole call, and
                // Windows checks the window handle.
                unsafe {
                    GetWindowRect(hwnd, &mut frame);
                    GetClientRect(hwnd, &mut client);
                    ClientToScreen(hwnd, &mut origin);
                    // The content may not fill the window: until `remove_frame`,
                    // there is an invisible frame around it.
                    SetWindowPos(
                        hwnd,
                        ptr::null_mut(),
                        x - (origin.x - frame.left),
                        y - (origin.y - frame.top),
                        width + (frame.right - frame.left) - client.right,
                        height + (frame.bottom - frame.top) - client.bottom,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        })
        .detach();
    }

    /// The last window of another app to have focus. Global because Windows
    /// gives the callback that updates it no way to receive any state.
    static LAST_FOCUSED: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());

    /// Starts keeping track of which app has focus, for [`return_focus`]. Must
    /// be called before opening the app's windows, which take it.
    pub fn track_focus() {
        // SAFETY: the callback is a plain function, valid for the whole life of
        // the process, and is called on this thread by the GPUI message loop.
        unsafe {
            LAST_FOCUSED.store(GetForegroundWindow(), Ordering::Relaxed);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                ptr::null_mut(),
                Some(on_focus_change),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
        }
    }

    unsafe extern "system" fn on_focus_change(
        _hook: HWINEVENTHOOK,
        _event: u32,
        hwnd: HWND,
        _object: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        LAST_FOCUSED.store(hwnd, Ordering::Relaxed);
    }

    /// Gives focus back to the app that had it, if it is now on this one.
    pub fn return_focus(cx: &App) {
        // Deferred, because Windows notifies our windows of the change before
        // returning, and GPUI cannot handle that in the middle of an update.
        cx.spawn(async |_| {
            let mut process = 0;
            // SAFETY: `process` is valid for the whole call, and Windows checks
            // the window handles, so one that was closed is simply ignored.
            unsafe {
                GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
                if process == std::process::id() {
                    SetForegroundWindow(LAST_FOCUSED.load(Ordering::Relaxed));
                }
            }
        })
        .detach();
    }

    /// Whether Windows is in Spanish, of any country.
    pub fn is_system_in_spanish() -> bool {
        /// The rest of the bits are for the country.
        const LANGUAGE: u16 = 0x3ff;
        const SPANISH: u16 = 0x0a;
        // SAFETY: takes no pointers.
        let language = unsafe { GetUserDefaultUILanguage() };
        // So that the tests do not depend on it.
        !cfg!(test) && language & LANGUAGE == SPANISH
    }

    /// Keeps `window` above `other`, whichever has focus.
    pub fn keep_above(window: &Window, other: &Window, cx: &App) {
        let (Some(hwnd), Some(other)) = (hwnd(window), hwnd(other)) else {
            return;
        };
        // Deferred for the same reason as in `return_focus`.
        cx.spawn(async move |_| {
            // SAFETY: Windows checks the window handles. Both are of this thread.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, other as isize) };
        })
        .detach();
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use gpui_kit::{App, Bounds, DisplayId, Pixels, Point, Window, point, px};

    // TODO: macOS and Linux.
    pub fn desktop_to_drawing([x, y]: [f32; 2]) -> Point<Pixels> {
        point(px(x), px(y))
    }

    pub fn display_under_mouse() -> Option<DisplayId> {
        None
    }

    pub fn move_window(_: &Window, _: Bounds<Pixels>, _: DisplayId, _: &App) {}

    pub fn remove_frame(_: &Window, _: &App) {}

    pub fn set_visible(_: &Window, _: bool, _: &App) {}

    pub fn track_focus() {}

    pub fn return_focus(_cx: &App) {}

    pub fn is_system_in_spanish() -> bool {
        let language = std::env::var("LANG").unwrap_or_default();
        !cfg!(test) && language.starts_with("es")
    }

    pub fn keep_above(_: &Window, _: &Window, _: &App) {}
}
