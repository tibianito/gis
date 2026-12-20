//! The shortcut that works from any app, to switch between the pointer and drawing.
//! Windows only for now. `actions.rs` has the ones that work in our windows.

#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

use gpui_kit::{App, Entity};

use crate::state::InkState;

enum Event {
    Pressed,
    /// The answer to a change of keys: whether they work. If not, it is usually
    /// because another app has them.
    Changed {
        works: bool,
    },
}

/// Follows the keys in the settings.
pub fn init(state: &Entity<InkState>, cx: &mut App) {
    let hotkey = imp::Hotkey::start(cx, {
        let state = state.clone();
        move |event, cx| {
            state.update(cx, |state, cx| match event {
                Event::Pressed => state.toggle_pointer(cx),
                Event::Changed { works } => state.set_shortcut_works(works, cx),
            });
        }
    });
    let wanted = |state: &InkState| match state.is_recording_shortcut() {
        // Otherwise it would not be possible to press the current one.
        true => None,
        false => state.settings().shortcut.clone(),
    };
    let mut current = wanted(state.read(cx));
    hotkey.change(current.as_ref());
    cx.observe(state, move |state, cx| {
        let state = state.read(cx);
        let wanted = wanted(state);
        if wanted != current {
            current = wanted;
            hotkey.change(current.as_ref());
        }
    })
    .detach();
}

#[cfg(target_os = "windows")]
mod imp {
    use std::ptr;
    use std::sync::mpsc;

    use gpui_kit::App;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
        VK_BACK, VK_DELETE, VK_DOWN, VK_END, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_NEXT, VK_PRIOR,
        VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP, VkKeyScanW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
    };

    use super::Event;
    use crate::system::shortcut::Shortcut;

    /// With the modifiers and the key, or one of these two in place of them.
    const WM_CHANGE: u32 = WM_APP;
    const OFF: (u32, u16) = (0, 0);
    /// The keyboard does not have the key.
    const MISSING: (u32, u16) = (1, 0);

    const ID: i32 = 1;

    pub struct Hotkey {
        thread: u32,
    }

    impl Hotkey {
        /// Calls `handle` on the GPUI thread.
        pub fn start(cx: &mut App, handle: impl Fn(Event, &mut App) + 'static) -> Self {
            let (sender, receiver) = async_channel::unbounded();
            let (ready, thread) = mpsc::channel();

            // On its own thread, because Windows sends the hotkey to the message
            // queue of the thread that registers it, and GPUI discards it from
            // its own.
            std::thread::spawn(move || {
                let mut message = MSG::default();
                // SAFETY: `message` is valid for each call. The first one creates
                // the queue, without which messages would be lost.
                unsafe {
                    PeekMessageW(&mut message, ptr::null_mut(), 0, 0, PM_NOREMOVE);
                    let _ = ready.send(GetCurrentThreadId());
                    while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
                        let event = match message.message {
                            WM_HOTKEY => Event::Pressed,
                            WM_CHANGE => Event::Changed {
                                works: register(message.wParam as u32, message.lParam as u16),
                            },
                            _ => continue,
                        };
                        if sender.try_send(event).is_err() {
                            break;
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
            Self {
                // It only fails if the thread cannot start, and no thread is 0.
                thread: thread.recv().unwrap_or(0),
            }
        }

        /// `None` turns it off. The answer is an [`Event::Changed`].
        pub fn change(&self, shortcut: Option<&Shortcut>) {
            let (modifiers, key) = match shortcut {
                Some(shortcut) => codes(shortcut).unwrap_or(MISSING),
                None => OFF,
            };
            // SAFETY: takes no pointers.
            unsafe { PostThreadMessageW(self.thread, WM_CHANGE, modifiers as usize, key as isize) };
        }
    }

    /// In place of the one there was. Returns whether it works.
    fn register(modifiers: u32, key: u16) -> bool {
        // SAFETY: takes no pointers; a null window means this thread.
        unsafe {
            // It only fails if there was none.
            UnregisterHotKey(ptr::null_mut(), ID);
            match (modifiers, key) {
                OFF => true,
                MISSING => false,
                _ => RegisterHotKey(ptr::null_mut(), ID, modifiers | MOD_NOREPEAT, key.into()) != 0,
            }
        }
    }

    /// The modifiers and the key, as Windows calls them.
    fn codes(shortcut: &Shortcut) -> Option<(u32, u16)> {
        let mut modifiers = 0;
        for (is_used, code) in [
            (shortcut.ctrl, MOD_CONTROL),
            (shortcut.alt, MOD_ALT),
            (shortcut.shift, MOD_SHIFT),
            (shortcut.win, MOD_WIN),
        ] {
            if is_used {
                modifiers |= code;
            }
        }
        if let Some(number) = shortcut.function_key() {
            return Some((modifiers, VK_F1 + u16::from(number) - 1));
        }
        let key = match shortcut.key() {
            "space" => VK_SPACE,
            "enter" => VK_RETURN,
            "tab" => VK_TAB,
            "backspace" => VK_BACK,
            "up" => VK_UP,
            "down" => VK_DOWN,
            "left" => VK_LEFT,
            "right" => VK_RIGHT,
            "home" => VK_HOME,
            "end" => VK_END,
            "pageup" => VK_PRIOR,
            "pagedown" => VK_NEXT,
            "insert" => VK_INSERT,
            "delete" => VK_DELETE,
            character => {
                let [unit] = character.encode_utf16().collect::<Vec<_>>()[..] else {
                    return None;
                };
                // SAFETY: takes no pointers.
                let scan = unsafe { VkKeyScanW(unit) };
                if scan == -1 {
                    return None;
                }
                // What has to be held to write it, as in `!`.
                let [key, held] = scan.to_le_bytes();
                for (bit, code) in [(1, MOD_SHIFT), (2, MOD_CONTROL), (4, MOD_ALT)] {
                    if held & bit != 0 {
                        modifiers |= code;
                    }
                }
                key.into()
            }
        };
        Some((modifiers, key))
    }

    #[cfg(test)]
    mod tests {
        use super::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, VK_F1, VK_PRIOR, codes};
        use crate::system::shortcut::Shortcut;

        #[test]
        fn windows_understands_the_keys() {
            for (text, expected) in [
                ("ctrl-alt-d", (MOD_CONTROL | MOD_ALT, u16::from(b'D'))),
                ("f9", (0, VK_F1 + 8)),
                ("shift-alt-pageup", (MOD_SHIFT | MOD_ALT, VK_PRIOR)),
                ("ctrl-1", (MOD_CONTROL, u16::from(b'1'))),
            ] {
                let shortcut = Shortcut::try_from(text.to_string()).unwrap();
                assert_eq!(codes(&shortcut), Some(expected), "{text}");
            }
            let shortcut = Shortcut::try_from("ctrl-😀".to_string()).unwrap();
            assert_eq!(codes(&shortcut), None);
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use gpui_kit::App;

    use super::Event;
    use crate::system::shortcut::Shortcut;

    // TODO: macOS and Linux.
    pub struct Hotkey;

    impl Hotkey {
        pub fn start(_: &mut App, _: impl Fn(Event, &mut App) + 'static) -> Self {
            Self
        }

        pub fn change(&self, _: Option<&Shortcut>) {}
    }
}
