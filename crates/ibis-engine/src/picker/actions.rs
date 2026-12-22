use super::problem_status;
use super::session::surface::Surface;
use crate::outputs;
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::{PickerSize, TextSize as Size, ZoteroPresence};
use ibis_core::contract::{Language, LibraryKind};
use ibis_core::destination::FormatFrom;

pub(super) struct ScreenInput<'a> {
    pub language: Language,
    pub library: Option<&'a PickerLibrary>,
    pub library_problem: Option<&'a PickerStatus>,
    pub library_problem_detail: Option<&'a str>,
    pub practice: bool,
    pub presentation: &'a PickerPresentation,
    pub delivery_plan: DeliveryPlan,
    pub reference_list: Option<(usize, DeliveryPlan)>,
    /// The reference list holds BibTeX for citation keys, not a bibliography.
    pub reference_list_bibtex: bool,
    pub target_app: Option<&'a str>,
    pub query: &'a str,
    pub has_rows: bool,
    pub palette: bool,
    pub open_reference: bool,
    pub open_at_page: bool,
    pub quick_look: bool,
    pub reveal_in_zotero: bool,
    /// The open library holds no references at all.
    pub library_empty: bool,
    pub keep_order: bool,
    pub reference: Option<&'a PickerRow>,
    pub entries: &'a [PickerEntry],
    pub focused: Option<&'a PickerEditTarget>,
    pub can_keep_order: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub has_draft: bool,
    pub has_last_citation: bool,
    pub scope: Option<&'a PickerFormatScope>,
    pub format: Option<&'a str>,
    pub held: bool,
    pub can_deliver: bool,
    pub can_copy_entry: bool,
    pub notice: Option<&'a PickerNotice>,
    pub citation_problem: Option<&'a PickerStatus>,
    pub keys: &'a std::collections::BTreeMap<PickerActionId, Vec<crate::keys::Binding>>,
    pub online: &'a [PickerActionId],
    pub text_size: Size,
    pub surface: &'a Surface,
    pub size: PickerSize,
}

