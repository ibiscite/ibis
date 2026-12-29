use super::PickerStatus;
use crate::settings::LibraryUndo;
use crate::{PreparedCitation, catalogue};
use ibis_core::contract::picker::{
    DeliveryReceipt, NoticeFeedback, NoticePrompt, PickerActionId, PickerFix, PickerNotice, PickerNoticeAction,
    PickerNoticeKind, PickerProblemKind, ProjectOpenReference, ProjectReferenceDecision,
};
use ibis_core::contract::{Language, Loss, LossField, LossReason, Notice};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

const REMOVAL_LIFETIME: Duration = Duration::from_secs(6);
const RECEIPT_LIFETIME: Duration = Duration::from_secs(3);
const REMARK_LIFETIME: Duration = Duration::from_secs(8);

struct Timed {
    notice: PickerNotice,
    until: Instant,
    paused: Option<Duration>,
}

impl Timed {
    fn show(&self, now: Instant) -> Option<PickerNotice> {
        let mut notice = self.notice.clone();
        if self.paused.is_none() {
            let left = self.until.checked_duration_since(now)?;
            if left.is_zero() {
                return None;
            }
            notice.remaining_ms = Some(left.as_millis().max(1) as u32);
        }
        Some(notice)
    }
}

#[derive(Default)]
pub(super) struct Notices {
    next: u64,
    standing: VecDeque<PickerNotice>,
    /// The newest change Undo takes back: a removed reference, or the library
    /// switch in `library`. One place, so the notice shown and Undo agree.
    undo: Option<Timed>,
    library: Option<LibraryUndo>,
    receipt: Option<Timed>,
    receipt_for_this_opening: bool,
    remark: Option<Timed>,
    document_remark: bool,
    resumed: Option<Timed>,
    current: Option<u64>,
}

impl super::PickerSession {
    pub(in crate::picker) fn set_document_remark(&mut self, text: String) {
        self.set_remark(text);
        self.notices.document_remark = true;
    }
}

impl Notices {
    fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn timed(&mut self, mut notice: PickerNotice, now: Instant, for_time: Duration) -> Timed {
        notice.id = self.id();
        Timed {
            notice,
            until: now + for_time,
            paused: None,
        }
    }

    pub fn opening(&mut self) {
        if let Some(id) = self.current {
            self.interact(id, false, Instant::now());
        }
        self.standing.clear();
        if self.receipt_for_this_opening {
            self.receipt = None;
        }
        self.clear_draft();
        self.remark = None;
        self.current = None;
    }

    pub fn clear_draft(&mut self) {
        self.clear_undo();
        self.resumed = None;
    }

    /// A later change to the citation is what Undo takes back from here.
    pub fn clear_undo(&mut self) {
        self.undo = None;
        self.library = None;
    }

    pub fn typed(&mut self) {
        self.remark = None;
        self.resumed = None;
    }

    pub fn set_removal(&mut self, text: String, now: Instant) {
        self.library = None;
        self.undo = Some(self.timed(undoable(text), now, REMOVAL_LIFETIME));
    }

    pub fn set_library_undo(&mut self, text: String, undo: LibraryUndo, now: Instant) {
        let left = undo.shown_until.saturating_duration_since(now);
        self.undo = Some(self.timed(undoable(text), now, left));
        self.library = Some(undo);
    }

    /// The library switch Undo takes back now. Like any Undo, it outlasts its notice.
    pub fn library_undo(&self, now: Instant) -> Option<u64> {
        self.library.filter(|undo| now < undo.until).map(|undo| undo.token)
    }

    pub fn set_receipt(&mut self, receipt: &DeliveryReceipt, now: Instant) {
        use ibis_core::contract::picker::{DeliveryEffect, DestinationSend};
        // Keep the explanation through the typing that stopped the write, never a new opening.
        self.receipt_for_this_opening = matches!(receipt.effect, DeliveryEffect::Stopped {});
        // A refused write stays with the draft and its recovery controls.
        self.receipt = match receipt.effect {
            DeliveryEffect::WriteFailed {} => None,
            _ if !receipt.show => None,
            DeliveryEffect::Copied { .. } => {
                let text = receipt
                    .copied_text
                    .as_ref()
                    .map_or_else(|| receipt.text.clone(), |copied| format!("{}\n{copied}", receipt.text));
                Some(self.timed(copy_notice(text, receipt.fix), now, RECEIPT_LIFETIME))
            }
            DeliveryEffect::Stopped {}
            | DeliveryEffect::Unknown { .. }
            | DeliveryEffect::DestinationSent {
                send: DestinationSend::Unconfirmed,
                ..
            }
            | DeliveryEffect::DestinationSent { copied: false, .. } => {
                Some(self.timed(remark(receipt.text.clone()), now, REMARK_LIFETIME))
            }
            DeliveryEffect::PasteSent {} | DeliveryEffect::WordInserted {} | DeliveryEffect::DestinationSent { .. } => {
                Some(self.timed(remark(receipt.text.clone()), now, RECEIPT_LIFETIME))
            }
        };
    }

