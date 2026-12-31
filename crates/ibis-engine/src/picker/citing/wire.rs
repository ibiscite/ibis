//! The places a press can name, saved alongside the offer, never looked up
//! in a newer drawing.
use super::*;
use ibis_core::contract::picker::PickerActionId as Id;
use ibis_core::contract::{
    picker::{KeyModifier, PickerKeyChord, PickerProblemKind},
    picking::*,
};

#[derive(Clone, PartialEq)]
pub(super) struct Binding(pub(super) String, pub(super) Option<PickerSpot>, pub(super) Press);

pub(in crate::picker) fn button(id: &str, label: String) -> PickerButton {
    PickerButton {
        id: id.into(),
        label,
        short: None,
        symbol: None,
        description: None,
        keys: vec![],
        checked: None,
        off: None,
        repeats: false,
    }
}

#[derive(Default)]
struct Buttons {
    language: Language,
    buttons: Vec<PickerButton>,
    bindings: Vec<Binding>,
}

impl Buttons {
    fn add(&mut self, id: &str, label: String, press: Press) -> String {
        self.at(id, label, None, press)
    }
    fn dismiss(&mut self) -> String {
        self.add(
            "dismiss-clue",
            crate::catalogue::say(self.language, "picker-dismiss", &[]),
            Press::DismissClue,
        )
    }
    fn named(&mut self, id: String, title: &str, on: Option<PickerSpot>, press: Press) -> String {
        // The Mac draws its own picture for each of these.
        use ibis_core::destination::System;
        let (add, remove) = match crate::SYSTEM {
            System::Windows => (Some(commands::command(Id::Toggle).symbol), Some("\u{E738}")),
            System::Linux => (Some(commands::command(Id::Toggle).symbol), Some("list-remove-symbolic")),
            _ => (None, None),
        };
        let (name, short, symbol) = match &press {
            Press::AddRow(_) => ("picker-add-named", "key-add-to-citation", add),
            Press::Remove(_) => {
                let row = matches!(on, Some(PickerSpot::Row { .. }));
                ("picker-remove-named", "picker-remove-reference", remove.filter(|_| row))
            }
            _ => {
                let peek = commands::command(Id::Peek);
                ("picker-peek-named", peek.label, Some(peek.symbol))
            }
        };
        let label = crate::catalogue::say(self.language, name, &[("name", title)]);
        self.buttons.push(PickerButton {
            short: Some(crate::catalogue::say(self.language, short, &[])),
            symbol: symbol.map(str::to_owned),
            ..button(&id, label)
        });
        self.bindings.push(Binding(id.clone(), on, press));
        id
    }
    fn at(&mut self, id: &str, label: String, on: Option<PickerSpot>, press: Press) -> String {
        self.bind(id, label, vec![], on, press)
    }
    fn bind(
        &mut self,
        id: &str,
        label: String,
        keys: Vec<PickerKeyChord>,
        on: Option<PickerSpot>,
        press: Press,
    ) -> String {
        if !self.buttons.iter().any(|b| b.id == id) {
            self.buttons.push(PickerButton {
                keys,
                ..button(id, label)
            });
        }
        self.bindings.push(Binding(id.into(), on, press));
        id.into()
    }
}

pub(in crate::picker) fn notice(kind: PickerSayKind, id: u64, text: String, buttons: Vec<String>) -> PickerSay {
    PickerSay {
        id,
        text,
        buttons,
        kind,
        outside: None,
        close: None,
    }
}

fn key(key: &str, modifiers: Vec<KeyModifier>) -> Vec<PickerKeyChord> {
    vec![PickerKeyChord {
        key: key.into(),
        modifiers,
    }]
}

fn reference_id(item: &ItemRef, occurrence: u64) -> String {
    format!("{occurrence}-{}-{}", item.library.as_str(), item.key)
}

impl Screen {
    fn arrival(&self) -> Option<&delivery::Arrives> {
        self.shown.offer.as_ref()?.arrives.as_ref()
    }

    fn command<'a>(
        &'a self,
        s: &'a Session,
        id: ibis_core::contract::picker::PickerActionId,
        row: Option<usize>,
        shelf: Option<&'a ibis_core::contract::picker::PickerRow>,
    ) -> commands::Context<'a> {
        commands::Context {
            s,
            screen: self,
            id,
            row,
            shelf,
            page: None,
            ready: self.arrival().is_some(),
        }
    }
}

impl Session {
    fn drag_source(&self, scene: u64) -> Option<&Shown> {
        let shown = self.screens.back()?;
        if shown.number != scene
            || self.known.front.pane
            || self.correction.is_some()
            || self.refused.is_some()
            || !self.unobstructed()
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
            && self.unobstructed()
            && self.held.is_none()
            && self.sent().is_none()
            && self.person.field.is_empty()
    }

