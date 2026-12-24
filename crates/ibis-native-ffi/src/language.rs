//! The interface language and its review pseudo-languages for the shells, as
//! the engine chooses them. The Mac and Windows both call
//! these before the engine starts, so the first words they show agree with it.
use ibis_core::contract::{Direction, Language};
use ibis_core::pseudo::Pseudo;

use crate::text::{IbisUtf8, give};

/// The interface language for the system's preferred languages, best first,
/// as a JSON array of tags: the one saved in Settings on Windows, else the
/// engine's own negotiation. Its tag's length,
/// copied into `out`, or 0 when the list does not read or does not fit.
// SAFETY: This symbol is unique. The caller keeps `preferred` readable and
// `out` writable for `capacity` bytes for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_language(preferred: IbisUtf8, out: *mut u8, capacity: usize) -> usize {
    // SAFETY: The buffer is borrowed for this call only.
    let Ok(Some(preferred)) = (unsafe { preferred.borrow() }) else {
        return 0;
    };
    let Ok(tags) = serde_json::from_str::<Vec<String>>(preferred) else {
        return 0;
    };
    let tag = ibis_native::language::for_shell(tags.iter().map(String::as_str)).tag();
    // SAFETY: The caller keeps `out` writable for `capacity` bytes.
    unsafe { give(tag, out, capacity) }
}

/// Why this build may not open the person's own Ibis folder, copied into `out`:
/// a test build without a test profile. The shell shows it and quits. Its
/// length, or 0 when Ibis may start.
// SAFETY: This symbol is unique. The caller keeps `out` writable for
// `capacity` bytes for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_refusal(out: *mut u8, capacity: usize) -> usize {
    // SAFETY: The caller keeps `out` writable for `capacity` bytes.
    ibis_os::paths::refusal().map_or(0, |refusal| unsafe { give(refusal, out, capacity) })
}

/// Whether this build may change what the system keeps for the person's own
/// Ibis, such as its start at login.
// SAFETY: This symbol is unique, and the function takes no pointers.
#[unsafe(no_mangle)]
extern "C" fn ibis_native_may_touch_own() -> bool {
    ibis_os::own::may_touch()
}

/// Whether the interface runs right to left in this language, as its tag
/// names it: the language list's direction, or `ar-XB`'s in a review build.
// SAFETY: This symbol is unique. The caller keeps `language` readable for the
// duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_right_to_left(language: IbisUtf8) -> bool {
    if ibis_native_pseudo_right_to_left() {
        return true;
    }
    // SAFETY: The buffer is borrowed for this call only.
    let Ok(Some(tag)) = (unsafe { language.borrow() }) else {
        return false;
    };
    Language::from_tag(tag).is_some_and(|language| language.direction() == Direction::RightToLeft)
}

/// The pseudo-language this app shows in place of its words, from
/// `IBIS_PSEUDO_LANGUAGE`, as the engine reads it.
fn pseudo() -> Option<Pseudo> {
    static CHOSEN: std::sync::OnceLock<Option<Pseudo>> = std::sync::OnceLock::new();
    // Review builds only: a release never reads it.
    if !cfg!(debug_assertions) {
        return None;
    }
    *CHOSEN.get_or_init(|| {
        std::env::var(ibis_core::pseudo::VARIABLE)
            .ok()
            .and_then(|tag| Pseudo::from_tag(&tag))
    })
}

/// Whether a pseudo-language is on, so the shell rewrites its own words.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_pseudo_on() -> bool {
    pseudo().is_some()
}

/// Whether the pseudo-language that is on runs right to left (`ar-XB`), so
/// the shell mirrors as it would for Arabic.
#[unsafe(no_mangle)]
pub extern "C" fn ibis_native_pseudo_right_to_left() -> bool {
    pseudo().is_some_and(|pseudo| pseudo.direction() == Direction::RightToLeft)
}

/// A shell word in the pseudo-language that is on, with its placeholders
/// kept. Its length, copied into `out`, or 0 when none is on, the text does
/// not read or the result does not fit.
// SAFETY: This symbol is unique. The caller keeps `text` readable and `out`
// writable for `capacity` bytes for the duration of the call.
#[unsafe(no_mangle)]
unsafe extern "C" fn ibis_native_pseudo(text: IbisUtf8, out: *mut u8, capacity: usize) -> usize {
    let Some(pseudo) = pseudo() else {
        return 0;
    };
    // SAFETY: The buffer is borrowed for this call only.
    let Ok(Some(text)) = (unsafe { text.borrow() }) else {
        return 0;
    };
    // SAFETY: The caller keeps `out` writable for `capacity` bytes.
    unsafe { give(&pseudo.apply(text), out, capacity) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(preferred: &str) -> String {
        let mut out = [0u8; 64];
        let lent = IbisUtf8 {
            data: preferred.as_ptr(),
            len: preferred.len(),
        };
        // SAFETY: Both buffers live through the call.
        let length = unsafe { ibis_native_language(lent, out.as_mut_ptr(), out.len()) };
        String::from_utf8(out[..length].to_vec()).unwrap_or_default()
    }

    #[test]
    fn the_shells_get_the_engines_choice_and_nothing_for_unreadable_lists() {
        assert_eq!(
            ask(r#"["fr-CA", "en-GB"]"#),
            Language::negotiate(["fr-CA", "en-GB"]).tag()
        );
        assert_eq!(ask("[]"), "en-US");
        assert_eq!(ask("not json"), "");
        // SAFETY: A null buffer is refused before it is written.
        let lent = IbisUtf8 {
            data: b"[]".as_ptr(),
            len: 2,
        };
        assert_eq!(unsafe { ibis_native_language(lent, std::ptr::null_mut(), 64) }, 0);
    }

    #[test]
    fn a_language_runs_the_way_the_list_says() {
        for language in Language::ALL {
            let tag = language.tag();
            let lent = IbisUtf8 {
                data: tag.as_ptr(),
                len: tag.len(),
            };
            // SAFETY: The tag lives through the call.
            let right_to_left = unsafe { ibis_native_right_to_left(lent) };
            assert_eq!(right_to_left, language.direction() == Direction::RightToLeft, "{tag}");
        }
    }
}
