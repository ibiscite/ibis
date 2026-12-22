//! Picker intents select from typed identifiers, the highlighted reference or
//! the last lookup result. The picker never performs a request while drawing.
use super::*;
use crate::method::{Row, methods};
use crate::online::{
    AddRequest, AddUndo, Added, AdditionPreview, ArchiveRequest, CheckOnlineRequest, CheckScope, Destination,
    LookupRequest, UndoRequest,
};
use crate::picker::RowDetails;
use ibis_core::contract::Fingerprint;
use ibis_core::contract::picker::{PickerAddition, PickerAdditionReview};
use ibis_core::identifier::Identifier;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Online {
    lookup: Option<Lookup>,
    confirmation: Option<String>,
    pdf: Option<PathBuf>,
    pdf_lookup: Option<Identifier>,
    review: Option<(Destination, AdditionPreview)>,
    undo: Option<(AddUndo, Option<ItemRef>)>,
    result: Option<(String, bool)>,
    /// What the failed result offers: the setting that is off, or trying again.
    follow_up: Option<PickerActionId>,
}

struct Lookup {
    identifier: String,
    record: serde_json::Value,
    snapshot: Option<Arc<Snapshot>>,
    citation: String,
    open_pdf: Option<String>,
    item: Option<ItemRef>,
    existing: bool,
    saved: bool,
}

impl Online {
    pub(super) fn reset(&mut self) {
        self.lookup = None;
        self.pdf = None;
        self.pdf_lookup = None;
        self.dismiss();
    }

    pub(super) fn dismiss(&mut self) {
        self.confirmation = None;
        self.result = None;
        self.follow_up = None;
        self.cancel_preview();
    }

    pub(super) fn cancel_preview(&mut self) {
        self.review = None;
    }

    pub(super) fn lookup(&self) -> Option<&Arc<Snapshot>> {
        self.lookup.as_ref()?.snapshot.as_ref()
    }

    pub(super) fn has_lookup(&self) -> bool {
        self.lookup.is_some()
    }

    pub(super) fn notice(&self, language: Language, offered: &[PickerActionId]) -> Option<PickerNotice> {
        let (text, command) = if self.confirmation.is_some() {
            (
                self.pdf_lookup.as_ref().map_or_else(
                    || crate::catalogue::say(language, "picker-online-confirm-lookup", &[]),
                    |identifier| {
                        crate::catalogue::say(language, "picker-online-confirm-pdf", &[("id", &identifier.value)])
                    },
                ),
                Some(PickerActionId::EnableOnlineLookup),
            )
        } else {
            let (text, copy) = self.result.as_ref()?;
            let command = (!copy
                && self.lookup.as_ref().is_some_and(|lookup| lookup.saved)
                && offered.contains(&PickerActionId::UndoLookup))
            .then_some(PickerActionId::UndoLookup)
            .or(self.follow_up);
            (text.clone(), command)
        };
        Some(PickerNotice {
            id: 0,
            remaining_ms: None,
            text,
            kind: PickerNoticeKind::OnlineResult,
            placement: if command.is_some() || self.result.as_ref().is_some_and(|(_, copy)| !copy) {
                PickerNoticePlacement::Banner
            } else {
                PickerNoticePlacement::Preview
            },
            action: None,
            action_label: None,
            command,
            status: None,
            dismissible: true,
            prompt: None,
            opening: 0,
            assistant_output: None,
        })
    }

    pub(super) fn addition(&self, language: Language, actions: &[PickerAction]) -> Option<PickerAddition> {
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
                .filter(|action| {
                    matches!(
                        action.id,
                        PickerActionId::AddLookupBibtex | PickerActionId::AddLookupZotero
                    ) && action.enabled
                })
                .cloned()
                .collect(),
            review: self.review.as_ref().map(|(_, preview)| PickerAdditionReview {
                changes: preview.changes.clone(),
                target: preview.changes.file.clone(),
                contents: preview.contents.clone(),
                attachment: preview.attachment.clone(),
                attachment_label: words("picker-online-attachment"),
                confirm: preview.changes.confirm.clone(),
                save_label: words("picker-online-confirm-save"),
                cancel_label: words("picker-online-cancel-save"),
            }),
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
        let Some(lookup) = &self.lookup else { return };
        if lookup.identifier != query.trim() {
            return;
        }
        let Some(row) = lookup
            .item
            .as_ref()
            .and_then(|item| snapshot.get(item))
            .or_else(|| lookup.snapshot.as_ref()?.objects().first().map(AsRef::as_ref))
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
        } else {
            Some(catalogue::say(language, "picker-online-not-held", &[]))
        };
        found.sections = vec![PickerSection {
            heading: false,
            kind: PickerSectionKind::Best,
            title,
            rows: vec![row.clone()],
        }];
        found.segments = vec![super::super::PickerSegment {
            row: Some(row),
            complete: false,
            locator: None,
            prefix: None,
            list: None,
            unresolved: false,
        }];
        found.status.retain(|status| status.kind != PickerStatusKind::Citation);
        found.hint = None;
        found.count_label = catalogue::count_in(language, "picker-result-count", 1);
    }
}

