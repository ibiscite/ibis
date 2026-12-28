use super::commands::{self, Run, Target, command};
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
    pub can_choose_manuscript: bool,
    pub document_format: bool,
    pub practice_words: &'a str,
    pub presentation: &'a PickerPresentation,
    pub delivery_plan: DeliveryPlan,
    pub placeholder: Option<String>,
    pub reference_list: Option<(usize, DeliveryPlan)>,
    /// The reference list holds BibTeX for citation keys, not a bibliography.
    pub reference_list_bibtex: bool,
    pub target_app: Option<&'a str>,
    pub query: &'a str,
    /// What Look Up Online would send, when it is offered.
    pub sends: Option<&'a str>,
    pub disclosure: Option<&'a crate::online::Disclosure>,
    /// What the question to go online says it would send.
    pub question: Option<String>,
    pub has_rows: bool,
    /// What the search's filters hide, when nothing matches with them.
    pub hidden: Option<&'a super::filters::Hidden>,
    pub palette: bool,
    pub clipboard_available: bool,
    pub open_reference: bool,
    pub open_at_page: bool,
    pub quick_look: bool,
    pub reveal_in_zotero: bool,
    /// The open library holds no references at all.
    pub library_empty: bool,
    pub keep_order: bool,
    pub sort: PickerSort,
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
    pub reader_keys: &'a [crate::preview::contract::PreviewShortcut],
    pub online: &'a [PickerActionId],
    /// The citation keys the message asks about.
    pub key_offer: Option<&'a ibis_core::contract::Fingerprint>,
    pub text_size: Size,
    pub surface: &'a Surface,
    pub size: PickerSize,
}

