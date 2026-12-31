//! One plan for the footer and the held write, and one vocabulary for its outcome.
use super::{Bibliography, WriterBinding};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dispatch {
    Written,
    Declined,
    Stopped,
    Held,
}

use crate::citations::{SessionError, SessionId};
use crate::grants::Grants;
use crate::libreoffice::Given;
use crate::{Engine, settings};
use ibis_core::contract::picker::{
    DeliveryAction, DeliveryEffect, DeliveryIntent, DeliveryPlan, DestinationSend, PasteUncertainty,
    PickerDeliverRequest, PickerDeliverResult, PickerFix, PickerOver, PickerWordReference, WordInsertion, WordRefusal,
};
use ibis_core::contract::write::{WriteLookup, WriteResolution, WriteTarget};
use ibis_core::contract::{ClipboardContent, EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, Language};
use ibis_core::destination::{
    AppId, AppPaste, CitationHost, CopyReason, Decision, PASTE_DEADLINE_MS, PastePermission, System, Target,
    citation_host, decide, finds_in_app, paste_hazard, takes_word_fields,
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
    pub additions: &'a crate::logbook::citations::Additions,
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
    pub opened: crate::libreoffice::Opened,
    /// The document's own citation this changes. It goes there and nowhere else.
    pub corrected: Option<Corrects<'a>>,
    /// The text of the app in front that a paste replaces.
    pub over: Option<&'a PickerOver>,
    pub shares_references: bool,
    pub language: Language,
    /// An editor asked for the citation.
    pub editor: bool,
    pub bibliography: Option<&'a Bibliography>,
    pub project: Option<&'a settings::writings::Writing>,
    pub word_pane: bool,
    pub keep_open: bool,
}

#[cfg(test)]
static NO_ADDITIONS: std::sync::LazyLock<crate::logbook::citations::Additions> =
    std::sync::LazyLock::new(|| crate::logbook::citations::Additions::new("".into()));

#[cfg(test)]
impl Default for Context<'_> {
    fn default() -> Self {
        Self {
            placeholder: None,
            additions: &NO_ADDITIONS,
            draft: None,
            until: Instant::now() + crate::Deadline::Delivery.duration(),
            now: &Instant::now,
            system: crate::SYSTEM,
            destination: None,
            target_label: None,
            refusal: None,
            promised_editable: false,
            writer_binding: &WriterBinding::Ordinary,
            opened: crate::libreoffice::Opened::now(false),
            corrected: None,
            over: None,
            shares_references: false,
            language: Language::English,
            editor: false,
            bibliography: None,
            project: None,
            word_pane: false,
            keep_open: false,
        }
    }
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

