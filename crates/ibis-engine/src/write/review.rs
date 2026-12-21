//! The local shell reviews additions by their journal IDs. It can never
//! target a reference merely by passing an item ID or a citation key.

use super::*;
use ibis_core::contract::Language;
use ibis_core::contract::system_actions::{
    AiAddition, AiAdditionConfirmation, AiAdditionDecision, AiAdditionReceipt, AiAdditionState,
};

impl Proposals {
    pub fn reject(&self, id: &str, cancel: &Cancellation) -> Result<Proposal, WriteError> {
        let _lock = self.lock()?;
        if self.get(id)?.status != Status::Pending {
            return Err(WriteProblem::Decided.into());
        }
        cancelled(cancel)?;
        self.decide(id, Status::Rejected)
    }

    /// A process may stop between publishing to the library and settling the
    /// journal. Resolve only entries in that interval, under the write lock.
    pub(super) fn recover(
        &self,
        mut entries: Vec<Proposal>,
        settings: &Path,
        zotero_root: &str,
    ) -> Result<Vec<Proposal>, WriteError> {
        for proposal in &mut entries {
            if proposal.status == Status::Pending && proposal.source.is_none() {
                proposal.status = Status::Rejected;
                self.save(proposal)?;
                continue;
            }
            if proposal.status != Status::Writing {
                continue;
            }
            let published = match (&proposal.target, proposal.receipt.as_ref()) {
                (Destination::Bibtex { file, .. }, Some(Receipt::Bibtex { key, entry, .. })) => bib::read(&file.path)
                    .and_then(|text| {
                        let file = BibFile::read(&text).map_err(bib::problem)?;
                        Ok(file
                            .entry(key)
                            .is_ok_and(|current| Fingerprint::of_bytes(current.text().as_bytes()) == *entry))
                    }),
                (Destination::Zotero { route, zotero, .. }, Some(Receipt::Zotero { key, version, .. })) => {
                    // Absence cannot disprove a delayed commit. A later edit
                    // must never become our version for Undo.
                    if !matches!(zotero::existing(settings,zotero_root, route, *zotero, key), Ok(Some(seen)) if seen == *version)
                    {
                        continue;
                    }
                    Ok(true)
                }
                _ => continue,
            };
            let Ok(published) = published else { continue };
            if published {
                proposal.status = if proposal.source.is_some() {
                    Status::Applied
                } else {
                    Status::Kept
                };
            } else {
                proposal.receipt = None;
                proposal.status = Status::Rejected;
            }
            self.save(proposal)?;
        }
        Ok(entries)
    }
}

pub(crate) fn state(settings_path: &Path, language: Language, offset: usize) -> Result<AiAdditionState, WriteError> {
    let store = Proposals::beside(settings_path);
    let entries = store.list()?;
    let entries = if entries.iter().any(|proposal| {
        proposal.status == Status::Writing || proposal.status == Status::Pending && proposal.source.is_none()
    }) {
        let _lock = store.lock()?;
        store.recover(
            store.list()?,
            settings_path,
            &zotero::root(ibis_sources::zotero_source::DEFAULT_PORT),
        )?
    } else {
        entries
    };
    let loaded = settings::load(settings_path);
    let saved = loaded.cites().ok();
    let word = |id, vars: &[(&str, &str)]| crate::catalogue::text_in(language, id, None, vars).unwrap_or_default();
    const PAGE: usize = 100;
    let applied = entries
        .iter()
        .filter(|proposal| proposal.status == Status::Applied && proposal.source.is_some());
    let count = applied.clone().count();
    let offset = (offset.min(count.saturating_sub(1)) / PAGE) * PAGE;
    let unreviewed = applied
        .skip(offset)
        .take(PAGE)
        .filter_map(|proposal| {
            let source = proposal.source.as_ref()?;
            Some(AiAddition {
                id: proposal.id.clone(),
                title: clean_label(proposal.title()),
                app: source.name.clone(),
                library: proposal.target.name().to_owned(),
            })
        })
        .collect();
    let confirmation = entries
        .iter()
        .rev()
        .filter(|proposal| proposal.status == Status::Pending)
        .find_map(|proposal| {
            let source = proposal.source.as_ref()?;
            permission(saved, &source.app).ok()?;
            let reason = proposal
                .unverified
                .map_or_else(|| word("ai-add-verified", &[]), |reason| reason.message(language));
            let title = clean_label(proposal.title());
            Some(AiAdditionConfirmation {
                id: proposal.id.clone(),
                title: word("ai-add-confirm-title", &[("app", &source.name)]),
                explanation: word(
                    "ai-add-confirm-message",
                    &[
                        ("reference", &title),
                        ("library", proposal.target.name()),
                        ("reason", &reason),
                    ],
                ),
            })
        });
    let receipt = entries
        .iter()
        .rev()
        .filter(|proposal| proposal.status == Status::Applied && !proposal.notified)
        .find_map(|proposal| {
            let source = proposal.source.as_ref()?;
            let fields = CitableFields::new(proposal.fields.clone());
            let author = ["author", "editor"]
                .iter()
                .find_map(|role| fields.names(role).first())
                .and_then(|name| name.family.as_deref().or(name.literal.as_deref()));
            let year = Identity::read(|field| proposal.fields.get(field), vec![]).year;
            let reference = match (author, year) {
                (Some(author), Some(year)) => format!("{author} {year}"),
                (Some(author), None) => author.to_owned(),
                _ => clean_label(proposal.title()),
            };
            Some(AiAdditionReceipt {
                id: proposal.id.clone(),
                text: word("ai-add-receipt", &[("app", &source.name), ("reference", &reference)]),
            })
        });
    Ok(AiAdditionState {
        label: crate::catalogue::counted_in(language, "ai-add-review-count", &[], &[("count", count)])
            .unwrap_or_default(),
        count,
        previous: offset.checked_sub(PAGE),
        next: (offset + PAGE < count).then_some(offset + PAGE),
        unreviewed,
        confirmation,
        receipt,
        authorize_zotero: saved
            .is_some_and(|settings| matches!(settings.portable.library, Some(settings::LibrarySetting::Zotero(_)))),
    })
}

