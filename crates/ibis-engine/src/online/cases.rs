//! Reported cases at CourtListener. One request carries every volume,
//! reporter and page asked about, and never a name or the text around it.
use super::{Http, OnlineService, legal};
use crate::Cancellation;
use crate::service::accounts;
use ibis_core::contract::{Csl, EngineError};
use ibis_core::search::normalize;
use serde_json::Value;

/// One request's worth, below the 60 cases a minute CourtListener answers.
pub(crate) const MAX_CASES: usize = 50;

/// The cases shown when several begin on one page.
const MAX_LINKS: usize = 25;

/// A case as it is cited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Case {
    pub citation: String,
    pub name: Option<String>,
    pub year: Option<i32>,
}

/// What CourtListener holds at a citation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Holds {
    /// The case, and the year it was decided when the citation gives another.
    Case {
        decided: Option<i32>,
    },
    /// A case with other parties.
    Another {
        name: String,
        link: Option<String>,
        decided: Option<i32>,
    },
    /// Several cases begin on that page. `named` when one has the cited parties.
    Several {
        links: Vec<String>,
        named: bool,
    },
    Nothing,
    /// It didn't answer for this citation.
    Unanswered,
}

impl Case {
    /// The case a library's record names, when its reporter is one CourtListener reads.
    pub fn of_record(csl: &Csl) -> Option<Self> {
        Some(Self {
            citation: legal::record_case(csl)?,
            name: csl["title"].as_str().map(ibis_core::model::strip_markup),
            year: csl["issued"]["date-parts"][0][0]
                .as_i64()
                .and_then(|year| year.try_into().ok()),
        })
    }

    pub fn read(&self, reply: &Value) -> Holds {
        let mut entries = reply
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| entry["citation"].as_str() == Some(&self.citation));
        let (Some(entry), None) = (entries.next(), entries.next()) else {
            return Holds::Unanswered;
        };
        let Some(clusters) = entry["clusters"].as_array() else {
            return Holds::Unanswered;
        };
        match (entry["status"].as_u64(), clusters.as_slice()) {
            (Some(404), []) => Holds::Nothing,
            (Some(300), _) | (Some(200), [_, _, ..]) => Holds::Several {
                links: clusters.iter().filter_map(link).take(MAX_LINKS).collect(),
                named: clusters.iter().any(|cluster| self.names(cluster)),
            },
            (Some(200), [cluster]) => self.one(cluster).unwrap_or(Holds::Unanswered),
            _ => Holds::Unanswered,
        }
    }

    fn one(&self, cluster: &Value) -> Option<Holds> {
        let name = cluster["case_name"].as_str().filter(|name| !name.trim().is_empty())?;
        let decided = cluster["date_filed"]
            .as_str()?
            .parse::<jiff::civil::Date>()
            .ok()?
            .year();
        cluster["citations"]
            .as_array()?
            .iter()
            .any(|cite| {
                legal::matches_reporter(Some(&self.citation), &cite["volume"], &cite["reporter"], &cite["page"])
            })
            .then_some(())?;
        let decided = (self.year.is_some_and(|year| year != i32::from(decided))).then(|| i32::from(decided));
        Some(if self.names(cluster) {
            Holds::Case { decided }
        } else {
            Holds::Another {
                name: ibis_core::model::strip_markup(name),
                link: link(cluster),
                decided,
            }
        })
    }

    /// Whether a cited name can be the cluster's. Writers shorten parties as
    /// they like, so each side needs only one word in common, "Bd. of Educ."
    /// for "Board of Education" among them.
    fn names(&self, cluster: &Value) -> bool {
        let Some(cited) = self.name.as_deref() else {
            return true;
        };
        ["case_name", "case_name_full"]
            .into_iter()
            .filter_map(|field| cluster[field].as_str())
            .any(|held| same_parties(cited, held))
    }
}

/// Ask about every distinct citation at once. `None` without a token.
pub(crate) fn ask<'a>(
    http: &Http,
    citations: impl IntoIterator<Item = &'a str>,
    cancel: &Cancellation,
) -> Result<Option<Value>, EngineError> {
    http.require(OnlineService::CourtListener)?;
    let Some(token) = token()? else {
        return Ok(None);
    };
    let mut asked: Vec<&str> = Vec::new();
    for citation in citations {
        if !asked.contains(&citation) {
            asked.push(citation);
        }
    }
    let response = http.court_listener(&asked.join("\n"), &token, cancel)?;
    cancel.check()?;
    super::metadata_response(response).map(Some)
}

