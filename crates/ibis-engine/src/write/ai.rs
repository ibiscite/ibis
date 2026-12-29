//! The local shell reviews additions by their journal IDs. It can never
//! target a reference merely by passing an item ID or a citation key.

use super::*;
use crate::abilities::changes::{self as asked, Decision};
use crate::logbook::waiting::Became;
use ibis_core::contract::Language;
use ibis_core::contract::system_actions::{
    AiAddition, AiAdditionConfirmation, AiAdditionDecision, AiAdditionReceipt, AiAdditionState, AiReviewChoice,
};
use ibis_core::summary::full_date_text;
use std::collections::BTreeMap;

impl Engine {
    /// Configuration may nominate an open library.
    /// The application name in an MCP message never grants write access.
    pub fn add_from_ai(
        &self,
        settings_path: &Path,
        app: Option<&str>,
        claimed_name: &str,
        request: AddReference,
        cancel: &Cancellation,
    ) -> Result<Proposal, WriteError> {
        cancelled(cancel)?;
        let app = app.unwrap_or(agent_access::MANUAL);
        let loaded = settings::load(settings_path);
        let saved = loaded.cites().ok();
        permission(saved, app)?;
        let source = source(Some(app), claimed_name);
        let target = self.add_destination(settings_path, request.library.as_ref())?;
        let explicit = request.identifier;
        let fields = checked_fields(request.fields)?;
        let engine = self.clone().with_online_settings(settings_path.to_path_buf());
        let (fields, unverified) =
            resolve(&engine, fields, explicit.as_deref(), cancel).map_err(|error| match explicit.as_deref() {
                // Without an answer from the service, the library still knows its own.
                Some(id) if error.kind != WriteProblem::Cancelled && self.holds(target.library(), id) => {
                    WriteProblem::AlreadyInLibrary.into()
                }
                _ => error,
            })?;
        let proposal = Proposal {
            ibis_proposal: FORMAT,
            question: None,
            id: String::new(),
            created_ms: 0,
            source: Some(source),
            target,
            fields,
            edit: None,
            preferred_key: None,
            unverified,
            status: Status::Pending,
            decided_ms: None,
            receipt: None,
            notified: false,
        };
        self.submit_add(settings_path, proposal, cancel)
    }

    /// Whether a reference in `library` states this identifier. An ISBN can be
    /// a chapter's, so it doesn't settle which work it is.
    fn holds(&self, library: &LibraryId, identifier: &str) -> bool {
        let Some(id) = identifier::parse_asked(identifier).filter(|id| id.kind != "isbn") else {
            return false;
        };
        let work = id.of_work();
        let version = identifier::arxiv_version_asked(&id);
        self.snapshot().is_ok_and(|snapshot| {
            let own = snapshot
                .objects()
                .iter()
                .filter(|row| row.object.id().library == *library);
            own.filter_map(|row| row.object.as_record()).any(|record| {
                let held = Identity::of(record);
                held.ids.contains(&work) && (held.version == version || article_doi(&id))
            })
        })
    }

    pub(crate) fn add_verified_citation(
        &self,
        settings_path: &Path,
        library: &LibraryId,
        identifier: &str,
        cancel: &Cancellation,
    ) -> Result<(), WriteError> {
        let engine = self.clone().with_online_settings(settings_path.to_path_buf());
        let (fields, _) = resolve(&engine, Map::new(), Some(identifier), cancel)?;
        let proposal = Proposal::by_person(self.add_destination(settings_path, Some(library))?, fields);
        self.submit_add(settings_path, proposal, cancel)?;
        Ok(())
    }
}

impl Proposals {
    pub fn reject(&self, id: &str, cancel: &Cancellation) -> Result<Proposal, WriteError> {
        let _lock = self.lock()?;
        if self.get(id)?.status != Status::Pending {
            return Err(WriteProblem::Decided.into());
        }
        cancelled(cancel)?;
        self.decide(id, Status::Rejected)
    }

