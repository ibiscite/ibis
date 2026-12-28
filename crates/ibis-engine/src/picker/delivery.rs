//! One plan for the footer and the held write, and one vocabulary for its outcome.
use super::{Bibliography, WriterBinding};
use crate::citations::{SessionError, SessionId};
use crate::grants::Grants;
use crate::{Engine, settings};
use ibis_core::contract::picker::{
    DeliveryAck, DeliveryAction, DeliveryEffect, DeliveryIntent, DeliveryPlan, DeliveryReceipt, DestinationSend,
    PasteUncertainty, PickerDeliverRequest, PickerDeliverResult, PickerDeliveryReceiptRequest, PickerEditorDelivery,
    PickerFix, PickerOver, PickerWordReference, WordInsertion, WordRefusal,
};
use ibis_core::contract::write::{WriteLookup, WriteResolution, WriteTarget};
use ibis_core::contract::{ClipboardContent, EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, Language};
use ibis_core::destination::{
    AppId, AppPaste, CitationHost, CopyReason, Decision, PASTE_DEADLINE_MS, PastePermission, System, Target,
    citation_host, decide, finds_in_app, lookup, paste_hazard, takes_word_fields,
};
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};

/// Makes the document's citation of the references as a new one would hold them.
type Corrects<'a> = &'a dyn Fn(Vec<PickerWordReference>) -> Option<crate::Corrected>;
type Destination<'a> = Option<(&'a AppId, Option<&'a str>)>;

/// The target and native proofs for this opening. Policy is checked again
/// under both writer leases before an effect can paste.
pub(super) struct Context<'a> {
    /// Plain text approved on the matching picker screen. Never a field or a project entry.
    pub placeholder: Option<&'a str>,
    pub additions: &'a crate::additions::Additions,
    pub session: Option<&'a str>,
    /// The collected citation, if this delivers one that is kept for a restart.
    pub draft: Option<Fingerprint>,
    pub until: Instant,
    #[cfg(test)]
    pub now: &'a dyn Fn() -> Instant,
    pub system: System,
    pub destination: Destination<'a>,
    pub target_label: Option<&'a str>,
    pub refusal: Option<CopyReason>,
    /// The button said Word or Writer would get an editable citation.
    pub promised_editable: bool,
    pub writer_binding: &'a WriterBinding,
    /// The document's own citation this changes. It goes there and nowhere else.
    pub corrected: Option<Corrects<'a>>,
    /// The text of the app in front that a paste replaces.
    pub over: Option<&'a PickerOver>,
    /// When Return was pressed, if the engine saw it.
    pub entered: Option<Instant>,
    pub shares_references: bool,
    pub language: Language,
    pub editor: Option<PickerEditorDelivery>,
    /// The editor is a Google document: it gets a live citation or nothing.
    pub for_docs: bool,
    pub bibliography: Option<&'a Bibliography>,
    pub project: Option<&'a str>,
    pub word_pane: bool,
    pub keep_open: bool,
}

#[cfg(test)]
static NO_ADDITIONS: std::sync::LazyLock<crate::additions::Additions> =
    std::sync::LazyLock::new(|| crate::additions::Additions::new("".into()));