    pub fn set_remark(&mut self, text: String, now: Instant) {
        self.document_remark = false;
        self.remark = Some(self.timed(remark(text), now, REMARK_LIFETIME));
    }

    pub fn set_resumed(&mut self, text: String, now: Instant) {
        self.resumed = Some(self.timed(resumed(text), now, REMARK_LIFETIME));
    }

    pub fn undo(&self, now: Instant) -> Option<PickerNotice> {
        self.undo.as_ref()?.show(now)
    }

    pub fn receipt(&self, now: Instant) -> Option<PickerNotice> {
        self.receipt.as_ref()?.show(now)
    }

    pub fn remark(&self, now: Instant) -> Option<PickerNotice> {
        self.remark.as_ref()?.show(now)
    }

    pub fn resumed(&self, now: Instant) -> Option<PickerNotice> {
        self.resumed.as_ref()?.show(now)
    }

    pub fn interact(&mut self, id: u64, paused: bool, now: Instant) {
        if self.current != Some(id) {
            return;
        }
        let timed = [&mut self.undo, &mut self.receipt, &mut self.remark, &mut self.resumed]
            .into_iter()
            .filter_map(Option::as_mut)
            .find(|timed| timed.notice.id == id);
        if let Some(timed) = timed {
            if paused && timed.paused.is_none() {
                timed.paused = timed.until.checked_duration_since(now).filter(|time| !time.is_zero());
            } else if !paused && let Some(left) = timed.paused.take() {
                timed.until = now + left;
            }
        }
    }

    pub fn shown(&mut self, notice: Option<&mut PickerNotice>, now: Instant) {
        let id = notice.map(|notice| {
            // Returning to the saved library can also bring back a draft or
            // an Undo button. Keep its action and explain where the other draft is.
            if self.document_remark
                && matches!(notice.kind, PickerNoticeKind::Undo | PickerNoticeKind::ResumedDraft)
                && let Some(message) = self.remark(now)
            {
                notice.text.push('\n');
                notice.text.push_str(&message.text);
            }
            if notice.id == 0 {
                let matching = self
                    .standing
                    .iter()
                    .find(|old| {
                        old.kind == notice.kind
                            && old.text == notice.text
                            && old.copies == notice.copies
                            && old.prompt == notice.prompt
                            && old.assistant_output.as_ref().map(|output| &output.id)
                                == notice.assistant_output.as_ref().map(|output| &output.id)
                    })
                    .map(|old| old.id);
                notice.id = matching.unwrap_or_else(|| self.id());
                if matching.is_none() {
                    self.standing.push_back(notice.clone());
                    if self.standing.len() > 24 {
                        self.standing.pop_front();
                    }
                }
            }
            notice.id
        });
        if let Some(previous) = self.current
            && Some(previous) != id
        {
            self.interact(previous, false, now);
        }
        self.current = id;
    }
}

pub(super) fn shortcut_tip(action: PickerActionId) -> Option<NoticePrompt> {
    match action {
        PickerActionId::Page => Some(NoticePrompt::PageTip),
        PickerActionId::Toggle => Some(NoticePrompt::AddTip),
        PickerActionId::Actions => Some(NoticePrompt::ActionsTip),
        _ => None,
    }
}

/// The catalogue of "Did you know?" tips: each prompt, its words, and the one
/// command that tries it, in the order they are offered.
pub(super) const TIPS: [(NoticePrompt, &str, Option<PickerActionId>); 8] = [
    // The footer's Commands button is always beside it.
    (NoticePrompt::CommandsTip, "picker-tip-card-commands", None),
    (NoticePrompt::PeekTip, "picker-tip-card-peek", None),
    (NoticePrompt::DetailsTip, "picker-tip-card-details", None),
    (NoticePrompt::LookupTip, "picker-tip-card-lookup", None),
    (NoticePrompt::DragTip, "picker-tip-card-drag", None),
    (NoticePrompt::BibliographyTip, "picker-tip-card-bibliography", None),
    (
        NoticePrompt::VerifyTip,
        "picker-tip-card-verify",
        Some(PickerActionId::VerifyCitations),
    ),
    (NoticePrompt::FieldTip, "picker-tip-card-fields", None),
];

/// The catalogue tip a feature's use makes needless.
fn feature_tip(action: PickerActionId) -> Option<NoticePrompt> {
    match action {
        PickerActionId::Peek | PickerActionId::QuickLookPdf => Some(NoticePrompt::PeekTip),
        PickerActionId::Page | PickerActionId::CitationDetails => Some(NoticePrompt::DetailsTip),
        PickerActionId::DeliverBibliography => Some(NoticePrompt::BibliographyTip),
        PickerActionId::VerifyCitations => Some(NoticePrompt::VerifyTip),
        PickerActionId::Actions => Some(NoticePrompt::CommandsTip),
        _ => None,
    }
}

