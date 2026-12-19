//! A system-wide hotkey through `RegisterHotKey`: Windows delivers a message when it's pressed. No keyboard
//! hook is installed, so FrameCulprit never sees any other keystroke.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use frameculprit_core::hotkey::{self, Hotkey};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY, WM_QUIT,
};

const ID: i32 = 1;
const WM_REBIND: u32 = WM_APP + 1;

#[derive(Default)]
struct Shared {
    wanted: Option<Hotkey>,
    /// Why the wanted hotkey isn't registered, or `None` when it is.
    error: Option<String>,
}

pub struct HotkeyListener {
    thread_id: u32,
    shared: Arc<Mutex<Shared>>,
}

impl HotkeyListener {
    /// Starts the listener thread; `on_press` runs on it each time the hotkey is pressed.
    pub fn start(on_press: impl Fn() + Send + 'static) -> Self {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let (tx, rx) = mpsc::channel();
        let s = shared.clone();
        thread::Builder::new()
            .name("hotkey".into())
            .spawn(move || unsafe {
                // Make sure this thread has a message queue before anyone posts to it.
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let _ = tx.send(GetCurrentThreadId());
                let mut registered = false;
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    match msg.message {
                        WM_HOTKEY if msg.wParam.0 == ID as usize => on_press(),
                        WM_REBIND => {
                            if registered {
                                let _ = UnregisterHotKey(None, ID);
                            }
                            let wanted = s.lock().ok().and_then(|g| g.wanted);
                            let result = match wanted {
                                Some(h) => {
                                    RegisterHotKey(None, ID, HOT_KEY_MODIFIERS(h.modifiers) | MOD_NOREPEAT, h.vk)
                                        .map_err(|_| {
                                            format!(
                                                "Another app already uses {}. Pick a different hotkey.",
                                                hotkey::format(h)
                                            )
                                        })
                                }
                                None => Ok(()),
                            };
                            registered = wanted.is_some() && result.is_ok();
                            if let Ok(mut g) = s.lock() {
                                g.error = result.err();
                            }
                        }
                        WM_QUIT => break,
                        _ => {}
                    }
                }
                if registered {
                    let _ = UnregisterHotKey(None, ID);
                }
            })
            .expect("spawn hotkey thread");
        let thread_id = rx.recv().unwrap_or(0);
        Self { thread_id, shared }
    }

    /// Registers this hotkey instead of the current one (`None` unregisters).
    pub fn set(&self, h: Option<Hotkey>) {
        if let Ok(mut g) = self.shared.lock() {
            if g.wanted == h && g.error.is_none() {
                return;
            }
            g.wanted = h;
        }
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_REBIND, WPARAM(0), LPARAM(0)) };
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|g| g.error.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn registers_and_reports_conflicts() {
        // An unusual combination nothing else on a test machine uses.
        let combo = hotkey::parse("Ctrl+Alt+Shift+F23").unwrap();
        let a = HotkeyListener::start(|| {});
        a.set(Some(combo));
        thread::sleep(Duration::from_millis(200));
        assert_eq!(a.error(), None);

        // A second registration of the same combination is refused by Windows, with a reason.
        let b = HotkeyListener::start(|| {});
        b.set(Some(combo));
        thread::sleep(Duration::from_millis(200));
        assert!(b.error().unwrap().contains("Another app already uses Ctrl+Alt+Shift+F23"));

        // Once the first lets go, the second can have it.
        a.set(None);
        thread::sleep(Duration::from_millis(200));
        b.set(Some(combo));
        thread::sleep(Duration::from_millis(200));
        assert_eq!(b.error(), None);
        b.set(None);
    }
}
