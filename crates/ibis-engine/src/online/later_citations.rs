//! A checked paper that came out after a work was withdrawn and still lists
//! it as a reference. Everything is read from the Crossref answers a
//! retraction check already gets: nothing more is asked for. Unknown dates,
//! links and withdrawals say nothing.
use super::status::{self, Status};
use super::{RetractionCheck, RetractionStatus, UpdateKind, WorkUpdate, array, doi_value, lookup_crossref};
use crate::Engine;
use ibis_core::identifier::record_doi;
use jiff::civil::Date;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// A checked paper published after Retraction Watch's date for the
/// withdrawal of a work in its own reference list.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct LaterCitation {
    /// The checked paper.
    pub doi: String,
    /// Its earliest publication date at Crossref, as precise as given there.
    pub published: String,
    /// The withdrawn work, as the paper's publisher gave its DOI in the reference list.
    pub cites: String,
    /// The date Retraction Watch gives for the retraction or withdrawal.
    pub withdrawn: String,
    /// For a manuscript: whether it also cites the withdrawn work's DOI itself.
    /// Absent when it cites a work whose DOI Ibis doesn't know, or no manuscript was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cited_directly: Option<bool>,
}

/// What one Crossref answer says that this check needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Facts {
    published: Option<String>,
    pub(super) withdrawn: Option<String>,
    /// DOIs in lowercase.
    references: BTreeSet<String>,
}

impl Facts {
    /// Read Crossref's `message` for `doi`. An answer about another DOI says nothing.
    pub(crate) fn read(message: &Value, doi: &str) -> Self {
        if doi_value(&message["DOI"]).is_none_or(|answered| !answered.eq_ignore_ascii_case(doi)) {
            return Self::default();
        }
        // The first day a paper can have come out decides, whichever date names
        // it. One that can't be read may be the earliest, so then none is known.
        let published = [
            "published",
            "published-online",
            "published-print",
            "published-other",
            "posted",
            "issued",
        ]
        .into_iter()
        .map(|field| &message[field])
        .filter(|given| !given.is_null())
        .map(date)
        .collect::<Option<Vec<_>>>()
        .and_then(|dates| dates.into_iter().min_by_key(|text| span(text).map(|(first, _)| first)));
        // Establish the original's chronology before saving the date. Later
        // checks may have only this cached evidence, not the original record.
        let withdrawn =
            withdrawn(message).filter(|day| published.as_deref().is_some_and(|start| certainly_after(day, start)));
        Self {
            published,
            withdrawn,
            // Crossref adds DOIs of its own by comparing text, which can name
            // another work. Only a DOI the publisher gave is a certain link.
            references: array(&message["reference"])
                .filter(|reference| reference["doi-asserted-by"] == "publisher")
                .filter_map(|reference| doi_value(&reference["DOI"]))
                .map(|cited| cited.to_lowercase())
                .filter(|cited| !cited.eq_ignore_ascii_case(doi))
                .collect(),
        }
    }
}

/// The latest date Retraction Watch gives for a retraction or withdrawal.
/// None for a work reinstated since, or when one of its entries has no date.
fn withdrawn(message: &Value) -> Option<String> {
    let kind = |update: &Value| update["type"].as_str().and_then(lookup_crossref::update_kind);
    let updates = || array(&message["updated-by"]);
    if updates().any(|update| kind(update) == Some(UpdateKind::Reinstated)) {
        return None;
    }
    updates()
        .filter(|update| update["source"] == "retraction-watch")
        .filter(|update| matches!(kind(update), Some(UpdateKind::Retracted | UpdateKind::Withdrawn)))
        .map(|update| date(&update["updated"]))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max_by_key(|text| span(text).map(|(_, last)| last))
}

/// A Crossref date as `2026`, `2026-03` or `2026-03-04`.
fn date(value: &Value) -> Option<String> {
    let [parts] = value["date-parts"].as_array()?.as_slice() else {
        return None;
    };
    let parts = parts
        .as_array()?
        .iter()
        .map(Value::as_u64)
        .collect::<Option<Vec<_>>>()?;
    let text = match parts.as_slice() {
        [year] => format!("{year:04}"),
        [year, month] => format!("{year:04}-{month:02}"),
        [year, month, day] => format!("{year:04}-{month:02}-{day:02}"),
        _ => return None,
    };
    span(&text).is_some().then_some(text)
}

