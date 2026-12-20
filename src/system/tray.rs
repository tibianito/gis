//! System tray icon, to hide the app without quitting it. Windows only for now.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use gpui_kit::{App, Entity};

use crate::i18n::Texts;
use crate::state::InkState;

pub use imp::show_running_instance;

enum Event {
    ToggleHidden,
    Show,
    Settings,
    Quit,
}

/// What the thread of the icon needs to know, since it cannot read the state.
pub struct Shared {
    hidden: AtomicBool,
    tooltip: Mutex<String>,
    texts: Mutex<&'static Texts>,
}

impl Shared {
    fn tooltip(&self) -> String {
        let tooltip = self.tooltip.lock();
        tooltip.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn texts(&self) -> &'static Texts {
        *self.texts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn tooltip(state: &InkState) -> String {
    match &state.settings().shortcut {
        Some(shortcut) => {
            let texts = state.texts();
            (texts.tray_tooltip)(&shortcut.label(texts))
        }
        None => "gis".into(),
    }
}

pub fn init(state: &Entity<InkState>, cx: &mut App) {
    let shared = Arc::new(Shared {
        hidden: AtomicBool::new(state.read(cx).is_hidden()),
        tooltip: Mutex::new(tooltip(state.read(cx))),
        texts: Mutex::new(state.read(cx).texts()),
    });
    let handled = state.clone();
    let icon = imp::add_icon(shared.clone(), cx, move |event, cx| {
        handle(event, &handled, cx)
    });
    let mut revision = state.read(cx).settings_revision();
    cx.observe(state, move |state, cx| {
        let state = state.read(cx);
        shared.hidden.store(state.is_hidden(), Ordering::Relaxed);
        if revision != state.settings_revision() {
            revision = state.settings_revision();
            *shared
                .tooltip
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = tooltip(state);
            *shared.texts.lock().unwrap_or_else(PoisonError::into_inner) = state.texts();
            icon.update_tooltip();
        }
    })
    .detach();
}

fn handle(event: Event, state: &Entity<InkState>, cx: &mut App) {
    match event {
        Event::ToggleHidden => state.update(cx, |state, cx| {
            state.set_hidden(!state.is_hidden(), cx);
        }),
        Event::Show => state.update(cx, |state, cx| state.set_hidden(false, cx)),
        Event::Settings => state.update(cx, |state, cx| state.open_settings(cx)),
        Event::Quit => cx.quit(),
    }
}

/// A red pencil with a white outline, so that it stands out on both light and
/// dark taskbars. In BGRA, from top to bottom.
fn icon_pixels(size: i32) -> Vec<u8> {
    const SAMPLES: i32 = 4;
    const HANDLE: (f32, f32) = (0.80, 0.20);
    const TIP: (f32, f32) = (0.10, 0.90);
    const RADIUS: f32 = 0.14;
    const OUTLINE: f32 = 0.06;
    /// Where the pencil starts getting narrower, from the handle to the tip.
    const TAPER: f32 = 0.68;

    let color_at = |x: f32, y: f32| -> Option<[f32; 3]> {
        let (dx, dy) = (TIP.0 - HANDLE.0, TIP.1 - HANDLE.1);
        let along = ((x - HANDLE.0) * dx + (y - HANDLE.1) * dy) / (dx * dx + dy * dy);
        let along = along.clamp(0., 1.);
        let distance = (x - HANDLE.0 - along * dx).hypot(y - HANDLE.1 - along * dy);
        let radius = RADIUS * ((1. - along) / (1. - TAPER)).min(1.);
        if distance > radius + OUTLINE {
            None
        } else if distance > radius {
            Some([255., 255., 255.])
        } else if along > 0.86 {
            Some([40., 40., 40.])
        } else if along > TAPER {
            Some([150., 205., 245.])
        } else {
            Some([40., 40., 230.])
        }
    };

    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let (mut sum, mut hits) = ([0.; 3], 0.);
            for sample in 0..SAMPLES * SAMPLES {
                let offset = |step: i32| (step as f32 + 0.5) / SAMPLES as f32;
                let sample_x = (x as f32 + offset(sample % SAMPLES)) / size as f32;
                let sample_y = (y as f32 + offset(sample / SAMPLES)) / size as f32;
                if let Some(color) = color_at(sample_x, sample_y) {
                    hits += 1.;
                    for (sum, channel) in sum.iter_mut().zip(color) {
                        *sum += channel;
                    }
                }
            }
            pixels.extend(sum.map(|sum: f32| (sum / f32::max(hits, 1.)) as u8));
            pixels.push((hits * 255. / (SAMPLES * SAMPLES) as f32) as u8);
        }
    }
    pixels
}

