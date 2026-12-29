//! Which app the picker was opened from, taken before the panel shows (#1241).
//!
//! Only app identity, its name for feedback, an opaque window token and a
//! digest of a selection are kept in memory. Window titles are never read, and
//! document text only as the selection, once per opening.

use ibis_core::contract::Fingerprint;
use ibis_core::destination::{AppId, AppPaste, CopyReason, System, Target};

pub use ibis_core::search::SHORT_SELECTION;

/// What was selected in the target when the picker opened (#1526). Ibis only
/// pastes over text the person saw in search: `Ignored` refuses the paste, and
/// `Unread` lets it through only once nothing is proved selected.
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub enum Selection {
    /// The app has no way to report a selection, so Ibis cannot tell and pastes.
    #[default]
    Unknown,
    /// Refused, failed or too slow at opening: the question is still open.
    Unread,
    Nothing,
    /// Long, multi-line or blank, or the app would not say what: never shown,
    /// and none of it is kept.
    Ignored,
    /// A digest only; the text itself goes to the search once.
    Short(Fingerprint),
}

/// Variant names only: a digest of a few words can be guessed.
impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unknown => "Unknown",
            Self::Unread => "Unread",
            Self::Nothing => "Nothing",
            Self::Ignored => "Ignored",
            Self::Short(_) => "Short",
        })
    }
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
impl Selection {
    /// Decide what `text` is, and what the search should show of it.
    pub fn of_text(text: &str) -> (Self, Option<SelectedText>) {
        if text.is_empty() {
            return (Self::Nothing, None);
        }
        let Some(shown) = ibis_core::search::selected_words(text) else {
            return (Self::Ignored, None);
        };
        (
            Self::Short(Fingerprint::of_bytes(text.as_bytes())),
            Some(SelectedText(shown.to_owned())),
        )
    }
}

/// Text on its one way to the search: it has no `Clone`, and `Debug` hides it.
#[derive(PartialEq, Eq)]
pub struct SelectedText(String);

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
impl SelectedText {
    pub fn into_search(self) -> String {
        self.0
    }
}

impl std::fmt::Debug for SelectedText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SelectedText")
    }
}

/// What the system reports about the app in front.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Front {
    /// macOS bundle ID or Windows executable file name; `None` for an app without one.
    pub id: Option<String>,
    /// Digest of app ID and its OS-reported location; never the raw path.
    pub app_identity: Option<String>,
    pub pid: i32,
    /// Opaque macOS document/surface identity token; no title or contents.
    pub window: Option<u32>,
    /// Capture-time refusal, kept even if an authorization changes later.
    pub focus_failure: Option<CopyReason>,
    /// The app's own name, as the Dock or its file description shows it.
    pub name: Option<String>,
    /// The app runs with more rights than Ibis (Windows integrity level).
    pub elevated: bool,
    pub selection: Selection,
    /// Taken for the search before the rest becomes a capture.
    #[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
    pub search: Option<SelectedText>,
}

/// The app Enter pastes into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Captured {
    pub target: Target,
    pub app_identity: Option<String>,
    /// Frozen before the clipboard write; a later chooser answer cannot authorize it.
    pub paste: Result<Option<AppPaste>, CopyReason>,
    pub pid: Option<i32>,
    pub window: Option<u32>,
    pub focus_failure: Option<CopyReason>,
    pub name: Option<String>,
    pub selection: Selection,
    #[cfg(target_os = "macos")]
    pub(crate) diagnostic: Option<super::macos::diagnostics::Snapshot>,
}

impl Captured {
    /// No app to paste into: what a capture says on Linux and when nothing
    /// was in front.
    pub fn unknown(system: System) -> Self {
        Self {
            target: Target {
                system,
                app: None,
                secure_field: false,
                elevated: false,
            },
            paste: Ok(None),
            app_identity: None,
            pid: None,
            window: None,
            focus_failure: None,
            name: None,
            selection: Selection::Unknown,
            #[cfg(target_os = "macos")]
            diagnostic: None,
        }
    }
}

/// Whether the opening shortcut, pressed while the picker is open, opens it anew
/// for the window in front. Any window of another app does, also another one of
/// the target app. Ibis in front, or holding the keyboard over another app as the
/// Mac's panel does, keeps the target.
pub fn press_takes_target(front: Option<i32>, own: i32, ibis_has_keyboard: bool) -> bool {
    !ibis_has_keyboard && front.is_some_and(|pid| pid != own)
}

/// The capture for `front`, or `None` when Ibis itself is in front (the
/// picker shown again, or another Ibis window), so the earlier capture stays.
/// Secure input is checked at delivery, after the app has regained focus;
/// its state when the picker opened cannot prove that a later paste is safe.
/// macOS checks system-wide Secure Event Input; Windows checks the focused
/// field with UI Automation. The destination table refuses terminals, remote
/// desktops and VMs on both platforms.
pub fn captured(system: System, front: Option<Front>, own: i32) -> Option<Captured> {
    let Some(front) = front else {
        return Some(Captured::unknown(system));
    };
    if front.pid == own {
        return None;
    }
    Some(Captured {
        target: Target {
            system,
            app: front.id.map(|id| AppId { system, id }),
            secure_field: false,
            elevated: front.elevated,
        },
        paste: Ok(None),
        app_identity: front.app_identity,
        pid: Some(front.pid),
        window: front.window,
        focus_failure: front.focus_failure,
        name: front.name,
        selection: front.selection,
        #[cfg(target_os = "macos")]
        diagnostic: super::macos::diagnostics::capture_snapshot(),
    })
}

/// No filesystem reads or path canonicalisation: compare exactly the location
/// the OS already reports, including case on case-sensitive volumes.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
pub fn app_identity(system: System, id: &str, path: &str) -> Option<String> {
    if path.is_empty() || path.chars().any(char::is_control) {
        return None;
    }
    let app = AppId { system, id: id.into() };
    let bytes = serde_json::to_vec(&(system, app.normalized(), path)).ok()?;
    Some(ibis_core::contract::Fingerprint::of_bytes(&bytes).as_str().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_on_one_line_becomes_the_search_trimmed() {
        let (selection, search) = Selection::of_text(" smith 2020 ");
        assert!(matches!(selection, Selection::Short(_)));
        assert_eq!(search.map(SelectedText::into_search).as_deref(), Some("smith 2020"));
        let exact = "x".repeat(SHORT_SELECTION);
        assert!(Selection::of_text(&exact).1.is_some());
    }

    #[test]
    fn a_press_takes_any_window_that_is_not_ibis() {
        // Another app, or another window of the target app: only the process counts.
        assert!(press_takes_target(Some(42), 7, false));
        // Ibis in front, or its panel with the keyboard over the target app.
        assert!(!press_takes_target(Some(7), 7, false));
        assert!(!press_takes_target(Some(42), 7, true));
        assert!(!press_takes_target(None, 7, false));
    }
}