pub(super) fn learned(intent: &ibis_core::contract::picker::PickerIntent) -> Vec<NoticePrompt> {
    use NoticePrompt::*;
    use ibis_core::contract::picker::PickerIntent;
    use ibis_core::search::query::filter_tokens;
    match intent {
        PickerIntent::InputUsed {
            action: Some(action),
            mouse,
        } => (!mouse)
            .then(|| shortcut_tip(*action))
            .flatten()
            .into_iter()
            .chain(feature_tip(*action))
            .collect(),
        PickerIntent::OpenPalette { .. } => vec![CommandsTip],
        PickerIntent::Type { query } if filter_tokens(query).next().is_some() => vec![FieldTip],
        PickerIntent::LookupPdf { .. } | PickerIntent::LookupText { .. } | PickerIntent::AddReference { .. } => {
            vec![LookupTip]
        }
        _ => Vec::new(),
    }
}

pub(super) fn is_tip(prompt: NoticePrompt) -> bool {
    !matches!(
        prompt,
        NoticePrompt::OpenAtLogin
            | NoticePrompt::RestartToUpdate
            | NoticePrompt::CrashReport
            | NoticePrompt::ProjectReference
    )
}

pub(super) fn resolve_action_label(notice: &mut PickerNotice, language: Language) {
    if notice.assistant_output.is_some() || notice.prompt == Some(NoticePrompt::ProjectReference) {
        return;
    }
    let id = match notice.action {
        // A failed refresh reads again from the same button: it offers to try again.
        Some(PickerNoticeAction::Fix) => notice.status.as_ref().and_then(|status| {
            let fix = status.fix?;
            Some(match (status.cause, fix) {
                (PickerProblemKind::LibraryRefreshFailed, PickerFix::ReloadLibrary) => "picker-try-again",
                _ => fix.label_id(),
            })
        }),
        Some(PickerNoticeAction::Undo) => Some("picker-undo"),
        Some(PickerNoticeAction::Respond) => match notice.prompt {
            Some(NoticePrompt::OpenAtLogin) => Some("picker-native-login-offer-turn-on"),
            Some(NoticePrompt::RestartToUpdate) => Some("picker-native-notice-restart-action"),
            Some(NoticePrompt::CrashReport) => Some("picker-native-notice-crash-action"),
            _ => None,
        },
        None if matches!(notice.kind, PickerNoticeKind::ResumedDraft) => Some("picker-native-start-over"),
        None => notice.command.map(crate::keys::label_id),
    };
    notice.command = match notice.action {
        Some(PickerNoticeAction::Undo) => Some(PickerActionId::Undo),
        Some(PickerNoticeAction::Respond) => Some(PickerActionId::RespondToNotice),
        Some(PickerNoticeAction::Fix) => notice.status.as_ref().and_then(|status| status.fix).and_then(|fix| {
            Some(match fix {
                PickerFix::ChooseLibrary => PickerActionId::ChooseLibrary,
                PickerFix::LocateLibrary => PickerActionId::LocateLibrary,
                PickerFix::ReloadLibrary => PickerActionId::Reload,
                PickerFix::ClearSearch => PickerActionId::ClearSearch,
                PickerFix::ChooseFormat => PickerActionId::Format,
                PickerFix::EditLocator | PickerFix::EditCitation => PickerActionId::Page,
                PickerFix::OpenZotero => PickerActionId::OpenSource,
                PickerFix::AllowPaste => PickerActionId::AllowPaste,
                PickerFix::AllowFileAccess => PickerActionId::AllowFileAccess,
                PickerFix::DeliverAgain => PickerActionId::Deliver,
                PickerFix::SaveCitationKeys => PickerActionId::SaveCitationKeys,
                PickerFix::AllowScreenRecording | PickerFix::UseCopiedScreenshot | PickerFix::AllowAutomation => {
                    return None;
                }
            })
        }),
        None if matches!(notice.kind, PickerNoticeKind::ResumedDraft) => Some(PickerActionId::StartOver),
        None => notice.command,
    };
    notice.action_label = id.map(|id| crate::catalogue::say(language, id, &[]));
    // One rule for every shell: a notice has a button exactly when it names a command, and the
    // button runs that command. A notice with no words for a button offers none.
    if notice.action_label.is_none() {
        notice.command = None;
    }
}

pub(super) fn problem(status: PickerStatus) -> PickerNotice {
    PickerNotice {
        id: 0,
        remaining_ms: None,
        text: status.text.clone(),
        kind: PickerNoticeKind::Problem,
        action: status.fix.is_some().then_some(PickerNoticeAction::Fix),
        action_label: None,
        command: (status.cause == PickerProblemKind::LibraryWarnings).then_some(PickerActionId::CheckLibrary),
        status: Some(status),
        dismissible: false,
        prompt: None,
        opening: 0,
        copies: None,
        assistant_output: None,
    }
}

