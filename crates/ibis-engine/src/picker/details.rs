use super::*;
use crate::PreparedCitation;
use crate::service::verification::ConfirmedWork;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
pub(super) fn tidy(mut details: PickerDetails) -> PickerDetails {
    let keep = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    details.locator = details.locator.filter(|locator| !locator.value.trim().is_empty());
    details.prefix = keep(details.prefix);
    details.suffix = keep(details.suffix);
    details
}

pub(super) fn detail_words(text: &str, labels: &[(String, LocatorTerm)]) -> String {
    let text = text.trim();
    let text = text
        .rsplit_once(',')
        .filter(|(_, tail)| ibis_core::locator::settled(tail) == Some(""))
        .map_or(text, |(head, _)| head.trim_end());
    ibis_core::shorthand::read_with_labels_from(text, labels, 0, true)
        .or_else(|| ibis_core::shorthand::read_media(text))
        .map_or_else(|| text.to_owned(), |read| read.search)
}

pub(super) fn locator_kind(row: &PickerRow, details: &PickerDetails) -> LocatorTerm {
    if let Some(locator) = &details.locator {
        return locator.term;
    }
    match row.item_type.as_deref() {
        Some("broadcast" | "motion_picture" | "song") => LocatorTerm::Timestamp,
        Some("legislation" | "regulation") => LocatorTerm::Section,
        _ => LocatorTerm::Page,
    }
}

pub(super) fn not_taken(reason: &str) -> PickerStatus {
    let cause = PickerProblemKind::NotTaken;
    PickerStatus {
        kind: cause.kind(),
        cause,
        text: reason.to_owned(),
        fix: Some(PickerFix::DeliverAgain),
        subject: None,
        item: None,
        occurrence: None,
    }
}

pub(crate) fn moved_index(count: usize, current: Option<usize>, step: i32) -> Option<usize> {
    let last = count.checked_sub(1)? as i64;
    let current = current.map_or(if step > 0 { -1 } else { 0 }, |index| index as i64);
    Some((current + i64::from(step)).clamp(0, last) as usize)
}

pub(super) const QUERY_LIMIT: usize = 64 * 1024;

/// Whether a typed query is short enough to search.
pub(crate) fn accepts_query(query: &str) -> bool {
    query.len() <= QUERY_LIMIT
}

pub(in crate::picker) fn left_out(language: Language, citation: &PreparedCitation, live: bool) -> Option<String> {
    let result = citation.result();
    let numbered = result.notices.contains(&Notice::ReferenceEntry);
    let typed = |loss: &&Loss| {
        loss.reason != LossReason::Flattened
            && matches!(
                loss.field,
                LossField::Locator | LossField::Prefix | LossField::Suffix | LossField::AuthorSuppression
            )
    };
    if let Some(loss) = result.losses.iter().find(typed).filter(|_| !(live && numbered)) {
        let what = catalogue::say(language, &catalogue::id("loss", loss.field), &[]);
        if numbered && loss.field == LossField::Locator {
            return Some(catalogue::say(language, "picker-left-out-numbered", &[("what", &what)]));
        }
        // The same line can leave the picker on a receipt. Keep titles in the details.
        return Some(catalogue::say(language, "app-loss", &[("what", &what)]));
    }
    (!live && result.notices.contains(&Notice::YearSuffixWithheld))
        .then(|| catalogue::say(language, "picker-left-out-year-letters", &[]))
}
/// Only a shown offer counts against the next opening. An answer or dismissal
/// retires a prompt independently of the one-opening cooldown.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct NoticeMemory {
    pub previous_opening_offered: bool,
    pub retired: BTreeSet<String>,
    /// Absent until Done. After a skip the first three visible reminders teach both keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub welcome_practiced: Option<bool>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(in crate::picker) tips_shown: BTreeMap<String, u8>,
    /// The day (counted from 1970) and the catalogue tip chosen for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::picker) daily_tip: Option<(u32, NoticePrompt)>,
    /// The newest crash report answered or dismissed, by when it was written
    /// (seconds since 1970). Only a report written later is offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::picker) crash_report_answered: Option<u64>,
}

impl NoticeMemory {
    pub fn is_empty(&self) -> bool {
        !self.previous_opening_offered
            && self.retired.is_empty()
            && self.welcome_practiced.is_none()
            && self.tips_shown.is_empty()
            && self.daily_tip.is_none()
            && self.crash_report_answered.is_none()
    }
}
pub(super) fn work(record: &Record) -> Option<Fingerprint> {
    let doi = ibis_core::identifier::record_doi(record);
    let authors = record.csl.get("author");
    let year = ibis_core::summary::issued_year(record.csl.get("issued"));
    let title = record.csl.get("title")?.as_str()?.trim();
    if doi.is_none() && (title.is_empty() || authors.is_none() && year.is_none()) {
        return None;
    }
    let title = (doi.is_none() || authors.is_none()).then_some(title);
    Some(Fingerprint::of_bytes(
        &serde_json::to_vec(&(doi, title, authors, year)).ok()?,
    ))
}

fn title_work(title: &str) -> Fingerprint {
    Fingerprint::of_bytes(format!("title:{title}").as_bytes())
}

/// A saved repeat keeps the same requirements on the shelf as in the list.
pub(in crate::picker) fn can_repeat(record: &Record, expected: &Fingerprint, details: &PickerDetails) -> bool {
    let current = work(record).or_else(|| ConfirmedWork::read(record).title_only().map(title_work));
    if current.as_ref() != Some(expected) {
        return false;
    }
    if let Some(page) = &details.locator
        && page.term == LocatorTerm::Page
        && let Some(pages) = record.csl.get("page")
    {
        return !crate::service::verification::outside(&page.value, pages);
    }
    true
}