#[cfg(test)]
impl Default for Context<'_> {
    fn default() -> Self {
        Self {
            placeholder: None,
            additions: &NO_ADDITIONS,
            session: None,
            draft: None,
            until: Instant::now() + crate::Deadline::Delivery.duration(),
            now: &Instant::now,
            system: crate::SYSTEM,
            destination: None,
            target_label: None,
            refusal: None,
            promised_editable: false,
            writer_binding: &WriterBinding::Ordinary,
            corrected: None,
            over: None,
            entered: None,
            shares_references: false,
            language: Language::English,
            editor: None,
            for_docs: false,
            bibliography: None,
            project: None,
            word_pane: false,
            keep_open: false,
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
        // Word, as people call it.
        .map(|name| name.strip_prefix("Microsoft ").map_or(name.clone(), str::to_owned))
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
        return match app {
            Some(app) if app.system != system => Err(CopyReason::NoTarget),
            Some(app) if finds_in_app(app) => Err(CopyReason::CopyOnly),
            Some(app) => paste_hazard(app).map_or(Ok(()), Err),
            None => Ok(()), // GTK can prove the window even without an application ID.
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

/// Whether the app in front is a Writer whose Ibis add-on is ready. The add-on
/// inserts the citation itself, so it needs no permission to send keys; only
/// someone who turned paste off keeps a copy.
pub(super) fn writer_ready(app: Option<&AppId>, paste: Option<bool>) -> bool {
    app.is_some_and(|app| inserts_in_writer(app, paste)) && crate::libreoffice::ready()
}

fn inserts_in_writer(app: &AppId, paste: Option<bool>) -> bool {
    paste != Some(false) && is_writer(app)
}

pub(super) fn is_writer(app: &AppId) -> bool {
    app.system == crate::SYSTEM && citation_host(app) == Some(CitationHost::Writer)
}

/// Whether nothing but sending the paste keys is refused.
pub(super) fn only_keys_refused(reason: Option<CopyReason>) -> bool {
    matches!(
        reason,
        None | Some(CopyReason::PasteOff | CopyReason::PasteUnavailable | CopyReason::AccessibilityRequired)
    )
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

pub(super) fn label_correction(plan: &mut DeliveryPlan, language: Language) {
    let title = crate::catalogue::say(language, "word-pane-update-citation", &[]);
    plan.title = title.clone();
    plan.short_title = title;
}

/// The button says how many references go together, so one kept from before
/// never reaches a document unseen.
pub(super) fn label_several(plan: &mut DeliveryPlan, count: usize, language: Language) {
    let several =
        |action: &str| crate::catalogue::count_with(language, "picker-bar-several", count, &[("action", action)]);
    if let (Some(title), Some(short)) = (several(&plan.title), several(&plan.short_title)) {
        (plan.title, plan.short_title) = (title, short);
    }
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

/// The footer and the held grant offer the same field on every desktop.
pub(super) fn word_paste(plan: &DeliveryPlan, app: Option<&AppId>, enabled: bool) -> bool {
    enabled && plan.action == DeliveryAction::Paste && app.is_some_and(takes_word_fields)
}

pub(super) fn editor_plan(language: Language, docs: bool) -> DeliveryPlan {
    let (title, short_title) = if docs {
        ("picker-docs-send", "settings-google-docs")
    } else {
        ("picker-bar-send", "picker-delivery-editor")
    };
    DeliveryPlan {
        action: DeliveryAction::SendToEditor,
        target_label: None,
        reason: None,
        recovery: None,
        title: crate::catalogue::say(language, title, &[]),
        short_title: crate::catalogue::say(language, short_title, &[]),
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

/// Copies made by row actions have no citation ticket. Never echo their payload.
pub(crate) fn copy_confirmation(language: Language, enabled: bool) -> Option<String> {
    enabled.then(|| delivery_words(language, crate::SYSTEM, None, "picker-delivery-copied", "explicit-copy"))
}

/// A lost reply permits only a private, target-free announcement. No retries,
/// clipboard content, login credit, or follow-up actions. The generated clients
/// use this same table. A copy without a specific warning matches last.
#[rustfmt::skip]
pub(crate) const MINIMUM: &[(DeliveryEffect, &str)] = &{
    use DeliveryEffect::*;
    use DestinationSend::*;
    use PasteUncertainty::*;
    [
        (Copied { reason: Some(CopyReason::ClipboardChanged) }, "deliveryClipboardChanged"),
        (Copied { reason: Some(CopyReason::PriorPaste) }, "deliveryPriorPaste"),
        (Copied { reason: None }, "copied"),
        (PasteSent {}, "deliveryAppUnconfirmedGeneric"),
        (WordInserted {}, "wordInserted"),
        (DestinationSent { send: Confirmed, copied: true }, "deliveryAppConfirmedGeneric"),
        (DestinationSent { send: Confirmed, copied: false }, "deliverySentCopyFailed"),
        (DestinationSent { send: Unconfirmed, copied: true }, "deliveryAppUnconfirmedGeneric"),
        (DestinationSent { send: Unconfirmed, copied: false }, "deliveryAppUnconfirmedCopyFailed"),
        (Unknown { uncertainty: CtrlHeld }, "deliveryCtrlHeld"),
        (Unknown { uncertainty: VHeld }, "deliveryVHeld"),
        (Unknown { uncertainty: CtrlAndVHeld }, "deliveryCtrlAndVHeld"),
        (Unknown { uncertainty: WordField }, "wordFieldUnconfirmed"),
        (Unknown { uncertainty: PartialInput }, "deliveryPartialInput"),
        (Unknown { uncertainty: NoAnswer }, "deliveryNoAnswer"),
        (Stopped {}, "deliveryStopped"),
        (WriteFailed {}, "deliveryWriteFailed"),
    ]
};

/// The one rule for what a delivery leaves behind. An unknown outcome counts as
/// delivered: the person looks in the document, and Return can't cite it twice.
fn keeps_draft(effect: DeliveryEffect) -> bool {
    effect == CLIPBOARD_CHANGED || matches!(effect, DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {})
}

/// `MINIMUM` with that rule, for the generated clients.
pub(crate) fn minimum() -> Vec<(DeliveryEffect, &'static str, bool)> {
    MINIMUM
        .iter()
        .map(|&(effect, key)| (effect, key, keeps_draft(effect)))
        .collect()
}

pub fn disconnected_receipt(effect: DeliveryEffect) -> DeliveryReceipt {
    let words = super::shell_words(crate::catalogue::language());
    let key = MINIMUM
        .iter()
        .find(|(pattern, _)| {
            *pattern == effect
                || matches!(
                    (pattern, effect),
                    (DeliveryEffect::Copied { reason: None }, DeliveryEffect::Copied { .. })
                )
        })
        .map_or("disconnected", |(_, key)| *key);
    DeliveryReceipt {
        effect,
        keep_draft: keeps_draft(effect),
        text: words[key].clone(),
        show: true,
        needs_attention: true,
        say_outside: !matches!(effect, DeliveryEffect::Stopped {}),
        copied_text: None,
        fix: None,
        counts_for_login: false,
    }
}

pub(super) fn permission_fix(system: System, reason: Option<CopyReason>) -> Option<PickerFix> {
    (system == System::Macos
        && matches!(
            reason,
            Some(CopyReason::NoPermission | CopyReason::AccessibilityRequired)
        ))
    .then_some(PickerFix::AllowPaste)
}

/// The pane can insert either a field or plain text. Only the former can
/// report a confirmed field insertion. Both can lose their host reply.
pub fn held_effect(field: bool, effect: DeliveryEffect) -> bool {
    match effect {
        DeliveryEffect::WordInserted {} => field,
        DeliveryEffect::PasteSent {} => !field,
        DeliveryEffect::Stopped {}
        | DeliveryEffect::WriteFailed {}
        | DeliveryEffect::Unknown {
            uncertainty: PasteUncertainty::WordField,
        } => true,
        _ => false,
    }
}

/// Keep the facts of the grant until its one matching receipt. The desktop
/// can report its clipboard result, but cannot upgrade an unconfirmed send.
pub(super) enum Expected {
    Held(bool),
    Sent(DestinationSend, bool),
    Clipboard(DeliveryAction, Option<CopyReason>),
    Refused(DeliveryEffect),
}

pub(super) const CLIPBOARD_CHANGED: DeliveryEffect = DeliveryEffect::Copied {
    reason: Some(CopyReason::ClipboardChanged),
};

pub(super) fn clipboard_changed(language: Language) -> DeliveryReceipt {
    DeliveryReceipt {
        effect: DeliveryEffect::WriteFailed {},
        keep_draft: true,
        text: crate::catalogue::say(language, "picker-delivery-clipboard-changed", &[]),
        show: true,
        needs_attention: true,
        say_outside: true,
        counts_for_login: false,
        copied_text: None,
        fix: None,
    }
}

impl Expected {
    pub(super) fn from_grant(grant: &PickerDeliverResult, ack: DeliveryAck) -> Self {
        if let Some(send) = grant.destination_send {
            return Self::Sent(send, ack == DeliveryAck::Written);
        }
        match ack {
            DeliveryAck::Held => Self::Held(grant.word.is_some()),
            DeliveryAck::Written => Self::Clipboard(grant.plan.action, grant.plan.reason),
            DeliveryAck::Declined => Self::Refused(DeliveryEffect::WriteFailed {}),
            DeliveryAck::Stopped => Self::Refused(DeliveryEffect::Stopped {}),
        }
    }

    pub(super) fn accepts(&self, effect: DeliveryEffect) -> bool {
        match *self {
            Self::Held(field) => held_effect(field, effect),
            Self::Sent(send, copied) => effect == DeliveryEffect::DestinationSent { send, copied },
            Self::Refused(DeliveryEffect::WriteFailed {}) if effect == CLIPBOARD_CHANGED => true,
            Self::Refused(expected) => effect == expected,
            Self::Clipboard(action, _) => match effect {
                DeliveryEffect::Copied { .. } => true,
                DeliveryEffect::PasteSent {} => action == DeliveryAction::Paste,
                DeliveryEffect::Unknown { uncertainty } => {
                    action == DeliveryAction::Paste
                        && !matches!(uncertainty, PasteUncertainty::WordField | PasteUncertainty::NoAnswer)
                }
                _ => false,
            },
        }
    }
}

/// What the shell answered to a grant.
pub(super) struct Delivered {
    pub ack: io::Result<DeliveryAck>,
    pub items: Vec<ItemRef>,
    /// Still open: the receipt decides whether the references are added.
    pub owed: Option<crate::additions::Owed>,
}

/// The grant owns the target and paste decision. Only the native outcome
/// and an OS permission refusal come back across the wire.
pub(super) struct Granted {
    pub id: ibis_core::contract::picker::DeliveryId,
    pub promised_paste: bool,
    pub left_out: Option<String>,
    pub expected: Expected,
    pub text: String,
    pub target_label: Option<String>,
    pub language: Language,
}

impl Granted {
    /// Normalize before saving the outcome so a lost reply cannot change its reason.
    pub fn validate(&self, report: &mut PickerDeliveryReceiptRequest) -> Result<(), ErrorCode> {
        if self.id != report.delivery || !self.expected.accepts(report.effect) {
            return Err(ErrorCode::BadInput);
        }
        if let Expected::Clipboard(DeliveryAction::Copy, reason) = self.expected {
            report.effect = DeliveryEffect::Copied { reason };
        }
        Ok(())
    }

    pub fn finish(self, report: PickerDeliveryReceiptRequest, preferences: &settings::Portable) -> DeliveryReceipt {
        let effect = report.effect;
        if effect == CLIPBOARD_CHANGED && matches!(self.expected, Expected::Refused(_)) {
            return clipboard_changed(self.language);
        }
        let facts = ReceiptFacts {
            effect,
            language: self.language,
            target_label: self.target_label,
            attempted_paste: self.promised_paste
                || matches!(self.expected, Expected::Clipboard(DeliveryAction::Paste, _)),
            word: report.word.or_else(|| {
                (matches!(self.expected, Expected::Held(_)) && matches!(effect, DeliveryEffect::WriteFailed {}))
                    .then_some(WordInsertion::Refused {
                        reason: WordRefusal::Failed,
                    })
            }),
        };
        let mut receipt = receipt(crate::SYSTEM, facts, preferences, Some(self.text));
        if matches!(effect, DeliveryEffect::Copied { .. } | DeliveryEffect::PasteSent {})
            && let Some(line) = self.left_out
        {
            receipt.text.push(' ');
            receipt.text.push_str(&line);
            receipt.show = true;
            receipt.needs_attention = true;
        }
        receipt
    }
}

pub(super) struct ReceiptFacts {
    pub effect: DeliveryEffect,
    pub language: Language,
    pub target_label: Option<String>,
    pub attempted_paste: bool,
    pub word: Option<WordInsertion>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DocumentEnd<R> {
    Arrived,
    Refused(R),
    Unknown,
}

pub(super) fn receipt(
    system: System,
    request: ReceiptFacts,
    preferences: &settings::Portable,
    delivered_text: Option<String>,
) -> DeliveryReceipt {
    let ReceiptFacts {
        effect,
        target_label,
        attempted_paste,
        language,
        word,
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
        DeliveryEffect::WordInserted {} => {
            counts_for_login = true;
            word_inserted(language, word.as_ref())
        }
        DeliveryEffect::DestinationSent { send, .. } => {
            counts_for_login = send == DestinationSend::Confirmed;
            let key = if counts_for_login {
                "picker-delivery-app-confirmed-generic"
            } else {
                "picker-insert-unknown"
            };
            crate::catalogue::say(language, key, &[])
        }
        DeliveryEffect::PasteSent {} => {
            counts_for_login = true;
            delivery_words(language, system, target, "picker-delivery-paste-sent", "")
        }
        DeliveryEffect::Unknown {
            uncertainty: PasteUncertainty::WordField,
        } if matches!(word, Some(WordInsertion::TrackingOff {})) => {
            crate::catalogue::say(language, "picker-word-tracking-off", &[])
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
        DeliveryEffect::Stopped {} => crate::catalogue::say(language, "picker-delivery-stopped", &[]),
        DeliveryEffect::WriteFailed {} => match &word {
            Some(WordInsertion::Damaged { message }) => message.clone(),
            Some(WordInsertion::Refused {
                reason: WordRefusal::Edited,
            }) => crate::catalogue::say(language, "word-pane-refusal-kept-edited", &[]),
            Some(WordInsertion::Refused {
                reason: WordRefusal::Held,
            }) => crate::catalogue::say(language, "word-pane-refusal-kept-held", &[]),
            Some(WordInsertion::Refused { reason }) => {
                fix = (*reason == WordRefusal::Automation && system == System::Macos)
                    .then_some(PickerFix::AllowAutomation);
                let code = crate::catalogue::id("", reason);
                crate::catalogue::say(
                    language,
                    "picker-word-refused",
                    &[("reason", code.trim_start_matches('-'))],
                )
            }
            _ => crate::catalogue::say(language, "picker-delivery-write-failed", &[]),
        },
    };
    // The switches govern ordinary copies: those the person asked for, or set for
    // the app. Refusals, nowhere to paste and write failures always surface.
    let confirmation = !attempted_paste
        && matches!(
            effect,
            DeliveryEffect::Copied {
                reason: None | Some(CopyReason::PasteOff | CopyReason::CopyOnly)
            }
        );
    let end = match effect {
        DeliveryEffect::WordInserted {}
        | DeliveryEffect::DestinationSent {
            send: DestinationSend::Confirmed,
            ..
        } => Some(DocumentEnd::Arrived),
        DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {} => Some(DocumentEnd::Refused(())),
        DeliveryEffect::Unknown { .. }
        | DeliveryEffect::DestinationSent {
            send: DestinationSend::Unconfirmed,
            ..
        } => Some(DocumentEnd::Unknown),
        DeliveryEffect::Copied { .. } | DeliveryEffect::PasteSent {} => None,
    };
    let (show, needs_attention) = match end {
        Some(DocumentEnd::Arrived) => {
            let warn = matches!(
                word,
                Some(WordInsertion::WrittenWithWarning { .. } | WordInsertion::Written { stale: Some(_), .. })
            );
            (warn, warn)
        }
        Some(DocumentEnd::Refused(()) | DocumentEnd::Unknown) => (true, true),
        None => (
            !confirmation || preferences.show_copy_receipt(),
            !confirmation && matches!(effect, DeliveryEffect::Copied { .. }),
        ),
    };
    let copied_text = delivered_text.filter(|_| confirmation && show && preferences.show_copied_text());
    DeliveryReceipt {
        needs_attention,
        say_outside: show && needs_attention && !matches!(effect, DeliveryEffect::Stopped {}),
        effect,
        keep_draft: keeps_draft(effect),
        text,
        show,
        copied_text,
        fix,
        counts_for_login,
    }
}

/// The insertion, and what it left alone elsewhere in the document.
fn word_inserted(language: Language, word: Option<&WordInsertion>) -> String {
    let (id, count) = match word {
        Some(WordInsertion::WrittenWithWarning { message }) => return message.clone(),
        Some(WordInsertion::Written { stale: Some(stale), .. }) => {
            return crate::catalogue::say(language, "picker-word-inserted-stale", &[("stale", stale)]);
        }
        Some(WordInsertion::Written { edited, .. }) if *edited > 0 => ("picker-word-inserted-edited", *edited),
        _ => return crate::catalogue::say(language, "picker-word-inserted", &[]),
    };
    crate::catalogue::count_in(language, id, count).unwrap_or_default()
}

/// How long the paste keys may still be pressed. Nothing checks where the person
/// is once a paste is under way. `until` is when the whole delivery ends.
fn paste_left(until: Instant, now: Instant) -> Duration {
    let copies_only = crate::Deadline::Delivery.duration() - Duration::from_millis(PASTE_DEADLINE_MS);
    until.saturating_duration_since(now + copies_only)
}

/// How long Writer or LyX may take to accept a citation that is sent straight
/// there. A busy computer needs seconds. The rest of the delivery's time is for the
/// shell. Too little time is none: a citation is not sent only to be taken back.
fn send_left(until: Instant, now: Instant) -> Option<Duration> {
    const LONGEST: Duration = Duration::from_secs(5);
    const FOR_THE_SHELL: Duration = Duration::from_secs(1);
    const TO_ANSWER: Duration = Duration::from_millis(200);
    until
        .saturating_duration_since(now)
        .checked_sub(FOR_THE_SHELL)
        .filter(|left| *left >= TO_ANSWER)
        .map(|left| left.min(LONGEST))
}

/// Resolve the endpoint before claiming a write. The host panel owns its
/// document, while a desktop endpoint needs all the normal paste proofs.
#[derive(Debug, PartialEq, Eq)]
enum Write<'a> {
    Editor,
    Clipboard,
    Pane { fields: bool },
    Word,
    Writer,
    Lyx(&'a str),
}

impl<'a> Context<'a> {
    fn write_plan(&self, action: DeliveryAction, intent: DeliveryIntent, fields: bool) -> Write<'a> {
        if matches!(intent, DeliveryIntent::Copy {} | DeliveryIntent::CopyBibliography {}) {
            return Write::Clipboard;
        }
        if self.corrected.is_some() {
            let word = self.destination.is_some_and(|(app, _)| takes_word_fields(app));
            return if word { Write::Word } else { Write::Writer };
        }
        if self.editor.is_some() {
            return Write::Editor;
        }
        if self.word_pane {
            // Docs always needs fields, even if desktop Word uses plain text.
            return Write::Pane {
                fields: self.destination.is_none() || fields,
            };
        }
        if action != DeliveryAction::Paste || intent.bibliography() {
            return Write::Clipboard;
        }
        let Some((app, _)) = self.destination else {
            return Write::Clipboard;
        };
        match citation_host(app) {
            Some(CitationHost::Word) if fields => Write::Word,
            Some(CitationHost::Writer) if fields => Write::Writer,
            Some(CitationHost::Lyx) => Write::Lyx(&app.id),
            _ => Write::Clipboard,
        }
    }
}

/// Reconstruct only the display of an observed effect. No native request,
/// draft, history update or login action runs on the lookup path.
pub(super) fn resolve_write(
    settings: &Path,
    request: WriteLookup,
    language: Language,
    preferences: &settings::Portable,
) -> Result<WriteResolution, ibis_core::contract::EngineError> {
    let outcome = crate::delivered::Deliveries::beside(settings)
        .lookup(&request)
        .map_err(|_| ErrorCode::SourceUnavailable)?
        .ok_or(ErrorCode::NotFound)?;
    let receipt = outcome.effect.map(|effect| {
        let mut restored = receipt(
            crate::SYSTEM,
            ReceiptFacts {
                effect,
                target_label: None,
                attempted_paste: !matches!(effect, DeliveryEffect::Copied { reason: None }),
                language,
                word: None,
            },
            preferences,
            None,
        );
        restored.counts_for_login = false;
        restored
    });
    Ok(WriteResolution { outcome, receipt })
}

/// The transport holds this turn through the acknowledgement. The leases
/// order format, library publication, and app policy with the native effect.
/// Nothing here reads a project's `.bib`: the citation goes first, and
/// [`crate::additions`] writes what it owes afterwards.
pub(super) fn deliver(
    engine: &Engine,
    settings_path: &Path,
    request: PickerDeliverRequest,
    context: Context<'_>,
    format_is_current: impl FnOnce(Option<&settings::Settings>) -> bool,
    mut write: impl FnMut(PickerDeliverResult) -> io::Result<DeliveryAck>,
) -> Result<Delivered, SessionError> {
    #[cfg(not(test))]
    let now = Instant::now;
    #[cfg(test)]
    let now = context.now;
    let check_time = move || {
        if now() >= context.until {
            Err(ErrorCode::TimedOut)
        } else {
            Ok(())
        }
    };
    let bibliography = if request.intent.bibliography() {
        Some(context.bibliography.ok_or(ErrorCode::BadInput)?)
    } else {
        None
    };
    let checked = match context.placeholder {
        Some(_)
            if context.editor.is_some()
                || context.corrected.is_some()
                || context.word_pane
                || bibliography.is_some() =>
        {
            return Err(ErrorCode::BadInput.into());
        }
        Some(_) => None,
        None => Some(
            engine
                .citations()
                .commit(SessionId::PICKER, &request.ticket, &request.content_hash)?,
        ),
    };
    let citation = checked.as_ref().map(|checked| checked.citation());
    let items = citation.map(|citation| citation.items()).unwrap_or_default();
    settings::with_delivery_settings(settings_path, |saved| {
        if !format_is_current(saved) {
            return Err(SessionError::SnapshotChanged);
        }
        // A browser sidebar has no native Office target. It always receives
        // live fields and can only edit its document, never a project file.
        let sidebar = context.word_pane && context.destination.is_none();
        let writing = context
            .project
            .filter(|_| !sidebar)
            .and_then(|name| saved.and_then(|saved| settings::writings::find(saved, name).ok()));
        if let Some(citation) = citation
            && citation.uses_citation_keys()
            && let Some(writing) = writing
            && let Some(known) = context.additions.known(writing)
            && !citation.project_evidence(&known, |_, _| {}).can_copy()
        {
            // The person may be about to correct the file: look at it again.
            context
                .additions
                .learn(writing.bibliography.as_deref().unwrap_or(Path::new("")));
            return Err(
                ibis_core::contract::EngineError::citation(ibis_core::contract::CitationError::ConflictingKey).into(),
            );
        }
        let _publication = engine.lock_picker_delivery(&items)?;
        let guard = checked.as_ref().map(|checked| checked.check(engine)).transpose()?;
        let content = match (context.placeholder, bibliography, &guard) {
            (Some(text), _, _) => ClipboardContent::new(text, None, None),
            (_, Some(entry), _) => {
                ClipboardContent::new(&entry.content.text, entry.html.as_deref(), entry.rtf.as_deref())
            }
            (_, _, Some(guard)) => guard.content(),
            _ => return Err(SessionError::SnapshotChanged),
        };
        let enabled = saved.is_some_and(|settings| settings.portable.paste());
        let mut lease = None;
        // Only Writer can recheck the model and saved location. Keep the
        // clipboard available for plain formats and older add-ons, but never
        // send paste keys to a window that might contain another document.
        let writer_copy = match context.writer_binding {
            WriterBinding::Ordinary => false,
            WriterBinding::Unverified => true,
            WriterBinding::Verified(_) => !context.promised_editable || request.intent.bibliography(),
        };
        let (copy, reason) = match request.intent {
            _ if context.editor.is_some() || context.word_pane => (true, None),
            DeliveryIntent::Copy {} | DeliveryIntent::CopyBibliography {} => (true, None),
            _ if context.shares_references => (true, None),
            DeliveryIntent::Return { shown, shown_reason }
            | DeliveryIntent::ReturnBibliography { shown, shown_reason }
                if shown != DeliveryAction::Paste =>
            {
                // Return honours Copy as shown, but the saved preference decides
                // whether the old Paste Off reason still describes that choice.
                let reason = [shown_reason, request.refusal, context.refusal]
                    .into_iter()
                    .flatten()
                    .find(|reason| !enabled || *reason != CopyReason::PasteOff);
                (true, reason)
            }
            _ if writer_copy => (true, None),
            DeliveryIntent::Return { .. } | DeliveryIntent::ReturnBibliography { .. } => {
                let reason = request.refusal.or(context.refusal).or_else(|| {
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
                });
                (false, reason)
            }
        };
        let make_plan = |reason, copy, shares| {
            plan(
                context.language,
                context.system,
                context.target_label.map(str::to_owned),
                reason,
                copy,
                shares,
            )
        };
        let mut plan = if context.editor.is_some() && !matches!(request.intent, DeliveryIntent::Copy {}) {
            editor_plan(context.language, context.for_docs)
        } else {
            make_plan(reason, copy, context.shares_references)
        };
        // Claim before even an engine-side effect (LyX, Writer).
        let word_fields = saved.is_none_or(|settings| settings.portable.word_fields());
        // The button offered the insert, and the add-on can do it without a paste.
        let inserts = citation.is_some()
            && !writer_copy
            && matches!(
                request.intent,
                DeliveryIntent::Return {
                    shown: DeliveryAction::Paste,
                    ..
                }
            )
            && only_keys_refused(reason)
            && (context.corrected.is_some()
                || context.destination.is_some_and(|(app, _)| {
                    inserts_in_writer(app, saved.and_then(|settings| settings.portable.paste))
                }));
        let action = if inserts { DeliveryAction::Paste } else { plan.action };
        let route = if citation.is_some() {
            context.write_plan(action, request.intent, word_fields)
        } else {
            Write::Clipboard
        };
        let word = (bibliography.is_none() && matches!(route, Write::Word | Write::Pane { fields: true }))
            .then(|| {
                let mut word = citation?.word_citation()?;
                if let Some(corrected) = context.corrected {
                    word.change = Some(serde_json::to_string(&corrected(word.references.clone())?).ok()?);
                }
                Some(word)
            })
            .flatten();
        // The button promised an editable citation. If a setting changed since, draw it again first.
        // A corrected one goes into its document or nowhere.
        let promised = matches!(request.intent, DeliveryIntent::Return { .. })
            && (context.corrected.is_some() || context.promised_editable && action == DeliveryAction::Paste);
        if promised && word.is_none() && route != Write::Writer {
            return Err(SessionError::SnapshotChanged);
        }
        let live = context.for_docs && !matches!(request.intent, DeliveryIntent::Copy {});
        let word = if live {
            Some(citation.and_then(|citation| citation.word_citation()).ok_or_else(|| {
                ibis_core::contract::EngineError::citation(ibis_core::contract::CitationError::UnsupportedForm)
            })?)
        } else {
            word
        };
        let held_for_word = word.is_some() || matches!(route, Write::Pane { .. });
        let claims = crate::delivered::Deliveries::beside(settings_path);
        let target = if held_for_word || action != DeliveryAction::Copy {
            WriteTarget::Document
        } else {
            WriteTarget::Clipboard
        };
        check_time()?;
        let mut owed = writing
            .zip(citation)
            .filter(|(writing, citation)| {
                bibliography.is_none() && crate::additions::Additions::wants(writing, citation)
            })
            .map(|(writing, citation)| context.additions.owe(&request.delivery, writing, citation))
            .transpose()?;
        if !claims
            .claim(&request.delivery, target, context.session)
            .map_err(|_| ErrorCode::SourceUnavailable)?
        {
            return Err(ErrorCode::AlreadyDelivered.into());
        }
        // The claim can wait for another process. It stays spent even when
        // the deadline passes while taking that lock.
        check_time()?;
        let send_until = send_left(context.until, now())
            .filter(|_| matches!(route, Write::Writer | Write::Lyx(_)))
            .map(|left| now() + left);
        // From here on Writer or LyX may have it, whatever becomes of this turn.
        // Recorded first, so a lost answer is never taken for a citation not sent.
        if send_until.is_some() {
            claims
                .send(&request.delivery, context.draft.clone())
                .map_err(|_| ErrorCode::SourceUnavailable)?;
        }
        // Ask after the bridge has prepared the command, before it releases it.
        let mut permission = None;
        let mut authorize = || {
            let answer = permission.get_or_insert_with(|| {
                write(PickerDeliverResult {
                    authorize_send: true,
                    plan: plan.clone(),
                    text: String::new(),
                    html: None,
                    rtf: None,
                    give_back: false,
                    reopen: false,
                    destination_send: None,
                    editor: None,
                    word: None,
                    over: None,
                })
            });
            matches!(answer, Ok(DeliveryAck::Held))
        };
        // Both bridges return None only while a guarded paste is still
        // possible. Even an unconfirmed claim consumes the insertion.
        let sent = send_until.and_then(|until| match route {
            Write::Lyx(id) => citation_keys(engine, &items)
                .and_then(|keys| crate::lyx::cite(&keys, id, until, &mut authorize))
                .map(Ok),
            Write::Writer => citation?.word_citation().and_then(|citation| {
                let whole = crate::Deadline::Delivery.duration();
                let pressed = context.entered.or_else(|| context.until.checked_sub(whole));
                let corrected = match context.corrected {
                    Some(corrected) => Some(corrected(citation.references.clone())?),
                    None => None,
                };
                crate::libreoffice::cite(
                    &citation,
                    corrected.as_ref(),
                    context.writer_binding.token(),
                    pressed.unwrap_or(until),
                    until,
                    &mut authorize,
                )
                .map(|end| match end {
                    DocumentEnd::Arrived => Ok(DestinationSend::Confirmed),
                    DocumentEnd::Refused(reason) => Err(reason),
                    DocumentEnd::Unknown => Ok(DestinationSend::Unconfirmed),
                })
            }),
            Write::Word | Write::Pane { .. } | Write::Clipboard | Write::Editor => None,
        });
        if send_until.is_some() && !matches!(sent, Some(Ok(_))) {
            claims
                .not_sent(&request.delivery)
                .map_err(|_| ErrorCode::SourceUnavailable)?;
        }
        if let Some(answer) = permission
            && !matches!(answer, Ok(DeliveryAck::Held))
        {
            drop(guard);
            engine.citations().invalidate(SessionId::PICKER);
            claims
                .finish(&request.delivery, DeliveryEffect::Stopped {})
                .map_err(|_| ErrorCode::SourceUnavailable)?;
            if let Some(owed) = owed {
                owed.failed();
            }
            return Ok(Delivered {
                ack: answer,
                items,
                owed: None,
            });
        }
        let destination_send = sent.transpose().map_err(SessionError::WriterRefused)?;
        // Plain text never goes in instead.
        if promised && route == Write::Writer && destination_send.is_none() {
            return Err(EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NotTaken).into());
        }
        if destination_send.is_some() {
            plan = make_plan(None, true, false);
        }
        // Word's own insertion checks that its document is still in front.
        if plan.action == DeliveryAction::Paste && word.is_none() && paste_left(context.until, now()).is_zero() {
            plan = make_plan(Some(CopyReason::PasteExpired), false, false);
        }
        // Without the paste it is a copy like any other.
        let over = context.over.filter(|_| plan.action == DeliveryAction::Paste).cloned();
        let give_back = plan.action == DeliveryAction::Paste
            && matches!(context.system, System::Macos | System::Windows | System::Linux)
            && saved.is_some_and(|settings| settings.portable.give_back_clipboard());
        let plain_bibliography = (bibliography.is_some()
            || citation.is_some_and(|citation| {
                citation.request_form() == ibis_core::contract::CitationForm::BibliographyOnly
            }))
            && saved.is_some_and(|saved| {
                saved.portable.bibliography_format() == ibis_core::contract::settings::BibliographyFormat::PlainText
            });
        // Word's insertion is a paste to the shell too.
        let leaving = context
            .draft
            .filter(|_| plan.action == DeliveryAction::Paste && destination_send.is_none());
        let editor_copy = context.editor.as_ref().map(|editor| editor.copy);
        let grant = PickerDeliverResult {
            authorize_send: false,
            text: content.text.to_owned(),
            html: content.html.filter(|_| !plain_bibliography).map(str::to_owned),
            rtf: content.rtf.filter(|_| !plain_bibliography).map(str::to_owned),
            plan,
            give_back,
            reopen: context.keep_open && context.editor.is_none(),
            editor: context.editor,
            destination_send,
            word,
            over,
        };
        // The transport refuses a late answer itself. It must still learn that the citation was sent.
        let in_time = || now() < context.until || destination_send.is_some();
        // Recorded at the last moment, and taken back if that took too long: only
        // what left Ibis may be in a document.
        let mut recorded = Ok(());
        if leaving.is_some() && in_time() {
            recorded = claims.hand_over(&request.delivery, leaving);
            if recorded.is_ok() && !in_time() {
                recorded = claims.hand_over(&request.delivery, None);
            }
        }
        let result = if in_time() {
            recorded.and_then(|()| {
                if let Some(owed) = &mut owed {
                    owed.granted();
                }
                write(grant)
            })
        } else {
            Err(io::ErrorKind::TimedOut.into())
        };
        drop(guard);
        // Held waits for the receipt. Without an answer, the person decides.
        let owed = match (&result, destination_send) {
            (Ok(DeliveryAck::Held), None) => owed,
            (Ok(DeliveryAck::Declined | DeliveryAck::Stopped), None) => {
                if let Some(owed) = owed {
                    owed.failed();
                }
                None
            }
            (Err(_), None) => {
                drop(owed);
                None
            }
            _ => {
                if let Some(owed) = owed {
                    owed.arrived();
                }
                None
            }
        };
        engine.citations().invalidate(SessionId::PICKER);
        // An editor accepts the text but does not acknowledge insertion.
        // For a direct send, the native write is only the optional copy.
        let immediate = match (&result, destination_send) {
            (ack, Some(send)) => Some(DeliveryEffect::DestinationSent {
                send,
                copied: matches!(ack, Ok(DeliveryAck::Written)),
            }),
            (Ok(DeliveryAck::Declined), _) => Some(DeliveryEffect::WriteFailed {}),
            (Ok(DeliveryAck::Stopped), _) => Some(DeliveryEffect::Stopped {}),
            (Ok(DeliveryAck::Written), _) if editor_copy.is_some() => {
                Some(if matches!(request.intent, DeliveryIntent::Copy {}) {
                    DeliveryEffect::Copied { reason: None }
                } else {
                    DeliveryEffect::DestinationSent {
                        send: DestinationSend::Unconfirmed,
                        copied: editor_copy == Some(true),
                    }
                })
            }
            _ => None,
        };
        if let Some(effect) = immediate {
            claims
                .finish(&request.delivery, effect)
                .map_err(|_| ErrorCode::SourceUnavailable)?;
        }
        // The optional clipboard write cannot undo a send already handed off.
        let completed = result.map(|ack| {
            if destination_send.is_some() && matches!(ack, DeliveryAck::Declined | DeliveryAck::Stopped) {
                DeliveryAck::Written
            } else {
                ack
            }
        });
        Ok(Delivered {
            ack: completed,
            items,
            owed,
        })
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
        }
    }

    fn desktop_grant(
        system: System,
        id: &str,
        format: &str,
        fields: Option<bool>,
        give_back: Option<bool>,
        intent: DeliveryIntent,
        refusal: Option<CopyReason>,
    ) -> PickerDeliverResult {
        grant_after(Duration::ZERO, system, id, format, fields, give_back, intent, refusal)
    }

    /// What the engine grants when `waited` has already passed since Return.
    #[allow(clippy::too_many_arguments)]
    fn grant_after(
        waited: Duration,
        system: System,
        id: &str,
        format: &str,
        fields: Option<bool>,
        give_back: Option<bool>,
        intent: DeliveryIntent,
        refusal: Option<CopyReason>,
    ) -> PickerDeliverResult {
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(
            &settings_path,
            serde_json::json!({"paste":true, "word_fields":fields, "give_back_clipboard":give_back}).to_string(),
        )
        .unwrap();
        let app = AppId { system, id: id.into() };
        let mut session = tests::session(&engine, format);
        let preview = tests::act(
            &mut session,
            &engine,
            serde_json::json!({"intent":"type","query":"lanterns"}),
        )
        .screen
        .preview
        .unwrap();
        let request = PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            intent,
            refusal,
            delivery: "0123456789abcdef0123456789abcdef".to_owned().try_into().unwrap(),
        };
        let mut received = None;
        deliver(
            &engine,
            &settings_path,
            request,
            Context {
                until: Instant::now() + crate::Deadline::Delivery.duration() - waited,
                system,
                destination: Some((&app, None)),
                ..Context::default()
            },
            |_| true,
            |grant| {
                received = Some(grant);
                Ok(DeliveryAck::Written)
            },
        )
        .unwrap()
        .ack
        .unwrap();
        received.unwrap()
    }

    #[test]
    fn ending_a_refused_editor_request_keeps_the_draft_but_retires_its_ticket() {
        let (_dir, engine) = tests::two_books();
        let mut session = super::super::PickerSession::default();
        let mut opening = tests::ready_library();
        opening.editor_form = Some(ibis_core::contract::CitationForm::Normal);
        session.open(
            &engine,
            opening,
            tests::scope("pandoc"),
            Vec::new(),
            Language::English,
            None,
        );
        tests::act(
            &mut session,
            &engine,
            serde_json::json!({"intent":"type","query":"vale p12"}),
        );
        let before = tests::act(&mut session, &engine, serde_json::json!({"intent":"add"}));
        assert_eq!(before.citation.len(), 1);
        assert!(before.citation[0].added && before.citation[0].details.locator.is_some());
        session.end_editor(tests::scope("apa"));
        let after = session.refresh(&engine);
        assert!(!session.is_editor() && !session.keeps_draft());
        assert_eq!(after.citation.len(), 1);
        assert_eq!(after.citation[0].note, before.citation[0].note);
        assert_ne!(
            after.screen.preview.unwrap().ticket,
            before.screen.preview.unwrap().ticket
        );
    }

    #[test]
    fn editor_ownership_and_explicit_copy_precede_desktop_writes() {
        let app = AppId::named("soffice.exe", System::Windows);
        let mut context = Context {
            system: app.system,
            destination: Some((&app, None)),
            ..Context::default()
        };
        use DeliveryAction::{Copy, Paste, SendToEditor};
        let paste = return_to(Paste);
        assert_eq!(context.write_plan(Paste, paste, true), Write::Writer);
        assert_eq!(context.write_plan(Paste, paste, false), Write::Clipboard);
        assert_eq!(context.write_plan(Copy, paste, true), Write::Clipboard);
        context.editor = Some(PickerEditorDelivery { copy: false });
        assert_eq!(
            context.write_plan(SendToEditor, return_to(SendToEditor), true),
            Write::Editor
        );
        assert_eq!(
            context.write_plan(Copy, DeliveryIntent::Copy {}, true),
            Write::Clipboard
        );
    }

    #[test]
    fn offline_receipts_do_not_repeat_text_or_offer_a_second_effect() {
        for &(effect, key) in MINIMUM {
            let receipt = disconnected_receipt(effect);
            assert_eq!(receipt.effect, effect);
            assert_eq!(
                receipt.text,
                super::super::shell_words(crate::catalogue::language())[key]
            );
            assert!(receipt.show && receipt.needs_attention && receipt.copied_text.is_none());
            assert!(!receipt.counts_for_login && receipt.fix.is_none());
        }
        let kept: Vec<_> = minimum()
            .into_iter()
            .filter(|(.., keep)| *keep)
            .map(|(_, key, _)| key)
            .collect();
        assert_eq!(
            kept,
            ["deliveryClipboardChanged", "deliveryStopped", "deliveryWriteFailed"]
        );
        assert_eq!(copy_confirmation(Language::English, false), None);
        assert!(
            copy_confirmation(Language::English, true)
                .unwrap()
                .contains(if crate::SYSTEM == System::Macos {
                    "\u{2318}V"
                } else {
                    "Ctrl+V"
                })
        );
    }

    #[test]
    fn only_the_granted_destination_can_confirm_an_insertion() {
        let sent = |send, copied| DeliveryEffect::DestinationSent { send, copied };
        for send in [DestinationSend::Confirmed, DestinationSend::Unconfirmed] {
            for copied in [false, true] {
                let grant = Expected::Sent(send, copied);
                assert!(grant.accepts(sent(send, copied)));
                assert!(!grant.accepts(sent(send, !copied)));
                assert_eq!(
                    grant.accepts(sent(DestinationSend::Confirmed, copied)),
                    send == DestinationSend::Confirmed
                );
                assert!(!grant.accepts(DeliveryEffect::PasteSent {}));
                assert!(!grant.accepts(DeliveryEffect::Stopped {}));
            }
        }
        for field in [false, true] {
            let held = Expected::Held(field);
            assert_eq!(held.accepts(DeliveryEffect::WordInserted {}), field);
            assert_eq!(held.accepts(DeliveryEffect::PasteSent {}), !field);
            assert!(held.accepts(DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::WordField
            }));
            assert!(!held.accepts(DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::PartialInput
            }));
            assert!(held.accepts(DeliveryEffect::WriteFailed {}));
            assert!(held.accepts(DeliveryEffect::Stopped {}));
        }
    }

    #[test]
    fn delivery_uses_the_destination_platform() {
        for (system, id, expected_paste) in [
            (System::Macos, "com.apple.TextEdit", true),
            (System::Windows, "WINWORD.EXE", true),
            (System::Windows, "cmd.exe", false),
            (System::Linux, "org.example.InventedEditor", true),
            // Ctrl+V in a Linux terminal runs as typed input: copy only.
            (System::Linux, "org.zotero.Zotero", false),
            (System::Linux, "ptyxis", false),
            (System::Linux, "gnome-terminal-server", false),
            (System::Web, "docs.google.com", false),
        ] {
            let grant = desktop_grant(system, id, "apa", None, None, return_to(DeliveryAction::Paste), None);
            assert_eq!(grant.text, "(Vale, 2024)");
            assert_eq!(grant.give_back, expected_paste);
            assert_eq!(grant.word.is_some(), id == "WINWORD.EXE", "{id}");
            assert_eq!(
                grant.plan.action == DeliveryAction::Paste,
                expected_paste,
                "{system:?}: {id}"
            );
        }
    }

    #[test]
    fn a_foreign_app_id_cannot_authorize_a_linux_paste() {
        let app = AppId::named("winword.exe", System::Windows);
        assert_eq!(
            policy(System::Linux, Some(&app), true, true, || Ok(None)),
            Err(CopyReason::NoTarget)
        );
    }

    #[test]
    fn a_word_placeholder_stays_plain_text_and_a_lost_target_still_forces_copy() {
        let (dir, engine) = tests::two_books();
        let settings = dir.path().join("settings.json");
        std::fs::write(&settings, r#"{"paste":true,"word_fields":true}"#).unwrap();
        let app = AppId::named("com.microsoft.Word", System::Macos);
        let mark = "[cite: Rivera, marsh maps, p. 42]";
        for (id, refusal, action) in [
            ("a", None, DeliveryAction::Paste),
            ("b", Some(CopyReason::TargetChanged), DeliveryAction::Copy),
        ] {
            let request = PickerDeliverRequest {
                ticket: "placeholder-1".into(),
                content_hash: Fingerprint::of_bytes(mark.as_bytes()).as_str().into(),
                intent: return_to(DeliveryAction::Paste),
                refusal,
                delivery: id.repeat(32).try_into().unwrap(),
            };
            let context = Context {
                placeholder: Some(mark),
                system: app.system,
                destination: Some((&app, None)),
                ..Context::default()
            };
            let delivered = deliver(
                &engine,
                &settings,
                request,
                context,
                |_| true,
                |grant| {
                    assert_eq!(grant.plan.action, action);
                    assert_eq!(grant.text, mark);
                    assert!(grant.word.is_none() && grant.destination_send.is_none() && !grant.authorize_send);
                    Ok(DeliveryAck::Written)
                },
            )
            .unwrap();
            assert!(delivered.items.is_empty());
            assert_eq!(delivered.ack.unwrap(), DeliveryAck::Written);
        }
    }

    #[test]
    fn word_delivery_capabilities_match_on_mac_and_windows() {
        let paste = return_to(DeliveryAction::Paste);
        for (system, id) in [(System::Macos, "com.microsoft.Word"), (System::Windows, "WINWORD.EXE")] {
            for (intent, refusal, fields, format, live) in [
                (paste, None, None, "apa", true),
                (paste, None, Some(true), "apa", true),
                (paste, None, Some(false), "apa", false),
                (DeliveryIntent::Copy {}, None, None, "apa", false),
                (return_to(DeliveryAction::Copy), None, None, "apa", false),
                (paste, Some(CopyReason::TargetChanged), None, "apa", false),
                (paste, None, None, "pandoc", false),
            ] {
                let grant = desktop_grant(system, id, format, fields, None, intent, refusal);
                assert_eq!(
                    grant.word.is_some(),
                    live,
                    "{system:?}: {intent:?}, fields {fields:?}, format {format}"
                );
                if let Some(word) = grant.word {
                    assert_eq!(word.style, "apa");
                    assert_eq!(word.references.len(), 1);
                    assert!(!word.references[0].suppress_author);
                }
            }
        }
    }

    #[test]
    fn a_granted_paste_gives_the_clipboard_back_unless_turned_off() {
        for (setting, paste, expected) in [
            (None, true, true),
            (Some(true), true, true),
            (Some(true), false, false),
            (Some(false), true, false),
        ] {
            let intent = if paste {
                return_to(DeliveryAction::Paste)
            } else {
                DeliveryIntent::Copy {}
            };
            for (system, id) in [
                (System::Macos, "com.apple.TextEdit"),
                (System::Windows, "notepad.exe"),
                (System::Linux, "org.example.InventedEditor"),
            ] {
                let grant = desktop_grant(system, id, "apa", None, setting, intent, None);
                assert_eq!(grant.plan.action == DeliveryAction::Paste, paste, "{setting:?}");
                assert_eq!(grant.give_back, expected, "{setting:?}, paste {paste}");
            }
        }
    }

    #[test]
    fn a_late_paste_becomes_a_copy_that_says_why() {
        let late = Duration::from_millis(PASTE_DEADLINE_MS + 1_000);
        let ret = return_to(DeliveryAction::Paste);
        for (system, id) in [
            (System::Macos, "com.apple.TextEdit"),
            (System::Windows, "notepad.exe"),
            (System::Linux, "org.example.InventedEditor"),
        ] {
            let soon = desktop_grant(system, id, "apa", None, Some(true), ret, None);
            assert_eq!(
                (soon.plan.action, soon.plan.reason),
                (DeliveryAction::Paste, None),
                "{id}"
            );
            let grant = grant_after(late, system, id, "apa", None, Some(true), ret, None);
            assert_eq!(grant.text, "(Vale, 2024)", "{id}");
            assert_eq!(
                (grant.plan.action, grant.plan.reason),
                (DeliveryAction::Copy, Some(CopyReason::PasteExpired)),
                "{id}"
            );
            // The citation stays on the clipboard, so the earlier copy is not put back over it.
            assert!(!grant.give_back, "{id}");
        }
        // Word proves by itself that its document is in front, and a copy that was asked for has no reason.
        let word = grant_after(late, System::Windows, "WINWORD.EXE", "apa", None, None, ret, None);
        assert!(word.word.is_some() && word.plan.action == DeliveryAction::Paste);
        let copy = grant_after(
            late,
            System::Macos,
            "com.apple.TextEdit",
            "apa",
            None,
            None,
            DeliveryIntent::Copy {},
            None,
        );
        assert_eq!((copy.plan.action, copy.plan.reason), (DeliveryAction::Copy, None));
    }

    #[test]
    fn a_lost_answer_is_only_uncertain_while_an_app_may_have_the_citation() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        let id: ibis_core::contract::picker::DeliveryId = "a".repeat(32).try_into().unwrap();
        let claims = crate::delivered::Deliveries::beside(&settings);
        let receipt = || {
            let request = WriteLookup {
                operation: id.clone().into(),
                session: None,
            };
            resolve_write(&settings, request, Language::English, &settings::Portable::default())
                .map(|found| found.receipt)
        };
        // Never claimed: nothing can have happened.
        assert!(receipt().is_err());
        assert!(claims.claim(&id, WriteTarget::Document, None).unwrap());
        assert!(receipt().unwrap().is_none());
        claims.send(&id, None).unwrap();
        let said = receipt().unwrap().unwrap();
        assert_eq!(
            said.text,
            "Ibis can’t say whether the citation went in. Check the document."
        );
        assert!(said.show && said.needs_attention && said.say_outside && !said.counts_for_login);
        // Taken back: trying again is safe.
        claims.not_sent(&id).unwrap();
        assert!(receipt().unwrap().is_none());
        // A known outcome replaces the doubt, and stays.
        claims.send(&id, None).unwrap();
        let sent = DeliveryEffect::DestinationSent {
            send: DestinationSend::Confirmed,
            copied: true,
        };
        claims.finish(&id, sent).unwrap();
        assert!(claims.send(&id, None).is_err());
        assert_eq!(receipt().unwrap().unwrap().effect, sent);
    }

    #[test]
    fn a_direct_send_gets_seconds_or_is_not_tried() {
        let now = Instant::now();
        let whole = crate::Deadline::Delivery.duration();
        let left = |waited: u64| {
            let until = now + whole - Duration::from_millis(waited);
            (
                paste_left(until, now).as_millis(),
                send_left(until, now).map(|left| left.as_millis()),
            )
        };
        assert_eq!(left(0), (1_500, Some(5_000)));
        assert_eq!(left(1_499), (1, Some(5_000)));
        assert_eq!(left(6_000), (0, Some(3_000)));
        assert_eq!(left(8_800), (0, Some(200)));
        // Too little for Writer to answer, still enough for the shell.
        assert_eq!(left(8_801), (0, None));
        assert_eq!(left(9_999), (0, None));
    }

    #[test]
    fn a_changed_citation_goes_into_its_document_or_nowhere() {
        use serde_json::json;
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(&settings_path, r#"{"paste":true}"#).unwrap();
        for (serial, shown) in [DeliveryAction::Paste, DeliveryAction::Copy].into_iter().enumerate() {
            let mut session = tests::session(&engine, "apa");
            let typed = json!({"intent":"type","query":"lanterns"});
            let preview = tests::act(&mut session, &engine, typed).screen.preview.unwrap();
            let request = PickerDeliverRequest {
                ticket: preview.ticket,
                content_hash: preview.content_hash,
                intent: return_to(shown),
                refusal: None,
                delivery: serial.to_string().repeat(32).try_into().unwrap(),
            };
            let context = Context {
                // The document does not take it.
                corrected: Some(&|_| None),
                ..Context::default()
            };
            let failed = |_| -> io::Result<DeliveryAck> { panic!("it went somewhere else") };
            let error = deliver(&engine, &settings_path, request, context, |_| true, failed).err();
            assert!(matches!(
                error,
                Some(SessionError::Engine(error)) if error.reason == Some(ErrorReason::NotTaken)
            ));
        }
    }

    #[test]
    fn a_collected_citation_comes_back_unless_it_left_for_a_document() {
        use crate::delivered::Deliveries;
        use crate::picker::draft::Drafts;
        use ibis_core::contract::picker::DeliveryId;
        use serde_json::json;

        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(&settings_path, r#"{"paste":true}"#).unwrap();
        let (drafts, deliveries) = (Drafts::beside(&settings_path), Deliveries::beside(&settings_path));
        let ids = ["a", "b", "c", "d"].map(|id| DeliveryId::try_from(id.repeat(32)).unwrap());
        let paste = |id: &DeliveryId, expire_on_claim: bool, answer: io::Result<DeliveryAck>| {
            let mut session = tests::session(&engine, "apa");
            tests::act(&mut session, &engine, json!({"intent":"type","query":"lanterns"}));
            let preview = tests::act(&mut session, &engine, json!({"intent":"add"}))
                .screen
                .preview
                .unwrap();
            drafts.save(None, &session.draft()).unwrap();
            let request = PickerDeliverRequest {
                ticket: preview.ticket,
                content_hash: preview.content_hash,
                intent: return_to(DeliveryAction::Paste),
                refusal: None,
                delivery: id.clone(),
            };
            let start = Instant::now();
            let until = start + crate::Deadline::Delivery.duration();
            // Model a slow journal lock. Time advances only once the real claim is on disk.
            let now = || {
                if expire_on_claim && deliveries.contains(id) {
                    until
                } else {
                    start
                }
            };
            let context = Context {
                system: System::Linux,
                draft: session.draft().fingerprint(),
                until,
                now: &now,
                ..Context::default()
            };
            let mut left = false;
            let mut answer = Some(answer);
            let result = deliver(
                &engine,
                &settings_path,
                request,
                context,
                |_| true,
                |_| {
                    left = true;
                    answer.take().unwrap()
                },
            );
            if expire_on_claim {
                assert!(matches!(result, Err(SessionError::Engine(error)) if error.code == ErrorCode::TimedOut));
            }
            left
        };
        assert!(!paste(&ids[0], true, Ok(DeliveryAck::Written)));
        assert!(deliveries.contains(&ids[0]));
        assert!(drafts.unsent(None, &deliveries).is_some());
        // Even if the receipt is lost, a stopped paste and a refused write stay distinct.
        for (id, ack, effect) in [
            (&ids[1], DeliveryAck::Declined, DeliveryEffect::WriteFailed {}),
            (&ids[2], DeliveryAck::Stopped, DeliveryEffect::Stopped {}),
        ] {
            assert!(paste(id, false, Ok(ack)));
            assert!(drafts.unsent(None, &deliveries).is_some());
            let lookup = WriteLookup {
                operation: id.clone().into(),
                session: None,
            };
            let outcome = deliveries.lookup(&lookup).unwrap().unwrap();
            assert_eq!(outcome.status, ibis_core::contract::write::WriteStatus::Refused);
            assert_eq!(outcome.effect, Some(effect));
        }
        // The engine ends during the handover.
        assert!(paste(&ids[3], false, Err(io::ErrorKind::BrokenPipe.into())));
        assert!(drafts.unsent(None, &deliveries).is_none());
    }

    #[test]
    fn linux_desktop_delivery_requires_opt_in_and_claims_the_delivery_once() {
        use serde_json::json;

        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        let deliver_linux = |id: &str, until| {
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
                    refusal: None,
                    delivery: id.repeat(32).try_into().unwrap(),
                },
                Context {
                    system: System::Linux,
                    until,
                    ..Context::default()
                },
                |_| true,
                |grant| {
                    received = Some(grant);
                    Ok(DeliveryAck::Written)
                },
            )
            .map(|_| received.unwrap())
        };
        std::fs::write(&settings_path, r#"{"paste":false}"#).unwrap();
        assert!(
            matches!(deliver_linux("a", Instant::now()), Err(SessionError::Engine(error)) if error.code == ErrorCode::TimedOut)
        );
        let until = || Instant::now() + crate::Deadline::Delivery.duration();
        assert_eq!(
            deliver_linux("a", until()).unwrap().plan.reason,
            Some(CopyReason::PasteOff)
        );
        std::fs::write(&settings_path, r#"{"paste":true,"give_back_clipboard":true}"#).unwrap();
        let grant = deliver_linux("b", until()).unwrap();
        assert!(grant.plan.action == DeliveryAction::Paste);
        assert!(grant.give_back);
        assert!(
            matches!(deliver_linux("b", until()), Err(SessionError::Engine(error)) if error.code == ErrorCode::AlreadyDelivered)
        );
    }
}
