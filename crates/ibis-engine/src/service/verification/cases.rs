//! A single deduplicated request per review, with no manuscript text.
use super::*;
use crate::online::cases::{self, Case, Holds};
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
    let reply = cases::ask(http, requested, cancel);
    cancel.check()?;
    for (index, item) in pending {
        let row = &mut rows[*index];
        let Some(citation) = item.reporter.clone().filter(|_| !row.problems.contains(&LimitReached)) else {
            continue;
        };
        if !matches!(reply, Ok(None)) {
            row.checked.push(VerificationSource::CourtListener);
        }
        let case = Case {
            citation,
            name: item.title.map(str::to_owned),
            year: item.year.map(i32::from),
        };
        let holds = match &reply {
            Ok(Some(reply)) => case.read(reply),
            _ => Holds::Unanswered,
        };
        if let Holds::Case { decided: Some(_) } | Holds::Another { decided: Some(_), .. } = holds {
            row.problems.push(YearMismatch);
        }
        match holds {
            Holds::Case { .. } => {
                row.status = FoundOnline;
                row.source = Some(VerificationSource::CourtListener);
            }
            Holds::Another { .. } => {
                row.problems.push(TitleMismatch);
                row.status = NotFound;
            }
            Holds::Unclear { link, .. } => {
                row.status = Multiple;
                row.problems.push(Ambiguous);
                row.candidates = link.into_iter().collect();
            }
            Holds::Several { links, .. } => {
                row.status = Multiple;
                row.problems.push(Ambiguous);
                row.candidates = links;
            }
            Holds::Nothing => row.status = NotFound,
            Holds::Unanswered => {
                if row.status == NotChecked {
                    row.problems.push(OnlineUnavailable);
                }
            }
        }
    }
    Ok(())
}
