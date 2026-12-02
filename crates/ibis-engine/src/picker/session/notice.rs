use super::{PickerStatus, word};
use crate::catalogue::Language;
use crate::picker::{PickerActionId, PickerFix};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One piece of feedback, as it should appear in the picker's notice line.
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct PickerNotice {
    pub text: String,
    pub kind: PickerNoticeKind,
    pub action: Option<PickerNoticeAction>,
    pub action_label: Option<String>,
    pub command: Option<PickerActionId>,
    pub status: Option<PickerStatus>,
    pub dismissible: bool,
    pub prompt: Option<NoticePrompt>,
    pub opening: u64,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerNoticeKind {
    Problem,
    Removal,
    Copy,
    ResumedDraft,
    Offer,
    Tip,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerNoticeAction {
    Fix,
    StartOver,
    Respond,
}

impl PickerNotice {
    pub(super) fn resolve_action_label(&mut self, language: Language) {
        let id = match self.action {
            Some(PickerNoticeAction::Fix) => self
                .status
                .as_ref()
                .and_then(|status| status.fix)
                .map(|fix| fix.label_id()),
            Some(PickerNoticeAction::StartOver) => Some("picker-native-start-over"),
            Some(PickerNoticeAction::Respond) => match self.prompt {
                Some(NoticePrompt::OpenAtLogin) => Some("picker-native-login-offer-turn-on"),
                Some(NoticePrompt::RestartToUpdate) => Some("picker-native-notice-restart-action"),
                _ => None,
            },
            None => None,
        };
        self.command = match self.action {
            Some(PickerNoticeAction::StartOver) => Some(PickerActionId::StartOver),
            Some(PickerNoticeAction::Respond) => Some(PickerActionId::RespondToNotice),
            Some(PickerNoticeAction::Fix) => self.status.as_ref().and_then(|status| status.fix).map(|fix| match fix {
                PickerFix::ChooseLibrary => PickerActionId::ChooseLibrary,
                PickerFix::LocateLibrary => PickerActionId::LocateLibrary,
                PickerFix::ReloadLibrary => PickerActionId::Reload,
                PickerFix::ClearSearch => PickerActionId::ClearSearch,
                PickerFix::ChooseFormat => PickerActionId::Format,
                PickerFix::EditLocator | PickerFix::EditCitation => PickerActionId::Page,
            }),
            None => None,
        };
        self.action_label = id.map(|id| word(language, id, &[]));
    }

    pub(super) fn problem(status: PickerStatus) -> Self {
        Self {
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

    pub(super) fn removal(text: String) -> Self {
        Self {
            text,
            kind: PickerNoticeKind::Removal,
            action: None,
            action_label: None,
            command: None,
            status: None,
            dismissible: false,
            prompt: None,
            opening: 0,
        }
    }

    pub(super) fn prompt(text: String, prompt: NoticePrompt) -> Self {
        let tip = prompt == NoticePrompt::ShorthandTip;
        Self {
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

    pub(super) fn resumed(text: String) -> Self {
        Self {
            text,
            kind: PickerNoticeKind::ResumedDraft,
            action: Some(PickerNoticeAction::StartOver),
            action_label: None,
            command: None,
            status: None,
            dismissible: false,
            prompt: None,
            opening: 0,
        }
    }
}

/// The shell reports a capability; the engine chooses and localizes its message.
#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerNoticeCopyReason {
    PasteOff,
    NoTarget,
    CopyOnly,
    TargetChanged,
    SecureField,
    SecureInput,
    NoPermission,
    AccessibilityRequired,
    SelectionNotShown,
    Unavailable,
}

impl PickerNoticeCopyReason {
    pub(super) fn notice(self, language: Language) -> PickerNotice {
        let key = match self {
            Self::PasteOff => "picker-native-paste-off",
            Self::NoTarget => "picker-native-paste-no-target",
            Self::CopyOnly => "picker-native-paste-copy-only",
            Self::TargetChanged => "picker-native-paste-target-changed",
            Self::SecureField => "picker-native-paste-secure-field",
            Self::SecureInput => "picker-native-paste-secure-input",
            Self::NoPermission => "picker-native-paste-no-permission",
            Self::AccessibilityRequired => "picker-native-paste-accessibility-required",
            Self::SelectionNotShown => "picker-native-paste-selection-not-shown",
            Self::Unavailable => "picker-native-paste-unavailable",
        };
        PickerNotice {
            text: word(language, key, &[]),
            kind: PickerNoticeKind::Copy,
            action: None,
            action_label: None,
            command: None,
            status: None,
            dismissible: false,
            prompt: None,
            opening: 0,
        }
    }
}

/// Prompts that can be retired on this computer without retaining citation data.
#[derive(Clone, Copy, Debug, Deserialize, Eq, JsonSchema, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoticePrompt {
    OpenAtLogin,
    RestartToUpdate,
    ShorthandTip,
}

/// Only a shown offer counts against the next opening. An answer or dismissal
/// retires a prompt independently of the one-opening cooldown.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct NoticeMemory {
    pub previous_opening_offered: bool,
    pub retired: BTreeSet<NoticePrompt>,
}

#[derive(Debug, Default)]
pub(super) struct NoticeOpening {
    can_offer: bool,
    selected_offer: Option<NoticePrompt>,
}

/// Callers provide the facts that apply now. The picker owns which one is shown.
pub(super) struct NoticeCandidates<T> {
    pub problem: Option<T>,
    pub copy: Option<T>,
    pub resumed: Option<T>,
    pub offers: Vec<(NoticePrompt, T)>,
    pub tip: Option<(NoticePrompt, T)>,
}

impl<T> Default for NoticeCandidates<T> {
    fn default() -> Self {
        Self {
            problem: None,
            copy: None,
            resumed: None,
            offers: Vec::new(),
            tip: None,
        }
    }
}

impl NoticeOpening {
    pub fn begin(memory: &mut NoticeMemory) -> Self {
        Self {
            can_offer: !std::mem::take(&mut memory.previous_opening_offered),
            selected_offer: None,
        }
    }

    pub fn selected(&self, prompt: NoticePrompt) -> bool {
        self.selected_offer == Some(prompt)
    }

    pub fn choose<T>(&mut self, candidates: NoticeCandidates<T>, query: &str, memory: &NoticeMemory) -> Option<T> {
        if let Some(notice) = candidates.problem.or(candidates.copy).or(candidates.resumed) {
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
        candidates
            .tip
            .filter(|(prompt, _)| query.trim().is_empty() && !memory.retired.contains(prompt))
            .map(|(_, notice)| notice)
    }
}

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum NoticeFeedback {
    Shown,
    Answered,
    Dismissed,
}

impl NoticeMemory {
    pub fn is_empty(&self) -> bool {
        !self.previous_opening_offered && self.retired.is_empty()
    }

    pub fn record(&mut self, prompt: NoticePrompt, feedback: NoticeFeedback) {
        if prompt != NoticePrompt::ShorthandTip {
            self.previous_opening_offered = true;
        }
        if !matches!(feedback, NoticeFeedback::Shown) {
            self.retired.insert(prompt);
        }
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
    fn skips_retired_prompts_and_tips_during_search() {
        let mut memory = NoticeMemory::default();
        memory.retired.insert(OpenAtLogin);
        let mut opening = NoticeOpening::begin(&mut memory);
        let candidates = || NoticeCandidates {
            offers: vec![(OpenAtLogin, "login")],
            tip: Some((ShorthandTip, "try a locator")),
            ..Default::default()
        };
        assert_eq!(opening.choose(candidates(), "moorings", &memory), None);
        assert_eq!(opening.choose(candidates(), " \t", &memory), Some("try a locator"));
        memory.retired.insert(ShorthandTip);
        assert_eq!(opening.choose(candidates(), "", &memory), None);
    }
}
