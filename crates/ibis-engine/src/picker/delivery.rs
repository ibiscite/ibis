//! Plans before Return and receipts after the platform has run the effect.
use super::word;
use ibis_core::contract::Language;
use ibis_core::contract::picker::{DeliveryAction, DeliveryEffect, DeliveryPlan, DeliveryReceipt, PickerFix};
use ibis_core::destination::{AppId, CopyReason, Decision, PastePermission, System, Target, decide};

/// Static app policy also applies when the platform can send keys.
pub(super) fn app_refusal(app: AppId) -> Option<CopyReason> {
    match decide(
        &Target {
            system: app.system,
            app: Some(app),
            secure_field: false,
            elevated: false,
        },
        PastePermission {
            enabled: true,
            granted: true,
            copy_only: false,
        },
    ) {
        Decision::Paste => None,
        Decision::Copy(reason) => Some(reason),
    }
}

pub(super) fn plan(
    language: Language,
    target_label: Option<&str>,
    paste: bool,
    reason: Option<CopyReason>,
) -> DeliveryPlan {
    let action = if paste {
        DeliveryAction::Paste
    } else {
        DeliveryAction::Copy
    };
    let title = match (action, target_label) {
        (DeliveryAction::Paste, Some(app)) => word(language, "picker-bar-paste", &[("app", app)]),
        (DeliveryAction::Paste, None) => word(language, "picker-native-paste-citation", &[]),
        (DeliveryAction::Copy, _) => word(language, "picker-native-copy-citation", &[]),
    };
    let short_title = word(
        language,
        if paste { "picker-native-paste-short" } else { "key-copy" },
        &[],
    );
    DeliveryPlan {
        action,
        target_label: target_label.map(str::to_owned),
        reason,
        recovery: reason.map(|reason| recovery(language, crate::SYSTEM, target_label, reason)),
        title,
        short_title,
    }
}

fn words(language: Language, system: System, app: Option<&str>, id: &str, extra: (&str, &str)) -> String {
    let (named, app) = app
        .filter(|app| !app.trim().is_empty())
        .map_or(("no", ""), |app| ("yes", app));
    let key = if system == System::Macos { "⌘V" } else { "Ctrl+V" };
    word(language, id, &[("app", app), ("key", key), ("named", named), extra])
}

pub(super) fn recovery(language: Language, system: System, app: Option<&str>, reason: CopyReason) -> String {
    words(
        language,
        system,
        app,
        "picker-native-paste-recovery",
        ("reason", &code(reason)),
    )
}

pub(super) fn receipt(
    language: Language,
    system: System,
    app: Option<&str>,
    effect: DeliveryEffect,
) -> DeliveryReceipt {
    let text = match effect {
        DeliveryEffect::Copied { reason: Some(reason) } => {
            words(language, system, app, "copied-notice-reason", ("reason", &code(reason)))
        }
        DeliveryEffect::Copied { reason: None } => words(language, system, app, super::words::COPIED, ("reason", "")),
        DeliveryEffect::PasteSent {} => app.filter(|app| !app.trim().is_empty()).map_or_else(
            || word(language, "copied-notice-paste-sent", &[]),
            |app| word(language, "copied-notice-paste-sent-into", &[("app", app)]),
        ),
        DeliveryEffect::Unknown { uncertainty } => words(
            language,
            system,
            app,
            "copied-notice-unknown",
            ("uncertainty", &code(uncertainty)),
        ),
    };
    let counts_for_login = matches!(
        effect,
        DeliveryEffect::PasteSent {}
            | DeliveryEffect::Copied {
                reason: None | Some(CopyReason::PasteOff | CopyReason::NoTarget | CopyReason::CopyOnly)
            }
    );
    DeliveryReceipt {
        effect,
        text,
        fix: None,
        counts_for_login,
    }
}

/// After a native grant, a permission refusal can bring up the system guide.
pub(super) fn native_receipt(language: Language, app: Option<&str>, effect: DeliveryEffect) -> DeliveryReceipt {
    let mut receipt = receipt(language, crate::SYSTEM, app, effect);
    if let DeliveryEffect::Copied { reason } = effect {
        receipt.counts_for_login = false;
        if matches!(
            reason,
            Some(CopyReason::AccessibilityRequired | CopyReason::NoPermission)
        ) {
            receipt.fix = Some(PickerFix::AllowPaste);
        }
    }
    receipt
}

fn code(reason: impl serde::Serialize) -> String {
    crate::catalogue::id("", reason).trim_start_matches('-').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::picker::PasteUncertainty;

    #[test]
    fn every_copy_reason_has_its_own_words() {
        let schema = schemars::schema_for!(CopyReason);
        let schema = serde_json::to_value(schema).unwrap();
        let mut seen = std::collections::HashSet::new();
        for reason in schema["oneOf"].as_array().unwrap().iter().flat_map(|variant| {
            variant["enum"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(variant.get("const"))
        }) {
            let reason = serde_json::from_value(reason.clone()).unwrap();
            let effect = DeliveryEffect::Copied { reason: Some(reason) };
            let text = receipt(Language::English, System::Macos, Some("Word"), effect).text;
            assert!(text.starts_with("Copied. "), "{text}");
            assert!(text.contains("⌘V"), "{text}");
            assert!(seen.insert(text.clone()), "{reason:?}: {text}");
        }
        let elevated = DeliveryEffect::Copied {
            reason: Some(CopyReason::ElevatedApp),
        };
        assert_eq!(
            receipt(Language::English, System::Windows, Some("Word"), elevated).text,
            "Copied. Word runs as administrator; press Ctrl+V there."
        );
        assert_eq!(
            receipt(Language::English, System::Macos, Some("Word"), elevated).text,
            "Copied. Word runs as administrator; press ⌘V there."
        );
        assert_eq!(
            receipt(Language::English, System::Windows, None, elevated).text,
            "Copied. The app runs as administrator. Press Ctrl+V to paste."
        );
    }

    #[test]
    fn receipt_says_what_the_system_can_prove() {
        assert_eq!(
            receipt(
                Language::English,
                System::Windows,
                Some("Word"),
                DeliveryEffect::PasteSent {}
            )
            .text,
            "Paste sent to Word."
        );
        let effect = DeliveryEffect::Unknown {
            uncertainty: PasteUncertainty::KeyReleaseFailed,
        };
        assert_eq!(
            receipt(Language::English, System::Windows, Some("Word"), effect).text,
            "Ibis couldn’t release the paste keys. Press and release Ctrl and V. Check Word. Press Ctrl+V there only if the citation is missing."
        );
    }
}
