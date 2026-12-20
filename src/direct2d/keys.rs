//! The keys that change what is being drawn, when Windows or the toolbar would
//! do something else with them:
//!
//! - Pressing `Alt` and `Shift` is also how Windows switches the language of the
//!   keyboard, and apps cannot turn that off. The second one is kept from it.
//! - The space bar presses the button of the toolbar that has the focus. It is
//!   always kept.
//!
//! It is up to us to remember that the ones kept from Windows are down. It takes
//! a hook, which is only there from when the mouse button is pressed until it
//! is released, and these keys too.
//!
//! It belongs to the thread that calls [`start_drawing`].

use std::cell::Cell;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LMENU, VK_LSHIFT, VK_RMENU, VK_RSHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_SYSKEYDOWN,
};

/// Not assigned to any key, so no app does anything with it.
const UNASSIGNED: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

const KEYS: [VIRTUAL_KEY; 5] = [VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_SPACE];
/// Its place in [`KEYS`].
const SPACE: usize = 4;

/// Which of [`KEYS`] are down.
type Down = [bool; KEYS.len()];
const NONE: Down = [false; KEYS.len()];

thread_local! {
    static GUARD: Cell<Guard> = const { Cell::new(Guard::new()) };
}

/// The mouse button has been pressed.
pub fn start_drawing() {
    let mut guard = GUARD.get();
    guard.is_drawing = true;
    if guard.hook.is_none() {
        // SAFETY: `on_key` is a hook of this kind. If it fails, the keys
        // still work, but they also do the other thing.
        guard.hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) }.ok();
    }
    GUARD.set(guard);

    // It is too late to keep either from Windows, which is waiting for them to
    // be released. Any other key in between makes it a different shortcut.
    let down = known_to_windows();
    if shift(down) && alt(down) {
        press_unassigned_key();
    }
}

/// The mouse button has been released. Does nothing if it already was.
pub fn stop_drawing() {
    let mut guard = GUARD.get();
    guard.is_drawing = false;
    guard.unhook_if_done(known_to_windows());
    GUARD.set(guard);
}

pub fn is_shift_down() -> bool {
    shift(known_to_windows()) || shift(GUARD.get().kept)
}

pub fn is_alt_down() -> bool {
    alt(known_to_windows()) || alt(GUARD.get().kept)
}

pub fn is_space_down() -> bool {
    known_to_windows()[SPACE] || GUARD.get().kept[SPACE]
}

#[derive(Clone, Copy)]
struct Guard {
    is_drawing: bool,
    hook: Option<HHOOK>,
    /// The ones that are down without Windows knowing.
    kept: Down,
}

impl Guard {
    const fn new() -> Self {
        Self {
            is_drawing: false,
            hook: None,
            kept: NONE,
        }
    }

    /// Key number `key` has been pressed, or repeats because it is still down,
    /// or has been released. Returns whether to keep it from Windows, which
    /// knows about the ones in `known`.
    fn keeps(&mut self, key: usize, is_press: bool, known: Down) -> bool {
        if !is_press {
            // Windows has to know about the release of what it saw pressed, or
            // it would stay down forever.
            return std::mem::take(&mut self.kept[key]);
        }
        let keeps = match KEYS[key] {
            // After drawing, only if it has been down since then.
            VK_SPACE => self.is_drawing || known[key] || self.kept[key],
            VK_LSHIFT | VK_RSHIFT => alt(known) || alt(self.kept),
            _ => shift(known) || shift(self.kept),
        };
        self.kept[key] = keeps && !known[key];
        keeps
    }

    /// Not while there are keys to keep that are still down after drawing: they
    /// repeat, and Windows would see them.
    fn is_done(&self, known: Down) -> bool {
        let is_any_down = known[SPACE] || (shift(known) && alt(known));
        !self.is_drawing && self.kept == NONE && !is_any_down
    }

    fn unhook_if_done(&mut self, known: Down) {
        if self.is_done(known)
            && let Some(hook) = self.hook.take()
        {
            // SAFETY: it is our hook, and it is only removed once.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
    }
}

/// Windows calls it on the thread of the hook, when it looks for messages.
unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: this is what `lparam` is in this kind of hook.
        let vk = unsafe { (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode };
        if let Some(key) = KEYS.iter().position(|key| u32::from(key.0) == vk) {
            let is_press = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let mut guard = GUARD.get();
            let mut known = known_to_windows();
            let keeps = guard.keeps(key, is_press, known);
            if !keeps {
                known[key] = is_press;
            }
            guard.unhook_if_done(known);
            GUARD.set(guard);
            if keeps {
                return LRESULT(1);
            }
        }
    }
    // SAFETY: passes on what Windows sent.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn shift(down: Down) -> bool {
    down[0] || down[1]
}

