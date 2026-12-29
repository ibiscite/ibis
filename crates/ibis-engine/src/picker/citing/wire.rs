//! The places a press can name, saved alongside the offer, never looked up
//! in a newer drawing.
use super::*;
use ibis_core::contract::{
    picker::{KeyModifier, PickerKeyChord, PickerProblemKind},
    picking::*,
};

#[derive(Clone)]
pub(super) struct Binding(pub(super) String, pub(super) Option<PickerSpot>, pub(super) Press);

fn key(key: &str, modifiers: Vec<KeyModifier>) -> Vec<PickerKeyChord> {
    vec![PickerKeyChord {
        key: key.into(),
        modifiers,
    }]
}

impl Session {
    pub(in crate::picker) fn drag(
        &self,
        engine: &crate::Engine,
        scene: u64,
        row: Option<usize>,
    ) -> Option<std::sync::Arc<crate::service::PreparedCitation>> {
        let shown = self.screens.back()?;
        if shown.number != scene
            || self.known.front.pane
            || self.correction.is_some()
            || self.refused.is_some()
            || self.menu.is_some()
            || self.paper.is_some()
            || self.panel.is_some()
            || self.review.is_some()
            || self.known.searching(&self.person, self.language)
            || self.sent().is_some()
            || shown.typing != self.person.field.number()
            || self.offer() != shown.offer
        {
            return None;
        }
        if let Some(at) = row {
            let row = &shown.picks.get((*shown.rows.get(at)?)?)?.row;
            let cites = self.citation();
            let mut matching = cites.iter().filter(|c| c.row.id == row.id);
            let details = match (matching.next(), matching.next()) {
                (Some(c), None) => c.details.clone(),
                _ => Default::default(),
            };
            let current = engine.snapshot().ok()?;
            let now = crate::picker::row(current.get(&row.id)?, self.language, self.controls.details)?;
            if now.cite != row.cite {
                return None;
            }
            let mut draft = crate::picker::citation_draft([(row, &details)], self.current_style()?, false);
            draft.output_locale = self.known.front.locale.clone();
            let request = crate::citations::draft_request(draft).ok()?;
            let prepared = engine
                .prepare_picker_citation(&request, None, &crate::Cancellation::default())
                .ok()?;
            Some(std::sync::Arc::new(prepared))
        } else {
            let offer = shown.offer.as_ref()?;
            offer.arrives.as_ref()?;
            let preview = &self.known.citation_now()?.shown;
            let prepared = engine
                .citations()
                .prepared(
                    crate::citations::SessionId::PICKER,
                    &preview.ticket,
                    &preview.content_hash,
                )
                .ok()?;
            Some(prepared)
        }
    }

    pub(in crate::picker) fn language(&self) -> Language {
        self.language
    }

    pub(in crate::picker) fn closes(&self, press: &Press) -> bool {
        matches!(press, Press::Escape)
            && self.paper.is_none()
            && self.review.is_none()
            && self.menu.is_none()
            && self.held.is_none()
            && self.sent().is_none()
            && self.person.field.is_empty()
            && self.panel.is_none()
    }

