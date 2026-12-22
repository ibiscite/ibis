//! The clinical trial registration numbers a manuscript gives, checked
//! offline against each registry's own number format. ICMJE asks for a
//! trial's registration number in the abstract and at the first mention of
//! the trial; journals look the number up, so a number of the wrong length
//! is caught here before submission. Only numbers with a registry's own
//! prefix are read, and only registries with a fixed length are checked;
//! the rest are listed as written.

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

/// A WHO primary registry, or ClinicalTrials.gov.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Registry {
    /// ClinicalTrials.gov: NCT and 8 digits.
    ClinicalTrialsGov,
    /// ISRCTN and 8 digits.
    Isrctn,
    /// EU Clinical Trials Register: EudraCT number, 2004-000123-45.
    Eudract,
    /// EU Clinical Trials Information System: 2023-501234-12-00.
    EuCt,
    /// Australian New Zealand Clinical Trials Registry: ACTRN and 14 digits.
    Anzctr,
    /// German Clinical Trials Register: DRKS and 8 digits.
    Drks,
    /// Japan's UMIN-CTR: UMIN and 9 digits.
    Umin,
    /// Japan Registry of Clinical Trials: jRCT and 10 characters.
    Jrct,
    /// Pan African Clinical Trials Registry: PACTR and 15 digits.
    Pactr,
    /// Clinical Trials Registry - India: CTRI/2020/01/012345.
    Ctri,
    /// Chinese Clinical Trial Registry: ChiCTR and its number.
    Chictr,
    /// Clinical Research Information Service (Korea): KCT and 7 digits.
    Kct,
}

/// One registration number as the manuscript writes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TrialNumber {
    pub registry: Registry,
    pub text: String,
    /// The lines (paragraphs in Word) that give it, first to last.
    pub places: Vec<usize>,
    /// The digits the registry's numbers have, when this one has others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_digits: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Trials {
    /// In order of first mention.
    pub trials: Vec<TrialNumber>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraphs: bool,
}

/// `trials`: the trial registration numbers a manuscript gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TrialsRequest {
    /// A manuscript in Word, OpenDocument, Markdown, LaTeX, Typst or plain
    /// text; it is never changed.
    pub document: std::path::PathBuf,
}

/// The same limit as the document check, so a report never leaves out what `ibis trials` finds.
pub(crate) const MAX_TEXT: u64 = ibis_core::contract::MAX_TEXT_BYTES as u64;

/// Each registry's prefix and the digits its numbers have, if fixed.
const PREFIXED: &[(Registry, &str, Option<usize>)] = &[
    (Registry::ClinicalTrialsGov, "NCT", Some(8)),
    (Registry::Isrctn, "ISRCTN", Some(8)),
    (Registry::Anzctr, "ACTRN", Some(14)),
    (Registry::Drks, "DRKS", Some(8)),
    (Registry::Umin, "UMIN", Some(9)),
    (Registry::Pactr, "PACTR", Some(15)),
    (Registry::Kct, "KCT", Some(7)),
];

/// Classify the whole input. A malformed or offline-only registry number
/// must never become a title search. Only the identifier reaches a provider.
pub(crate) fn lookup_id(text: &str) -> Option<Result<(Registry, String), ibis_core::contract::EngineError>> {
    let Some(&(registry, prefix, length)) = PREFIXED.iter().find(|(_, prefix, _)| {
        text.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    }) else {
        return (["jRCT", "CTRI/", "ChiCTR", "EudraCT"]
            .iter()
            .any(|p| text.starts_with(p))
            || EU_CT
                .as_ref()
                .is_some_and(|re| re.find(text).is_some_and(|m| m.start() == 0)))
        .then(|| Err(crate::online::input()));
    };
    let suffix = &text[prefix.len()..];
    if suffix.starts_with(|c: char| c.is_ascii_alphabetic()) && !suffix.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let number = suffix.trim_start();
    let number = number.strip_prefix(':').unwrap_or(number).trim_start();
    Some(
        if matches!(registry, Registry::ClinicalTrialsGov | Registry::Isrctn)
            && length == Some(number.len())
            && number.bytes().all(|b| b.is_ascii_digit())
        {
            Ok((registry, format!("{prefix}{number}")))
        } else {
            Err(crate::online::input())
        },
    )
}

/// A prefix then digits, as one word: "NCT01234567", "ISRCTN 12345678".
static PREFIX: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\b(NCT|ISRCTN|ACTRN|DRKS|UMIN|PACTR|KCT) ?(\d{4,20})\b").ok());
static JRCT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\bjRCT[0-9s]\d{6,12}\b").ok());
static CTRI: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\bCTRI/\d{4}/\d{2,3}/\d{6}\b").ok());
static CHICTR: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\bChiCTR(?:-[A-Z]{2,5}-)?-?\d{8,10}\b").ok());
/// EudraCT numbers only where the text names EudraCT, since the bare form
/// looks like other numbers.
static EUDRACT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"EudraCT[^0-9\n]{0,24}(\d{4}-\d{6}-\d{2})\b").ok());
/// EU CT numbers: year, a 6-digit number starting with 5, two 2-digit parts.
static EU_CT: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\b20\d{2}-5\d{5}-\d{2}-\d{2}\b").ok());

