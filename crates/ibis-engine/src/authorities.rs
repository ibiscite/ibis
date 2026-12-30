//! A brief's table of authorities, as US court rules ask for it (FRAP
//! 28(a)(3)): cases in alphabetical order, statutes and other authorities,
//! each with where the brief cites it. The authorities are read from the
//! brief's own words, because briefs are typed rather than cited from a
//! library: full case citations, `Id.`, short forms such as `Vale, 12 F.3d
//! at 350`, United States Code and C.F.R. sections, federal rules and the
//! Constitution. A short form Ibis cannot trace to one full citation is
//! reported, never guessed.

use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Word's default table of authorities categories, in Word's numbering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AuthorityKind {
    Cases,
    Statutes,
    OtherAuthorities,
    Rules,
    Treatises,
    Regulations,
    ConstitutionalProvisions,
}

impl AuthorityKind {
    /// Word's category number for the `TA \c` and `TOA \c` switches.
    pub fn word_category(self) -> u8 {
        self as u8 + 1
    }
}

/// One authority and the places that cite it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Authority {
    pub kind: AuthorityKind,
    /// The full citation, without a pin cite, as the table lists it.
    pub text: String,
    /// The lines (paragraphs in Word) that cite it, first to last.
    pub places: Vec<usize>,
    /// Five or more places: tables write "passim" instead of the list.
    pub passim: bool,
}

/// A short form that names no single earlier authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Untraced {
    pub text: String,
    pub place: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Authorities {
    /// In table order: by kind, then alphabetically.
    pub authorities: Vec<Authority>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untraced: Vec<Untraced>,
    /// Places count the body paragraphs of a Word or OpenDocument file
    /// rather than lines.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paragraphs: bool,
    /// With `output`: the marked copy of a Word brief, or why there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<MarkedCopy>,
}

