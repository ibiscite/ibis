//! A manuscript's citations and reference list as a style prints them, for
//! an editor to show in place of `[@key, p. 4]`. One formatting pass over the
//! whole text, as `ibis format` makes, so numbers, year letters, first and
//! later citations and a note style's notes follow the manuscript's order.
//! Unlike `format`, nothing is refused as a whole: a citation whose
//! reference the libraries lack, or that the style cannot write, is left out
//! and the rest are written. A style that cannot put the author in the
//! sentence writes such a citation as any other.

use super::super::formatting::formatter_error;
use super::super::{Cancellation, Engine};
use super::format::{affix, office_request, suffix, within_document};
use super::{Scanned, select_cited};
use ibis_core::contract::{CitationForm, CitationItem, DisplayRun, EngineError};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The manuscript as `style` prints it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Written {
    /// Each citation of `cited`, in the same order, as the style prints it
    /// here; none where a reference cannot be found or the style cannot
    /// cite it.
    pub citations: Vec<Option<Vec<DisplayRun>>>,
    /// The style puts citations in footnotes: each written citation is the
    /// next note's text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notes: bool,
    /// The reference list, in the style's order.
    pub entries: Vec<WrittenEntry>,
    /// The style hangs each entry's later lines.
    pub hanging_indent: bool,
}

/// One reference-list entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WrittenEntry {
    /// The key the manuscript cites the reference by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Its number or label, when the style sets one in the margin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub margin: Vec<DisplayRun>,
    pub content: Vec<DisplayRun>,
}

impl Engine {
    /// `scanned`'s citations and reference list in `style`.
    pub(super) fn written(
        &self,
        scanned: &Scanned,
        style: &str,
        locale: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<Written, EngineError> {
        let resolved = ibis_csl::ResolvedOutput::new(style, locale).map_err(formatter_error)?;
        let notes = ibis_csl::Formatter::style_writes_notes(style).map_err(formatter_error)?;
        let citations = &scanned.manuscript.citations;
        // Each citation's items, when every reference it cites resolves.
        let mut candidates: Vec<Option<Vec<(CitationItem, &str)>>> = Vec::with_capacity(citations.len());
        for cited in citations {
            let mut items = Vec::with_capacity(cited.cites.len());
            for cite in &cited.cites {
                cancel.check()?;
                let Ok(selected) = select_cited(&scanned.state, cite, cited.scan) else {
                    break;
                };
                let (Ok(prefix), Ok(suffix)) = (affix(&cite.prefix, cited.scan), suffix(cite, cited.scan)) else {
                    break;
                };
                items.push((
                    CitationItem {
                        expected_cite: Some(selected.fingerprints.cite.clone()),
                        form: cited.narrative.then_some(CitationForm::Narrative),
                        locator: cite.locator.clone(),
                        prefix,
                        suffix,
                        suppress_author: cite.suppress_author,
                        ..CitationItem::new(selected.object.id().clone())
                    },
                    cite.key.as_str(),
                ));
            }
            let whole = !items.is_empty() && items.len() == cited.cites.len();
            candidates.push(whole.then_some(items));
        }
        let count: usize = candidates.iter().flatten().map(Vec::len).sum();
        within_document(count)?;
        let snapshot = scanned.state.index.snapshot();
        // A citation the style refuses is written plainer or left out, and the rest written again.
        loop {
            let mut items = Vec::with_capacity(count);
            let mut keys = Vec::with_capacity(count);
            let mut owner = Vec::with_capacity(count);
            let mut clusters = Vec::new();
            let mut order = Vec::new();
            for (index, candidate) in candidates.iter().enumerate() {
                let Some(cites) = candidate else { continue };
                let mut cluster = ibis_csl::Cluster {
                    items: Vec::with_capacity(cites.len()),
                    note: if notes {
                        u32::try_from(clusters.len() + 1).unwrap_or(u32::MAX)
                    } else {
                        0
                    },
                    unsorted: false,
                };
                for (item, key) in cites {
                    cluster.items.push(items.len());
                    owner.push(index);
                    keys.push(*key);
                    items.push(item.clone());
                }
                clusters.push(cluster);
                order.push(index);
            }
            let mut written = Written {
                citations: vec![None; citations.len()],
                notes,
                entries: Vec::new(),
                hanging_indent: false,
            };
            if clusters.is_empty() {
                return Ok(written);
            }
            let answer = self.render_office(
                snapshot,
                &resolved,
                office_request(style, locale, items),
                &clusters,
                cancel,
                &mut |_, _| (),
            )?;
            match answer {
                ibis_csl::DocumentAnswer::Formatted(formatted) => {
                    if formatted.citations.len() != order.len() {
                        return Err(super::super::error(ibis_core::contract::ErrorCode::Internal));
                    }
                    for (index, runs) in order.into_iter().zip(formatted.citations) {
                        written.citations[index] = Some(runs);
                    }
                    written.hanging_indent = formatted.hanging_indent;
                    written.entries = formatted
                        .entries
                        .into_iter()
                        .zip(formatted.entry_items)
                        .map(|(entry, item)| WrittenEntry {
                            key: item.and_then(|item| keys.get(item)).map(|key| (*key).to_owned()),
                            margin: entry.margin,
                            content: entry.content,
                        })
                        .collect();
                    return Ok(written);
                }
                ibis_csl::DocumentAnswer::Refused(refused) if refused.is_empty() => return Ok(written),
                ibis_csl::DocumentAnswer::Refused(refused) => {
                    let mut changed = false;
                    let mut seen = std::collections::HashSet::new();
                    for (item, _) in refused {
                        let Some(&index) = owner.get(item) else { continue };
                        if !seen.insert(index) {
                            continue;
                        }
                        let Some(cites) = &mut candidates[index] else { continue };
                        if cites.iter().any(|(cite, _)| cite.form.is_some()) {
                            // A style without the author in the sentence, as numbered
                            // and note styles are, cites it as it cites any other.
                            for (cite, _) in cites.iter_mut() {
                                cite.form = None;
                            }
                        } else {
                            candidates[index] = None;
                        }
                        changed = true;
                    }
                    if !changed {
                        return Ok(written);
                    }
                }
            }
        }
    }
}