struct Inputs {
    lookup: Option<String>,
    doi: Option<String>,
    url: Option<String>,
    bibtex: Option<PathBuf>,
}

impl PickerSession {
    pub(super) fn no_match_actions(&self, actions: &[PickerAction]) -> Vec<PickerAction> {
        actions
            .iter()
            .filter(|action| {
                action.id == PickerActionId::LookupOnline && action.enabled && self.online.confirmation.is_none()
            })
            .cloned()
            .collect()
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
                crate::online::accepts_text(query).then_some(query.to_owned())
            },
            doi,
            url,
            bibtex,
        }
    }

    pub(super) fn offered_online(&self, engine: &Engine) -> Vec<PickerActionId> {
        use PickerActionId::*;
        if self.practice {
            return Vec::new();
        }
        let inputs = self.online_inputs(engine);
        let unsaved = self
            .online
            .lookup
            .as_ref()
            .is_some_and(|lookup| !lookup.saved && !lookup.existing)
            && self.online.review.is_none();
        [
            (
                LookupOnline,
                inputs.lookup.is_some() && self.online.lookup.is_none() && !methods::Lookup::PALETTE.is_empty(),
            ),
            (EnableOnlineLookup, self.awaiting_lookup_consent()),
            (
                RetractionCheck,
                inputs.doi.is_some() && !methods::RetractionCheck::PALETTE.is_empty(),
            ),
            (
                FindFreeCopy,
                inputs.doi.is_some() && !methods::OpenAccess::PALETTE.is_empty(),
            ),
            (
                DeadLinkCheck,
                inputs.url.is_some() && !methods::DeadLinkCheck::PALETTE.is_empty(),
            ),
            (
                ArchiveLink,
                inputs.url.is_some() && !methods::ArchiveLink::PALETTE.is_empty(),
            ),
            (
                SaveArchiveLink,
                inputs.url.is_some() && !methods::ArchiveLink::PALETTE.is_empty(),
            ),
            (AddLookupBibtex, unsaved && inputs.bibtex.is_some()),
            (AddLookupZotero, unsaved),
            (UndoLookup, self.online.undo.is_some()),
            (
                CopyOnlineResult,
                self.online.result.as_ref().is_some_and(|(_, copy)| *copy),
            ),
        ]
        .into_iter()
        .filter_map(|(id, offered)| offered.then_some(id))
        .collect()
    }

    pub(super) fn run_online(&mut self, engine: &Engine, command: PickerActionId) -> Result<(), EngineError> {
        let confirmed = command == PickerActionId::EnableOnlineLookup;
        let command = if confirmed {
            if !self.awaiting_lookup_consent() {
                return Err(crate::online::input());
            }
            PickerActionId::LookupOnline
        } else {
            command
        };
        if self.practice || !PickerActionId::ONLINE.contains(&command) || command == PickerActionId::CopyOnlineResult {
            return Err(ErrorCode::BadInput.into());
        }
        if command == PickerActionId::LookupOnline
            && (self.online.pdf.is_some() && !confirmed
                || !engine.online_actions_enabled()
                    && crate::online::legal::parse(self.reference_query().trim()).is_none())
        {
            self.online.confirmation = Some(self.online_inputs(engine).lookup.ok_or_else(crate::online::input)?);
            return Ok(());
        }
        self.online.confirmation = None;
        self.online.follow_up = None;
        let cancel = Cancellation::default();
        if let Err(error) = self.online_turn(engine, command, &cancel) {
            let text = catalogue::message_in(self.language, &error.recovery_info().message, catalogue::Audience::App);
            self.online.result = Some((text, false));
            self.online.follow_up = match error.reason {
                Some(ErrorReason::OnlineActionsOff | ErrorReason::OnlineServiceOff) => Some(PickerActionId::Settings),
                Some(ErrorReason::OnlineOffline | ErrorReason::OnlineLimited | ErrorReason::OnlineService) => {
                    Some(command)
                }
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
        self.palette_from_key = false;
        self.query = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("PDF")
            .to_owned();
        let cancel = Cancellation::default();
        let local = crate::online::local_pdf_reference(engine, &path, &cancel)?;
        let result = crate::online::preview_lookup(engine, local.record, None, None, &cancel)?;
        let existing = local.existing.as_ref().map(|record| record.id.clone());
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
            item: existing,
            saved: false,
        });
        self.online.pdf = Some(path);
        self.online.pdf_lookup = local.lookup;
        if self.online.pdf_lookup.is_some() {
            self.online.confirmation = Some(self.query.trim().to_owned());
        }
        self.search(engine)
    }

    pub(super) fn lookup_text(&mut self, engine: &Engine, text: String) -> Result<(), EngineError> {
        if self.practice || !accepts_query(&text) || !crate::online::accepts_text(&text) {
            return Err(crate::online::input());
        }
        self.online.reset();
        self.palette_from_key = false;
        self.query = text;
        self.search(engine)?;
        self.run_online(engine, PickerActionId::LookupOnline)
    }

    pub(super) fn preview_bibtex(&mut self, engine: &Engine, path: PathBuf) -> Result<(), EngineError> {
        if self.practice || !path.is_absolute() {
            return Err(crate::online::input());
        }
        self.save_turn(engine, Destination::Bibtex { path }, None, &Cancellation::default())
    }

    pub(super) fn confirm_lookup(&mut self, engine: &Engine, confirm: Fingerprint) -> Result<(), EngineError> {
        let Some((destination, preview)) = &self.online.review else {
            return Err(crate::online::input());
        };
        if preview.changes.confirm != confirm {
            return Err(crate::online::input());
        }
        self.save_turn(engine, destination.clone(), Some(confirm), &Cancellation::default())
    }

    fn save_turn(
        &mut self,
        engine: &Engine,
        destination: Destination,
        confirm: Option<Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        self.online.follow_up = None;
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
            Added::Preview { preview } => self.online.review = Some((destination, preview)),
            Added::Existing { record } => {
                lookup.set_saved_record(engine, *record)?;
                lookup.existing = true;
            }
            Added::Bibtex { record, undo, .. } => {
                lookup.set_saved_record(engine, *record)?;
                lookup.saved = true;
                self.online.undo = Some((undo, lookup.item.clone()));
                self.online.result = Some((
                    crate::catalogue::say(self.language, "picker-online-saved-bibtex", &[]),
                    false,
                ));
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
        cancel: &Cancellation,
    ) -> Result<(), EngineError> {
        use PickerActionId::*;
        let inputs = self.online_inputs(engine);
        let required = crate::online::input;
        let check = |value| CheckOnlineRequest {
            target: CheckScope::One { value },
        };
        let (text, copy) = match command {
            LookupOnline => {
                let identifier = inputs.lookup.ok_or_else(required)?;
                let request = LookupRequest {
                    related: None,
                    identifier: self
                        .online
                        .pdf_lookup
                        .as_ref()
                        .map_or_else(|| identifier.clone(), |id| format!("{}:{}", id.kind, id.value)),
                    pdf: None,
                    style: None,
                };
                let result = engine.call::<methods::Lookup>(request, cancel)?;
                self.online.pdf_lookup = None;
                // Whether the person already has this work, by the same rule a save uses, so the
                // result says so before they think of adding it.
                let held = engine
                    .snapshot()
                    .ok()
                    .zip(result.data.record.as_object())
                    .and_then(|(library, fields)| crate::write::held(library.objects(), fields))
                    .map(|record| record.id);
                let snapshot = match held {
                    Some(_) => None,
                    None => Some(crate::online::lookup_snapshot(&result.data.record)?),
                };
                self.online.lookup = Some(Lookup {
                    identifier,
                    record: result.data.record,
                    snapshot,
                    citation: result.data.citation,
                    open_pdf: result.data.open_pdf,
                    existing: held.is_some(),
                    item: held,
                    saved: false,
                });
                self.search(engine)?;
                (None, false)
            }
            RetractionCheck => {
                let result =
                    engine.call::<methods::RetractionCheck>(check(inputs.doi.ok_or_else(required)?), cancel)?;
                (result.text, true)
            }
            FindFreeCopy => {
                let result = engine.call::<methods::OpenAccess>(check(inputs.doi.ok_or_else(required)?), cancel)?;
                (result.text, true)
            }
            DeadLinkCheck => {
                let result = engine.call::<methods::DeadLinkCheck>(check(inputs.url.ok_or_else(required)?), cancel)?;
                (result.text, true)
            }
            ArchiveLink | SaveArchiveLink => {
                let request = ArchiveRequest {
                    url: inputs.url.ok_or_else(required)?,
                    save: command == SaveArchiveLink,
                };
                let result = engine.call::<methods::ArchiveLink>(request, cancel)?;
                (result.text, result.data.snapshot_url.is_some())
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
                engine.call::<methods::UndoLookup>(UndoRequest { undo }, cancel)?;
                self.online.undo = None;
                self.added.retain(|entry| Some(&entry.row.id) != item.as_ref());
                if let Some(lookup) = &mut self.online.lookup
                    && (lookup.saved || lookup.existing && lookup.item == item)
                {
                    lookup.saved = false;
                    lookup.existing = false;
                    lookup.item = None;
                    lookup.snapshot = Some(crate::online::lookup_snapshot(&lookup.record)?);
                }
                self.search(engine)?;
                (
                    Some(crate::catalogue::say(self.language, "picker-online-undone", &[])),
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
