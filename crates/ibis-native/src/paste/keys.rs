use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteEvent {
    ControlDown,
    VDown,
    VUp,
    ControlUp,
}

/// Keys left down by Ibis's own injection. Windows keeps one process-wide
/// instance under a mutex, serializing injections and retaining failed key-ups.
#[derive(Default)]
pub struct PasteKeys {
    pub control: bool,
    pub v: bool,
}

impl PasteKeys {
    pub fn pending(&self) -> bool {
        self.control || self.v
    }

    pub fn release(&mut self, send: impl Fn(&[PasteEvent]) -> u32, wait: impl Fn(Duration)) -> bool {
        for attempt in 0..3 {
            if self.v && send(&[PasteEvent::VUp]) == 1 {
                self.v = false;
            }
            if self.control && send(&[PasteEvent::ControlUp]) == 1 {
                self.control = false;
            }
            if !self.pending() {
                return true;
            }
            if attempt < 2 {
                wait(Duration::from_millis(10));
            }
        }
        false
    }

    pub fn paste(
        &mut self,
        send: impl Fn(&[PasteEvent]) -> u32,
        wait: impl Fn(Duration),
        ready: impl Fn() -> bool,
    ) -> bool {
        if !self.release(&send, &wait) || !ready() {
            return false;
        }
        use PasteEvent::*;
        match send(&[ControlDown, VDown, VUp, ControlUp]) {
            4 => true,
            count @ 1..=3 => {
                self.control = true;
                self.v = count == 2;
                self.release(send, wait);
                // Once V went down with Ctrl, the app has the paste, whether or
                // not the keys came back up: saying it only copied would invite
                // a second paste by hand. Keys still down stay pending, for the
                // caller to report and the next delivery to release first.
                count >= 2
            }
            _ => false,
        }
    }
}

/// What Windows says of every key and mouse button, from the moment the picker
/// gives the keyboard back. A click or a key can move the caret inside the same
/// field, where no window, control or field tells of it.
pub struct InputWatch {
    down: [bool; 256],
    acted: bool,
}

impl InputWatch {
    #[expect(clippy::new_without_default, reason = "it lives in one static")]
    pub const fn new() -> Self {
        Self {
            down: [false; 256],
            acted: false,
        }
    }

    /// Shift, Ctrl, Alt, Windows, the lock keys and the media keys move no caret.
    fn moves_nothing(key: u8) -> bool {
        matches!(key, 0 | 0x03 | 0x07 | 0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xB7 | 0xFF)
    }

    /// Forget earlier presses. A key still down, such as Return, counts once it
    /// came up and goes down again.
    pub fn start(&mut self, state: impl Fn(u8) -> u16) {
        self.acted = false;
        for key in u8::MIN..=u8::MAX {
            self.down[usize::from(key)] = state(key) & 0x8000 != 0;
        }
    }

    pub fn acted(&mut self, state: impl Fn(u8) -> u16) -> bool {
        for key in (u8::MIN..=u8::MAX).filter(|key| !Self::moves_nothing(*key)) {
            let now = state(key);
            let held = &mut self.down[usize::from(key)];
            if *held {
                // A held key repeats, which is no new press.
                *held = now & 0x8000 != 0;
            } else if now & 0x8001 != 0 {
                self.acted = true;
            }
        }
        self.acted
    }

    pub fn held(&self, key: u8) -> bool {
        self.down[usize::from(key)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_or_key_after_the_picker_hid_counts_and_the_key_that_cited_does_not() {
        const RETURN: u8 = 0x0D;
        let only = |key: u8, bits: u16| move |asked: u8| if asked == key { bits } else { 0 };
        let mut watch = InputWatch::new();
        // Return is still down, repeats and comes up.
        watch.start(only(RETURN, 0x8001));
        assert!(!watch.acted(only(RETURN, 0x8001)) && watch.held(RETURN));
        assert!(!watch.acted(only(RETURN, 0x0001)) && !watch.held(RETURN));
        assert!(!watch.acted(only(0x10, 0x8001)), "Shift moves no caret");
        assert!(watch.acted(only(RETURN, 0x0001)), "a second Return does");
        assert!(watch.acted(|_| 0), "it stays so");
        // A click before the picker hid is over. A tap after it is not.
        watch.start(only(0x01, 0x0001));
        assert!(!watch.acted(|_| 0));
        assert!(watch.acted(only(0x01, 0x0001)));
        watch.start(|_| 0);
        assert!(watch.acted(only(0x25, 0x8000)));
    }
}
