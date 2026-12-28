//! The most recent week of PDF highlights in the selected local Zotero libraries.
//! Join only within the same publication as the paper, never by title or citation key.
use super::*;
use ibis_core::zotero::Library;
use ibis_sources::zotero_local::{AnnotationKind, HighlightText, open::annotation_uri};
use std::cmp::Reverse;
use std::time::{Duration, Instant};

const WEEK: i64 = 7 * 24 * 60 * 60;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReadingWeekResult {
    /// Newest first, up to 100. Ties are ordered by paper and annotation identity.
    pub marks: Vec<ReadingMark>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReadingMark {
    pub item: ItemRef,
    pub title: String,
    /// UTC creation time, to the minute.
    pub added: String,
    pub kind: HighlightKind,
    pub page: Option<String>,
    pub text: String,
    pub comment: Option<String>,
    /// The exact annotation on this paper's PDF, including its group if applicable.
    pub zotero_uri: String,
}

impl Engine {
    pub(crate) fn reading_week(
        &self,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ReadingWeekResult>, EngineError> {
        self.reading_week_at(jiff::Timestamp::now().as_second(), cancel)
    }

    fn reading_week_at(
        &self,
        now: i64,
        cancel: &Cancellation,
    ) -> Result<health::Checked<ReadingWeekResult>, EngineError> {
        cancel.check()?;
        let opened = self.state()?;
        // Cold starts can need two 30-second passes plus an in-flight local request.
        let deadline = Instant::now() + Duration::from_secs(75);
        let state = self
            .wait_for_inventory(opened.clone(), TextAccess::Local, None, cancel, deadline)?
            .filter(|ready| opened.same_publication(ready))
            .ok_or(ErrorCode::SourceUnavailable)?;
        let mut libraries = state.libraries.values().filter(|info| info.zotero.is_some()).peekable();
        let source_health = health::SourceHealth::of(libraries.clone());
        let mut week = Week::default();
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
                    week.add(now, library, mark, || {
                        let id = ItemRef {
                            library: info.id.clone(),
                            key: parent.to_owned(),
                        };
                        let item = state.index.snapshot().get(&id)?;
                        item.object.as_record()?;
                        Some((id, plain_title(item)))
                    });
                }
            }
        }
        cancel.check()?;
        let current = self.state()?;
        if !state.same_publication(&current) {
            return Err(ErrorCode::SourceUnavailable.into());
        }
        let result = health::Checked {
            value: week.finish(),
            source_health,
        };
        ensure_budget(&result)?;
        Ok(result)
    }
}

#[derive(Default)]
struct Week {
    newest: BTreeMap<(Reverse<i64>, ItemRef, String), ReadingMark>,
    truncated: bool,
}

