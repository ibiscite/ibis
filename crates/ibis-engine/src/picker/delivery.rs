//! One plan for the footer and the held write, and one vocabulary for its outcome.
use super::{Bibliography, word};
use crate::citations::{SessionError, SessionId};
use crate::grants::Grants;
use crate::{Engine, settings};
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryIntent, DeliveryPlan, DeliveryReceipt, PickerDeliverRequest,
    PickerDeliverResult, PickerDeliveryReceiptRequest, PickerEditorDelivery, PickerFix,
};
use ibis_core::contract::{ClipboardContent, ErrorCode, ItemRef, Language};
use ibis_core::destination::{AppId, AppPaste, CopyReason, Decision, PastePermission, System, Target, decide, lookup};
use std::path::Path;

type Destination<'a> = Option<(&'a AppId, Option<&'a str>)>;

/// The target and native proofs for this opening. Policy is checked again
/// under both writer leases before an effect can paste.
pub(super) struct Context<'a> {
    pub system: System,
    pub destination: Destination<'a>,
    pub target_label: Option<&'a str>,
    pub refusal: Option<CopyReason>,
    pub shares_references: bool,
    pub language: Language,
    pub editor: Option<PickerEditorDelivery>,
    pub bibliography: Option<&'a Bibliography>,
}

#[cfg(test)]
impl Default for Context<'_> {
    fn default() -> Self {
        Self {
            system: crate::SYSTEM,
            destination: None,
            target_label: None,
            refusal: None,
            shares_references: false,
            language: Language::English,
            editor: None,
            bibliography: None,
        }
    }
}

pub(super) fn target_label(
    language: Language,
    system: System,
    app: Option<&AppId>,
    name: Option<&str>,
) -> Option<String> {
    name.filter(|name| !name.trim().is_empty() && !name.chars().any(char::is_control))
        .map(str::to_owned)
        .or_else(|| app.map(|app| lookup(app).map_or_else(|| app.normalized(), |known| known.name.to_owned())))
        .or_else(|| (system == System::Linux).then(|| word(language, "picker-native-linux-paste-destination", &[])))
}

fn policy(
    system: System,
    app: Option<&AppId>,
    enabled: bool,
    may_paste: bool,
    preference: impl FnOnce() -> Result<Option<AppPaste>, CopyReason>,
) -> Result<(), CopyReason> {
    if !enabled {
        return Err(CopyReason::PasteOff);
    }
    if !may_paste {
        return Err(CopyReason::UnsupportedSystem);
    }
    if system == System::Linux && app.is_none() {
        // On the GTK relay the desktop proves focus and permission without
        // supplying an app ID. Its paste choice is desktop-wide.
        return Ok(());
    }
    let Some(app) = app.filter(|app| app.system == system && app.system != System::Web) else {
        return Err(CopyReason::NoTarget);
    };
    match decide(
        &Target {
            system,
            app: Some(app.clone()),
            secure_field: false,
            elevated: false,
        },
        PastePermission {
            enabled,
            granted: true,
            app: preference()?,
        },
    ) {
        Decision::Paste => Ok(()),
        Decision::Copy(reason) => Err(reason),
    }
}

pub(super) fn opening_refusal(
    settings: &Path,
    system: System,
    destination: Destination<'_>,
    enabled: bool,
    may_paste: bool,
) -> Option<CopyReason> {
    policy(system, destination.map(|(app, _)| app), enabled, may_paste, || {
        let (app, identity) = destination.ok_or(CopyReason::NoTarget)?;
        Grants::beside(settings).paste_for(app, identity)
    })
    .err()
}

pub(super) fn plan(
    language: Language,
    system: System,
    target_label: Option<String>,
    reason: Option<CopyReason>,
    copy: bool,
    shares_references: bool,
) -> DeliveryPlan {
    let (action, title, short_title) = if copy || shares_references || reason.is_some() {
        (
            DeliveryAction::Copy,
            copy_title(language, shares_references),
            word(language, "key-copy", &[]),
        )
    } else {
        (
            DeliveryAction::Paste,
            target_label.as_deref().map_or_else(
                || word(language, "picker-native-paste-short", &[]),
                |app| word(language, "picker-bar-paste", &[("app", app)]),
            ),
            word(language, "picker-native-paste-short", &[]),
        )
    };
    let recovery = reason.map(|reason| {
        let code = crate::catalogue::id("", reason);
        delivery_words(
            language,
            system,
            target_label.as_deref(),
            "picker-paste-refusal",
            code.trim_start_matches('-'),
        )
    });
    DeliveryPlan {
        action,
        target_label,
        reason,
        recovery,
        title,
        short_title,
    }
}

