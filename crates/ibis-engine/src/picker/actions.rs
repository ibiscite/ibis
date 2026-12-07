use super::{problem_status, word};
use crate::outputs;
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::{TextSize as Size, ZoteroPresence};
use ibis_core::contract::{ItemRef, Language};
use ibis_core::destination::FormatFrom;

pub(super) struct ScreenInput<'a> {
    pub language: Language,
    pub library: Option<&'a PickerLibrary>,
    pub library_problem: Option<&'a PickerStatus>,
    pub library_problem_detail: Option<&'a str>,
    pub practice: bool,
    pub presentation: &'a PickerPresentation,
    pub paste_allowed: bool,
    pub reference_list_count: usize,
    pub target_app: Option<&'a str>,
    pub query: &'a str,
    pub has_rows: bool,
    pub palette: bool,
    pub open_reference: bool,
    pub open_at_page: bool,
    pub reveal_in_zotero: bool,
    /// The open library holds no references at all.
    pub library_empty: bool,
    pub highlight: Option<&'a ItemRef>,
    pub entries: &'a [PickerEntry],
    pub can_keep_order: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub resumed: bool,
    pub scope: Option<&'a PickerFormatScope>,
    pub format: Option<&'a str>,
    pub held: bool,
    pub can_deliver: bool,
    pub notice: Option<&'a PickerNotice>,
    pub citation_problem: Option<&'a PickerStatus>,
    pub keys: &'a std::collections::BTreeMap<PickerActionId, Vec<String>>,
    pub online: &'a [PickerActionId],
    pub text_size: Size,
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
            .and_then(|id| self.owner_name(id));
        let remembered_format_owner = self
            .scope
            .and_then(|scope| scope.remembered_for.as_deref())
            .and_then(|id| self.owner_name(id));
        let format_context = self.format_context(
            &format_name,
            format_owner.as_deref(),
            remembered_format_owner.as_deref(),
        );
        let shares_references = self
            .format
            .and_then(outputs::find)
            .is_some_and(|format| format.exports_records);
        let paste_target = self
            .presentation
            .target_name
            .as_deref()
            .filter(|_| self.can_deliver && self.paste_allowed && !shares_references);
        let copy = w(if shares_references {
            "picker-native-copy-references"
        } else {
            "picker-native-copy-citation"
        });
        let bar_title =
            paste_target.map_or_else(|| copy.clone(), |app| word(lang, "picker-bar-paste", &[("app", app)]));
        let bar_short_title = w(if paste_target.is_some() {
            "picker-native-paste-short"
        } else {
            "key-copy"
        });
        let selected = self.highlight.is_some() && ready;
        let locate = self.library.is_some_and(|library| library.file.is_some() && !ready);
        let opens_zotero = self
            .library_problem
            .is_some_and(|problem| problem.fix == Some(PickerFix::OpenZotero));
        let can_format = ready && self.scope.is_some_and(|scope| !scope.requires_bibliography);
        let (larger, smaller, reset) = (
            self.text_size != Size::Larger,
            self.text_size != Size::Smaller,
            self.text_size != Size::Default,
        );
        let toggle = self
            .entries
            .iter()
            .find(|entry| entry.added && Some(&entry.row.id) == self.highlight)
            .map_or_else(
                || w("key-add-to-citation"),
                |entry| word(lang, "picker-remove-named", &[("name", &entry.row.title)]),
            );
        use PickerActionId::*;
        use Refusal::*;
        let can_order = self.can_keep_order && self.entries.iter().filter(|entry| entry.added).count() > 1;
        let notice_command = self.notice.and_then(|notice| notice.command);
        let dismissible = self.notice.is_some_and(|notice| notice.dismissible);
        let can_clear = !self.query.trim().is_empty();
        let has_reference_list = self.reference_list_count > 0;
        let reference_list_label = if self.paste_allowed && self.presentation.target_name.is_some() {
            w(crate::keys::label_id(ReferenceList))
        } else {
            w("picker-native-copy-reference-list")
        };
        let can_practice = self.library.is_none()
            && !self.practice
            && self.presentation.zotero_presence == Some(ZoteroPresence::Absent)
            && !self.presentation.has_previous_zotero;
        // Keys come from settings and the per-system defaults; shells map modifier names to their toolkit.
        #[rustfmt::skip]
        let commands = [
            (FocusFooter, w("picker-native-focus-footer"), "palette-citation", ready && !self.practice, LibraryRequired, true),
            (Toggle, toggle, "palette-citation", selected, Select, false),
            (Page, w("picker-native-edit-page"), "palette-citation", !self.entries.is_empty(), Select, true),
            (Peek, w("palette-peek"), "palette-citation", selected, Select, false),
            (Format, w(PickerFix::ChooseFormat.label_id()), "palette-citation", can_format, LibraryRequired, false),
            (KeepOrder, w("picker-keep-my-order"), "palette-citation", can_order, Order, false),
            (Undo, w("picker-undo"), "palette-citation", self.can_undo, NothingToUndo, false),
            (Redo, w(crate::keys::label_id(Redo)), "palette-citation", self.can_redo, NothingToRedo, false),
            (StartOver, w("picker-native-start-over"), "palette-citation", self.resumed, NoDraft, false),
            (ClearSearch, w(PickerFix::ClearSearch.label_id()), "palette-citation", can_clear, EmptySearch, false),
            (ReferenceList, reference_list_label, "palette-citation", has_reference_list, NoCitation, false),
            (SearchFromScreen, w(crate::keys::label_id(SearchFromScreen)), "palette-citation", ready && !self.practice, LibraryRequired, false),
            (RespondToNotice, w("picker-native-notice-restart-action"), "palette-citation", notice_command == Some(RespondToNotice), NoNotice, true),
            (DismissNotice, w("picker-native-notice-dismiss"), "palette-citation", dismissible, NoNotice, true),
            (AllowPaste, w(PickerFix::AllowPaste.label_id()), "", notice_command == Some(AllowPaste), NoNotice, true),
            (Library, w("picker-library-region"), "palette-library", self.library.is_some(), LibraryRequired, true),
            (OpenSource, w("picker-native-open-source"), "palette-library", ready || opens_zotero, LibraryRequired, true),
            (OpenReference, w(crate::keys::label_id(OpenReference)), "", self.open_reference, Select, false),
            (OpenAtPage, w(crate::keys::label_id(OpenAtPage)), "", self.open_at_page, OpenPage, false),
            (RevealInZotero, w(crate::keys::label_id(RevealInZotero)), "", self.reveal_in_zotero, Select, false),
            (LocateLibrary, w(PickerFix::LocateLibrary.label_id()), "palette-library", locate, NoMissingFile, true),
            (ChooseLibrary, w(PickerFix::ChooseLibrary.label_id()), "palette-library", true, LibraryRequired, false),
            (Reload, w(PickerFix::ReloadLibrary.label_id()), "palette-library", self.library.is_some(), LibraryRequired, false),
            (LargerText, w("picker-native-text-larger"), "palette-ibis", larger, TextSize, true),
            (SmallerText, w("picker-native-text-smaller"), "palette-ibis", smaller, TextSize, true),
            (ResetTextSize, w("picker-native-text-reset"), "palette-ibis", reset, TextSize, true),
            (Settings, w("app-tray-settings"), "palette-ibis", true, LibraryRequired, false),
            (Actions, w("palette-actions-title"), "", true, LibraryRequired, false),
            (Copy, copy, "", self.can_deliver, NoCitation, false),
            (Deliver, if self.palette { w(crate::keys::label_id(Deliver)) } else { bar_title.clone() }, "", self.can_deliver, NoCitation, false),
            (Practice, w("setup-samples"), "", can_practice, LibraryRequired, true),
        ];
        let actions = commands
            .into_iter()
            .chain(self.online.iter().map(|&id| {
                (
                    id,
                    w(crate::keys::label_id(id)),
                    "settings-online-actions",
                    true,
                    Select,
                    false,
                )
            }))
            .filter(|(_, _, _, _, _, mac_only)| {
                !self.palette || !mac_only || crate::SYSTEM == ibis_core::destination::System::Macos
            })
            .filter(|(id, ..)| *id != SearchFromScreen || !crate::keys::defaults(*id, crate::SYSTEM).is_empty())
            .filter(|(id, ..)| *id != ReferenceList || has_reference_list)
            .map(|(id, label, group, enabled, refusal, _)| {
                let label = match self.notice {
                    Some(notice) if notice.command == Some(id) => notice.action_label.clone().unwrap_or(label),
                    Some(notice) if id == DismissNotice && notice.prompt == Some(NoticePrompt::OpenAtLogin) => {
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
                    keys: self.keys.get(&id).cloned().unwrap_or_else(|| {
                        crate::keys::defaults(id, crate::SYSTEM)
                            .iter()
                            .map(|key| (*key).to_owned())
                            .collect()
                    }),
                }
            })
            .collect::<Vec<_>>();
        let reference_list_detail = self
            .presentation
            .target_name
            .as_deref()
            .or(self.target_app)
            .filter(|_| has_reference_list && self.query.trim().is_empty())
            .and_then(|app| {
                crate::catalogue::count_with(
                    lang,
                    "picker-native-reference-list-detail",
                    self.reference_list_count,
                    &[("app", app)],
                )
            });
        let empty = if self.has_rows || reference_list_detail.is_some() {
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
                    None,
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
                    Some(if opens_zotero { OpenSource } else { ChooseLibrary }),
                    if opens_zotero {
                        Some(ChooseLibrary)
                    } else {
                        locate.then_some(LocateLibrary)
                    },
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
                Some(library) if self.library_empty => (
                    E::NewLibrary,
                    word(lang, "library-empty-title", &[("name", &library.name)]),
                    Some(w("setup-empty-line")),
                    Some(OpenSource),
                    Some(ChooseLibrary),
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
                    (E::NoMatches | E::NewLibrary, OpenSource) => action.label = w("picker-native-open-library"),
                    (E::Unreadable, OpenSource) => action.label = w("picker-open-zotero"),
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
            reference_list_detail,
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
        problem_status(self.language, cause, id, None, fix, None)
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

    /// An app's readable name: the shell's for the app in front, else the
    /// destination table's. An ID alone, such as a bundle ID, is never shown.
    fn owner_name(&self, id: &str) -> Option<String> {
        if self.target_app.is_some_and(|app| app.eq_ignore_ascii_case(id))
            && let Some(name) = &self.presentation.target_name
        {
            return Some(name.clone());
        }
        ibis_core::destination::lookup(&ibis_core::destination::AppId::named(id, crate::SYSTEM))
            .map(|app| app.name.to_owned())
    }
}

enum Refusal {
    Select,
    NoCitation,
    LibraryRequired,
    Order,
    NothingToUndo,
    NothingToRedo,
    NoDraft,
    NoMissingFile,
    TextSize,
    EmptySearch,
    NoNotice,
    OpenPage,
}

impl Refusal {
    fn words(self) -> (&'static str, PickerProblemKind, Option<PickerFix>) {
        use PickerProblemKind as P;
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
            Self::NothingToRedo => ("picker-native-nothing-to-redo", P::NothingToRedo, None),
            Self::NoDraft => ("picker-native-no-draft", P::NoDraft, None),
            Self::NoMissingFile => ("picker-native-no-missing-file", P::NoMissingFile, None),
            Self::TextSize => ("picker-native-text-limit", P::TextSizeLimit, None),
            Self::EmptySearch => ("picker-native-no-search", P::NoSearch, None),
            Self::OpenPage => ("palette-page-example", P::NoSelection, None),
            Self::NoNotice => ("picker-native-no-notice", P::NoNotice, None),
        }
    }
}
