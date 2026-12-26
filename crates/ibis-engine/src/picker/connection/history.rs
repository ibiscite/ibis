//! What was cited before: recent references, citations and formats of one profile.

use super::*;

/// The recent citations of each settings profile a process has opened.
#[derive(Default)]
pub struct Histories(Mutex<BTreeMap<PathBuf, Arc<History>>>);

impl Histories {
    fn of(&self, settings: &Path) -> Arc<History> {
        let mut histories = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        histories
            .entry(settings.to_path_buf())
            .or_insert_with(|| Arc::new(History::open(settings)))
            .clone()
    }
}

/// Recent references, confirmed citations and formats for one settings profile.
pub(super) struct History {
    /// The works the window showed, and those collected in the picker, which it may keep for longer.
    pub(super) shown: crate::home::Shown,
    pub(super) picked: crate::home::Shown,
    pub(super) refs: SessionReferences,
    citations: Mutex<CitationHistory>,
    pub(super) formats: Mutex<Vec<String>>,
    pub(super) app_runs: Arc<crate::picker::reference_list::AppRuns>,
    pub(super) checked_documents: crate::home::CheckedDocuments,
    pub(super) last: crate::home::Last,
}

struct CitationHistory {
    enabled: bool,
    recent: Vec<RecentCitation>,
}

struct RecentCitation {
    draft: PickerDraft,
    id: Fingerprint,
    label: String,
    citation: SystemCitation,
    bibliography: Option<SystemCitation>,
}

impl History {
    pub(super) fn open(path: &Path) -> Self {
        let loaded = settings::load(path);
        let enabled = loaded.cites().is_ok_and(|saved| saved.portable.recent_citations());
        let refs = SessionReferences::default();
        *refs.lock() = List::open(path.with_file_name("recents.json"), enabled);
        if !enabled {
            let _ = crate::recents::clear_disabled(path);
        }
        let history = Self {
            shown: Default::default(),
            picked: Default::default(),
            refs,
            citations: Mutex::new(CitationHistory {
                enabled,
                recent: Vec::new(),
            }),
            formats: Mutex::default(),
            app_runs: Arc::default(),
            checked_documents: Default::default(),
            last: Default::default(),
        };
        if let Ok(saved) = loaded.cites() {
            for entry in &saved.device.app_outputs {
                history.record_format(&entry.output);
            }
        }
        history
    }

    pub(super) fn record_format(&self, id: &str) {
        if !crate::outputs::find(id)
            .as_deref()
            .is_some_and(crate::picker::format_scope::can_remember)
        {
            return;
        }
        let mut recent = self.formats.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        recent.retain(|choice| choice != id);
        recent.insert(0, id.to_owned());
        // Keep one extra in case the suggested format is in the history.
        recent.truncate(4);
    }

    fn wanted(path: &Path) -> bool {
        settings::load(path)
            .cites()
            .is_ok_and(|settings| settings.portable.recent_citations())
    }