/// The first and last day a date can mean: a year alone is any day in it.
fn span(text: &str) -> Option<(Date, Date)> {
    let mut parts = text.split('-');
    let year = parts.next()?.parse::<i16>().ok().filter(|year| *year > 0)?;
    let month = parts.next().map(str::parse::<i8>).transpose().ok()?;
    let day = parts.next().map(str::parse::<i8>).transpose().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let first = Date::new(year, month.unwrap_or(1), day.unwrap_or(1)).ok()?;
    let last = match (month, day) {
        (_, Some(_)) => first,
        (Some(_), None) => first.last_of_month(),
        (None, None) => first.last_of_year(),
    };
    Some((first, last))
}

/// Overlapping ranges, such as one day in 2020 and all of 2020, leave the order unknown.
fn certainly_after(later: &str, earlier: &str) -> bool {
    span(later)
        .zip(span(earlier))
        .is_some_and(|((first, _), (_, last))| first > last)
}

/// Whether Ibis knows the DOI of every work `document` cites, so that one
/// missing from them is not cited. A DOI typed in the text means a reference
/// written by hand, and others beside it may have none.
pub(super) fn knows_every_doi(document: &crate::OnlineDocument) -> bool {
    let snapshot = &document.snapshot;
    let cited: Option<BTreeSet<String>> = match &document.items {
        Some(items) => items
            .iter()
            .map(|item| record_doi(snapshot.get(item)?.object.as_record()?))
            .collect(),
        None => snapshot
            .objects()
            .iter()
            .filter_map(|found| found.object.as_record())
            .map(record_doi)
            .collect(),
    };
    document.unresolved == 0
        && cited.is_some_and(|cited| {
            let mut typed = document.links.dois.iter();
            typed.all(|typed| cited.iter().any(|doi| doi.eq_ignore_ascii_case(typed)))
        })
}

/// The kept checks `engine` may draw on. They cover everything the person ever
/// checked, so an AI app, or a shortcut let into some libraries only, gets none:
/// its answer rests on its own request.
pub(super) fn kept(engine: &Engine, settings: &std::path::Path) -> std::sync::Arc<Status> {
    if engine.for_ai_app || engine.limited_to_granted() {
        return Default::default();
    }
    status::read(settings)
}

/// Whether `updates` of one work say that `doi` is a notice about it.
fn names_notice(updates: &[WorkUpdate], doi: &str) -> bool {
    updates.iter().any(|update| {
        !update.is_notice
            && update
                .related_doi
                .as_ref()
                .is_some_and(|notice| notice.eq_ignore_ascii_case(doi))
    })
}

/// The later citations among `checks`. A withdrawal is known from these
/// checks or from one in `kept`. `every_doi` says for a manuscript whether
/// [`knows_every_doi`]; it is None when no manuscript was checked.
pub(super) fn find(checks: &[RetractionCheck], kept: &Status, every_doi: Option<bool>) -> Vec<LaterCitation> {
    let checked: BTreeMap<String, &RetractionCheck> =
        checks.iter().map(|check| (check.doi.to_lowercase(), check)).collect();
    let mut found = Vec::new();
    for check in checks {
        let Some(published) = &check.facts.published else {
            continue;
        };
        for cites in &check.facts.references {
            let now = checked.get(cites);
            let before = status::retraction(kept, cites);
            let withdrawn = match now {
                Some(cited) if cited.status != RetractionStatus::CouldNotCheck => cited.facts.withdrawn.as_deref(),
                _ => before.and_then(|entry| entry.withdrawn.as_deref()),
            };
            let Some(withdrawn) = withdrawn.filter(|withdrawn| certainly_after(published, withdrawn)) else {
                continue;
            };
            // A retraction notice has to name the work it withdraws. Crossref
            // can say so on either record, not always on both.
            let notice = check.updates.iter().any(|update| {
                update.is_notice
                    && update
                        .related_doi
                        .as_ref()
                        .is_none_or(|about| about.eq_ignore_ascii_case(cites))
            }) || now.is_some_and(|cited| names_notice(&cited.updates, &check.doi))
                || before.is_some_and(|entry| names_notice(&entry.updates, &check.doi));
            if notice {
                continue;
            }
            found.push(LaterCitation {
                doi: check.doi.clone(),
                published: published.clone(),
                cites: cites.clone(),
                withdrawn: withdrawn.to_owned(),
                cited_directly: every_doi.and_then(|every_doi| {
                    let direct = now.is_some();
                    (direct || every_doi).then_some(direct)
                }),
            });
        }
    }
    found
}