pub(super) fn undoable(text: String) -> PickerNotice {
    PickerNotice {
        id: 0,
        remaining_ms: None,
        text,
        kind: PickerNoticeKind::Undo,
        // A button the shell keeps in view however long the reference's name is.
        action: Some(PickerNoticeAction::Undo),
        action_label: None,
        command: None,
        status: None,
        dismissible: false,
        prompt: None,
        opening: 0,
        copies: None,
        assistant_output: None,
    }
}

pub(super) fn prompt(text: String, prompt: NoticePrompt) -> PickerNotice {
    let tip = is_tip(prompt);
    PickerNotice {
        id: 0,
        remaining_ms: None,
        text,
        kind: if tip {
            PickerNoticeKind::Tip
        } else {
            PickerNoticeKind::Offer
        },
        action: (!tip).then_some(PickerNoticeAction::Respond),
        action_label: None,
        command: None,
        status: None,
        dismissible: true,
        prompt: Some(prompt),
        opening: 0,
        copies: None,
        assistant_output: None,
    }
}

/// A cited reference that is not in its project's `.bib`, until it is solved
/// or dismissed.
pub(super) fn project_reference(open: &ProjectOpenReference) -> PickerNotice {
    let solve = open
        .actions
        .first()
        .filter(|action| action.decision != ProjectReferenceDecision::Dismiss);
    PickerNotice {
        kind: PickerNoticeKind::Problem,
        action: solve.map(|_| PickerNoticeAction::Respond),
        action_label: solve.map(|action| action.label.clone()),
        command: solve.map(|_| PickerActionId::RespondToNotice),
        ..prompt(open.text.clone(), NoticePrompt::ProjectReference)
    }
}

/// The day's tip before anything is typed.
pub(super) fn tip(text: String, prompt: NoticePrompt, command: Option<PickerActionId>) -> PickerNotice {
    PickerNotice {
        command,
        ..self::prompt(text, prompt)
    }
}

pub(super) fn ai_additions(language: Language, count: usize) -> Option<PickerNotice> {
    if count == 0 {
        return None;
    }
    Some(PickerNotice {
        command: Some(PickerActionId::ReviewAiAdditions),
        ..remark(crate::catalogue::count_in(language, "ai-add-to-confirm", count)?)
    })
}

/// Why the preview lacks something the person typed, or has the same year
/// twice, in one line. `live` is a citation Word keeps up to date: the document
/// gives it its number and its year letter, so neither is missing there.
pub(in crate::picker) fn left_out(language: Language, citation: &PreparedCitation, live: bool) -> Option<String> {
    let result = citation.result();
    let numbered = result.notices.contains(&Notice::ReferenceEntry);
    let typed = |loss: &&Loss| {
        loss.reason != LossReason::Flattened
            && matches!(
                loss.field,
                LossField::Locator | LossField::Prefix | LossField::Suffix | LossField::AuthorSuppression
            )
    };
    if let Some(loss) = result.losses.iter().find(typed).filter(|_| !(live && numbered)) {
        let what = catalogue::say(language, &catalogue::id("loss", loss.field), &[]);
        if numbered && loss.field == LossField::Locator {
            return Some(catalogue::say(language, "picker-left-out-numbered", &[("what", &what)]));
        }
        // The same line can leave the picker on a receipt. Keep titles in the details.
        return Some(catalogue::say(language, "app-loss", &[("what", &what)]));
    }
    (!live && result.notices.contains(&Notice::YearSuffixWithheld))
        .then(|| catalogue::say(language, "picker-left-out-year-letters", &[]))
}

pub(super) fn remark(text: String) -> PickerNotice {
    PickerNotice {
        id: 0,
        remaining_ms: None,
        kind: PickerNoticeKind::Remark,
        text,
        action: None,
        action_label: None,
        command: None,
        status: None,
        dismissible: false,
        prompt: None,
        opening: 0,
        copies: None,
        assistant_output: None,
    }
}

pub(super) fn resumed(text: String) -> PickerNotice {
    PickerNotice {
        id: 0,
        remaining_ms: None,
        text,
        kind: PickerNoticeKind::ResumedDraft,
        action: None,
        action_label: None,
        command: None,
        status: None,
        dismissible: false,
        prompt: None,
        opening: 0,
        copies: None,
        assistant_output: None,
    }
}

pub(super) fn copy_notice(text: String, fix: Option<PickerFix>) -> PickerNotice {
    let status = fix.map(|fix| PickerStatus {
        kind: PickerProblemKind::PasteNotAllowed.kind(),
        cause: PickerProblemKind::PasteNotAllowed,
        subject: None,
        text: text.clone(),
        fix: Some(fix),
        item: None,
        occurrence: None,
    });
    PickerNotice {
        id: 0,
        remaining_ms: None,
        text,
        kind: PickerNoticeKind::Copy,
        action: fix.map(|_| PickerNoticeAction::Fix),
        action_label: None,
        command: None,
        status,
        dismissible: false,
        prompt: None,
        opening: 0,
        copies: None,
        assistant_output: None,
    }
}

