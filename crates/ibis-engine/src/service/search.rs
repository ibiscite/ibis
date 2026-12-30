//! Ranking and presentation for library, command and granted attachment searches.
use super::{
    Cancellation, DispatchResult, Engine, Reply, UnreadPdfs, UnreadReason, answers, checked_reference, ensure_budget,
    error, health, plain_title, query, search_content, shorthand, unread_summary,
};
use crate::request::SearchRequest;
use ibis_core::{
    contract::*,
    search::{
        MatchField, SearchOptions, SearchScope, TextAccess,
        query::{FieldKind, ParsedQuery, QueryExplanation, QueryIssue},
    },
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    /// Sources of attachment terms, for the final permission and freshness checks.
    #[serde(skip)]
    #[schemars(skip)]
    pub attachments: Vec<Arc<str>>,
    #[serde(rename = "ref", default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    pub item: SnapshotObject,
    /// The title without formatting marks, for a list that shows plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub score: u32,
    pub matched: Vec<MatchField>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display: Option<SearchDisplay>,
    /// Some term matched only with one typo.
    pub typo: bool,
    /// Some terms did not match: one of the closest matches, given only when
    /// nothing matches every term.
    pub partial: bool,
    /// Which typed words a closest match has. Every front end reads them in the match reasons.
    #[serde(skip)]
    #[schemars(skip)]
    pub clues: Vec<ibis_core::search::Clue>,
    /// Retractions, corrections and concerns Crossref listed for this DOI
    /// at the last online check, while that check is recent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updates: Vec<crate::online::WorkUpdate>,
    /// The record's link was dead at the last recent link check.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dead_link: bool,
    /// Where the highlights that matched are. For the picker alone.
    #[serde(skip)]
    #[schemars(skip)]
    pub highlight: Option<ibis_core::search::HighlightPages>,
    /// What the words are in, when the reference was found by what it says. For the picker alone.
    #[serde(skip)]
    #[schemars(skip)]
    pub said: Option<ibis_core::search::Said>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchDisplay {
    pub title: String,
    pub byline: String,
    pub match_reasons: Vec<String>,
}

/// Unmatched citation keys and identifiers in a recognized paste.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PastedList {
    pub missing: Vec<String>,
    /// Hits that are one more copy of the paper an earlier hit stands for.
    /// Cite the earlier one alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repeated: Vec<ItemRef>,
    /// Whether the text names one thing only, however many references have it.
    #[serde(skip)]
    pub(crate) alone: bool,
    /// Public resolver addresses for unmatched identifiers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub public_links: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PassageSuggestion {
    #[serde(skip)]
    #[schemars(skip)]
    pub(crate) attachment: Option<ItemRef>,
    #[serde(rename = "ref")]
    pub reference: String,
    pub key: String,
    /// Physical PDF page to inspect, never a citation locator.
    pub near_page: Option<u32>,
    /// Always false for a suggested passage.
    pub exact: bool,
    pub sentence: String,
    pub note: String,
    pub title: String,
    pub byline: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchResult {
    #[serde(skip)]
    #[schemars(skip)]
    pub text_generation: u64,
    pub snapshot: Fingerprints,
    #[serde(default)]
    pub closest_passages: Vec<PassageSuggestion>,
    pub hits: Vec<SearchHit>,
    /// True when every match is included; independent of library source health.
    pub complete: bool,
    /// The extra match was checked. Incomplete PDF coverage alone cannot establish this.
    #[serde(skip)]
    #[schemars(skip)]
    pub more_matches: bool,
    /// PDFs this search did not look in, grouped by reason.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<UnreadPdfs>,

    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<PastedList>,
    /// When several collections match the filter, these are the ones searched.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collections: Vec<CollectionMatch>,
    /// What was read around the query when asked for: a signal off its start
    /// (`see`) and a locator off its end (`417`), with what remains to search.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shorthand: Option<ibis_core::shorthand::Shorthand>,
    /// A signal or page could have been read, but the words as typed name
    /// something in the library (a title, key or number), so they were searched
    /// as words (maintainer, 2026-11-18). A comma asks for the page: `room, 22`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kept_words: bool,
    pub parsed_query: QueryExplanation,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignored: Vec<QueryIssue>,
    #[serde(skip)]
    #[schemars(skip)]
    pub hint: Option<String>,
    /// A completion already explains the final filter's missing value.
    #[serde(skip)]
    #[schemars(skip)]
    pub has_completions: bool,
    /// The libraries searched, as they were when these hits were found.
    pub source_health: health::SourceHealth,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CollectionMatch {
    pub key: String,
    pub name: String,
    pub library: LibraryId,
    pub library_name: String,
    pub parent: Option<String>,
}

/// Whether the best-ranked hit is strong enough to choose without asking.
pub(crate) fn decisive(score: u32, partial: bool, typo: bool, next: Option<u32>) -> bool {
    !partial && !typo && next.is_none_or(|next| score > next)
}

#[derive(Default)]
pub(crate) struct SearchTurn<'a> {
    pub sort: ibis_core::contract::picker::PickerSort,
    pub context: crate::recents::learning::Context<'a>,
    pub access: TextAccess<'a>,
    /// CLI and MCP wait for text and include checked references and passages.
    pub deadline: Option<std::time::Instant>,
    pub metadata_only: bool,
    pub rejected: Option<(u64, &'a BTreeSet<ItemRef>)>,
    pub excluded: Option<&'a std::cell::RefCell<BTreeSet<ItemRef>>>,
    /// Ask of this reference alone whether the words find it.
    pub only: Option<&'a ItemRef>,
    /// Find the sentence each result was found by.
    pub sentences: bool,
}

impl Engine {
    pub fn search(&self, request: &SearchRequest, cancel: &Cancellation) -> Result<SearchResult, EngineError> {
        cancel.check()?;
        self.accept_web()?;
        self.search_with_sort(request, &[], cancel, SearchTurn::default())
            .map(|(result, _)| result)
    }

    /// The CLI may wait for PDF text. Public RPC never waits.
    pub fn one_shot_search(
        &self,
        request: SearchRequest,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Reply>, EngineError> {
        answers::search_result(self.command_search(&request, cancel)?)
            .map(|answer| answer.map_data(|found| Reply::Search(Box::new(found))))
    }

    pub(crate) fn command_search(
        &self,
        request: &SearchRequest,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        self.command_answer(request, None, cancel)
    }

    /// Use the same ranker for a connected agent, with its attachment grant.
    #[cfg(test)]
    pub(crate) fn search_for_agent(
        &self,
        request: &SearchRequest,
        attachments: &BTreeSet<LibraryId>,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        cancel.check()?;
        self.accept_web()?;
        self.search_with_sort(
            request,
            &[],
            cancel,
            SearchTurn {
                access: TextAccess::Agent(attachments),
                ..SearchTurn::default()
            },
        )
        .map(|(result, _)| result)
    }

    pub(crate) fn sample_words(
        &self,
        filters: &str,
        words: &[&str],
        sort: picker::PickerSort,
        chosen: Option<&ItemRef>,
        cancel: &Cancellation,
    ) -> Result<Vec<(usize, Vec<SearchHit>)>, EngineError> {
        let state = self.state()?;
        let stop = || cancel.is_cancelled();
        let reading = query::read(self, &state, filters, SearchScope::default(), cancel)?;
        let scope = SearchScope {
            items: reading.allowed.as_ref(),
            ..Default::default()
        };
        let (content, _) = self.search_content(&state, scope, TextAccess::Local);
        let samples = state
            .index
            .sample_words(&reading.parsed, words, scope, content.as_deref(), sort, chosen, &stop)
            .ok_or(ErrorCode::Cancelled)?;
        let mut groups = Vec::new();
        for (word, (count, hits)) in words.iter().zip(samples) {
            if count == 0 {
                groups.push((0, Vec::new()));
                continue;
            }
            let parsed = ParsedQuery::parse(word, &stop).ok_or(ErrorCode::Cancelled)?;
            let found = hits.iter().map(|hit| (hit.item.object.id(), hit.matched.as_slice()));
            let said = state.index.said(&parsed, found, content.as_deref(), &stop);
            let hits = hits
                .into_iter()
                .zip(said)
                .map(|(hit, said)| SearchHit {
                    attachments: hit.attachments,
                    reference: None,
                    item: hit.item.clone(),
                    title: None,
                    score: hit.score,
                    matched: hit.matched,
                    display: None,
                    typo: false,
                    partial: false,
                    clues: Vec::new(),
                    updates: Vec::new(),
                    dead_link: false,
                    highlight: hit.highlight,
                    said,
                })
                .collect();
            groups.push((count, hits));
            if chosen.is_none() && groups.iter().filter(|(count, _)| *count != 0).count() == 2 {
                break;
            }
        }
        Ok(groups)
    }

    /// Keep the caller's identity with its background reader after the request ends.
    pub fn with_search_client(mut self, path: &std::path::Path, app: Option<&str>, outside: bool) -> Self {
        self.online_settings = Some(path.to_owned());
        self.search_client = Some((app.map(str::to_owned), outside));
        self
    }

    pub fn search_for_mcp(
        &self,
        request: &SearchRequest,
        attachments: &BTreeSet<LibraryId>,
        cancel: &Cancellation,
    ) -> Result<SearchResult, EngineError> {
        self.command_answer(request, Some(attachments), cancel)
    }

    pub(crate) fn search_with_sort(
        &self,
        request: &SearchRequest,
        locator_labels: &[(String, LocatorTerm)],
        cancel: &Cancellation,
        turn: SearchTurn<'_>,
    ) -> Result<(SearchResult, usize), EngineError> {
        cancel.check()?;
        if request.query.len() > 64 * 1024
            || !(1..=1000).contains(&request.limit)
            || request.context.as_ref().is_some_and(|context| {
                context.app.as_ref().is_some_and(|app| app.id.len() > 512)
                    || context.cited.len() > 4096
                    || context.cited.iter().any(|reference| reference.len() > 128)
            })
            || request.libraries.as_ref().is_some_and(|ids| ids.len() > 1000)
            || [&request.tag, &request.collection]
                .into_iter()
                .flatten()
                .any(|value| value.trim().is_empty() || value.len() > 64 * 1024)
        {
            return Err(error(ErrorCode::BadInput));
        }
        let state = self.state()?;
        if request
            .libraries
            .as_ref()
            .is_some_and(|libraries| libraries.iter().any(|id| !state.libraries.contains_key(id)))
        {
            return Err(error(ErrorCode::NotFound));
        }
        let source_health = health::SourceHealth::of(state.libraries.values().filter(|library| {
            request
                .libraries
                .as_ref()
                .is_none_or(|scope| scope.contains(&library.id))
        }));
        let (items, collections) = query::scope(&state, request, cancel)?;
        let items = match turn.only {
            Some(only) => Some(HashSet::from([only])),
            None => items,
        };
        let base_scope = SearchScope {
            libraries: request.libraries.as_deref(),
            items: items.as_ref(),
        };
        let stop = || cancel.is_cancelled();
        let cancelled = || error(ErrorCode::Cancelled);
        let query::Reading {
            parsed,
            jumped,
            pasted,
            allowed: filtered,
        } = query::read(self, &state, &request.query, base_scope, cancel)?;
        let scope = SearchScope {
            items: filtered.as_ref().or(base_scope.items),
            ..base_scope
        };
        // A locator can follow search terms. It cannot take a field or phrase's value.
        let interpret =
            request.interpret_locator && pasted.is_none() && jumped.is_empty() && parsed.permits_shorthand();
        let shorthand::Reading {
            shorthand,
            media_hits,
            kept_words,
        } = if interpret {
            shorthand::read(&state, request, scope, locator_labels, turn.access, cancel)?
        } else {
            shorthand::Reading::default()
        };
        let mut parsed = match &shorthand {
            Some(read) => ParsedQuery::parse(&read.search, &stop).ok_or_else(cancelled)?,
            None => parsed,
        };
        parsed.apply_picker_sort(turn.sort);
        let jump = !jumped.is_empty();
        let (mut content, unread) = if turn.metadata_only {
            (None, search_content::unfinished(&state, scope, turn.access))
        } else if let Some(deadline) = turn.deadline {
            self.wait_for_content(&state, scope, turn.access, cancel, deadline)?
        } else {
            self.search_content(&state, scope, turn.access)
        };
        if let Some((generation, rejected)) = turn.rejected
            && !rejected.is_empty()
            && let Some(content) = &mut content
            && content.generation == generation
        {
            Arc::make_mut(content).omit_attachments(rejected);
        }
        let (mut hits, total, list) = match (pasted, media_hits) {
            _ if jump => {
                let total = jumped.len();
                (jumped, total, None)
            }
            (Some(list), _) => {
                let total = list.hits.len();
                (
                    list.hits,
                    total,
                    Some(PastedList {
                        missing: list.missing,
                        repeated: list.repeated.into_iter().cloned().collect(),
                        alone: list.alone,
                        public_links: list.public_links,
                    }),
                )
            }
            (None, Some((hits, total))) => (hits, total, None),
            (None, None) => {
                let context = crate::recents::learning::Context {
                    app: turn
                        .context
                        .app
                        .or(request.context.as_ref().and_then(|context| context.app.as_ref())),
                    ..turn.context
                };
                let mut affinities = self.online_settings.as_deref().and_then(|path| {
                    let cited = request
                        .context
                        .as_ref()
                        .map(|context| context.cited.as_slice())
                        .unwrap_or_default();
                    crate::recents::learning::affinities(path, context, state.index.snapshot(), cited)
                });
                // What Zotero's reader showed lately orders equal results too.
                if let Some((reading, _)) = &state.zotero_search {
                    crate::recents::learning::add_reading(
                        &mut affinities,
                        reading.read_times(),
                        crate::service::now_ms() / 1000,
                    );
                }
                let options = SearchOptions {
                    affinities: affinities.as_ref(),
                    content: content.as_deref(),
                    access: turn.access,
                    excluded: turn.excluded,
                };
                let (hits, total) = state
                    .index
                    .search_parsed(&parsed, request.limit + 1, scope, options, &stop)
                    .ok_or_else(cancelled)?;
                (hits, total, None)
            }
        };
        let hint = if jump || list.is_some() {
            None
        } else if parsed.hint.is_some_and(|field| field.kind == FieldKind::Year) {
            Some("y:2019..2021 · y:>2018".into())
        } else {
            let snapshot = state.index.snapshot();
            let hint_items = if parsed.hint.is_some() && parsed.has_terms() {
                let (matching, _) = state
                    .index
                    .search_parsed(
                        &parsed,
                        snapshot.objects().len(),
                        scope,
                        SearchOptions {
                            access: turn.access,
                            ..SearchOptions::default()
                        },
                        &stop,
                    )
                    .ok_or_else(cancelled)?;
                Some(
                    matching
                        .into_iter()
                        .filter(|hit| !hit.partial)
                        .map(|hit| hit.item.object.id())
                        .collect(),
                )
            } else {
                None
            };
            let hint_scope = SearchScope {
                items: hint_items.as_ref().or(scope.items),
                ..scope
            };
            let hints = query::hints(&state, &parsed, hint_scope, cancel)?;
            (!hints.is_empty()).then(|| {
                hints
                    .into_iter()
                    .map(|(name, count)| format!("{name} ({count})"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
        };
        let coverage = if hits.is_empty()
            || unread
                .iter()
                .any(|u| matches!(u.reason, UnreadReason::StillReading | UnreadReason::PartlyRead) || u.count.is_none())
        {
            unread_summary(&unread, crate::catalogue::language())
        } else {
            None
        };
        let has_completions = hint.is_some();
        let hint = match (hint, coverage) {
            (Some(hint), Some(line)) => Some(format!("{hint} · {line}")),
            (hint, line) => hint.or(line),
        };
        let parsed_query = parsed.explanation();
        let ignored = if jump || list.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut parsed.issues)
        };
        let more_matches = list.is_none() && total > request.limit;
        let complete = !more_matches
            && !unread.iter().any(|u| {
                u.reason == UnreadReason::Inventory
                    || (turn.deadline.is_some() || matches!(turn.access, TextAccess::Agent(_)))
                        && matches!(
                            u.reason,
                            UnreadReason::TimedOut | UnreadReason::CouldNotOpen | UnreadReason::StillReading
                        )
            });
        // Check the extra hit as well before it can affect completeness.
        if list.is_none() && turn.rejected.is_none() {
            hits.truncate(request.limit);
        }
        let status = self.online_status();
        let zotero = self.zotero_reading_now();
        let flags = |item: &SnapshotObject| {
            let LibraryObject::Record(record) = &item.object else {
                return (Vec::new(), false);
            };
            let mut updates = ibis_core::identifier::record_doi(record)
                .zip(status.as_deref())
                .and_then(|(doi, status)| crate::online::status::updates(status, &doi))
                .unwrap_or_default();
            // Zotero's own retraction mark stands in while Crossref has said
            // nothing recent, so the flag works offline too.
            if updates.is_empty() && zotero.as_ref().is_some_and(|zotero| zotero.retracted(&record.id)) {
                updates.push(crate::online::WorkUpdate {
                    kind: crate::online::UpdateKind::Retracted,
                    is_notice: false,
                    related_doi: None,
                });
            }
            let Some(status) = status.as_deref() else {
                return (updates, false);
            };
            let dead = record
                .csl
                .get("URL")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|url| crate::online::status::dead(status, url));
            (updates, dead)
        };
        let said = if turn.sentences && !jump && list.is_none() {
            let found = hits.iter().map(|hit| {
                (
                    hit.item.object.id(),
                    if hit.partial { &[][..] } else { &hit.matched[..] },
                )
            });
            state.index.said(&parsed, found, content.as_deref(), &stop)
        } else {
            Vec::new()
        };
        let mut result = SearchResult {
            text_generation: content.as_ref().map_or(0, |c| c.generation),
            closest_passages: vec![],
            unread,
            complete,
            more_matches,
            snapshot: state.index.snapshot().fingerprints().clone(),
            list,
            collections,
            hits: hits
                .into_iter()
                .zip(said.into_iter().chain(std::iter::repeat(None)))
                .map(|(hit, said)| {
                    let (updates, dead_link) = flags(hit.item);
                    SearchHit {
                        reference: turn
                            .deadline
                            .is_some()
                            .then(|| checked_reference(state.index.snapshot(), hit.item)),
                        updates,
                        dead_link,
                        title: plain_title(hit.item),
                        item: hit.item.clone(),
                        score: hit.score,
                        display: request
                            .display
                            .and_then(|language| crate::picker::search_display(hit.item, &hit, language)),
                        matched: hit.matched,
                        typo: hit.typo,
                        partial: hit.partial,
                        clues: hit.clues,
                        highlight: hit.highlight,
                        said,
                        attachments: hit.attachments,
                    }
                })
                .collect(),
            shorthand,
            kept_words,
            parsed_query,
            ignored,
            hint,
            has_completions,
            source_health,
        };
        if let Some(deadline) = turn.deadline
            && std::time::Instant::now() < deadline
            && request.tag.is_none()
            && request.collection.is_none()
            && !matches!(turn.access, TextAccess::Agent(libraries) if libraries.is_empty())
            && let Some(content) = content
            && let Some(query) = result.passage_query(&request.query)
        {
            let matches = query.prepare().and_then(|query| {
                state.index.closest_passages(&query, &content, scope, turn.access, &|| {
                    stop() || std::time::Instant::now() >= deadline
                })
            });
            let snapshot = state.index.snapshot();
            result.closest_passages = matches
                .unwrap_or_default()
                .into_iter()
                .filter_map(|passage| {
                    let item = snapshot.get(&passage.item)?;
                    let record = item.object.as_record()?;
                    let key = record
                        .citation_key()
                        .ok()
                        .flatten()
                        .filter(|key| snapshot.unique_key_owner(key) == Some(&passage.item))
                        .map_or_else(|| passage.item.opaque_reference(), str::to_owned);
                    let row = crate::picker::row(item, Language::English, Default::default())?;
                    Some(PassageSuggestion {
                        attachment: Some(ItemRef {
                            library: passage.item.library.clone(),
                            key: passage.attachment.to_string(),
                        }),
                        reference: checked_reference(snapshot, item),
                        key,
                        near_page: passage.near_page,
                        exact: false,
                        sentence: passage.sentence,
                        note: crate::catalogue::say(Language::English, "search-passages-note", &[]),
                        title: row.title,
                        byline: row.full_byline,
                    })
                })
                .collect();
        }
        // MCP checks its budget after rejecting stale files and dropping the probe.
        if turn.rejected.is_none() {
            ensure_budget(&result)?;
        }
        cancel.check()?;
        Ok((result, total))
    }
}
