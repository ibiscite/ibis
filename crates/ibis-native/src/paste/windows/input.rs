//! Whether the person clicked or typed since the picker gave up the keyboard.

use super::super::keys::InputWatch;
use std::sync::Mutex;
use winsafe::co;

static WATCH: Mutex<InputWatch> = Mutex::new(InputWatch::new());

/// winsafe reads only whether a key is down now. The lowest bit also tells of
/// a press since the last question, such as a tap between two checks.
fn state(key: u8) -> u16 {
    // SAFETY: Takes a key number and returns its state. It reads no memory of ours.
    #[allow(unsafe_code)]
    let state = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(i32::from(key)) };
    state.cast_unsigned()
}

/// From here on, a click or a key belongs to the app in front.
pub fn watch() {
    if let Ok(mut watch) = WATCH.lock() {
        watch.start(state);
    }
}

/// The caret can be elsewhere by now, even in the same field.
pub fn person_acted() -> bool {
    WATCH.lock().map_or(true, |mut watch| watch.acted(state))
}

/// Return is asked for here alone: another question would hide a second press.
pub fn return_held() -> bool {
    WATCH.lock().map_or(true, |mut watch| {
        watch.acted(state);
        watch.held(co::VK::RETURN.raw() as u8)
    })
}