/// Only a shown offer counts against the next opening. An answer or dismissal
/// retires a prompt independently of the one-opening cooldown.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NoticeMemory {
    pub previous_opening_offered: bool,
    pub retired: BTreeSet<String>,
    /// Absent until Done. After a skip the first three visible reminders teach both keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub welcome_practiced: Option<bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    tips_shown: BTreeMap<String, u8>,
    /// The day (counted from 1970) and the catalogue tip chosen for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    daily_tip: Option<(u32, NoticePrompt)>,
    /// The newest crash report answered or dismissed, by when it was written
    /// (seconds since 1970). Only a report written later is offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    crash_report_answered: Option<u64>,
}

fn prompt_id(prompt: NoticePrompt) -> String {
    match serde_json::to_value(prompt) {
        Ok(serde_json::Value::String(id)) => id,
        _ => String::new(),
    }
}

#[derive(Debug, Default)]
pub(super) struct NoticeOpening {
    active: bool,
    // The reminder can give way to a notice before its acknowledgement arrives.
    keys_offered: bool,
    keys_shown: bool,
    can_offer: bool,
    selected_offer: Option<NoticePrompt>,
    offer_shown: bool,
    selected_tip: Option<NoticePrompt>,
    tip_shown: bool,
}

/// Callers provide the facts that apply now. The picker owns which one is shown.
pub(super) struct NoticeCandidates<T> {
    pub problem: Option<T>,
    pub copy: Option<T>,
    pub resumed: Option<T>,
    pub remark: Option<T>,
    pub assistant: Option<T>,
    pub offers: Vec<(NoticePrompt, T)>,
    pub tip: Option<(NoticePrompt, T)>,
}

/// The notice line's precedence, including conditions that own the picker
/// before the normal opening's offers and receipts can be shown.
pub(super) struct NoticeProjection<'a> {
    pub loading: Option<PickerNotice>,
    pub library_ready: bool,
    pub reload: Option<PickerNotice>,
    pub screen_problem: Option<PickerNotice>,
    pub online: Option<PickerNotice>,
    pub undo: Option<PickerNotice>,
    pub ordinary: NoticeCandidates<PickerNotice>,
    pub warnings: Option<PickerNotice>,
    pub query: &'a str,
}

impl<T> Default for NoticeCandidates<T> {
    fn default() -> Self {
        Self {
            problem: None,
            copy: None,
            resumed: None,
            remark: None,
            assistant: None,
            offers: Vec::new(),
            tip: None,
        }
    }
}

impl NoticeOpening {
    pub fn project(&mut self, projection: NoticeProjection<'_>, memory: &NoticeMemory) -> Option<PickerNotice> {
        // A standing status never hides Undo: a library that opens slowly, or not at all, can be switched back.
        if projection.loading.is_some() || !projection.library_ready {
            // A manuscript can be chosen before there is any library.
            return projection
                .undo
                .or(projection.loading)
                .or(projection.online)
                .or(projection.ordinary.remark);
        }
        let mut ordinary = projection.ordinary;
        ordinary.problem = ordinary.problem.or(projection.undo);
        projection
            .reload
            .or(projection.screen_problem)
            .or(projection.online)
            .or_else(|| self.choose(ordinary, projection.query, memory))
            .or(projection.warnings)
    }

    pub fn begin(memory: &mut NoticeMemory) -> Self {
        Self {
            active: true,
            can_offer: !std::mem::take(&mut memory.previous_opening_offered),
            ..Self::default()
        }
    }

    pub fn can_teach(&self) -> bool {
        self.active && self.selected_tip.is_none()
    }

    pub fn teach_keys(&self, memory: &NoticeMemory) -> bool {
        self.active
            && memory.welcome_practiced == Some(false)
            // The third acknowledgement retires the next opening, never this one.
            && (self.keys_shown || !memory.is_retired(NoticePrompt::FirstKeysTip))
    }

    pub fn offer_keys(&mut self) {
        self.keys_offered = true;
    }

    pub fn accepts_shown(&self, prompt: NoticePrompt) -> bool {
        if prompt == NoticePrompt::FirstKeysTip {
            self.keys_offered && !self.keys_shown
        } else if is_tip(prompt) {
            self.selected_tip == Some(prompt) && !self.tip_shown
        } else {
            self.selected_offer == Some(prompt) && !self.offer_shown
        }
    }

    pub fn shown(&mut self, prompt: NoticePrompt) {
        if prompt == NoticePrompt::FirstKeysTip {
            self.keys_shown = true;
        } else if is_tip(prompt) {
            self.tip_shown = true;
        } else {
            self.offer_shown = true;
        }
    }