impl LaterCitation {
    pub(crate) fn message(&self, say: impl Fn(&str, &[(&str, &str)]) -> String) -> String {
        let finding = say(
            "later-citation",
            &[
                ("doi", &self.doi),
                ("published", &self.published),
                ("cited", &self.cites),
                ("withdrawn", &self.withdrawn),
            ],
        );
        let id = match self.cited_directly {
            Some(true) => "later-citation-direct",
            Some(false) => "later-citation-indirect",
            None => return finding,
        };
        say(id, &[("finding", &finding), ("cited", &self.cites)])
    }
}

#[cfg(test)]
mod tests {
    use super::super::status::DoiStatus;
    use super::*;
    use serde_json::json;

    const CITING: &str = "10.5555/later-citing";
    const CITED: &str = "10.5555/later-withdrawn";

    fn check(doi: &str, mut message: Value) -> RetractionCheck {
        message["DOI"] = doi.to_uppercase().into();
        let (status, updates) = lookup_crossref::project(&message, doi);
        RetractionCheck {
            doi: doi.into(),
            status,
            updates,
            facts: Facts::read(&message, doi),
        }
    }

    fn citing(published: Value) -> Value {
        json!({
            "published": {"date-parts": [published]},
            "reference": [{"DOI": CITED.to_uppercase(), "doi-asserted-by": "publisher"}],
        })
    }

    fn update(kind: &str, source: &str, day: Value) -> Value {
        json!({"type": kind, "source": source, "DOI": "10.5555/later-notice", "updated": {"date-parts": [day]}})
    }

    fn withdrawn(updates: Value) -> Value {
        json!({"published": {"date-parts": [[2015]]}, "updated-by": updates})
    }

    fn retracted(day: Value) -> Value {
        withdrawn(json!([update("retraction", "retraction-watch", day)]))
    }

    fn found(citing: Value, cited: Value) -> Vec<LaterCitation> {
        find(
            &[check(CITING, citing), check(CITED, cited)],
            &Status::default(),
            Some(true),
        )
    }

    #[test]
    fn a_paper_published_after_the_withdrawal_of_a_work_it_cites_is_named() {
        assert_eq!(
            found(citing(json!([2020, 3, 5])), retracted(json!([2020, 3, 4]))),
            [LaterCitation {
                doi: CITING.into(),
                published: "2020-03-05".into(),
                cites: CITED.into(),
                withdrawn: "2020-03-04".into(),
                cited_directly: Some(true),
            }]
        );
        for published in [json!([2020, 4]), json!([2021])] {
            assert_eq!(found(citing(published), retracted(json!([2020, 3, 4]))).len(), 1);
        }
    }

    #[test]
    fn a_withdrawal_without_an_earlier_original_is_neither_used_nor_kept_as_evidence() {
        for published in [
            Value::Null,
            json!({"date-parts": [[2020]]}),
            json!({"date-parts": [[2021]]}),
        ] {
            let mut original = retracted(json!([2020, 3, 4]));
            original["published"] = published;
            assert!(found(citing(json!([2022])), original.clone()).is_empty());
            assert!(check(CITED, original).facts.withdrawn.is_none());
        }
    }

    #[test]
    fn dates_that_do_not_settle_the_order_say_nothing() {
        let day = || retracted(json!([2020, 3, 4]));
        for published in [
            json!([2020]),
            json!([2020, 3]),
            json!([2020, 3, 4]),
            json!([2020, 3, 3]),
            json!([2019]),
            json!([null]),
            json!([2021, 13]),
            json!([2021, 2, 30]),
        ] {
            assert!(found(citing(published.clone()), day()).is_empty(), "{published}");
        }
        assert!(found(citing(json!([2020, 12, 31])), retracted(json!([2020]))).is_empty());
        // A paper online before the withdrawal, and in print after it, came out before.
        let mut early = citing(json!([2021, 1, 1]));
        early["published-online"] = json!({"date-parts": [[2020, 1, 1]]});
        assert!(found(early, day()).is_empty());
        // An unreadable date may be an earlier one. A missing one is no evidence.
        for (online, count) in [
            (json!({"date-parts": [[2019, 13]]}), 0),
            (json!({"date-parts": [[2019, null]]}), 0),
            (json!({"date-parts": [[null]]}), 0),
            (json!({"date-parts": [[2021], [2019]]}), 0),
            (json!({"date-time": "2019"}), 0),
            (json!("2019"), 0),
            (json!(null), 1),
        ] {
            let mut print = citing(json!([2021, 1, 1]));
            print["published-online"] = online.clone();
            assert_eq!(found(print, day()).len(), count, "{online}");
        }
    }