impl ScreenInput<'_> {
    pub fn screen(&self) -> PickerScreen {
        let lang = self.language;
        let say = |id, args: &[(&str, &str)]| crate::catalogue::say(lang, id, args);
        let w = |id| say(id, &[]);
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
        let (format_name, format_accessibility_label) = match self.format.map(outputs::find) {
            Some(None) => {
                let missing = w("picker-missing-style");
                (missing.clone(), missing)
            }
            entry => {
                let name = entry
                    .flatten()
                    .map_or_else(|| w("citations-unlisted"), |format| super::output_name(&format, lang));
                let label = crate::catalogue::say(lang, "picker-native-format-value", &[("format", &name)]);
                (name, label)
            }
        };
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
        let editor = self
            .scope
            .is_some_and(|scope| matches!(scope.from, FormatFrom::Editor | FormatFrom::GoogleDocs));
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
        let staged = self
            .entries
            .iter()
            .find(|entry| entry.added && Some(&entry.row.id) == selected);
        let removes = staged.is_some();
        let toggle = staged.map_or_else(
            || w(crate::keys::label_id(PickerActionId::Toggle)),
            |entry| crate::catalogue::say(lang, "picker-remove-named", &[("name", &entry.row.title)]),
        );
        use PickerActionId::*;
        let notice_command = self.notice.and_then(|notice| notice.command);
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
        let can_practice = self.library.is_none()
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
        let (escape_steps, stay_rules, keep_open, size) = self.surface.project(self.size);
        let context = commands::Context {
            input: self,
            ready,
            editor,
            edit: edit_target,
            can_format,
            can_practice,
            opens_zotero,
            allows_files,
            can_restyle,
            in_word,
            size,
        };
        let mut actions = commands::ALL
            .iter()
            .copied()
            .map(command)
            .filter(|cmd| (cmd.shown)(&context) && (cmd.online.is_none() || self.online.contains(&cmd.id)))
            // It is the shown message's own button, and nothing without one.
            .filter(|cmd| cmd.id != RespondToNotice || notice_command == Some(cmd.id))
            .map(|cmd| {
                let id = cmd.id;
                let enabled = (cmd.enabled)(&context) || notice_command == Some(id);
                let label = match id {
                    Toggle => toggle.clone(),
                    LeavePlaceholder => self.placeholder.clone().unwrap_or_default(),
                    KeepOrder if self.keep_order => w("picker-use-style-order"),
                    ReferenceList => reference_list_label.clone(),
                    Actions if mac => w("picker-commands"),
                    Copy => copy.clone(),
                    Deliver if !bar_title.is_empty() => bar_title.clone(),
                    WordRestyle => {
                        crate::catalogue::say(lang, "picker-word-restyle-named", &[("format", &format_name)])
                    }
                    _ => w(cmd.label),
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
                PickerAction {
                    id,
                    symbol: cmd.symbol.to_owned(),
                    may_repeat: cmd.repeat,
                    citation_menu: cmd.citation_menu,
                    checked: match cmd.run {
                        Run::Sort(value, _) => Some(self.sort == value),
                        _ => cmd.checked.map(|checked| checked(&context)),
                    },
                    intent: if !enabled {
                        None
                    } else if self.palette && cmd.via_palette {
                        Some(Box::new(PickerIntent::Enter {
                            press: None,
                            shown: None,
                            variant: DeliveryVariant::Primary,
                            copy: false,
                            seen: None,
                            clicked: Some(super::session::palette::command_id(id)),
                            page: None,
                            run_action: true,
                        }))
                    } else if id == SaveCitationKeys {
                        let offer = self.key_offer.cloned();
                        offer.map(|offer| Box::new(PickerIntent::SaveCitationKeys { offer }))
                    } else if id == EnableOnlineLookup {
                        let sends = self.question.clone();
                        Some(Box::new(PickerIntent::Online { command: id, sends }))
                    } else if id == LookupOnline {
                        let sends = self.sends.map(str::to_owned);
                        Some(Box::new(PickerIntent::Online { command: id, sends }))
                    } else {
                        cmd.intent(selected, edit_target).map(Box::new)
                    },
                    deliver: match cmd.run {
                        Run::Deliver(variant) if enabled => Some(variant),
                        _ => None,
                    },
                    edit_target: edit_target.filter(|_| cmd.target == Target::Occurrence).cloned(),
                    short_label: match id {
                        Deliver => self.delivery_plan.short_title.clone(),
                        Copy if editor => self.delivery_plan.short_title.clone(),
                        _ => cmd.short.map_or_else(|| label.clone(), w),
                    },
                    description: label.clone(),
                    accessible_name: label.clone(),
                    label,
                    group: (!cmd.group.is_empty()).then(|| w(cmd.group)),
                    enabled,
                    refusal: (!enabled).then(|| self.refusal(id, cmd.refusal)),
                    // The key adds, and this now removes.
                    keys: if id == Toggle && removes {
                        Vec::new()
                    } else {
                        self.keys.get(&id).map_or_else(
                            || crate::keys::default_chords(id, crate::SYSTEM),
                            |keys| keys.iter().map(crate::keys::Binding::chord).collect(),
                        )
                    },
                }
            })
            .collect::<Vec<_>>();
        actions.sort_by_key(|a| command(a.id).rank);
        let reference_list = self.reference_list.as_ref().map(|(count, plan)| PickerReferenceList {
            detail: self
                .presentation
                .target_name
                .as_deref()
                .or(self.target_app)
                // An empty library shows its own card instead, with the way out of it.
                .filter(|_| self.query.trim().is_empty() && !self.palette && !self.library_empty)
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
        let adds = actions.iter().any(|action| action.id == AddReference && action.enabled);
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
                    Some(match (self.entries.is_empty(), mac) {
                        (true, true) => say("picker-sample-card-line-mac", &[("words", self.practice_words)]),
                        (true, false) => say("picker-sample-card-line", &[("words", self.practice_words)]),
                        (false, true) => w("picker-sample-card-more-mac"),
                        (false, false) => w("picker-sample-card-more"),
                    }),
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
                    w("settings-welcome-choices-title"),
                    Some(w("picker-native-choose-hint")),
                    Some(ChooseLibrary),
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
                    Some(ChooseLibrary),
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
                    Some(
                        match self.sends.and_then(|_| {
                            let name = display_name(library);
                            let name = [("name", &*name)];
                            self.disclosure
                                .map(|line| line.say(lang, "picker-no-matches-sends", &name))
                        }) {
                            Some(line) => line,
                            None => crate::catalogue::say(
                                lang,
                                "picker-no-matches-in-library",
                                &[("name", &display_name(library))],
                            ),
                        },
                    ),
                    Some(if self.online.contains(&LookupOnline) {
                        LookupOnline
                    } else {
                        AddReference
                    }),
                    Some(ClearSearch),
                ),
                Some(library) if self.library_empty => (
                    E::NewLibrary,
                    crate::catalogue::say(lang, "library-empty-title", &[("name", &display_name(library))]),
                    Some(w("setup-empty-line")),
                    // A file Ibis writes takes its first reference here.
                    Some(if adds { AddReference } else { OpenSource }),
                    Some(ChooseLibrary),
                ),
                Some(_) => (E::NewLibrary, w("picker-try-search"), None, None, None),
            };
            let hidden = self.hidden.filter(|_| matches!(kind, E::NoMatches));
            let (title, detail) = match hidden {
                Some(hidden) => {
                    let sends = self
                        .sends
                        .and(self.disclosure)
                        .map(|line| line.say(lang, "picker-online-sends", &[]));
                    let detail = [Some(hidden.detail.clone()), sends].into_iter().flatten();
                    (hidden.title.clone(), Some(detail.collect::<Vec<_>>().join(" ")))
                }
                None => (title, detail),
            };
            let retry = self
                .query
                .trim()
                .strip_prefix('-')
                .filter(|text| {
                    text.starts_with(char::is_alphabetic)
                        && !text.split_whitespace().next().unwrap_or_default().contains(':')
                })
                .filter(|_| matches!(kind, E::NoMatches) && hidden.is_none());
            // The same words again, without what kept them from matching.
            let again = match (hidden, retry) {
                (Some(hidden), _) => Some((hidden.query.as_str(), hidden.label.clone())),
                (None, Some(query)) => Some((
                    query,
                    crate::catalogue::say(lang, "word-pane-cite-again", &[("title", &bounded(query, 60))]),
                )),
                (None, None) => None,
            };
            let (primary, secondary) = if again.is_some() {
                (Some(ClearSearch), primary)
            } else {
                (primary, secondary)
            };
            let action = |id| {
                let mut action = actions.iter().find(|action| action.id == id)?.clone();
                let original = action.label.clone();
                match (kind, id) {
                    (E::NoMatches | E::NewLibrary, OpenSource) if !mac => {
                        action.label = w("picker-native-open-library")
                    }
                    (E::Unreadable, OpenSource) => action.label = w("picker-open-zotero"),
                    (E::Missing, ChooseLibrary) => action.label = w("picker-native-settings-replace-library"),
                    (E::PracticeOffer | E::PracticeSearch, ChooseLibrary) => action.label = w("picker-use-own-library"),
                    (E::NoMatches, ClearSearch) if let Some((query, label)) = &again => {
                        action.keys.clear();
                        action.intent = Some(Box::new(PickerIntent::Type {
                            query: (*query).to_owned(),
                        }));
                        action.label.clone_from(label);
                    }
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
            ) || matches!(empty.kind, PickerEmptyKind::NewLibrary)
                && (self.library.is_none() || self.library_empty && adds)
        }) {
            Some(PickerEnterAction::Recovery)
        } else if (ready || self.practice) && (self.can_deliver || self.practice) {
            Some(PickerEnterAction::Deliver)
        } else if self.entries.is_empty()
            && empty.as_ref().is_some_and(|empty| {
                matches!(empty.kind, PickerEmptyKind::NoMatches)
                    && (self.hidden.is_some()
                        || !self.online.contains(&EnableOnlineLookup)
                            && empty
                                .primary
                                .as_ref()
                                .is_some_and(|primary| primary.enabled && primary.id == LookupOnline))
            })
        {
            Some(PickerEnterAction::Recovery)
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
                            && (!self.palette || command(action.id).palette_help)
                    })
                    .map(|action| PickerKey {
                        label: action.label.clone(),
                        keys: action.keys.clone(),
                        group: command(action.id)
                            .help
                            .map(w)
                            .or_else(|| action.group.clone())
                            .or_else(|| Some(w("palette-citation"))),
                    }),
            )
            .chain(
                (!self.practice && !self.presentation.word_pane)
                    .then_some(self.reader_keys)
                    .into_iter()
                    .flatten()
                    .map(|shortcut| PickerKey {
                        label: shortcut.title.clone(),
                        keys: vec![shortcut.key.clone()],
                        group: Some(w("preview-shortcuts")),
                    }),
            )
            .collect();
        PickerScreen {
            add_page: None,
            actions,
            escape_steps,
            stay_rules,
            keep_open,
            size,
            peek_target: self.reference.cloned(),
            shelf: Surface::shelf(self.palette, self.practice, self.entries),
            disclosure: match self.entries {
                [] => None,
                [entry] => Some(entry.note.clone().unwrap_or_else(|| w("picker-native-edit-menu"))),
                entries => crate::catalogue::count_in(lang, "picker-works", entries.len()),
            },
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
            replaces: None,
            left_out: None,
            lookup_line: None,
            lookup_sends: None,
            preview: None,
            preview_pending: false,
            shown_preview: None,
            addition: None,
            tokens: Vec::new(),
            row_menus: Vec::new(),
            row_menu_target: self.reference.map(|row| row.id.clone()),
            notice: None,
            enter_action,
            add_key: None,
            can_add: false,
            show_action_row: ready && !self.palette,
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
        if self.document_format {
            return Some(w("picker-why-manuscript", &[("format", name)]));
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
            FormatFrom::GoogleDocs => Some(w("picker-docs-waiting", &[("format", name)])),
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

#[derive(Clone, Copy)]
pub(super) enum Refusal {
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