pub(super) fn copy_title(language: Language, shares_references: bool) -> String {
    word(
        language,
        if shares_references {
            "picker-native-copy-references"
        } else {
            "picker-native-copy-citation"
        },
        &[],
    )
}

pub(super) fn editor_plan(language: Language) -> DeliveryPlan {
    DeliveryPlan {
        action: DeliveryAction::SendToEditor,
        target_label: None,
        reason: None,
        recovery: None,
        title: word(language, "picker-bar-send", &[]),
        short_title: word(language, "picker-delivery-editor", &[]),
    }
}

fn delivery_words(language: Language, system: System, app: Option<&str>, id: &str, reason: &str) -> String {
    let (named, app) = app
        .filter(|app| !app.trim().is_empty() && !app.chars().any(char::is_control))
        .map_or(("no", ""), |app| ("yes", app));
    let key = if system == System::Macos { "⌘V" } else { "Ctrl+V" };
    word(
        language,
        id,
        &[("app", app), ("key", key), ("named", named), ("reason", reason)],
    )
}

pub(super) fn permission_fix(system: System, reason: Option<CopyReason>) -> Option<PickerFix> {
    (system == System::Macos
        && matches!(
            reason,
            Some(CopyReason::NoPermission | CopyReason::AccessibilityRequired)
        ))
    .then_some(PickerFix::AllowPaste)
}

pub(super) fn receipt(system: System, request: PickerDeliveryReceiptRequest) -> DeliveryReceipt {
    let PickerDeliveryReceiptRequest {
        effect,
        target_label,
        attempted_paste,
        language,
    } = request;
    let target = target_label.as_deref();
    let mut fix = None;
    let mut counts_for_login = false;
    let text = match effect {
        DeliveryEffect::Copied { reason } => {
            if attempted_paste {
                fix = permission_fix(system, reason);
            } else {
                counts_for_login = matches!(
                    reason,
                    None | Some(CopyReason::PasteOff | CopyReason::NoTarget | CopyReason::CopyOnly)
                );
            }
            let code = reason.map_or_else(|| "explicit-copy".to_owned(), |reason| crate::catalogue::id("", reason));
            delivery_words(
                language,
                system,
                target,
                "picker-delivery-copied",
                code.trim_start_matches('-'),
            )
        }
        DeliveryEffect::PasteSent {} => {
            counts_for_login = true;
            delivery_words(language, system, target, "picker-delivery-paste-sent", "")
        }
        DeliveryEffect::Unknown { uncertainty } => {
            let code = crate::catalogue::id("", uncertainty);
            delivery_words(
                language,
                system,
                target,
                "picker-delivery-uncertain",
                code.trim_start_matches('-'),
            )
        }
        DeliveryEffect::WriteFailed {} => word(language, "picker-delivery-write-failed", &[]),
    };
    DeliveryReceipt {
        effect,
        text,
        fix,
        counts_for_login,
    }
}

