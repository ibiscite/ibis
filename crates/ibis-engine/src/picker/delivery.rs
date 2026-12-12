//! One plan for the footer and the held write, and one vocabulary for its outcome.
use super::Bibliography;
use crate::citations::{SessionError, SessionId};
use crate::grants::Grants;
use crate::{Engine, settings};
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryIntent, DeliveryPlan, DeliveryReceipt, PickerDeliverRequest,
    PickerDeliverResult, PickerDeliveryReceiptRequest, PickerEditorDelivery, PickerFix,
};
use ibis_core::contract::{ClipboardContent, ErrorCode, ItemRef, Language};
use ibis_core::destination::{
    AppId, AppPaste, CopyReason, Decision, PastePermission, System, Target, decide, lookup, paste_hazard,
};
use std::io;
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
    pub project: Option<&'a str>,
    pub bound_word_document: bool,
    pub word_pane: bool,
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
            project: None,
            bound_word_document: false,
            word_pane: false,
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
        .or_else(|| {
            (system == System::Linux)
                .then(|| crate::catalogue::say(language, "picker-native-linux-paste-destination", &[]))
        })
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
    if system == System::Linux {
        // On the GTK relay the desktop proves focus and permission, and its
        // paste choice is desktop-wide. A terminal or remote screen in front
        // still only gets a copy: Ctrl+V would run as typed input there.
        return match app.filter(|app| app.system == System::Linux).and_then(paste_hazard) {
            Some(reason) => Err(reason),
            None => Ok(()),
        };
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
            crate::catalogue::say(language, "key-copy", &[]),
        )
    } else {
        (
            DeliveryAction::Paste,
            target_label.as_deref().map_or_else(
                || crate::catalogue::say(language, "picker-native-paste-short", &[]),
                |app| crate::catalogue::say(language, "picker-bar-paste", &[("app", app)]),
            ),
            crate::catalogue::say(language, "picker-native-paste-short", &[]),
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
    crate::catalogue::say(
        language,
        if shares_references {
            "picker-native-copy-references"
        } else {
            "picker-native-copy-citation"
        },
        &[],
    )
}

pub(super) fn label_word_field(plan: &mut DeliveryPlan, language: Language) {
    let title = crate::catalogue::say(language, "picker-word-insert-editable", &[]);
    plan.title = title.clone();
    plan.short_title = title;
}

/// Each item's citation key, in citation order; `None` when one has none.
fn citation_keys(engine: &Engine, items: &[ItemRef]) -> Option<Vec<String>> {
    let snapshot = engine.snapshot().ok()?;
    items
        .iter()
        .map(|item| match &snapshot.get(item)?.object {
            ibis_core::contract::LibraryObject::Record(record) => {
                record.citation_key().ok().flatten().map(str::to_owned)
            }
            _ => None,
        })
        .collect()
}

pub(super) fn can_write_word(app: &AppId, bound_word_document: bool) -> bool {
    ibis_core::destination::takes_word_fields(app) && (app.system != System::Macos || bound_word_document)
}

pub(super) fn editor_plan(language: Language) -> DeliveryPlan {
    DeliveryPlan {
        action: DeliveryAction::SendToEditor,
        target_label: None,
        reason: None,
        recovery: None,
        title: crate::catalogue::say(language, "picker-bar-send", &[]),
        short_title: crate::catalogue::say(language, "picker-delivery-editor", &[]),
    }
}

fn delivery_words(language: Language, system: System, app: Option<&str>, id: &str, reason: &str) -> String {
    let (named, app) = app
        .filter(|app| !app.trim().is_empty() && !app.chars().any(char::is_control))
        .map_or(("no", ""), |app| ("yes", app));
    let key = if system == System::Macos { "⌘V" } else { "Ctrl+V" };
    crate::catalogue::say(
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
        word_fallback,
        word_automation_denied,
    } = request;
    let target = target_label.as_deref();
    let mut fix = None;
    let mut counts_for_login = false;
    let mut text = match effect {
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
        DeliveryEffect::WriteFailed {} => crate::catalogue::say(language, "picker-delivery-write-failed", &[]),
    };
    if word_fallback
        && word_automation_denied
        && system == System::Macos
        && !matches!(effect, DeliveryEffect::WriteFailed {})
    {
        // macOS keeps Ibis from controlling Word until the person allows it.
        fix = Some(PickerFix::AllowAutomation);
        text = crate::catalogue::say(language, "picker-word-automation-denied", &[]);
    } else if word_fallback {
        text = crate::catalogue::say(
            language,
            match effect {
                DeliveryEffect::PasteSent {} => "picker-word-pasted-text",
                DeliveryEffect::Copied { .. } => "picker-word-copied-text",
                DeliveryEffect::Unknown { .. } => "picker-word-paste-uncertain",
                DeliveryEffect::WriteFailed {} => "picker-word-insert-failed",
            },
            &[],
        );
    }
    DeliveryReceipt {
        effect,
        text,
        fix,
        counts_for_login,
    }
}

/// The transport holds this turn through the acknowledgement. The leases
/// order format, library publication, and app policy with the native effect.
pub(super) fn deliver(
    engine: &Engine,
    settings_path: &Path,
    request: PickerDeliverRequest,
    context: Context<'_>,
    format_is_current: impl FnOnce(Option<&settings::Settings>) -> bool,
    write: impl FnOnce(PickerDeliverResult) -> io::Result<bool>,
) -> Result<(io::Result<bool>, Vec<ItemRef>), SessionError> {
    let bibliography = if request.intent.bibliography() {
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
        let writing = context
            .project
            .and_then(|name| saved.and_then(|saved| settings::writings::find(saved, name).ok()));
        if checked.citation().uses_citation_keys()
            && let Some(path) = writing.and_then(|project| project.bibliography.as_deref())
        {
            let read = crate::ProjectRead::read(path, None);
            if !checked.citation().project_evidence(&read, |_, _| {}).can_copy() {
                return Err(ibis_core::contract::EngineError::citation(
                    ibis_core::contract::CitationError::ConflictingKey,
                )
                .into());
            }
        }
        let _publication = engine.lock_picker_delivery(&items)?;
        let guard = checked.check(engine)?;
        let content = bibliography.map_or_else(
            || guard.content(),
            |entry| ClipboardContent::new(&entry.content.text, entry.html.as_deref(), entry.rtf.as_deref()),
        );
        let enabled = saved.is_some_and(|settings| settings.portable.paste());
        let mut lease = None;
        let (copy, reason) = match request.intent {
            _ if context.editor.is_some() || context.word_pane => (true, None),
            DeliveryIntent::Copy {} | DeliveryIntent::CopyBibliography {} => (true, None),
            _ if context.shares_references => (true, None),
            DeliveryIntent::Return {
                shown,
                shown_reason,
                refusal,
            }
            | DeliveryIntent::ReturnBibliography {
                shown,
                shown_reason,
                refusal,
            } if shown != DeliveryAction::Paste => {
                // Return honours Copy as shown, but the saved preference decides
                // whether the old Paste Off reason still describes that choice.
                let reason = [shown_reason, refusal, context.refusal]
                    .into_iter()
                    .flatten()
                    .find(|reason| !enabled || *reason != CopyReason::PasteOff);
                (true, reason)
            }
            DeliveryIntent::Return { refusal, .. } | DeliveryIntent::ReturnBibliography { refusal, .. } => {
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
        let mut plan = if context.editor.is_some() && !matches!(request.intent, DeliveryIntent::Copy {}) {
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
        // LyX makes a real citation from its server pipe; when that is on,
        // the keys go there and the text is only copied.
        if plan.action == DeliveryAction::Paste
            && bibliography.is_none()
            && let Some((app, _)) = context
                .destination
                .filter(|(app, _)| ibis_core::destination::is_lyx(app))
            && let Some(keys) = citation_keys(engine, &items)
            && crate::lyx::cite(&keys, &app.id)
        {
            plan = self::plan(
                context.language,
                context.system,
                context.target_label.map(str::to_owned),
                Some(CopyReason::SentToApp),
                true,
                false,
            );
        }
        // A Writer window with the Ibis add-on takes a live citation, sent
        // through LibreOffice; the text is only copied.
        let word_fields = saved.is_none_or(|settings| settings.portable.word_fields());
        if plan.action == DeliveryAction::Paste
            && bibliography.is_none()
            && word_fields
            && context
                .destination
                .is_some_and(|(app, _)| ibis_core::destination::is_libreoffice(app))
            && let Some(citation) = checked.citation().word_citation()
            && crate::libreoffice::cite(&citation)
        {
            plan = self::plan(
                context.language,
                context.system,
                context.target_label.map(str::to_owned),
                Some(CopyReason::SentToApp),
                true,
                false,
            );
        }
        let give_back = plan.action == DeliveryAction::Paste
            && context.system == System::Macos
            && saved.is_some_and(|settings| settings.portable.give_back_clipboard());
        // A paste into Word, or the Office pane's own write, carries the
        // citation for a live field, unless the person turned editable Word
        // citations off.
        let into_word = context.word_pane
            || (plan.action == DeliveryAction::Paste
                && context
                    .destination
                    .is_some_and(|(app, _)| can_write_word(app, context.bound_word_document)));
        let word = (bibliography.is_none() && word_fields && into_word)
            .then(|| checked.citation().word_citation())
            .flatten();
        if word.is_some() {
            label_word_field(&mut plan, context.language);
        }
        let plain_bibliography = (bibliography.is_some()
            || checked.citation().request_form() == ibis_core::contract::CitationForm::BibliographyOnly)
            && saved.is_some_and(|saved| {
                saved.portable.bibliography_format() == ibis_core::contract::settings::BibliographyFormat::PlainText
            });
        let mut project_append = None;
        let mut project_notice = None;
        let cancel = crate::Cancellation::default();
        if bibliography.is_none()
            && let Some(writing) = writing
        {
            match engine.append_writing_prepared(writing, checked.citation(), &cancel) {
                Some(crate::ProjectMutation::Appended { undo, .. }) => {
                    project_append = Some(crate::write::project::undo_notice(
                        writing.name.clone(),
                        undo,
                        context.language,
                    ));
                }
                Some(crate::ProjectMutation::Refused { problem }) => {
                    project_notice = Some(crate::catalogue::message_in(
                        context.language,
                        &problem.info.message,
                        crate::catalogue::Audience::App,
                    ));
                }
                _ => {}
            }
        }
        let undo = project_append.as_ref().map(|notice| notice.token.clone());
        let result = write(PickerDeliverResult {
            text: content.text.to_owned(),
            html: content.html.filter(|_| !plain_bibliography).map(str::to_owned),
            rtf: content.rtf.filter(|_| !plain_bibliography).map(str::to_owned),
            plan,
            give_back,
            editor: context.editor,
            word,
            project_append,
            project_notice,
        });
        drop(guard);
        // A missing acknowledgement is ambiguous. Roll back only a declined
        // native effect, and only while this exact append is still current.
        if matches!(result, Ok(false))
            && let Some(token) = undo
            && let Some(path) = writing.and_then(|project| project.bibliography.as_deref())
            && let Ok(store) = engine.project_store()
        {
            let _ = crate::write::bib::undo(&store, path, &token, &cancel);
        }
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
            (System::Linux, "org.example.InventedEditor", true),
            // Ctrl+V in a Linux terminal runs as typed input: copy only.
            (System::Linux, "ptyxis", false),
            (System::Linux, "gnome-terminal-server", false),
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
            let mut received = None;
            deliver(
                &engine,
                &settings_path,
                request,
                Context {
                    system,
                    destination: Some((&app, None)),
                    ..Context::default()
                },
                |_| true,
                |grant| {
                    received = Some(grant);
                    Ok(true)
                },
            )
            .unwrap()
            .0
            .unwrap();
            let grant = received.unwrap();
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

        for (system, id, paste, fields, bound_word_document, live) in [
            (System::Macos, "com.microsoft.Word", true, None, false, false),
            (System::Macos, "com.microsoft.Word", true, None, true, true),
            (System::Windows, "WINWORD.EXE", true, None, false, true),
            (System::Windows, "WINWORD.EXE", true, Some(false), false, false),
            (System::Macos, "com.microsoft.Word", false, None, true, false),
            (System::Macos, "com.apple.TextEdit", true, None, true, false),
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
            let mut received = None;
            deliver(
                &engine,
                &settings_path,
                request,
                Context {
                    system,
                    destination: Some((&app, None)),
                    bound_word_document,
                    ..Context::default()
                },
                |_| true,
                |grant| {
                    received = Some(grant);
                    Ok(true)
                },
            )
            .unwrap()
            .0
            .unwrap();
            let grant = received.unwrap();
            assert_eq!(
                grant.word.is_some(),
                live,
                "{system:?}: {id}, paste {paste}, fields {fields:?}, bound {bound_word_document}"
            );
            assert_eq!(grant.plan.title == "Insert Editable Citation", live);
            if let Some(word) = grant.word {
                assert_eq!(word.style, "apa");
                assert_eq!(word.references.len(), 1);
                assert!(!word.references[0].suppress_author);
            }
        }
    }

    #[test]
    fn a_granted_paste_gives_the_clipboard_back_unless_turned_off() {
        use serde_json::json;

        for (setting, paste, expected) in [
            (None, true, true),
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
            let mut received = None;
            deliver(
                &engine,
                &settings_path,
                request,
                Context {
                    system: app.system,
                    destination: Some((&app, None)),
                    ..Context::default()
                },
                |_| true,
                |grant| {
                    received = Some(grant);
                    Ok(true)
                },
            )
            .unwrap()
            .0
            .unwrap();
            let grant = received.unwrap();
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
            let mut received = None;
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
                |grant| {
                    received = Some(grant);
                    Ok(true)
                },
            )
            .unwrap()
            .0
            .unwrap();
            received.unwrap()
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
