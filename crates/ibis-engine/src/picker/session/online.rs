//! Picker intents select from typed identifiers, the highlighted reference or
//! the last lookup result. The picker never performs a request while drawing.
use super::*;
use crate::method::methods;
use crate::online::{
    AddRequest, Added, AdditionPreview, CheckOnlineRequest, CheckScope, Destination, Disclosure, LookedUp,
    LookupChoice, LookupRequest, UndoRequest,
};
use crate::picker::RowDetails;
use crate::picker::commands::{self, Run, command};
use ibis_core::contract::Fingerprint;
use ibis_core::contract::picker::{PickerAddition, PickerAdditionReview};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Online {
    lookup: Option<Lookup>,
    offered: Option<Offered>,
    confirmation: Option<String>,
    /// Text from another app or Add Reference, waiting for Look Up Online.
    waiting: Option<String>,
    /// What the last screen said a lookup sends, on its card or in its message.
    pub(super) shown: Option<String>,
    /// What went out after it was shown, so trying again needs no second look.
    asked: Option<String>,
    pdf: Option<PathBuf>,
    pdf_lookup: Option<crate::online::lookup_input::PdfLookup>,
    review: Option<Review>,
    undo: Option<(String, Option<ItemRef>)>,
    result: Option<(String, bool)>,
    copies: Option<ibis_core::contract::picker::PickerCopies>,
    /// What the failed result offers: the setting that is off, or trying again.
    follow_up: Option<PickerActionId>,
    /// The address the last message said Wayback would make public.
    publishing: Option<String>,
    cited: Cited,
}

/// Whether the addition was cited as it was saved. Its Undo is then offered in the next opening.
#[derive(Clone, Copy, Default, PartialEq)]
enum Cited {
    #[default]
    No,
    /// The citation just went out. Closing says so more than once.
    Leaving,
    /// The opening after it.
    Offered,
}

/// An addition as it will be written, shown before anything is.
struct Review {
    destination: Destination,
    preview: AdditionPreview,
    /// The reference read back from the new entry, with the key it will have.
    written: Option<Arc<Snapshot>>,
}

impl Review {
    fn new(destination: Destination, preview: AdditionPreview) -> Self {
        let written = matches!(destination, Destination::Bibtex { .. })
            .then(|| {
                let library = crate::online::lookup_library();
                ibis_sources::load_text(library, "addition.bib", &preview.contents).ok()
            })
            .flatten()
            .map(|loaded| Arc::new(loaded.snapshot))
            .filter(|snapshot| snapshot.objects().len() == 1);
        Self {
            destination,
            preview,
            written,
        }
    }
}

struct Lookup {
    identifier: String,
    record: serde_json::Value,
    snapshot: Option<Arc<Snapshot>>,
    citation: String,
    open_pdf: Option<String>,
    item: Option<ItemRef>,
    existing: bool,
    another_version: bool,
    saved: bool,
}

/// The works an online search found. None is looked at as the one meant,
/// so none can be cited or saved, until the person chooses it.
struct Offered {
    query: String,
    works: Vec<OfferedWork>,
    snapshot: Option<Arc<Snapshot>>,
}

struct OfferedWork {
    work: LookupChoice,
    /// Its row: the reference a library already has, or the one in the snapshot.
    item: ItemRef,
    held: bool,
}

impl Offered {
    fn new(engine: &Engine, query: String, choices: Vec<LookupChoice>) -> Result<Self, EngineError> {
        let library = engine.snapshot().ok();
        let mut objects = Vec::new();
        let mut works: Vec<OfferedWork> = Vec::new();
        for work in choices {
            let (held, _) = held(library.as_deref(), &work.record);
            let (item, held) = if let Some(item) = held {
                (item, true)
            } else {
                let read = crate::online::lookup_snapshot(&work.record)?;
                let object = read.objects().first().ok_or_else(crate::online::input)?.object.clone();
                let item = object.id().clone();
                objects.push(object);
                (item, false)
            };
            // Two of them can be one reference of the person's own.
            if works.iter().all(|before| before.item != item) {
                works.push(OfferedWork { work, item, held });
            }
        }
        Ok(Self {
            query,
            works,
            snapshot: (!objects.is_empty())
                .then(|| Snapshot::new(objects).map(Arc::new).map_err(|_| crate::online::input()))
                .transpose()?,
        })
    }
}

/// Whether the person already has this work, by the same rule a save uses, so the result
/// says so before they think of adding it.
fn held(library: Option<&Snapshot>, record: &serde_json::Value) -> (Option<ItemRef>, bool) {
    match (library, record.as_object()) {
        (Some(library), Some(fields)) => crate::write::held(library.objects(), fields),
        _ => (None, false),
    }
}

impl Online {
    pub(super) fn reset(&mut self) {
        self.lookup = None;
        self.offered = None;
        self.pdf = None;
        self.pdf_lookup = None;
        self.asked = None;
        self.dismiss();
    }

    pub(super) fn dismiss(&mut self) {
        self.confirmation = None;
        self.waiting = None;
        self.result = None;
        self.follow_up = None;
        self.publishing = None;
        self.copies = None;
        self.cited = Cited::No;
        self.cancel_preview();
    }