/// Whether nothing but sending the paste keys is refused. Writer's add-on and Word's helper put the
/// citation in themselves and prove the document again before they write, so a place that couldn't be
/// proved for keys, or a password field elsewhere, doesn't stop them. The helper needs Accessibility.
pub(super) fn only_keys_refused(app: Option<&AppId>, reason: Option<CopyReason>) -> bool {
    match reason {
        None | Some(CopyReason::PasteUnavailable | CopyReason::SecureInput) => true,
        Some(CopyReason::PasteOff | CopyReason::AccessibilityRequired) => !app.is_some_and(takes_word_fields),
        _ => false,
    }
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

/// Copies made by row actions have no citation ticket. Never echo their payload.
pub(crate) fn copy_confirmation(language: Language, enabled: bool) -> Option<String> {
    enabled.then(|| delivery_words(language, crate::SYSTEM, None, "picker-delivery-copied", "explicit-copy"))
}

pub(super) fn permission_fix(system: System, reason: Option<CopyReason>) -> Option<PickerFix> {
    (system == System::Macos
        && matches!(
            reason,
            Some(CopyReason::NoPermission | CopyReason::AccessibilityRequired)
        ))
    .then_some(PickerFix::AllowPaste)
}

/// What the shell answered to a grant.
pub(super) struct Delivered {
    pub ack: io::Result<Dispatch>,
    pub items: Vec<ItemRef>,
    /// Still open: the receipt decides whether the references are added.
    pub owed: Option<crate::logbook::citations::Owed>,
    /// Writer took it and still works on it. Its answer settles the rest.
    pub at_work: Option<crate::libreoffice::AtWork>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum DocumentEnd<R> {
    Arrived,
    Refused(R),
    Unknown,
}

/// A reason for falling back to copy stays visible even with receipts off.
/// Only the live picker may display the granted citation.
pub(super) fn live_receipt(
    effect: DeliveryEffect,
    mut message: String,
    granted: Option<String>,
    preferences: &settings::Portable,
) -> Option<String> {
    if let DeliveryEffect::Copied { reason } = effect {
        if !preferences.show_copy_receipt() {
            return reason.map(|_| message);
        }
        if preferences.show_copied_text()
            && let Some(text) = granted
        {
            message.push('\n');
            message.push_str(&text);
        }
    }
    Some(message)
}

pub(super) fn receipt(
    effect: DeliveryEffect,
    language: Language,
    app: Option<&AppId>,
    target: Option<&str>,
    action: DeliveryAction,
    word: Option<WordInsertion>,
) -> (String, Option<PickerFix>) {
    let system = crate::SYSTEM;
    let say = |id| crate::catalogue::say(language, id, &[]);
    if action == DeliveryAction::SendToEditor
        && matches!(effect, DeliveryEffect::WordInserted {} | DeliveryEffect::PasteSent {})
    {
        // The Docs frame hands the choice to the sidebar before it writes.
        // Office uses the same payload for editable fields and plain text.
        let text = match app {
            None => say("picker-delivery-citation-selected"),
            Some(app) if takes_word_fields(app) && matches!(effect, DeliveryEffect::WordInserted {}) => {
                word_inserted(language, word.as_ref())
            }
            Some(_) => say("picker-delivery-text-inserted"),
        };
        return (text, None);
    }
    let mut fix = None;
    let text = match effect {
        DeliveryEffect::Copied { reason } => {
            if action == DeliveryAction::Paste {
                fix = permission_fix(system, reason);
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
        DeliveryEffect::WordInserted {} => word_inserted(language, word.as_ref()),
        DeliveryEffect::DestinationSent { send, .. } => say(if send == DestinationSend::Confirmed {
            "picker-delivery-app-confirmed-generic"
        } else {
            "picker-insert-unknown"
        }),
        DeliveryEffect::PasteSent {} => delivery_words(language, system, target, "picker-delivery-paste-sent", ""),
        DeliveryEffect::Unknown {
            uncertainty: PasteUncertainty::WordField,
        } if matches!(word, Some(WordInsertion::TrackingOff {})) => say("picker-word-tracking-off"),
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
        DeliveryEffect::Stopped {} => say("picker-delivery-stopped"),
        DeliveryEffect::WriteFailed {} => match &word {
            Some(WordInsertion::Damaged { message }) => message.clone(),
            Some(WordInsertion::Refused {
                reason: WordRefusal::Edited,
            }) => say("word-pane-refusal-kept-edited"),
            Some(WordInsertion::Refused {
                reason: WordRefusal::Held,
            }) => say("word-pane-refusal-kept-held"),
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
            _ => say("picker-delivery-write-failed"),
        },
    };
    (text, fix)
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
        if self.editor {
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

pub(super) fn resolve_write(settings: &Path, request: WriteLookup) -> Result<WriteResolution, EngineError> {
    let outcome = crate::logbook::Logbook::beside(settings)
        .lookup(&request)
        .map_err(|_| ErrorCode::SourceUnavailable)?
        .ok_or(ErrorCode::NotFound)?;
    Ok(WriteResolution { outcome })
}

/// Return and drag share the same project grant. Read outside the settings
/// lease, then check the project and the file again before releasing content.
pub(super) fn checked_project(
    additions: &crate::logbook::citations::Additions,
    writing: Option<&settings::writings::Writing>,
    citation: Option<&crate::service::PreparedCitation>,
) -> Result<Option<crate::ProjectRead>, SessionError> {
    let project = if let Some(citation) = citation.filter(|c| c.uses_citation_keys())
        && let Some(path) = writing.and_then(|w| w.bibliography.as_deref())
    {
        let read = additions.current(path);
        if !read.current_complete() {
            return Err(ErrorCode::SourceUnavailable.into());
        }
        // A picker sends without another review. Apply the bibliography writer's
        // key check before the paste, including ids and records without DOIs.
        for record in citation.records() {
            let key = record.citation_key().ok().flatten().ok_or(ErrorCode::BadInput)?;
            match read.check(key, Some(record)) {
                crate::KeyCheck::In { .. } | crate::KeyCheck::Missing => {}
                crate::KeyCheck::MayNameAnother {
                    doubt: crate::Doubt::Fields,
                    ..
                } if read
                    .record(key)
                    .is_some_and(|held| !ibis_sources::project::another_work(held, record)) => {}
                _ => return Err(ibis_core::contract::CitationError::ConflictingKey.into()),
            }
        }
        Some(read)
    } else {
        None
    };
    Ok(project)
}

pub(super) fn same_project(writing: Option<&settings::writings::Writing>, saved: Option<&settings::Settings>) -> bool {
    writing.is_none_or(|opened| saved.and_then(|s| settings::writings::find(s, &opened.name).ok()) == Some(opened))
}

/// The transport holds this turn through the acknowledgement. The leases
/// order format, library publication, and app policy with the native effect.
/// Check the project's file before the grant. [`crate::logbook::citations`] appends
/// missing entries only after delivery.
pub(super) fn deliver(
    engine: &Engine,
    settings_path: &Path,
    request: PickerDeliverRequest,
    context: Context<'_>,
    format_is_current: impl FnOnce(Option<&settings::Settings>) -> bool,
    mut write: impl FnMut(PickerDeliverResult) -> io::Result<Dispatch>,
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
        Some(_) if context.editor || context.corrected.is_some() || context.word_pane || bibliography.is_some() => {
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
    // A browser sidebar has no native Office target. It always receives
    // live fields and can only edit its document, never a project file.
    let sidebar = context.word_pane && context.destination.is_none();
    let writing = context.project.filter(|_| !sidebar);
    let project = checked_project(context.additions, writing, citation)?;
    settings::with_delivery_settings(settings_path, |saved| {
        if !format_is_current(saved) {
            return Err(SessionError::SnapshotChanged);
        }
        if !same_project(writing, saved) {
            return Err(SessionError::SnapshotChanged);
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
            WriterBinding::Verified { .. } => !context.promised_editable || request.intent.bibliography(),
        };
        let (copy, reason) = match request.intent {
            _ if context.editor || context.word_pane => (true, None),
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
        let mut plan = if context.editor && !matches!(request.intent, DeliveryIntent::Copy {}) {
            editor_plan(context.language)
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
            && only_keys_refused(context.destination.map(|(app, _)| app), reason)
            && (context.corrected.is_some()
                || context.destination.is_some_and(|(app, _)| {
                    word_fields && takes_word_fields(app)
                        || inserts_in_writer(app, saved.and_then(|settings| settings.portable.paste))
                }));
        if inserts && context.destination.is_some_and(|(app, _)| takes_word_fields(app)) {
            plan = make_plan(None, false, false);
        }
        let action = if inserts { DeliveryAction::Paste } else { plan.action };
        if context.corrected.is_some() && (!word_fields || action != DeliveryAction::Paste) {
            return Err(EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NotTaken).into());
        }
        let route = if citation.is_some() {
            context.write_plan(action, request.intent, word_fields)
        } else {
            Write::Clipboard
        };
        if route == Write::Writer && context.corrected.is_some() && context.writer_binding.token().is_none() {
            return Err(EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NotTaken).into());
        }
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
        let held_for_word = word.is_some() || matches!(route, Write::Pane { .. });
        let claims = crate::logbook::Logbook::beside(settings_path);
        let target = if held_for_word || action != DeliveryAction::Copy {
            WriteTarget::Document
        } else {
            WriteTarget::Clipboard
        };
        check_time()?;
        let mut owed = writing
            .zip(citation)
            .filter(|(writing, citation)| {
                bibliography.is_none() && crate::logbook::citations::Additions::wants(writing, citation)
            })
            .map(|(writing, citation)| context.additions.owe(&request.delivery, target, writing, citation))
            .transpose()?;
        if owed.is_none()
            && !claims
                .claim(&request.delivery, target)
                .map_err(|_| ErrorCode::SourceUnavailable)?
        {
            return Err(ErrorCode::AlreadyDelivered.into());
        }
        // The claim can wait for another process. Never send against older
        // evidence. The ungranted reservation is released on return.
        if project.is_some_and(|read| !read.is_current()) {
            return Err(SessionError::SnapshotChanged);
        }
        check_time()?;
        let send_until = send_left(context.until, now())
            .filter(|_| matches!(route, Write::Writer | Write::Lyx(_)))
            .map(|left| now() + left);
        // From here on the app may have it, whatever becomes of this turn.
        // Recorded first, so a lost answer is never taken for a citation not sent.
        let cayw = context.editor && action == DeliveryAction::SendToEditor;
        if send_until.is_some() || cayw {
            claims
                .sending(&request.delivery, context.draft.clone())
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
                    word: None,
                    over: None,
                })
            });
            matches!(answer, Ok(Dispatch::Held))
        };
        // Both bridges return None only while a guarded paste is still
        // possible. Even an unconfirmed claim consumes the insertion.
        let lyx = if let (Some(until), Write::Lyx(id)) = (send_until, &route)
            && let Some(keys) = citation_keys(engine, &items)
        {
            crate::lyx::cite(settings_path, &request.delivery, &keys, id, until, &mut authorize)
                .map_err(|_| ErrorCode::SourceUnavailable)?
        } else {
            None
        };
        let mut at_work = None;
        let sent = send_until.and_then(|until| match route {
            Write::Lyx(_) => lyx.map(Ok),
            Write::Writer => citation?.word_citation().and_then(|citation| {
                let whole = crate::Deadline::Delivery.duration();
                let pressed = context.until.checked_sub(whole);
                let corrected = match context.corrected {
                    Some(corrected) => Some(corrected(citation.references.clone())?),
                    None => None,
                };
                crate::libreoffice::cite(
                    &citation,
                    corrected.as_ref(),
                    context.writer_binding.token(),
                    context.opened,
                    pressed.unwrap_or(until),
                    until,
                    &mut authorize,
                )
                .map(|given| match given {
                    Given::Ended(DocumentEnd::Arrived) => Ok(DestinationSend::Confirmed),
                    Given::Ended(DocumentEnd::Refused(reason)) => Err(reason),
                    Given::Ended(DocumentEnd::Unknown) => Ok(DestinationSend::Unconfirmed),
                    Given::AtWork(work) => {
                        at_work = Some(work);
                        Ok(DestinationSend::Unconfirmed)
                    }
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
            && !matches!(answer, Ok(Dispatch::Held))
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
                at_work: None,
            });
        }
        // The add-on refused or never claimed its request. No fallback
        // follows a promised field, so the journal can settle it now.
        let destination_send = match sent {
            Some(Ok(send)) => Some(send),
            None if !promised || route != Write::Writer => None,
            refused => {
                claims
                    .finish(&request.delivery, DeliveryEffect::Stopped {})
                    .map_err(|_| ErrorCode::SourceUnavailable)?;
                return Err(match refused {
                    Some(Err(reason)) => SessionError::WriterRefused(reason),
                    _ => EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::NotTaken).into(),
                });
            }
        };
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
        let grant = PickerDeliverResult {
            authorize_send: false,
            text: content.text.to_owned(),
            html: content.html.filter(|_| !plain_bibliography).map(str::to_owned),
            rtf: content.rtf.filter(|_| !plain_bibliography).map(str::to_owned),
            plan,
            give_back,
            reopen: context.keep_open && !context.editor,
            destination_send,
            word,
            over,
        };
        // The transport refuses a late answer itself. It must still learn that the citation was sent.
        let in_time = || now() < context.until || destination_send.is_some();
        // Recorded at the last moment, and taken back if that took too long: only
        // what left Ibis may be in a document.
        let mut recorded = Ok(());
        if destination_send.is_none() && !cayw && in_time() {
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
            (Ok(Dispatch::Held), None) => owed,
            _ if at_work.is_some() => owed,
            (Ok(Dispatch::Declined | Dispatch::Stopped), None) => {
                if let Some(owed) = owed {
                    owed.failed();
                }
                None
            }
            (Err(_), None) => {
                drop(owed);
                None
            }
            (_, Some(DestinationSend::Unconfirmed)) if matches!(route, Write::Lyx(_)) => {
                // Leave the granted references for a person to confirm.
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
            _ if at_work.is_some() => None,
            (ack, Some(send)) => Some(DeliveryEffect::DestinationSent {
                send,
                copied: matches!(ack, Ok(Dispatch::Written)),
            }),
            (Ok(Dispatch::Declined), _) => Some(DeliveryEffect::WriteFailed {}),
            (Ok(Dispatch::Stopped), _) => Some(DeliveryEffect::Stopped {}),
            (Ok(Dispatch::Written), _) if context.editor => {
                Some(if matches!(request.intent, DeliveryIntent::Copy {}) {
                    DeliveryEffect::Copied { reason: None }
                } else {
                    DeliveryEffect::DestinationSent {
                        send: DestinationSend::Unconfirmed,
                        copied: false,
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
            if destination_send.is_some() && matches!(ack, Dispatch::Declined | Dispatch::Stopped) {
                Dispatch::Written
            } else {
                ack
            }
        });
        Ok(Delivered {
            ack: completed,
            items,
            owed,
            at_work,
        })
    })
    .map_err(|_| SessionError::from(ErrorCode::SourceUnavailable))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picker::tests;
    use ibis_core::contract::picker::{DeliveryId, PickerPreviewResult};

    #[test]
    fn pane_receipts_describe_the_host_and_the_kind_of_write() {
        let pane = |effect, app: Option<(System, &str)>| {
            let app = app.map(|(system, id)| AppId { system, id: id.into() });
            receipt(
                effect,
                Language::English,
                app.as_ref(),
                None,
                DeliveryAction::SendToEditor,
                None,
            )
            .0
        };
        for (system, id) in [
            (System::Windows, "EXCEL.EXE"),
            (System::Macos, "com.microsoft.Excel"),
            (System::Windows, "POWERPNT.EXE"),
            (System::Macos, "com.microsoft.Powerpoint"),
        ] {
            for effect in [DeliveryEffect::WordInserted {}, DeliveryEffect::PasteSent {}] {
                assert_eq!(pane(effect, Some((system, id))), "Inserted citation text.");
            }
        }
        let word = Some((System::Windows, "winword.exe"));
        assert_eq!(
            pane(DeliveryEffect::WordInserted {}, word),
            "Inserted an editable citation in Word."
        );
        assert_eq!(pane(DeliveryEffect::PasteSent {}, word), "Inserted citation text.");
        assert_eq!(pane(DeliveryEffect::WordInserted {}, None), "Citation selected.");
        assert_eq!(
            pane(
                DeliveryEffect::Unknown {
                    uncertainty: PasteUncertainty::NoAnswer
                },
                Some((System::Windows, "excel.exe"))
            ),
            "Ibis can’t say whether the citation went in. Check the document."
        );
    }

    fn return_to(shown: DeliveryAction) -> DeliveryIntent {
        DeliveryIntent::Return {
            shown,
            shown_reason: None,
        }
    }

    fn request(preview: PickerPreviewResult, intent: DeliveryIntent, delivery: DeliveryId) -> PickerDeliverRequest {
        PickerDeliverRequest {
            ticket: preview.ticket,
            content_hash: preview.content_hash,
            intent,
            refusal: None,
            delivery,
        }
    }

    /// What the engine grants when `waited` has already passed since Return.
    fn grant_after(
        waited: Duration,
        (system, id): (System, &str),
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
        let (preview, _draft) = tests::reviewed(&engine, format);
        let mut request = request(preview, intent, "a".repeat(32).try_into().unwrap());
        request.refusal = refusal;
        let mut received = None;
        // Only the requested delay counts, even if another test holds the settings writer.
        let now = Instant::now();
        deliver(
            &engine,
            &settings_path,
            request,
            Context {
                until: now + crate::Deadline::Delivery.duration() - waited,
                now: &|| now,
                system,
                destination: Some((&app, None)),
                ..Context::default()
            },
            |_| true,
            |grant| {
                received = Some(grant);
                Ok(Dispatch::Written)
            },
        )
        .unwrap()
        .ack
        .unwrap();
        received.unwrap()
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
        context.editor = true;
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
    fn copies_only_offer_a_paste_hint_when_requested() {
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
            let grant = grant_after(
                Duration::ZERO,
                (system, id),
                "apa",
                None,
                None,
                return_to(DeliveryAction::Paste),
                None,
            );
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
                    Ok(Dispatch::Written)
                },
            )
            .unwrap();
            assert!(delivered.items.is_empty());
            assert_eq!(delivered.ack.unwrap(), Dispatch::Written);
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
                (paste, Some(CopyReason::CopyOnly), None, "apa", false),
                (paste, Some(CopyReason::AccessibilityRequired), None, "apa", false),
                // Word's helper sends no keys, so what only stops keys doesn't stop it.
                (paste, Some(CopyReason::PasteUnavailable), None, "apa", true),
                (paste, Some(CopyReason::SecureInput), None, "apa", true),
                (paste, Some(CopyReason::PasteUnavailable), Some(false), "apa", false),
                (paste, None, None, "pandoc", false),
            ] {
                let grant = grant_after(Duration::ZERO, (system, id), format, fields, None, intent, refusal);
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
                let grant = grant_after(Duration::ZERO, (system, id), "apa", None, setting, intent, None);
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
            let soon = grant_after(Duration::ZERO, (system, id), "apa", None, Some(true), ret, None);
            assert_eq!(
                (soon.plan.action, soon.plan.reason),
                (DeliveryAction::Paste, None),
                "{id}"
            );
            let grant = grant_after(late, (system, id), "apa", None, Some(true), ret, None);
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
        let word = grant_after(late, (System::Windows, "WINWORD.EXE"), "apa", None, None, ret, None);
        assert!(word.word.is_some() && word.plan.action == DeliveryAction::Paste);
        let copy = grant_after(
            late,
            (System::Macos, "com.apple.TextEdit"),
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
        let claims = crate::logbook::Logbook::beside(&settings);
        let effect = || {
            let request = WriteLookup {
                operation: id.clone().into(),
            };
            resolve_write(&settings, request).map(|found| found.outcome.effect)
        };
        // Never claimed: nothing can have happened.
        assert!(effect().is_err());
        assert!(claims.claim(&id, WriteTarget::Document).unwrap());
        assert!(effect().unwrap().is_none());
        claims.sending(&id, None).unwrap();
        assert_eq!(
            effect().unwrap(),
            Some(DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::NoAnswer,
            })
        );
        // Taken back: trying again is safe.
        claims.not_sent(&id).unwrap();
        assert!(effect().unwrap().is_none());
        // A known outcome replaces the doubt, and stays.
        claims.sending(&id, None).unwrap();
        let sent = DeliveryEffect::DestinationSent {
            send: DestinationSend::Confirmed,
            copied: true,
        };
        claims.finish(&id, sent).unwrap();
        assert!(claims.sending(&id, None).is_err());
        assert_eq!(effect().unwrap(), Some(sent));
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
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(&settings_path, r#"{"paste":true,"word_fields":true}"#).unwrap();
        let app = AppId::named("soffice.exe", System::Windows);
        let opened = WriterBinding::Verified {
            token: "a".repeat(32),
            correction: None,
        };
        for (serial, (shown, binding)) in [
            (DeliveryAction::Paste, &opened),
            (DeliveryAction::Copy, &opened),
            (DeliveryAction::Paste, &WriterBinding::Ordinary),
        ]
        .into_iter()
        .enumerate()
        {
            let (preview, _draft) = tests::reviewed(&engine, "apa");
            let request = request(
                preview,
                return_to(shown),
                serial.to_string().repeat(32).try_into().unwrap(),
            );
            let context = Context {
                system: app.system,
                destination: Some((&app, None)),
                refusal: Some(CopyReason::PasteUnavailable),
                promised_editable: true,
                writer_binding: binding,
                // The document does not take it.
                corrected: Some(&|_| None),
                ..Context::default()
            };
            let failed = |_| -> io::Result<Dispatch> { panic!("it went somewhere else") };
            let lookup = WriteLookup {
                operation: request.delivery.clone().into(),
            };
            let error = deliver(&engine, &settings_path, request, context, |_| true, failed).err();
            assert!(matches!(
                error,
                Some(SessionError::Engine(error)) if error.reason == Some(ErrorReason::NotTaken)
            ));
            let write = crate::logbook::Logbook::beside(&settings_path).lookup(&lookup).unwrap();
            if shown == DeliveryAction::Paste && binding.token().is_some() {
                assert_eq!(write.unwrap().effect, Some(DeliveryEffect::Stopped {}));
            } else {
                // A copy or an unbound replacement is refused before claiming a write.
                assert!(write.is_none());
            }
        }
    }

    #[test]
    fn a_collected_citation_comes_back_unless_it_left_for_a_document() {
        use crate::logbook::Logbook;
        use crate::picker::draft::Drafts;

        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        std::fs::write(&settings_path, r#"{"paste":true}"#).unwrap();
        let (drafts, deliveries) = (Drafts::beside(&settings_path), Logbook::beside(&settings_path));
        let ids = ["a", "b", "c", "d"].map(|id| DeliveryId::try_from(id.repeat(32)).unwrap());
        let paste = |id: &DeliveryId, expire_on_claim: bool, answer: io::Result<Dispatch>| {
            let (preview, _draft) = tests::reviewed(&engine, "apa");
            drafts.save(None, &_draft).unwrap();
            let request = request(preview, return_to(DeliveryAction::Paste), id.clone());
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
                draft: _draft.fingerprint(),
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
        assert!(!paste(&ids[0], true, Ok(Dispatch::Written)));
        assert!(deliveries.contains(&ids[0]));
        assert!(matches!(
            drafts.recover(None, &deliveries),
            Some((_, _, crate::logbook::delivery::Whereabouts::NotSent, _))
        ));
        // Even if the receipt is lost, a stopped paste and a refused write stay distinct.
        for (id, ack, effect) in [
            (&ids[1], Dispatch::Declined, DeliveryEffect::WriteFailed {}),
            (&ids[2], Dispatch::Stopped, DeliveryEffect::Stopped {}),
        ] {
            assert!(paste(id, false, Ok(ack)));
            assert!(matches!(
                drafts.recover(None, &deliveries),
                Some((_, _, crate::logbook::delivery::Whereabouts::NotSent, _))
            ));
            let lookup = WriteLookup {
                operation: id.clone().into(),
            };
            let outcome = deliveries.lookup(&lookup).unwrap().unwrap();
            assert_eq!(outcome.status, ibis_core::contract::write::WriteStatus::Refused);
            assert_eq!(outcome.effect, Some(effect));
        }
        // The engine ends during the handover.
        assert!(paste(&ids[3], false, Err(io::ErrorKind::BrokenPipe.into())));
        assert!(matches!(
            drafts.recover(None, &deliveries),
            Some((_, _, crate::logbook::delivery::Whereabouts::Sent, _))
        ));
    }

    #[test]
    fn linux_desktop_delivery_requires_opt_in_and_claims_the_delivery_once() {
        let (dir, engine) = tests::two_books();
        let settings_path = dir.path().join("settings.json");
        let deliver_linux = |id: &str, until| {
            let (preview, _draft) = tests::reviewed(&engine, "apa");
            let mut received = None;
            deliver(
                &engine,
                &settings_path,
                request(
                    preview,
                    return_to(DeliveryAction::Paste),
                    id.repeat(32).try_into().unwrap(),
                ),
                Context {
                    system: System::Linux,
                    until,
                    ..Context::default()
                },
                |_| true,
                |grant| {
                    received = Some(grant);
                    Ok(Dispatch::Written)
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