/// The token saved in Settings. A server without a password store can name it
/// in its environment.
fn token() -> Result<Option<String>, EngineError> {
    if cfg!(test) {
        return Ok(Some("invented".into()));
    }
    if let Some(token) = std::env::var("COURTLISTENER_API_TOKEN")
        .ok()
        .filter(|token| accounts::valid_token(token.trim()))
    {
        return Ok(Some(token.trim().to_owned()));
    }
    accounts::read(accounts::COURTS.store)
}

fn link(cluster: &Value) -> Option<String> {
    Some(format!(
        "https://www.courtlistener.com/opinion/{}/",
        cluster["id"].as_u64()?
    ))
}

fn same_parties(cited: &str, held: &str) -> bool {
    let sides = |name: &str| {
        let name = ibis_core::model::strip_markup(name)
            .to_lowercase()
            .replace("u.s.", "united states")
            .replace(" vs. ", " v. ")
            .replace(" vs ", " v. ");
        name.split(" v. ").map(words).collect::<Vec<_>>()
    };
    let (cited, held) = (sides(cited), sides(held));
    // "In re Vale" against "Vale v. Northwind" and the like: any party will do.
    if cited.len() != held.len() {
        return shared(&cited.concat(), &held.concat());
    }
    cited.iter().zip(&held).all(|(a, b)| shared(a, b))
}

/// The words that tell one party from another.
fn words(side: &str) -> Vec<String> {
    const COMMON: [&str; 14] = [
        "of", "the", "and", "in", "re", "ex", "rel", "inc", "co", "corp", "llc", "ltd", "et", "al",
    ];
    let words: Vec<_> = normalize(&side.replace(['\'', '’'], ""))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let telling: Vec<_> = words
        .iter()
        .filter(|word| !COMMON.contains(&word.as_str()))
        .cloned()
        .collect();
    if telling.is_empty() { words } else { telling }
}

fn shared(a: &[String], b: &[String]) -> bool {
    a.iter().any(|a| {
        b.iter().any(|b| {
            let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
            // "Educ" stands for Education and "Natl" for National.
            a == b || short.chars().count() >= 3 && abbreviates(short, long)
        })
    })
}

/// Same first two letters, then the rest in order: Educ, Natl, Dept, Commn.
fn abbreviates(short: &str, long: &str) -> bool {
    if !short.chars().zip(long.chars()).take(2).all(|(a, b)| a == b) {
        return false;
    }
    let mut rest = long.chars();
    short.chars().all(|c| rest.any(|l| l == c))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn asked(name: &str, held: &str) -> Holds {
        let case = Case {
            citation: "123 F.3d 456".into(),
            name: Some(name.into()),
            year: Some(1999),
        };
        case.read(&json!([{"citation": "123 F.3d 456", "status": 200, "clusters": [{
            "id": 7, "case_name": held, "date_filed": "1999-05-01",
            "citations": [{"volume": 123, "reporter": "F.3d", "page": "456"}],
        }]}]))
    }

    #[test]
    fn shortened_parties_are_the_same_case_and_other_parties_are_not() {
        for (cited, held) in [
            ("Vale v. Northwind", "Vale v. Northwind Trading Co., Inc."),
            (
                "Vale v. Northwind Bd. of Educ.",
                "Vale v. Board of Education of Northwind",
            ),
            ("Vale v. Bd. of Educ.", "Vale v. Board of Education"),
            ("Vale v. Dep’t of Tides", "Vale v. Department of Tides"),
            ("United States v. Vale", "U.S. v. Vale"),
            ("Vale vs. Northwind", "Vale v. Northwind"),
            ("In re Vale", "In the Matter of Vale"),
        ] {
            assert_eq!(asked(cited, held), Holds::Case { decided: None }, "{cited} / {held}");
        }
        for (cited, held) in [
            ("United States v. Vale", "United States v. Fen"),
            ("Vale v. Northwind", "Fen v. Northwind"),
            ("Vale Co. v. Fen", "Eastwind Co. v. Fen"),
            ("In re Vale", "In re Fen"),
        ] {
            assert!(matches!(asked(cited, held), Holds::Another { .. }), "{cited} / {held}");
        }
    }

    #[test]
    fn a_reply_that_cannot_be_read_is_no_answer() {
        let case = Case {
            citation: "123 F.3d 456".into(),
            name: None,
            year: None,
        };
        for reply in [
            json!({}),
            json!([]),
            json!([{"citation": "123 F.3d 456", "status": 429, "clusters": []}]),
            json!([{"citation": "9 U.S. 9", "status": 404, "clusters": []}]),
            json!([{"citation": "123 F.3d 456", "status": 200, "clusters": [{"id": 1}]}]),
        ] {
            assert_eq!(case.read(&reply), Holds::Unanswered, "{reply}");
        }
        assert_eq!(
            case.read(&json!([{"citation": "123 F.3d 456", "status": 404, "clusters": []}])),
            Holds::Nothing
        );
    }
}