    /// The citation went out. When its reference was saved with it, the next
    /// opening still says so and offers Undo.
    pub(super) fn delivered(&mut self) {
        let saved = (self.saved() || self.cited == Cited::Leaving) && self.undo.is_some();
        let result = self.result.take().filter(|_| saved);
        self.reset();
        self.cited = if result.is_some() { Cited::Leaving } else { Cited::No };
        self.result = result;
    }

    /// What is left of it when the picker opens again.
    pub(super) fn reopened(&mut self) -> Self {
        if self.cited == Cited::No {
            return Self::default();
        }
        Self {
            undo: self.undo.take(),
            result: self.result.take(),
            cited: Cited::Offered,
            ..Self::default()
        }
    }

    pub(super) fn cancel_preview(&mut self) {
        self.review = None;
    }

    pub(super) fn lookup(&self) -> Option<&Arc<Snapshot>> {
        let Some(lookup) = &self.lookup else {
            return self.offered.as_ref()?.snapshot.as_ref();
        };
        let written = self.review.as_ref().and_then(|review| review.written.as_ref());
        written.or(lookup.snapshot.as_ref())
    }

    fn saved(&self) -> bool {
        self.saved_item().is_some()
    }

    pub(super) fn saved_item(&self) -> Option<&ItemRef> {
        self.lookup.as_ref().filter(|lookup| lookup.saved)?.item.as_ref()
    }

    /// Whether this is the reviewed addition, and it has a key once it is saved.
    pub(super) fn gets_key(&self, item: &ItemRef) -> bool {
        let written = self.review.as_ref().and_then(|review| review.written.as_ref());
        written
            .and_then(|snapshot| snapshot.get(item)?.object.as_record())
            .is_some_and(|record| matches!(record.citation_key(), Ok(Some(_))))
    }

    pub(super) fn reviews(&self) -> bool {
        self.review.is_some()
    }

    pub(super) fn has_lookup(&self) -> bool {
        self.lookup.is_some() || self.offered.is_some()
    }

    /// Whether this row is one of several works found, and the person has yet to choose.
    pub(super) fn awaits_choice(&self, item: &ItemRef) -> bool {
        self.lookup.is_none()
            && self
                .offered
                .as_ref()
                .is_some_and(|offered| offered.works.iter().any(|work| work.item == *item))
    }

    /// Whether text waits for Look Up Online.
    pub(super) fn waits(&self) -> bool {
        self.waiting.is_some()
    }

    /// Whether its message is there to dismiss.
    pub(super) fn notices_something(&self) -> bool {
        self.confirmation.is_some() || self.waiting.is_some() || self.result.is_some()
    }

    pub(super) fn notice(
        &self,
        language: Language,
        offered: &[PickerActionId],
        sends: Option<&str>,
        disclosure: Option<&Disclosure>,
    ) -> Option<PickerNotice> {
        let (text, command) = if self.confirmation.is_some() {
            (
                self.pdf_lookup.as_ref().map_or_else(
                    || {
                        disclosure
                            .map(|line| line.say(language, "picker-online-confirm-sends", &[]))
                            .unwrap_or_else(|| crate::catalogue::say(language, "picker-online-confirm-lookup", &[]))
                    },
                    |lookup| crate::online::say_sent_identifier(language, "picker-online-confirm-pdf", &lookup.id),
                ),
                Some(PickerActionId::EnableOnlineLookup),
            )
        } else if let Some(waiting) = &self.waiting {
            // It is about this text only, and only while the lookup is offered.
            if sends != Some(waiting) {
                return None;
            }
            (
                disclosure?.say(language, "picker-online-sends", &[]),
                Some(PickerActionId::LookupOnline),
            )
        } else {
            let (text, copy) = self.result.as_ref()?;
            let command =
                (!copy && (self.cited != Cited::No || self.saved()) && offered.contains(&PickerActionId::UndoLookup))
                    .then_some(PickerActionId::UndoLookup)
                    .or(self.follow_up);
            (text.clone(), command)
        };
        Some(PickerNotice {
            id: 0,
            remaining_ms: None,
            text,
            kind: PickerNoticeKind::OnlineResult,
            action: None,
            action_label: None,
            command,
            status: None,
            dismissible: true,
            prompt: None,
            opening: 0,
            copies: if self.confirmation.is_none() && self.waiting.is_none() {
                self.copies.clone()
            } else {
                None
            },
            assistant_output: None,
        })
    }