impl Authorities {
    /// The same table in the terminal, the document window and its exported file.
    pub fn table(&self, language: ibis_core::contract::Language, field: fn(&str) -> String) -> Vec<String> {
        let word = |id: &str, args: &[(&str, &str)]| {
            crate::catalogue::text_in(language, id, None, args).unwrap_or_else(|| id.into())
        };
        let mut report = Vec::new();
        let mut kind = None;
        for authority in &self.authorities {
            if kind != Some(authority.kind) {
                kind = Some(authority.kind);
                report.push(word(
                    match authority.kind {
                        AuthorityKind::Cases => "cli-authorities-cases",
                        AuthorityKind::Statutes => "cli-authorities-statutes",
                        AuthorityKind::OtherAuthorities => "cli-authorities-other",
                        AuthorityKind::Rules => "cli-authorities-rules",
                        AuthorityKind::Treatises => "cli-authorities-treatises",
                        AuthorityKind::Regulations => "cli-authorities-regulations",
                        AuthorityKind::ConstitutionalProvisions => "cli-authorities-constitution",
                    },
                    &[],
                ));
            }
            let places = if authority.passim {
                word("cli-authorities-passim", &[])
            } else {
                authority
                    .places
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            report.push(format!("\t{}\t{places}", field(&authority.text)));
        }
        if self.authorities.is_empty() {
            report.push(word("cli-authorities-none", &[]));
        }
        for untraced in &self.untraced {
            report.push(word(
                if self.paragraphs {
                    "cli-authorities-untraced-paragraph"
                } else {
                    "cli-authorities-untraced"
                },
                &[("text", &field(&untraced.text)), ("line", &untraced.place.to_string())],
            ));
        }
        report
    }
}

/// A copy of a Word brief with Word's own table of authorities fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum MarkedCopy {
    Written {
        /// Entry fields (`TA`) written, one after each traced citation.
        marks: usize,
        /// The brief's `[table of authorities]` paragraph now holds the
        /// table; without one, Word's References > Insert Table of
        /// Authorities places it.
        table: bool,
    },
    Refused {
        reason: MarkRefusal,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum MarkRefusal {
    /// Only Word (`.docx`) briefs, and copies, take the fields.
    NotWord,
    /// The brief already has table of authorities fields.
    AlreadyMarked,
    /// No authority was traced.
    NothingToMark,
    /// The brief could not be read or written again.
    Unreadable,
    SameFile,
    OutputExists,
    OutputUnwritable,
}

/// `authorities`: the table of authorities of a brief.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AuthoritiesRequest {
    /// A brief in Word, OpenDocument, Markdown, LaTeX, Typst or plain text;
    /// it is never changed.
    pub document: std::path::PathBuf,
    /// A new Word file: a copy of a Word brief with Word's table of
    /// authorities fields after each traced citation. Nothing already there
    /// is replaced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<std::path::PathBuf>,
}

/// Briefs larger than this are not read.
const MAX_TEXT: u64 = 8 << 20;

/// The table of authorities of the brief at `request.document`.
pub(crate) fn answer(
    engine: &crate::Engine,
    request: AuthoritiesRequest,
    cancel: &crate::Cancellation,
) -> crate::service::answers::Answer<Authorities> {
    use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
    cancel.check()?;
    let path = &request.document;
    if !path.is_absolute() || request.output.as_ref().is_some_and(|output| !output.is_absolute()) {
        return Err(EngineError::new(ErrorCode::BadInput));
    }
    let data = if ibis_sources::document::Kind::of(path).is_some() {
        engine.office_authorities(&request, cancel)?
    } else {
        let metadata =
            std::fs::metadata(path).map_err(|_| EngineError::because(ErrorCode::NotFound, ErrorReason::MissingFile))?;
        if !metadata.is_file() || metadata.len() > MAX_TEXT {
            return Err(EngineError::new(ErrorCode::BadInput));
        }
        let text = std::fs::read_to_string(path).map_err(|_| EngineError::new(ErrorCode::BadInput))?;
        let mut data = read(text.lines());
        if request.output.is_some() {
            data.copy = Some(MarkedCopy::Refused {
                reason: MarkRefusal::NotWord,
            });
        }
        data
    };
    let refused = matches!(data.copy, Some(MarkedCopy::Refused { .. }));
    Ok(crate::service::DispatchResult {
        exit_code: ibis_core::contract::ExitCode::from_check(data.untraced.is_empty() && !refused),
        text: None,
        source_findings: false,
        data,
    })
}

/// Places at which Word and most courts write "passim".
const PASSIM: usize = 5;

/// A reporter: `U.S.`, `F.3d`, `S. Ct.`, `F. Supp. 2d`, `Cal. 4th`.
const REPORTER: &str = r"(?:[A-Z][A-Za-z0-9.']*|\d+[a-z]{1,2})(?: (?:[A-Z][A-Za-z0-9.']*|\d+[a-z]{1,2})){0,3}";

/// What follows a comma within a party's name: `Lamp Co., Inc.`.
const COMPANY: &str = r"(?:Inc|Incorporated|LLC|L\.L\.C|Ltd|Limited|L\.P|LP|LLP|L\.L\.P|PLLC|P\.L\.L\.C|P\.C|P\.A|Co|Corp|N\.A|S\.A|A\.G|N\.V|B\.V|GmbH|Jr|Sr|II|III|IV|et al)\.?";

static COMPANY_WORD: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(&format!("^{COMPANY},?$")).ok());
/// A case's place in a reporter with its court and year, whatever its name.
static REPORTED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(&format!(
        r"\d{{1,4}} {REPORTER} \d{{1,5}}[^;()]{{0,80}} \([^()]*(?:1[6-9]\d\d|20\d\d)\)"
    ))
    .ok()
});
static FULL_CASE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let pin = r"(?:, \d[\d\-–]*)*(?: (?:& )?n\. ?\d+)?";
    let party = format!(r"[^,;()]{{1,120}}?(?:, {COMPANY}){{0,3}}");
    Regex::new(&format!(
        r"(?: v\. (?P<defendant>{party})|In re (?P<subject>{party})), (?P<volume>\d{{1,4}}) (?P<reporter>{REPORTER}) (?P<page>\d{{1,5}}){pin}(?P<parallel>(?:, \d{{1,4}} {REPORTER} \d{{1,5}}{pin})*) \((?P<court>[^()]*?)(?P<year>1[6-9]\d\d|20\d\d)\)"
    ))
    .ok()
});
static PARALLEL: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!(r", (\d{{1,4}}) ({REPORTER}) (\d{{1,5}})")).ok());
static SHORT_CASE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(&format!(r"(?P<volume>\d{{1,4}}) (?P<reporter>{REPORTER}) at \d+")).ok());
static ID: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\b[Ii]d\.").ok());
static SUPRA: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"(?P<name>[A-Z][A-Za-z'&\-]*(?: [A-Z][A-Za-z'&\-]*){0,3}), supra").ok());
static CODE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"(?P<title>\d{1,2}) (?P<code>U\.S\.C\.|C\.F\.R\.)(?: A\.)? §§? ?(?P<section>[0-9][0-9A-Za-z.\-–]*)")
        .ok()
});
static RULE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"Fed\. R\. (?P<set>Civ\. P\.|Crim\. P\.|Evid\.|App\. P\.|Bankr\. P\.) (?P<number>\d+)").ok()
});
static CONSTITUTION: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"U\.S\. Const\. (?P<part>art\. [IVX]+|amend\. [IVXL]+)(?P<section>, § ?\d+)?").ok());

