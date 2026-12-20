//! The overlay window and the thread it lives on.
//!
//! It never takes the keyboard: clicking on it gives focus to the toolbar, a
//! GPUI window where the app's shortcuts work.

use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use async_channel::Sender;
use gpui_kit::{Pixels, Point, point, px};
use windows::Win32::Foundation::{
    HWND, LPARAM, LRESULT, POINT, WAIT_OBJECT_0, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_LBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Input::{
    RAWINPUTDEVICE, RIDEV_INPUTSINK, RIDEV_REMOVE, RegisterRawInputDevices,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DispatchMessageW, GCLP_HCURSOR, GWL_EXSTYLE,
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, IDC_ARROW, IDC_IBEAM,
    IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LoadCursorW, MA_NOACTIVATE,
    MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE, PeekMessageW, PostMessageW,
    PostQuitMessage, QS_ALLINPUT, RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetClassLongPtrW, SetForegroundWindow, SetWindowLongPtrW,
    SetWindowPos, ShowCursor, ShowWindow, USER_DEFAULT_SCREEN_DPI, WHEEL_DELTA, WM_APP, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Result, w};

use super::board::Board;
use super::renderer::Renderer;
use super::{Event, Scene, keys};
use crate::drawing::pen::PenSetting;
use crate::drawing::pointer::{Pointer, PointerMark};
use crate::drawing::selection::Cursor;
use crate::drawing::stroke::{DragMode, PressMode, Stroke};
use crate::drawing::tools::Tool;

/// There is a scene to take from [`Overlay::scene`].
const WM_SCENE: u32 = WM_APP;
/// The displays have changed.
const WM_DISPLAYS: u32 = WM_APP + 1;

/// Set in `wparam` of the mouse messages while these are down.
const MK_LBUTTON: usize = 0x1;
const MK_SHIFT: usize = 0x4;
const MK_CONTROL: usize = 0x8;

/// How long to wait for Windows to ask for another frame, in milliseconds,
/// before painting it anyway.
const FRAME_TIMEOUT: u32 = 100;
/// How often to look where the mouse is, also in milliseconds, in case what moves it
/// is something else, like a touch screen.
const POINTER_TIMEOUT: u32 = 100;
const INFINITE: u32 = u32::MAX;

/// The overlay, as seen from other threads. Without [`open`](Self::open), it
/// only keeps the scene.
#[derive(Default)]
pub struct Overlay {
    /// Not received yet. Only the last one matters.
    scene: Mutex<Option<Scene>>,
    /// Null until it is open.
    window: AtomicPtr<c_void>,
}

impl Overlay {
    /// Opens it on its own thread, below the window `toolbar`. It stays hidden
    /// until the first [`show`](Self::show). When it closes, so does the
    /// channel of `events`.
    pub fn open(toolbar: Option<*mut c_void>, events: Sender<Event>) -> Arc<Self> {
        let overlay = Arc::new(Self::default());
        let toolbar = AtomicPtr::new(toolbar.unwrap_or(ptr::null_mut()));
        std::thread::spawn({
            let overlay = overlay.clone();
            move || {
                let toolbar = HWND(toolbar.into_inner());
                if let Err(error) = run(&overlay, toolbar, events) {
                    eprintln!("The overlay cannot be shown: {error}");
                }
            }
        });
        overlay
    }

    pub fn show(&self, scene: Scene) {
        *self.scene.lock().unwrap_or_else(PoisonError::into_inner) = Some(scene);
        let window = self.window.load(Ordering::SeqCst);
        // If it is not open yet, it will take the scene when it is.
        if !window.is_null() {
            // SAFETY: Windows checks the window handle.
            let _ = unsafe { PostMessageW(Some(HWND(window)), WM_SCENE, WPARAM(0), LPARAM(0)) };
        }
    }

    pub fn take_scene(&self) -> Option<Scene> {
        self.scene
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

fn run(overlay: &Overlay, toolbar: HWND, events: Sender<Event>) -> Result<()> {
    let bounds = Bounds::of_all_displays();
    // SAFETY: the pointers are valid for each call, and the window is only used
    // on this thread.
    let (hwnd, dpi) = unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("gis-overlay"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            // Without a redirection bitmap, what DirectComposition leaves
            // transparent shows the apps below, but still receives the mouse.
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            class.lpszClassName,
            w!("gis"),
            WS_POPUP,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            None,
            None,
            Some(instance),
            None,
        )?;
        (hwnd, GetDpiForSystem())
    };
    let mut window = Window {
        hwnd,
        toolbar,
        bounds,
        // The same on every display, so that a stroke can go across two of them
        // without changing.
        scale: dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32,
        board: Board::new(events),
        renderer: None,
        needs_paint: true,
        is_visible: false,
        is_click_through: false,
        is_cursor_hidden: false,
        cursor: Cursor::default(),
        wheel: 0,
        pointer: None,
    };
    window.put_below_toolbar();
    overlay.window.store(hwnd.0, Ordering::SeqCst);
    window.receive_scene(overlay);
    window.run(overlay);
    Ok(())
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Only what Windows sends without going through the queue. For the rest, see
    // `Window::handle`.
    // SAFETY: uses what Windows sent.
    unsafe {
        match message {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_DISPLAYCHANGE => {
                let _ = PostMessageW(Some(hwnd), WM_DISPLAYS, WPARAM(0), LPARAM(0));
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => {}
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}

struct Window {
    hwnd: HWND,
    toolbar: HWND,
    bounds: Bounds,
    /// Physical pixels in each logical one.
    scale: f32,
    board: Board,
    /// Created when painting, also after an error or a change of displays.
    renderer: Option<Renderer>,
    needs_paint: bool,
    is_visible: bool,
    is_click_through: bool,
    is_cursor_hidden: bool,
    cursor: Cursor,
    /// How much the wheel has turned without reaching a whole notch.
    wheel: i32,
    /// Only while there is something to paint around the mouse.
    pointer: Option<Pointer>,
}

impl Window {
    fn run(&mut self, overlay: &Overlay) {
        // Whether Windows is ready to take another frame. Waiting for it
        // *before* reading the mouse, and not after, means that every frame has
        // the latest position.
        let mut is_frame_ready = false;
        loop {
            let mut message = MSG::default();
            // SAFETY: `message` is valid for each call.
            while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                if message.message == WM_QUIT {
                    return;
                }
                self.handle(&message, overlay);
                unsafe { DispatchMessageW(&message) };
            }

            self.needs_paint |= self.follow_pointer();

            // Nothing is painted while hidden, only right before showing it.
            let is_waiting = self.needs_paint && self.is_visible;
            if is_waiting && (is_frame_ready || self.renderer.is_none()) {
                self.paint();
                is_frame_ready = false;
                // More input may have arrived in the meantime.
                continue;
            }

            let frame = self.renderer.as_ref().map(Renderer::frame_ready);
            let handles = if is_frame_ready {
                &[]
            } else {
                frame.as_slice()
            };
            let timeout = if is_waiting {
                FRAME_TIMEOUT
            } else if self.pointer.is_some() {
                POINTER_TIMEOUT
            } else {
                INFINITE
            };
            // SAFETY: the handle lives as long as `self.renderer`.
            let event = unsafe {
                MsgWaitForMultipleObjectsEx(
                    (!handles.is_empty()).then_some(handles),
                    timeout,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            // Messages come after the handles.
            let is_message = event.0 == WAIT_OBJECT_0.0 + handles.len() as u32;
            // If there was nothing to paint, the frame may not be ready.
            let is_timeout = event == WAIT_TIMEOUT && !is_waiting;
            is_frame_ready |= !is_message && !is_timeout;
        }
    }

    fn handle(&mut self, message: &MSG, overlay: &Overlay) {
        match message.message {
            // With a double click, the second press is the other message.
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.focus_toolbar();
                // SAFETY: the window is alive. Capturing the mouse makes sure
                // that the button being released reaches us.
                unsafe { SetCapture(self.hwnd) };
                keys::start_drawing();
                let keys = message.wParam.0;
                let mode = PressMode {
                    erase: keys & MK_CONTROL != 0,
                    extend: keys & (MK_CONTROL | MK_SHIFT) != 0,
                    is_double: message.message == WM_LBUTTONDBLCLK,
                };
                self.board.press(self.position(message), mode);
                self.needs_paint = true;
            }
            WM_MOUSEMOVE if message.wParam.0 & MK_LBUTTON != 0 => {
                let mode = DragMode {
                    // The message may not have it: see `keys`.
                    constrain: message.wParam.0 & MK_SHIFT != 0 || keys::is_shift_down(),
                    from_center: keys::is_alt_down(),
                    is_moving: keys::is_space_down(),
                };
                self.needs_paint |= self.board.drag(self.position(message), mode);
            }
            // In case the button was released without the message reaching us.
            WM_MOUSEMOVE => {
                self.release();
                if let Some(cursor) = self.board.cursor_at(self.position(message)) {
                    self.set_cursor(cursor);
                }
            }
            WM_LBUTTONUP => {
                self.release();
                // SAFETY: takes no pointers.
                let _ = unsafe { ReleaseCapture() };
            }
            WM_MOUSEWHEEL => self.scroll(message),
            WM_SCENE => self.receive_scene(overlay),
            WM_DISPLAYS => self.cover_all_displays(),
            _ => return,
        }
        self.update_cursor();
    }

    fn release(&mut self) {
        self.board.release();
        keys::stop_drawing();
    }

    /// Unlike the other mouse messages, its position is relative to the screen.
    fn scroll(&mut self, message: &MSG) {
        self.wheel += i32::from((message.wParam.0 >> 16) as i16);
        let notches = self.wheel / WHEEL_DELTA as i32;
        self.wheel %= WHEEL_DELTA as i32;
        if notches != 0 {
            let (x, y) = unpack(message);
            let position = self.to_logical(x - self.bounds.x, y - self.bounds.y);
            let keys = message.wParam.0;
            let setting = PenSetting::of_wheel(keys & MK_CONTROL != 0, keys & MK_SHIFT != 0);
            self.board.scroll(position, notches, setting);
        }
    }

    fn position(&self, message: &MSG) -> Point<Pixels> {
        let (x, y) = unpack(message);
        self.to_logical(x, y)
    }

    fn to_logical(&self, x: i32, y: i32) -> Point<Pixels> {
        point(px(x as f32 / self.scale), px(y as f32 / self.scale))
    }

    fn receive_scene(&mut self, overlay: &Overlay) {
        let Some(scene) = overlay.take_scene() else {
            return;
        };
        let is_visible = !scene.settings.hidden;
        let is_click_through = scene.settings.tool == Tool::Pointer;
        let has_mark = scene.settings.pointer.mark != PointerMark::None;
        self.mark_pointer(is_visible && is_click_through && has_mark);
        self.board.set_scene(scene);
        self.reset_cursor();
        self.needs_paint = true;

        if self.is_click_through != is_click_through {
            self.set_click_through(is_click_through);
            if !is_click_through {
                self.put_below_toolbar();
            }
        }
        if self.is_visible != is_visible {
            self.is_visible = is_visible;
            if is_visible {
                // So that it does not show what there was before for a moment.
                self.paint();
            }
            let command = if is_visible { SW_SHOWNA } else { SW_HIDE };
            // SAFETY: the window is alive.
            let _ = unsafe { ShowWindow(self.hwnd, command) };
            // Showing it puts it above the other windows.
            self.put_below_toolbar();
        }
    }

    fn paint(&mut self) {
        self.needs_paint = false;
        // The second time, with a new renderer: they stop working when, for
        // example, the graphics card is reset.
        for _ in 0..2 {
            match self.try_paint() {
                Ok(()) => return,
                Err(error) => {
                    eprintln!("The strokes cannot be painted: {error}");
                    self.renderer = None;
                }
            }
        }
    }

    fn try_paint(&mut self) -> Result<()> {
        let renderer = match &mut self.renderer {
            Some(renderer) => renderer,
            empty => {
                let (width, height) = (self.bounds.width as u32, self.bounds.height as u32);
                empty.insert(Renderer::new(self.hwnd, width, height, self.scale)?)
            }
        };
        let style = &self.board.scene().settings.pointer;
        let pointer = self.pointer.as_ref();
        let mark = pointer.map(|pointer| pointer.strokes(style, Instant::now()));
        let previews = self.board.previews().chain(mark.iter().flatten());
        let scene = self.board.scene();
        renderer.paint(&scene.strokes, &scene.dragged, previews)
    }

    /// The messages of the mouse go to the apps below, so Windows is asked to send us
    /// another one whenever it moves or a button is pressed.
    fn mark_pointer(&mut self, enabled: bool) {
        if self.pointer.is_some() == enabled {
            return;
        }
        self.pointer = enabled.then(Pointer::default);
        let mouse = RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: if enabled {
                RIDEV_INPUTSINK
            } else {
                RIDEV_REMOVE
            },
            hwndTarget: if enabled { self.hwnd } else { HWND::default() },
        };
        // SAFETY: the window is alive. If it fails, the mark moves less often.
        let _ = unsafe { RegisterRawInputDevices(&[mouse], size_of_val(&mouse) as u32) };
    }

    /// Returns whether there is something new to paint.
    fn follow_pointer(&mut self) -> bool {
        let Some(pointer) = &mut self.pointer else {
            return false;
        };
        let mut position = POINT::default();
        // SAFETY: `position` is valid for the whole call. It fails, for example,
        // while Windows asks for the password.
        let position = unsafe { GetCursorPos(&mut position) }.is_ok().then(|| {
            let (x, y) = (position.x - self.bounds.x, position.y - self.bounds.y);
            point(px(x as f32 / self.scale), px(y as f32 / self.scale))
        });
        // SAFETY: takes no pointers. Negative means that it is down.
        let is_pressed = [VK_LBUTTON, VK_RBUTTON]
            .into_iter()
            .any(|button| unsafe { GetAsyncKeyState(button.0.into()) } < 0);
        let style = &self.board.scene().settings.pointer;
        pointer.update(style, position, is_pressed, Instant::now())
    }

    /// The tool, or what there is under the mouse, may be another one.
    fn reset_cursor(&mut self) {
        let mut position = POINT::default();
        // SAFETY: `position` is valid for the whole call.
        if unsafe { GetCursorPos(&mut position) }.is_err() {
            return;
        }
        let (x, y) = (position.x - self.bounds.x, position.y - self.bounds.y);
        if let Some(cursor) = self.board.cursor_at(self.to_logical(x, y)) {
            self.set_cursor(cursor);
        }
    }

    /// Windows shows it the next time the mouse moves.
    fn set_cursor(&mut self, cursor: Cursor) {
        if std::mem::replace(&mut self.cursor, cursor) == cursor {
            return;
        }
        let cursor = match cursor {
            Cursor::Arrow => IDC_ARROW,
            Cursor::Text => IDC_IBEAM,
            Cursor::Move => IDC_SIZEALL,
            Cursor::LeftRight => IDC_SIZEWE,
            Cursor::UpDown => IDC_SIZENS,
            Cursor::TopLeftBottomRight => IDC_SIZENWSE,
            Cursor::TopRightBottomLeft => IDC_SIZENESW,
        };
        // SAFETY: the window is alive, and the cursors of the system always are.
        unsafe {
            if let Ok(cursor) = LoadCursorW(None, cursor) {
                SetClassLongPtrW(self.hwnd, GCLP_HCURSOR, cursor.0 as isize);
            }
        }
    }

    /// Makes the mouse go through the window and reach the app below.
    fn set_click_through(&mut self, enabled: bool) {
        // `WS_EX_TRANSPARENT` only lets clicks through to other processes if
        // the window is also `WS_EX_LAYERED`.
        const FLAGS: isize = (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0) as isize;

        self.is_click_through = enabled;
        // SAFETY: the window is alive.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let style = if enabled {
                style | FLAGS
            } else {
                style & !FLAGS
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style);
        }
    }

    fn focus_toolbar(&self) {
        // SAFETY: Windows checks the window handles.
        unsafe {
            if !self.toolbar.is_invalid() && GetForegroundWindow() != self.toolbar {
                let _ = SetForegroundWindow(self.toolbar);
                self.put_below_toolbar();
            }
        }
    }

    /// Neither window *owns* the other, which would keep them in order without
    /// doing anything, because then Windows makes the threads of both wait for
    /// each other's input.
    fn put_below_toolbar(&self) {
        if self.toolbar.is_invalid() {
            return;
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: Windows checks the window handles.
        let _ = unsafe { SetWindowPos(self.hwnd, Some(self.toolbar), 0, 0, 0, 0, flags) };
    }

    fn cover_all_displays(&mut self) {
        let bounds = Bounds::of_all_displays();
        if self.bounds == bounds {
            return;
        }
        self.bounds = bounds;
        self.renderer = None;
        self.needs_paint = true;
        // SAFETY: the window is alive.
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
    }

    /// The system cursor is always one or two frames ahead of what the app
    /// paints. It is hidden while drawing freehand, so the tip of the stroke
    /// acts as the cursor and the lag goes unnoticed. Not so with shapes and
    /// straight lines, because there is not always something painted under the
    /// mouse.
    fn update_cursor(&mut self) {
        let hide = self.board.current().is_some_and(Stroke::follows_mouse);
        if self.is_cursor_hidden != hide {
            self.is_cursor_hidden = hide;
            // SAFETY: takes no pointers. Windows keeps a count of the calls, so
            // `false` and `true` must alternate.
            unsafe { ShowCursor(!hide) };
        }
    }
}

/// The position of a mouse message. Signed: dragging can go past the edges, and
/// there can be displays to the left of the main one, or above it.
fn unpack(message: &MSG) -> (i32, i32) {
    let packed = message.lParam.0;
    (i32::from(packed as i16), i32::from((packed >> 16) as i16))
}

/// In physical pixels.
#[derive(Clone, Copy, PartialEq)]
struct Bounds {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Bounds {
    fn of_all_displays() -> Self {
        // SAFETY: takes no pointers.
        let [x, y, width, height] = [
            SM_XVIRTUALSCREEN,
            SM_YVIRTUALSCREEN,
            SM_CXVIRTUALSCREEN,
            SM_CYVIRTUALSCREEN,
        ]
        .map(|metric| unsafe { GetSystemMetrics(metric) });
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    use async_channel::Receiver;
    use gpui_kit::{black, point, px};

    use super::*;
    use crate::direct2d::Settings;
    use crate::drawing::stroke::Shape;

    const TIMEOUT: Duration = Duration::from_secs(10);

    struct Test {
        overlay: Arc<Overlay>,
        events: Receiver<Event>,
        hwnd: HWND,
    }

    impl Test {
        fn open(settings: Settings) -> Self {
            Self::open_below(None, settings)
        }

        fn open_below(toolbar: Option<HWND>, settings: Settings) -> Self {
            let (sender, events) = async_channel::unbounded();
            let overlay = Overlay::open(toolbar.map(|hwnd| hwnd.0), sender);
            overlay.show(Scene {
                settings,
                ..Default::default()
            });
            let start = Instant::now();
            let hwnd = loop {
                let window = overlay.window.load(Ordering::SeqCst);
                if !window.is_null() {
                    break HWND(window);
                }
                assert!(start.elapsed() < TIMEOUT, "the window does not open");
                std::thread::yield_now();
            };
            Self {
                overlay,
                events,
                hwnd,
            }
        }

        fn mouse(&self, message: u32, keys: usize, x: i16, y: i16) {
            let position = isize::from(x) & 0xffff | (isize::from(y) & 0xffff) << 16;
            unsafe { PostMessageW(Some(self.hwnd), message, WPARAM(keys), LPARAM(position)) }
                .unwrap();
        }

        fn event(&self) -> Event {
            let start = Instant::now();
            loop {
                if let Ok(event) = self.events.try_recv() {
                    return event;
                }
                assert!(start.elapsed() < TIMEOUT, "the event does not arrive");
                std::thread::yield_now();
            }
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = unsafe { PostMessageW(Some(self.hwnd), WM_QUIT, WPARAM(0), LPARAM(0)) };
        }
    }

    /// The window stays hidden.
    #[test]
    fn turns_mouse_messages_into_events() {
        let test = Test::open(Settings {
            hidden: true,
            ..Default::default()
        });
        let scale = unsafe { GetDpiForSystem() } as f32 / 96.;
        let at = |x: f32, y: f32| point(px(x / scale), px(y / scale));

        let press = |erase| Event::Press {
            position: at(10., 20.),
            mode: PressMode {
                erase,
                extend: erase,
                is_double: false,
            },
        };

        test.mouse(WM_MOUSEMOVE, 0, 5, 5);
        test.mouse(WM_LBUTTONDOWN, MK_LBUTTON, 10, 20);
        assert_eq!(test.event(), press(false));
        test.mouse(WM_MOUSEMOVE, MK_LBUTTON | MK_SHIFT, -30, 40);
        let drag = Event::Drag {
            position: at(-30., 40.),
            mode: DragMode {
                constrain: true,
                ..Default::default()
            },
        };
        assert_eq!(test.event(), drag);
        test.mouse(WM_LBUTTONUP, 0, 0, 0);
        assert_eq!(test.event(), Event::Release);

        // Without the message of the button being released.
        test.mouse(WM_LBUTTONDOWN, MK_LBUTTON | MK_CONTROL, 10, 20);
        assert_eq!(test.event(), press(true));
        test.mouse(WM_MOUSEMOVE, 0, 30, 40);
        assert_eq!(test.event(), Event::Release);

        // Half a notch forward, then a whole one and a half, and one back.
        let bounds = Bounds::of_all_displays();
        for (delta, keys) in [(60_i16, 0), (180, 0), (-120, MK_CONTROL)] {
            let wparam = usize::from(delta as u16) << 16 | keys;
            let (x, y) = (bounds.x as i16 + 30, bounds.y as i16 + 40);
            test.mouse(WM_MOUSEWHEEL, wparam, x, y);
        }
        for (notches, setting) in [(2, PenSetting::Width), (-1, PenSetting::Color)] {
            let scroll = Event::Scroll {
                position: at(30., 40.),
                notches,
                setting,
            };
            assert_eq!(test.event(), scroll);
        }
    }

    /// Covers the screen for a few seconds.
    #[test]
    #[ignore = "opens a window"]
    fn keeps_painting_at_the_pace_of_the_screen() {
        const MOVES: i16 = 2_000;
        let test = Test::open(Settings::default());
        test.mouse(WM_LBUTTONDOWN, MK_LBUTTON, 10, 20);
        test.event();
        let start = Instant::now();
        let mut slowest = Duration::ZERO;
        for i in 0..MOVES {
            let sent = Instant::now();
            test.mouse(WM_MOUSEMOVE, MK_LBUTTON, 20 + i % 1_000, 20 + i / 4);
            test.event();
            slowest = slowest.max(sent.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        println!(
            "{MOVES} moves in {:?}, slowest: {slowest:?}",
            start.elapsed()
        );
        assert!(slowest < Duration::from_millis(100));

        let visible = || unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(test.hwnd).as_bool()
        };
        assert!(visible());
        for hidden in [true, false] {
            let stroke = Stroke::new(Shape::Freehand, point(px(9.), px(9.)), black(), px(4.));
            test.overlay.show(Scene {
                settings: Settings {
                    hidden,
                    presses_over: 1,
                    ..Default::default()
                },
                strokes: vec![Arc::new(stroke)],
                ..Default::default()
            });
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(visible(), !hidden);
        }
    }

    /// Otherwise, the toolbar would not receive clicks.
    #[test]
    #[ignore = "opens a window"]
    fn is_always_below_the_toolbar() {
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, GW_HWNDPREV, GetWindow};

        let toolbar = unsafe {
            let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            let class = w!("Static");
            CreateWindowExW(
                style, class, None, WS_POPUP, 50, 50, 200, 50, None, None, None, None,
            )
        }
        .unwrap();
        let settings = |tool, hidden| Settings {
            tool,
            hidden,
            ..Default::default()
        };
        let show_toolbar = |visible| unsafe {
            let _ = ShowWindow(toolbar, if visible { SW_SHOWNA } else { SW_HIDE });
        };
        show_toolbar(true);
        let test = Test::open_below(Some(toolbar), settings(Tool::Pen, false));
        let check = |when: &str| {
            std::thread::sleep(Duration::from_millis(300));
            let mut above = test.hwnd;
            while above != toolbar {
                above = unsafe { GetWindow(above, GW_HWNDPREV) }
                    .unwrap_or_else(|_| panic!("the overlay covers the toolbar {when}"));
            }
        };

        check("when opening");
        for (tool, hidden) in [
            (Tool::Pointer, false),
            (Tool::Pen, false),
            (Tool::Pointer, true),
            (Tool::Pen, false),
        ] {
            show_toolbar(!hidden);
            test.overlay.show(Scene {
                settings: settings(tool, hidden),
                ..Default::default()
            });
            check(&format!("with {tool:?} and hidden: {hidden}"));
        }
        test.mouse(WM_LBUTTONDOWN, MK_LBUTTON, 10, 10);
        test.mouse(WM_LBUTTONUP, 0, 10, 10);
        check("after clicking");
        unsafe { DestroyWindow(toolbar) }.unwrap();
    }
}