    pub(super) fn addition(
        &self,
        language: Language,
        actions: &[PickerAction],
        cite_label: Option<String>,
    ) -> Option<PickerAddition> {
        let lookup = self.lookup.as_ref()?;
        if lookup.saved {
            return None;
        }
        let words = |id| crate::catalogue::say(language, id, &[]);
        Some(PickerAddition {
            citation: lookup.citation.clone(),
            open_pdf: lookup.open_pdf.clone(),
            open_pdf_label: words("picker-online-open-pdf"),
            choose_bibtex_label: words("picker-online-choose-bibtex"),
            destinations: actions
                .iter()
                .filter(|action| action.enabled && command(action.id).destination.is_some())
                .cloned()
                .collect(),
            review: self.review.as_ref().map(
                |Review {
                     preview, destination, ..
                 }| PickerAdditionReview {
                    changes: preview.changes.clone(),
                    target: preview.changes.file.clone(),
                    // A person reads an entry of their own file, but not the message Zotero gets.
                    contents: match destination {
                        Destination::Bibtex { .. } => preview.contents.clone(),
                        _ => lookup.citation.clone(),
                    },
                    attachment: preview.attachment.clone(),
                    attachment_label: words("picker-online-attachment"),
                    confirm: preview.changes.confirm.clone(),
                    cite_label,
                    save_label: words("picker-online-confirm-save"),
                    cancel_label: words("picker-online-cancel-save"),
                },
            ),
            existing: lookup.item.clone().filter(|_| lookup.existing),
            cite_existing_label: words("picker-online-cite-existing"),
        })
    }

    pub(super) fn supply_row(
        &self,
        query: &str,
        found: &mut PickerSearchResult,
        language: Language,
        details: RowDetails,
        snapshot: &Snapshot,
        library: Option<&str>,
    ) {
        let Some(lookup) = &self.lookup else {
            self.supply_offered(query, found, language, details, snapshot);
            return;
        };
        if lookup.identifier != query.trim() {
            return;
        }
        let Some(row) = lookup
            .item
            .as_ref()
            .and_then(|item| snapshot.get(item))
            .or_else(|| self.lookup()?.objects().first().map(AsRef::as_ref))
            .and_then(|item| super::super::row(item, language, details))
        else {
            return;
        };
        // The heading answers "do I have this?": already in a library, so cite it, or new, so add it.
        let title = if lookup.existing {
            Some(match library {
                Some(library) => catalogue::say(language, "picker-online-held", &[("library", library)]),
                None => catalogue::say(language, "picker-online-held-unnamed", &[]),
            })
        } else if lookup.saved {
            None
        } else if lookup.another_version {
            Some(catalogue::say(language, "picker-online-other-version", &[]))
        } else {
            Some(catalogue::say(language, "picker-online-not-held", &[]))
        };
        found.near = false;
        found.sections = vec![PickerSection {
            word: None,
            more: None,
            heading: false,
            kind: PickerSectionKind::Best,
            title,
            rows: vec![row.clone()],
        }];
        found.segments = vec![super::super::PickerSegment {
            row: Some(row),
            complete: false,
            proposed: None,
            locator: None,
            prefix: None,
            list: None,
            unresolved: false,
        }];
        found.status.retain(|status| status.kind != PickerStatusKind::Citation);
        found.hint = None;
        found.count_label = catalogue::count_in(language, "picker-result-count", 1);
    }

    fn supply_offered(
        &self,
        query: &str,
        found: &mut PickerSearchResult,
        language: Language,
        details: RowDetails,
        snapshot: &Snapshot,
    ) {
        let Some(offered) = self.offered.as_ref().filter(|offered| offered.query == query.trim()) else {
            return;
        };
        let rows: Vec<_> = (offered.works.iter())
            .filter_map(|work| {
                let read = if work.held {
                    Some(snapshot)
                } else {
                    offered.snapshot.as_deref()
                };
                let mut row = super::super::row(read?.get(&work.item)?, language, details)?;
                row.match_reasons = work.work.grants.iter().map(|grant| grant.line(language)).collect();
                super::super::show_match(&mut row, false);
                Some(row)
            })
            .collect();
        let heading = if offered.works.iter().any(|work| !work.work.grants.is_empty()) {
            "picker-online-grants"
        } else {
            "picker-online-choose"
        };
        found.count_label = catalogue::count_in(language, "picker-result-count", rows.len());
        found.segments = vec![super::super::PickerSegment {
            row: rows.first().cloned(),
            complete: false,
            locator: None,
            prefix: None,
            list: None,
            proposed: None,
            unresolved: false,
        }];
        found.near = false;
        found.sections = vec![PickerSection {
            word: None,
            more: None,
            heading: true,
            kind: PickerSectionKind::Best,
            title: Some(catalogue::say(language, heading, &[])),
            rows,
        }];
        found.status.retain(|status| status.kind != PickerStatusKind::Citation);
        found.hint = None;
    }
}

struct Inputs {
    lookup: Option<String>,
    doi: Option<String>,
    url: Option<String>,
    bibtex: Option<PathBuf>,
}

/// The keys as a question names them: the first three, then how many more there are is left open.
fn named_keys(keys: &[crate::write::SuggestedKey]) -> String {
    let mut named: Vec<_> = keys.iter().take(3).map(|suggested| suggested.key.as_str()).collect();
    if keys.len() > named.len() {
        named.push("…");
    }
    named.join(", ")
}

impl PickerSession {
    /// Whether the notice shown now asks to save keys.
    fn asks_for_keys(&self) -> bool {
        !self.keyless.is_empty()
            && self.rendered.as_ref().is_some_and(
                |cached| matches!(&cached.result, Err(problem) if problem.fix == Some(PickerFix::SaveCitationKeys)),
            )
    }