/// The transport holds this turn through the acknowledgement. The leases
/// order format, library publication, and app policy with the native effect.
pub(super) fn deliver<T>(
    engine: &Engine,
    settings_path: &Path,
    request: PickerDeliverRequest,
    context: Context<'_>,
    format_is_current: impl FnOnce(Option<&settings::Settings>) -> bool,
    write: impl FnOnce(PickerDeliverResult) -> T,
) -> Result<(T, Vec<ItemRef>), SessionError> {
    let bibliography = if matches!(request.intent, DeliveryIntent::CopyBibliography {}) {
        Some(context.bibliography.ok_or(ErrorCode::BadInput)?)
    } else {
        None
    };
    let checked = engine
        .citations()
        .commit(SessionId::PICKER, &request.ticket, &request.content_hash)?;
    let items = checked.citation().items();
    settings::with_delivery_settings(settings_path, |saved| {
        if !format_is_current(saved) {
            return Err(SessionError::SnapshotChanged);
        }
        let _publication = engine.lock_picker_delivery(&items)?;
        let guard = checked.check(engine)?;
        let content = bibliography.map_or_else(
            || guard.content(),
            |entry| ClipboardContent {
                text: &entry.content.text,
                html: entry.html.as_deref(),
                rtf: entry.rtf.as_deref(),
            },
        );
        let enabled = saved.is_some_and(|settings| settings.portable.paste());
        let mut lease = None;
        let (copy, reason) = match request.intent {
            _ if context.editor.is_some() => (true, None),
            DeliveryIntent::Copy {} | DeliveryIntent::CopyBibliography {} => (true, None),
            DeliveryIntent::Return { .. } if context.shares_references => (true, None),
            DeliveryIntent::Return {
                shown,
                shown_reason,
                refusal,
            } if shown != DeliveryAction::Paste => (true, shown_reason.or(refusal).or(context.refusal)),
            DeliveryIntent::Return { refusal, .. } => {
                let reason = refusal
                    .or(context.refusal)
                    .or_else(|| {
                        policy(
                            context.system,
                            context.destination.map(|(app, _)| app),
                            enabled,
                            true,
                            || {
                                let (app, identity) = context.destination.ok_or(CopyReason::NoTarget)?;
                                let locked = Grants::beside(settings_path).paste_lease(app, identity)?;
                                Ok(lease.insert(locked).preference)
                            },
                        )
                        .err()
                    })
                    .or_else(|| {
                        // Claim before the grant leaves the engine. A repeat may
                        // copy the checked citation, but cannot send paste again.
                        (!crate::delivered::Deliveries::beside(settings_path)
                            .claim(&request.delivery)
                            .unwrap_or(false))
                        .then_some(CopyReason::PriorPaste)
                    });
                (false, reason)
            }
        };
        let plan = if context.editor.is_some() && !matches!(request.intent, DeliveryIntent::Copy {}) {
            editor_plan(context.language)
        } else {
            plan(
                context.language,
                context.system,
                context.target_label.map(str::to_owned),
                reason,
                copy,
                context.shares_references,
            )
        };
        let give_back = plan.action == DeliveryAction::Paste
            && context.system == System::Macos
            && saved.is_some_and(|settings| settings.portable.give_back_clipboard());
        // A paste into Word carries the citation for a live field, unless the
        // person turned editable Word citations off.
        let word_fields = saved.is_none_or(|settings| settings.portable.word_fields());
        let word = context
            .destination
            .filter(|(app, _)| {
                plan.action == DeliveryAction::Paste && word_fields && ibis_core::destination::takes_word_fields(app)
            })
            .and_then(|_| checked.citation().word_citation());
        let result = write(PickerDeliverResult {
            text: content.text.to_owned(),
            html: content.html.map(str::to_owned),
            rtf: content.rtf.map(str::to_owned),
            plan,
            give_back,
            editor: context.editor,
            word,
        });
        drop(guard);
        engine.citations().invalidate(SessionId::PICKER);
        Ok((result, items))
    })
    .map_err(|_| SessionError::from(ErrorCode::SourceUnavailable))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picker::tests;

    fn return_to(shown: DeliveryAction) -> DeliveryIntent {
        DeliveryIntent::Return {
            shown,
            shown_reason: None,
            refusal: None,
        }
    }

    #[test]
    fn delivery_uses_the_destination_platform() {
        use serde_json::json;

        for (system, id, expected_paste) in [
            (System::Macos, "com.apple.TextEdit", true),
            (System::Windows, "winword.exe", true),
            (System::Windows, "cmd.exe", false),
            (System::Linux, "org.example.InventedEditor", false),
            (System::Web, "docs.google.com", false),
        ] {
            let (dir, engine) = tests::two_books();
            let settings_path = dir.path().join("settings.json");
            std::fs::write(&settings_path, r#"{"paste":true}"#).unwrap();
            let app = AppId { system, id: id.into() };
            let mut session = tests::session(&engine, "apa");
            let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
                .screen
                .preview
                .unwrap();
            let request = PickerDeliverRequest {
                ticket: preview.ticket,
                content_hash: preview.content_hash,
                intent: return_to(DeliveryAction::Paste),
                delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
            };
            let (grant, _) = deliver(
                &engine,
                &settings_path,
                request,
                Context {
                    system,
                    destination: Some((&app, None)),
                    ..Context::default()
                },
                |_| true,
                |grant| grant,
            )
            .unwrap();
            assert_eq!(grant.text, "(Vale, 2024)");
            assert_eq!(
                grant.plan.action == DeliveryAction::Paste,
                expected_paste,
                "{system:?}: {id}"
            );
        }
    }

    #[test]
    fn a_paste_into_word_carries_the_citation_for_a_live_field() {
        use serde_json::json;

        for (system, id, paste, fields, live) in [
            (System::Macos, "com.microsoft.Word", true, None, true),
            (System::Windows, "WINWORD.EXE", true, None, true),
            (System::Windows, "WINWORD.EXE", true, Some(false), false),
            (System::Macos, "com.microsoft.Word", false, None, false),
            (System::Macos, "com.apple.TextEdit", true, None, false),
        ] {
            let (dir, engine) = tests::two_books();
            let settings_path = dir.path().join("settings.json");
            std::fs::write(
                &settings_path,
                json!({ "paste": true, "word_fields": fields }).to_string(),
            )
            .unwrap();
            let app = AppId { system, id: id.into() };
            let mut session = tests::session(&engine, "apa");
            let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
                .screen
                .preview
                .unwrap();
            let request = PickerDeliverRequest {
                ticket: preview.ticket,
                content_hash: preview.content_hash,
                intent: if paste {
                    return_to(DeliveryAction::Paste)
                } else {
                    DeliveryIntent::Copy {}
                },
                delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
            };
            let (grant, _) = deliver(
                &engine,
                &settings_path,
                request,
                Context {
                    system,
                    destination: Some((&app, None)),
                    ..Context::default()
                },
                |_| true,
                |grant| grant,
            )
            .unwrap();
            assert_eq!(
                grant.word.is_some(),
                live,
                "{system:?}: {id}, paste {paste}, fields {fields:?}"
            );
            if let Some(word) = grant.word {
                assert_eq!(word.style, "apa");
                assert_eq!(word.references.len(), 1);
                assert!(!word.references[0].suppress_author);
            }
        }
    }

    #[test]
    fn only_a_granted_paste_with_the_setting_on_gives_the_clipboard_back() {
        use serde_json::json;

        for (setting, paste, expected) in [
            (None, true, false),
            (Some(true), true, true),
            (Some(true), false, false),
            (Some(false), true, false),
        ] {
            let (dir, engine) = tests::two_books();
            let settings_path = dir.path().join("settings.json");
            std::fs::write(
                &settings_path,
                json!({ "paste": true, "give_back_clipboard": setting }).to_string(),
            )
            .unwrap();
            let app = AppId {
                system: System::Macos,
                id: "com.apple.TextEdit".into(),
            };
            let mut session = tests::session(&engine, "apa");
            let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
                .screen
                .preview
                .unwrap();
            let request = PickerDeliverRequest {
                ticket: preview.ticket,
                content_hash: preview.content_hash,
                intent: if paste {
                    return_to(DeliveryAction::Paste)
                } else {
                    DeliveryIntent::Copy {}
                },
                delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
            };
            let (grant, _) = deliver(
                &engine,
                &settings_path,
                request,
                Context {
                    system: app.system,
                    destination: Some((&app, None)),
                    ..Context::default()
                },
                |_| true,
                |grant| grant,
            )
            .unwrap();
            assert_eq!(grant.plan.action == DeliveryAction::Paste, paste, "{setting:?}");
            assert_eq!(grant.give_back, expected, "{setting:?}, paste {paste}");
        }
    }

    #[test]
    fn linux_desktop_delivery_requires_opt_in_and_claims_the_delivery_once() {
        use serde_json::json;

        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        let deliver_linux = || {
            let mut session = tests::session(&engine, "apa");
            let preview = tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}))
                .screen
                .preview
                .unwrap();
            deliver(
                &engine,
                &settings_path,
                PickerDeliverRequest {
                    ticket: preview.ticket,
                    content_hash: preview.content_hash,
                    intent: return_to(DeliveryAction::Paste),
                    delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
                },
                Context {
                    system: System::Linux,
                    ..Context::default()
                },
                |_| true,
                |grant| grant,
            )
            .unwrap()
            .0
        };
        std::fs::write(&settings_path, r#"{"paste":false}"#).unwrap();
        assert_eq!(deliver_linux().plan.reason, Some(CopyReason::PasteOff));
        std::fs::write(&settings_path, r#"{"paste":true,"give_back_clipboard":true}"#).unwrap();
        let grant = deliver_linux();
        assert!(grant.plan.action == DeliveryAction::Paste);
        assert!(!grant.give_back);
        assert_eq!(deliver_linux().plan.reason, Some(CopyReason::PriorPaste));
    }
}