/// Words that may begin a case name's first party.
fn name_word(word: &str) -> bool {
    const JOINING: &[&str] = &[
        "of", "the", "and", "&", "ex", "rel.", "for", "de", "la", "du", "von", "van", "on",
    ];
    word.chars()
        .next()
        .is_some_and(|first| first.is_uppercase() || first.is_ascii_digit())
        || JOINING.contains(&word)
}

/// Signals and words that end a case name when read backwards.
fn signal(word: &str) -> bool {
    const SIGNALS: &[&str] = &[
        "See", "see", "Cf.", "cf.", "But", "but", "Accord", "accord", "Compare", "compare", "Contra", "contra",
        "E.g.,", "e.g.,", "also", "In", "in", "The", "the", "Under", "under", "quoting", "citing", "with",
    ];
    SIGNALS.contains(&word)
}

/// The first party of a case, read back from `before`, the text ending at
/// " v.": capitalized words and joining words, at most eight, stopping at
/// a signal such as "See", a lowercase word or the end of a clause.
fn first_party(before: &str) -> Option<&str> {
    let mut start = before.len();
    let company = |word: &str| COMPANY_WORD.as_ref().is_some_and(|re| re.is_match(word));
    let mut after = "";
    for word in before.rsplit(' ').take(8) {
        let within = word.ends_with(',') && company(after);
        if word.is_empty() || signal(word) || !name_word(word) || word.ends_with([';', ':', ',']) && !within {
            break;
        }
        after = word;
        start -= word.len();
        start = start.saturating_sub(1);
    }
    let party = before[start..].trim_start_matches([' ', '(', '"', '\u{201c}']).trim();
    party.chars().next().is_some_and(char::is_uppercase).then_some(party)
}

/// A case's volume and reporter, which its short forms repeat.
type Reported = (String, String);
/// An authority's place in the table: its kind and sort text.
type Entry = (AuthorityKind, String);

struct Found {
    start: usize,
    end: usize,
    what: Cite,
}

enum Cite {
    Full {
        keys: Vec<Reported>,
        text: String,
        name: String,
    },
    Short {
        key: (String, String),
    },
    Id,
    /// A case that is cited in full, but not in a way that can be read.
    Unread,
    Supra {
        name: String,
    },
    Other {
        kind: AuthorityKind,
        text: String,
    },
}