/// The registration numbers in `lines`, each line counted from 1.
pub fn read<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<TrialNumber> {
    let mut found: Vec<TrialNumber> = Vec::new();
    let mut note = |registry, text: String, place, expected_digits| match found
        .iter_mut()
        .find(|trial| trial.registry == registry && trial.text == text)
    {
        Some(trial) if trial.places.last() != Some(&place) => trial.places.push(place),
        Some(_) => {}
        None => found.push(TrialNumber {
            registry,
            text,
            places: vec![place],
            expected_digits,
        }),
    };
    for (index, line) in lines.into_iter().enumerate() {
        let place = index + 1;
        let mut here: Vec<(usize, Registry, String, Option<usize>)> = Vec::new();
        for caps in PREFIX.iter().flat_map(|re| re.captures_iter(line)) {
            let (Some(whole), Some(prefix), Some(digits)) = (caps.get(0), caps.get(1), caps.get(2)) else {
                continue;
            };
            let Some(&(registry, _, length)) = PREFIXED.iter().find(|(_, name, _)| *name == prefix.as_str()) else {
                continue;
            };
            let wrong = length.filter(|length| digits.as_str().len() != *length);
            here.push((
                whole.start(),
                registry,
                format!("{}{}", prefix.as_str(), digits.as_str()),
                wrong,
            ));
        }
        for (registry, pattern) in [
            (Registry::Jrct, &JRCT),
            (Registry::Ctri, &CTRI),
            (Registry::Chictr, &CHICTR),
            (Registry::EuCt, &EU_CT),
        ] {
            for whole in pattern.iter().flat_map(|re| re.find_iter(line)) {
                here.push((whole.start(), registry, whole.as_str().to_owned(), None));
            }
        }
        for caps in EUDRACT.iter().flat_map(|re| re.captures_iter(line)) {
            if let Some(number) = caps.get(1) {
                here.push((number.start(), Registry::Eudract, number.as_str().to_owned(), None));
            }
        }
        here.sort_by_key(|(start, ..)| *start);
        for (_, registry, text, wrong) in here {
            note(registry, text, place, wrong);
        }
    }
    found
}

pub(crate) fn answer(
    engine: &crate::Engine,
    request: TrialsRequest,
    cancel: &crate::Cancellation,
) -> crate::service::answers::Answer<Trials> {
    use ibis_core::contract::{EngineError, ErrorCode};
    cancel.check()?;
    if !request.document.is_absolute() {
        return Err(EngineError::new(ErrorCode::BadInput));
    }
    let (lines, paragraphs) = engine.plain_lines(&request.document, MAX_TEXT, cancel)?;
    let trials = read(lines.iter().map(String::as_str));
    let wrong = trials.iter().any(|trial| trial.expected_digits.is_some());
    Ok(crate::service::DispatchResult {
        exit_code: if wrong {
            ibis_core::contract::ExitCode::Findings
        } else {
            ibis_core::contract::ExitCode::Ok
        },
        text: None,
        source_findings: false,
        data: Trials { trials, paragraphs },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        #[test]
        fn offline_and_online_use_the_same_registration_number(
            prefix in proptest::sample::select(vec!["NCT", "ISRCTN"]),
            number in "[0-9]{8}",
        ) {
            let text = format!("{prefix} {number}");
            let found = read([text.as_str()]);
            let (registry, id) = lookup_id(&text).unwrap().unwrap();
            proptest::prop_assert_eq!(found.len(), 1);
            proptest::prop_assert_eq!(found[0].registry,registry);
            proptest::prop_assert_eq!(&found[0].text,&id);
            let long = format!("{text}0");
            proptest::prop_assert!(lookup_id(&long).unwrap().is_err());
        }
    }

    #[test]
    fn registration_numbers_are_read_and_wrong_lengths_named() {
        let text = "\
The invented trial (ClinicalTrials.gov NCT01234567; ISRCTN 12345678) enrolled 40 people.
A follow-up is registered as NCT0123456 and ACTRN12620000123456.
EudraCT number: 2004-000123-45. EU CT 2023-501234-12-00. CTRI/2020/01/012345.
NCT01234567 again; 2004-000123-45 alone is not read.";
        let trials = read(text.lines());
        let listed: Vec<(Registry, &str, &[usize], Option<usize>)> = trials
            .iter()
            .map(|trial| {
                (
                    trial.registry,
                    trial.text.as_str(),
                    trial.places.as_slice(),
                    trial.expected_digits,
                )
            })
            .collect();
        assert_eq!(
            listed,
            [
                (Registry::ClinicalTrialsGov, "NCT01234567", &[1, 4][..], None),
                (Registry::Isrctn, "ISRCTN12345678", &[1][..], None),
                (Registry::ClinicalTrialsGov, "NCT0123456", &[2][..], Some(8)),
                (Registry::Anzctr, "ACTRN12620000123456", &[2][..], None),
                (Registry::Eudract, "2004-000123-45", &[3][..], None),
                (Registry::EuCt, "2023-501234-12-00", &[3][..], None),
                (Registry::Ctri, "CTRI/2020/01/012345", &[3][..], None),
            ]
        );
    }
}
