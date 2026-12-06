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
    pub delivery_plan: DeliveryPlan,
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
    pub has_draft: bool,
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
        let editor = self.scope.is_some_and(|scope| scope.from == FormatFrom::Editor);
        let copy = if self.delivery_plan.action == DeliveryAction::Paste {
            super::delivery::copy_title(lang, false)
        } else {
            self.delivery_plan.title.clone()
        };
        let bar_title = self.delivery_plan.title.clone();
        let selected = self.highlight.is_some() && ready;
        let locate = self.library.is_some_and(|library| library.file.is_some() && !ready);
        let opens_zotero = self
            .library_problem
            .is_some_and(|problem| problem.fix == Some(PickerFix::OpenZotero));
        let can_format = ready && !editor && self.scope.is_some_and(|scope| !scope.requires_bibliography);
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
        let can_practice = self.library.is_none()
            && !editor
            && !self.practice
            && self.presentation.zotero_presence == Some(ZoteroPresence::Absent)
            && !self.presentation.has_previous_zotero;
        // Word's document commands show only in front of desktop Word.
        let in_word = self.target_app.is_some_and(|id| {
            ibis_core::destination::takes_word_fields(&ibis_core::destination::AppId {
                system: crate::SYSTEM,
                id: id.to_owned(),
            })
        });
        let can_restyle = ready
            && self
                .format
                .and_then(outputs::find)
                .is_some_and(|format| matches!(format.output, ibis_core::contract::OutputSpec::Csl { .. }));
        // Keys come from settings and the per-system defaults; shells map modifier names to their toolkit.
        #[rustfmt::skip]
        let commands = [
            (FocusFooter, w("picker-native-focus-footer"), "palette-citation", ready && !self.practice && !self.palette, LibraryRequired, true),
            (Toggle, toggle, "palette-citation", selected, Select, false),
            (Page, w("picker-native-edit-page"), "palette-citation", !self.entries.is_empty(), Select, true),
            (Peek, w("palette-peek"), "palette-citation", selected, Select, false),
            (Format, w(PickerFix::ChooseFormat.label_id()), "palette-citation", can_format, LibraryRequired, false),
            (WhyFormat, w(crate::keys::label_id(WhyFormat)), "palette-citation", can_format && self.format.and_then(outputs::find).is_some(), LibraryRequired, false),
            (KeepOrder, w("picker-keep-my-order"), "palette-citation", can_order, Order, false),
            (Undo, w("picker-undo"), "palette-citation", self.can_undo, NothingToUndo, false),
            (Redo, w(crate::keys::label_id(Redo)), "palette-citation", self.can_redo, NothingToRedo, false),
            (StartOver, w("picker-native-start-over"), "palette-citation", self.has_draft, NoDraft, false),
            (ClearSearch, w(PickerFix::ClearSearch.label_id()), "palette-citation", can_clear, EmptySearch, false),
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
            (LargerText, w("picker-native-text-larger"), "palette-ibis", larger, TextSize, false),
            (SmallerText, w("picker-native-text-smaller"), "palette-ibis", smaller, TextSize, false),
            (ResetTextSize, w("picker-native-text-reset"), "palette-ibis", reset, TextSize, false),
            (Settings, w("app-tray-settings"), "palette-ibis", true, LibraryRequired, false),
            (Actions, w("palette-actions-title"), "", true, LibraryRequired, false),
            (KeyboardHelp, w(crate::keys::label_id(KeyboardHelp)), "palette-ibis", true, LibraryRequired, false),
            (LargerPicker, w(crate::keys::label_id(LargerPicker)), "palette-ibis", true, LibraryRequired, true),
            (Copy, copy, "", self.can_deliver, NoCitation, false),
            (Deliver, if self.palette { w(crate::keys::label_id(Deliver)) } else { bar_title.clone() }, "", self.can_deliver, NoCitation, false),
            (Practice, w("setup-samples"), "", can_practice, LibraryRequired, true),
            (WordBibliography, w("picker-word-bibliography"), "palette-word", in_word && ready, LibraryRequired, false),
            (WordRefresh, w("picker-word-refresh"), "palette-word", in_word && ready, LibraryRequired, false),
            (WordRestyle, word(lang, "picker-word-restyle-named", &[("format", &format_name)]), "palette-word", in_word && can_restyle, LibraryRequired, false),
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
            .filter(|(id, _, _, _, _, mac_only)| {
                (!self.palette && *id != LargerPicker) || !mac_only || cfg!(target_os = "macos")
            })
            .filter(|(id, ..)| *id != SearchFromScreen || !crate::keys::defaults(*id, crate::SYSTEM).is_empty())
            .filter(|(id, ..)| in_word || !matches!(id, WordBibliography | WordRefresh | WordRestyle))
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
        let empty = if self.has_rows && (ready || self.practice) {
            None
        } else {
            use PickerEmptyKind as E;
            let (kind, title, detail, primary, secondary) = match self.library {
                _ if self.practice => (
                    E::PracticeSearch,
                    w("setup-sample-title"),
                    Some(w("setup-sample-search-help")),
                    None,
                    None,
                ),
                None if can_practice => (
                    E::PracticeOffer,
                    w("setup-sample-title"),
                    Some(w("picker-native-sample-intro")),
                    Some(Practice),
                    Some(ChooseLibrary),
                ),
                None => (
                    E::Choose,
                    w("library-none-chosen"),
                    Some(w("picker-native-choose-sources")),
                    Some(ChooseLibrary),
                    None,
                ),
                Some(library) if library.condition == PickerLibraryCondition::Missing => (
                    E::Missing,
                    word(lang, "picker-native-library-missing", &[("name", &library.name)]),
                    None,
                    Some(LocateLibrary),
                    None,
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
                    None,
                ),
                Some(library) if !self.query.trim().is_empty() => (
                    E::NoMatches,
                    word(lang, "picker-native-no-matches-in", &[("name", &library.name)]),
                    Some(w("picker-no-matches-hint")),
                    Some(ClearSearch),
                    Some(OpenSource),
                ),
                Some(library) if self.library_empty => (
                    E::NewLibrary,
                    word(lang, "library-empty-title", &[("name", &library.name)]),
                    Some(w("setup-empty-line")),
                    Some(OpenSource),
                    Some(ChooseLibrary),
                ),
                Some(_) => (
                    E::NewLibrary,
                    w("picker-type-to-find"),
                    Some(w("picker-native-search-hint")),
                    None,
                    None,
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
                })
            }
        };
        let enter_action = if self.palette {
            Some(PickerEnterAction::RunPalette)
        } else if empty.as_ref().is_some_and(|empty| {
            matches!(
                empty.kind,
                PickerEmptyKind::Choose
                    | PickerEmptyKind::PracticeOffer
                    | PickerEmptyKind::Missing
                    | PickerEmptyKind::Unreadable
            )
        }) {
            Some(PickerEnterAction::Recovery)
        } else if (ready || self.practice) && (self.can_deliver || self.practice) {
            Some(PickerEnterAction::Deliver)
        } else {
            None
        };
        let keys = crate::keys::navigation_keys(self.palette, cfg!(target_os = "macos"))
            .iter()
            .filter(|(label, _)| search_prompt.is_some() || *label == "picker-key-close")
            .map(|(label, keys)| PickerKey {
                label: w(label),
                keys: keys.iter().map(|key| (*key).to_owned()).collect(),
            })
            .chain(
                actions
                    .iter()
                    .filter(|action| {
                        !action.keys.is_empty()
                            && (action.enabled
                                || empty
                                    .as_ref()
                                    .and_then(|empty| empty.primary.as_ref())
                                    .is_some_and(|primary| primary.id == action.id))
                            && (!self.palette || matches!(action.id, Actions | KeyboardHelp))
                    })
                    .map(|action| PickerKey {
                        label: action.label.clone(),
                        keys: action.keys.clone(),
                    }),
            )
            .collect();
        PickerScreen {
            actions,
            empty,
            sections: Vec::new(),
            search_prompt: if self.palette {
                Some(w("palette-search-actions"))
            } else {
                search_prompt
            },
            empty_search_hint: None,
            chosen_label: None,
            filters: Vec::new(),
            sort: PickerSort::default(),
            sort_options: Vec::new(),
            preview: None,
            notice: None,
            enter_action,
            show_action_row: ready && !self.palette,
            expanded: false,
            keys,
            format_context,
            format_owner,
            remembered_format_owner,
            format_name,
            format_accessibility_label,
            delivery_plan: self.delivery_plan.clone(),
            copy_short_title: if editor {
                self.delivery_plan.short_title.clone()
            } else {
                w("key-copy")
            },
        }
    }

    fn refusal(&self, id: PickerActionId, reason: Refusal) -> PickerStatus {
        if matches!(
            id,
            PickerActionId::Deliver | PickerActionId::Copy | PickerActionId::Format | PickerActionId::WhyFormat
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
            FormatFrom::Editor => Some(w("picker-editor-waiting", &[("format", name)])),
        }
    }

    /// An app's readable name: the shell's for the app in front, else the
    /// destination table's. An ID alone, such as a bundle ID, is never shown.
    fn owner_name(&self, id: &str) -> Option<String> {
        owner_name(self.target_app, self.presentation.target_name.as_deref(), id)
    }
}

pub(super) fn owner_name(target_app: Option<&str>, target_name: Option<&str>, id: &str) -> Option<String> {
    if target_app.is_some_and(|app| app.eq_ignore_ascii_case(id))
        && let Some(name) = target_name
    {
        return Some(name.to_owned());
    }
    ibis_core::destination::lookup(&ibis_core::destination::AppId::named(id, crate::SYSTEM))
        .map(|app| app.name.to_owned())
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