    #[test]
    fn only_a_dated_retraction_watch_withdrawal_counts() {
        let day = || json!([2018, 1, 2]);
        let watch = |kind| update(kind, "retraction-watch", day());
        for updates in [
            json!([]),
            json!([watch("correction")]),
            json!([watch("expression_of_concern")]),
            json!([watch("partial_retraction")]),
            json!([update("retraction", "publisher", day())]),
            json!([watch("retraction"), watch("reinstatement")]),
            json!([{"type": "retraction", "source": "retraction-watch"}]),
            json!([watch("retraction"), {"type": "retraction", "source": "retraction-watch"}]),
        ] {
            assert!(
                found(citing(json!([2020])), withdrawn(updates.clone())).is_empty(),
                "{updates}"
            );
        }
        // With two withdrawals the later date decides.
        let twice = withdrawn(json!([
            watch("retraction"),
            update("withdrawal", "retraction-watch", json!([2022, 1, 1]))
        ]));
        assert!(found(citing(json!([2020])), twice.clone()).is_empty());
        assert_eq!(found(citing(json!([2023])), twice)[0].withdrawn, "2022-01-01");
    }

    #[test]
    fn an_uncertain_link_an_unrelated_work_or_the_notice_itself_is_left_alone() {
        let day = || retracted(json!([2018, 1, 2]));
        for reference in [
            json!({"DOI": CITED, "doi-asserted-by": "crossref"}),
            json!({"DOI": CITED}),
            json!({"DOI": "10.5555/later-other", "doi-asserted-by": "publisher"}),
            json!({"unstructured": format!("Invented tides. {CITED}")}),
        ] {
            let mut paper = citing(json!([2020]));
            paper["reference"] = json!([reference]);
            assert!(found(paper, day()).is_empty(), "{reference}");
        }
        let mut notice = citing(json!([2020]));
        notice["update-to"] = json!([{"type": "retraction", "DOI": CITED}]);
        assert!(found(notice, day()).is_empty());
        // Only the withdrawn work's record names the notice, now or when last checked.
        let mut named = day();
        named["updated-by"][0]["DOI"] = CITING.to_uppercase().into();
        assert!(found(citing(json!([2020])), named.clone()).is_empty());
        let named = check(CITED, named);
        let mut kept = Status::default();
        let entry = DoiStatus {
            retraction_checked: Some(status::now()),
            retraction: Some(named.status),
            updates: named.updates,
            withdrawn: named.facts.withdrawn,
            ..DoiStatus::default()
        };
        kept.dois.insert(CITED.into(), entry);
        let paper = check(CITING, citing(json!([2020])));
        assert!(find(std::slice::from_ref(&paper), &kept, Some(true)).is_empty());
        assert!(find(&[paper, check(CITED, day())], &kept, Some(true)).is_empty());
        // A withdrawn work that lists itself does not cite a different paper.
        let mut own = day();
        own["published"] = json!({"date-parts": [[2020]]});
        own["reference"] = json!([{"DOI": CITED, "doi-asserted-by": "publisher"}]);
        assert!(find(&[check(CITED, own)], &Status::default(), None).is_empty());
        // Crossref answered about another work.
        let mut other = citing(json!([2020]));
        other["DOI"] = "10.5555/later-other".into();
        assert_eq!(Facts::read(&other, CITING), Facts::default());
    }

    #[test]
    fn a_kept_check_names_a_withdrawn_work_the_document_does_not_cite() {
        let entry = |age: u64| DoiStatus {
            retraction_checked: Some(status::now() - age),
            retraction: Some(RetractionStatus::UpdatesListed),
            updates: vec![WorkUpdate {
                kind: UpdateKind::Retracted,
                is_notice: false,
                related_doi: None,
            }],
            withdrawn: Some("2018-01-02".into()),
            ..DoiStatus::default()
        };
        let checks = [check(CITING, citing(json!([2020])))];
        let mut kept = Status::default();
        kept.dois.insert(CITED.into(), entry(0));
        let direct = |every_doi| find(&checks, &kept, every_doi)[0].cited_directly;
        assert_eq!(direct(Some(true)), Some(false));
        // A citation without a known DOI may be the withdrawn work itself.
        assert_eq!(direct(Some(false)), None);
        assert_eq!(direct(None), None);
        // What Crossref says now replaces what was kept.
        let both = [checks[0].clone(), check(CITED, withdrawn(json!([])))];
        assert!(find(&both, &kept, Some(true)).is_empty());
        // An old check, or none, is not evidence.
        kept.dois.insert(CITED.into(), entry(status::DOI_TTL + 1));
        assert!(find(&checks, &kept, Some(true)).is_empty());
        assert!(find(&checks, &Status::default(), Some(true)).is_empty());
    }
}