    /// The offer of keys the message shows now.
    pub(super) fn key_offer(&self) -> Option<Fingerprint> {
        self.asks_for_keys().then(|| crate::write::key_offer(&self.keyless))
    }

    /// Save the keys of `offer`, unless another one has taken its place since.
    pub(super) fn save_offered_keys(&mut self, engine: &Engine, offer: &Fingerprint) -> Result<(), EngineError> {
        if self.key_offer().as_ref() != Some(offer) {
            return Err(crate::online::input());
        }
        self.run_online(engine, PickerActionId::SaveCitationKeys, None)
    }

    /// A format that cites by key can't cite a reference without one. Ask once
    /// for all of them, or say where the person can add it.
    pub(super) fn offer_keys(
        &mut self,
        engine: &Engine,
        entries: &[PickerEntry],
        mut problem: PickerStatus,
    ) -> PickerStatus {
        self.keyless.clear();
        let Ok(snapshot) = engine.snapshot() else {
            return problem;
        };
        let mut items: Vec<ItemRef> = Vec::new();
        for id in entries.iter().map(|entry| &entry.row.id) {
            let record = snapshot.get(id).and_then(|object| object.object.as_record());
            if record.is_some_and(|record| record.citation_key() == Ok(None)) && !items.contains(id) {
                items.push(id.clone());
            }
        }
        let title = problem.subject.clone().unwrap_or_default();
        if let Some(keys) = engine.suggest_keys(&items) {
            let named = named_keys(&keys);
            problem.text = match keys.as_slice() {
                [one] if !title.is_empty() => catalogue::say(
                    self.language,
                    "picker-key-offer",
                    &[("title", &title), ("key", &one.key)],
                ),
                _ => catalogue::count_with(self.language, "picker-keys-offer", keys.len(), &[("keys", &named)])
                    .unwrap_or_default(),
            };
            problem.fix = Some(PickerFix::SaveCitationKeys);
            self.keyless = keys;
        } else if self
            .opening
            .library
            .as_ref()
            .is_some_and(|library| matches!(library.kind, LibraryKind::Zotero | LibraryKind::ZoteroWeb))
            && !title.is_empty()
        {
            problem.text = catalogue::say(self.language, "picker-key-add-in-zotero", &[("title", &title)]);
        }
        problem
    }

    /// What the question to go online says a lookup would send.
    pub(super) fn disclosure(&self, engine: &Engine) -> Option<Disclosure> {
        Disclosure::new(engine, self.online.confirmation.as_deref().unwrap_or(&self.query))
    }

    pub(super) fn question(&self, disclosure: Option<&Disclosure>) -> Option<String> {
        self.online.confirmation.as_ref()?;
        match &self.online.pdf_lookup {
            Some(lookup) => Some(crate::online::lookup_input::sent_identifier(&lookup.id)),
            None => disclosure.map(Disclosure::token),
        }
    }

    /// Whether the question still asks about what the pressed screen said, so a press
    /// may switch lookups on and send it.
    pub(in crate::picker) fn consents(&self, engine: &Engine, pressed: Option<&str>) -> bool {
        self.awaiting_lookup_consent()
            && self.palette_input().is_none()
            && self.question(self.disclosure(engine).as_ref()).as_deref() == pressed
    }

    pub(in crate::picker) fn awaiting_lookup_consent(&self) -> bool {
        !self.practice && self.online.confirmation.as_deref() == Some(self.reference_query().trim())
    }