    pub(in crate::picker) fn resolve(&self, number: u64, touch: PickerTouch) -> Press {
        // A change to the destination or composition can stop delivery even
        // after the old screen has expired. It names no action on that screen.
        if matches!(
            touch,
            PickerTouch::Leave {}
                | PickerTouch::Composing {}
                | PickerTouch::Front { .. }
                | PickerTouch::DocumentStyle { .. }
                | PickerTouch::Cursor { .. }
                | PickerTouch::CitationHere { .. }
        ) {
            return Press::Cancel;
        }
        let Some(s) = self.screens.iter().find(|s| s.number == number) else {
            return Press::Rejected;
        };
        let chooses = matches!(&touch, PickerTouch::Button { id, .. } if id != "escape")
            || matches!(touch, PickerTouch::Mark { .. });
        // A late press must not act on the shelf behind an editor or switch a different editor.
        if s.panel != self.panel || chooses && s.filter.as_deref() != self.menu.as_ref().map(Menu::filter) {
            return Press::Rejected;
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
            } if !self.embedded()
                && path.len() <= 4096
                && path.to_ascii_lowercase().ends_with(".pdf")
                && std::path::Path::new(&path).is_absolute() =>
            {
                Press::Fact(known::Fact::Pdf(path))
            }
            PickerTouch::Browser { url } if url.len() <= 2048 => Press::Fact(known::Fact::Browser(url)),
            PickerTouch::Page { page } => Press::Fact(known::Fact::Page(page)),
            PickerTouch::Button { id, on } => {
                let Some(binding) = s.bindings.iter().find(|b| b.0 == id && b.1 == on) else {
                    return Press::Rejected;
                };
                let current = matches!(
                    binding.2,
                    Press::File(..)
                        | Press::Part(_)
                        | Press::ScreenFix(_)
                        | Press::One(_)
                        | Press::Confirm(_)
                        | Press::SaveAndCite(..)
                        | Press::Recover(Recovery::Addition(_))
                ) || matches!(self.menu, Some(Menu::Files(..)))
                    || self.reading.is_some()
                    || id.starts_with("undo-remove-")
                    || id.starts_with("dismiss-notice-");
                if current
                    && !self
                        .screens
                        .back()
                        .is_some_and(|latest| latest.bindings.contains(binding))
                {
                    return Press::Rejected;
                }
                binding.2.clone()
            }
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
                .unwrap_or(Press::Rejected),
            PickerTouch::Backspace {} if s.panel.is_none() => Press::Backspace,
            PickerTouch::Reorder { reference, steps } if self.unobstructed() => match s.tokens.get(reference) {
                Some(Token::Added(id)) => Press::Reorder(*id, steps),
                _ => Press::Rejected,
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
                _ => Press::Rejected,
            },
            _ => Press::Rejected,
        }
    }

    fn messages(
        &self,
        screen: &Screen,
        controls: &mut Buttons,
        format: &str,
        status: &[ibis_core::contract::picker::PickerStatus],
        no_source: bool,
    ) -> Vec<PickerSay> {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let s = &screen.shown;
        let mut says = Vec::new();
        let mut message = |text: String, buttons: Vec<String>| {
            let mut line = notice(PickerSayKind::Problem, notice_id(&text), text, buttons);
            if [
                "claim-word-unknown",
                "picker-delivery-no-answer",
                "picker-delivery-stopped",
                "picker-delivery-sent-copy-failed",
                "picker-delivery-write-failed",
            ]
            .into_iter()
            .any(|id| line.text == say(id))
            {
                line.outside = Some(line.text.clone());
            }
            says.push(line);
        };
        if let Some(words) = self.excerpt.as_ref().and_then(|e| e.before()) {
            message(words, vec![]);
        }
        if let Some(reason) = self.refused {
            let mut actions = vec![];
            if reason == crate::picker::correction::NEEDS_AUTOMATION {
                let allow = Press::Permission(PickerPermission::Automation);
                actions.push(controls.add("allow-word", say("picker-allow-word"), allow));
            }
            message(say(reason), actions);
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
                    controls.add(label, say(label), Press::ScreenFix(fix))
                })
                .collect();
            message(say(text), actions);
        }
        if let Some(text) = &self.notice {
            message(text.clone(), vec![]);
        }
        if self.unknown().is_some() {
            let mut choices = vec![controls.add("arrived", say("picker-already-there"), Press::Again(false))];
            if let Delivery::Unknown(sent) = &self.delivery
                && !sent.offer.front.editor
                && sent.matches(s)
            {
                choices.push(controls.add("again", say("picker-try-again"), Press::Again(true)));
            }
            message(say("picker-delivery-no-answer"), choices);
        }
        let unobstructed = self.unobstructed();
        if unobstructed && let Some(token) = self.library_undo {
            message(
                say("settings-library-switched"),
                vec![controls.add(
                    "undo-library",
                    say("picker-undo"),
                    Press::Recover(Recovery::Library(token)),
                )],
            );
        }
        if unobstructed && self.unsaved {
            message(
                say("picker-draft-unsaved"),
                vec![controls.add("retry-save", say("picker-try-again"), Press::RetrySave)],
            );
        }
        let pane = self.known.front.pane;
        if no_source {
            message(
                say("word-pane-no-library"),
                vec![commands::command(Id::Reload).button_id()],
            );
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
                message(guidance, vec![commands::command(Id::Reload).button_id()]);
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
                    vec![controls.add("save-keys", say("picker-save-citation-keys"), Press::SaveKeys(token))],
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
                        ReloadLibrary => Press::Command(Id::Reload),
                        OpenZotero => Press::Command(Id::OpenSource),
                        LocateLibrary => Press::Command(Id::LocateLibrary),
                        ChooseLibrary => Press::Command(Id::ChooseLibrary),
                        ChooseFormat if !self.fixed_style => Press::Formats(String::new()),
                        EditLocator | EditCitation => Press::OpenDetails(s.target.clone()?),
                        ClearSearch => Press::ClearSearch,
                        _ => return None,
                    };
                    Some(controls.add(&format!("fix-{}", fix.label_id()), say(fix.label_id()), press))
                });
                let mut actions: Vec<_> = action.into_iter().collect();
                if self.desktop() {
                    let repair = match status.cause {
                        SettingsUnreadable => Some(("app-tray-settings", Id::Settings)),
                        LibraryMissing => Some(("picker-native-settings-replace-library", Id::ChooseLibrary)),
                        _ if status.fix == Some(OpenZotero) => Some((ReloadLibrary.label_id(), Id::Reload)),
                        _ => None,
                    };
                    if let Some((label, id)) = repair {
                        actions.push(controls.add(&format!("repair-{id:?}"), say(label), Press::Command(id)));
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
                    controls.add(
                        &format!("project-{i}"),
                        a.label.clone(),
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
        let reading = &screen.reading;
        if reading.conflict {
            message(say("picker-reference-has-page"), vec![]);
        } else if let Some(details) = &reading.first {
            let mut parts = Vec::new();
            if let Some(prefix) = &details.prefix {
                parts.push(crate::catalogue::say(
                    language,
                    "picker-native-read-prefix",
                    &[("text", prefix)],
                ));
            }
            if let Some(locator) = &details.locator {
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
                says.push(notice(PickerSayKind::Offer, s.typing, parts.join(", "), vec![]));
            }
        }
        if self.proposals > 0
            && self.unobstructed()
            && let Some(text) = crate::catalogue::count_in(language, "ai-add-to-confirm", self.proposals)
        {
            let review = controls.add(
                "review-proposals",
                say("picker-native-review-additions"),
                Press::Command(Id::ReviewAiAdditions),
            );
            says.push(notice(PickerSayKind::Offer, self.proposals as u64, text, vec![review]));
        }
        if let Some((id, text)) = &self.removed {
            let undo = controls.add(&format!("undo-remove-{id}"), say("picker-undo"), Press::Undo);
            says.insert(0, notice(PickerSayKind::Done, *id, text.clone(), vec![undo]));
        }
        if self.reviews_output()
            && let Some((id, kind, text)) = &self.output
        {
            use ibis_core::contract::picker::{PickerOutputDecision, PickerOutputKind};
            let label = say(match kind {
                PickerOutputKind::Insert => "picker-assistant-insert",
                PickerOutputKind::Export => "picker-assistant-export",
            });
            let review = controls.add(
                "assistant-review",
                label,
                Press::Recover(Recovery::Assistant(id.clone(), PickerOutputDecision::Review)),
            );
            let reject = controls.add(
                "assistant-reject",
                say("picker-dismiss"),
                Press::Recover(Recovery::Assistant(id.clone(), PickerOutputDecision::Reject)),
            );
            let mut offer = notice(PickerSayKind::Offer, notice_id(id.as_str()), text.clone(), vec![review]);
            offer.close = Some(reject);
            says.push(offer);
        }
        if let Some(text) = &self.confirmation {
            let mut actions = Vec::new();
            if let Some(token) = &self.entry_undo {
                actions.push(controls.add(
                    "undo-entry",
                    say("picker-online-undo"),
                    Press::Recover(Recovery::Addition(token.clone())),
                ));
            }
            if self.copied
                && self.person.draft.is_empty()
                && self.person.field.is_empty()
                && let Some(last) = &self.last
            {
                actions.push(controls.add("restore-copy", say("picker-reopen-last"), Press::Reopen(last.clone())));
            }
            if !pane && self.receipt_fix == Some(ibis_core::contract::picker::PickerFix::AllowPaste) {
                actions.push(controls.add(
                    "allow-paste",
                    say("picker-allow-paste"),
                    Press::Permission(PickerPermission::Paste),
                ));
            }
            says.push(notice(PickerSayKind::Done, self.known.spent, text.clone(), actions));
        }
        if says.is_empty() && self.known.front.editor {
            let text = crate::catalogue::say(language, "picker-editor-waiting", &[("format", format)]);
            says.push(notice(PickerSayKind::Problem, notice_id(&text), text, vec![]));
        }
        says
    }

    fn row_actions(&self, screen: &Screen, controls: &mut Buttons, double_click: bool) -> Vec<PickerRowMenuPlace> {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let s = &screen.shown;
        let ready = screen.arrival();
        let mut row_menus = Vec::new();
        let numbered = commands::command(Id::DeliverByNumber);
        let mut numbers = ready.map(|_| self.controls.chords(numbered.id));
        for (row, place) in s.rows.iter().enumerate() {
            let Some(at) = *place else { continue };
            let on = Some(PickerSpot::Row { row });
            let item = &s.picks[at].row.id;
            let context = |id| screen.command(self, id, Some(at), None);
            // Share the keys once, but bind each spot even when double click is disabled.
            let activate = numbered
                .existing
                .zip((numbered.bind)(&context(numbered.id)))
                .map(|(control, press)| {
                    controls.bind(
                        control,
                        say(numbered.label),
                        numbers.take().unwrap_or_default(),
                        on,
                        press,
                    )
                })
                .filter(|_| double_click);
            let paper = &s.picks[at].row;
            let (action, press) = match screen
                .citation
                .iter()
                .find(|c| c.row.id == *item && c.occurrence().is_some())
            {
                Some(cite) => ("take-row", Press::Remove(cite.token.clone())),
                None => ("add-row", Press::AddRow(at)),
            };
            let toggle = controls.named(format!("{action}:{row}"), &paper.title, on, press);
            let mut groups = vec![];
            let mut inline = vec![toggle.clone()];
            let mut drag_file = None;
            if self.desktop() && !screen.searching {
                let actions = commands::ALL
                    .iter()
                    .filter_map(|&id| {
                        let spec = commands::command(id);
                        let key = spec.row?;
                        let press = (spec.bind)(&context(id))?;
                        if id == Id::Peek {
                            inline.push(controls.named(format!("show-paper:{row}"), &paper.title, on, press.clone()));
                        }
                        if id == Id::RevealPdf && self.correction.is_none() {
                            drag_file = Some(say("picker-row-drag-file"));
                        }
                        Some(controls.at(key, say(spec.label), on, press))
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
        row_menus
    }

    fn citation_line(
        &self,
        screen: &Screen,
        controls: &mut Buttons,
        escape: &str,
    ) -> (Option<PickerCitationLine>, Option<PickerPanel>) {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let s = &screen.shown;
        let mut panel = None;
        let ready = screen.arrival();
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
            controls.at(
                "focus-reference",
                cite.row.title.clone(),
                on,
                Press::Focus(cite.token.clone()),
            );
            let mut actions = vec![
                controls.at(
                    "details",
                    say("picker-details"),
                    on,
                    Press::OpenDetails(cite.token.clone()),
                ),
                controls.named(
                    format!("remove:{reference}"),
                    &cite.row.title,
                    on,
                    Press::Remove(cite.token.clone()),
                ),
            ];
            let mut problem = None;
            let mut locator_kind = crate::picker::details::locator_kind(&cite.row, &cite.details);
            if self.panel.as_ref() == Some(&cite.token) {
                let finish = controls.bind(
                    "finish-details",
                    say("key-add-to-citation"),
                    self.controls.chords(Id::Toggle),
                    None,
                    Press::FinishDetails(cite.token.clone()),
                );
                locator_kind = self.kind.unwrap_or(locator_kind);
                panel = Some(PickerPanel::Details {
                    reference,
                    forms: self
                        .current_style()
                        .and_then(crate::outputs::find)
                        .map(|f| f.forms.clone())
                        .unwrap_or_default(),
                    locators: ibis_core::contract::LocatorTerm::ALL
                        .into_iter()
                        .map(|term| ibis_core::contract::picker::PickerLocator {
                            term,
                            name: say(&crate::catalogue::id("locator", term)),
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
                        escape.to_owned()
                    },
                });
            }
            if let Some(id) = cite.occurrence() {
                if let Some(label) = &replace {
                    actions.push(controls.at("replace", label.clone(), on, Press::Replace(id)));
                }
                if ready.is_some() && !self.known.front.pane && self.correction.is_none() {
                    actions.push(controls.at("repeat", say("picker-native-repeat-reference"), on, Press::Repeat(id)));
                }
                match self.known.standing_of(id) {
                    Some(Standing::Changed(row)) => {
                        problem = Some(crate::catalogue::say(
                            language,
                            "picker-record-replaced",
                            &[("title", &row.title)],
                        ));
                        actions.push(controls.at(
                            "accept",
                            say("picker-accept-record"),
                            on,
                            Press::AcceptRecord(id, row.cite.clone()),
                        ));
                    }
                    Some(Standing::Missing) => {
                        problem = crate::catalogue::count_in(language, "picker-citation-missing", 1)
                    }
                    Some(Standing::DocumentOnly(_)) => problem = Some(say("picker-only-in-document")),
                    _ => (),
                }
            }
            let mut menu = vec![PickerButtonGroup {
                label: None,
                buttons: actions,
            }];
            if self.desktop() && self.panel.is_none() && !screen.searching && problem.is_none() {
                let actions: Vec<_> = commands::ALL
                    .iter()
                    .filter_map(|&id| {
                        let spec = commands::command(id);
                        let key = spec.row?;
                        let cx = screen.command(self, id, None, Some(&cite.row));
                        let press = (spec.bind)(&cx)?;
                        if !matches!(press, Press::File(..) | Press::One(_)) {
                            return None;
                        }
                        Some(controls.at(key, say(spec.label), on, press))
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
                label: cite.row.title.clone(),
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
            let remove = controls.named(
                format!("remove:{reference}"),
                &item.kept.work.title,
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
                .and_then(|_| self.known.citation_now()?.add_page.clone())
                .filter(|_| self.panel.is_none());
            if let Some(page) = &add_page
                && let Some(token) = s.target.as_ref()
            {
                controls.add(&page.button, page.label.clone(), Press::OpenDetails(token.clone()));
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
        (citation, panel)
    }

    fn clue(&self, screen: &Screen, controls: &mut Buttons) -> Option<PickerClue> {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let front = &self.known.front;
        let hint = self.fact.as_ref().and_then(|fact| self.known.hint(fact, language));
        let mut clue = if let Some(words) = self.practice_words.as_deref() {
            let key = say(if crate::SYSTEM == ibis_core::destination::System::Macos {
                "picker-native-return"
            } else {
                "picker-native-enter"
            });
            let (title, detail) = if screen.arrival().is_some() {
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
                buttons: vec![controls.add("own-library", say("picker-use-own-library"), Press::UseOwnLibrary)],
            })
        } else if let Some(doc) = self.suggested_document() {
            let check = controls.add(
                "document-library",
                say(if doc.file().is_some() {
                    "picker-manuscript-use"
                } else {
                    "preview-open"
                }),
                Press::Inspect(doc.clone()),
            );
            let hide = controls.dismiss();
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
                say("key-add-to-citation")
            };
            Some(PickerClue {
                title,
                detail,
                buttons: vec![
                    controls.add("cite-selection", label, Press::StageSelection(rows.clone())),
                    controls.dismiss(),
                ],
            })
        } else if let Some(known::Hint::Identifier(link)) = hint {
            Some(PickerClue {
                title: say("picker-open-identifier"),
                detail: link.clone(),
                buttons: vec![
                    controls.add(
                        "open-copied",
                        say("picker-open-identifier"),
                        Press::OpenIdentifier(link.clone()),
                    ),
                    controls.dismiss(),
                ],
            })
        } else if let Some(known::Hint::NewPdf(pdf)) = hint {
            let mut actions = vec![];
            if self.save_entry {
                if let Some((_, sends)) = &pdf.sends {
                    actions.push(controls.add("lookup-pdf", sends.clone(), Press::CheckPdf(Box::new(pdf.clone()))));
                }
                actions.push(controls.add("review-pdf", say("picker-add-reference"), Press::ReviewPdf(pdf.clone())));
            }
            actions.push(controls.dismiss());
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
                actions.push(controls.add("open-report", say("picker-row-open-link"), Press::Link(url.clone())));
            }
            actions.push(controls.add(
                "copy-report",
                say("picker-online-copy"),
                Press::CopyReport(text.clone()),
            ));
            actions.push(controls.dismiss());
            Some(PickerClue {
                title: text.clone(),
                detail: link.clone().unwrap_or_default(),
                buttons: actions,
            })
        } else if let Some(known::Hint::Message(text)) = hint {
            Some(PickerClue {
                title: text.clone(),
                detail: String::new(),
                buttons: vec![controls.dismiss()],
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
                | known::Fact::Browser(_) => (say("key-add-to-citation"), String::new()),
            };
            let add = controls.add(
                "use-page",
                label,
                Press::Stage(fact.clone(), row.id.clone(), row.cite.clone()),
            );
            let hide = controls.dismiss();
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
                buttons: vec![controls.dismiss()],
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
                buttons: vec![controls.add("open-flag", label.clone(), Press::Link(url.clone()))],
            })
        } else if let Some(text) = &self.selection {
            let search = controls.add("use-selection", say("picker-keys-search"), Press::Search(text.clone()));
            let hide = controls.dismiss();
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
            let send = controls.add(
                "send-list",
                label,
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
                place
                    .buttons
                    .push(controls.add(&format!("cited-{at}"), name, Press::Reopen(draft.clone())));
            }
        }
        clue
    }

    fn search_tools(
        &self,
        screen: &Screen,
        controls: &mut Buttons,
        has_status: bool,
    ) -> (Option<PickerNothing>, Vec<PickerChip>, Vec<String>) {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let pane = self.known.front.pane;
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
                    button: controls.add(&format!("filter-{i}"), name, Press::Scope(text.clone())),
                });
            }
            for (i, (label, text)) in rows.scopes.iter().enumerate() {
                search_tools.push(controls.add(&format!("scope-{i}"), label.clone(), Press::Scope(text.clone())));
            }
            if !rows.scopes.is_empty() {
                empty = None;
            } else if let Some(hidden) = &rows.hidden {
                empty = Some(PickerNothing {
                    title: hidden.title.clone(),
                    detail: Some(hidden.detail.clone()),
                    buttons: vec![controls.add(
                        "lift-filter",
                        hidden.label.clone(),
                        Press::Scope(hidden.query.clone()),
                    )],
                });
            } else if let Some(record) = &rows.entry {
                let save = controls.add(
                    "save-entry",
                    say(if self.zotero {
                        "picker-online-zotero"
                    } else {
                        "picker-online-confirm-save"
                    }),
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
                    Some(Err(error)) => {
                        result.detail = Some(error.clone());
                        let again = Press::Lookup(query.0.clone(), query.1.clone());
                        result
                            .buttons
                            .push(controls.add("lookup", say("picker-try-again"), again));
                    }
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
                                    result.buttons.push(controls.add(
                                        &format!("use-hit-{i}"),
                                        label.join(" · "),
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
                                .push(controls.add(&format!("review-{i}"), label.join(" · "), press));
                            if let Some(url) = &hit.pdf {
                                result.buttons.push(controls.add(
                                    &format!("pdf-{i}"),
                                    say("picker-online-open-pdf"),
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
                    let lookup = controls.add(
                        "lookup",
                        disclosure.say(language, "picker-look-for", &[]),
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
            miss.buttons.push(controls.add(
                "open-identifier",
                format!("{} · {link}", say("picker-open-identifier")),
                Press::OpenIdentifier(link),
            ));
        }
        let adds = commands::command(Id::AddReference).installed();
        if (self.desktop() || pane)
            // Without a library there is nothing to search, whatever is typed.
            && (self.person.field.is_empty() || self.source.is_none())
            && screen.sections.is_empty()
            && self.person.draft.is_empty()
        {
            use ibis_core::contract::picker::PickerLibraryCondition::*;
            let named = |id: &str, name: &str| crate::catalogue::say(language, id, &[("name", name)]);
            let info = match self.source.as_ref() {
                None if !pane && !has_status => Some((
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
                    (!pane && adds).then_some(("picker-add-reference", Id::AddReference)),
                )),
                _ => None,
            };
            if let Some((title, detail, action)) = info {
                empty = Some(PickerNothing {
                    title,
                    detail,
                    buttons: action
                        .map(|(label, id)| controls.add("library-action", say(label), Press::Command(id)))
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
            && self.desktop()
            && !self.person.field.is_empty()
            && !screen.searching
            && self.correction.is_none()
            && adds
        {
            miss.buttons.push(controls.add(
                "add-reference",
                say("picker-add-reference"),
                Press::Command(Id::AddReference),
            ));
        }
        (empty, filters, search_tools)
    }

    pub(in crate::picker) fn paper_summary(
        row: &crate::picker::PickerRow,
        origin: Option<String>,
    ) -> crate::picker::PickerPeek {
        // The byline usually names the year and the journal already.
        let new = |text: &String| !row.full_byline.contains(text.as_str());
        crate::picker::PickerPeek {
            heading: row.title.clone(),
            publication: [
                Some(row.full_byline.clone()),
                row.year.clone().filter(new),
                row.journal.clone().filter(new),
                row.about.clone().filter(|about| *about != row.title),
                origin.or(row.citation_key.clone().filter(new)),
            ]
            .into_iter()
            .flatten()
            .filter(|line| !line.is_empty())
            .collect(),
            pending: false,
            sentence: row.sentence.clone(),
            citation: None,
            entry: None,
            note: None,
            file_uri: None,
            history: None,
        }
    }

    fn peek(&self, screen: &Screen, controls: &mut Buttons, escape: &str) -> Option<PickerPeekPanel> {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let (row, mut paper, close) = if let Some((row, initial)) = &self.paper {
            (row, initial.clone(), escape.to_owned())
        } else {
            let row = self.alongside_row()?;
            let close = controls.add("close-peek", say("onboarding-card-close"), Press::HidePeek);
            (row, Self::paper_summary(row, None), close)
        };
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
                ready: false,
                ..screen.command(self, copy.id, None, Some(row))
            })
        {
            actions.push(controls.add("peek-copy-key", say(copy.label), press));
        }
        Some(PickerPeekPanel {
            item: row.id.clone(),
            paper: Box::new(paper),
            buttons: actions,
            close,
        })
    }

    fn review_panel(
        &self,
        controls: &mut Buttons,
        escape: &str,
        mut panel: Option<PickerPanel>,
    ) -> Option<PickerPanel> {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let front = &self.known.front;
        if let Some((title, parts)) = &self.reading {
            let mut actions = vec![];
            let text = if let Some((target, file, at)) = &self.read_file {
                if *at > 0 {
                    actions.push(controls.add("read-prev", say("picker-reading-previous"), Press::Part(at - 1)));
                }
                if at + 1 < parts.len() {
                    actions.push(controls.add("read-next", say("picker-reading-next"), Press::Part(at + 1)));
                }
                if file.can_open {
                    actions.push(controls.add(
                        "read-original",
                        say("picker-reading-open"),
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
            actions.push(escape.to_owned());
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
        if let Some((request, question)) = &self.enable
            && let Some(disclosure) = self.disclosure(request)
        {
            let enable = controls.add(
                "enable-online",
                say("picker-online-enable-lookup"),
                Press::Enable(*question),
            );
            panel = Some(PickerPanel::Ask {
                title: say("settings-online-actions"),
                text: vec![say("picker-online-confirm-lookup")],
                sends: Some(disclosure),
                changes: None,
                buttons: vec![enable, escape.to_owned()],
            });
        }
        if let Some((url, question)) = &self.publish {
            let save = controls.add(
                "publish-url",
                say("picker-online-save"),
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
                buttons: vec![save, escape.to_owned()],
            });
        }
        if let Some(Review { preview, file, .. }) = &self.review {
            let confirm = controls.add(
                "confirm-save",
                say(if self.zotero && file.is_none() {
                    "picker-online-zotero"
                } else {
                    "picker-online-confirm-save"
                }),
                Press::Confirm(preview.changes.confirm.clone()),
            );
            let mut actions = vec![confirm];
            actions.push(controls.add(
                "choose-bib",
                say("picker-online-choose-bibtex"),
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
                actions.push(controls.add(
                    "save-cite",
                    say(if copies {
                        "picker-online-save-and-copy"
                    } else {
                        "picker-online-save-and-cite"
                    }),
                    Press::SaveAndCite(preview.changes.confirm.clone(), Box::new(front.clone()), format.into()),
                ));
            }
            actions.push(escape.to_owned());
            panel = Some(PickerPanel::Ask {
                title: say(if self.zotero && file.is_none() {
                    "picker-online-zotero"
                } else {
                    "picker-online-bibtex"
                }),
                text: std::iter::once(few_names(&preview.contents, language))
                    .chain(file.iter().map(|p| p.display().to_string()))
                    .chain(preview.attachment.clone())
                    .collect(),
                changes: Some(ibis_core::contract::change::ChangeSet {
                    diff: few_names(&preview.changes.diff, language),
                    ..preview.changes.clone()
                }),
                sends: None,
                buttons: actions,
            });
        }
        panel
    }

    fn announce(&mut self, screen: &Screen, scene: &mut PickerScene) {
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let s = &screen.shown;
        let before = self.screens.back();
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
    }

    pub(in crate::picker) fn scene(
        &mut self,
        set: Option<PickerSetText>,
        double_click: bool,
        format: &str,
        status: &[ibis_core::contract::picker::PickerStatus],
    ) -> PickerScene {
        let screen = self.view();
        let s = &screen.shown;
        let language = self.language;
        let say = |id: &str| crate::catalogue::say(language, id, &[]);
        let mut controls = Buttons {
            language,
            ..Default::default()
        };
        // Beside an open part there is no search to clear.
        let closes = self.enable.is_some()
            || self.publish.is_some()
            || self.paper.is_some()
            || self.reading.is_some()
            || self.review.is_some()
            || self.menu.is_some()
            || self.panel.is_some();
        let escape = controls.bind(
            "escape",
            say(if closes {
                "onboarding-card-close"
            } else {
                "picker-key-close"
            }),
            key("Escape", vec![]),
            None,
            Press::Escape,
        );
        let mut footer = Vec::new();
        let mut main = None;
        let mut row_menus = Vec::new();
        let pane = self.known.front.pane;
        let no_source = self.source.is_none() && status.is_empty() && (pane || self.known.library.is_none());
        let mut says = self.messages(&screen, &mut controls, format, status, pane && no_source);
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
        let desktop = self.desktop();
        let title = if practice {
            say("picker-native-practice-confirm")
        } else if self.choose.is_some() {
            say("picker-native-use-references")
        } else if front.pane {
            say("picker-pane-insert")
        } else {
            plan.title
        };
        let ready = screen.arrival();
        if self.panel.is_none() {
            // The footer and menu bind the same command to this drawing.
            let mut bind = |id, label: Option<String>| {
                let spec = commands::command(id);
                let press = (spec.bind)(&screen.command(self, id, None, None))?;
                Some(controls.bind(
                    spec.existing?,
                    label.unwrap_or_else(|| say(spec.label)),
                    self.controls.chords(id),
                    None,
                    press,
                ))
            };
            let enter = bind(Id::Deliver, Some(title));
            if ready.is_some() {
                main = enter;
            }
            if desktop {
                bind(Id::Copy, Some(say("picker-native-copy")));
            }
            // Shift+Return and Commands always stage the draft. A single match
            // already has a plus, except in the embedded reference chooser.
            let add = bind(Id::Toggle, None);
            let row_adds_draft = s.marked_typed
                && s.rows.contains(&s.marked)
                && matches!(self.person.field.parts(), [part] if part.page_for.is_none())
                && !(self.embedded() && self.choose.is_some());
            if !row_adds_draft && s.offer.is_some() && s.tokens.iter().any(|token| matches!(token, Token::Typed(_))) {
                footer.extend(add);
            }
            bind(Id::Undo, None);
            bind(Id::Redo, None);
            footer.extend(bind(
                Id::KeepOrder,
                screen.keep_order.then(|| say("picker-use-style-order")),
            ));
            row_menus = self.row_actions(&screen, &mut controls, double_click);
        }
        let (citation, panel) = self.citation_line(&screen, &mut controls, &escape);
        let clue = self.clue(&screen, &mut controls);
        let (empty, filters, search_tools) = self.search_tools(&screen, &mut controls, !status.is_empty());
        let panel = self.review_panel(&mut controls, &escape, panel);
        // Windows dispatches the scene's keys before the search box edits its text.
        // Only an empty field can give its arrows to the focused (or last) part.
        if crate::SYSTEM == ibis_core::destination::System::Windows
            && desktop
            && panel.is_none()
            && self.unobstructed()
            && self.person.field.is_empty()
            && self.sent().is_none()
            && let Some(Token::Added(id)) = s.target
        {
            for (name, label, steps) in [
                ("Left", "picker-native-move-earlier", -1),
                ("Right", "picker-native-move-later", 1),
            ] {
                if s.moved(id, steps).is_some() {
                    controls.bind(label, say(label), key(name, vec![]), None, Press::Reorder(id, steps));
                }
            }
        }
        let peek = if panel.is_none() {
            self.peek(&screen, &mut controls, &escape)
        } else {
            None
        };
        if let Some(first) = says.first_mut()
            && (self.removed.is_some()
                || first
                    .buttons
                    .iter()
                    .any(|id| id == "undo-library" || id == "undo-entry"))
        {
            first.close = Some(controls.add(
                &format!("dismiss-notice-{}", first.id),
                say("picker-native-notice-dismiss"),
                Press::DismissNotice,
            ));
        }
        let Buttons {
            mut buttons,
            mut bindings,
            ..
        } = controls;
        if !self.save_entry
            && let Some(save) = buttons.iter_mut().find(|b| b.id == "save-entry")
        {
            save.off = Some(say("picker-save-unavailable"));
            bindings.retain(|b| b.0 != "save-entry");
        }
        if let Some(arrives) = ready
            && let Some(enter) = buttons.iter_mut().find(|b| b.id == "cite")
        {
            enter.description = if !self.delivers() {
                None
            } else if arrives.live {
                Some(say("picker-will-be-editable"))
            } else {
                plan.recovery
            };
        }
        // The papers chosen earlier stay in view. A search without a match
        // refuses to leave its words out, and the button says how to go on.
        if let Some(why) = self.search_refusal().filter(|_| self.panel.is_none())
            && let Some(cite) = buttons.iter_mut().find(|b| b.id == "cite")
        {
            cite.off = Some(why);
            bindings.retain(|b| b.0 != "cite");
            main = Some(cite.id.clone());
        }
        // A finished search without a match has nothing to add, so the button says so.
        // Its key stays, for a press before the next words' results arrive.
        if !screen.searching
            && self.known.rows_now(&self.person).is_some()
            && screen.citation.iter().all(|cite| matches!(cite.token, Token::Added(_)))
            && let Some(add) = buttons.iter_mut().find(|b| b.id == "add")
        {
            let mut held = add.clone();
            held.id = "add-next".into();
            add.keys.clear();
            add.off = Some(say("picker-native-no-citation"));
            bindings.retain(|b| b.0 != "add");
            bindings.push(Binding(held.id.clone(), None, Press::QuickAdd));
            buttons.push(held);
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
            peek,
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
        // Its button is grey, and Return does nothing: the reason stands where the matches would.
        if let Some(why) = self.search_refusal().filter(|_| self.panel.is_none())
            && let Some(empty) = &mut scene.empty
        {
            empty.detail = Some(empty.detail.take().map_or(why.clone(), |old| format!("{why}\n{old}")));
        }
        if !practice && self.panel.is_none() && self.review.is_none() && self.paper.is_none() && self.reading.is_none()
        {
            self.commands(&screen, &mut scene, &mut bindings);
            self.open_on_return(&screen, &mut scene, &bindings);
            if self.menu.is_some() {
                // They speak of the search behind the menu.
                scene.count = None;
                scene.hint = None;
            }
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
                    || matches!(&scene.panel, Some(PickerPanel::Ask { buttons, .. }) if buttons.iter().any(|b| b == id))
                    || scene.peek.as_ref().is_some_and(|p| p.buttons.iter().any(|b| b == id))
                    // Other titles stay visible beside the editor. Only switch editors or finish this one.
                    || matches!(scene.panel, Some(PickerPanel::Details { .. })) && matches!(id, "details" | "finish-details")
            };
            scene.buttons.retain(|button| allowed(&button.id));
            bindings.retain(|binding| allowed(&binding.0));
            scene.footer.clear();
            scene.row_menus.clear();
            // A page is typed and Return ends it, as in any one-line field.
            if let Some(PickerPanel::Details { close, .. }) = &scene.panel
                && let Some(done) = scene.buttons.iter_mut().find(|b| b.id == *close)
            {
                done.keys.extend(key("Return", vec![]));
            }
        }
        if !self.embedded() {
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
                _ if self.paper.is_some() => Some("peek".into()),
                _ => None,
            };
        }
        self.announce(&screen, &mut scene);
        let mut shown = screen.shown;
        // A shortcut on a dimmed button says why, just like its tooltip.
        for button in &scene.buttons {
            if let Some(why) = &button.off {
                bindings.push(Binding(button.id.clone(), None, Press::Explain(why.clone())));
            }
        }
        shown.bindings = bindings;
        self.remember(shown);
        scene
    }
}

/// What is saved, with a long list of authors cut short: a card's buttons stay in reach.
fn few_names(contents: &str, language: Language) -> String {
    const SHOWN: usize = 5;
    let lines = contents.lines().map(|line| {
        let field = line.split('=').next().unwrap_or_default();
        let field = field.trim_start_matches(['+', '-']).trim();
        let (between, end) = if matches!(field, "author" | "editor") {
            (" and ", '}')
        } else {
            ("; ", '·')
        };
        let names: Vec<_> = line.split(between).collect();
        if names.len() <= 2 * SHOWN {
            return line.to_owned();
        }
        let count = (names.len() - SHOWN).to_string();
        let more = crate::catalogue::say(language, "home-share-more", &[("count", &count)]);
        let last = names[names.len() - 1];
        let end = last.rfind(end).map_or("", |at| &last[at..]);
        let space = if end.starts_with('·') { " " } else { "" };
        format!("{} {more}{space}{end}", names[..SHOWN].join(between))
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[test]
fn a_long_list_of_authors_is_cut_short_on_the_save_card() {
    let names: Vec<_> = (1..=300).map(|n| format!("Reed{n}, Ana")).collect();
    let few = |text: &str| few_names(text, Language::English);
    let bib = format!(
        "@article{{reed,\n  author = {{{}}},\n  title = {{Tide}}\n}}",
        names.join(" and ")
    );
    assert_eq!(
        few(&bib),
        "@article{reed,\n  author = {Reed1, Ana and Reed2, Ana and Reed3, Ana and Reed4, Ana and Reed5, Ana and 295 more},\n  title = {Tide}\n}"
    );
    assert_eq!(
        few(&format!("+  author = {{{}}},", names.join(" and "))),
        "+  author = {Reed1, Ana and Reed2, Ana and Reed3, Ana and Reed4, Ana and Reed5, Ana and 295 more},"
    );
    assert_eq!(
        few(&format!("Tide\n{} · 2023\n10.5555/tide", names.join("; "))),
        "Tide\nReed1, Ana; Reed2, Ana; Reed3, Ana; Reed4, Ana; Reed5, Ana and 295 more · 2023\n10.5555/tide"
    );
    let short = "Tide\nReed, Ana; Tide Group · 2023";
    assert_eq!(few(short), short);
}