fn found_in(line: &str) -> Vec<Found> {
    let mut found = Vec::new();
    for caps in FULL_CASE.iter().flat_map(|re| re.captures_iter(line)) {
        let Some(whole) = caps.get(0) else { continue };
        let (volume, reporter, page) = (&caps["volume"], &caps["reporter"], &caps["page"]);
        let court = caps["court"].trim();
        let year = &caps["year"];
        let paren = if court.is_empty() {
            year.to_owned()
        } else {
            format!("{court} {year}")
        };
        let (start, name) = if let Some(subject) = caps.name("subject") {
            (whole.start(), format!("In re {}", subject.as_str().trim()))
        } else {
            let Some(party) = first_party(&line[..whole.start()]) else {
                continue;
            };
            let start = whole.start() - party.len();
            (start, format!("{party} v. {}", caps["defendant"].trim()))
        };
        let mut keys = vec![(volume.to_owned(), reporter.to_owned())];
        let mut text = format!("{name}, {volume} {reporter} {page}");
        for other in PARALLEL.iter().flat_map(|re| re.captures_iter(&caps["parallel"])) {
            keys.push((other[1].to_owned(), other[2].to_owned()));
            text.push_str(&other[0]);
        }
        found.push(Found {
            start,
            end: whole.end(),
            what: Cite::Full {
                keys,
                text: format!("{text} ({paren})"),
                name,
            },
        });
    }
    let taken = |found: &[Found], start: usize, end: usize| found.iter().any(|f| start < f.end && f.start < end);
    let mut from = 0;
    for whole in REPORTED.iter().flat_map(|re| re.find_iter(line)) {
        let before = &line[from..whole.start()];
        // Farther back, a name belongs to other prose.
        let near = |at: &usize| before.len() - at <= 160 && !taken(&found, whole.start(), whole.end());
        let party = |at| (at, first_party(&before[..at]).map_or(0, str::len));
        let named = before.rfind(" v. ").map(party);
        let named = named.or_else(|| before.rfind("In re ").map(|at| (at, 0)));
        if let Some((named, party)) = named.filter(|(at, _)| near(at)) {
            found.push(Found {
                start: from + named - party,
                end: whole.end(),
                what: Cite::Unread,
            });
        }
        from = whole.end();
    }
    let mut insert = |whole: regex::Match<'_>, what| {
        let start = whole.start();
        let end = whole.end();
        if !taken(&found, start, end) {
            found.push(Found { start, end, what });
        }
    };
    for caps in SHORT_CASE.iter().flat_map(|re| re.captures_iter(line)) {
        let Some(whole) = caps.get(0) else { continue };
        insert(
            whole,
            Cite::Short {
                key: (caps["volume"].to_owned(), caps["reporter"].to_owned()),
            },
        );
    }
    for caps in CODE.iter().flat_map(|re| re.captures_iter(line)) {
        let Some(whole) = caps.get(0) else { continue };
        let section = caps["section"].trim_end_matches(['.', '-', '–']);
        let kind = if &caps["code"] == "C.F.R." {
            AuthorityKind::Regulations
        } else {
            AuthorityKind::Statutes
        };
        insert(
            whole,
            Cite::Other {
                kind,
                text: format!("{} {} § {section}", &caps["title"], &caps["code"]),
            },
        );
    }
    for caps in RULE.iter().flat_map(|re| re.captures_iter(line)) {
        let Some(whole) = caps.get(0) else { continue };
        insert(
            whole,
            Cite::Other {
                kind: AuthorityKind::Rules,
                text: format!("Fed. R. {} {}", &caps["set"], &caps["number"]),
            },
        );
    }
    for caps in CONSTITUTION.iter().flat_map(|re| re.captures_iter(line)) {
        let Some(whole) = caps.get(0) else { continue };
        let section = caps.name("section").map_or("", |section| section.as_str());
        insert(
            whole,
            Cite::Other {
                kind: AuthorityKind::ConstitutionalProvisions,
                text: format!(
                    "U.S. Const. {}{}",
                    &caps["part"],
                    section.replace("§", "§ ").replace("§  ", "§ ")
                ),
            },
        );
    }
    for caps in SUPRA.iter().flat_map(|re| re.captures_iter(line)) {
        let Some(whole) = caps.get(0) else { continue };
        insert(
            whole,
            Cite::Supra {
                name: caps["name"].to_owned(),
            },
        );
    }
    for found_id in ID.iter().flat_map(|re| re.find_iter(line)) {
        insert(found_id, Cite::Id);
    }
    found.sort_by_key(|found| found.start);
    found
}

/// The authorities `text` cites, with `lines` counting from 1. Each item
/// of `lines` is one line, or one paragraph of a Word document.
pub fn read<'a>(lines: impl IntoIterator<Item = &'a str>) -> Authorities {
    // Word traces the original paragraphs. Only text briefs carry emphasis marks.
    static EMPHASIS: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
        r#"\\(?:emph|textit)\{([^{}]+)\}|\*+([^*]+)\*+|_+([^_]+)_+|<i>([^<]+)</i>|<span class="nocase">([^<]+)</span>"#
    ).ok()
    });
    trace(lines.into_iter().map(|line| match EMPHASIS.as_ref() {
        Some(re) => re.replace_all(line, "$1$2$3$4$5"),
        None => std::borrow::Cow::Borrowed(line),
    }))
    .0
}

/// Where a citation that names an authority ends: its line, counting from
/// 0, the byte after it, and the authority's full citation and kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Traced {
    pub line: usize,
    pub end: usize,
    pub kind: AuthorityKind,
    pub text: String,
}