    fn citation_history(&self, path: &Path) -> std::sync::MutexGuard<'_, CitationHistory> {
        let mut history = self.citations.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let enabled = Self::wanted(path);
        if history.enabled != enabled {
            let _ = self.refs.set_enabled(enabled);
            history.enabled = enabled;
            if !enabled {
                history.recent.clear();
                self.app_runs.forget();
                self.checked_documents.clear();
            }
        }
        history
    }

    pub(super) fn enabled(&self, path: &Path) -> bool {
        self.citation_history(path).enabled
    }

    pub(super) fn forget(&self) -> io::Result<()> {
        let mut history = self.citations.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        history.recent.clear();
        self.app_runs.forget();
        self.checked_documents.clear();
        self.refs.forget()
    }

    pub(super) fn last(&self, path: &Path) -> Option<PickerDraft> {
        self.citation_history(path)
            .recent
            .first()
            .map(|recent| recent.draft.clone())
    }

    pub(super) fn recent_copies(&self, path: &Path) -> Vec<RecentCopy> {
        self.citation_history(path)
            .recent
            .iter()
            .flat_map(|recent| {
                let entry =
                    crate::catalogue::say(None, "picker-tray-recent-bibliography", &[("citation", &recent.label)]);
                [(false, recent.label.clone()), (true, entry)].map(|(bibliography, label)| RecentCopy {
                    label,
                    action: RecentAction {
                        id: recent.id.clone(),
                        bibliography,
                    },
                })
            })
            .collect()
    }

    pub(super) fn opening_groups(&self, path: &Path) -> Vec<RecentGroup> {
        if self.enabled(path) {
            self.refs.lock().opening_groups()
        } else {
            Vec::new()
        }
    }

    fn copying(
        &self,
        path: &Path,
        id: &Fingerprint,
        bibliography: bool,
    ) -> Option<(PickerDraft, Option<SystemCitation>)> {
        self.citation_history(path)
            .recent
            .iter()
            .find(|recent| &recent.id == id)
            .map(|recent| {
                let content = if bibliography {
                    recent.bibliography.clone()
                } else {
                    Some(recent.citation.clone())
                };
                (recent.draft.clone(), content)
            })
    }

    pub(super) fn recent(&self, path: &Path, app: Option<&AppId>) -> Vec<ItemRef> {
        if self.enabled(path) {
            self.refs.lock().ids(app.map(AppId::normalized).as_deref())
        } else {
            Vec::new()
        }
    }

    /// The citations made before in this document, or in this app where the document isn't known.
    pub(super) fn cited(
        &self,
        path: &Path,
        app: Option<&AppId>,
        document: Option<&PickerHistoryDocument>,
    ) -> Vec<Cited> {
        if !self.enabled(path) {
            return Vec::new();
        }
        let app = app.map(AppId::normalized);
        self.refs.lock().cited(app.as_deref(), document)
    }

    /// Saved before the delivery turn ends, so an engine that exits next,
    /// drained or closed, keeps what was copied.
    pub(super) fn record(
        &self,
        path: &Path,
        app: Option<&AppId>,
        document: Option<&PickerHistoryDocument>,
        items: &[ItemRef],
        citation: Option<(PickerDraft, SystemCitation, Option<SystemCitation>)>,
        reference_list: Option<(crate::picker::reference_list::AppReferenceList, Arc<()>)>,
    ) -> bool {
        let mut history = self.citation_history(path);
        if !history.enabled {
            return false;
        }
        if let Some(((list, epoch), (draft, ..))) = reference_list.zip(citation.as_ref()) {
            list.record(&epoch, &draft.items);
        }
        let epoch = self.refs.lock().epoch();
        let cited = citation.as_ref().map(|(draft, ..)| Cited {
            // The person saw each page as they cited it, so none is a proposal any more.
            items: draft
                .items
                .iter()
                .cloned()
                .map(|kept| KeptItem {
                    page_proposed: false,
                    ..kept
                })
                .collect(),
            keep_order: draft.keep_order && draft.items.len() > 1,
            at_ms: crate::service::now_ms(),
        });
        self.refs
            .record(&epoch, app.map(AppId::normalized).as_deref(), document, items, cited);
        let _ = self.refs.flush();
        if let Some((draft, mut citation, mut bibliography)) = citation
            && !draft.is_empty()
            && !citation.text.is_empty()
            && citation.text.len() <= 64 * 1024
        {
            let flat = citation.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut label: String = flat.chars().take(72).collect();
            if label.len() < flat.len() {
                label.push('…');
            }
            for content in std::iter::once(&mut citation).chain(bibliography.iter_mut()) {
                content.html = content.html.take().filter(|html| html.len() <= 256 * 1024);
                content.rtf = content.rtf.take().filter(|rtf| rtf.len() <= 256 * 1024);
            }
            let id =
                Fingerprint::of_bytes(&serde_json::to_vec(&(&draft, &citation, &bibliography)).unwrap_or_default());
            history.recent.retain(|recent| recent.draft != draft);
            history.recent.insert(
                0,
                RecentCitation {
                    draft,
                    id,
                    label,
                    citation,
                    bibliography,
                },
            );
            history.recent.truncate(5);
        }
        !history.recent.is_empty()
    }
}

impl<'a> Connection<'a> {
    pub(super) fn copy_recent(
        &self,
        file: Option<String>,
        copy: &RecentAction,
    ) -> Result<SystemActionResult, EngineError> {
        let history = self.history();
        let (draft, citation) = history
            .copying(&self.settings, &copy.id, copy.bibliography)
            .ok_or(ErrorCode::NotFound)?;
        let loaded = self.owner().read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        let engine = (self.services.engine)()?;
        let cancel = Cancellation::default();
        crate::system_actions::open(&engine, saved, file, &cancel)?;
        let snapshot = engine.snapshot()?;
        if draft.items.iter().any(|kept| kept.located(&snapshot).is_none()) {
            return Err(ErrorCode::NotFound.into());
        }
        let citation = match citation {
            Some(citation) => citation,
            None => {
                // Key formats don't render reference entries during delivery.
                let style = draft.held.as_deref().filter(|id| {
                    matches!(
                        crate::outputs::or_default(Some(id)).output,
                        ibis_core::contract::OutputSpec::Csl { .. }
                    )
                });
                let items: std::collections::BTreeSet<_> = draft.items.into_iter().map(|kept| kept.item).collect();
                crate::system_actions::render(&engine, items.into_iter().collect(), style, true, saved, &cancel)?
            }
        };
        if !history
            .citation_history(&self.settings)
            .recent
            .iter()
            .any(|recent| recent.id == copy.id)
        {
            return Err(ErrorCode::NotFound.into());
        }
        Ok(SystemActionResult::Citation { citation })
    }

    pub(super) fn history(&self) -> Arc<History> {
        self.services.histories.of(&self.settings)
    }

    pub(super) fn show_peek_history(&self, item: &ItemRef, peek: &mut PickerPeek) {
        let history = self.history();
        if !history.enabled(&self.settings) {
            return;
        }
        history.checked_documents.show(self.language, item, peek);
        let groups = history.refs.lock();
        let titles = groups
            .groups()
            .iter()
            .filter(|group| group.items.contains(item))
            .take(5)
            .map(|group| {
                let app = AppId {
                    system: crate::SYSTEM,
                    id: group.app.clone(),
                };
                let name = ibis_core::destination::lookup(&app).map_or(app.id.as_str(), |app| app.name);
                group.document.as_ref().map_or_else(
                    || name.to_owned(),
                    |document| {
                        crate::catalogue::say(
                            self.language,
                            "home-cited-group",
                            &[("document", &document.name), ("app", name)],
                        )
                    },
                )
            })
            .collect::<Vec<_>>();
        peek.history = (!titles.is_empty()).then_some(titles);
    }
}
