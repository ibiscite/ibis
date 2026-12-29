//! The places a press can name, saved alongside the offer, never looked up
//! in a newer drawing.
use super::*;
use ibis_core::contract::{
    picker::{KeyModifier, PickerKeyChord},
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
    pub(in crate::picker) fn language(&self) -> Language {
        self.language
    }

    pub(in crate::picker) fn closes(&self, press: &Press) -> bool {
        matches!(press, Press::Escape)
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
        match touch {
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
                outside: None,
                id,
                text,
                buttons,
                kind: PickerSayKind::Problem,
                close: None,
            });
        };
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
        for status in screen.status.iter().chain(status) {
            message(status.text.clone(), vec![]);
        }
        let unavailable = self
            .person
            .draft
            .items
            .iter()
            .filter(|item| matches!(self.known.standing_of(item.occurrence), Some(Standing::Missing)))
            .count();
        if unavailable > 0 {
            if let Some(text) = crate::catalogue::count_in(language, "picker-citation-missing", unavailable) {
                message(text, vec![]);
            }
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
        let style = self.person.draft.style.as_deref().or(front.format.as_deref());
        let shares = style
            .and_then(crate::outputs::find)
            .is_some_and(|output| output.exports_records);
        let (plan, _) = front.plan(language, written.is_some_and(|w| w.editable), shares);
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
            if !front.pane && ready.is_some() {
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
                row_menus.push(PickerRowMenuPlace {
                    rows: vec![row],
                    groups: vec![],
                    inline: vec![toggle.clone()],
                    toggle: Some(toggle),
                    activate,
                });
            }
        }
        let mut references = Vec::new();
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
                        examples: None,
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
            if s.tokens.contains(&token) {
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
                replaces: None,
                left_out: ready.and_then(|a| a.left_out.clone()),
                count: None,
            }
        });
        let empty = if let Some(title) = self.known.rows_now(&self.person).and_then(|r| r.entry.clone()) {
            let id = "save-entry".to_owned();
            buttons.push(PickerButton {
                id: id.clone(),
                label: say("picker-online-confirm-save"),
                short: None,
                symbol: None,
                keys: vec![],
                checked: None,
                off: Some(say("picker-save-unavailable")),
                description: None,
                repeats: false,
            });
            Some(PickerNothing {
                title,
                detail: Some(say("picker-save-unavailable")),
                buttons: vec![id],
            })
        } else {
            screen.empty.clone().map(|title| PickerNothing {
                title,
                detail: None,
                buttons: vec![],
            })
        };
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
            searching: screen.searching,
            empty,
            hint: screen.hint.clone(),
            filters: vec![],
            clue: None,
            citation,
            format: self
                .person
                .draft
                .style
                .as_deref()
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
        if self.panel.is_none() {
            self.commands(&screen, &mut scene, &mut bindings);
        }
        self.screens.back_mut().unwrap().bindings = bindings;
        scene
    }
}
