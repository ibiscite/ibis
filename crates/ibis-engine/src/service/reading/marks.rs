//! Every mark the person made in the PDFs of the open Zotero libraries, as one whole,
//! current reading of them. A mark belongs to its paper within the same publication,
//! never by title or citation key.
use super::*;
use ibis_core::search::TextAccess;
use ibis_core::zotero::Library;
use ibis_sources::zotero_local::HighlightText;
use std::time::{Duration, Instant};

/// One mark and the paper it stands in.
pub struct Marked<'a> {
    pub library: Library,
    pub item: ItemRef,
    pub title: Option<String>,
    pub mark: &'a HighlightText,
}

impl Engine {
    pub(crate) fn pdf_marks(
        &self,
        cancel: &Cancellation,
        mut each: impl FnMut(Marked<'_>),
    ) -> Result<health::SourceHealth, EngineError> {
        cancel.check()?;
        // A long-running engine may still have the papers it opened for an earlier
        // request. Marks change without a change to the reference list.
        if self.state()?.libraries.values().any(|info| info.zotero.is_some()) {
            let prepared = self.prepare_zotero_reload(false, None, None, cancel)?;
            self.accept_zotero_reload(prepared)?;
        }
        let opened = self.state()?;
        // Cold starts can need two 30-second passes plus an in-flight local request.
        let deadline = Instant::now() + Duration::from_secs(75);
        let state = self
            .wait_for_inventory(opened.clone(), TextAccess::Local, None, cancel, deadline)?
            .filter(|ready| opened.same_publication(ready))
            .ok_or(ErrorCode::SourceUnavailable)?;
        let mut libraries = state.libraries.values().filter(|info| info.zotero.is_some()).peekable();
        let source_health = health::SourceHealth::of(libraries.clone());
        if libraries.peek().is_some() {
            if !state.zotero_ready || source_health.is_stale() {
                return Err(ErrorCode::SourceUnavailable.into());
            }
            let (reading, _) = state.zotero_search.as_ref().ok_or(ErrorCode::SourceUnavailable)?;
            let stop = cancel.clone();
            if !reading.database_current(
                true,
                Arc::new(move || stop.is_cancelled() || Instant::now() >= deadline),
            ) {
                cancel.check()?;
                return Err(ErrorCode::SourceUnavailable.into());
            }
            for info in libraries {
                let library = info.zotero.ok_or(ErrorCode::Internal)?;
                let marks = reading.pdf_highlights(&info.id).ok_or(ErrorCode::SourceUnavailable)?;
                for (parent, mark) in marks {
                    cancel.check()?;
                    let item = ItemRef {
                        library: info.id.clone(),
                        key: parent.to_owned(),
                    };
                    let Some(paper) = state.index.snapshot().get(&item) else {
                        continue;
                    };
                    if paper.object.as_record().is_some() {
                        let title = plain_title(paper);
                        each(Marked {
                            library,
                            item,
                            title,
                            mark,
                        });
                    }
                }
            }
        }
        cancel.check()?;
        let current = self.state()?;
        if !state.same_publication(&current) {
            return Err(ErrorCode::SourceUnavailable.into());
        }
        Ok(source_health)
    }
}