/// [`read`], with where each traced citation ends.
pub(crate) fn trace(lines: impl IntoIterator<Item = impl AsRef<str>>) -> (Authorities, Vec<Traced>) {
    let mut traced = Vec::new();
    let mut table: BTreeMap<(AuthorityKind, String), Authority> = BTreeMap::new();
    // Each full case: its volume and reporter, its name and its table entry.
    let mut cases: Vec<(Vec<Reported>, String, Entry)> = Vec::new();
    let mut untraced = Vec::new();
    let mut last: Option<(AuthorityKind, String)> = None;
    let cite = |table: &mut BTreeMap<_, Authority>, kind: AuthorityKind, text: &str, place: usize| {
        let sort = text.to_lowercase();
        let entry = table.entry((kind, sort.clone())).or_insert_with(|| Authority {
            kind,
            text: text.to_owned(),
            places: Vec::new(),
            passim: false,
        });
        if entry.places.last() != Some(&place) {
            entry.places.push(place);
        }
        (kind, sort)
    };
    for (index, line) in lines.into_iter().enumerate() {
        let line = line.as_ref();
        let place = index + 1;
        for found in found_in(line) {
            let end = found.end;
            let named = match found.what {
                Cite::Full { keys, text, name } => {
                    let id = cite(&mut table, AuthorityKind::Cases, &text, place);
                    if !cases.iter().any(|(_, _, known)| *known == id) {
                        cases.push((keys, name, id.clone()));
                    }
                    Some(id)
                }
                Cite::Other { kind, text } => Some(cite(&mut table, kind, &text, place)),
                Cite::Short { key } => {
                    let named: Vec<_> = cases.iter().filter(|(known, _, _)| known.contains(&key)).collect();
                    match named.as_slice() {
                        [(_, _, id)] => Some(id.clone()),
                        _ => None,
                    }
                }
                Cite::Supra { name } => {
                    let named: Vec<_> = cases
                        .iter()
                        .filter(|(_, case, _)| case.split(" v. ").next() == Some(name.as_str()))
                        .collect();
                    match named.as_slice() {
                        [(_, _, id)] => Some(id.clone()),
                        _ => None,
                    }
                }
                Cite::Id => last.clone(),
                Cite::Unread => None,
            };
            let Some(id) = named else {
                untraced.push(Untraced {
                    text: line[found.start..end].to_owned(),
                    place,
                });
                last = None;
                continue;
            };
            let text = table[&id].text.clone();
            cite(&mut table, id.0, &text, place);
            traced.push(Traced {
                line: index,
                end,
                kind: id.0,
                text,
            });
            last = Some(id);
        }
    }
    let authorities = table
        .into_values()
        .map(|mut authority| {
            authority.passim = authority.places.len() >= PASSIM;
            authority
        })
        .collect();
    (
        Authorities {
            authorities,
            untraced,
            ..Authorities::default()
        },
        traced,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRIEF: &str = "\
The rule is settled. See Vale v. Harbor Lantern Co., 512 U.S. 100, 104 (1994).
Id. at 105. The circuit agreed in In re Tidewater Mills, 88 F.3d 210 (2d Cir. 1996).
Under 42 U.S.C. § 1983 and Fed. R. Civ. P. 12(b)(6), the claim stands. Vale, 512 U.S. at 106.
Cf. Okafor v. Lin, 7 F. Supp. 3d 44, 50 (S.D.N.Y. 2014); U.S. Const. amend. XIV, § 1.
Id. Lin, supra, does not help. 40 C.F.R. § 52.21 applies. 99 F.4th at 3.";

    #[test]
    fn parallel_reporters_and_note_pins_trace_to_the_case() {
        let table = read([
            "Moss v. Reed, 7 F.3d 44 (1993).",
            "Vale v. Harbor, 410 U.S. 113, 93 S. Ct. 705, 35 L. Ed. 2d 147 (1973).",
            "Id. at 120.",
            "410 U.S. at 120. 93 S. Ct. at 709.",
            "Vale v. Twill Corp., 550 U.S. 544, 555-56 & n.3 (2007).",
        ]);
        assert_eq!(table.authorities.len(), 3);
        assert_eq!(table.authorities[1].places, [2, 3, 4]);
        assert_eq!(
            table.authorities[1].text,
            "Vale v. Harbor, 410 U.S. 113, 93 S. Ct. 705, 35 L. Ed. 2d 147 (1973)"
        );
        assert!(table.untraced.is_empty());
    }

    #[test]
    fn emphasized_cases_keep_their_names_and_lines() {
        for name in [
            "*Vale v. Harbor Lantern Co.*",
            "_Vale v. Harbor Lantern Co._",
            r"\emph{Vale v. Harbor Lantern Co.}",
            r"\textit{Vale v. Harbor Lantern Co.}",
            "<i>Vale v. Harbor Lantern Co.</i>",
        ] {
            let line = format!("{name}, 512 U.S. 100 (1994).");
            let table = read(["", &line, "Id. at 104."]);
            assert_eq!(table.authorities.len(), 1, "{name}");
            assert_eq!(
                table.authorities[0].text,
                "Vale v. Harbor Lantern Co., 512 U.S. 100 (1994)"
            );
            assert_eq!(table.authorities[0].places, [2, 3]);
        }
        let table = read([r#"<span class="nocase">Élan</span> v. Лампа, 7 F.3d 44 (1993)."#]);
        assert_eq!(table.authorities[0].text, "Élan v. Лампа, 7 F.3d 44 (1993)");
    }

    #[test]
    fn a_brief_lists_its_cases_statutes_and_other_authorities_with_their_lines() {
        let read = read(BRIEF.lines());
        let listed: Vec<(AuthorityKind, &str, Vec<usize>)> = read
            .authorities
            .iter()
            .map(|authority| (authority.kind, authority.text.as_str(), authority.places.clone()))
            .collect();
        assert_eq!(
            listed,
            [
                (
                    AuthorityKind::Cases,
                    "In re Tidewater Mills, 88 F.3d 210 (2d Cir. 1996)",
                    vec![2]
                ),
                (
                    AuthorityKind::Cases,
                    "Okafor v. Lin, 7 F. Supp. 3d 44 (S.D.N.Y. 2014)",
                    vec![4]
                ),
                (
                    AuthorityKind::Cases,
                    "Vale v. Harbor Lantern Co., 512 U.S. 100 (1994)",
                    vec![1, 2, 3]
                ),
                (AuthorityKind::Statutes, "42 U.S.C. § 1983", vec![3]),
                (AuthorityKind::Rules, "Fed. R. Civ. P. 12", vec![3]),
                (AuthorityKind::Regulations, "40 C.F.R. § 52.21", vec![5]),
                (
                    AuthorityKind::ConstitutionalProvisions,
                    "U.S. Const. amend. XIV, § 1",
                    vec![4, 5]
                ),
            ]
        );
        // "Lin, supra" names no case's first party, and nothing earlier is in 99 F.4th.
        let untraced: Vec<&str> = read.untraced.iter().map(|untraced| untraced.text.as_str()).collect();
        assert_eq!(untraced, ["Lin, supra", "99 F.4th at 3"]);
        assert!(read.authorities.iter().all(|authority| !authority.passim));
    }

    #[test]
    fn a_company_keeps_its_comma_and_a_case_that_is_not_read_is_named() {
        let brief = "\
See Moss v. Reed, 7 F.3d 44 (1993). In Vale v. Harbor Lantern, Inc., 512 U.S. 100 (1994), the rule is set.
Id. at 105. See Harbor Lantern Co., Inc. v. Vale, 88 F.3d 210 (2d Cir. 1996); Fen v. Lamp, L.L.C., 9 F.4th 1 (2021).
Under Vale v. Tide, 410 U.S. 113, 93 S. Ct. ??? (1973), it stands. Id. at 3. See 88 Harv. L. Rev. 10 (1994).";
        let read = read(brief.lines());
        let listed: Vec<_> = read
            .authorities
            .iter()
            .map(|one| (one.text.as_str(), one.places.clone()))
            .collect();
        assert_eq!(
            listed,
            [
                ("Fen v. Lamp, L.L.C., 9 F.4th 1 (2021)", vec![2]),
                ("Harbor Lantern Co., Inc. v. Vale, 88 F.3d 210 (2d Cir. 1996)", vec![2]),
                ("Moss v. Reed, 7 F.3d 44 (1993)", vec![1]),
                ("Vale v. Harbor Lantern, Inc., 512 U.S. 100 (1994)", vec![1, 2]),
            ]
        );
        let untraced: Vec<_> = read.untraced.iter().map(|one| one.text.as_str()).collect();
        assert_eq!(untraced, ["Vale v. Tide, 410 U.S. 113, 93 S. Ct. ??? (1973)", "Id."]);
    }

    #[test]
    fn five_places_are_passim_and_a_leading_id_is_untraced() {
        let mut lines = vec!["Id. at 2."];
        lines.extend(["Vale v. Harbor, 512 U.S. 100 (1994)."; 5]);
        let read = read(lines);
        assert!(read.authorities[0].passim);
        assert_eq!(read.untraced[0].place, 1);
        assert_eq!(AuthorityKind::Cases.word_category(), 1);
        assert_eq!(AuthorityKind::ConstitutionalProvisions.word_category(), 7);
    }
}