    fn online_inputs(&self, engine: &Engine) -> Inputs {
        let query = if self.palette_input().is_some() {
            &self.palette_source_query
        } else {
            &self.query
        }
        .trim();
        let selected = self.reference_target();
        let snapshot = selected.and_then(|_| engine.snapshot().ok());
        let record = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.get(&selected?.id))
            .and_then(|item| match &item.object {
                LibraryObject::Record(record) => Some(record),
                _ => None,
            });
        let doi = ibis_core::identifier::public_doi(query).or_else(|| ibis_core::identifier::record_doi(record?));
        let url =
            crate::online::public_link(query).or_else(|| crate::online::public_link(record?.csl.get("URL")?.as_str()?));
        let bibtex = self
            .opening
            .library
            .as_ref()
            .filter(|library| library.condition == PickerLibraryCondition::Ready)
            .and_then(|library| library.file.as_ref())
            .map(PathBuf::from)
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
            });
        Inputs {
            lookup: if self.online.pdf.is_some() {
                self.online.pdf_lookup.as_ref().map(|_| query.to_owned())
            } else {
                (crate::online::accepts_text(&crate::online::outgoing(query))
                    && crate::online::lookup_input::check_destination(engine, query).is_ok())
                .then(|| query.to_owned())
            },
            doi,
            url,
            bibtex,
        }
    }

    pub(super) fn offered_online(&self, engine: &Engine) -> Vec<PickerActionId> {
        if self.practice {
            return Vec::new();
        }
        let inputs = self.online_inputs(engine);
        let unsaved = self
            .online
            .lookup
            .as_ref()
            .is_some_and(|lookup| !lookup.saved && !lookup.existing);
        let facts = commands::OnlineFacts {
            lookup: inputs.lookup.is_some() && !self.online.has_lookup(),
            consent: self.awaiting_lookup_consent(),
            doi: inputs.doi.is_some(),
            url: inputs.url.is_some(),
            unsaved,
            bibtex: inputs.bibtex.is_some(),
            undo: self.online.undo.is_some(),
            copy: self.online.result.as_ref().is_some_and(|(_, copy)| *copy),
            keyless: self.asks_for_keys(),
        };
        let mut offered: Vec<_> = commands::ALL
            .iter()
            .copied()
            .filter(|&id| command(id).online.is_some_and(|when| when(&facts)))
            // The other places it can go: the reviewed one is on screen.
            .filter(|&id| {
                self.online.review.as_ref().is_none_or(|review| match id {
                    PickerActionId::AddLookupBibtex => !matches!(review.destination, Destination::Bibtex { .. }),
                    PickerActionId::AddLookupZotero => !matches!(review.destination, Destination::Zotero { .. }),
                    _ => true,
                })
            })
            .collect();
        offered.sort_by_key(|&id| command(id).rank);
        offered
    }

    fn ask_for_lookup(&mut self, engine: &Engine) -> Result<(), EngineError> {
        self.online.confirmation = Some(self.online_inputs(engine).lookup.ok_or_else(crate::online::input)?);
        Ok(())
    }

    /// `pressed` is what the pressed screen said a lookup sends.
    pub(super) fn run_online(
        &mut self,
        engine: &Engine,
        command: PickerActionId,
        pressed: Option<&str>,
    ) -> Result<(), EngineError> {
        let confirmed = command == PickerActionId::EnableOnlineLookup;
        let command = if confirmed {
            if !self.awaiting_lookup_consent() {
                return Err(crate::online::input());
            }
            // The question changed under the press. The new one waits for its own answer.
            if !self.consents(engine, pressed) {
                return Ok(());
            }
            PickerActionId::LookupOnline
        } else {
            command
        };
        if self.practice || !matches!(commands::command(command).run, Run::Online) {
            return Err(ErrorCode::BadInput.into());
        }
        if command == PickerActionId::LookupOnline
            && (self.online.pdf.is_some() && !confirmed
                || !engine.online_actions_enabled()
                    && crate::online::legal::parse(self.reference_query().trim()).is_none())
        {
            return self.ask_for_lookup(engine);
        }
        if command == PickerActionId::LookupOnline
            && !confirmed
            && let Some(text) = self.online_inputs(engine).lookup
        {
            let sends = Disclosure::new(engine, &text).map(|line| line.token());
            if pressed.is_some() && sends.as_deref() != pressed {
                return Ok(());
            }
            if self.online.waits() || crate::online::shows_first(&text) {
                let seen = sends == self.online.shown || sends == self.online.asked;
                if !seen || pressed.is_none() {
                    self.online.dismiss();
                    self.online.waiting = sends;
                    return Ok(());
                }
                self.online.asked = sends;
            }
        }
        self.execute_online(engine, command, pressed)
    }

    fn execute_online(
        &mut self,
        engine: &Engine,
        command: PickerActionId,
        pressed: Option<&str>,
    ) -> Result<(), EngineError> {
        self.online.confirmation = None;
        self.online.waiting = None;
        self.online.follow_up = None;
        self.online.copies = None;
        // The message is about this command from here on, not about the last addition.
        self.online.cited = Cited::No;
        let cancel = Cancellation::default();
        if let Err(error) = self.online_turn(engine, command, pressed, &cancel) {
            // The first time, Zotero asks the person itself. The same button then goes on.
            let asks = error.reason == Some(ErrorReason::ZoteroAddAuthorization) && engine.ask_zotero().is_ok();
            let text = if asks {
                let name = catalogue::say(self.language, crate::keys::label_id(command), &[]);
                catalogue::say(self.language, "picker-zotero-asks", &[("action", &name)])
            } else {
                catalogue::message_in(self.language, &error.recovery_info().message, catalogue::Audience::App)
            };
            self.online.result = Some((text, false));
            self.online.follow_up = match error.reason {
                Some(
                    ErrorReason::OnlineActionsOff | ErrorReason::OnlineServiceOff | ErrorReason::LabCatalogueMissing,
                ) => Some(PickerActionId::Settings),
                Some(
                    ErrorReason::OnlineOffline
                    | ErrorReason::OnlineLimited
                    | ErrorReason::OnlineService
                    | ErrorReason::ZoteroAddAuthorization,
                ) => Some(command),
                _ => None,
            };
        }
        Ok(())
    }

    pub(super) fn lookup_pdf(&mut self, engine: &Engine, path: PathBuf) -> Result<(), EngineError> {
        if self.practice || !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        {
            return Err(crate::online::input());
        }
        self.online.reset();
        self.leave_palette();
        self.query = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("PDF")
            .to_owned();
        let cancel = Cancellation::default();
        let local = crate::online::local_pdf_reference(engine, &path, &cancel)?;
        let result = crate::online::preview_lookup(engine, local.record, None, None, &cancel)?;
        let existing = local.existing.as_ref().map(|record| record.id.clone());
        let left_out = (existing.as_ref())
            .filter(|_| !local.attached)
            .map(|item| item.library.clone());
        self.online.lookup = Some(Lookup {
            identifier: self.query.trim().to_owned(),
            snapshot: if existing.is_none() {
                Some(crate::online::lookup_snapshot(&result.record)?)
            } else {
                None
            },
            record: result.record,
            citation: result.citation,
            open_pdf: None,
            existing: existing.is_some(),
            another_version: false,
            item: existing,
            saved: false,
        });
        self.online.pdf = Some(path);
        self.online.result = left_out.and_then(|library| Some((self.pdf_left_out(engine, &library)?, false)));
        self.online.pdf_lookup = local.lookup;
        if self.online.pdf_lookup.is_some() {
            self.online.confirmation = Some(self.query.trim().to_owned());
        } else {
            self.review_addition(engine, &cancel);
        }
        self.search(engine)
    }

    /// The dropped PDF doesn't join a reference that `library` already has, and
    /// how to add it there.
    fn pdf_left_out(&self, engine: &Engine, library: &LibraryId) -> Option<String> {
        self.online.pdf.as_ref()?;
        let libraries = engine.libraries().ok()?.libraries;
        let kind = libraries.into_iter().find(|info| info.id == *library)?.kind;
        let found = if engine.proposal_path(library).is_some() {
            "file"
        } else if kind == LibraryKind::Zotero {
            "zotero"
        } else {
            "other"
        };
        Some(crate::catalogue::say(
            self.language,
            "picker-online-pdf-held",
            &[("where", found)],
        ))
    }

    /// Show at once what saving to the library in front would write. Where that
    /// isn't possible, the person still chooses a place as before.
    fn review_addition(&mut self, engine: &Engine, cancel: &Cancellation) {
        let destination = if let Some(path) = self.online_inputs(engine).bibtex {
            Destination::Bibtex { path }
        } else if self.opening.library.as_ref().is_some_and(|library| {
            library.condition == PickerLibraryCondition::Ready && library.kind == LibraryKind::Zotero
        }) {
            Destination::Zotero { library: None }
        } else {
            return;
        };
        if self
            .online
            .lookup
            .as_ref()
            .is_some_and(|lookup| !lookup.existing && !lookup.saved)
        {
            let _ = self.save_turn(engine, destination, None, cancel);
        }
    }

    pub(super) fn cancel_lookup_preview(&mut self, engine: &Engine) -> Result<(), EngineError> {
        self.online.cancel_preview();
        // Not this one: the others are there to choose from again.
        if self.online.offered.is_some() {
            self.online.lookup = None;
        }
        self.search(engine)
    }

    /// Every way of citing, adding or copying a row asks this first: on one of several
    /// works found it only chooses that one, and answers true. Without an `item` it is
    /// about the row the citation would end with.
    pub(super) fn chooses_first(&mut self, engine: &Engine, item: Option<&ItemRef>) -> Result<bool, EngineError> {
        let meant = match item {
            Some(item) => Some(item.clone()),
            None => (self.pending().into_iter())
                .find(|entry| !entry.added && self.online.awaits_choice(&entry.row.id))
                .map(|entry| entry.row.id),
        };
        let Some(item) = meant.filter(|item| self.online.awaits_choice(item)) else {
            return Ok(false);
        };
        self.choose_work(engine, &item)?;
        Ok(true)
    }

    /// The person chose one of the works found. From here it is like a work an
    /// identifier named: what saving it writes shows next.
    fn choose_work(&mut self, engine: &Engine, item: &ItemRef) -> Result<(), EngineError> {
        let offered = self.online.offered.as_ref();
        let chosen = offered.and_then(|offered| Some((offered, offered.works.iter().find(|work| work.item == *item)?)));
        let (offered, chosen) = chosen.ok_or_else(crate::online::input)?;
        let (query, work) = (offered.query.clone(), chosen.work.clone());
        let cancel = Cancellation::default();
        let result = crate::online::preview_lookup(engine, work.record, work.open_pdf, None, &cancel)?;
        self.take_lookup(engine, query, result, &cancel)
    }

    /// Show a looked-up work, and what saving it writes unless a library has it.
    fn take_lookup(
        &mut self,
        engine: &Engine,
        identifier: String,
        result: LookedUp,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        let (held, another_version) = held(engine.snapshot().ok().as_deref(), &result.record);
        self.online.lookup = Some(Lookup {
            identifier,
            snapshot: match held {
                Some(_) => None,
                None => Some(crate::online::lookup_snapshot(&result.record)?),
            },
            record: result.record,
            citation: result.citation,
            open_pdf: result.open_pdf,
            existing: held.is_some(),
            another_version,
            item: held,
            saved: false,
        });
        self.review_addition(engine, cancel);
        self.search(engine)
    }

    pub(super) fn lookup_text(
        &mut self,
        engine: &Engine,
        text: String,
        pressed: bool,
        disclosed: Option<&str>,
    ) -> Result<(), EngineError> {
        if self.practice || !accepts_query(&text) || !crate::online::accepts_text(&text) {
            return Err(crate::online::input());
        }
        crate::online::lookup_input::check_destination(engine, &text)?;
        // Only the very text that went out may go again unseen.
        let asked = self.online.asked.take().filter(|_| pressed && self.query == text);
        self.online.reset();
        self.online.asked = asked;
        self.leave_palette();
        self.query = text;
        self.search(engine)?;
        // Structured entries and legal citations are read here, even with online actions off.
        let sends = self.disclosure(engine).map(|line| line.token());
        if sends.is_none()
            && (crate::online::lookup_input::pasted_format(self.query.trim_start_matches('\u{feff}').trim()).is_some()
                || crate::online::legal::parse(self.query.trim()).is_some())
        {
            return self.execute_online(engine, PickerActionId::LookupOnline, None);
        }
        // An outside request is never a press, even for the same identifier twice.
        if !pressed {
            if !engine.online_actions_enabled() {
                return self.ask_for_lookup(engine);
            }
            self.online.waiting = sends;
            return Ok(());
        }
        self.run_online(engine, PickerActionId::LookupOnline, disclosed)
    }

    /// Whether the card for no matches stands, with what the lookup sends and its button.
    pub(super) fn offers_lookup_on_card(&self, offered: &[PickerActionId]) -> bool {
        self.opening.ready()
            && self.palette_input().is_none()
            && !self.query.trim().is_empty()
            && self.rows().next().is_none()
            && offered.contains(&PickerActionId::LookupOnline)
    }

    pub(super) fn preview_bibtex(&mut self, engine: &Engine, path: PathBuf) -> Result<(), EngineError> {
        if self.practice || !path.is_absolute() {
            return Err(crate::online::input());
        }
        self.save_turn(engine, Destination::Bibtex { path }, None, &Cancellation::default())
    }

    pub(super) fn confirm_lookup(&mut self, engine: &Engine, confirm: Fingerprint) -> Result<(), EngineError> {
        let destination = self
            .online
            .review
            .as_ref()
            .filter(|review| review.preview.changes.confirm == confirm)
            .map(|review| review.destination.clone())
            .ok_or_else(crate::online::input)?;
        self.save_turn(engine, destination, Some(confirm), &Cancellation::default())
    }

    fn save_turn(
        &mut self,
        engine: &Engine,
        destination: Destination,
        confirm: Option<Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        self.online.follow_up = None;
        self.online.copies = None;
        let lookup = self
            .online
            .lookup
            .as_mut()
            .filter(|lookup| !lookup.saved && !lookup.existing)
            .ok_or_else(crate::online::input)?;
        let request = AddRequest {
            record: lookup.record.clone(),
            destination: destination.clone(),
            pdf: self.online.pdf.clone(),
            confirm,
        };
        let result = engine.call::<methods::AddLookup>(request, cancel)?;
        self.online.review = None;
        self.online.result = None;
        match result.data {
            Added::Preview { preview } => self.online.review = Some(Review::new(destination, preview)),
            Added::Existing { record } => {
                let library = record.id.library.clone();
                lookup.set_saved_record(engine, *record)?;
                lookup.existing = true;
                self.online.result = self.pdf_left_out(engine, &library).map(|text| (text, false));
            }
            Added::Bibtex {
                record,
                undo,
                attachment_saved,
                ..
            } => {
                lookup.set_saved_record(engine, *record)?;
                lookup.saved = true;
                self.online.undo = Some((undo, lookup.item.clone()));
                let id = match attachment_saved {
                    Some(true) => "picker-online-saved-bibtex-pdf",
                    _ => "picker-online-saved-bibtex",
                };
                self.online.result = Some((crate::catalogue::say(self.language, id, &[]), false));
            }
            Added::Zotero {
                item,
                record,
                undo,
                attachment_saved,
            } => {
                if let Some(record) = record {
                    lookup.set_saved_record(engine, *record)?;
                } else {
                    lookup.item = Some(item);
                }
                lookup.saved = true;
                self.online.undo = Some((undo, lookup.item.clone()));
                let id = match attachment_saved {
                    Some(true) => "picker-online-saved-pdf",
                    Some(false) => "picker-online-pdf-failed",
                    None => "picker-online-saved-zotero",
                };
                self.online.result = Some((crate::catalogue::say(self.language, id, &[]), false));
            }
        }
        self.search(engine)
    }

    fn online_turn(
        &mut self,
        engine: &Engine,
        command: PickerActionId,
        pressed: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        use PickerActionId::*;
        let inputs = self.online_inputs(engine);
        let required = crate::online::input;
        let publishing = self.online.publishing.take();
        let check = |value| CheckOnlineRequest {
            target: CheckScope::One { value },
        };
        let (text, copy) = match command {
            LookupOnline => {
                let identifier = inputs.lookup.ok_or_else(required)?;
                if let Some(pdf) = &self.online.pdf_lookup {
                    let record = pdf.read(engine, cancel)?;
                    let found = crate::online::preview_lookup(engine, record, None, None, cancel)?;
                    self.online.pdf_lookup = None;
                    self.palette_highlight = None;
                    self.take_lookup(engine, identifier, found, cancel)?;
                } else {
                    let request = LookupRequest {
                        related: None,
                        identifier: identifier.clone(),
                        pdf: None,
                        cff: None,
                        style: None,
                    };
                    let result = crate::online::picker_lookup(engine, request, pressed, cancel)?.data;
                    self.palette_highlight = None;
                    if let Some(found) = result.found {
                        self.take_lookup(engine, identifier, found, cancel)?;
                    } else {
                        self.online.offered = Some(Offered::new(engine, identifier, result.choices)?);
                        self.search(engine)?;
                    }
                }
                let held = self.online.lookup.as_ref().filter(|lookup| lookup.existing);
                let held = held.and_then(|lookup| lookup.item.as_ref());
                let left_out = held.and_then(|item| self.pdf_left_out(engine, &item.library));
                (left_out, false)
            }
            RetractionCheck => {
                let result =
                    engine.call::<methods::RetractionCheck>(check(inputs.doi.ok_or_else(required)?), cancel)?;
                (result.text, true)
            }
            FindFreeCopy => {
                let (message, copies, settings) =
                    crate::online::picker_copies(engine, inputs.doi.ok_or_else(required)?, self.language, cancel)?;
                self.online.copies = Some(copies);
                self.online.follow_up = settings.then_some(Settings);
                (Some(message), true)
            }
            DeadLinkCheck => {
                let result = engine.call::<methods::DeadLinkCheck>(check(inputs.url.ok_or_else(required)?), cancel)?;
                (result.text, true)
            }
            ArchiveLink | SaveArchiveLink => {
                let url = inputs.url.ok_or_else(required)?;
                // It becomes public, so the person sees the whole address before their yes.
                if command == SaveArchiveLink && publishing.as_ref() != Some(&url) {
                    let text = catalogue::say(self.language, "picker-online-publishes", &[("url", &url)]);
                    self.online.result = Some((text, false));
                    self.online.follow_up = Some(SaveArchiveLink);
                    self.online.publishing = Some(url);
                    return Ok(());
                }
                use crate::abilities::{Answer, Origin, for_link};
                let mut request = crate::request::AbilityRequest::link(for_link().ok_or_else(required)?, url);
                request.publish = command == SaveArchiveLink;
                let result = engine.run_ability(&request, self.language, Origin::Command, cancel)?;
                let Answer::Open { uri, text, .. } = result.value else {
                    return Err(required());
                };
                (Some(text), uri.is_some())
            }
            AddLookupBibtex | AddLookupZotero => {
                let destination = if command == AddLookupBibtex {
                    Destination::Bibtex {
                        path: inputs.bibtex.ok_or_else(required)?,
                    }
                } else {
                    Destination::Zotero { library: None }
                };
                return self.save_turn(engine, destination, None, cancel);
            }
            UndoLookup => {
                let (undo, item) = self.online.undo.clone().ok_or_else(required)?;
                let undone = engine.call::<methods::UndoLookup>(UndoRequest { undo }, cancel)?.data;
                self.online.undo = None;
                self.draft.added.retain(|entry| Some(&entry.row.id) != item.as_ref());
                // An earlier step would put back the reference that just left the library.
                self.undo = None;
                self.redo = None;
                if let Some(lookup) = &mut self.online.lookup
                    && (lookup.saved || lookup.existing && lookup.item == item)
                {
                    lookup.saved = false;
                    lookup.existing = false;
                    lookup.item = None;
                    lookup.snapshot = Some(crate::online::lookup_snapshot(&lookup.record)?);
                }
                self.search(engine)?;
                let mut text = crate::catalogue::say(self.language, "picker-online-undone", &[]);
                if let Some(stays) = crate::catalogue::left(Some(self.language), undone.pdf.as_slice(), &[]) {
                    text = format!("{text} {stays}");
                }
                (Some(text), false)
            }
            SaveCitationKeys => {
                let keys = std::mem::take(&mut self.keyless);
                let saved = engine.save_keys(&keys, cancel);
                // Whatever was saved, the citation is read again with the keys it has now.
                self.forget_preview();
                self.search(engine)?;
                saved?;
                let keys = named_keys(&keys);
                (
                    Some(crate::catalogue::say(
                        self.language,
                        "picker-keys-saved",
                        &[("keys", &keys)],
                    )),
                    false,
                )
            }
            _ => return Err(required()),
        };
        self.online.result = text.map(|text| (text, copy));
        Ok(())
    }
}

impl Lookup {
    fn set_saved_record(&mut self, engine: &Engine, record: Record) -> Result<(), EngineError> {
        self.item = Some(record.id.clone());
        self.snapshot = if engine.snapshot()?.get(&record.id).is_some() {
            None
        } else {
            Some(Arc::new(
                Snapshot::new(vec![LibraryObject::Record(record)]).map_err(|_| crate::online::input())?,
            ))
        };
        Ok(())
    }
}
