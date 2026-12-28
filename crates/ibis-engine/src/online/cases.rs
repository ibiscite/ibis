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
    /// Several cases begin on that page.
    Several {
        links: Vec<String>,
        parties: Parties,
    },
    Nothing,
    /// It didn't answer for this citation.
    Unanswered,
}

/// Whether one of several cases has the cited parties.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parties {
    Cited,
    Others,
    /// The citation or a case on that page has no name to compare.
    Unknown,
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
                parties: self.among(clusters),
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
        Some(if self.names(cluster) != Some(false) {
            Holds::Case { decided }
        } else {
            Holds::Another {
                name: ibis_core::model::strip_markup(name),
                link: link(cluster),
                decided,
            }
        })
    }

    fn among(&self, clusters: &[Value]) -> Parties {
        let named: Vec<_> = clusters.iter().map(|cluster| self.names(cluster)).collect();
        if named.contains(&Some(true)) {
            Parties::Cited
        } else if named.is_empty() || named.contains(&None) {
            Parties::Unknown
        } else {
            Parties::Others
        }
    }

    /// Whether the cited name can be the cluster's, or `None` when either has
    /// no name. Writers shorten parties as they like, so each side needs only
    /// one telling word in common.
    fn names(&self, cluster: &Value) -> Option<bool> {
        let cited = self.name.as_deref().filter(|name| !words(name).is_empty())?;
        let held: Vec<_> = ["case_name", "case_name_full"]
            .into_iter()
            .filter_map(|field| cluster[field].as_str())
            .filter(|name| !words(name).is_empty())
            .collect();
        (!held.is_empty()).then(|| held.iter().any(|held| same_parties(cited, held)))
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

fn token() -> Result<Option<String>, EngineError> {
    if cfg!(test) {
        return Ok(Some("invented".into()));
    }
    Ok(accounts::token(&accounts::COURTS)?.map(|(token, _)| token))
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
            .replace("u. s.", "united states")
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

/// The words of a party's name, without the ones that join them.
fn words(side: &str) -> Vec<String> {
    const JOINING: [&str; 14] = [
        "of", "the", "and", "in", "re", "ex", "rel", "inc", "co", "corp", "llc", "ltd", "et", "al",
    ];
    let words: Vec<_> = normalize(&side.replace(['\'', '’'], ""))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .flat_map(|word| match word {
            "us" | "usa" => vec!["united", "states"],
            "bd" => vec!["board"],
            "cty" => vec!["county"],
            _ => vec![word],
        })
        .map(str::to_owned)
        .collect();
    let telling: Vec<_> = words
        .iter()
        .filter(|word| !JOINING.contains(&word.as_str()))
        .cloned()
        .collect();
    if telling.is_empty() { words } else { telling }
}

/// Words that many parties share, so that one alone names none of them.
fn shared_by_many(word: &str) -> bool {
    const KINDS: [&str; 42] = [
        "state",
        "states",
        "united",
        "america",
        "people",
        "commonwealth",
        "city",
        "county",
        "town",
        "township",
        "village",
        "borough",
        "district",
        "dist",
        "government",
        "govt",
        "department",
        "dept",
        "board",
        "commission",
        "commn",
        "comm",
        "committee",
        "agency",
        "bureau",
        "office",
        "authority",
        "auth",
        "school",
        "sch",
        "education",
        "educ",
        "university",
        "univ",
        "national",
        "natl",
        "american",
        "association",
        "assn",
        "company",
        "bank",
        "matter",
    ];
    KINDS.contains(&word)
}

/// Whether both can be one party: they share a telling word, or one is only a
/// kind of party, as State or Board of Education, and the other is of that kind.
fn shared(a: &[String], b: &[String]) -> bool {
    let telling = |words: &[String]| {
        words
            .iter()
            .filter(|word| !shared_by_many(word))
            .cloned()
            .collect::<Vec<_>>()
    };
    let held = |word: &String, by: &[String]| by.iter().any(|other| same_word(word, other));
    let of_kind = |kind: &[String], by: &[String]| !kind.is_empty() && kind.iter().all(|word| held(word, by));
    let (tells_a, tells_b) = (telling(a), telling(b));
    match (tells_a.is_empty(), tells_b.is_empty()) {
        (false, false) => tells_a.iter().any(|word| held(word, &tells_b)),
        (true, false) => of_kind(a, b),
        (false, true) => of_kind(b, a),
        (true, true) => of_kind(a, b) || of_kind(b, a),
    }
}

/// "Educ" stands for Education and "Natl" for National.
fn same_word(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    a == b || short.chars().count() >= 3 && abbreviates(short, long)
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
            ("US v. Vale", "United States v. Vale"),
            ("State v. Vale", "State of Northwind v. Vale"),
            ("United States v. Vale", "United States of America v. Vale"),
            ("Northwind v. Vale", "State of Northwind v. Vale"),
        ] {
            assert_eq!(asked(cited, held), Holds::Case { decided: None }, "{cited} / {held}");
        }
        for (cited, held) in [
            ("United States v. Vale", "United States v. Fen"),
            ("Vale v. Northwind", "Fen v. Northwind"),
            ("Vale Co. v. Fen", "Eastwind Co. v. Fen"),
            ("In re Vale", "In re Fen"),
            ("State of Northwind v. Vale", "State of Southwind v. Vale"),
            ("United States v. Vale", "State of Northwind v. Vale"),
            ("City of Northwind v. Vale", "City of Southwind v. Vale"),
            (
                "Vale v. Northwind Bd. of Educ.",
                "Vale v. Board of Education of Southwind",
            ),
        ] {
            assert!(matches!(asked(cited, held), Holds::Another { .. }), "{cited} / {held}");
        }
    }

    #[test]
    fn several_cases_without_names_are_not_said_to_have_other_parties() {
        let asked = |name: Option<&str>, held: &[&str]| {
            let case = Case {
                citation: "123 F.3d 456".into(),
                name: name.map(str::to_owned),
                year: None,
            };
            let clusters: Vec<_> = held.iter().map(|held| json!({"id": 7, "case_name": held})).collect();
            match case.read(&json!([{"citation": "123 F.3d 456", "status": 300, "clusters": clusters}])) {
                Holds::Several { parties, .. } => parties,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(asked(Some("Vale v. Fen"), &["", "Vale v. Fen"]), Parties::Cited);
        assert_eq!(asked(Some("Vale v. Fen"), &["", "Reed v. Fen"]), Parties::Unknown);
        assert_eq!(
            asked(Some("Vale v. Fen"), &["Reed v. Fen", "In re Reed"]),
            Parties::Others
        );
        assert_eq!(asked(None, &["Reed v. Fen", "In re Reed"]), Parties::Unknown);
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