impl Week {
    fn add(
        &mut self,
        now: i64,
        library: Library,
        mark: &HighlightText,
        paper: impl FnOnce() -> Option<(ItemRef, Option<String>)>,
    ) {
        let Some(added) = mark.added.filter(|time| (now - WEEK..=now).contains(time)) else {
            return;
        };
        let Some(zotero_uri) = annotation_uri(library, &mark.attachment, &mark.key) else {
            return;
        };
        let kind = match mark.kind {
            AnnotationKind::Highlight => HighlightKind::Highlight,
            AnnotationKind::Underline => HighlightKind::Underline,
            AnnotationKind::Note | AnnotationKind::Text => return,
        };
        let Some((item, title)) = paper() else { return };
        let key = (Reverse(added), item.clone(), mark.key.clone());
        if !mark.whole {
            self.truncated = true;
            return;
        }
        if self.newest.len() == MAX_HIGHLIGHTS && self.newest.last_key_value().is_some_and(|(last, _)| &key > last) {
            self.truncated = true;
            return;
        }
        let text = PageWords::new(&mark.text).text;
        let comment = Some(mark.comment.trim()).filter(|s| !s.is_empty()).map(str::to_owned);
        if text.is_empty() && comment.is_none() {
            return;
        }
        self.newest.insert(
            key,
            ReadingMark {
                title: title
                    .map(|title| ibis_core::summary::capped(&title, 300))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| item.key.clone()),
                item,
                added: utc_minute(added.unsigned_abs() * 1000),
                kind,
                page: mark
                    .page_label
                    .clone()
                    .filter(|page| !page.chars().any(char::is_control)),
                text,
                comment,
                zotero_uri,
            },
        );
        if self.newest.len() > MAX_HIGHLIGHTS {
            self.newest.pop_last();
            self.truncated = true;
        }
    }

    fn finish(self) -> ReadingWeekResult {
        ReadingWeekResult {
            marks: self.newest.into_values().collect(),
            truncated: self.truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(week: &mut Week, library: Library, parent: &str, key: &str, added: Option<i64>) {
        let mark = HighlightText {
            key: key.to_owned(),
            added,
            kind: AnnotationKind::Underline,
            attachment: "PDFA0001".into(),
            text: "A brass lantern".into(),
            page_label: Some("xii".into()),
            comment: "Compare lenses".into(),
            whole: true,
        };
        let library_id = if library == Library::User { "personal" } else { "group" };
        let item = ItemRef {
            library: LibraryId::new(library_id).unwrap(),
            key: parent.to_owned(),
        };
        week.add(2 * WEEK, library, &mark, || Some((item, Some("Same title".into()))));
    }

    #[test]
    fn reading_week_uses_the_open_library_inventory_and_ignores_edits_and_deleted_marks() {
        let server = sources::zotero_fixture::Server::new();
        let mark = |key: &str, date: &str, deleted: bool| {
            json!({
                "key":key, "version":1, "itemType":"annotation", "parentItem":"PDFA0001", "annotationType":"highlight",
                "annotationText":"Invented tides", "annotationComment":"At dusk", "annotationPageLabel":"xii",
                "dateAdded":date, "dateModified":"1970-01-15T00:00:00Z", "deleted":deleted
            })
        };
        *server.highlight.lock().unwrap() = Some(json!([
            mark("ANNO0001", "1970-01-08T00:00:00Z", false),
            mark("ANNO0002", "1970-01-07T23:59:59Z", false),
            mark("ANNO0003", "1970-01-14T23:59:59Z", true),
            mark("ANNO0004", "not a date", false)
        ]));
        *server.group_highlight.lock().unwrap() = Some(mark("ANNO0005", "1970-01-14T23:59:59Z", false));
        let engine = Engine::with_zotero_port(server.port).unwrap();
        let cancel = Cancellation::default();
        engine
            .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
            .unwrap();
        let result = engine.reading_week_at(2 * WEEK, &cancel).unwrap();
        assert!(result.source_health.is_ok());
        let marks = result.value.marks;
        assert_eq!(marks.len(), 1);
        assert_eq!(marks[0].item.key, "SYNTH234");
        assert_eq!(marks[0].text, "Invented tides");
        assert_eq!(
            marks[0].zotero_uri,
            "zotero://open-pdf/library/items/PDFA0001?annotation=ANNO0001"
        );
        assert!(
            !server
                .requests
                .lock()
                .unwrap()
                .iter()
                .any(|path| path.contains("/groups/7/items"))
        );
        cancel.cancel();
        assert_eq!(engine.reading_week(&cancel).unwrap_err().code, ErrorCode::Cancelled);
    }

    #[test]
    fn reading_week_keeps_dates_and_jump_targets_across_papers_and_groups() {
        let mut week = Week::default();
        for time in [None, Some(WEEK - 1), Some(2 * WEEK + 1)] {
            add(&mut week, Library::User, "OTHER001", "ANNO0002", time);
        }
        add(&mut week, Library::User, "PAPER001", "ANNO0001", Some(WEEK));
        add(&mut week, Library::Group(42), "PAPER001", "ANNO0001", Some(2 * WEEK));
        add(&mut week, Library::User, "PAPER002", "BAD&LINK", Some(2 * WEEK));
        let result = week.finish();
        assert!(!result.truncated);
        assert_eq!(result.marks.len(), 2);
        let first = &result.marks[0];
        assert_eq!(first.added, "1970-01-15T00:00Z");
        assert_eq!(
            first.zotero_uri,
            "zotero://open-pdf/groups/42/items/PDFA0001?annotation=ANNO0001"
        );
        assert_eq!(first.comment.as_deref(), Some("Compare lenses"));
        assert_eq!(first.page.as_deref(), Some("xii"));
        assert_eq!(
            result.marks[1].zotero_uri,
            "zotero://open-pdf/library/items/PDFA0001?annotation=ANNO0001"
        );
    }

    #[test]
    fn reading_week_bounds_the_combined_result_and_breaks_ties_by_identity() {
        let mut week = Week::default();
        for i in (0..=MAX_HIGHLIGHTS).rev() {
            add(&mut week, Library::User, "PAPER001", &format!("ANNO{i:04}"), Some(WEEK));
        }
        add(&mut week, Library::User, "PAPER002", "ANNO9999", Some(WEEK + 1));
        let result = week.finish();
        assert!(result.truncated);
        assert_eq!(result.marks.len(), MAX_HIGHLIGHTS);
        assert_eq!(result.marks[0].item.key, "PAPER002");
        assert!(result.marks[1].zotero_uri.ends_with("ANNO0000"));
        assert!(result.marks.last().unwrap().zotero_uri.ends_with("ANNO0098"));
    }
}