    /// Bring a request in line with its change to the library's file, whose own
    /// record is settled first and says whether that stands.
    pub(crate) fn follow_change(
        &self,
        proposal: &mut Proposal,
        known: &BTreeMap<Fingerprint, bool>,
    ) -> Result<(), WriteError> {
        let book = self.logbook();
        if proposal.status == Status::Writing
            && proposal.change().is_none()
            && let Some(made) = book.made_for(&proposal.question())
        {
            proposal.changed(&made);
        }
        let Destination::Bibtex { file, .. } = &proposal.target else {
            return Ok(());
        };
        let whole = proposal.change().and_then(|named| known.get(named));
        if whole.is_none()
            && let Some(record) = proposal.change().and_then(|id| book.record(id))
        {
            use crate::logbook::State;
            if record.states.iter().flatten().any(|state| {
                matches!(state, State::Started | State::Planned | State::TakingBack)
                    || (*state == State::Unknown && proposal.status == Status::Writing)
            }) {
                return Ok(());
            }
        }
        match proposal.status {
            Status::Writing if whole == Some(&true) => {
                // An edit of what someone changed since is the person's by now.
                let theirs = proposal.edit.is_some()
                    && !(proposal.change()).is_some_and(|named| undo::still_undoes(self, &file.path, named));
                proposal.status = if theirs { Status::Kept } else { proposal.written() };
            }
            Status::Writing if whole.is_none() => proposal.unwritten(),
            Status::Applied | Status::Kept if proposal.change().is_some() && whole.is_none() => {
                // Its Undo is over: done, or something else came in between.
                let Ok(text) = bib::read(&file.path) else { return Ok(()) };
                let Ok(bib) = BibFile::for_adding(&text) else {
                    return Ok(());
                };
                let there = proposal.edit_stands(&bib).unwrap_or_else(|| {
                    let key = proposal.receipt.as_ref().and_then(Receipt::bibtex_key);
                    key.is_some_and(|key| bib.key_taken(key))
                });
                proposal.status = if there { Status::Kept } else { Status::Undone };
                if let Some(Receipt::Bibtex { change, .. }) = &mut proposal.receipt {
                    *change = None;
                }
            }
            _ => return Ok(()),
        }
        self.save(proposal)
    }

    /// A process may stop between publishing to the library and settling the
    /// journal. Resolve only entries in that interval, under the write lock.
    pub(super) fn recover(
        &self,
        mut entries: Vec<Proposal>,
        settings: &Path,
        zotero_root: &str,
    ) -> Result<Vec<Proposal>, WriteError> {
        let known = undo::known(self);
        for proposal in &mut entries {
            if proposal.status == Status::Pending && proposal.source.is_none() {
                proposal.status = Status::Rejected;
                self.save(proposal)?;
                continue;
            }
            if matches!(proposal.target, Destination::Bibtex { .. }) {
                self.follow_change(proposal, &known)?;
                continue;
            }
            let (Destination::Zotero { route, zotero, .. }, Some(Receipt::Zotero { key, version, .. })) =
                (&proposal.target, &proposal.receipt)
            else {
                continue;
            };
            if !proposal.broke_off() {
                continue;
            }
            let asked = proposal.source.is_some();
            proposal.status = match zotero::existing(settings, zotero_root, route, *zotero, key) {
                Ok(Some(seen)) if seen == *version => {
                    self.logbook()
                        .received(&proposal.question(), proposal.target.library(), key)?;
                    proposal.written()
                }
                // Absence cannot disprove a delayed commit, so the next
                // try takes the same key. An AI app's request waits for
                // the person again.
                Ok(None) if asked && proposal.status == Status::Writing => Status::Pending,
                // A later edit must never become our version for Undo.
                // What an AI app added is the person's by then.
                Ok(Some(_)) if asked => Status::Kept,
                // It came, and is in the bin.
                Err(error) if error.kind() == WriteProblem::Changed => Status::Undone,
                _ => continue,
            };
            self.save(proposal)?;
        }
        Ok(entries)
    }
}

/// A reference an AI app added, where it was put.
pub(crate) struct Added {
    pub proposal: String,
    /// Which app added it, and whether it could be checked.
    pub detail: String,
    pub verified: bool,
    pub library: LibraryId,
    /// Its citation key in a file, or its item key in Zotero.
    pub key: String,
}

impl Proposals {
    /// The additions nobody has kept or removed yet, newest first. Reads the
    /// journal only: a list never settles or writes anything.
    pub(crate) fn to_review(&self, language: Language) -> Vec<Added> {
        let entries = self.list().unwrap_or_default();
        let waiting = entries.into_iter().filter(|entry| entry.is_applied_addition());
        waiting
            .filter_map(|entry| {
                let verified = verified(&entry);
                let detail = format!("{} · {}", entry.source.as_ref()?.name, reason(&entry, language));
                let key = match entry.receipt? {
                    Receipt::Bibtex { key, .. } | Receipt::Zotero { key, .. } => key,
                };
                Some(Added {
                    proposal: entry.id,
                    detail,
                    verified,
                    library: entry.target.library().clone(),
                    key,
                })
            })
            .collect()
    }