impl ScreenInput<'_> {
    pub fn screen(&self) -> PickerScreen {
        let lang = self.language;
        let w = |id| crate::catalogue::say(lang, id, &[]);
        let mac = cfg!(target_os = "macos");
        let open_source = self.library.map(|library| {
            let name = if library.kind == LibraryKind::Zotero {
                "Zotero".to_owned()
            } else {
                display_name(library)
            };
            crate::catalogue::say(lang, "picker-open-named-source", &[("name", &name)])
        });
        let ready = self
            .library
            .is_some_and(|library| library.condition == PickerLibraryCondition::Ready);
        let searchable = ready
            || self
                .library
                .is_some_and(|library| library.condition == PickerLibraryCondition::Loading);
        let search_prompt = if self.palette {
            Some(w("palette-search-actions"))
        } else {
            (self.practice || searchable).then(|| w("picker-search-label"))
        };
        let format_name = self
            .format
            .and_then(outputs::find)
            .map(|format| super::output_name(&format, lang))
            .unwrap_or_else(|| w("citations-unlisted"));
        let format_accessibility_label =
            crate::catalogue::say(lang, "picker-native-format-value", &[("format", &format_name)]);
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
        let selected = self.reference.map(|row| &row.id);
        let edit_target = self.focused.or_else(|| {
            match selected {
                Some(item) => self.entries.iter().rfind(|entry| &entry.row.id == item),
                None => self.entries.last(),
            }
            .map(|entry| &entry.edit_target)
        });
        let locate = self.library.is_some_and(|library| library.file.is_some() && !ready);
        let opens_zotero = self
            .library_problem
            .is_some_and(|problem| problem.fix == Some(PickerFix::OpenZotero));
        let allows_files = self
            .library_problem
            .is_some_and(|problem| problem.fix == Some(PickerFix::AllowFileAccess));
        let settings_unreadable = self
            .library_problem
            .filter(|problem| problem.cause == PickerProblemKind::SettingsUnreadable);
        let can_format = ready && !editor && self.scope.is_some();
        let (larger, smaller, reset) = (
            self.text_size != Size::Larger,
            self.text_size != Size::Smaller,
            self.text_size != Size::Default,
        );
        let toggle = self
            .entries
            .iter()
            .find(|entry| entry.added && Some(&entry.row.id) == selected)
            .map_or_else(
                || w(crate::keys::label_id(PickerActionId::Toggle)),
                |entry| crate::catalogue::say(lang, "picker-remove-named", &[("name", &entry.row.title)]),
            );
        use PickerActionId::*;
        use Refusal::*;
        let can_order = self.can_keep_order && self.entries.iter().filter(|entry| entry.added).count() > 1;
        let notice_command = self.notice.and_then(|notice| notice.command);
        let dismissible = self.notice.is_some_and(|notice| notice.dismissible);
        let can_clear = !self.query.trim().is_empty();
        let has_reference_list = self.reference_list.is_some();
        let pastes = self
            .reference_list
            .as_ref()
            .is_some_and(|(_, plan)| plan.action == DeliveryAction::Paste);
        let reference_list_label = match (self.reference_list_bibtex, pastes) {
            (false, true) => w(crate::keys::label_id(ReferenceList)),
            (false, false) => w("picker-native-copy-reference-list"),
            (true, true) => w("picker-native-paste-reference-bibtex"),
            (true, false) => w("picker-native-copy-reference-bibtex"),
        };
        let can_practice = (self.library.is_none()
            || (self.library_empty && self.library.is_some_and(|l| l.kind == LibraryKind::Snapshot)))
            && !editor
            && !self.practice
            && self.presentation.zotero_presence == Some(ZoteroPresence::Absent)
            && !self.presentation.has_previous_zotero;
        // Word's own scripting reaches the front document on Windows and the Mac.
        let in_word = cfg!(any(windows, target_os = "macos"))
            && self.target_app.is_some_and(|id| {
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
            (FocusFooter, "palette-citation", ready && !self.practice && !self.palette, LibraryRequired, true),
            (Toggle, "palette-citation", selected.is_some(), Select, false),
            (Page, "palette-citation", edit_target.is_some(), Select, true),
            (CitationDetails, "palette-citation", self.can_deliver || self.entries.iter().any(|entry| entry.added), NoCitation, true),
            (Peek, "palette-citation", self.reference.is_some(), Select, false),
            (QuickLookPdf, "palette-library", self.quick_look, Select, true),
            (Format, "palette-citation", can_format, LibraryRequired, false),
            (WhyFormat, "palette-citation", can_format && self.format.and_then(outputs::find).is_some(), LibraryRequired, false),
            (KeepOrder, "palette-citation", can_order, Order, false),
            (Undo, "palette-citation", self.can_undo, NothingToUndo, false),
            (Redo, "palette-citation", self.can_redo, NothingToRedo, false),
            (StartOver, "palette-citation", self.has_draft, NoDraft, false),
            (ReopenLast, "palette-citation", ready && !editor && self.has_last_citation, NoCitation, false),
            (RowMenu, "palette-reference", self.reference.is_some(), Select, false),
            (ClearSearch, "palette-citation", can_clear, EmptySearch, false),
            (ReferenceList, "palette-citation", has_reference_list, NoCitation, false),
            (SearchFromScreen, "palette-citation", ready && !self.practice, LibraryRequired, false),
            (RespondToNotice, "palette-citation", notice_command == Some(RespondToNotice), NoNotice, true),
            (DismissNotice, "palette-citation", dismissible, NoNotice, true),
            (AllowPaste, "", notice_command == Some(AllowPaste), NoNotice, true),
            (AllowFileAccess, "palette-library", allows_files || notice_command == Some(AllowFileAccess), LibraryRequired, true),
            (Library, "palette-library", self.library.is_some(), LibraryRequired, true),
            (OpenIbisWindow, "palette-ibis", !self.practice, LibraryRequired, true),
            (ShareReferences, "palette-ibis", ready && !self.entries.is_empty() && !self.practice, NoCitation, true),
            (VerifyCitations, "palette-ibis", !self.practice, LibraryRequired, true),
            (OpenSource, "palette-library", (ready && !self.library.is_some_and(|l| l.kind == LibraryKind::Snapshot)) || opens_zotero, LibraryRequired, true),
            (OpenReference, "", self.open_reference, Select, false),
            (OpenAtPage, "", self.open_at_page, OpenPage, false),
            (RevealInZotero, "", self.reveal_in_zotero, Select, false),
            (LocateLibrary, "palette-library", locate, NoMissingFile, true),
            (ChooseLibrary, "palette-library", true, LibraryRequired, false),
            (Reload, "palette-library", self.library.is_some(), LibraryRequired, false),
            (LargerText, "palette-ibis", larger, TextSize, false),
            (SmallerText, "palette-ibis", smaller, TextSize, false),
            (ResetTextSize, "palette-ibis", reset, TextSize, false),
            (Settings, "palette-ibis", true, LibraryRequired, false),
            (Actions, "", true, LibraryRequired, false),
            (AddReference, "palette-library", !self.practice, LibraryRequired, true),
            (CitedSinceOpening, "palette-library", !self.practice, LibraryRequired, true),
            (KeepOpen, "palette-ibis", !self.practice, LibraryRequired, false),
            (ResetPosition, "palette-ibis", true, LibraryRequired, true),
            (SortRelevance, "palette-library", ready, LibraryRequired, true),
            (SortYear, "palette-library", ready, LibraryRequired, true),
            (SortDateAdded, "palette-library", ready, LibraryRequired, true),
            (KeyboardHelp, "palette-ibis", true, LibraryRequired, false),
            (LargerPicker, "palette-ibis", true, LibraryRequired, true),
            (Copy, "", self.can_deliver, NoCitation, false),
            (DeliverBibliography, "palette-citation", self.can_copy_entry && !self.practice, NoCitation, !cfg!(any(windows, target_os = "linux"))),
            (Deliver, "", self.can_deliver, NoCitation, false),
            (Practice, "", can_practice, LibraryRequired, true),
            (WordBibliography, "palette-word", in_word && ready, LibraryRequired, false),
            (WordRefresh, "palette-word", in_word && ready, LibraryRequired, false),
            (WordRestyle, "palette-word", in_word && can_restyle, LibraryRequired, false),
        ];
        let actions = commands
            .into_iter()
            .chain(
                self.online
                    .iter()
                    .map(|&id| (id, "settings-online-actions", true, Select, false)),
            )
            // Where each command runs is declared once, in `keys::available`; the
            // rest (a row's own buttons, a notice's fixes) stay out of the Commands
            // list off the Mac, which shows them where they apply.
            .filter(|(id, _, _, _, mac_only)| {
                if crate::keys::COMMANDS.contains(id) {
                    crate::keys::available(*id, crate::SYSTEM)
                } else {
                    !self.palette || !mac_only || mac
                }
            })
            .filter(|(id, ..)| !mac || *id != Library)
            .filter(|(id, ..)| *id != SearchFromScreen || !crate::keys::defaults(*id, crate::SYSTEM).is_empty())
            .filter(|(id, ..)| *id != ReferenceList || has_reference_list)
            .filter(|(id, ..)| in_word || !matches!(id, WordBibliography | WordRefresh | WordRestyle))
            .map(|(id, group, enabled, refusal, _)| {
                let words = crate::keys::words(id);
                let label = match id {
                    Toggle => toggle.clone(),
                    ReferenceList => reference_list_label.clone(),
                    RespondToNotice => w("picker-native-notice-restart-action"),
                    Actions if mac => w("picker-commands"),
                    Copy => copy.clone(),
                    Deliver if !bar_title.is_empty() => bar_title.clone(),
                    WordRestyle => {
                        crate::catalogue::say(lang, "picker-word-restyle-named", &[("format", &format_name)])
                    }
                    _ => w(words.label),
                };
                let label = match self.notice {
                    Some(notice) if notice.command == Some(id) => notice.action_label.clone().unwrap_or(label),
                    Some(notice) if id == DismissNotice && notice.prompt == Some(NoticePrompt::OpenAtLogin) => {
                        w("picker-native-login-offer-not-now")
                    }
                    _ if mac && id == OpenSource => open_source.clone().unwrap_or(label),
                    _ if mac && id == ChooseLibrary && ready => w("picker-switch-library"),
                    _ => label,
                };
                let enabled = enabled || notice_command == Some(id);
                let localized = |key| if key == words.label { label.clone() } else { w(key) };
                PickerAction {
                    id,
                    intent: if !enabled {
                        None
                    } else if self.palette && matches!(id, QuickLookPdf | OpenReference | OpenAtPage | RevealInZotero) {
                        // Resolve the underlying reference after closing Commands, just as Return does.
                        Some(Box::new(PickerIntent::RunPalette {
                            item: Some(super::session::palette::command_id(id)),
                        }))
                    } else {
                        crate::keys::intent(id, selected, self.keep_order).map(Box::new)
                    },
                    edit_target: edit_target.filter(|_| id == Page).cloned(),
                    short_label: match id {
                        Deliver => self.delivery_plan.short_title.clone(),
                        Copy if editor => self.delivery_plan.short_title.clone(),
                        _ => localized(words.short_label),
                    },
                    description: localized(words.description),
                    accessible_name: localized(words.accessible_name),
                    label,
                    group: (!group.is_empty()).then(|| w(group)),
                    enabled,
                    refusal: (!enabled).then(|| self.refusal(id, refusal)),
                    keys: self.keys.get(&id).map_or_else(
                        || crate::keys::default_chords(id, crate::SYSTEM),
                        |keys| keys.iter().map(crate::keys::Binding::chord).collect(),
                    ),
                }
            })
            .collect::<Vec<_>>();
        let reference_list = self.reference_list.as_ref().map(|(count, plan)| PickerReferenceList {
            detail: self
                .presentation
                .target_name
                .as_deref()
                .or(self.target_app)
                .filter(|_| self.query.trim().is_empty() && !self.palette)
                .and_then(|app| {
                    let detail = if self.reference_list_bibtex {
                        "picker-native-reference-bibtex-detail"
                    } else {
                        "picker-native-reference-list-detail"
                    };
                    crate::catalogue::count_with(lang, detail, *count, &[("app", app)])
                }),
            plan: plan.clone(),
        });
        let empty = if (self.has_rows || reference_list.as_ref().is_some_and(|list| list.detail.is_some()))
            && (searchable || self.practice)
        {
            None
        } else {
            use PickerEmptyKind as E;
            let (kind, title, detail, primary, secondary) = match self.library {
                _ if self.practice => (
                    E::PracticeSearch,
                    w("picker-sample-card-title"),
                    Some(w(if mac {
                        "picker-sample-card-line-mac"
                    } else {
                        "picker-sample-card-line"
                    })),
                    Some(ChooseLibrary),
                    None,
                ),
                // A library that still reads keeps its own cards; the status names the settings.
                _ if settings_unreadable.is_some() && !ready => (
                    E::Unreadable,
                    settings_unreadable
                        .map(|problem| problem.text.clone())
                        .unwrap_or_default(),
                    Some(w("picker-settings-unreadable-hint")),
                    Some(Settings),
                    Some(ChooseLibrary),
                ),
                None if can_practice => (
                    E::PracticeOffer,
                    w("picker-sample-card-title"),
                    Some(w("picker-native-sample-intro")),
                    Some(Practice),
                    Some(ChooseLibrary),
                ),
                None => (
                    E::NewLibrary,
                    w("local-library"),
                    Some(w("local-start")),
                    Some(OpenIbisWindow),
                    None,
                ),
                // With no matching rows, show the source that is still opening.
                Some(library) if library.condition == PickerLibraryCondition::Loading => (
                    E::Loading,
                    crate::catalogue::say(
                        lang,
                        "picker-native-library-loading",
                        &[("name", &display_name(library))],
                    ),
                    Some(w("picker-native-library-loading-hint")),
                    None,
                    None,
                ),
                Some(library) if library.condition == PickerLibraryCondition::Missing => (
                    E::Missing,
                    crate::catalogue::say(
                        lang,
                        "picker-native-library-missing",
                        &[("name", &display_name(library))],
                    ),
                    Some(w("picker-native-library-missing-hint")),
                    Some(LocateLibrary),
                    None,
                ),
                Some(library) if library.condition == PickerLibraryCondition::Unreadable => (
                    E::Unreadable,
                    self.library_problem
                        .map(|problem| problem.text.clone())
                        .unwrap_or_else(|| {
                            crate::catalogue::say(
                                lang,
                                "picker-native-library-unreadable",
                                &[("name", &display_name(library))],
                            )
                        }),
                    self.library_problem_detail
                        .map(str::to_owned)
                        .or_else(|| (!opens_zotero).then(|| w("picker-native-library-unreadable-hint"))),
                    Some(if opens_zotero {
                        OpenSource
                    } else if allows_files {
                        AllowFileAccess
                    } else {
                        ChooseLibrary
                    }),
                    // Once the system lets Ibis read the file, reading it again shows it.
                    allows_files.then_some(Reload),
                ),
                Some(library) if !self.query.trim().is_empty() => (
                    E::NoMatches,
                    crate::catalogue::say(
                        lang,
                        "picker-no-matches-for",
                        &[("query", &bounded(self.query.trim(), 60))],
                    ),
                    Some(crate::catalogue::say(
                        lang,
                        "picker-no-matches-in-library",
                        &[("name", &display_name(library))],
                    )),
                    Some(if self.online.contains(&LookupOnline) {
                        LookupOnline
                    } else {
                        AddReference
                    }),
                    Some(ClearSearch),
                ),
                Some(library) if self.library_empty && library.kind == LibraryKind::Snapshot => (
                    E::NewLibrary,
                    w("local-library"),
                    Some(w("local-start")),
                    Some(OpenIbisWindow),
                    can_practice.then_some(Practice),
                ),
                Some(library) if self.library_empty => (
                    E::NewLibrary,
                    crate::catalogue::say(lang, "library-empty-title", &[("name", &display_name(library))]),
                    Some(w("setup-empty-line")),
                    Some(OpenSource),
                    Some(ChooseLibrary),
                ),
                Some(_) => (E::NewLibrary, w("picker-native-search-hint"), None, None, None),
            };
            let action = |id| {
                let mut action = actions.iter().find(|action| action.id == id)?.clone();
                let original = action.label.clone();
                match (kind, id) {
                    (E::NoMatches | E::NewLibrary, OpenSource) if !mac => {
                        action.label = w("picker-native-open-library")
                    }
                    (E::Unreadable, OpenSource) => action.label = w("picker-open-zotero"),
                    (E::PracticeOffer | E::PracticeSearch, ChooseLibrary) => action.label = w("picker-use-own-library"),
                    (E::NoMatches, LookupOnline) => action.label = lookup_label(lang, self.query.trim()),
                    _ => {}
                }
                if action.label != original {
                    action.short_label.clone_from(&action.label);
                    action.description.clone_from(&action.label);
                    action.accessible_name.clone_from(&action.label);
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
                PickerEmptyKind::PracticeOffer | PickerEmptyKind::Missing | PickerEmptyKind::Unreadable
            ) || empty.primary.as_ref().is_some_and(|action| action.id == OpenIbisWindow)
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
                keys: keys.iter().map(crate::keys::navigation_chord).collect(),
                group: Some(w("picker-keys-navigation")),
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
                        group: Some(match action.id {
                            // The guide names finding and finishing apart from editing the citation.
                            ClearSearch | SearchFromScreen | Actions => w("picker-keys-search"),
                            Copy | Deliver | DeliverBibliography => w("picker-keys-deliver"),
                            _ => action.group.clone().unwrap_or_else(|| w("palette-citation")),
                        }),
                    }),
            )
            .chain(
                (!self.practice && !self.presentation.word_pane)
                    .then(crate::keys::preview_shortcuts)
                    .into_iter()
                    .flatten()
                    .map(|shortcut| PickerKey {
                        label: shortcut.title,
                        keys: vec![shortcut.key],
                        group: Some(w("preview-shortcuts")),
                    }),
            )
            .collect();
        let (escape_steps, stay_rules, keep_open, size) = self.surface.project(self.size);
        PickerScreen {
            actions,
            escape_steps,
            stay_rules,
            keep_open,
            size,
            peek_target: self.reference.cloned(),
            shelf: Surface::shelf(self.palette, self.practice, self.entries),
            has_draft: self.entries.iter().any(|entry| entry.added) || self.held,
            reference_list,
            empty,
            sections: Vec::new(),
            search_prompt: if self.palette {
                Some(w("palette-search-actions"))
            } else {
                search_prompt
            },
            empty_search_hint: None,
            chosen_label: None,
            repeat_reference: None,
            filters: Vec::new(),
            scope_suggestions: None,
            sort: PickerSort::default(),
            sort_options: Vec::new(),
            preview: None,
            preview_pending: false,
            shown_preview: None,
            addition: None,
            tokens: Vec::new(),
            row_menus: Vec::new(),
            row_menu_target: self.reference.map(|row| row.id.clone()),
            no_match_actions: Vec::new(),
            notice: None,
            enter_action,
            typed_add: None,
            show_action_row: ready && !self.palette,
            expanded: false,
            keys,
            format_context,
            format_owner,
            remembered_format_owner,
            format_name,
            format_accessibility_label,
            delivery_plan: self.delivery_plan.clone(),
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
        let w = |id, args: &[(&str, &str)]| crate::catalogue::say(self.language, id, args);
        if self.held {
            return Some(w("picker-format-held", &[("format", name)]));
        }
        if let Some(project) = scope.project.as_deref() {
            return Some(w("picker-native-format-project", &[("name", project)]));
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

fn display_name(library: &PickerLibrary) -> String {
    library_display_name(library.kind, &library.name)
}

/// A library by the name people know it by: a file without its extension.
pub(crate) fn library_display_name(kind: LibraryKind, name: &str) -> String {
    if !matches!(kind, LibraryKind::File | LibraryKind::Endnote) {
        return name.to_owned();
    }
    let path = std::path::Path::new(name);
    match path.file_stem() {
        Some(stem) if crate::names_a_library(path) => stem.to_string_lossy().into_owned(),
        _ => name.to_owned(),
    }
}

/// At most `limit` characters, ending in an ellipsis when cut.
fn bounded(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// The lookup names what it will look up when that is an identifier or a title.
fn lookup_label(language: Language, query: &str) -> String {
    let identifier = ibis_core::identifier::public_doi(query).is_some()
        || crate::online::public_link(query).is_some()
        || ibis_core::identifier::isbn13(query).is_some();
    if identifier || query.split_whitespace().count() >= 3 {
        crate::catalogue::say(
            language,
            "picker-online-lookup-named",
            &[("query", &bounded(query, 24))],
        )
    } else {
        crate::catalogue::say(language, "picker-online-lookup-title", &[])
    }
}