    pub fn choose<T>(&mut self, candidates: NoticeCandidates<T>, query: &str, memory: &NoticeMemory) -> Option<T> {
        // A resumed draft outranks a small surprise: the person needs to know
        // their citation is still there.
        let remark = candidates.remark.filter(|_| candidates.resumed.is_none());
        if let Some(notice) = candidates
            .problem
            .or(candidates.copy)
            .or(candidates.resumed)
            .or(remark)
            .or(candidates.assistant)
        {
            return Some(notice);
        }
        // A tip about what is on screen (a page, an identifier to add, Actions) comes
        // first; then an offer, which is rare and stops after three showings; then
        // the daily tip, which comes back tomorrow.
        let contextual = |prompt: NoticePrompt| {
            matches!(
                prompt,
                NoticePrompt::PageTip | NoticePrompt::AddTip | NoticePrompt::ActionsTip
            )
        };
        let (contextual_tip, daily_tip) = match candidates.tip {
            Some(tip) if contextual(tip.0) => (Some(tip), None),
            tip => (None, tip),
        };
        let teach = |tip: Option<(NoticePrompt, T)>, this: &mut Self| {
            let (prompt, notice) = tip?;
            ((contextual(prompt) || query.trim().is_empty())
                && (this.selected_tip == Some(prompt) || this.can_teach() && !memory.is_retired(prompt)))
            .then(|| {
                this.selected_tip = Some(prompt);
                notice
            })
        };
        if let Some(notice) = teach(contextual_tip, self) {
            return Some(notice);
        }
        if self.can_offer {
            let offer = candidates.offers.into_iter().find(|(prompt, _)| {
                self.selected_offer.is_none_or(|shown| shown == *prompt) && !memory.is_retired(*prompt)
            });
            if let Some((prompt, notice)) = offer {
                self.selected_offer = Some(prompt);
                return Some(notice);
            }
        }
        if self.selected_offer.is_some() {
            return None;
        }
        teach(daily_tip, self)
    }
}

impl NoticeMemory {
    pub fn is_empty(&self) -> bool {
        !self.previous_opening_offered
            && self.retired.is_empty()
            && self.welcome_practiced.is_none()
            && self.tips_shown.is_empty()
            && self.daily_tip.is_none()
            && self.crash_report_answered.is_none()
    }

    /// At most one catalogue tip a day: the day's choice stays until it is
    /// dismissed, used or shown enough; then nothing more that day.
    pub fn choose_daily_tip(&mut self, day: u32, available: impl Fn(NoticePrompt) -> bool) -> Option<NoticePrompt> {
        if let Some((chosen_day, prompt)) = self.daily_tip
            && chosen_day == day
        {
            return (available(prompt) && !self.is_retired(prompt)).then_some(prompt);
        }
        let prompt = TIPS
            .iter()
            .map(|(prompt, ..)| *prompt)
            .find(|prompt| available(*prompt) && !self.is_retired(*prompt))?;
        self.daily_tip = Some((day, prompt));
        Some(prompt)
    }

    /// The tip chosen for `day`, while it lasts.
    pub fn daily_tip(&self, day: u32) -> Option<NoticePrompt> {
        self.daily_tip
            .filter(|(chosen_day, prompt)| *chosen_day == day && !self.is_retired(*prompt))
            .map(|(_, prompt)| prompt)
    }
}

/// Days since 1970 in UTC: the unit of "one tip a day".
pub fn today(now: std::time::SystemTime) -> u32 {
    now.duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| u32::try_from(since.as_secs() / 86_400).unwrap_or(u32::MAX))
}

impl NoticeMemory {
    /// A restart is answered for one update only. Once the app stops offering
    /// one, the next update may offer it again.
    pub fn offered(&mut self, offers: &[NoticePrompt]) {
        if !offers.contains(&NoticePrompt::RestartToUpdate) {
            self.retired.remove(&prompt_id(NoticePrompt::RestartToUpdate));
        }
    }

    /// Whether the crash report written at `written` is still to be offered:
    /// answering one report leaves the next crash's report new.
    pub fn crash_report_is_new(&self, written: u64) -> bool {
        self.crash_report_answered.is_none_or(|answered| written > answered)
    }

    /// `crash_report` is when the report on offer was written, if one is.
    pub fn record(&mut self, prompt: NoticePrompt, feedback: NoticeFeedback, crash_report: Option<u64>) {
        if !is_tip(prompt) {
            self.previous_opening_offered = true;
        }
        if matches!(feedback, NoticeFeedback::Shown) {
            // A tip, or an offer of a setting, that has gone unanswered three times stops
            // asking. An update or a crash report is about a new event each time.
            let fades = is_tip(prompt) || prompt == NoticePrompt::OpenAtLogin;
            if fades && !self.is_retired(prompt) {
                let count = self.tips_shown.entry(prompt_id(prompt)).or_default();
                *count += 1;
                if *count == 3 {
                    self.retire(prompt);
                }
            }
        } else if prompt == NoticePrompt::CrashReport {
            if let Some(written) = crash_report {
                self.crash_report_answered = Some(self.crash_report_answered.map_or(written, |seen| seen.max(written)));
            }
        } else {
            self.retire(prompt);
        }
    }