    pub(in crate::picker) fn resolve(&self, number: u64, touch: PickerTouch) -> Press {
        let Some(s) = self.screens.iter().find(|s| s.number == number) else {
            return Press::Cancel;
        };
        let chooses = matches!(&touch, PickerTouch::Button { id, .. } if id != "escape")
            || matches!(touch, PickerTouch::Mark { .. });
        if chooses && s.filter.as_deref() != self.menu.as_ref().map(Menu::filter) {
            return Press::Cancel;
        }
        match touch {
            PickerTouch::Selected { text }
                if s.typing == 0 && !text.trim().is_empty() && crate::picker::details::accepts_query(&text) =>
            {
                Press::Initial(text)
            }
            PickerTouch::Drop {
                what: PickerDropped::Text { text },
            } if !text.trim().is_empty() && crate::picker::details::accepts_query(&text) => Press::Selection(text),
            PickerTouch::Drop {
                what: PickerDropped::File { path },
            } if !self.known.front.pane
                && self.known.front.editor.is_none()
                && path.len() <= 4096
                && path.to_ascii_lowercase().ends_with(".pdf")
                && std::path::Path::new(&path).is_absolute() =>
            {
                Press::Fact(known::Fact::Pdf(path))
            }
            PickerTouch::Browser { url } if url.len() <= 2048 => Press::Fact(known::Fact::Browser(url)),
            PickerTouch::Page { page } => Press::Fact(known::Fact::Page(page)),
            PickerTouch::Button { id, on } => s
                .bindings
                .iter()
                .find(|b| b.0 == id && b.1 == on)
                .map(|b| b.2.clone())
                .unwrap_or(Press::Cancel),
            PickerTouch::Filter { text } if text.len() <= 4096 => Press::Filter(text),
            PickerTouch::Mark { id } if s.bindings.iter().any(|b| b.0 == id) => Press::Mark(id),
            PickerTouch::Move { steps } if s.panel.is_none() => Press::Move(steps),
            PickerTouch::Row { row } if s.panel.is_none() => s
                .rows
                .get(row)
                .copied()
                .flatten()
                .map(|at| Press::Choose(s.picks[at].row.id.clone()))
                .unwrap_or(Press::Cancel),
            PickerTouch::Backspace {} if s.panel.is_none() => Press::Backspace,
            PickerTouch::Reorder { reference, steps } => match s.tokens.get(reference) {
                Some(Token::Added(id)) => Press::Reorder(*id, steps),
                _ => Press::Cancel,
            },
            PickerTouch::Details {
                reference,
                control,
                locator_kind,
                details,
            } => match s.tokens.get(reference) {
                Some(Token::Added(id)) if s.panel == Some(*id) => {
                    Press::ChangeDetails(*id, control, locator_kind, details)
                }
                _ => Press::Cancel,
            },
            _ => Press::Cancel,
        }
    }

