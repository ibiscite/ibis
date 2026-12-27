//! AXUIElement.h: since 27.3 an unscoped yes can refer to a different app.
//! Keep the destination options with the window, never the answer.

use std::ffi::{CStr, c_char, c_void};

use ibis_core::destination::CopyReason;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType};

// SAFETY: AXUIElement.h declares Boolean as u8 and uses opaque CF pointers.
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: *const CFString;
}

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
}

#[derive(Clone, Copy)]
enum Scope<'a> {
    Legacy,
    Targeted { key: &'a CFString, all: &'a CFString },
    Unavailable,
}

fn scope() -> Scope<'static> {
    if !objc2::available!(macos = 27.3) {
        return Scope::Legacy;
    }
    // Do not link these 27.3 data symbols into binaries that must launch on
    // older systems. dlfcn.h defines RTLD_DEFAULT as (void *) -2.
    let symbol = |name: &'static CStr| {
        // SAFETY: Both names below are process-lifetime CFStringRef const
        // exports of the linked framework. dlsym returns the variable's address.
        unsafe {
            let address = dlsym((-2isize) as *mut c_void, name.as_ptr());
            (*address.cast::<*const CFString>().as_ref()?).as_ref()
        }
    };
    match (
        symbol(c"kAXTrustedCheckOptionTargetBundleIdentifier"),
        symbol(c"kAXTrustedCheckTargetAllApplications"),
    ) {
        (Some(key), Some(all)) => Scope::Targeted { key, all },
        _ => Scope::Unavailable,
    }
}

thread_local! { static SCOPE: Scope<'static> = scope(); }

type Options = CFDictionary<CFString, CFType>;

#[derive(Clone)]
pub(super) enum Check {
    Legacy,
    WithOptions(CFRetained<Options>),
}

impl Scope<'_> {
    fn destination(self, bundle: Option<&str>) -> Result<Check, CopyReason> {
        match self {
            Self::Legacy => Ok(Check::Legacy),
            Self::Unavailable => Err(CopyReason::PasteUnavailable),
            Self::Targeted { key, all } => {
                let id = bundle
                    .filter(|id| !id.is_empty() && !id.chars().any(|c| c.is_whitespace() || c.is_control()))
                    .ok_or(CopyReason::PasteUnavailable)?;
                let id = CFString::from_str(id);
                if &*id == all {
                    return Err(CopyReason::PasteUnavailable);
                }
                Ok(Check::WithOptions(Options::from_slices(&[key], &[&id])))
            }
        }
    }

    fn all_apps(self, prompt: Option<&CFString>) -> Result<Check, CopyReason> {
        let options = match (self, prompt) {
            (Self::Unavailable, _) => return Err(CopyReason::PasteUnavailable),
            (Self::Legacy, None) => return Ok(Check::Legacy),
            (Self::Legacy, Some(key)) => Options::from_slices(&[key], &[CFBoolean::new(true)]),
            (Self::Targeted { key, all }, None) => Options::from_slices(&[key], &[all]),
            (Self::Targeted { key, all }, Some(prompt)) => {
                Options::from_slices(&[key, prompt], &[all, CFBoolean::new(true)])
            }
        };
        Ok(Check::WithOptions(options))
    }
}

impl Check {
    pub(super) fn destination(bundle: Option<&str>) -> Result<Self, CopyReason> {
        SCOPE.with(|scope| scope.destination(bundle))
    }

    pub(super) fn granted(&self) -> bool {
        // SAFETY: The retained, typed dictionary lives through this call.
        unsafe {
            match self {
                Self::Legacy => AXIsProcessTrusted() != 0,
                Self::WithOptions(options) => {
                    AXIsProcessTrustedWithOptions(CFRetained::as_ptr(options).as_ptr().cast()) != 0
                }
            }
        }
    }
}

/// Only for comparing grants across updates and displaying access. Never
/// authorizes a specific window or substitutes for a full-access check.
pub(in crate::paste::macos) fn any_access() -> bool {
    Check::Legacy.granted()
}

pub(in crate::paste::macos) fn trusted() -> bool {
    SCOPE
        .with(|scope| scope.all_apps(None))
        .is_ok_and(|check| check.granted())
}

/// Only the explicit access request may include the prompt key.
pub(in crate::paste::macos) fn request_trust() {
    // SAFETY: SDK-exported, process-lifetime CFString key.
    let Some(prompt) = (unsafe { kAXTrustedCheckOptionPrompt.as_ref() }) else {
        return;
    };
    if let Ok(request) = SCOPE.with(|scope| scope.all_apps(Some(prompt))) {
        request.granted();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_checks_are_passive_and_separate_from_the_full_access_offer() -> Result<(), CopyReason> {
        let key = CFString::from_static_str("Target");
        let all = CFString::from_static_str("All");
        let prompt = CFString::from_static_str("Prompt");
        let scope = Scope::Targeted { key: &key, all: &all };
        let editor = CFString::from_static_str("org.example.Editor");
        let allows_editor = |check: Check| {
            matches!(check, Check::WithOptions(options)
            if options.len() == 1 && options.contains_key(&key) && options.contains_value(&editor))
        };
        assert!(allows_editor(scope.destination(Some("org.example.Editor"))?));
        assert!(!allows_editor(scope.destination(Some("org.example.Other"))?));
        assert!(matches!(scope.all_apps(None)?, Check::WithOptions(options)
            if options.len() == 1 && options.contains_key(&key) && options.contains_value(&all)));
        let expected: &CFType = &all;
        let yes: &CFType = CFBoolean::new(true);
        assert!(matches!(scope.all_apps(Some(&prompt))?, Check::WithOptions(options)
            if options.len() == 2 && options.get(&key).as_deref() == Some(expected)
                && options.get(&prompt).as_deref() == Some(yes)));
        Ok(())
    }

    #[test]
    fn a_target_can_refuse_an_optional_read_even_after_preflight() -> Result<(), CopyReason> {
        let key = CFString::from_static_str("Target");
        let all = CFString::from_static_str("All");
        let scope = Scope::Targeted { key: &key, all: &all };
        let provider = super::super::Native::new(scope.destination(Some("org.example.Editor"))?, None);
        assert!(!provider.check_denial(-25205)); // Unsupported attribute.
        assert!(provider.check_denial(-25211)); // kAXErrorAPIDisabled.
        assert!(provider.denied.get());
        Ok(())
    }

    #[test]
    fn only_older_systems_can_fall_back_to_unscoped_access() {
        let key = CFString::from_static_str("Target");
        let all = CFString::from_static_str("All");
        let scope = Scope::Targeted { key: &key, all: &all };
        for id in [None, Some(""), Some(" "), Some("org.example.\0Editor"), Some("All")] {
            assert!(matches!(scope.destination(id), Err(CopyReason::PasteUnavailable)));
        }
        assert!(matches!(
            Scope::Unavailable.destination(Some("org.example.Editor")),
            Err(CopyReason::PasteUnavailable)
        ));
        assert!(Scope::Unavailable.all_apps(None).is_err());
        assert!(Scope::Unavailable.all_apps(Some(&key)).is_err());
        assert!(matches!(Scope::Legacy.destination(None), Ok(Check::Legacy)));
        assert!(matches!(Scope::Legacy.all_apps(None), Ok(Check::Legacy)));
    }
}
