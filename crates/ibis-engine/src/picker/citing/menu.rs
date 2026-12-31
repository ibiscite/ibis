//! A menu is a different drawing of the same citation. Its filter never edits the search.
use super::wire::Binding;
use super::*;
use crate::picker::commands::command;
use ibis_core::contract::picker::{PickerActionId as Id, PickerFormatMenu};
use ibis_core::contract::picking::*;
use ibis_core::contract::settings::PickerSize;

pub(super) enum Menu {
    Commands(String, Option<String>),
    Files(files::Attachments, String, Option<String>),
    Formats(Box<PickerFormatMenu>, String, Option<String>),
}

impl Menu {
    pub(super) fn filter(&self) -> &str {
        match self {
            Self::Commands(text, _) | Self::Files(_, text, _) | Self::Formats(_, text, _) => text,
        }
    }
}

// Commands found by a paper search must never take Return away from a reference.
fn command_match(id: Id, label: &str, query: &str, language: Language, menu: bool) -> Option<u8> {
    use ibis_core::search::normalize;
    let query = normalize(query);
    let label = normalize(label);
    let words = command(id).words;
    let synonyms = if words.is_empty() {
        String::new()
    } else {
        normalize(&crate::catalogue::say(language, words, &[]))
    };
    let matches = |text: &str, term: &str| {
        if menu || !term.is_ascii() {
            text.contains(term)
        } else {
            text.split_whitespace().any(|part| part.starts_with(term))
        }
    };
    if label == query {
        Some(0)
    } else if label.starts_with(&query) {
        Some(1)
    } else if query.split_whitespace().all(|term| matches(&label, term)) {
        Some(2)
    } else if query
        .split_whitespace()
        .all(|term| matches(&label, term) || matches(&synonyms, term))
    {
        Some(3)
    } else {
        None
    }
}

fn page_input(input: &str) -> (&str, Option<std::num::NonZeroU32>) {
    if let Some((title, number)) = input.trim().rsplit_once(char::is_whitespace)
        && let Ok(page) = number.parse::<std::num::NonZeroU32>()
    {
        return (title.trim_end(), Some(page));
    }
    (input, None)
}

impl Session {
    // A saved format belongs to the draft. A document with a fixed style
    // must use that style for its preview, label and actual field.
    pub(super) fn held_style(&self) -> Option<&str> {
        self.person.draft.style.as_deref().filter(|_| !self.fixed_style)
    }

    pub(in crate::picker) fn current_style(&self) -> Option<&str> {
        self.held_style().or(self.known.front.format.as_deref())
    }

    pub(in crate::picker) fn refresh_formats(&self) -> Vec<Out> {
        match &self.menu {
            Some(Menu::Formats(_, query, _)) => vec![Out::Formats(query.clone())],
            _ => vec![],
        }
    }

    pub(in crate::picker) fn show_formats(&mut self, mut menu: PickerFormatMenu, query: String) -> Vec<Out> {
        // A pin can move a style to another group. Follow the style, not its old position.
        if let Some(Menu::Formats(previous, filter, _)) = &self.menu
            && *filter == query
            && let Some(id) = &previous.preferred_selection
            && menu.groups.iter().flat_map(|g| &g.formats).any(|f| &f.id == id)
        {
            menu.preferred_selection = Some(id.clone());
        }
        self.menu = Some(Menu::Formats(Box::new(menu), query, None));
        let mut out = vec![];
        self.ask_panels(&mut out);
        out
    }

    pub(super) fn sample_asked(&self) -> Option<known::CitationAsked> {
        if let Some(row) = self.paper.as_ref().map(|(row, _)| row).or_else(|| self.alongside_row()) {
            let mut asked = self.citation_asked(vec![view::Cite {
                token: Token::Typed(Arc::new(view::Work::of(row))),
                row: row.clone(),
                details: Default::default(),
                page_proposed: false,
            }])?;
            asked.form = ibis_core::contract::CitationForm::Normal;
            return Some(asked);
        }
        let Menu::Formats(menu, ..) = self.menu.as_ref()? else {
            return None;
        };
        let mut asked = self.citation_asked(self.citation())?;
        asked.format = menu.preferred_selection.clone()?;
        Some(asked)
    }