fn alt(down: Down) -> bool {
    down[2] || down[3]
}

/// Inside the hook, as it was before the key that it is about.
fn known_to_windows() -> Down {
    // SAFETY: takes no pointers.
    KEYS.map(|key| unsafe { GetAsyncKeyState(key.0.into()) } < 0)
}

fn press_unassigned_key() {
    let input = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: UNASSIGNED,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    // SAFETY: `inputs` are valid.
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::{Down, Guard, NONE, SPACE, alt, shift};

    const SHIFT: usize = 0;
    const ALT: usize = 2;

    /// What Windows gets to know, with a hook in between.
    struct Keyboard {
        guard: Guard,
        known: Down,
        /// Whether it has ever known about both.
        saw_both: bool,
    }

    impl Keyboard {
        fn new() -> Self {
            Self {
                guard: Guard::new(),
                known: NONE,
                saw_both: false,
            }
        }

        fn send(&mut self, key: usize, is_press: bool) {
            if !self.guard.keeps(key, is_press, self.known) {
                self.known[key] = is_press;
            }
            self.saw_both |= shift(self.known) && alt(self.known);
        }

        /// Shift and Alt, as they are for whoever is drawing.
        fn down(&self) -> (bool, bool) {
            let is_down = |side: fn(Down) -> bool| side(self.known) || side(self.guard.kept);
            (is_down(shift), is_down(alt))
        }
    }

    #[test]
    fn windows_never_sees_both() {
        for (first, second) in [(SHIFT, ALT), (ALT, SHIFT)] {
            for (released, other) in [(first, second), (second, first)] {
                let mut keyboard = Keyboard::new();
                keyboard.send(first, true);
                keyboard.send(second, true);
                // It repeats.
                keyboard.send(second, true);
                assert_eq!(keyboard.down(), (true, true));

                keyboard.send(released, false);
                assert_eq!(keyboard.down(), (other == SHIFT, other == ALT));
                keyboard.send(other, false);
                assert_eq!(keyboard.down(), (false, false));
                assert_eq!(keyboard.known, NONE, "no key is stuck");
                assert!(!keyboard.saw_both);
            }
        }
    }

    #[test]
    fn a_key_that_is_still_down_alone_reaches_windows() {
        let mut keyboard = Keyboard::new();
        keyboard.send(SHIFT, true);
        keyboard.send(ALT, true);
        keyboard.send(SHIFT, false);
        keyboard.send(ALT, true);
        assert!(keyboard.known[ALT] && !keyboard.guard.kept[ALT]);
        keyboard.send(ALT, false);
        assert_eq!(keyboard.known, NONE);
    }

    #[test]
    fn keys_from_before_drawing_are_released() {
        let mut keyboard = Keyboard::new();
        keyboard.known[SHIFT] = true;
        keyboard.known[ALT] = true;
        assert!(keyboard.guard.keeps(ALT, true, keyboard.known), "repeats");
        assert!(!keyboard.guard.is_done(keyboard.known));
        keyboard.send(ALT, false);
        assert!(keyboard.guard.is_done(keyboard.known));
        keyboard.send(SHIFT, false);
        assert_eq!(keyboard.known, NONE);
    }

    #[test]
    fn the_space_bar_is_kept_while_drawing() {
        let mut keyboard = Keyboard::new();
        keyboard.guard.is_drawing = true;
        keyboard.send(SPACE, true);
        assert!(keyboard.guard.kept[SPACE] && !keyboard.known[SPACE]);

        // Also if it is released later than the mouse button.
        keyboard.guard.is_drawing = false;
        keyboard.send(SPACE, true);
        assert!(!keyboard.known[SPACE]);
        assert!(!keyboard.guard.is_done(keyboard.known));
        keyboard.send(SPACE, false);
        assert!(keyboard.guard.is_done(keyboard.known));

        keyboard.send(SPACE, true);
        assert!(keyboard.known[SPACE], "it is like any other again");
    }
}
