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

fn reference_id(item: &ItemRef, occurrence: u64) -> String {
    format!("{occurrence}-{}-{}", item.library.as_str(), item.key)
}

impl Session {
    fn drag_source(&self, scene: u64) -> Option<&Shown> {
        let shown = self.screens.back()?;
        if shown.number != scene
            || self.known.front.pane
            || self.correction.is_some()
            || self.refused.is_some()
            || self.menu.is_some()
            || self.paper.is_some()
            || self.reading.is_some()
            || self.panel.is_some()
            || self.review.is_some()
            || self.known.searching(&self.person, self.language)
            || self.sent().is_some()
            || shown.typing != self.person.field.number()
            || self.offer() != shown.offer
        {
            return None;
        }
        Some(shown)
    }

    pub(in crate::picker) fn drag_file(&self, scene: u64, row: usize) -> Option<&files::Target> {
        let shown = self.drag_source(scene)?;
        shown.bindings.iter().find_map(|binding| match &binding.2 {
            Press::File(target, files::Action::Reveal) if binding.1 == Some(PickerSpot::Row { row }) => {
                Some(target.as_ref())
            }
            _ => None,
        })
    }

    pub(in crate::picker) fn drag(
        &self,
        engine: &crate::Engine,
        scene: u64,
        row: Option<usize>,
    ) -> Option<std::sync::Arc<crate::service::PreparedCitation>> {
        let shown = self.drag_source(scene)?;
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
            && self.reading.is_none()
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
        if let PickerTouch::Button { id, on } = &touch
            && let Some(binding) = s.bindings.iter().find(|b| b.0 == *id && b.1 == *on)
            && (matches!(
                binding.2,
                Press::File(..) | Press::Part(_) | Press::ScreenFix(_) | Press::One(_)
            ) || matches!(self.menu, Some(Menu::Files(..)))
                || self.reading.is_some())
            && !self.screens.back().is_some_and(|latest| {
                latest
                    .bindings
                    .iter()
                    .any(|b| b.0 == *id && b.1 == *on && b.2 == binding.2)
            })
        {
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
            PickerTouch::Button { ref id, .. }
                if id.starts_with("undo-remove-") || id.starts_with("dismiss-notice-") =>
            {
                let Some(binding) = s.bindings.iter().find(|b| b.0 == *id) else {
                    return Press::Cancel;
                };
                if self
                    .screens
                    .back()
                    .is_none_or(|latest| !latest.bindings.iter().any(|b| b.0 == *id))
                {
                    return Press::Cancel;
                }
                binding.2.clone()
            }
            PickerTouch::Button { id, on } => s
                .bindings
                .iter()
                .find(|b| b.0 == id && b.1 == on)
                .map(|b| b.2.clone())
                .unwrap_or(Press::Cancel),
            PickerTouch::Filter { text } if text.len() <= 4096 => Press::Filter(text),
            PickerTouch::Mark { id }
                if s.bindings
                    .iter()
                    .any(|b| b.0 == id && !matches!(b.2, Press::Explain(_))) =>
            {
                Press::Mark(id)
            }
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
                Some(token) if s.panel.as_ref() == Some(token) => {
                    Press::ChangeDetails(token.clone(), control, locator_kind, details)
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
        use ibis_core::contract::picker::PickerActionId as Id;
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
            let id = notice_id(&text);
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
        if let Delivery::Out(sent) = &self.delivery
            && sent.way != Way::Copy
            && let Some(app) = sent.offer.front.label.as_deref()
            && sent
                .offer
                .arrives
                .as_ref()
                .is_some_and(|a| a.action != ibis_core::contract::picker::DeliveryAction::Copy)
        {
            message(
                crate::catalogue::say(language, "picker-delivery-waiting", &[("app", app)]),
                vec![],
            );
        }
        if let Some(prompt) = self.image {
            let (text, fixes) = prompt.message();
            let actions = fixes
                .iter()
                .map(|&fix| {
                    let label = fix.label();
                    button(label, say(label), vec![], None, Press::ScreenFix(fix))
                })
                .collect();
            message(say(text), actions);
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
                && sent.offer.front.editor.is_none()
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
        let unobstructed = self.panel.is_none()
            && self.menu.is_none()
            && self.paper.is_none()
            && self.reading.is_none()
            && self.review.is_none();
        if unobstructed && let Some(token) = self.library_undo {
            message(
                say("settings-library-switched"),
                vec![button(
                    "undo-library",
                    say("picker-undo"),
                    vec![],
                    None,
                    Press::Recover(Recovery::Library(token)),
                )],
            );
        }
        if unobstructed && self.unsaved {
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
        let pane = self.known.front.pane;
        let no_source = pane && self.source.is_none() && status.is_empty();
        if no_source {
            message(say("word-pane-no-library"), vec!["cmd-Reload".into()]);
        }
        for status in screen.status.iter().chain(status) {
            use PickerProblemKind::*;
            if pane
                && matches!(
                    status.cause,
                    SettingsUnreadable | NoLibrary | LibraryMissing | LibraryUnreadable | LibraryRefreshFailed
                )
            {
                let guidance = format!("{} {}", status.text, say("picker-pane-library-help"));
                message(guidance, vec!["cmd-Reload".into()]);
                continue;
            }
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
                use ibis_core::contract::picker::PickerFix::*;
                let action = status.fix.and_then(|fix| {
                    let press = match fix {
                        DeliverAgain if s.offer.as_ref()?.arrives.is_some() && self.unknown().is_none() => {
                            Press::Cite(Way::Main)
                        }
                        AllowPaste if !pane => Press::Permission(PickerPermission::Paste),
                        AllowAutomation if !pane => Press::Permission(PickerPermission::Automation),
                        AllowFileAccess if !pane => Press::Permission(PickerPermission::Files),
                        ReloadLibrary => Press::Command(ibis_core::contract::picker::PickerActionId::Reload),
                        OpenZotero => Press::Command(Id::OpenSource),
                        LocateLibrary => Press::Command(Id::LocateLibrary),
                        ChooseLibrary => Press::Command(Id::ChooseLibrary),
                        ChooseFormat if !self.fixed_style => Press::Formats(String::new()),
                        EditLocator | EditCitation => Press::OpenDetails(s.target.clone()?),
                        ClearSearch => Press::ClearSearch,
                        _ => return None,
                    };
                    Some(button(
                        &format!("fix-{}", fix.label_id()),
                        say(fix.label_id()),
                        vec![],
                        None,
                        press,
                    ))
                });
                let mut actions: Vec<_> = action.into_iter().collect();
                if self.can_use_library {
                    let repair = match status.cause {
                        SettingsUnreadable => Some(("app-tray-settings", Id::Settings)),
                        LibraryMissing => Some(("picker-native-settings-replace-library", Id::ChooseLibrary)),
                        _ if status.fix == Some(OpenZotero) => Some((ReloadLibrary.label_id(), Id::Reload)),
                        _ => None,
                    };
                    if let Some((label, id)) = repair {
                        actions.push(button(
                            &format!("repair-{id:?}"),
                            say(label),
                            vec![],
                            None,
                            Press::Command(id),
                        ));
                    }
                }
                message(status.text.clone(), actions);
            }
        }
        // The previous citation's project notice must not pre-empt this press's key check.
        if unobstructed
            && !matches!(self.delivery, Delivery::Out(_))
            && let Some(problem) = &self.project_problem
        {
            let choices = problem
                .actions
                .iter()
                .enumerate()
                .filter(|(_, a)| {
                    a.decision != ibis_core::contract::picker::ProjectReferenceDecision::OpenReference
                        || self.person.field.is_empty()
                })
                .map(|(i, a)| {
                    button(
                        &format!("project-{i}"),
                        a.label.clone(),
                        vec![],
                        None,
                        Press::Recover(Recovery::Project(problem.id.clone(), a.decision)),
                    )
                })
                .collect();
            message(problem.text.clone(), choices);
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
        let reading = self.reading();
        if reading.conflict {
            message(say("picker-reference-has-page"), vec![]);
        } else if let Some(details) = reading.first {
            let mut parts = Vec::new();
            if let Some(prefix) = details.prefix {
                parts.push(crate::catalogue::say(
                    language,
                    "picker-native-read-prefix",
                    &[("text", &prefix)],
                ));
            }
            if let Some(locator) = details.locator {
                let term = say(&crate::catalogue::id("locator", locator.term));
                parts.push(crate::catalogue::say(
                    language,
                    "picker-native-read-locator",
                    &[("term", &term), ("value", &locator.value)],
                ));
            }
            if reading.count > 1
                && let Some(more) = crate::catalogue::count_in(language, "picker-native-read-more", reading.count - 1)
            {
                parts.push(more);
            }
            if !parts.is_empty() {
                says.push(PickerSay {
                    outside: None,
                    id: s.typing,
                    text: parts.join(", "),
                    buttons: vec![],
                    kind: PickerSayKind::Offer,
                    close: None,
                });
            }
        }
        if self.proposals > 0
            && self.menu.is_none()
            && self.panel.is_none()
            && self.review.is_none()
            && self.paper.is_none()
            && self.reading.is_none()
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
        if let Some((id, text)) = &self.removed {
            let undo = button(
                &format!("undo-remove-{id}"),
                say("picker-undo"),
                vec![],
                None,
                Press::Undo,
            );
            says.insert(
                0,
                PickerSay {
                    id: *id,
                    text: text.clone(),
                    outside: None,
                    buttons: vec![undo],
                    kind: PickerSayKind::Done,
                    close: None,
                },
            );
        }
        if self.reviews_output()
            && let Some((id, kind, text)) = &self.output
        {
            use ibis_core::contract::picker::{PickerOutputDecision, PickerOutputKind};
            let label = say(match kind {
                PickerOutputKind::Insert => "picker-assistant-insert",
                PickerOutputKind::Export => "picker-assistant-export",
            });
            let review = button(
                "assistant-review",
                label,
                vec![],
                None,
                Press::Recover(Recovery::Assistant(id.clone(), PickerOutputDecision::Review)),
            );
            let reject = button(
                "assistant-reject",
                say("picker-dismiss"),
                vec![],
                None,
                Press::Recover(Recovery::Assistant(id.clone(), PickerOutputDecision::Reject)),
            );
            says.push(PickerSay {
                id: notice_id(id.as_str()),
                text: text.clone(),
                outside: None,
                buttons: vec![review],
                kind: PickerSayKind::Offer,
                close: Some(reject),
            });
        }
        if let Some(text) = &self.confirmation {
            let mut actions = Vec::new();
            if let Some(token) = &self.entry_undo {
                actions.push(button(
                    "undo-entry",
                    say("picker-online-undo"),
                    vec![],
                    None,
                    Press::Recover(Recovery::Addition(token.clone())),
                ));
            }
            if self.copied
                && self.person.draft.is_empty()
                && self.person.field.is_empty()
                && let Some(last) = &self.last
            {
                actions.push(button(
                    "restore-copy",
                    say("picker-reopen-last"),
                    vec![],
                    None,
                    Press::Reopen(last.clone()),
                ));
            }
            if !pane && self.receipt_fix == Some(ibis_core::contract::picker::PickerFix::AllowPaste) {
                actions.push(button(
                    "allow-paste",
                    say("picker-allow-paste"),
                    vec![],
                    None,
                    Press::Permission(PickerPermission::Paste),
                ));
            }
            says.push(PickerSay {
                outside: None,
                id: self.known.spent,
                text: text.clone(),
                buttons: actions,
                kind: PickerSayKind::Done,
                close: None,
            });
        }
        if says.is_empty()
            && let Some(docs) = self.known.front.editor
        {
            let id = if docs {
                "picker-docs-waiting"
            } else {
                "picker-editor-waiting"
            };
            let text = crate::catalogue::say(language, id, &[("format", format)]);
            says.push(PickerSay {
                id: notice_id(&text),
                text,
                outside: None,
                buttons: vec![],
                kind: PickerSayKind::Problem,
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
        let practice = self.practice_words.is_some();
        let desktop = !practice && self.choose.is_none() && !front.pane && front.editor.is_none();
        let title = if practice {
            say("picker-native-practice-confirm")
        } else if self.choose.is_some() {
            say("picker-native-use-references")
        } else if front.pane {
            say("picker-pane-insert")
        } else {
            plan.title
        };
        let ready = s.offer.as_ref().and_then(|o| o.arrives.as_ref());
        if self.panel.is_none() {
            let enter = button(
                "cite",
                title.clone(),
                self.controls.chords(Id::Deliver),
                None,
                Press::Cite(Way::Main),
            );
            if ready.is_some() {
                main = Some(enter);
            }
            if self.correction.is_none() && desktop && ready.is_some() {
                button(
                    "copy",
                    say("picker-native-copy"),
                    self.controls.chords(Id::Copy),
                    None,
                    Press::Cite(Way::Copy),
                );
            }
            footer.push(button(
                "add",
                say("picker-details-add"),
                self.controls.chords(Id::Toggle),
                None,
                Press::QuickAdd,
            ));
            if screen.can_undo {
                button(
                    "undo",
                    say("picker-undo"),
                    self.controls.chords(Id::Undo),
                    None,
                    Press::Undo,
                );
            }
            if screen.can_redo {
                let keys = self.controls.chords(Id::Redo);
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
            let numbered = commands::command(Id::DeliverByNumber);
            let mut numbers = ready.map(|_| self.controls.chords(numbered.id));
            for (row, place) in s.rows.iter().enumerate() {
                let Some(at) = *place else { continue };
                let on = Some(PickerSpot::Row { row });
                let item = &s.picks[at].row.id;
                let context = |id| commands::Context {
                    s: self,
                    screen: &screen,
                    id,
                    ready: ready.is_some(),
                    row: Some(at),
                    shelf: None,
                    page: None,
                };
                // Share the keys once, but bind each spot even when double click is disabled.
                let activate = numbered
                    .existing
                    .zip((numbered.bind)(&context(numbered.id)))
                    .map(|(control, press)| {
                        button(
                            control,
                            say(numbered.label),
                            numbers.take().unwrap_or_default(),
                            on,
                            press,
                        )
                    })
                    .filter(|_| double_click);
                let paper = &s.picks[at].row;
                let named = |key| crate::catalogue::say(language, key, &[("name", &paper.title)]);
                let toggle = if let Some(cite) = screen
                    .citation
                    .iter()
                    .find(|c| c.row.id == *item && c.occurrence().is_some())
                {
                    button(
                        &format!("take-row:{row}"),
                        named("picker-remove-named"),
                        vec![],
                        on,
                        Press::Remove(cite.token.clone()),
                    )
                } else {
                    button(
                        &format!("add-row:{row}"),
                        named("picker-add-named"),
                        vec![],
                        on,
                        Press::AddRow(at),
                    )
                };
                let mut groups = vec![];
                let mut inline = vec![toggle.clone()];
                let mut drag_file = None;
                if desktop && !screen.searching {
                    let actions = commands::ALL
                        .iter()
                        .filter_map(|&id| {
                            let spec = commands::command(id);
                            let key = spec.row?;
                            let press = (spec.bind)(&context(id))?;
                            if id == Id::Peek {
                                inline.push(button(
                                    &format!("show-paper:{row}"),
                                    named("picker-peek-named"),
                                    vec![],
                                    on,
                                    press.clone(),
                                ));
                            }
                            if id == Id::RevealPdf && self.correction.is_none() {
                                drag_file = Some(say("picker-row-drag-file"));
                            }
                            Some(button(key, say(spec.label), vec![], on, press))
                        })
                        .collect();
                    groups.push(PickerButtonGroup {
                        label: Some(paper.title.clone()),
                        buttons: actions,
                    });
                }
                row_menus.push(PickerRowMenuPlace {
                    rows: vec![row],
                    groups,
                    inline,
                    drag_file,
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
            button(
                "focus-reference",
                cite.row.title.clone(),
                vec![],
                on,
                Press::Focus(cite.token.clone()),
            );
            let mut actions = vec![
                button(
                    "details",
                    say("picker-details"),
                    vec![],
                    on,
                    Press::OpenDetails(cite.token.clone()),
                ),
                button(
                    &format!("remove:{reference}"),
                    crate::catalogue::say(language, "picker-remove-named", &[("name", &cite.row.title)]),
                    vec![],
                    on,
                    Press::Remove(cite.token.clone()),
                ),
            ];
            let mut problem = None;
            let mut locator_kind = crate::picker::details::locator_kind(&cite.row, &cite.details);
            if self.panel.as_ref() == Some(&cite.token) {
                let finish = button(
                    "finish-details",
                    say("picker-details-add"),
                    self.controls.chords(Id::Toggle),
                    None,
                    Press::FinishDetails(cite.token.clone()),
                );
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
                    close: if cite.occurrence().is_none() {
                        finish
                    } else {
                        escape.clone()
                    },
                });
            }
            if let Some(id) = cite.occurrence() {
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
                if matches!(self.known.standing_of(id), Some(Standing::DocumentOnly(_))) {
                    problem = Some(say("picker-only-in-document"));
                }
            }
            let mut menu = vec![PickerButtonGroup {
                label: None,
                buttons: actions,
            }];
            if desktop && self.panel.is_none() && !screen.searching && problem.is_none() {
                let actions: Vec<_> = commands::ALL
                    .iter()
                    .filter_map(|&id| {
                        let spec = commands::command(id);
                        let key = spec.row?;
                        let cx = commands::Context {
                            s: self,
                            screen: &screen,
                            id,
                            ready: ready.is_some(),
                            row: None,
                            shelf: Some(&cite.row),
                            page: None,
                        };
                        let press = (spec.bind)(&cx)?;
                        if !matches!(press, Press::File(..) | Press::One(_)) {
                            return None;
                        }
                        Some(button(key, say(spec.label), vec![], on, press))
                    })
                    .collect();
                if !actions.is_empty() {
                    menu.push(PickerButtonGroup {
                        label: Some(cite.row.title.clone()),
                        buttons: actions,
                    });
                }
            }
            references.push(PickerReference {
                id: reference_id(&cite.row.id, screen.reference_ids[reference]),
                item: cite.row.id.clone(),
                label: if let [first, last] = cite.row.authors.as_slice()
                    && cite.row.author_count == 2
                {
                    let authors = crate::catalogue::say(
                        language,
                        "picker-token-two-authors",
                        &[("first", first), ("last", last)],
                    );
                    format!("{authors} · {}", cite.row.title)
                } else {
                    cite.row.title.clone()
                },
                note: cite.details.locator.as_ref().map(|l| l.value.clone()),
                added: cite.occurrence().is_some(),
                problem,
                details: cite.details.clone(),
                locator_kind,
                menu,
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
                &format!("remove:{reference}"),
                crate::catalogue::say(language, "picker-remove-named", &[("name", &item.kept.work.title)]),
                vec![],
                Some(PickerSpot::Reference { reference }),
                Press::Remove(token),
            );
            references.push(PickerReference {
                id: reference_id(&item.kept.item, item.occurrence),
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
                && let Some(token) = s.target.as_ref()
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
                count: if s.added.len() == s.tokens.len() {
                    crate::catalogue::count_in(language, "picker-chosen-count", s.added.len())
                } else if s.tokens.len() > 1 {
                    crate::catalogue::count_in(language, "picker-works", s.tokens.len())
                } else {
                    None
                },
            }
        });
        let hint = self.fact.as_ref().and_then(|fact| self.known.hint(fact, language));
        let mut clue = if let Some(words) = self.practice_words.as_deref() {
            let key = say(if crate::SYSTEM == ibis_core::destination::System::Macos {
                "picker-native-return"
            } else {
                "picker-native-enter"
            });
            let (title, detail) = if ready.is_some() {
                (
                    say("picker-native-practice-result"),
                    crate::catalogue::say(language, "picker-sample-card-more", &[("key", &key)]),
                )
            } else {
                (
                    say("picker-sample-card-title"),
                    crate::catalogue::say(language, "picker-sample-card-line", &[("words", words), ("key", &key)]),
                )
            };
            Some(PickerClue {
                title,
                detail,
                buttons: vec![button(
                    "own-library",
                    say("picker-use-own-library"),
                    vec![],
                    None,
                    Press::UseOwnLibrary,
                )],
            })
        } else if let Some(doc) = self.suggested_document() {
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
        } else if let Some(known::Hint::Selection(rows)) = hint {
            let (title, detail) = if let [row] = rows.as_slice() {
                (row.title.clone(), row.full_byline.clone())
            } else {
                (
                    crate::catalogue::count_in(language, "picker-suggestion-zotero-selection", rows.len())
                        .unwrap_or_default(),
                    rows.iter()
                        .map(|row| row.title.as_str())
                        .collect::<Vec<_>>()
                        .join(" · "),
                )
            };
            let label = if matches!(self.fact, Some(known::Fact::Zotero(_))) {
                say("picker-native-cite-selection")
            } else {
                say("picker-details-add")
            };
            Some(PickerClue {
                title,
                detail,
                buttons: vec![
                    button(
                        "cite-selection",
                        label,
                        vec![],
                        None,
                        Press::StageSelection(rows.clone()),
                    ),
                    button("dismiss-clue", say("picker-dismiss"), vec![], None, Press::DismissClue),
                ],
            })
        } else if let Some(known::Hint::Identifier(link)) = hint {
            Some(PickerClue {
                title: say("picker-open-identifier"),
                detail: link.clone(),
                buttons: vec![
                    button(
                        "open-copied",
                        say("picker-open-identifier"),
                        vec![],
                        None,
                        Press::OpenIdentifier(link.clone()),
                    ),
                    button("dismiss-clue", say("picker-dismiss"), vec![], None, Press::DismissClue),
                ],
            })
        } else if let Some(known::Hint::NewPdf(pdf)) = hint {
            let mut actions = vec![];
            if self.save_entry {
                if let Some((_, sends)) = &pdf.sends {
                    actions.push(button(
                        "lookup-pdf",
                        sends.clone(),
                        vec![],
                        None,
                        Press::CheckPdf(Box::new(pdf.clone())),
                    ));
                }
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
        } else if let Some(known::Hint::Report(text, link)) = hint {
            let mut actions = vec![];
            if let Some(url) = link {
                actions.push(button(
                    "open-report",
                    say("picker-row-open-link"),
                    vec![],
                    None,
                    Press::Link(url.clone()),
                ));
            }
            actions.push(button(
                "copy-report",
                say("picker-online-copy"),
                vec![],
                None,
                Press::CopyReport(text.clone()),
            ));
            actions.push(button(
                "dismiss-clue",
                say("picker-dismiss"),
                vec![],
                None,
                Press::DismissClue,
            ));
            Some(PickerClue {
                title: text.clone(),
                detail: link.clone().unwrap_or_default(),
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
                    page.typed
                        .clone()
                        .or_else(|| page.printed.clone())
                        .unwrap_or_else(|| page.page.to_string()),
                ),
                known::Fact::CheckPdf(_)
                | known::Fact::Online(..)
                | known::Fact::Check(_)
                | known::Fact::Zotero(_)
                | known::Fact::Clipboard(_)
                | known::Fact::Pdf(_)
                | known::Fact::Browser(_) => (say("picker-details-add"), String::new()),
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
        } else if let Some(known::Fact::Online(id, _, _)) = &self.fact {
            let action = say(crate::picker::commands::command(*id).label);
            Some(PickerClue {
                title: crate::catalogue::say(language, "palette-running", &[("action", &action)]),
                detail: String::new(),
                buttons: vec![button(
                    "dismiss-clue",
                    say("picker-dismiss"),
                    vec![],
                    None,
                    Press::DismissClue,
                )],
            })
        } else if let Some((label, url)) = self.links(&screen.shown).and_then(|l| l.flagged.as_ref())
            && let Some(flag) = screen
                .shown
                .marked
                .and_then(|i| screen.shown.picks[i].row.flag.as_ref())
        {
            Some(PickerClue {
                title: flag.title.clone(),
                detail: flag.line.clone(),
                buttons: vec![button(
                    "open-flag",
                    label.clone(),
                    vec![],
                    None,
                    Press::Link(url.clone()),
                )],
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
        } else if self.can_send_list()
            && let Some(list) = &self.list
            && let Some(style) = self.current_style()
            && let Some(app) = front.label.as_deref()
            && let Some(bibtex) = format_for_list(style)
        {
            let pastes =
                front.plan(language, false, false).0.action == ibis_core::contract::picker::DeliveryAction::Paste;
            let label = say(match (bibtex, pastes) {
                (true, true) => "picker-native-paste-reference-bibtex",
                (true, false) => "picker-native-copy-reference-bibtex",
                (false, true) => "picker-native-paste-reference-list",
                (false, false) => "picker-native-copy-reference-list",
            });
            let detail = crate::catalogue::count_with(
                language,
                if bibtex {
                    "picker-native-reference-bibtex-detail"
                } else {
                    "picker-native-reference-list-detail"
                },
                list.items.len(),
                &[("app", app)],
            )
            .unwrap_or_default();
            let send = button(
                "send-list",
                label,
                vec![],
                None,
                Press::SendList(list.clone(), Box::new(front.clone()), style.into()),
            );
            Some(PickerClue {
                title: say("picker-stage-list"),
                detail,
                buttons: vec![send],
            })
        } else {
            None
        };
        if (clue.is_none()
            || clue
                .as_ref()
                .is_some_and(|c| c.buttons.iter().any(|b| b == "send-list")))
            && let Some(asked) = self.repeat_question()
        {
            let written = self.known.repeated(&asked);
            let place = clue.get_or_insert_with(|| PickerClue {
                title: say("picker-cited-heading"),
                detail: String::new(),
                buttons: vec![],
            });
            for (at, (label, draft)) in self.repeats.iter().enumerate() {
                let name = match written.and_then(|all| all.get(at)).and_then(Option::as_ref) {
                    Some(text) => format!("{text} · {label}"),
                    None => label.clone(),
                };
                place.buttons.push(button(
                    &format!("cited-{at}"),
                    name,
                    vec![],
                    None,
                    Press::Reopen(draft.clone()),
                ));
            }
        }
        let mut filters = vec![];
        let mut search_tools = vec![];
        let mut empty = screen.empty.clone().map(|title| PickerNothing {
            title,
            detail: None,
            buttons: vec![],
        });
        if let Some(rows) = self.known.rows_now(&self.person).filter(|_| !screen.searching) {
            for (i, (label, text)) in rows.filters.iter().enumerate() {
                let name = crate::catalogue::say(language, "picker-remove-filter", &[("filter", label)]);
                filters.push(PickerChip {
                    label: label.clone(),
                    button: button(&format!("filter-{i}"), name, vec![], None, Press::Scope(text.clone())),
                });
            }
            for (i, (label, text)) in rows.scopes.iter().enumerate() {
                search_tools.push(button(
                    &format!("scope-{i}"),
                    label.clone(),
                    vec![],
                    None,
                    Press::Scope(text.clone()),
                ));
            }
            if !rows.scopes.is_empty() {
                empty = None;
            } else if let Some(hidden) = &rows.hidden {
                empty = Some(PickerNothing {
                    title: hidden.title.clone(),
                    detail: Some(hidden.detail.clone()),
                    buttons: vec![button(
                        "lift-filter",
                        hidden.label.clone(),
                        vec![],
                        None,
                        Press::Scope(hidden.query.clone()),
                    )],
                });
            } else if let Some(record) = &rows.entry {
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
                        let grants = found.iter().any(|h| !h.grants.is_empty());
                        let mut notes = vec![];
                        if grants {
                            notes.push(say("picker-online-grants"));
                        }
                        if found.iter().any(|h| h.held.is_none()) {
                            notes.push(say("picker-online-save-to-stage"));
                        }
                        result.detail = Some(notes.join("\n"));
                        for (i, hit) in found.iter().enumerate() {
                            if self.unsaved_hit.as_ref().is_some_and(|r| r != &hit.record) {
                                continue;
                            }
                            let mut label = vec![hit.record["title"].as_str().unwrap_or_default().to_owned()];
                            label.extend(hit.grants.iter().map(|g| g.line(language)));
                            let press = if let Some(row) = &hit.held {
                                label.push(self.source.as_ref().map(|l| l.name.as_str()).map_or_else(
                                    || say("picker-online-held-unnamed"),
                                    |name| crate::catalogue::say(language, "picker-online-held", &[("library", name)]),
                                ));
                                if label[0] != row.title {
                                    label.push(row.title.clone());
                                }
                                if self.person.draft.items.iter().any(|i| i.kept.item == row.id) {
                                    notes.push(label.join(" · "));
                                    result.detail = Some(notes.join("\n"));
                                    continue;
                                }
                                label.push(say("picker-online-cite-existing"));
                                Press::Existing(hit.record.clone())
                            } else {
                                label.push(say(if hit.version {
                                    "picker-online-other-version"
                                } else {
                                    "picker-online-not-held"
                                }));
                                if hit.lookup.is_some() && self.person.draft.is_empty() && self.unsaved_hit.is_none() {
                                    result.buttons.push(button(
                                        &format!("use-hit-{i}"),
                                        label.join(" · "),
                                        vec![],
                                        None,
                                        Press::UseHit(hit.record.clone()),
                                    ));
                                    label = vec![
                                        say("picker-add-reference"),
                                        hit.record["title"].as_str().unwrap_or_default().to_owned(),
                                    ];
                                } else {
                                    label.insert(0, say("picker-add-reference"));
                                }
                                Press::Review(hit.record.clone())
                            };
                            result
                                .buttons
                                .push(button(&format!("review-{i}"), label.join(" · "), vec![], None, press));
                            if let Some(url) = &hit.pdf {
                                result.buttons.push(button(
                                    &format!("pdf-{i}"),
                                    say("picker-online-open-pdf"),
                                    vec![],
                                    None,
                                    Press::OpenPdf(url.clone()),
                                ));
                            }
                        }
                    }
                }
                empty = Some(result);
            } else if !self.person.field.is_empty() && (rows.picks.is_empty() || rows.near) {
                let name = self.source.as_ref().map(|l| l.name.as_str());
                let title = crate::catalogue::say(language, "picker-no-matches-for", &[("query", &screen.shown.words)]);
                if self.save_entry
                    && let Some((query, disclosure)) = &rows.disclosure
                {
                    let lookup = button(
                        "lookup",
                        disclosure.say(language, "picker-look-for", &[]),
                        vec![],
                        None,
                        Press::Lookup(query.clone(), disclosure.token()),
                    );
                    let detail = if rows.near {
                        disclosure.say(language, "picker-look-sends", &[])
                    } else if let Some(name) = name {
                        disclosure.say(language, "picker-no-matches-sends", &[("name", name)])
                    } else {
                        disclosure.say(language, "picker-online-sends", &[])
                    };
                    empty = Some(PickerNothing {
                        title,
                        detail: Some(detail),
                        buttons: vec![lookup],
                    });
                } else {
                    let detail = name
                        .map(|name| crate::catalogue::say(language, "picker-no-matches-in-library", &[("name", name)]));
                    empty = Some(PickerNothing {
                        title,
                        detail,
                        buttons: vec![],
                    });
                }
            }
        }
        if let Some(miss) = &mut empty
            && !screen.searching
            && let Some(link) = self.typed_link()
        {
            miss.buttons.push(button(
                "open-identifier",
                format!("{} · {link}", say("picker-open-identifier")),
                vec![],
                None,
                Press::OpenIdentifier(link),
            ));
        }
        if (self.can_use_library || pane)
            && self.person.field.is_empty()
            && screen.sections.is_empty()
            && self.person.draft.is_empty()
        {
            use ibis_core::contract::picker::PickerLibraryCondition::*;
            let named = |id: &str, name: &str| crate::catalogue::say(language, id, &[("name", name)]);
            let info = match self.source.as_ref() {
                None if !pane && status.is_empty() => Some((
                    say("picker-native-choose-to-search"),
                    None,
                    Some(("picker-choose-library-menu", Id::ChooseLibrary)),
                )),
                Some(lib) if lib.condition == Loading => Some((
                    named("picker-native-library-loading", &lib.name),
                    Some(say("picker-native-library-loading-hint")),
                    None,
                )),
                Some(lib) if lib.condition == Ready && self.references == Some(0) => Some((
                    named("library-empty-title", &lib.name),
                    Some(say("setup-empty-line")),
                    (!pane).then_some(("picker-add-reference", Id::AddReference)),
                )),
                _ => None,
            };
            if let Some((title, detail, action)) = info {
                empty = Some(PickerNothing {
                    title,
                    detail,
                    buttons: action
                        .map(|(label, id)| button("library-action", say(label), vec![], None, Press::Command(id)))
                        .into_iter()
                        .collect(),
                });
            }
        }
        if let Some(miss) = &mut empty
            && self.lookup.is_none()
            && self
                .known
                .rows_now(&self.person)
                .is_some_and(|r| r.entry.is_none() && (r.picks.is_empty() || r.near))
            && self.can_use_library
            && !self.person.field.is_empty()
            && !screen.searching
            && self.correction.is_none()
        {
            miss.buttons.push(button(
                "add-reference",
                say("picker-add-reference"),
                vec![],
                None,
                Press::Command(ibis_core::contract::picker::PickerActionId::AddReference),
            ));
        }
        if let Some((title, parts)) = &self.reading {
            let mut actions = vec![];
            let text = if let Some((target, file, at)) = &self.read_file {
                if *at > 0 {
                    actions.push(button(
                        "read-prev",
                        say("picker-reading-previous"),
                        vec![],
                        None,
                        Press::Part(at - 1),
                    ));
                }
                if at + 1 < parts.len() {
                    actions.push(button(
                        "read-next",
                        say("picker-reading-next"),
                        vec![],
                        None,
                        Press::Part(at + 1),
                    ));
                }
                if file.can_open {
                    actions.push(button(
                        "read-original",
                        say("picker-reading-open"),
                        vec![],
                        None,
                        Press::File(target.clone(), files::Action::Open(file.clone())),
                    ));
                }
                vec![
                    title.clone(),
                    say("picker-reading-text-only"),
                    crate::catalogue::say(
                        language,
                        "picker-reading-position",
                        &[("part", &(at + 1).to_string()), ("count", &parts.len().to_string())],
                    ),
                    parts.get(*at).cloned().unwrap_or_default(),
                ]
            } else {
                parts.clone()
            };
            actions.push(escape.clone());
            panel = Some(PickerPanel::Ask {
                title: if self.read_file.is_some() {
                    say("picker-reading-title")
                } else {
                    title.clone()
                },
                text,
                changes: None,
                sends: None,
                buttons: actions,
            });
        }
        if let Some((row, initial)) = &self.paper {
            let mut paper = initial.clone();
            let mut notes = vec![];
            if self.zotero && row.citation_key.is_none() {
                notes.push(crate::catalogue::say(
                    language,
                    "picker-key-add-in-zotero",
                    &[("title", &row.title)],
                ));
            }
            if let Some(asked) = self.sample_asked()
                && let Some(output) = crate::outputs::find(&asked.format).filter(|o| !o.exports_records)
            {
                notes.push(crate::catalogue::say(
                    language,
                    "picker-peek-heading",
                    &[("format", &crate::picker::output_name(&output, language))],
                ));
                paper.pending = self.known.sampling(&asked);
                if let Some(sample) = self.known.sample(&asked) {
                    if output.entries {
                        notes.push(say("picker-peek-numbered"));
                    } else {
                        paper.citation = sample.citation;
                    }
                    paper.entry = sample.entry;
                    if paper.entry.is_none() {
                        notes.push(say(
                            if matches!(output.output, ibis_core::contract::OutputSpec::Csl { .. }) {
                                "picker-peek-unavailable"
                            } else {
                                "picker-peek-no-entry"
                            },
                        ));
                    }
                } else if !paper.pending {
                    notes.push(say("picker-peek-unavailable"));
                }
            } else {
                notes.push(say("picker-peek-choose-format"));
            }
            paper.note = Some(notes.join("\n"));
            let mut actions = vec![];
            let copy = commands::command(Id::CopyKey);
            if row.citation_key.is_some()
                && let Some(press) = (copy.bind)(&commands::Context {
                    s: self,
                    screen: &screen,
                    id: copy.id,
                    ready: false,
                    row: None,
                    shelf: Some(row),
                    page: None,
                })
            {
                actions.push(button("peek-copy-key", say(copy.label), vec![], None, press));
            }
            panel = Some(PickerPanel::Paper {
                item: row.id.clone(),
                paper: Box::new(paper),
                buttons: actions,
                close: escape.clone(),
            });
        }
        if let Some((request, question)) = &self.enable
            && let Some(disclosure) = self.disclosure(request)
        {
            let enable = button(
                "enable-online",
                say("picker-online-enable-lookup"),
                vec![],
                None,
                Press::Enable(*question),
            );
            panel = Some(PickerPanel::Ask {
                title: say("settings-online-actions"),
                text: vec![say("picker-online-confirm-lookup")],
                sends: Some(disclosure),
                changes: None,
                buttons: vec![enable, escape.clone()],
            });
        }
        if let Some((url, question)) = &self.publish {
            let save = button(
                "publish-url",
                say("picker-online-save"),
                vec![],
                None,
                Press::Publish(url.clone(), *question),
            );
            panel = Some(PickerPanel::Ask {
                title: say("picker-online-save"),
                text: vec![crate::catalogue::say(
                    language,
                    "picker-online-publishes",
                    &[("url", url)],
                )],
                changes: None,
                sends: None,
                buttons: vec![save, escape.clone()],
            });
        }
        if let Some(Review { preview, file, .. }) = &self.review {
            let confirm = button(
                "confirm-save",
                say(if self.zotero && file.is_none() {
                    "picker-online-zotero"
                } else {
                    "picker-online-confirm-save"
                }),
                vec![],
                None,
                Press::Confirm(preview.changes.confirm.clone()),
            );
            let mut actions = vec![confirm];
            actions.push(button(
                "choose-bib",
                say("picker-online-choose-bibtex"),
                vec![],
                None,
                Press::ChooseBib(preview.changes.confirm.clone()),
            ));
            if file.is_none()
                && self.lookup.is_some()
                && self.person.draft.is_empty()
                && self.sent().is_none()
                && let Some(format) = self.current_style()
            {
                let copies =
                    front.plan(language, false, false).0.action == ibis_core::contract::picker::DeliveryAction::Copy;
                actions.push(button(
                    "save-cite",
                    say(if copies {
                        "picker-online-save-and-copy"
                    } else {
                        "picker-online-save-and-cite"
                    }),
                    vec![],
                    None,
                    Press::SaveAndCite(preview.changes.confirm.clone(), Box::new(front.clone()), format.into()),
                ));
            }
            actions.push(escape.clone());
            panel = Some(PickerPanel::Ask {
                title: say(if self.zotero && file.is_none() {
                    "picker-online-zotero"
                } else {
                    "picker-online-bibtex"
                }),
                text: std::iter::once(preview.contents.clone())
                    .chain(file.iter().map(|p| p.display().to_string()))
                    .chain(preview.attachment.clone())
                    .collect(),
                changes: Some(preview.changes.clone()),
                sends: None,
                buttons: actions,
            });
        }
        if let Some(first) = says.first_mut()
            && (self.removed.is_some()
                || first
                    .buttons
                    .iter()
                    .any(|id| id == "undo-library" || id == "undo-entry"))
        {
            first.close = Some(button(
                &format!("dismiss-notice-{}", first.id),
                say("picker-native-notice-dismiss"),
                vec![],
                None,
                Press::DismissNotice,
            ));
        }
        // Inline actions have a per-work accessible name and a compact visible label.
        for action in &mut buttons {
            if let Some((kind, _)) = action.id.split_once(':') {
                action.short = match kind {
                    "add-row" => Some(say("picker-details-add")),
                    "take-row" | "remove" => Some(say("picker-remove-reference")),
                    "show-paper" => {
                        let peek = commands::command(Id::Peek);
                        action.symbol = Some(peek.symbol.into());
                        Some(say(peek.label))
                    }
                    _ => action.short.take(),
                };
            }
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
            enter.description = if practice || self.choose.is_some() {
                None
            } else if arrives.live {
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
                prompt: self.practice_words.as_deref().map_or_else(
                    || say("picker-try-search"),
                    |words| crate::catalogue::say(language, "welcome-type", &[("value", words)]),
                ),
                typed: s.typing,
                set,
            },
            sections: screen.sections.clone(),
            marked: s.marked.and_then(|at| s.rows.iter().position(|r| *r == Some(at))),
            row_menus,
            count: screen.count_label.clone(),
            // A missing library blocks offers, but there is no search to wait for.
            searching: screen.searching
                && !no_source
                && (self.known.library.is_some()
                    || !status.iter().any(|s| {
                        matches!(
                            s.cause,
                            PickerProblemKind::LibraryMissing
                                | PickerProblemKind::LibraryUnreadable
                                | PickerProblemKind::LibraryRefreshFailed
                                | PickerProblemKind::NoLibrary
                                | PickerProblemKind::SettingsUnreadable
                        )
                    })),
            empty,
            hint: screen.hint.clone(),
            filters,
            clue,
            citation,
            format: self
                .held_style()
                .and_then(crate::outputs::find)
                .map(|f| crate::picker::output_name(&f, language))
                .unwrap_or_else(|| format.into()),
            format_button: None,
            search_tools,
            says,
            panel,
            buttons,
            shortcuts: vec![],
            main,
            footer,
            stays: self.stays,
            size: self.controls.picker_size,
            text_size: self.controls.text_size,
            library: self
                .source
                .as_ref()
                .map(|s| crate::picker::library_display_name(s.kind, &s.name)),
            tour_step: None,
            announcement: None,
        };
        if !practice && self.panel.is_none() && self.review.is_none() && self.paper.is_none() && self.reading.is_none()
        {
            self.commands(&screen, &mut scene, &mut bindings);
        }
        if self.enable.is_some()
            || self.publish.is_some()
            || self.paper.is_some()
            || self.reading.is_some()
            || self.review.is_some()
            || matches!(scene.panel, Some(PickerPanel::Details { .. }))
        {
            // A question has no default answer. Only a press on its own
            // button can allow a write or disclose the displayed text.
            scene.main = if matches!(scene.panel, Some(PickerPanel::Ask { .. })) {
                None
            } else {
                Some(escape.clone())
            };
            let allowed = |id: &str| {
                id == escape
                    || matches!(&scene.panel, Some(PickerPanel::Ask { buttons, .. } | PickerPanel::Paper { buttons, .. }) if buttons.iter().any(|b| b == id))
                    || id == "finish-details"
            };
            scene.buttons.retain(|button| allowed(&button.id));
            bindings.retain(|binding| allowed(&binding.0));
            scene.footer.clear();
            scene.row_menus.clear();
        }
        if !front.pane && front.editor.is_none() {
            self.shortcuts(
                &mut scene,
                &bindings,
                ready.is_some_and(|a| a.action == ibis_core::contract::picker::DeliveryAction::Paste),
            );
        }
        // Only the demo records tour progress. Citation steps require an actual insertion.
        if self.shown_format.as_ref() != Some(&scene.format) {
            if self.shown_format.replace(scene.format.clone()).is_some() {
                scene.tour_step = Some("format".into());
            }
        } else {
            scene.tour_step = match (&scene.panel, &self.menu) {
                (Some(PickerPanel::Menu { .. }), Some(Menu::Commands(..))) => Some("commands".into()),
                (Some(PickerPanel::Paper { .. }), _) => Some("peek".into()),
                _ => None,
            };
        }
        let before = self.screens.iter().rev().nth(1);
        let changed = before.is_none_or(|old| old.words != s.words || old.rows != s.rows || old.panel != s.panel);
        let moved = before.is_some_and(|old| old.marked != s.marked);
        let first = scene.says.first();
        let notice = first
            .filter(|n| Some(n.id) != self.spoken_notice)
            .map(|n| n.text.clone());
        self.spoken_notice = first.map(|n| n.id);
        let mut spoken = std::mem::take(&mut self.feedback);
        if let Some(old) = before.filter(|old| old.spent == s.spent) {
            for cite in &screen.citation {
                if let Token::Added(id) = &cite.token
                    && !old.added.contains(id)
                {
                    spoken.push(format!("{}, {}", cite.row.title, say("picker-native-cited")));
                }
            }
        }
        if changed || moved || notice.is_some() || !spoken.is_empty() {
            let results = (!scene.searching && scene.panel.is_none() && (changed || moved)).then(|| {
                ibis_core::contract::picker::PickerResultAnnouncement {
                    count: if changed {
                        let mut count = scene.count.clone().or_else(|| screen.empty.clone());
                        let passages = s.picks.iter().filter(|p| p.passage.is_some()).count();
                        if passages > 0
                            && before.is_some_and(|old| {
                                old.typing == s.typing && old.picks.iter().all(|p| p.passage.is_none())
                            })
                            && let Some(line) = crate::catalogue::count_in(language, "search-similar-arrived", passages)
                        {
                            count = Some(count.map_or_else(|| line.clone(), |n| format!("{n}. {line}")));
                        }
                        count
                    } else {
                        None
                    },
                    selection: s.marked.map(|i| {
                        let row = &s.picks[i].row;
                        let mut parts = vec![row.title.as_str()];
                        parts.extend(row.authors.first().or(row.first_author.as_ref()).map(String::as_str));
                        parts.extend(row.year.as_deref());
                        if s.picks.iter().any(|p| {
                            p.row.id != row.id
                                && p.row.title == row.title
                                && p.row.authors.first() == row.authors.first()
                                && p.row.year == row.year
                        }) {
                            parts.extend(row.citation_key.as_deref());
                        }
                        if let Some(sentence) = &row.sentence {
                            parts.push(&sentence.place);
                        }
                        parts.join(", ")
                    }),
                    keep_count: !changed,
                    delay_ms: if changed { 250 } else { 0 },
                }
            });
            scene.announcement = Some(ibis_core::contract::picker::PickerAnnouncement {
                citation: spoken,
                notice,
                hint: None,
                results,
            });
        }
        if let Some(shown) = self.screens.back_mut() {
            // A shortcut on a dimmed button says why, just like its tooltip.
            for button in &scene.buttons {
                if let Some(why) = &button.off {
                    bindings.push(Binding(button.id.clone(), None, Press::Explain(why.clone())));
                }
            }
            shown.bindings = bindings;
        }
        scene
    }
}
