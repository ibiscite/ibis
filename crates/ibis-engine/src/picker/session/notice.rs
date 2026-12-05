use super::{PickerStatus, word};
use ibis_core::contract::Language;
use ibis_core::contract::picker::{
    NoticeFeedback, NoticePrompt, PickerActionId, PickerFix, PickerNotice, PickerNoticeAction, PickerNoticeCopyReason,
    PickerNoticeKind, PickerProblemKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

impl NoticeOpening {
    pub fn can_teach(&self, memory: &NoticeMemory) -> bool {
        memory.openings > 3 && self.selected_tip.is_none()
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

pub(super) fn learned(intent: &ibis_core::contract::picker::PickerIntent) -> Vec<NoticePrompt> {
    use NoticePrompt::*;
    use ibis_core::contract::picker::PickerIntent;
    use ibis_core::search::query::{ParsedQuery, palette_input};
    match intent {
        PickerIntent::InputUsed {
            action: Some(action),
            mouse: false,
        } => shortcut_tip(*action).into_iter().collect(),
        PickerIntent::Type { query } if super::accepts_query(query) => {
            if palette_input(query).is_some() {
                return vec![CommandsTip];
            }
            ParsedQuery::parse(query, &|| false)
                .into_iter()
                .flat_map(|parsed| parsed.explanation().terms)
                .filter_map(|term| match term.field.as_deref() {
                    Some("author") => Some(AuthorTip),
                    Some("year") => Some(YearTip),
                    _ => None,
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

pub(super) fn is_tip(prompt: NoticePrompt) -> bool {
    !matches!(prompt, NoticePrompt::OpenAtLogin | NoticePrompt::RestartToUpdate)
}

pub(super) fn resolve_action_label(notice: &mut PickerNotice, language: Language) {
    let id = match notice.action {
        Some(PickerNoticeAction::Fix) => notice
            .status
            .as_ref()
            .and_then(|status| status.fix)
            .map(|fix| fix.label_id()),
        Some(PickerNoticeAction::Undo) => Some("picker-undo"),
        Some(PickerNoticeAction::Respond) => match notice.prompt {
            Some(NoticePrompt::OpenAtLogin) => Some("picker-native-login-offer-turn-on"),
            Some(NoticePrompt::RestartToUpdate) => Some("picker-native-notice-restart-action"),
            _ => None,
        },
        None => None,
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
                PickerFix::AllowScreenRecording | PickerFix::UseCopiedScreenshot => return None,
            })
        }),
        None => None,
    };
    notice.action_label = id.map(|id| word(language, id, &[]));
}

pub(super) fn problem(status: PickerStatus) -> PickerNotice {
    PickerNotice {
        text: status.text.clone(),
        kind: PickerNoticeKind::Problem,
        action: status.fix.is_some().then_some(PickerNoticeAction::Fix),
        action_label: None,
        command: None,
        status: Some(status),
        dismissible: false,
        prompt: None,
        opening: 0,
    }
}

pub(super) fn removal(text: String) -> PickerNotice {
    PickerNotice {
        text,
        kind: PickerNoticeKind::Removal,
        // A button the shell keeps in view however long the reference's name is.
        action: Some(PickerNoticeAction::Undo),
        action_label: None,
        command: None,
        status: None,
        dismissible: false,
        prompt: None,
        opening: 0,
    }
}

pub(super) fn prompt(text: String, prompt: NoticePrompt) -> PickerNotice {
    let tip = is_tip(prompt);
    PickerNotice {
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
    }
}

pub(super) fn remark(text: String) -> PickerNotice {
    PickerNotice {
        kind: PickerNoticeKind::Remark,
        text,
        action: None,
        action_label: None,
        command: None,
        status: None,
        dismissible: false,
        prompt: None,
        opening: 0,
    }
}

pub(super) fn resumed(text: String) -> PickerNotice {
    PickerNotice {
        text,
        kind: PickerNoticeKind::ResumedDraft,
        // Start Over lives in the menu only.
        action: None,
        action_label: None,
        command: None,
        status: None,
        dismissible: false,
        prompt: None,
        opening: 0,
    }
}

pub(super) fn copy_notice(reason: PickerNoticeCopyReason, language: Language) -> PickerNotice {
    let key = match reason {
        PickerNoticeCopyReason::PasteOff => "picker-native-paste-off",
        PickerNoticeCopyReason::NoTarget => "picker-native-paste-no-target",
        PickerNoticeCopyReason::CopyOnly => "picker-native-paste-copy-only",
        PickerNoticeCopyReason::TargetChanged => "picker-native-paste-target-changed",
        PickerNoticeCopyReason::SecureField => "picker-native-paste-secure-field",
        PickerNoticeCopyReason::SecureInput => "picker-native-paste-secure-input",
        PickerNoticeCopyReason::NoPermission => "picker-native-paste-no-permission",
        PickerNoticeCopyReason::AccessibilityRequired => "picker-native-paste-accessibility-required",
        PickerNoticeCopyReason::SelectionNotShown => "picker-native-paste-selection-not-shown",
        PickerNoticeCopyReason::Unavailable => "picker-native-paste-unavailable",
    };
    let text = word(language, key, &[]);
    // Only the person can allow pasting; the notice offers the way.
    let allow = matches!(
        reason,
        PickerNoticeCopyReason::NoPermission | PickerNoticeCopyReason::AccessibilityRequired
    );
    let status = allow.then(|| PickerStatus {
        kind: PickerProblemKind::PasteNotAllowed.kind(),
        cause: PickerProblemKind::PasteNotAllowed,
        subject: None,
        text: text.clone(),
        fix: Some(PickerFix::AllowPaste),
        item: None,
    });
    PickerNotice {
        text,
        kind: PickerNoticeKind::Copy,
        action: allow.then_some(PickerNoticeAction::Fix),
        action_label: None,
        command: None,
        status,
        dismissible: false,
        prompt: None,
        opening: 0,
    }
}

/// Only a shown offer counts against the next opening. An answer or dismissal
/// retires a prompt independently of the one-opening cooldown.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NoticeMemory {
    pub previous_opening_offered: bool,
    pub retired: BTreeSet<NoticePrompt>,
    #[serde(skip_serializing_if = "is_zero")]
    pub openings: u8,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    tips_shown: BTreeMap<NoticePrompt, u8>,
}

fn is_zero(count: &u8) -> bool {
    *count == 0
}

#[derive(Debug, Default)]
pub(super) struct NoticeOpening {
    can_offer: bool,
    selected_offer: Option<NoticePrompt>,
    selected_tip: Option<NoticePrompt>,
    tip_shown: bool,
}

/// Callers provide the facts that apply now. The picker owns which one is shown.
pub(super) struct NoticeCandidates<T> {
    pub problem: Option<T>,
    pub copy: Option<T>,
    pub resumed: Option<T>,
    pub remark: Option<T>,
    pub offers: Vec<(NoticePrompt, T)>,
    pub tip: Option<(NoticePrompt, T)>,
}

impl<T> Default for NoticeCandidates<T> {
    fn default() -> Self {
        Self {
            problem: None,
            copy: None,
            resumed: None,
            remark: None,
            offers: Vec::new(),
            tip: None,
        }
    }
}

impl NoticeOpening {
    pub fn begin(memory: &mut NoticeMemory) -> Self {
        Self {
            can_offer: !std::mem::take(&mut memory.previous_opening_offered),
            ..Self::default()
        }
    }

    pub fn accepts_shown(&self, prompt: NoticePrompt) -> bool {
        if is_tip(prompt) {
            self.selected_tip == Some(prompt) && !self.tip_shown
        } else {
            self.selected_offer == Some(prompt)
        }
    }

    pub fn shown(&mut self, prompt: NoticePrompt) {
        if is_tip(prompt) {
            self.tip_shown = true;
        }
    }

    pub fn choose<T>(&mut self, candidates: NoticeCandidates<T>, query: &str, memory: &NoticeMemory) -> Option<T> {
        // A resumed draft outranks a small surprise: the person needs to know
        // their citation is still there.
        let remark = candidates.remark.filter(|_| candidates.resumed.is_none());
        if let Some(notice) = candidates.problem.or(remark) {
            return Some(notice);
        }
        if let Some((prompt, notice)) = candidates.tip
            && (matches!(
                prompt,
                NoticePrompt::PageTip | NoticePrompt::AddTip | NoticePrompt::ActionsTip
            ) || query.trim().is_empty())
            && (self.selected_tip == Some(prompt) || self.can_teach(memory) && !memory.retired.contains(&prompt))
        {
            self.selected_tip = Some(prompt);
            return Some(notice);
        }
        if let Some(notice) = candidates.copy.or(candidates.resumed) {
            return Some(notice);
        }
        if self.can_offer {
            let offer = candidates.offers.into_iter().find(|(prompt, _)| {
                self.selected_offer.is_none_or(|shown| shown == *prompt) && !memory.retired.contains(prompt)
            });
            if let Some((prompt, notice)) = offer {
                self.selected_offer = Some(prompt);
                return Some(notice);
            }
        }
        None
    }
}

impl NoticeMemory {
    pub fn is_empty(&self) -> bool {
        !self.previous_opening_offered && self.retired.is_empty() && self.openings == 0 && self.tips_shown.is_empty()
    }

    /// A restart is answered for one update only. Once the app stops offering
    /// one, Ibis runs that update, and the next update may offer a restart
    /// again. True when this forgets an answer, so the caller saves it.
    pub fn offered(&mut self, offers: &[NoticePrompt]) -> bool {
        !offers.contains(&NoticePrompt::RestartToUpdate) && self.retired.remove(&NoticePrompt::RestartToUpdate)
    }

    pub fn record(&mut self, prompt: NoticePrompt, feedback: NoticeFeedback) {
        if !is_tip(prompt) {
            self.previous_opening_offered = true;
        }
        if matches!(feedback, NoticeFeedback::Shown) {
            if is_tip(prompt) && !self.retired.contains(&prompt) {
                let count = self.tips_shown.entry(prompt).or_default();
                *count += 1;
                if *count == 2 {
                    self.retire(prompt);
                }
            }
        } else {
            self.retire(prompt);
        }
    }

    pub(crate) fn retire(&mut self, prompt: NoticePrompt) {
        self.tips_shown.remove(&prompt);
        self.retired.insert(prompt);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use NoticePrompt::*;

    #[test]
    fn ranks_delivery_draft_offer_and_tip() {
        let mut memory = NoticeMemory::default();
        let mut opening = NoticeOpening::begin(&mut memory);
        let candidates = |problem, copy, resumed| NoticeCandidates {
            problem,
            copy,
            resumed,
            remark: None,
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
        memory.record(OpenAtLogin, NoticeFeedback::Shown);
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
        memory.record(OpenAtLogin, NoticeFeedback::Shown);
        let mut second = NoticeOpening::begin(&mut memory);
        assert_eq!(second.choose(restart(), "", &memory), None);
        let mut third = NoticeOpening::begin(&mut memory);
        assert_eq!(third.choose(restart(), "", &memory), Some("restart"));
    }

    #[test]
    fn a_dismissed_restart_returns_for_the_next_update() {
        let mut memory = NoticeMemory::default();
        memory.record(RestartToUpdate, NoticeFeedback::Dismissed);
        memory.record(OpenAtLogin, NoticeFeedback::Dismissed);
        // While the same update waits, the answer stands.
        assert!(!memory.offered(&[RestartToUpdate, OpenAtLogin]));
        let restart = || NoticeCandidates {
            offers: vec![(RestartToUpdate, "restart")],
            ..Default::default()
        };
        memory.previous_opening_offered = false;
        assert_eq!(NoticeOpening::begin(&mut memory).choose(restart(), "", &memory), None);
        // Ibis restarted into it: the app offers no restart, so the next update may.
        assert!(memory.offered(&[OpenAtLogin]));
        assert!(!memory.offered(&[]));
        assert_eq!(memory.retired, BTreeSet::from([OpenAtLogin]));
        assert_eq!(
            NoticeOpening::begin(&mut memory).choose(restart(), "", &memory),
            Some("restart")
        );
    }

    #[test]
    fn skips_retired_prompts_and_tips_during_search() {
        let mut memory = NoticeMemory {
            openings: 4,
            ..NoticeMemory::default()
        };
        memory.retired.insert(OpenAtLogin);
        let mut opening = NoticeOpening::begin(&mut memory);
        let candidates = || NoticeCandidates {
            offers: vec![(OpenAtLogin, "login")],
            tip: Some((ShorthandTip, "try a locator")),
            ..Default::default()
        };
        assert_eq!(opening.choose(candidates(), "moorings", &memory), None);
        assert_eq!(opening.choose(candidates(), " \t", &memory), Some("try a locator"));
        let mut opening = NoticeOpening::begin(&mut memory);
        memory.retired.insert(ShorthandTip);
        assert_eq!(opening.choose(candidates(), "", &memory), None);
    }
}