#[cfg(target_os = "windows")]
mod imp {
    use std::cell::OnceCell;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicPtr, Ordering};

    use async_channel::Sender;
    use gpui_kit::App;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
        NOTIFYICONDATAW_0, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
        DispatchMessageW, FindWindowW, GetMessageW, GetSystemMetrics, HICON, MF_SEPARATOR,
        MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON,
        SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP,
        WM_CONTEXTMENU, WM_NULL, WNDCLASSW, WS_EX_TOOLWINDOW,
    };
    use windows_sys::core::{PCWSTR, w};

    use super::{Event, Shared, icon_pixels};

    const CLASS: PCWSTR = w!("gis-tray");
    const WM_ICON: u32 = WM_APP;
    const WM_SHOW_APP: u32 = WM_APP + 1;
    const WM_TOOLTIP: u32 = WM_APP + 2;
    const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

    const TOGGLE_ITEM: usize = 1;
    const SETTINGS_ITEM: usize = 2;
    const QUIT_ITEM: usize = 3;

    struct Tray {
        sender: Sender<Event>,
        shared: Arc<Shared>,
        icon: HICON,
        /// Sent by Windows when the taskbar restarts, having lost its icons.
        taskbar_created: u32,
    }

    thread_local! {
        /// Set only on the tray thread, for its window procedure.
        static TRAY: OnceCell<Tray> = const { OnceCell::new() };
    }

    /// If the app is already running, shows it and returns `true`.
    pub fn show_running_instance() -> bool {
        // SAFETY: the class name is a static, null-terminated string, and
        // Windows checks the window handle.
        unsafe {
            let window = FindWindowW(CLASS, ptr::null());
            !window.is_null() && PostMessageW(window, WM_SHOW_APP, 0, 0) != 0
        }
    }

    pub struct Icon {
        /// The one that receives its events. Null until it is ready.
        window: Arc<AtomicPtr<c_void>>,
    }

    impl Icon {
        /// Shows the one in [`Shared`].
        pub fn update_tooltip(&self) {
            let window = self.window.load(Ordering::Relaxed);
            // If it is not ready yet, it will have it from the start.
            if !window.is_null() {
                // SAFETY: Windows checks the window handle.
                unsafe { PostMessageW(window, WM_TOOLTIP, 0, 0) };
            }
        }
    }

    /// Adds the icon until the app quits. `handle` receives what the user
    /// chooses on it.
    pub fn add_icon(
        shared: Arc<Shared>,
        cx: &mut App,
        handle: impl Fn(Event, &mut App) + 'static,
    ) -> Icon {
        let (sender, receiver) = async_channel::unbounded();
        let window = Arc::new(AtomicPtr::new(ptr::null_mut()));

        // On its own thread, because the menu blocks the one it is opened from
        // for as long as it is open.
        std::thread::spawn({
            let window = window.clone();
            move || {
                TRAY.with(|tray| {
                    let _ = tray.set(Tray {
                        sender,
                        shared,
                        icon: create_icon(),
                        // SAFETY: the name is a static, null-terminated string.
                        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
                    });
                });
                let hwnd = create_window();
                window.store(hwnd, Ordering::Relaxed);
                show_icon(hwnd);

                let mut message = MSG::default();
                // SAFETY: `message` is valid for the whole call.
                unsafe {
                    while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                        DispatchMessageW(&message);
                    }
                }
            }
        });

        cx.spawn(async move |cx| {
            while let Ok(event) = receiver.recv().await {
                cx.update(|cx| handle(event, cx));
            }
        })
        .detach();

        let icon = Icon { window };
        let window = icon.window.clone();
        // Otherwise the icon would stay there until the mouse went over it.
        cx.on_app_quit(move |_| {
            let data = icon_data(window.load(Ordering::Relaxed));
            // SAFETY: `data` is valid for the whole call.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
            async {}
        })
        .detach();
        icon
    }

    /// The window that receives the events of the icon. It is never shown.
    fn create_window() -> HWND {
        // SAFETY: the strings are static and null-terminated, `class` is valid
        // for the whole call, and `on_message` has the expected signature.
        unsafe {
            let instance = GetModuleHandleW(ptr::null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("gis"),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                instance,
                ptr::null(),
            )
        }
    }

    fn create_icon() -> HICON {
        // SAFETY: takes no pointers.
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
        let pixels = icon_pixels(size);
        // One bit per pixel, with rows aligned to 16. Windows ignores it in
        // favor of the transparency in `pixels`, but still reads it.
        let mask = vec![0; ((size + 15) / 16 * 2 * size) as usize];
        // SAFETY: both buffers have the size that Windows reads for these
        // dimensions and depth.
        unsafe {
            CreateIcon(
                ptr::null_mut(),
                size,
                size,
                1,
                32,
                mask.as_ptr(),
                pixels.as_ptr(),
            )
        }
    }

    fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        }
    }

    fn show_icon(hwnd: HWND) {
        let mut data = icon_data(hwnd);
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_ICON;
        TRAY.with(|tray| {
            if let Some(tray) = tray.get() {
                data.hIcon = tray.icon;
                set_tooltip(&mut data, &tray.shared);
            }
        });
        data.Anonymous = NOTIFYICONDATAW_0 {
            uVersion: NOTIFYICON_VERSION_4,
        };
        // SAFETY: `data` is valid for both calls.
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &data);
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
    }

    fn set_tooltip(data: &mut NOTIFYICONDATAW, shared: &Shared) {
        // The last unit stays as zero, which marks the end.
        let room = data.szTip.len() - 1;
        let units = shared.tooltip();
        for (target, unit) in data.szTip[..room].iter_mut().zip(units.encode_utf16()) {
            *target = unit;
        }
    }

    unsafe extern "system" fn on_message(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        TRAY.with(|tray| {
            let Some(tray) = tray.get() else {
                // SAFETY: forwards what Windows sent.
                return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            };
            let event = match message {
                WM_ICON => match lparam as u32 & 0xffff {
                    NIN_SELECT | NIN_KEYSELECT => Some(Event::ToggleHidden),
                    WM_CONTEXTMENU => {
                        // Signed, because displays can be at negative positions.
                        let x = wparam as u16 as i16;
                        let y = (wparam >> 16) as u16 as i16;
                        open_menu(hwnd, tray, x.into(), y.into())
                    }
                    _ => None,
                },
                WM_SHOW_APP => Some(Event::Show),
                WM_TOOLTIP => {
                    let mut data = icon_data(hwnd);
                    data.uFlags = NIF_TIP | NIF_SHOWTIP;
                    set_tooltip(&mut data, &tray.shared);
                    // SAFETY: `data` is valid for the whole call.
                    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
                    None
                }
                _ if message == tray.taskbar_created => {
                    show_icon(hwnd);
                    None
                }
                // SAFETY: forwards what Windows sent.
                _ => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
            };
            if let Some(event) = event {
                // Only fails if the app is quitting.
                let _ = tray.sender.try_send(event);
            }
            0
        })
    }

    fn open_menu(hwnd: HWND, tray: &Tray, x: i32, y: i32) -> Option<Event> {
        let texts = tray.shared.texts();
        let toggle = if tray.shared.hidden.load(Ordering::Relaxed) {
            texts.show
        } else {
            texts.hide
        };
        let [toggle, settings, quit] = [toggle, texts.settings, texts.quit].map(|text| {
            let units = text.encode_utf16().chain([0]);
            units.collect::<Vec<_>>()
        });
        // SAFETY: the strings are null-terminated and live until the end, and the
        // menu is destroyed only after it has been closed.
        let item = unsafe {
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, TOGGLE_ITEM, toggle.as_ptr());
            AppendMenuW(menu, MF_STRING, SETTINGS_ITEM, settings.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(menu, MF_STRING, QUIT_ITEM, quit.as_ptr());
            // Without this, the menu would not close when clicking outside.
            SetForegroundWindow(hwnd);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let item = TrackPopupMenu(menu, flags, x, y, 0, hwnd, ptr::null());
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            item
        };
        match item as usize {
            TOGGLE_ITEM => Some(Event::ToggleHidden),
            SETTINGS_ITEM => Some(Event::Settings),
            QUIT_ITEM => Some(Event::Quit),
            _ => None,
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use std::sync::Arc;

    use gpui_kit::App;

    use super::{Event, Shared};

    // TODO: macOS and Linux.
    pub fn show_running_instance() -> bool {
        false
    }

    pub struct Icon;

    impl Icon {
        pub fn update_tooltip(&self) {}
    }

    pub fn add_icon(_: Arc<Shared>, _: &mut App, _: impl Fn(Event, &mut App) + 'static) -> Icon {
        Icon
    }
}