    /// A crash report is answered by when it was written, never by its prompt.
    pub(crate) fn is_retired(&self, prompt: NoticePrompt) -> bool {
        prompt != NoticePrompt::CrashReport && self.retired.contains(&prompt_id(prompt))
    }

    pub(crate) fn retire(&mut self, prompt: NoticePrompt) {
        self.retire_id(prompt_id(prompt));
    }

    pub(crate) fn retire_id(&mut self, id: String) {
        self.tips_shown.remove(&id);
        self.retired.insert(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NoticePrompt::*;

    #[test]
    fn interacting_with_a_copy_receipt_holds_its_recovery_action() {
        let mut notices = Notices::default();
        let now = Instant::now();
        let copy = copy_notice("Invented permission refusal".into(), Some(PickerFix::AllowPaste));
        notices.receipt = Some(notices.timed(copy, now, RECEIPT_LIFETIME));
        let mut shown = notices.receipt(now).unwrap();
        notices.shown(Some(&mut shown), now);
        notices.interact(shown.id, true, now);
        let later = now + RECEIPT_LIFETIME;
        assert!(notices.receipt(later).is_some());
        notices.interact(shown.id, false, later);
        assert!(notices.receipt(later + RECEIPT_LIFETIME).is_none());
    }

    #[test]
    fn removal_has_six_seconds_of_unpaused_time_and_one_identity() {
        let mut notices = Notices::default();
        let started = Instant::now();
        notices.set_removal("Removed Invented bridges".into(), started);
        let mut notice = notices.undo(started).unwrap();
        let id = notice.id;
        assert_eq!(notice.remaining_ms, Some(6_000));
        notices.shown(Some(&mut notice), started);
        notices.interact(id, true, started + Duration::from_secs(2));
        let later = started + Duration::from_secs(60);
        let paused = notices.undo(later).unwrap();
        assert_eq!(paused.id, id);
        assert_eq!(paused.remaining_ms, None);
        // A delayed hover from a discarded notice cannot resume this one.
        notices.interact(id + 1, false, later);
        assert_eq!(notices.undo(later).unwrap().remaining_ms, None);
        notices.interact(id, false, later);
        assert_eq!(notices.undo(later).unwrap().remaining_ms, Some(4_000));
        assert!(notices.undo(later + Duration::from_secs(4)).is_none());
    }

    #[test]
    fn standing_notice_identity_survives_an_overlapping_notice() {
        let mut notices = Notices::default();
        let now = Instant::now();
        let mut first = prompt("Open at login?".into(), OpenAtLogin);
        notices.shown(Some(&mut first), now);
        let mut intervening = remark("Reloaded".into());
        notices.shown(Some(&mut intervening), now);
        let mut again = prompt("Open at login?".into(), OpenAtLogin);
        notices.shown(Some(&mut again), now);
        assert_ne!(first.id, intervening.id);
        assert_eq!(first.id, again.id);
    }

    #[test]
    fn ranks_delivery_draft_offer_and_tip() {
        let mut memory = NoticeMemory::default();
        let mut opening = NoticeOpening::begin(&mut memory);
        let candidates = |problem, copy, resumed| NoticeCandidates {
            problem,
            copy,
            resumed,
            remark: None,
            assistant: None,
            offers: vec![(OpenAtLogin, "open at login")],
            tip: Some((ShorthandTip, "try a locator")),
        };
        assert_eq!(
            opening.choose(candidates(Some("format"), Some("copy"), Some("draft")), "", &memory),
            Some("format")
        );
        assert_eq!(
            opening.choose(candidates(None, Some("copy"), Some("draft")), "", &memory),
            Some("copy")
        );
        assert_eq!(
            opening.choose(candidates(None, None, Some("draft")), "", &memory),
            Some("draft")
        );
        assert!(!memory.previous_opening_offered);
        assert_eq!(
            opening.choose(candidates(None, None, None), "moorings", &memory),
            Some("open at login")
        );
        assert!(!memory.previous_opening_offered);
        memory.record(OpenAtLogin, NoticeFeedback::Shown, None);
        assert!(memory.previous_opening_offered);
    }

    #[test]
    fn keeps_one_offer_and_skips_the_next_opening() {
        let mut memory = NoticeMemory::default();
        let mut first = NoticeOpening::begin(&mut memory);
        let login = || NoticeCandidates {
            offers: vec![(OpenAtLogin, "login")],
            ..Default::default()
        };
        let restart = || NoticeCandidates {
            offers: vec![(RestartToUpdate, "restart")],
            ..Default::default()
        };
        assert_eq!(first.choose(login(), "", &memory), Some("login"));
        assert_eq!(first.choose(login(), "", &memory), Some("login"));
        assert_eq!(first.choose(restart(), "", &memory), None);
        memory.record(OpenAtLogin, NoticeFeedback::Shown, None);
        let mut second = NoticeOpening::begin(&mut memory);
        assert_eq!(second.choose(restart(), "", &memory), None);
        let mut third = NoticeOpening::begin(&mut memory);
        assert_eq!(third.choose(restart(), "", &memory), Some("restart"));
    }

    #[test]
    fn an_unanswered_setting_offer_stops_after_three_showings() {
        let mut memory = NoticeMemory::default();
        for _ in 0..2 {
            memory.record(OpenAtLogin, NoticeFeedback::Shown, None);
            memory.record(RestartToUpdate, NoticeFeedback::Shown, None);
        }
        assert!(!memory.is_retired(OpenAtLogin));
        memory.record(OpenAtLogin, NoticeFeedback::Shown, None);
        memory.record(RestartToUpdate, NoticeFeedback::Shown, None);
        assert!(memory.is_retired(OpenAtLogin));
        // An update is a new event each time, so its offer never fades by count.
        assert!(!memory.is_retired(RestartToUpdate));
    }

    #[test]
    fn a_dismissed_restart_returns_for_the_next_update() {
        let mut memory = NoticeMemory::default();
        memory.record(RestartToUpdate, NoticeFeedback::Dismissed, None);
        memory.record(OpenAtLogin, NoticeFeedback::Dismissed, None);
        // While the same update waits, the answer stands.
        memory.offered(&[RestartToUpdate, OpenAtLogin]);
        assert!(memory.is_retired(RestartToUpdate));
        let restart = || NoticeCandidates {
            offers: vec![(RestartToUpdate, "restart")],
            ..Default::default()
        };
        memory.previous_opening_offered = false;
        assert_eq!(NoticeOpening::begin(&mut memory).choose(restart(), "", &memory), None);
        // Ibis restarted into it: the app offers no restart, so the next update may.
        memory.offered(&[OpenAtLogin]);
        memory.offered(&[]);
        assert_eq!(memory.retired, BTreeSet::from([prompt_id(OpenAtLogin)]));
        assert_eq!(
            NoticeOpening::begin(&mut memory).choose(restart(), "", &memory),
            Some("restart")
        );
    }

    #[test]
    fn an_answered_crash_report_leaves_the_next_crash_new() {
        let mut memory = NoticeMemory::default();
        assert!(memory.crash_report_is_new(1_000));
        memory.record(CrashReport, NoticeFeedback::Answered, Some(1_000));
        // The answered report stays answered, and so does any older one.
        assert!(!memory.crash_report_is_new(1_000) && !memory.crash_report_is_new(900));
        // The next crash's report is new, whatever the app offered meanwhile.
        memory.offered(&[]);
        assert!(memory.crash_report_is_new(1_060));
        memory.record(CrashReport, NoticeFeedback::Dismissed, Some(1_060));
        assert!(!memory.crash_report_is_new(1_060));
        // A report answered from before never moves the mark back.
        memory.record(CrashReport, NoticeFeedback::Dismissed, Some(900));
        assert!(!memory.crash_report_is_new(1_000));
        // The prompt itself is never retired, so no report hides the next.
        assert!(memory.retired.is_empty() && !memory.is_retired(CrashReport));
        assert!(!is_tip(CrashReport));
    }

    #[test]
    fn skips_retired_prompts_and_tips_during_search() {
        let mut memory = NoticeMemory::default();
        memory.retire(OpenAtLogin);
        let mut opening = NoticeOpening::begin(&mut memory);
        let candidates = || NoticeCandidates {
            offers: vec![(OpenAtLogin, "login")],
            tip: Some((ShorthandTip, "try a locator")),
            ..Default::default()
        };
        assert_eq!(opening.choose(candidates(), "moorings", &memory), None);
        assert_eq!(opening.choose(candidates(), " \t", &memory), Some("try a locator"));
        let mut opening = NoticeOpening::begin(&mut memory);
        memory.retire(ShorthandTip);
        assert_eq!(opening.choose(candidates(), "", &memory), None);
    }

    #[test]
    fn offers_one_unused_tip_a_day() {
        let mut memory = NoticeMemory::default();
        let all = |_| true;
        assert_eq!(memory.choose_daily_tip(100, all), Some(CommandsTip));
        // Using the feature retires its tip; nothing replaces it that day.
        for prompt in learned(&ibis_core::contract::picker::PickerIntent::OpenPalette { target: None }) {
            memory.retire(prompt);
        }
        assert_eq!(memory.choose_daily_tip(100, all), None);
        assert_eq!(memory.daily_tip(100), None);
        assert_eq!(memory.choose_daily_tip(101, |tip| tip != PeekTip), Some(DetailsTip));
        assert_eq!(memory.daily_tip(101), Some(DetailsTip));
        assert_eq!(memory.daily_tip(102), None);
        memory.record(DetailsTip, NoticeFeedback::Dismissed, None);
        assert_eq!(memory.choose_daily_tip(101, all), None);
        let next = memory.choose_daily_tip(102, all).unwrap();
        for _ in 0..3 {
            memory.record(next, NoticeFeedback::Shown, None);
        }
        assert_eq!(memory.daily_tip(102), None);
        assert_eq!(memory.choose_daily_tip(102, all), None);
    }
}
