use super::{
    PickerEntry, PickerFix, PickerFormatScope, PickerLibrary, PickerLibraryCondition, PickerNotice,
    PickerNoticeCopyReason, PickerStatus, word,
};
use crate::{catalogue::Language, discovery::ZoteroPresence, format::FormatFrom, outputs};
use ibis_core::contract::ItemRef;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerPresentation {
    pub target_name: Option<String>,
    pub zotero_presence: Option<ZoteroPresence>,
    #[serde(default)]
    pub has_previous_zotero: bool,
    pub copy: Option<PickerNoticeCopyReason>,
    #[serde(default)]
    pub notice_surface: PickerNoticeSurface,
    pub text_percent: u16,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PickerNoticeSurface {
    /// Return may paste. The notice explains the current delivery.
    #[default]
    Delivery,
    /// Return always copies. One line holds both library warnings and delivery notices.
    CopyOnlyStatus,
}

#[derive(Serialize, JsonSchema)]
pub struct PickerScreen {
    pub actions: Vec<PickerAction>,
    pub empty: Option<PickerEmpty>,
    pub search_prompt: Option<String>,
    pub format_context: Option<String>,
    pub format_owner: Option<String>,
    pub remembered_format_owner: Option<String>,
    pub format_name: String,
    pub format_accessibility_label: String,
    pub bar_title: String,
    pub bar_short_title: String,
    pub copy_short_title: String,
    pub paste: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerActionId {
    FocusFooter,
    RespondToNotice,
    DismissNotice,
    Toggle,
    Page,
    Peek,
    Format,
    KeepOrder,
    Undo,
    StartOver,
    Library,
    OpenSource,
    LocateLibrary,
    ChooseLibrary,
    Reload,
    LargerText,
    SmallerText,
    Settings,
    Copy,
    Deliver,
    ClearSearch,
    Practice,
}

#[derive(Clone, Serialize, JsonSchema)]
pub struct PickerAction {
    pub id: PickerActionId,
    pub label: String,
    pub group: Option<String>,
    pub enabled: bool,
    pub refusal: Option<PickerStatus>,
    pub macos_key: Option<String>,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PickerEmptyKind {
    NewLibrary,
    NoMatches,
    Choose,
    PracticeOffer,
    PracticeSearch,
    Missing,
    Unreadable,
}

#[derive(Serialize, JsonSchema)]
pub struct PickerEmpty {
    pub kind: PickerEmptyKind,
    pub title: String,
    pub detail: Option<String>,
    pub primary: Option<PickerAction>,
    pub secondary: Option<PickerAction>,
    /// Return opens the recovery or practice action on these screens.
    pub return_runs_primary: bool,
}

pub(super) struct ScreenInput<'a> {
    pub language: Language,
    pub library: Option<&'a PickerLibrary>,
    pub library_problem: Option<&'a PickerStatus>,
    pub library_problem_detail: Option<&'a str>,
    pub practice: bool,
    pub presentation: &'a PickerPresentation,
    pub paste_allowed: bool,
    pub target_app: Option<&'a str>,
    pub query: &'a str,
    pub has_rows: bool,
    pub highlight: Option<&'a ItemRef>,
    pub entries: &'a [PickerEntry],
    pub can_keep_order: bool,
    pub can_undo: bool,
    pub resumed: bool,
    pub scope: Option<&'a PickerFormatScope>,
    pub format: Option<&'a str>,
    pub held: bool,
    pub can_deliver: bool,
    pub notice: Option<&'a PickerNotice>,
    pub citation_problem: Option<&'a PickerStatus>,
}

impl ScreenInput<'_> {
    pub fn screen(&self) -> PickerScreen {
        let lang = self.language;
        let w = |id| word(lang, id, &[]);
        let ready = self
            .library
            .is_some_and(|library| library.condition == PickerLibraryCondition::Ready);
        let search_prompt = (self.practice || ready).then(|| w("picker-search-label"));
        let format_name = self
            .format
            .and_then(outputs::find)
            .map(|format| super::output_name(format, lang))
            .unwrap_or_else(|| w("citations-unlisted"));
        let format_accessibility_label = word(lang, "picker-native-format-value", &[("format", &format_name)]);
        let format_owner = self
            .scope
            .and_then(|scope| scope.remembers_for.as_deref())
            .map(|id| self.owner_name(id));
        let remembered_format_owner = self
            .scope
            .and_then(|scope| scope.remembered_for.as_deref())
            .map(|id| self.owner_name(id));
        let format_context = self.format_context(
            &format_name,
            format_owner.as_deref(),
            remembered_format_owner.as_deref(),
        );
        let paste_target = self
            .presentation
            .target_name
            .as_deref()
            .filter(|_| self.can_deliver && self.paste_allowed);
        let copy = w("picker-native-copy-citation");
        let bar_title =
            paste_target.map_or_else(|| copy.clone(), |app| word(lang, "picker-bar-paste", &[("app", app)]));
        let bar_short_title = w(if paste_target.is_some() {
            "picker-native-paste-short"
        } else {
            "key-copy"
        });
        let selected = self.highlight.is_some() && ready;
        let locate = self.library.is_some_and(|library| library.file.is_some() && !ready);
        let can_format = ready && self.scope.is_some_and(|scope| !scope.requires_bibliography);
        let text_percent = self.presentation.text_percent.max(100);
        let toggle = self
            .entries
            .iter()
            .find(|entry| entry.added && Some(&entry.row.id) == self.highlight)
            .map_or_else(
                || w("key-add-to-citation"),
                |entry| {
                    let title = entry.row.title.clone().unwrap_or_else(|| w("picker-native-untitled"));
                    word(lang, "picker-remove-named", &[("name", &title)])
                },
            );
        use PickerActionId::*;
        use Refusal::*;
        let can_order = self.can_keep_order && self.entries.iter().filter(|entry| entry.added).count() > 1;
        let notice_command = self.notice.and_then(|notice| notice.command);
        let dismissible = self.notice.is_some_and(|notice| notice.dismissible);
        let can_clear = !self.query.trim().is_empty();
        let can_practice = self.library.is_none()
            && !self.practice
            && self.presentation.zotero_presence == Some(ZoteroPresence::Absent)
            && !self.presentation.has_previous_zotero;
        // The physical key name is shared; shells map modifier names to their toolkit.
        #[rustfmt::skip]
        let commands = [
            (FocusFooter, w("picker-native-focus-footer"), "palette-citation", ready, LibraryRequired, Some("Shift+Tab")),
            (Toggle, toggle, "palette-citation", selected, Select, Some("Shift+Return")),
            (Page, w("picker-native-edit-page"), "palette-citation", !self.entries.is_empty(), Select, Some("Command+l")),
            (Peek, w("palette-peek"), "palette-citation", selected, Select, Some("Command+y")),
            (Format, w(PickerFix::ChooseFormat.label_id()), "palette-citation", can_format, LibraryRequired, Some("Command+Shift+f")),
            (KeepOrder, w("picker-keep-my-order"), "palette-citation", can_order, Order, None),
            (Undo, w("picker-undo"), "palette-citation", self.can_undo, NothingToUndo, Some("Command+z")),
            (StartOver, w("picker-native-start-over"), "palette-citation", self.resumed, NoDraft, Some("Command+Backspace")),
            (ClearSearch, w(PickerFix::ClearSearch.label_id()), "palette-citation", can_clear, EmptySearch, Some("Control+Backspace")),
            (RespondToNotice, w("picker-native-notice-restart-action"), "palette-citation", notice_command == Some(RespondToNotice), NoNotice, Some("Command+Option+Return")),
            (DismissNotice, w("picker-native-notice-dismiss"), "palette-citation", dismissible, NoNotice, Some("Command+Option+Backspace")),
            (Library, w("picker-library-region"), "palette-library", self.library.is_some(), LibraryRequired, None),
            (OpenSource, w("picker-native-open-source"), "palette-library", ready, LibraryRequired, Some("Command+o")),
            (LocateLibrary, w(PickerFix::LocateLibrary.label_id()), "palette-library", locate, NoMissingFile, Some("Command+Option+o")),
            (ChooseLibrary, w(PickerFix::ChooseLibrary.label_id()), "palette-library", true, LibraryRequired, Some("Command+Shift+o")),
            (Reload, w(PickerFix::ReloadLibrary.label_id()), "palette-library", self.library.is_some(), LibraryRequired, Some("Command+r")),
            (LargerText, w("picker-native-text-larger"), "palette-ibis", text_percent < 200, TextSize, Some("Command+=")),
            (SmallerText, w("picker-native-text-smaller"), "palette-ibis", text_percent > 100, TextSize, Some("Command+-")),
            (Settings, w("app-tray-settings"), "palette-ibis", true, LibraryRequired, Some("Command+,")),
            (Copy, copy, "", self.can_deliver, NoCitation, Some("Option+Return")),
            (Deliver, bar_title.clone(), "", self.can_deliver, NoCitation, Some("Return")),
            (Practice, w("setup-samples"), "", can_practice, LibraryRequired, None),
        ];
        let actions = commands
            .into_iter()
            .map(|(id, label, group, enabled, refusal, macos_key)| {
                let label = match self.notice {
                    Some(notice) if notice.command == Some(id) => notice.action_label.clone().unwrap_or(label),
                    Some(notice) if id == DismissNotice && notice.prompt == Some(super::NoticePrompt::OpenAtLogin) => {
                        w("picker-native-login-offer-not-now")
                    }
                    _ => label,
                };
                let enabled = enabled || notice_command == Some(id);
                PickerAction {
                    id,
                    label,
                    group: (!group.is_empty()).then(|| w(group)),
                    enabled,
                    refusal: (!enabled).then(|| self.refusal(id, refusal)),
                    macos_key: macos_key.map(str::to_owned),
                }
            })
            .collect::<Vec<_>>();
        let empty = if self.has_rows {
            None
        } else {
            use PickerEmptyKind as E;
            let (kind, title, detail, primary, secondary, return_runs_primary) = match self.library {
                _ if self.practice => (
                    E::PracticeSearch,
                    w("setup-sample-title"),
                    Some(w("setup-sample-search-help")),
                    None,
                    None,
                    false,
                ),
                None if can_practice => (
                    E::PracticeOffer,
                    w("setup-sample-title"),
                    Some(w("picker-native-sample-intro")),
                    Some(Practice),
                    Some(ChooseLibrary),
                    true,
                ),
                None => (
                    E::Choose,
                    w("library-none-chosen"),
                    Some(w("picker-native-choose-sources")),
                    Some(ChooseLibrary),
                    None,
                    true,
                ),
                Some(library) if library.condition == PickerLibraryCondition::Missing => (
                    E::Missing,
                    word(lang, "picker-native-library-missing", &[("name", &library.name)]),
                    Some(w("picker-native-missing-hint")),
                    Some(LocateLibrary),
                    Some(ChooseLibrary),
                    true,
                ),
                Some(library) if library.condition == PickerLibraryCondition::Unreadable => (
                    E::Unreadable,
                    self.library_problem
                        .map(|problem| problem.text.clone())
                        .unwrap_or_else(|| word(lang, "picker-native-library-unreadable", &[("name", &library.name)])),
                    Some(
                        self.library_problem_detail
                            .map_or_else(|| w("picker-native-library-unreadable-hint"), str::to_owned),
                    ),
                    Some(ChooseLibrary),
                    locate.then_some(LocateLibrary),
                    true,
                ),
                Some(library) if !self.query.trim().is_empty() => (
                    E::NoMatches,
                    word(lang, "picker-native-no-matches-in", &[("name", &library.name)]),
                    Some(w("picker-no-matches-hint")),
                    Some(ClearSearch),
                    Some(OpenSource),
                    false,
                ),
                Some(_) => (
                    E::NewLibrary,
                    w("picker-type-to-find"),
                    Some(w("picker-native-search-hint")),
                    None,
                    None,
                    false,
                ),
            };
            let action = |id| {
                let mut action = actions.iter().find(|action| action.id == id)?.clone();
                match (kind, id) {
                    (E::NoMatches, OpenSource) => action.label = w("picker-native-open-library"),
                    (E::PracticeOffer, ChooseLibrary) => action.label = w("setup-own-library"),
                    _ => {}
                }
                Some(action)
            };
            if matches!(kind, E::NewLibrary) && !self.entries.is_empty() {
                None
            } else {
                Some(PickerEmpty {
                    kind,
                    title,
                    detail,
                    primary: primary.and_then(action),
                    secondary: secondary.and_then(action),
                    return_runs_primary,
                })
            }
        };
        PickerScreen {
            actions,
            empty,
            search_prompt,
            format_context,
            format_owner,
            remembered_format_owner,
            format_name,
            format_accessibility_label,
            bar_title,
            bar_short_title,
            copy_short_title: w("key-copy"),
            paste: paste_target.is_some(),
        }
    }

    fn refusal(&self, id: PickerActionId, reason: Refusal) -> PickerStatus {
        if matches!(
            id,
            PickerActionId::Deliver | PickerActionId::Copy | PickerActionId::Format
        ) && let Some(problem) = self.citation_problem
        {
            return problem.clone();
        }
        let reason = if matches!(reason, Refusal::NoCitation)
            && self
                .library
                .as_ref()
                .is_none_or(|library| library.condition != PickerLibraryCondition::Ready)
        {
            Refusal::LibraryRequired
        } else {
            reason
        };
        if matches!(reason, Refusal::LibraryRequired)
            && let Some(problem) = self.library_problem
        {
            return problem.clone();
        }
        let (id, cause, fix) = reason.words();
        PickerStatus::problem(self.language, cause, id, None, fix, None)
    }

    fn format_context(&self, name: &str, owner: Option<&str>, remembered_owner: Option<&str>) -> Option<String> {
        let scope = self.scope?;
        let w = |id, args: &[(&str, &str)]| word(self.language, id, args);
        if self.held {
            return Some(w("picker-format-held", &[("format", name)]));
        }
        if let Some(project) = scope.project.as_deref() {
            return Some(w(
                if scope.requires_bibliography {
                    "picker-native-format-project-blocked"
                } else {
                    "picker-native-format-project"
                },
                &[("name", project)],
            ));
        }
        match scope.from {
            FormatFrom::App => remembered_owner.map(|name| w("picker-format-remembered", &[("app", name)])),
            FormatFrom::Suggestion => Some(owner.map_or_else(
                || w("picker-format-suggestion", &[]),
                |name| w("picker-format-suggested", &[("app", name)]),
            )),
            FormatFrom::Yours => Some(w("picker-pick-heading-default", &[])),
            FormatFrom::Writing => None,
        }
    }

    fn owner_name(&self, id: &str) -> String {
        if self.target_app.is_some_and(|app| app.eq_ignore_ascii_case(id))
            && let Some(name) = &self.presentation.target_name
        {
            return name.clone();
        }
        id.to_owned()
    }
}

enum Refusal {
    Select,
    NoCitation,
    LibraryRequired,
    Order,
    NothingToUndo,
    NoDraft,
    NoMissingFile,
    TextSize,
    EmptySearch,
    NoNotice,
}

impl Refusal {
    fn words(self) -> (&'static str, super::PickerProblemKind, Option<PickerFix>) {
        use super::PickerProblemKind as P;
        match self {
            Self::Select => ("picker-native-select-reference", P::NoSelection, None),
            Self::NoCitation => ("picker-native-no-citation", P::NoSelection, None),
            Self::LibraryRequired => (
                "picker-native-choose-to-search",
                P::NoLibrary,
                Some(PickerFix::ChooseLibrary),
            ),
            Self::Order => ("picker-native-order-unavailable", P::OrderUnavailable, None),
            Self::NothingToUndo => ("picker-native-nothing-to-undo", P::NothingToUndo, None),
            Self::NoDraft => ("picker-native-no-draft", P::NoDraft, None),
            Self::NoMissingFile => ("picker-native-no-missing-file", P::NoMissingFile, None),
            Self::TextSize => ("picker-native-text-limit", P::TextSizeLimit, None),
            Self::EmptySearch => ("picker-native-no-search", P::NoSearch, None),
            Self::NoNotice => ("picker-native-no-notice", P::NoNotice, None),
        }
    }
}