    pub(in crate::picker) fn scene(
        &mut self,
        set: Option<PickerSetText>,
        double_click: bool,
        format: &str,
        status: &[ibis_core::contract::picker::PickerStatus],
    ) -> PickerScene {
        use KeyModifier::*;
        let screen = self.view();
        let s = &screen.shown;
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let mut buttons = Vec::<PickerButton>::new();
        let mut bindings = Vec::new();
        let mut button = |id: &str, label: String, keys: Vec<PickerKeyChord>, on: Option<PickerSpot>, press: Press| {
            if !buttons.iter().any(|b| b.id == id) {
                buttons.push(PickerButton {
                    id: id.into(),
                    label,
                    short: None,
                    symbol: None,
                    description: None,
                    keys,
                    checked: None,
                    off: None,
                    repeats: false,
                });
            }
            bindings.push(Binding(id.into(), on, press));
            id.to_owned()
        };
        let escape = button(
            "escape",
            say("picker-key-close"),
            key("Escape", vec![]),
            None,
            Press::Escape,
        );
        let mut footer = Vec::new();
        let mut main = None;
        let mut row_menus = Vec::new();
        let mut panel = None;
        let mut says = Vec::new();
        let mut message = |text: String, buttons: Vec<String>| {
            let id = text
                .bytes()
                .fold(0u64, |n, c| n.wrapping_mul(31).wrapping_add(c.into()));
            says.push(PickerSay {
                outside: (text == say("picker-delivery-no-answer")
                    || text == say("picker-delivery-stopped")
                    || text == say("picker-delivery-sent-copy-failed")
                    || text == say("picker-delivery-write-failed"))
                .then(|| text.clone()),
                id,
                text,
                buttons,
                kind: PickerSayKind::Problem,
                close: None,
            });
        };
        if let Some(words) = self.excerpt.as_ref().and_then(|e| e.before()) {
            message(words, vec![]);
        }
        if let Some(reason) = self.refused {
            message(say(reason), vec![]);
        } else if let Some(change) = &self.correction {
            let (plan, live) =
                self.known
                    .front
                    .plan(language, self.known.citation_now().is_some_and(|c| c.editable), false);
            if !screen.writing && !screen.searching && !change.permits(plan.action, live) {
                message(say("picker-document-unavailable"), vec![]);
            }
        }
        if let Some(text) = &self.notice {
            message(text.clone(), vec![]);
        }
        if self.unknown().is_some() {
            let mut choices = vec![button(
                "arrived",
                say("picker-already-there"),
                vec![],
                None,
                Press::Again(false),
            )];
            if let Delivery::Unknown(sent) = &self.delivery
                && sent.matches(s)
            {
                choices.push(button(
                    "again",
                    say("picker-try-again"),
                    vec![],
                    None,
                    Press::Again(true),
                ));
            }
            message(say("picker-delivery-no-answer"), choices);
        }
        if self.unsaved && self.panel.is_none() && self.menu.is_none() && self.review.is_none() && self.paper.is_none()
        {
            message(
                say("picker-draft-unsaved"),
                vec![button(
                    "retry-save",
                    say("picker-try-again"),
                    vec![],
                    None,
                    Press::RetrySave,
                )],
            );
        }
        for status in screen.status.iter().chain(status) {
            if status.cause == PickerProblemKind::NoCitationKey
                && let Some(token) = self.key_offer()
            {
                let keys = &self.known.keys;
                let text = if let [one] = keys.as_slice()
                    && let Some(title) = status.subject.as_deref()
                {
                    crate::catalogue::say(language, "picker-key-offer", &[("title", title), ("key", &one.key)])
                } else {
                    let names = keys.iter().map(|k| k.key.as_str()).collect::<Vec<_>>().join(", ");
                    crate::catalogue::count_with(language, "picker-keys-offer", keys.len(), &[("keys", &names)])
                        .unwrap_or_else(|| status.text.clone())
                };
                message(
                    text,
                    vec![button(
                        "save-keys",
                        say("picker-save-citation-keys"),
                        vec![],
                        None,
                        Press::SaveKeys(token),
                    )],
                );
            } else {
                message(status.text.clone(), vec![]);
            }
        }
        let unavailable = self
            .person
            .draft
            .items
            .iter()
            .filter(|item| matches!(self.known.standing_of(item.occurrence), Some(Standing::Missing)))
            .count();
        if unavailable > 0
            && let Some(text) = crate::catalogue::count_in(language, "picker-citation-missing", unavailable)
        {
            message(text, vec![]);
        }
        if self.proposals > 0
            && self.menu.is_none()
            && self.panel.is_none()
            && self.review.is_none()
            && self.paper.is_none()
            && let Some(text) = crate::catalogue::count_in(language, "ai-add-to-confirm", self.proposals)
        {
            let review = button(
                "review-proposals",
                say("picker-native-review-additions"),
                vec![],
                None,
                Press::Command(ibis_core::contract::picker::PickerActionId::ReviewAiAdditions),
            );
            says.push(PickerSay {
                outside: None,
                id: self.proposals as u64,
                text,
                buttons: vec![review],
                kind: PickerSayKind::Offer,
                close: None,
            });
        }
        if let Some(text) = &self.confirmation {
            says.push(PickerSay {
                outside: None,
                id: self.known.spent,
                text: text.clone(),
                buttons: vec![],
                kind: PickerSayKind::Done,
                close: None,
            });
        }
        let front = &self.known.front;
        let written = self.known.citation_now();
        let style = self.current_style();
        let shares = style
            .and_then(crate::outputs::find)
            .is_some_and(|output| output.exports_records);
        let (mut plan, _) = front.plan(language, written.is_some_and(|w| w.editable), shares);
        if screen.citation.len() > 1 {
            crate::picker::delivery::label_several(&mut plan, screen.citation.len(), language);
        }
        let title = if front.pane {
            say("picker-pane-insert")
        } else {
            plan.title
        };
        let ready = s.offer.as_ref().and_then(|o| o.arrives.as_ref());
        let primary = if crate::SYSTEM == ibis_core::destination::System::Macos {
            Command
        } else {
            Control
        };
        if self.panel.is_none() {
            let enter = button(
                "cite",
                title.clone(),
                key("Return", vec![]),
                None,
                Press::Cite(Way::Main),
            );
            if ready.is_some() {
                main = Some(enter);
            }
            if self.correction.is_none() && !front.pane && front.editor.is_none() && ready.is_some() {
                button(
                    "copy",
                    say("picker-native-copy"),
                    key("Return", vec![Alt]),
                    None,
                    Press::Cite(Way::Copy),
                );
            }
            footer.push(button(
                "add",
                say("picker-details-add"),
                key("Return", vec![Shift]),
                None,
                Press::QuickAdd,
            ));
            if screen.can_undo {
                button("undo", say("picker-undo"), key("z", vec![primary]), None, Press::Undo);
            }
            if screen.can_redo {
                let keys = if crate::SYSTEM == ibis_core::destination::System::Windows {
                    key("y", vec![primary])
                } else {
                    key("z", vec![Shift, primary])
                };
                button("redo", say("picker-native-redo"), keys, None, Press::Redo);
            }
            if s.added.len() > 1 {
                let label = if screen.keep_order {
                    "picker-use-style-order"
                } else {
                    "picker-keep-my-order"
                };
                footer.push(button(
                    "order",
                    say(label),
                    vec![],
                    None,
                    Press::KeepOrder(!screen.keep_order),
                ));
            }
            for (row, place) in s.rows.iter().enumerate() {
                let Some(at) = *place else { continue };
                let on = Some(PickerSpot::Row { row });
                let item = &s.picks[at].row.id;
                let activate = (double_click && ready.is_some()).then(|| {
                    button(
                        "cite-row",
                        title.clone(),
                        vec![],
                        on,
                        Press::CiteRow(item.clone(), Way::Main),
                    )
                });
                let toggle = if let Some(cite) = screen
                    .citation
                    .iter()
                    .find(|c| c.row.id == *item && c.occurrence().is_some())
                {
                    button(
                        "take-row",
                        say("picker-remove-reference"),
                        vec![],
                        on,
                        Press::Remove(cite.token.clone()),
                    )
                } else {
                    button("add-row", say("picker-details-add"), vec![], on, Press::AddRow(at))
                };
                let mut groups = vec![];
                if !front.pane && front.editor.is_none() && !screen.searching {
                    let paper = &s.picks[at].row;
                    let actions = vec![
                        button(
                            "show-paper",
                            say(
                                crate::picker::commands::command(ibis_core::contract::picker::PickerActionId::Peek)
                                    .label,
                            ),
                            vec![],
                            on,
                            Press::Paper(item.clone(), paper.cite.clone()),
                        ),
                        button("read-paper", say("preview-open"), vec![], on, Press::Read(at)),
                        button(
                            "open-paper",
                            say("palette-open-reference"),
                            vec![],
                            on,
                            Press::Open(item.clone(), paper.cite.clone(), None),
                        ),
                    ];
                    groups.push(PickerButtonGroup {
                        label: Some(paper.title.clone()),
                        buttons: actions,
                    });
                }
                row_menus.push(PickerRowMenuPlace {
                    rows: vec![row],
                    groups,
                    inline: vec![toggle.clone()],
                    toggle: Some(toggle),
                    activate,
                });
            }
        }
        let mut references = Vec::new();
        let mut typed = screen.citation.iter().filter(|c| c.occurrence().is_none());
        let replace = match (typed.next(), typed.next()) {
            (Some(c), None) if self.correction.is_some() && ready.is_some() => Some(crate::catalogue::say(
                language,
                "picker-replace-reference",
                &[("title", c.row.title.as_str())],
            )),
            _ => None,
        };
        for (reference, cite) in screen.citation.iter().enumerate() {
            let on = Some(PickerSpot::Reference { reference });
            let mut actions = vec![
                button(
                    "details",
                    say("picker-details"),
                    vec![],
                    on,
                    Press::OpenDetails(cite.token.clone()),
                ),
                button(
                    "remove",
                    say("picker-remove-reference"),
                    vec![],
                    on,
                    Press::Remove(cite.token.clone()),
                ),
            ];
            let mut problem = None;
            let mut locator_kind = crate::picker::details::locator_kind(&cite.row, &cite.details);
            let id = if let Some(id) = cite.occurrence() {
                if let Some(label) = &replace {
                    actions.push(button("replace", label.clone(), vec![], on, Press::Replace(id)));
                }
                if ready.is_some() && !front.pane && self.correction.is_none() {
                    actions.push(button(
                        "repeat",
                        say("picker-native-repeat-reference"),
                        vec![],
                        on,
                        Press::Repeat(id),
                    ));
                }
                if self.panel == Some(id) {
                    locator_kind = self.kind.unwrap_or(locator_kind);
                    panel = Some(PickerPanel::Details {
                        reference,
                        forms: style
                            .and_then(crate::outputs::find)
                            .map(|f| f.forms.clone())
                            .unwrap_or_default(),
                        locators: ibis_core::contract::LocatorTerm::ALL
                            .into_iter()
                            .map(|term| ibis_core::contract::picker::PickerLocator {
                                term,
                                name: say(&crate::catalogue::id("locator", term)),
                                short_name: say(&crate::catalogue::id("locator-short", term)),
                            })
                            .collect(),
                        tab_order: {
                            use ibis_core::contract::picker::PickerDetailControl::*;
                            vec![LocatorKind, LocatorValue, Prefix, Suffix, ShowAs]
                        },
                        examples: self.examples_asked().and_then(|q| self.known.examples(&q)),
                        close: escape.clone(),
                    });
                }
                match self.known.standing_of(id) {
                    Some(Standing::Changed(row)) => {
                        problem = Some(crate::catalogue::say(
                            language,
                            "picker-record-replaced",
                            &[("title", &row.title)],
                        ));
                        actions.push(button(
                            "accept",
                            say("picker-accept-record"),
                            vec![],
                            on,
                            Press::AcceptRecord(id, row.cite.clone()),
                        ));
                    }
                    Some(Standing::Missing) => {
                        problem = crate::catalogue::count_in(language, "picker-citation-missing", 1)
                    }
                    _ => (),
                }
                format!("added-{id}")
            } else {
                format!("typed-{}-{}", cite.row.id.library.as_str(), cite.row.id.key)
            };
            references.push(PickerReference {
                id,
                item: cite.row.id.clone(),
                label: cite.row.title.clone(),
                note: cite.details.locator.as_ref().map(|l| l.value.clone()),
                added: cite.occurrence().is_some(),
                problem,
                details: cite.details.clone(),
                locator_kind,
                menu: vec![PickerButtonGroup {
                    label: None,
                    buttons: actions,
                }],
            });
        }
        // A saved work may no longer have a row. It must still be possible
        // to take that occurrence out without losing the rest of the shelf.
        for item in &self.person.draft.items {
            let token = Token::Added(item.occurrence);
            // The old work is deliberately absent while typing a replacement.
            // Only a work without a row needs an extra removal control.
            if s.tokens.contains(&token) || self.shelf_row(item).is_some() {
                continue;
            }
            let reference = references.len();
            let remove = button(
                "remove",
                say("picker-remove-reference"),
                vec![],
                Some(PickerSpot::Reference { reference }),
                Press::Remove(token),
            );
            references.push(PickerReference {
                id: format!("added-{}", item.occurrence),
                item: item.kept.item.clone(),
                label: item.kept.work.title.clone(),
                added: true,
                note: None,
                problem: crate::catalogue::count_in(language, "picker-citation-missing", 1),
                details: item.kept.details.clone(),
                locator_kind: item
                    .kept
                    .details
                    .locator
                    .as_ref()
                    .map_or(ibis_core::contract::LocatorTerm::Page, |l| l.term),
                menu: vec![PickerButtonGroup {
                    label: None,
                    buttons: vec![remove],
                }],
            });
        }
        let citation = (!references.is_empty()).then(|| {
            let add_page = ready
                .and_then(|_| written?.add_page.clone())
                .filter(|_| self.panel.is_none());
            if let Some(page) = &add_page
                && let Some(token) = s.tokens.last()
            {
                button(
                    &page.button,
                    page.label.clone(),
                    vec![],
                    None,
                    Press::OpenDetails(token.clone()),
                );
            }
            PickerCitationLine {
                references,
                text: screen.written.as_ref().map(|w| w.text.clone()),
                display: screen.written.as_ref().map(|w| w.display.clone()),
                writing: screen.writing,
                add_page,
                replaces: self
                    .correction
                    .as_ref()
                    .map(|c| crate::catalogue::say(language, "picker-replaces", &[("citation", c.text())])),
                left_out: ready.and_then(|a| a.left_out.clone()),
                count: None,
            }
        });
        let hint = self.fact.as_ref().and_then(|fact| self.known.hint(fact, language));
        let clue = if let Some(doc) = self.suggested_document() {
            let check = button(
                "document-library",
                say(if doc.file().is_some() {
                    "picker-manuscript-use"
                } else {
                    "preview-open"
                }),
                vec![],
                None,
                Press::Inspect(doc.clone()),
            );
            let hide = button("dismiss-clue", say("picker-dismiss"), vec![], None, Press::DismissClue);
            Some(PickerClue {
                title: doc.title(language),
                detail: doc
                    .file()
                    .and_then(|p| p.file_name())
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                buttons: vec![check, hide],
            })
        } else if let Some(known::Hint::NewPdf(pdf)) = hint {
            let mut actions = vec![];
            if self.save_entry {
                actions.push(button(
                    "review-pdf",
                    say("picker-add-reference"),
                    vec![],
                    None,
                    Press::ReviewPdf(pdf.clone()),
                ));
            }
            actions.push(button(
                "dismiss-clue",
                say("picker-dismiss"),
                vec![],
                None,
                Press::DismissClue,
            ));
            Some(PickerClue {
                title: pdf.record["title"].as_str().unwrap_or_default().to_owned(),
                detail: if self.save_entry {
                    say("picker-online-attachment")
                } else {
                    say("picker-save-unavailable")
                },
                buttons: actions,
            })
        } else if let Some(known::Hint::Message(text)) = hint {
            Some(PickerClue {
                title: text.clone(),
                detail: String::new(),
                buttons: vec![button(
                    "dismiss-clue",
                    say("picker-dismiss"),
                    vec![],
                    None,
                    Press::DismissClue,
                )],
            })
        } else if let Some(fact) = &self.fact
            && let Some(row) = self.known.clue(fact, language)
        {
            let (label, detail) = match fact {
                known::Fact::Page(page) => (
                    say("picker-native-cite-highlight"),
                    page.printed.clone().unwrap_or_else(|| page.page.to_string()),
                ),
                known::Fact::Pdf(_) | known::Fact::Browser(_) => (say("picker-details-add"), String::new()),
            };
            let add = button(
                "use-page",
                label,
                vec![],
                None,
                Press::Stage(fact.clone(), row.id.clone(), row.cite.clone()),
            );
            let hide = button("dismiss-clue", say("picker-dismiss"), vec![], None, Press::DismissClue);
            Some(PickerClue {
                title: row.title.clone(),
                detail,
                buttons: vec![add, hide],
            })
        } else if let Some(text) = &self.selection {
            let search = button(
                "use-selection",
                say("picker-keys-search"),
                vec![],
                None,
                Press::Search(text.clone()),
            );
            let hide = button("dismiss-clue", say("picker-dismiss"), vec![], None, Press::DismissClue);
            Some(PickerClue {
                title: say("picker-keys-search"),
                detail: text.clone(),
                buttons: vec![search, hide],
            })
        } else if !self.repeats.is_empty()
            && self.person.field.is_empty()
            && self.person.draft.is_empty()
            && self.correction.is_none()
            && self.refused.is_none()
            && self.menu.is_none()
            && self.sent().is_none()
            && self.unknown().is_none()
            && self.review.is_none()
            && self.paper.is_none()
        {
            let actions = self
                .repeats
                .iter()
                .enumerate()
                .map(|(at, (label, draft))| {
                    button(
                        &format!("cited-{at}"),
                        label.clone(),
                        vec![],
                        None,
                        Press::Reopen(draft.clone()),
                    )
                })
                .collect();
            Some(PickerClue {
                title: say("picker-cited-heading"),
                detail: String::new(),
                buttons: actions,
            })
        } else {
            None
        };
        let mut empty = screen.empty.clone().map(|title| PickerNothing {
            title,
            detail: None,
            buttons: vec![],
        });
        if let Some(rows) = self.known.rows_now(&self.person).filter(|_| !screen.searching) {
            if let Some(record) = &rows.entry {
                let save = button(
                    "save-entry",
                    say(if self.zotero {
                        "picker-online-zotero"
                    } else {
                        "picker-online-confirm-save"
                    }),
                    vec![],
                    None,
                    Press::Review(record.clone()),
                );
                empty = Some(PickerNothing {
                    title: record["title"].as_str().unwrap_or_default().into(),
                    detail: (!self.save_entry).then(|| say("picker-save-unavailable")),
                    buttons: vec![save],
                });
            } else if let Some(query) = &self.lookup {
                let mut result = PickerNothing {
                    title: say("picker-online-lookup"),
                    detail: None,
                    buttons: vec![],
                };
                match self.known.results(query) {
                    None => result.title.push('…'),
                    Some(Err(error)) => result.detail = Some(error.clone()),
                    Some(Ok(found)) if found.is_empty() => result.title = say("picker-no-matches"),
                    Some(Ok(found)) => {
                        result.title = say("picker-online-choose");
                        for (i, record) in found.iter().enumerate() {
                            result.buttons.push(button(
                                &format!("review-{i}"),
                                record["title"].as_str().unwrap_or_default().into(),
                                vec![],
                                None,
                                Press::Review(record.clone()),
                            ));
                        }
                    }
                }
                empty = Some(result);
            } else if self.online
                && let Some((query, token, sends)) = &rows.disclosure
            {
                let lookup = button(
                    "lookup",
                    say("picker-online-lookup"),
                    vec![],
                    None,
                    Press::Lookup(query.clone(), token.clone()),
                );
                empty = Some(PickerNothing {
                    title: say("picker-no-matches"),
                    detail: Some(sends.clone()),
                    buttons: vec![lookup],
                });
            }
        }
        if let Some((item, paper)) = &self.paper {
            panel = Some(PickerPanel::Paper {
                item: item.clone(),
                paper: Box::new(paper.clone()),
                buttons: vec![],
                close: escape.clone(),
            });
        }
        if let Some((_, preview, _)) = &self.review {
            let confirm = button(
                "confirm-save",
                say(if self.zotero {
                    "picker-online-zotero"
                } else {
                    "picker-online-confirm-save"
                }),
                vec![],
                None,
                Press::Confirm(preview.changes.confirm.clone()),
            );
            panel = Some(PickerPanel::Ask {
                title: say(if self.zotero {
                    "picker-online-zotero"
                } else {
                    "picker-online-bibtex"
                }),
                text: std::iter::once(preview.contents.clone())
                    .chain(preview.attachment.clone())
                    .collect(),
                changes: Some(preview.changes.clone()),
                sends: None,
                buttons: vec![confirm, escape.clone()],
            });
        }
        if !self.save_entry
            && let Some(save) = buttons.iter_mut().find(|b| b.id == "save-entry")
        {
            save.off = Some(say("picker-save-unavailable"));
            bindings.retain(|b| b.0 != "save-entry");
        }
        if let Some(arrives) = ready
            && let Some(enter) = buttons.iter_mut().find(|b| b.id == "cite")
        {
            enter.description = if arrives.live {
                Some(say("picker-will-be-editable"))
            } else {
                plan.recovery
            };
        }
        let mut scene = PickerScene {
            pane: if !front.pane {
                None
            } else if self.held.is_some() || matches!(self.delivery, Delivery::Out(_)) {
                Some(PickerPaneState::Pending)
            } else {
                self.excerpt.as_ref().map(|_| PickerPaneState::Passage)
            },
            opening: self.opening,
            number: s.number,
            field: PickerFieldText {
                prompt: say("picker-try-search"),
                typed: s.typing,
                set,
            },
            sections: screen.sections.clone(),
            marked: s.marked.and_then(|at| s.rows.iter().position(|r| *r == Some(at))),
            row_menus,
            count: screen.count_label.clone(),
            // A missing library blocks offers, but there is no search to wait for.
            searching: screen.searching
                && (self.known.library.is_some()
                    || !status.iter().any(|s| {
                        matches!(
                            s.cause,
                            PickerProblemKind::LibraryMissing
                                | PickerProblemKind::LibraryUnreadable
                                | PickerProblemKind::LibraryRefreshFailed
                                | PickerProblemKind::NoLibrary
                        )
                    })),
            empty,
            hint: screen.hint.clone(),
            filters: vec![],
            clue,
            citation,
            format: self
                .held_style()
                .and_then(crate::outputs::find)
                .map(|f| crate::picker::output_name(&f, language))
                .unwrap_or_else(|| format.into()),
            format_button: None,
            search_tools: vec![],
            says,
            panel,
            buttons,
            main,
            footer,
            stays: self.stays,
            size: self.controls.picker_size,
            tour_step: None,
            announcement: None,
        };
        if self.panel.is_none() && self.review.is_none() && self.paper.is_none() {
            self.commands(&screen, &mut scene, &mut bindings);
        }
        if self.paper.is_some() || self.review.is_some() || matches!(scene.panel, Some(PickerPanel::Details { .. })) {
            scene.main = Some(escape.clone());
            scene
                .buttons
                .retain(|button| button.id == escape || button.id == "confirm-save");
            bindings.retain(|binding| binding.0 == escape || binding.0 == "confirm-save");
            scene.footer.clear();
            scene.row_menus.clear();
        }
        let before = self.screens.iter().rev().nth(1);
        let changed = before.is_none_or(|old| old.words != s.words || old.rows != s.rows || old.panel != s.panel);
        let moved = before.is_some_and(|old| old.marked != s.marked);
        let first = scene.says.first();
        let notice = first
            .filter(|n| Some(n.id) != self.spoken_notice)
            .map(|n| n.text.clone());
        self.spoken_notice = first.map(|n| n.id);
        if changed || moved || notice.is_some() {
            let results = (!scene.searching && scene.panel.is_none() && (changed || moved)).then(|| {
                ibis_core::contract::picker::PickerResultAnnouncement {
                    count: if changed {
                        scene.count.clone().or_else(|| screen.empty.clone())
                    } else {
                        None
                    },
                    selection: s.marked.map(|i| s.picks[i].row.title.clone()),
                    keep_count: !changed,
                    delay_ms: if changed { 250 } else { 0 },
                }
            });
            scene.announcement = Some(ibis_core::contract::picker::PickerAnnouncement {
                citation: vec![],
                notice,
                hint: None,
                results,
            });
        }
        if let Some(shown) = self.screens.back_mut() {
            shown.bindings = bindings;
        }
        scene
    }
}
