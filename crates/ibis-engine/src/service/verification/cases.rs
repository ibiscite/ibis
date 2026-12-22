//! A single deduplicated request per review, with no manuscript text.
use super::*;
use crate::online::legal;
use VerificationProblem::*;
use VerificationStatus::{Ambiguous as Multiple, FoundOnline, NotChecked, NotFound};

pub(super) fn check(
    http: Option<&online::http::Http>,
    pending: &[(usize, Evidence<'_>)],
    rows: &mut [VerifiedCitation],
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let Some(http) = http.filter(|client| client.allows(OnlineService::CourtListener)) else {
        return Ok(());
    };
    let mut requested = Vec::new();
    for (index, item) in pending {
        if let Some(id) = item.reporter.as_deref()
            && !requested.contains(&id)
        {
            if requested.len() == MAX_ONLINE {
                rows[*index].problems.push(LimitReached);
            } else {
                requested.push(id);
            }
        }
    }
    if requested.is_empty() {
        return Ok(());
    }
    let reply = legal::court_listener(http, &requested.join("\n"), cancel);
    cancel.check()?;
    for (index, item) in pending {
        let row = &mut rows[*index];
        if row.problems.contains(&LimitReached) {
            continue;
        }
        if !matches!(reply, Ok(None)) {
            row.checked.push(VerificationSource::CourtListener);
        }
        let result = reply.as_ref().ok().and_then(Option::as_ref).and_then(Value::as_array);
        let mut matches = result
            .into_iter()
            .flatten()
            .filter(|entry| entry["citation"].as_str() == item.reporter.as_deref());
        if let Some(entry) = matches.next()
            && matches.next().is_none()
        {
            compare(entry, item, row);
        }
        if row.status == NotChecked {
            row.problems.push(OnlineUnavailable);
        }
    }
    Ok(())
}

fn compare(entry: &Value, item: &Evidence<'_>, row: &mut VerifiedCitation) {
    let Some(clusters) = entry["clusters"].as_array() else {
        return;
    };
    match (entry["status"].as_u64(), clusters.as_slice()) {
        (Some(404), []) => row.status = NotFound,
        (Some(300), _) | (Some(200), [_, _, ..]) => {
            row.status = Multiple;
            row.problems.push(Ambiguous);
            row.candidates = clusters
                .iter()
                .filter_map(|cluster| cluster["id"].as_u64())
                .take(MAX_ONLINE)
                .map(|id| format!("https://www.courtlistener.com/opinion/{id}/"))
                .collect();
        }
        (Some(200), [cluster]) => {
            let Some(title) = cluster["case_name"].as_str().filter(|t| !t.trim().is_empty()) else {
                return;
            };
            let Some(date) = cluster["date_filed"]
                .as_str()
                .and_then(|d| d.parse::<jiff::civil::Date>().ok())
            else {
                return;
            };
            if !cluster["citations"].as_array().is_some_and(|citations| {
                citations.iter().any(|cite| {
                    legal::matches_reporter(
                        item.reporter.as_deref(),
                        &cite["volume"],
                        &cite["reporter"],
                        &cite["page"],
                    )
                })
            }) {
                return;
            }
            if item.year.is_some_and(|year| i32::from(year) != i32::from(date.year())) {
                row.problems.push(YearMismatch);
            }
            if item.title.is_some_and(|name| title_words(name) != title_words(title)) {
                row.problems.push(TitleMismatch);
                row.status = NotFound;
            } else {
                row.status = FoundOnline;
                row.source = Some(VerificationSource::CourtListener);
            }
        }
        _ => {}
    }
}