    pub(super) fn examples_asked(&self) -> Option<(String, String, usize)> {
        let target = self.panel.as_ref()?;
        let question = self.citation_asked(self.citation())?;
        let at = question.cites.iter().position(|c| c.token == *target)?;
        let shown = &self.known.citation_for(&question)?.as_ref().ok()?.shown;
        Some((shown.ticket.clone(), shown.content_hash.clone(), at))
    }

    pub(in crate::picker) fn ask_panels(&mut self, out: &mut Vec<Out>) {
        let ready = !self.known.searching(&self.person, self.language) && !self.blocked();
        self.known.panels(
            ready.then(|| self.sample_asked()).flatten(),
            ready.then(|| self.examples_asked()).flatten(),
            out,
        );
    }

    fn why_format(&self, scope: &ibis_core::contract::picker::PickerFormatScope, current: &str) -> String {
        use ibis_core::destination::{FormatFrom::*, FormatKind};
        let w = |id, args: &[(&str, &str)]| crate::catalogue::say(self.language, id, args);
        let base = scope
            .format
            .as_deref()
            .and_then(crate::outputs::find)
            .map(|o| crate::picker::output_name(&o, self.language))
            .unwrap_or_else(|| w("citations-unlisted", &[]));
        let app = self.known.front.label.as_deref();
        let kind = w(
            if scope.kind == FormatKind::Keys {
                "picker-why-keys"
            } else {
                "picker-why-documents"
            },
            &[],
        );
        let reason = self.why.clone().unwrap_or_else(|| match scope.from {
            Writing => w(
                "picker-why-project",
                &[
                    ("project", scope.project.as_deref().unwrap_or_default()),
                    ("format", &base),
                ],
            ),
            App => w(
                "picker-why-remembered",
                &[
                    ("app", app.or(scope.remembered_for.as_deref()).unwrap_or_default()),
                    ("format", &base),
                ],
            ),
            File => w("picker-why-file", &[("format", &base)]),
            Yours => w("picker-why-yours", &[("kind", &kind), ("format", &base)]),
            Suggestion => w("picker-why-suggestion", &[("kind", &kind), ("format", &base)]),
            Editor => w("picker-format-held", &[("format", current)]),
        });
        if self.held_style().is_some() {
            w("picker-why-held", &[("format", current), ("reason", &reason)])
        } else {
            reason
        }
    }

    pub(super) fn word_format(&self, id: Id) -> Option<Option<String>> {
        if !cfg!(any(windows, target_os = "macos"))
            || !self.desktop()
            || self.sent().is_some()
            || self.refused.is_some()
            || self.correction.is_some()
            || !ibis_core::destination::takes_word_fields(self.known.front.app.as_ref()?)
        {
            return None;
        }
        let style = self
            .current_style()
            .and_then(crate::outputs::find)
            .filter(|o| matches!(o.output, ibis_core::contract::OutputSpec::Csl { .. }))
            .map(|o| o.id.clone());
        match id {
            Id::WordBibliography => Some(style),
            Id::WordRefresh => Some(None),
            // Steps of a citation that is gone, from an earlier opening, come after the document's own change.
            Id::Undo
                if self.word_undo.is_some()
                    && (self.person.undo.is_empty()
                        || self.person.draft.is_empty() && self.person.undo.len() <= self.person.earlier) =>
            {
                Some(None)
            }
            Id::WordRestyle => style.map(Some),
            _ => None,
        }
    }

    /// Whether the picker shows the style of a Word document. Citations keep
    /// it, so choosing another one restyles the document.
    pub(in crate::picker) fn restyles(&self) -> bool {
        let front = &self.known.front;
        self.fixed_style && !front.writer && !front.pane && !front.editor && self.word_format(Id::WordRestyle).is_some()
    }

    pub(super) fn links(&self, shown: &Shown) -> Option<&known::Links> {
        let rows = self.known.rows_now(&self.person)?;
        if !Arc::ptr_eq(&rows.picks, &shown.picks) {
            return None;
        }
        rows.links.get(&shown.picks.get(shown.marked?)?.row.id)
    }

    pub(super) fn online_target(&self, shown: &Shown, id: Id) -> Option<String> {
        use Id::*;
        let query = shown.words.trim();
        match id {
            RetractionCheck | FindFreeCopy => {
                ibis_core::identifier::public_doi(query).or_else(|| self.links(shown)?.doi.clone())
            }
            DeadLinkCheck | ArchiveLink | SaveArchiveLink => {
                crate::online::public_link(query).or_else(|| self.links(shown)?.url.clone())
            }
            _ => None,
        }
    }