    /// How many requests have their own review row outside the library records.
    pub(crate) fn to_confirm(&self) -> usize {
        let entries = self.list().unwrap_or_default();
        let asked = self.logbook().waiting();
        entries.iter().filter(|entry| entry.awaits_confirmation()).count()
            + asked
                .iter()
                .filter(|(_, asked)| asked.became == Became::Undecided)
                .count()
    }
}

impl Proposal {
    fn is_applied_addition(&self) -> bool {
        self.edit.is_none() && self.status == Status::Applied && self.source.is_some()
    }

    /// The request of an app that may no longer ask can still be declined, an applied edit undone.
    pub(crate) fn awaits_confirmation(&self) -> bool {
        self.source.is_some()
            && (self.status == Status::Pending || self.edit.is_some() && self.status == Status::Applied)
    }
}

const PAGE: usize = 100;

fn verified(proposal: &Proposal) -> bool {
    proposal.is_applied_addition() && proposal.unverified.is_none()
}

fn reason(proposal: &Proposal, language: Language) -> String {
    proposal.unverified.map_or_else(
        || crate::catalogue::text_in(language, "ai-add-verified", None, &[]).unwrap_or_default(),
        |reason| reason.message(language),
    )
}

fn evidence(proposal: &Proposal) -> String {
    let fields = CitableFields::new(proposal.fields.clone());
    let author = ["author", "editor"]
        .iter()
        .find_map(|role| fields.names(role).first())
        .and_then(|name| name.family.as_deref().or(name.literal.as_deref()))
        .map(clean_label);
    let year = Identity::read(|field| proposal.fields.get(field), vec![]).year;
    let identifier = ["DOI", "ISBN", "PMID"]
        .iter()
        .find_map(|key| proposal.fields.get(*key)?.as_str())
        .map(clean_label);
    let wikidata = fields
        .plain()
        .get("wikidata")
        .and_then(Value::as_str)
        .map(str::to_owned);
    [author, year.map(|year| year.to_string()), identifier, wikidata]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// What else an addition would write, which its title line does not say.
fn other_fields(proposal: &Proposal) -> String {
    let text = |value: &Value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Object(_) => full_date_text(Some(value)),
        _ => None,
    };
    let person = |name: &Value| {
        let part = |key| name.get(key).and_then(text);
        let whole = [
            part("given"),
            part("dropping-particle"),
            part("non-dropping-particle"),
            part("family"),
            part("suffix"),
            part("literal"),
        ];
        whole.into_iter().flatten().collect::<Vec<_>>().join(" ")
    };
    let mut fields = proposal.fields.clone();
    if proposal.source.is_some() {
        // In Zotero the mark is the only tag.
        if matches!(proposal.target, Destination::Zotero { .. }) {
            fields.remove("keyword");
        }
        mark(&mut fields);
    }
    fields
        .iter()
        .filter(|(name, _)| !matches!(name.as_str(), "id" | "title" | "wikidata"))
        .filter_map(|(name, value)| {
            let value = match value {
                Value::Array(people) => people
                    .iter()
                    .map(|name| match name {
                        Value::Object(_) => person(name),
                        name => text(name).unwrap_or_default(),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                value => text(value)?,
            };
            (!value.is_empty()).then(|| format!("\n{name}: {value}"))
        })
        .collect()
}

pub(crate) fn state(settings_path: &Path, language: Language, offset: usize) -> Result<AiAdditionState, WriteError> {
    state_with_pending(settings_path, language, offset).map(|(state, _)| state)
}

pub(crate) fn state_with_pending(
    settings_path: &Path,
    language: Language,
    offset: usize,
) -> Result<(AiAdditionState, usize), WriteError> {
    review_page(settings_path, language, offset, zotero::authorized)
}

fn review_page(
    settings_path: &Path,
    language: Language,
    offset: usize,
    authorized: impl FnOnce() -> bool,
) -> Result<(AiAdditionState, usize), WriteError> {
    let store = Proposals::beside(settings_path);
    store.settle();
    let entries = store.list()?;
    let known = undo::known(&store);
    let entries = if entries.iter().any(|proposal| {
        proposal.status == Status::Writing
            || proposal.broke_off()
            || proposal.change().is_some_and(|named| !known.contains_key(named))
            || proposal.status == Status::Pending && proposal.source.is_none()
    }) {
        let store = store.lock()?;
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

    let applied = entries.iter().filter(|proposal| proposal.is_applied_addition());
    let applied_count = applied.clone().count();
    let offset = (offset.min(applied_count.saturating_sub(1)) / PAGE) * PAGE;
    let mut ids = Vec::new();
    let mut unreviewed: Vec<_> = applied
        .skip(offset)
        .take(PAGE)
        .filter_map(|proposal| {
            let source = proposal.source.as_ref()?;
            if verified(proposal) {
                ids.push(proposal.id.clone());
            }
            let reason = reason(proposal, language);
            let detail = [
                source.name.as_str(),
                &proposal.target.place(),
                &evidence(proposal),
                &reason,
            ]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            Some(AiAddition {
                id: proposal.id.clone(),
                title: clean_label(proposal.title()),
                detail,
            })
        })
        .collect();
    let selected = std::cell::LazyCell::new(|| saved.and_then(agent_access::edit_library));
    let mut confirmations: Vec<_> = entries
        .iter()
        .rev()
        .filter(|proposal| proposal.awaits_confirmation())
        .filter_map(|proposal| {
            let source = proposal.source.as_ref()?;
            let id = proposal.id.clone();
            let choice = |label, decision| AiReviewChoice {
                label: word(label, &[]),
                decision,
            };
            if let Some(edit) = &proposal.edit {
                use AiAdditionDecision::*;
                let applied = proposal.status == Status::Applied;
                let mut choices = vec![];
                let here = selected.as_ref() == Some(proposal.target.library());
                if applied {
                    if here {
                        choices.push(choice("picker-undo", UndoEdit { id: id.clone() }));
                    }
                    choices.push(choice("ai-add-keep", Keep { id: id.clone() }));
                } else {
                    choices.push(choice("ai-edit-decline", DontAdd { id: id.clone() }));
                    if here
                        && saved.and_then(|s| agent_access::edit_grant(s, &source.app))
                            == Some(proposal.target.library())
                        && let Some(confirm) = proposal.edit_confirm()
                    {
                        choices.push(choice(
                            "ai-edit-apply",
                            ApplyEdit {
                                id: id.clone(),
                                confirm,
                            },
                        ));
                    }
                }
                let title = if applied { "ai-edit-applied" } else { "ai-edit-title" };
                return Some(AiAdditionConfirmation {
                    id,
                    title: word(title, &[("app", &source.name), ("key", &edit.key)]),
                    explanation: word(
                        "ai-edit-message",
                        &[
                            ("library", &proposal.target.place()),
                            ("field", &edit.change.field),
                            ("before", edit.change.before.as_deref()?),
                            ("after", edit.change.after.as_deref()?),
                        ],
                    ),
                    choices,
                });
            }
            let reason = reason(proposal, language);
            let title = [proposal.title().to_owned(), evidence(proposal)]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            let mut choices = vec![choice(
                "ai-add-confirm-no",
                AiAdditionDecision::DontAdd { id: id.clone() },
            )];
            if permission(saved, &source.app).is_ok() {
                choices.push(choice("ai-add-confirm-yes", AiAdditionDecision::Add { id }));
            }
            Some(AiAdditionConfirmation {
                id: proposal.id.clone(),
                choices,
                title: word("ai-add-confirm-title", &[("app", &source.name)]),
                explanation: word(
                    "ai-add-confirm-message",
                    &[
                        ("reference", &title),
                        ("library", &proposal.target.place()),
                        ("reason", &reason),
                    ],
                ) + &other_fields(proposal)
                    + "\n\n"
                    + proposal.question.as_deref().unwrap_or_default(),
            })
        })
        .collect();
    confirmations.extend(asked::confirmations(settings_path, language));
    let changes = asked::to_review(settings_path);
    let applied_count = applied_count + changes.len();
    if offset == 0 {
        unreviewed.splice(0..0, changes);
    }
    let waiting = confirmations.len();
    let count = applied_count + waiting;
    let receipt = entries
        .iter()
        .rev()
        .filter(|proposal| proposal.is_applied_addition() && !proposal.notified)
        .find_map(|proposal| {
            let source = proposal.source.as_ref()?;
            let reference = evidence(proposal);
            let reference = if reference.is_empty() {
                clean_label(proposal.title())
            } else {
                reference
            };
            Some(AiAdditionReceipt {
                id: proposal.id.clone(),
                text: word("ai-add-receipt", &[("app", &source.name), ("reference", &reference)]),
            })
        });
    let local = matches!(
        saved.and_then(settings::Settings::chosen),
        Some(settings::LibrarySetting::Zotero(_))
    );
    let authorized = local && authorized();
    let state = AiAdditionState {
        label: if count == 0 {
            word("ai-add-reviewed", &[])
        } else {
            crate::catalogue::counted_in(language, "ai-add-review-count", &[], &[("count", count)]).unwrap_or_default()
        },
        keep_all: (!ids.is_empty()).then_some(AiAdditionDecision::KeepAll { ids }),
        count,
        previous: offset.checked_sub(PAGE),
        next: (offset + PAGE < applied_count).then_some(offset + PAGE),
        unreviewed,
        confirmations,
        receipt,
        authorize_zotero: local && !authorized,
        zotero_status: local.then(|| {
            let id = if authorized {
                "ai-add-zotero-authorized"
            } else {
                "zotero-asks"
            };
            word(id, &[])
        }),
    };
    Ok((state, waiting))
}

pub(crate) fn authorize_zotero() -> Result<(), WriteError> {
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
        let change = match &decision {
            Add { id } => Some((id, Decision::Yes)),
            DontAdd { id } => Some((id, Decision::No)),
            Keep { id } => Some((id, Decision::Keep)),
            Remove { id } => Some((id, Decision::TakeBack)),
            _ => None,
        };
        if let Some((id, decision)) = change
            && let Some(decided) = self.decide_change(settings, id, decision, cancel)
        {
            return decided;
        }
        if let DontAdd { id } = &decision {
            store.reject(id, cancel)?;
            return Ok(());
        }
        let store = store.lock()?;
        match decision {
            ApplyEdit { id, confirm } => self.decide_edit(&store, settings, &id, Some(confirm), cancel),
            UndoEdit { id } => self.decide_edit(&store, settings, &id, None, cancel),
            Add { id } => {
                let mut proposal = store.get(&id)?;
                if proposal.broke_off() {
                    let settled = store.recover(vec![proposal], settings, &self.zotero_root())?;
                    proposal = settled.into_iter().next().ok_or(WriteProblem::UnknownProposal)?;
                }
                if proposal.edit.is_some() || proposal.status != Status::Pending || proposal.source.is_none() {
                    return Err(WriteProblem::Decided.into());
                }
                let result = (|| {
                    permit_commit(settings, &proposal, |_| Ok(()))?;
                    let identity = Identity::new(&proposal.fields);
                    match self.plan_add(settings, &proposal, Some(&identity), None, cancel)? {
                        Planned::New(plan) => {
                            let shown = plan.preview(&proposal.target);
                            if proposal.question.as_deref() != Some(&shown.contents) {
                                return Err(WriteProblem::Changed.into());
                            }
                            proposal.receipt = plan.untaken(proposal.receipt.take())?;
                            self.commit_add(settings, &store, &mut proposal, *plan, None, cancel)?;
                            let library = proposal.target.library();
                            let _ = self.reload_libraries(Some(library), &Cancellation::default());
                            Ok(())
                        }
                        Planned::Existing(_) => Err(WriteProblem::AlreadyInLibrary.into()),
                    }
                })();
                // Only this refusal settles the request; the person can still choose Don't Add.
                if result
                    .as_ref()
                    .is_err_and(|error: &WriteError| error.kind() == WriteProblem::AlreadyInLibrary)
                {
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
            KeepAll { ids } => {
                // Validate the whole displayed batch under the journal lock.
                // Never include arrivals since the page was drawn.
                if ids.len() > PAGE || ids.iter().any(|id| !store.get(id).is_ok_and(|p| verified(&p))) {
                    return Err(WriteProblem::Decided.into());
                }
                for id in ids {
                    store.decide(&id, Status::Kept)?;
                }
                Ok(())
            }
            Remove { id } => {
                if !matches!(
                    store.get(&id)?,
                    Proposal {
                        source: Some(_),
                        edit: None,
                        status: Status::Applied,
                        ..
                    }
                ) {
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
}

#[test]
fn only_local_zotero_needs_permission_and_refusal_allows_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let other = review_page(&path, Language::English, 0, || unreachable!()).unwrap().0;
    assert!(!other.authorize_zotero && other.zotero_status.is_none());

    std::fs::write(&path, r#"{"library":{"zotero":"user"}}"#).unwrap();
    assert_eq!(
        authorize_zotero().unwrap_err().kind(),
        WriteProblem::ZoteroAuthorization
    );
    let refused = state(&path, Language::English, 0).unwrap();
    assert!(refused.authorize_zotero && refused.zotero_status.unwrap().contains("Always Allow"));
    let allowed = review_page(&path, Language::English, 0, || true).unwrap().0;
    assert!(!allowed.authorize_zotero);
    assert_eq!(
        allowed.zotero_status.as_deref(),
        Some("Ibis can add references to Zotero.")
    );
}
