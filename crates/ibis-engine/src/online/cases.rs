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
    /// A case whose parties may be the cited ones.
    Unclear {
        name: String,
        link: Option<String>,
        decided: Option<i32>,
    },
    /// Several cases begin on that page.
    Several {
        links: Vec<String>,
        parties: Parties,
        /// The year of the case with the cited parties, when the citation gives another.
        decided: Option<i32>,
    },
    Nothing,
    /// It didn't answer for this citation.
    Unanswered,
}

/// Whether a case has the cited parties, from the least to the most sure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Parties {
    Others,
    /// A name is missing, or only a common word, an initial or the start of a word fits.
    Unknown,
    Cited,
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
            (Some(300), _) | (Some(200), [_, _, ..]) => self.among(clusters),
            (Some(200), [cluster]) => self.one(cluster).unwrap_or(Holds::Unanswered),
            _ => Holds::Unanswered,
        }
    }

    fn one(&self, cluster: &Value) -> Option<Holds> {
        let name = cluster["case_name"].as_str().filter(|name| !name.trim().is_empty())?;
        let decided = year(cluster)?;
        cluster["citations"]
            .as_array()?
            .iter()
            .any(|cite| {
                legal::matches_reporter(Some(&self.citation), &cite["volume"], &cite["reporter"], &cite["page"])
            })
            .then_some(())?;
        let decided = self.other_year(decided);
        let (name, link) = (ibis_core::model::strip_markup(name), link(cluster));
        Some(match self.names(cluster) {
            None | Some(Parties::Cited) => Holds::Case { decided },
            Some(Parties::Unknown) => Holds::Unclear { name, link, decided },
            Some(Parties::Others) => Holds::Another { name, link, decided },
        })
    }

    fn other_year(&self, decided: i32) -> Option<i32> {
        self.year.is_some_and(|year| year != decided).then_some(decided)
    }

    fn among(&self, clusters: &[Value]) -> Holds {
        let parties = clusters
            .iter()
            .map(|cluster| self.names(cluster).unwrap_or(Parties::Unknown))
            .max()
            .unwrap_or(Parties::Unknown);
        let years: Vec<_> = clusters
            .iter()
            .filter(|cluster| self.names(cluster) == Some(Parties::Cited))
            .map(year)
            .collect();
        // Another of them with these parties can be the one from the cited year.
        let decided = years
            .iter()
            .all(|year| year.is_some_and(|year| self.other_year(year).is_some()))
            .then(|| years.first().copied().flatten())
            .flatten();
        Holds::Several {
            links: clusters.iter().filter_map(link).take(MAX_LINKS).collect(),
            parties,
            decided,
        }
    }

    /// Whether the cited name can be the cluster's, or `None` when either has no name.
    fn names(&self, cluster: &Value) -> Option<Parties> {
        let cited = self.name.as_deref().filter(|name| !words(name).is_empty())?;
        ["case_name", "case_name_full"]
            .into_iter()
            .filter_map(|field| cluster[field].as_str())
            .filter(|name| !words(name).is_empty())
            .map(|held| same_parties(cited, held))
            .max()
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

fn year(cluster: &Value) -> Option<i32> {
    let decided = cluster["date_filed"].as_str()?.parse::<jiff::civil::Date>().ok()?;
    Some(decided.year().into())
}

fn same_parties(cited: &str, held: &str) -> Parties {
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
    // "In re Vale" against "Vale v. Northwind": a party in common says no more than that.
    if cited.len() != held.len() {
        return same_party(&cited.concat(), &held.concat()).min(Parties::Unknown);
    }
    let all = |held: &mut dyn Iterator<Item = &Vec<String>>| {
        cited
            .iter()
            .zip(held)
            .map(|(a, b)| same_party(a, b))
            .min()
            .unwrap_or(Parties::Unknown)
    };
    match all(&mut held.iter()) {
        // On appeal the parties can change sides.
        Parties::Others => all(&mut held.iter().rev()).min(Parties::Unknown),
        same => same,
    }
}

/// The words of a party's name, without the ones that join them.
fn words(side: &str) -> Vec<String> {
    const JOINING: [&str; 9] = ["of", "the", "and", "in", "re", "ex", "parte", "rel", "et"];
    let words: Vec<_> = normalize(&side.replace(['\'', '’'], ""))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .flat_map(|word| match word {
            "us" | "usa" => vec!["united", "states"],
            "assn" => vec!["association"],
            "auth" => vec!["authority"],
            "bd" => vec!["board"],
            "commn" => vec!["commission"],
            "co" => vec!["company"],
            "corp" => vec!["corporation"],
            "cty" => vec!["county"],
            "dept" => vec!["department"],
            "dist" => vec!["district"],
            "educ" => vec!["education"],
            "govt" => vec!["government"],
            "inc" => vec!["incorporated"],
            "ins" => vec!["insurance"],
            "intl" => vec!["international"],
            "ltd" => vec!["limited"],
            "mfg" => vec!["manufacturing"],
            "natl" => vec!["national"],
            "rr" => vec!["railroad"],
            "ry" => vec!["railway"],
            "sch" => vec!["school"],
            "univ" => vec!["university"],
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

/// A government by itself, as in State v. Vale, is the full name's short form.
const GOVERNMENTS: [&str; 6] = ["state", "states", "united", "america", "people", "commonwealth"];

/// Words that many parties share, so that one alone names none of them.
const COMMON: &[&str] = &[
    "agency",
    "al",
    "american",
    "association",
    "authority",
    "bank",
    "board",
    "borough",
    "brothers",
    "bureau",
    "church",
    "city",
    "college",
    "commission",
    "commissioner",
    "committee",
    "company",
    "corporation",
    "county",
    "department",
    "director",
    "district",
    "education",
    "enterprises",
    "estate",
    "foundation",
    "fund",
    "government",
    "group",
    "holdings",
    "hospital",
    "incorporated",
    "industries",
    "insurance",
    "international",
    "limited",
    "litigation",
    "llc",
    "llp",
    "lp",
    "manufacturing",
    "matter",
    "national",
    "office",
    "partners",
    "plc",
    "products",
    "railroad",
    "railway",
    "school",
    "secretary",
    "services",
    "sheriff",
    "society",
    "systems",
    "town",
    "township",
    "trading",
    "trust",
    "union",
    "university",
    "village",
    "warden",
];

/// The same party needs an equal telling word, and no telling word on both
/// sides that the other lacks. The lists above can't name every common word.
fn same_party(a: &[String], b: &[String]) -> Parties {
    let government = |word: &String| GOVERNMENTS.contains(&word.as_str());
    let initial = |word: &String| word.chars().count() == 1;
    let telling = |words: &[String]| {
        words
            .iter()
            .filter(|word| !government(word) && !initial(word) && !COMMON.contains(&word.as_str()))
            .cloned()
            .collect::<Vec<_>>()
    };
    let within = |some: &[String], all: &[String]| some.iter().all(|word| all.contains(word));
    let fits = |word: &String, by: &[String]| by.iter().any(|other| alike(word, other));
    if a == b {
        return Parties::Cited;
    }
    let (tells_a, tells_b) = (telling(a), telling(b));
    if !tells_a.is_empty() && !tells_b.is_empty() {
        return if !tells_a.iter().any(|word| fits(word, &tells_b)) {
            Parties::Others
        } else if tells_a.iter().any(|word| tells_b.contains(word))
            && (tells_a.iter().all(|word| fits(word, &tells_b)) || tells_b.iter().all(|word| fits(word, &tells_a)))
        {
            Parties::Cited
        } else {
            Parties::Unknown
        };
    }
    let names_kind = |short: &[String], long: &[String], tells: &[String]| {
        within(short, long) && !short.iter().any(initial) && (tells.is_empty() || short.iter().all(government))
    };
    if names_kind(a, b, &tells_b) || names_kind(b, a, &tells_a) {
        Parties::Cited
    } else if a.iter().chain(b).any(initial) || a.iter().any(|word| b.contains(word)) {
        Parties::Unknown
    } else {
        Parties::Others
    }
}

/// Equal, or one can be short for the other: the same first two letters, then
/// the rest in order.
fn alike(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    if a == b {
        return true;
    }
    if short.chars().count() < 3 || !short.chars().zip(long.chars()).take(2).all(|(a, b)| a == b) {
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
            ("Ex parte Vale", "Ex parte Fen"),
            ("Northwind Trading LLC v. Vale", "Southwind Trading LLC v. Vale"),
            ("Northwind Insurance Co. v. Vale", "Southwind Insurance Co. v. Vale"),
            ("Estate of Vale v. Fen", "Estate of Moss v. Fen"),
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
    fn a_name_that_only_looks_alike_is_neither_the_same_nor_another() {
        for (cited, held) in [
            ("A. B. v. Vale", "A. C. v. Vale"),
            ("A.B. v. Vale", "AB v. Vale"),
            ("Fen v. Vale", "Fenton v. Vale"),
            ("Vale v. Fen", "Fen v. Vale"),
            ("Bank of Northwind v. Vale", "Bank v. Vale"),
            // No list knows that lamps are common.
            ("Northwind Lamp Co. v. Vale", "Southwind Lamp Co. v. Vale"),
            ("In re Vale", "Vale v. Northwind"),
        ] {
            assert!(matches!(asked(cited, held), Holds::Unclear { .. }), "{cited} / {held}");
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
    fn the_case_that_fits_among_several_answers_for_its_year() {
        let decided = |held: &[(&str, &str)]| {
            let case = Case {
                citation: "123 F.3d 456".into(),
                name: Some("Vale v. Fen".into()),
                year: Some(1999),
            };
            let clusters: Vec<_> = held
                .iter()
                .map(|(held, filed)| json!({"id": 7, "case_name": held, "date_filed": filed}))
                .collect();
            match case.read(&json!([{"citation": "123 F.3d 456", "status": 300, "clusters": clusters}])) {
                Holds::Several { decided, .. } => decided,
                other => panic!("{other:?}"),
            }
        };
        let reed = ("Reed v. Moss", "1999-02-01");
        assert_eq!(decided(&[reed, ("Vale v. Fen", "1999-05-01")]), None);
        assert_eq!(decided(&[reed, ("Vale v. Fen", "1987-05-01")]), Some(1987));
        assert_eq!(
            decided(&[("Vale v. Fen", "1987-05-01"), ("Vale v. Fen", "1999-05-01")]),
            None
        );
        assert_eq!(decided(&[reed]), None);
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