    pub(super) fn commands(&self, screen: &Screen, scene: &mut PickerScene, bindings: &mut Vec<Binding>) {
        use Id::*;
        let say = |id| crate::catalogue::say(self.language, id, &[]);
        let mut groups = Vec::<PickerButtonGroup>::new();
        let mut marked = None;
        let menu = self.menu.as_ref();
        let shown = &screen.shown;
        let ready = scene
            .main
            .as_ref()
            .is_some_and(|main| scene.buttons.iter().any(|b| b.id == *main && b.off.is_none()));
        let pane = self.embedded();
        let mut ranked = Vec::new();
        let filter = menu.map_or("", Menu::filter).trim();
        let (page_filter, page_number) = page_input(filter);
        let search = self.person.field.text().trim();
        let suggest = menu.is_none()
            && !pane
            && !screen.searching
            && self.lookup.is_none()
            && self.controls.commands_in_search
            && scene.filters.is_empty()
            && !search.contains(';')
            && ibis_core::search::normalize(search).len() >= 3;
        let mut ids = commands::ALL.to_vec();
        ids.sort_by_key(|&id| command(id).rank);
        for id in ids {
            let spec = command(id);
            let id = spec.id;
            if pane && spec.desktop || !spec.installed() {
                continue;
            }
            if matches!(id, RespondToNotice | DismissNotice) {
                let Some(say) = scene.says.first() else { continue };
                let target = if id == RespondToNotice {
                    say.buttons.first()
                } else {
                    say.close.as_ref()
                };
                let Some(key) = target else { continue };
                // A generic notice key is never consent to an assistant's proposal.
                if key == "assistant-review" {
                    continue;
                }
                if let Some(button) = scene.buttons.iter_mut().find(|b| b.id == *key && b.keys.is_empty()) {
                    button.keys = self.controls.chords(id);
                }
                continue;
            }
            let context = commands::Context {
                s: self,
                screen,
                id,
                ready,
                row: None,
                shelf: None,
                page: page_number,
            };
            // Reuse the exact proposal behind a drawn button. In particular a
            // lookup carries the recipient and query token shown on that miss.
            let press = spec
                .existing
                .and_then(|key| {
                    bindings
                        .iter()
                        .find(|b| b.0 == key && b.1.is_none())
                        .map(|b| b.2.clone())
                })
                .or_else(|| (spec.bind)(&context));
            if press.is_none() && spec.off.is_none() {
                continue;
            }
            let checked = match &press {
                Some(Press::Sort(sort)) => Some(*sort == self.person.sort),
                Some(Press::KeepOrder(_)) => Some(screen.keep_order),
                Some(Press::Command(KeepOpen)) => Some(self.stays),
                Some(Press::Command(LargerPicker)) => Some(scene.size == PickerSize::Large),
                _ => None,
            };
            let key = spec.button_id();
            let mut label = say(spec.label);
            if id == OpenSource
                && let Some(source) = &self.source
            {
                label = crate::catalogue::say(self.language, "picker-open-named-source", &[("name", &source.name)]);
            }
            if id == OpenAtPage
                && let Some(page) = page_number
            {
                label.push_str(&format!(" {page}"));
            }
            if matches!(&press, Some(Press::Word(Undo, ..))) {
                label = say("word-pane-undo-change");
            }
            if let Some(Press::Word(WordRestyle, Some(style), _)) = &press
                && let Some(output) = crate::outputs::find(style)
            {
                label = crate::catalogue::say(
                    self.language,
                    "picker-word-restyle-named",
                    &[("format", &crate::picker::output_name(&output, self.language))],
                );
            }
            if let Some(Press::Placeholder(mark, front)) = &press {
                let pastes = front.plan(self.language, false, false).0.action
                    == ibis_core::contract::picker::DeliveryAction::Paste;
                label = crate::catalogue::say(
                    self.language,
                    if pastes {
                        "picker-placeholder-paste"
                    } else {
                        "picker-placeholder-copy"
                    },
                    &[("mark", mark)],
                );
            }
            if let Some(Press::CheckOnline(_, value)) = &press {
                label.push_str(" · ");
                label.push_str(value);
            }
            let keys = self.controls.chords(id);
            let enabled = press.is_some();
            let symbol = if self.known.front.pane {
                spec.web_icon
            } else {
                Some(spec.symbol)
            }
            .map(str::to_owned);
            if let Some(button) = scene.buttons.iter_mut().find(|b| b.id == key) {
                // A document undo changes Word, not the draft. Display the same
                // specific action that was matched by the command search.
                if id == Undo {
                    button.label.clone_from(&label);
                }
                // Add's key moves to its waiting twin while there is nothing to add.
                if id != Toggle || button.off.is_none() {
                    button.keys = keys;
                }
                button.symbol = symbol;
                button.checked = checked;
            } else {
                let off = press.is_none().then(|| {
                    say(match id {
                        ReopenLast | ReferenceList if !shown.added.is_empty() || !shown.words.is_empty() => {
                            "picker-empty-first"
                        }
                        Undo if self.known.front.writer => "picker-undo-in-writer",
                        DeliverBibliography if ready => "picker-peek-no-entry",
                        _ => spec.off.unwrap_or("picker-native-no-citation"),
                    })
                });
                scene.buttons.push(PickerButton {
                    id: key.clone(),
                    label: label.clone(),
                    symbol,
                    short: spec.short.map(say),
                    description: None,
                    keys,
                    checked,
                    off,
                    repeats: spec.repeat,
                });
                if let Some(press) = press {
                    bindings.push(Binding(key.clone(), None, press));
                }
            }
            if id == Format {
                if let Some(button) = scene.buttons.iter_mut().find(|b| b.id == key) {
                    button.description = Some(crate::catalogue::say(
                        self.language,
                        "picker-native-format-value",
                        &[("format", &scene.format)],
                    ));
                }
                scene.format_button = Some(key.clone());
            }
            if id == Actions {
                scene.footer.push(key.clone());
            }
            if suggest
                && enabled
                && spec.suggest
                && let Some(rank) = command_match(id, &label, search, self.language, false)
            {
                ranked.push((false, rank, key));
            } else if matches!(menu, Some(Menu::Commands(..)))
                && id != Actions
                && id != Deliver
                && let Some(rank) = command_match(
                    id,
                    &label,
                    if id == OpenAtPage { page_filter } else { filter },
                    self.language,
                    true,
                )
            {
                if !filter.is_empty() {
                    ranked.push((!enabled, rank, key));
                    continue;
                }
                let group = if spec.row.is_some() || id == OpenAtPage {
                    context.paper().map(|row| row.title.clone())
                } else {
                    (!spec.group.is_empty()).then(|| say(spec.group))
                };
                if let Some(current) = groups.iter_mut().find(|g| g.label == group) {
                    current.buttons.push(key);
                } else {
                    groups.push(PickerButtonGroup {
                        label: group,
                        buttons: vec![key],
                    });
                }
            }
        }
        ranked.sort_by_key(|(off, rank, _)| (*off, *rank));
        let mut found = ranked.into_iter().map(|(_, _, key)| key).peekable();
        let Some(menu) = menu else {
            scene.footer.extend(found.take(3));
            return;
        };
        scene.footer.clear();
        let mut about = None;
        let mut option = |key: String, label: String, press: Press, checked: Option<bool>| {
            scene.buttons.push(PickerButton {
                checked,
                ..super::wire::button(&key, label)
            });
            bindings.push(Binding(key.clone(), None, press));
            key
        };
        let title = match menu {
            Menu::Commands(_, selection) => {
                if found.peek().is_some() {
                    groups.push(PickerButtonGroup {
                        label: None,
                        buttons: found.collect(),
                    });
                } else if groups.is_empty() {
                    about = Some(say(
                        if !page_filter.is_empty()
                            && command_match(
                                OpenAtPage,
                                &say("palette-open-at-page"),
                                page_filter,
                                self.language,
                                true,
                            )
                            .is_some()
                        {
                            "palette-page-example"
                        } else {
                            "palette-no-actions"
                        },
                    ));
                }
                marked = selection
                    .clone()
                    .filter(|id| groups.iter().any(|group| group.buttons.contains(id)));
                say("palette-actions-title")
            }
            Menu::Files(choices, filter, selection) => {
                use files::Action;
                about = Some(choices.target.title.clone());
                let filter = filter.to_lowercase();
                for (index, file) in choices.files.iter().enumerate() {
                    let mut buttons = vec![];
                    let mut add = |key, label, action| {
                        let label = say(label);
                        if !file.label.to_lowercase().contains(&filter) && !label.to_lowercase().contains(&filter) {
                            return;
                        }
                        let id = format!("attachment-{index}-{key}");
                        if selection.as_ref() == Some(&id) {
                            marked = Some(id.clone());
                        }
                        buttons.push(option(id, label, Press::File(choices.target.clone(), action), None));
                    };
                    if file.pdf || file.plain {
                        add("read", "picker-attachment-read", Action::Read(file.clone()));
                    }
                    if file.can_open {
                        add("open", "picker-attachment-open", Action::Open(file.clone()));
                    }
                    add("save", "picker-attachment-save", Action::Save(file.clone()));
                    if !buttons.is_empty() {
                        groups.push(PickerButtonGroup {
                            label: Some(file.label.clone()),
                            buttons,
                        });
                    }
                }
                say("picker-row-attachments")
            }
            Menu::Formats(formats, _, control) => {
                for group in &formats.groups {
                    let buttons = group
                        .formats
                        .iter()
                        .map(|f| {
                            let key = format!("style-{}", f.id);
                            if formats.preferred_selection.as_ref() == Some(&f.id) {
                                marked = Some(key.clone());
                            }
                            option(
                                key,
                                f.name.clone(),
                                Press::Style(Some(f.id.clone())),
                                Some(self.current_style() == Some(f.id.as_str())),
                            )
                        })
                        .collect();
                    groups.push(PickerButtonGroup {
                        label: Some(group.label.clone()),
                        buttons,
                    });
                }
                use ibis_core::contract::picker::PickerChangeFormatRequest::*;
                let language = self.language;
                let w = |id, args: &[(&str, &str)]| crate::catalogue::say(language, id, args);
                let mut controls = vec![];
                if self.restyles() {
                    about = Some(format!(
                        "{} · {}",
                        say("picker-word-restyle"),
                        w("picker-native-format-value", &[("format", &scene.format)])
                    ));
                } else if let Some(scope) = &self.scope {
                    let current = self.current_style().unwrap_or_default();
                    let once = |id: &str| (Some(id) != scope.format.as_deref()).then(|| id.to_owned());
                    let choice = formats
                        .preferred_selection
                        .as_ref()
                        .and_then(|id| formats.groups.iter().flat_map(|g| &g.formats).find(|f| &f.id == id));
                    if let Some(f) = choice {
                        let title = say(if f.pinned {
                            "picker-format-unpin"
                        } else {
                            "picker-format-pin"
                        });
                        let pin = option(
                            "pin".into(),
                            format!("{title} · {}", f.name),
                            Press::ChangeFormat(Box::new(Pin {
                                format: f.id.clone(),
                                pinned: !f.pinned,
                            })),
                            None,
                        );
                        // The current format has its own group, even when pinned.
                        // Keep the action near the pins, before the long catalogue.
                        if let Some(at) = formats
                            .groups
                            .iter()
                            .position(|g| g.formats.iter().any(|f| f.pinned && f.id != current))
                        {
                            groups[at].buttons.push(pin);
                        } else {
                            let current_first = formats
                                .groups
                                .first()
                                .and_then(|g| g.formats.first())
                                .is_some_and(|f| f.id == current);
                            groups.insert(
                                usize::from(current_first),
                                PickerButtonGroup {
                                    label: Some(say("settings-pinned-styles")),
                                    buttons: vec![pin],
                                },
                            );
                        }
                        if scope.project.is_none()
                            && let Some(output) = crate::outputs::find(&f.id)
                            && crate::picker::format_scope::can_remember(&output)
                        {
                            let expected = scope.clone();
                            let format = f.id.clone();
                            let save = if f.can_remember {
                                formats
                                    .remember_label
                                    .clone()
                                    .map(|s| (s, Remember { expected, format }))
                            } else if scope.remembers_for.is_none()
                                && crate::format::kind_of(&output.output) == scope.kind
                            {
                                Some((say("picker-why-make-default"), MakeUsual { expected, format }))
                            } else {
                                None
                            };
                            if let Some((title, change)) = save {
                                controls.push(option(
                                    "remember".into(),
                                    format!("{title} · {}", f.name),
                                    Press::ChangeFormat(Box::new(change)),
                                    None,
                                ));
                            }
                        }
                    }
                    if scope.remembered_for.is_some() && scope.project.is_none() {
                        let app = self
                            .known
                            .front
                            .label
                            .clone()
                            .unwrap_or_else(|| say("picker-why-this-app"));
                        controls.push(option(
                            "forget".into(),
                            w("picker-native-forget-format", &[("app", &app)]),
                            Press::ChangeFormat(Box::new(Forget {
                                expected: scope.clone(),
                            })),
                            None,
                        ));
                    }
                    let mut comparisons = vec![];
                    for id in [&scope.format, &scope.usual_format].into_iter().flatten() {
                        if id == current || comparisons.contains(id) {
                            continue;
                        }
                        if let Some(output) = crate::outputs::find(id) {
                            let name = crate::picker::output_name(&output, language);
                            controls.push(option(
                                format!("again-{id}"),
                                w("picker-native-use-usual", &[("format", &name)]),
                                Press::Style(once(id)),
                                None,
                            ));
                            comparisons.push(id.clone());
                        }
                    }
                    if comparisons.is_empty()
                        && let Some(other) = crate::outputs::outputs().iter().find(|o| {
                            o.id != current
                                && crate::picker::format_scope::can_remember(o)
                                && crate::format::kind_of(&o.output) == scope.kind
                        })
                    {
                        controls.push(option(
                            "alternative".into(),
                            format!(
                                "{} · {}",
                                say("picker-why-alternative"),
                                crate::picker::output_name(other, language)
                            ),
                            Press::Style(once(&other.id)),
                            None,
                        ));
                    }
                    let mut lines = vec![format!(
                        "{} · {}",
                        say("picker-why-in-use"),
                        self.why_format(scope, &scene.format)
                    )];
                    if let Some(q) = self.sample_asked().filter(|_| !self.blocked()) {
                        if !self.known.sampling(&q) && self.known.sample(&q).is_none() {
                            lines.push(say("picker-native-format-preview-unavailable"));
                        } else if self.known.sampling(&q) {
                            lines.push(say("picker-native-format-preview"));
                        }
                    }
                    about = Some(lines.join("\n"));
                }
                // Returning is navigation, never a style to mark or apply with Return.
                scene.footer.push(option(
                    "references".into(),
                    say("picker-format-back-to-references"),
                    Press::Escape,
                    None,
                ));
                if !controls.is_empty() {
                    groups.push(PickerButtonGroup {
                        label: Some(say("picker-format-options")),
                        buttons: controls,
                    });
                }
                if let Some(control) = control
                    .as_ref()
                    .filter(|id| groups.iter().any(|g| g.buttons.contains(*id)))
                {
                    marked = Some(control.clone());
                }
                say("picker-format-label")
            }
        };
        if marked.is_none() {
            marked = groups
                .iter()
                .flat_map(|g| g.buttons.iter())
                .find(|id| scene.buttons.iter().any(|b| &b.id == *id && b.off.is_none()))
                .cloned();
        }
        // A menu owns Return. No row or citation behind it can be pressed. The key of the commands closes them again.
        let closes = matches!(menu, Menu::Commands(..)).then(|| command(Actions).button_id());
        // The visible error can still open its own editor. Never expose other
        // actions behind the menu, especially delivery or permission prompts.
        let repair = scene.says.first().and_then(|notice| {
            notice.buttons.iter().find(|id| {
                bindings.iter().any(|Binding(key, row, press)| {
                    key == *id && row.is_none() && matches!(press, Press::OpenDetails(_))
                })
            })
        });
        let visible = |id: &str| {
            id == "escape"
                || scene.footer.iter().any(|action| action == id)
                || closes.as_deref() == Some(id)
                || repair.is_some_and(|button| button == id)
                || groups.iter().any(|g| g.buttons.iter().any(|b| b == id))
        };
        scene.buttons.retain(|button| visible(&button.id));
        bindings.retain(|binding| binding.1.is_none() && visible(&binding.0));
        scene.row_menus.clear();
        scene.format_button = None;
        scene.main = marked.clone();
        scene.panel = Some(PickerPanel::Menu {
            filter: menu.filter().to_owned(),
            title,
            about,
            groups,
            marked,
            preview: self.sample_asked().and_then(|q| self.known.sample(&q)).map(Box::new),
        });
    }
}