pub(crate) fn authorize_zotero(_settings: &Path) -> Result<(), WriteError> {
    zotero::authorize()
}

impl Engine {
    pub(crate) fn review_ai_addition(
        &self,
        settings: &Path,
        decision: AiAdditionDecision,
        cancel: &Cancellation,
    ) -> Result<(), WriteError> {
        use AiAdditionDecision::*;
        let store = Proposals::beside(settings);
        cancelled(cancel)?;
        if let DontAdd { id } = &decision {
            store.reject(id, cancel)?;
            return Ok(());
        }
        let _lock = store.lock()?;
        match decision {
            Add { id } => {
                let mut proposal = store.get(&id)?;
                if proposal.status != Status::Pending || proposal.source.is_none() {
                    return Err(WriteProblem::Decided.into());
                }
                let result = (|| {
                    permit_commit(settings, &proposal, |_| Ok(()))?;
                    let identity = Identity::new(&proposal.fields);
                    match self.plan_add(settings, &proposal, &identity, None, cancel)? {
                        Planned::New(plan) => self
                            .commit_add(settings, &store, &mut proposal, *plan, cancel)
                            .map(|_| ()),
                        Planned::Existing(_) => Err(WriteProblem::AlreadyInLibrary.into()),
                    }
                })();
                if result.is_err() && proposal.status == Status::Pending {
                    store.decide(&id, Status::Rejected)?;
                }
                result
            }
            Keep { id } => {
                if store.get(&id)?.status == Status::Applied {
                    store.decide(&id, Status::Kept)?;
                }
                Ok(())
            }
            KeepAll {} => {
                for proposal in store
                    .list()?
                    .into_iter()
                    .filter(|proposal| proposal.status == Status::Applied)
                {
                    store.decide(&proposal.id, Status::Kept)?;
                }
                Ok(())
            }
            Remove { id } => {
                if store.get(&id)?.source.is_none() {
                    return Err(WriteProblem::Decided.into());
                }
                self.remove_addition(settings, &store, &id, cancel).map(|_| ())
            }
            Acknowledge { id } => {
                let mut proposal = store.get(&id)?;
                if !proposal.notified {
                    proposal.notified = true;
                    store.save(&proposal)?;
                }
                Ok(())
            }
            DontAdd { .. } => unreachable!("handled before taking the lock"),
        }
    }

    /// Undo one addition the person made, by its journal id.
    pub(crate) fn undo_addition(
        &self,
        settings: &Path,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<Proposal, WriteError> {
        let store = Proposals::beside(settings);
        cancelled(cancel)?;
        let _lock = store.lock()?;
        self.remove_addition(settings, &store, id, cancel)
    }

    /// The one undo of an addition: take out exactly what its receipt names,
    /// while it is unchanged. The caller holds the store's writer lock.
    fn remove_addition(
        &self,
        settings: &Path,
        store: &Proposals,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<Proposal, WriteError> {
        let proposal = store.get(id)?;
        if !matches!(proposal.status, Status::Applied | Status::Kept) {
            return Err(WriteProblem::Decided.into());
        }
        match (&proposal.target, proposal.receipt.as_ref()) {
            (Destination::Bibtex { file, .. }, Some(receipt @ Receipt::Bibtex { .. })) => {
                bib::remove_appended(store, file, receipt, cancel)?;
            }
            (
                Destination::Zotero { zotero, route, .. },
                Some(Receipt::Zotero {
                    key,
                    version,
                    attachment,
                    attachment_version,
                }),
            ) => {
                zotero::connect(settings, &self.zotero_root(), route, *zotero)?.remove(
                    *zotero,
                    key,
                    *version,
                    attachment.as_deref().zip(*attachment_version),
                )?;
            }
            _ => return Err(WriteProblem::Invalid.into()),
        }
        let undone = store.decide(id, Status::Undone)?;
        let _ = self.reload_files(Some(proposal.target.library()), &Cancellation::default());
        Ok(undone)
    }
}
