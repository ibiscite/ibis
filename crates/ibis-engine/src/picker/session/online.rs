//! Picker intents select from typed identifiers, the highlighted reference or
//! the last lookup result. The picker never performs a request while drawing.
use super::*;
use crate::method::{Row, methods};
use crate::online::{
    AddRequest, Added, ArchiveRequest, BibUndo, CheckOnlineRequest, CheckScope, Destination, LookupRequest, UndoRequest,
};
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Online {
    record: Option<serde_json::Value>,
    undo: Option<(PathBuf, BibUndo)>,
    result: Option<(String, bool)>,
}

impl Online {
    pub(super) fn dismiss(&mut self) {
        self.record = None;
        self.result = None;
    }

    pub(super) fn notice(&self) -> Option<PickerNotice> {
        let (text, _) = self.result.as_ref()?;
        Some(PickerNotice {
            text: text.clone(),
            kind: PickerNoticeKind::OnlineResult,
            action: None,
            action_label: None,
            command: None,
            status: None,
            dismissible: true,
            prompt: None,
            opening: 0,
        })
    }
}

struct Inputs {
    lookup: Option<String>,
    doi: Option<String>,
    url: Option<String>,
    bibtex: Option<PathBuf>,
}

impl PickerSession {
    fn online_inputs(&self, engine: &Engine) -> Inputs {
        let query = self.query.trim();
        let snapshot = self.highlight.as_ref().and_then(|_| engine.snapshot().ok());
        let record = snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.get(self.highlight.as_ref()?))
            .and_then(|item| match &item.object {
                LibraryObject::Record(record) => Some(record),
                _ => None,
            });
        let doi = ibis_core::identifier::public_doi(query).or_else(|| {
            let record = record?;
            ["DOI", "URL"]
                .into_iter()
                .find_map(|field| ibis_core::identifier::public_doi(record.csl.get(field)?.as_str()?))
        });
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
            lookup: crate::online::lookup_identifier(query).then(|| query.to_owned()),
            doi,
            url,
            bibtex,
        }
    }

    pub(super) fn online_actions(&self, engine: &Engine) -> Vec<PickerAction> {
        use PickerActionId::*;
        if self.practice {
            return Vec::new();
        }
        let inputs = self.online_inputs(engine);
        [
            (
                LookupOnline,
                inputs.lookup.is_some() && !methods::Lookup::PALETTE.is_empty(),
            ),
            (
                RetractionCheck,
                inputs.doi.is_some() && !methods::RetractionCheck::PALETTE.is_empty(),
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
            (AddLookupBibtex, self.online.record.is_some() && inputs.bibtex.is_some()),
            (AddLookupZotero, self.online.record.is_some()),
            (UndoLookup, self.online.undo.is_some()),
            (
                CopyOnlineResult,
                self.online.result.as_ref().is_some_and(|(_, copy)| *copy),
            ),
        ]
        .into_iter()
        .filter(|(_, offered)| *offered)
        .map(|(id, _)| PickerAction {
            id,
            label: word(self.language, crate::keys::label_id(id), &[]),
            group: Some(word(self.language, "settings-online-actions", &[])),
            enabled: true,
            refusal: None,
            keys: Vec::new(),
        })
        .collect()
    }

    pub(super) fn run_online(&mut self, engine: &Engine, command: PickerActionId) -> Result<(), EngineError> {
        if self.practice || !PickerActionId::ONLINE.contains(&command) || command == PickerActionId::CopyOnlineResult {
            return Err(ErrorCode::BadInput.into());
        }
        let cancel = Cancellation::default();
        if let Err(error) = self.online_turn(engine, command, &cancel) {
            let text = catalogue::message_in(self.language, &error.recovery_info().message, catalogue::Audience::App);
            self.online.result = Some((text, false));
        }
        Ok(())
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
                let request = LookupRequest {
                    identifier: inputs.lookup.ok_or_else(required)?,
                    style: None,
                };
                let result = engine.call::<methods::Lookup>(request, cancel)?;
                self.online.record = Some(result.data.record);
                (result.text, true)
            }
            RetractionCheck => {
                let result =
                    engine.call::<methods::RetractionCheck>(check(inputs.doi.ok_or_else(required)?), cancel)?;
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
                let record = self.online.record.clone().ok_or_else(required)?;
                let destination = if command == AddLookupBibtex {
                    Destination::Bibtex {
                        path: inputs.bibtex.clone().ok_or_else(required)?,
                    }
                } else {
                    Destination::Zotero {}
                };
                let result = engine.call::<methods::AddLookup>(AddRequest { record, destination }, cancel)?;
                if let Added::Bibtex { undo, .. } = result.data
                    && let Some(path) = inputs.bibtex
                {
                    self.online.undo = Some((path, undo));
                    let _ = engine.reload_files(None, cancel);
                }
                self.online.record = None;
                (result.text, false)
            }
            UndoLookup => {
                let (path, undo) = self.online.undo.clone().ok_or_else(required)?;
                let result = engine.call::<methods::UndoLookup>(UndoRequest { path, undo }, cancel)?;
                self.online.undo = None;
                let _ = engine.reload_files(None, cancel);
                (result.text, false)
            }
            _ => return Err(required()),
        };
        self.online.result = text.map(|text| (text, copy));
        Ok(())
    }
}
