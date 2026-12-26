//! RIS, as reference managers and research portals export it (#1531). Ibis
//! owns this small reader: published crates merge secondary authors into
//! authors or accept a record without `ER`.
use std::collections::BTreeMap;

use ibis_core::contract::{LibraryId, Snapshot};
use serde_json::Value;

use super::{RecordProblem, Records, Serial, date_parts, doi, initials_first, person, serials};
use crate::{ParsedLibrary, SourceError, WarningCause, WarningCode};

/// Only RIS exports with explicit IDs can answer manuscript citations.
/// The reader generates internal identities for other exported records.
pub fn has_ris_ids(snapshot: &Snapshot, library: &LibraryId) -> bool {
    let mut found = false;
    for object in snapshot.objects() {
        if let ibis_core::contract::LibraryObject::Record(record) = &object.object
            && &record.id.library == library
        {
            if !record.id.key.starts_with("ris:")
                || record.csl.get("id").and_then(serde_json::Value::as_str) == Some(&record.id.key)
            {
                return false;
            }
            found = true;
        }
    }
    found
}

/// Whether the text starts as RIS does, with a `TY` line.
pub(crate) fn looks_like_ris(text: &str) -> bool {
    lines(text.trim_start_matches('\u{feff}'))
        .find(|(_, line)| !line.trim().is_empty())
        .is_some_and(|(_, line)| tag(line).is_some_and(|(tag, _)| tag == "TY"))
}

pub(crate) fn load(library: &LibraryId, text: &str, previous: Option<&Snapshot>) -> Result<ParsedLibrary, SourceError> {
    if text.contains('\0') {
        // UTF-16 read as bytes: each character carries a zero byte.
        return Err(SourceError::Unreadable);
    }
    let mut records = Records::new(library, previous, "ris");
    let mut open: Option<(usize, Vec<(&str, String)>)> = None;
    let mut stray = false;
    let mut found = false;
    for (number, line) in lines(text) {
        let Some((tag, value)) = tag(line) else {
            match &mut open {
                // A long value some exporters wrap onto the next line.
                Some((_, fields)) if !line.trim().is_empty() => match fields.last_mut() {
                    Some((last, text)) if *last != "TY" => {
                        text.push(' ');
                        text.push_str(line.trim());
                    }
                    _ => fields.push(("", String::new())),
                },
                _ => {}
            }
            continue;
        };
        match (tag, &mut open) {
            ("TY", _) => {
                found = true;
                stray = false;
                if let Some((start, _)) = open.take() {
                    records.skip(start, (WarningCause::NotClosed, None));
                }
                if !records.start(number) {
                    return Ok(records.finish());
                }
                open = Some((number, vec![(tag, value.to_owned())]));
            }
            ("ER", Some(_)) => {
                let Some((start, fields)) = open.take() else { continue };
                match csl(&fields) {
                    Ok((csl, dropped)) => {
                        if dropped {
                            records.warn(WarningCode::Field, start);
                        }
                        records.push(csl, start, dropped);
                    }
                    Err(problem) => records.skip(start, problem),
                }
            }
            (_, Some((_, fields))) => fields.push((tag, value.to_owned())),
            // Fields with no `TY` before them: a record that lost its start.
            (_, None) => {
                if !stray {
                    records.skip(number, (WarningCause::NoStart, None));
                }
                stray = true;
            }
        }
    }
    if let Some((start, _)) = open {
        records.skip(start, (WarningCause::NotClosed, None));
    }
    if !found && !text.trim().is_empty() {
        return Err(SourceError::InvalidData);
    }
    Ok(records.finish())
}

/// EndNote tagged text (.enw) uses percent tags instead of RIS tags.
/// Keep the same name, date, serial, field validation and warning rules.
pub(crate) fn tagged(
    library: &LibraryId,
    text: &str,
    previous: Option<&Snapshot>,
) -> Result<ParsedLibrary, SourceError> {
    if text.contains('\0') {
        return Err(SourceError::Unreadable);
    }
    let mut records = Records::new(library, previous, "enw");
    let mut fields: Vec<(&str, String)> = vec![];
    let mut start = 0;
    for (number, line) in lines(text).chain([(0, "%0")]) {
        if line.starts_with("%0") {
            if start != 0 {
                match csl(&fields) {
                    Ok((data, dropped)) => records.push(data, start, dropped),
                    Err(problem) => records.skip(start, problem),
                }
            }
            if number == 0 || !records.start(number) {
                break;
            }
            start = number;
            fields.clear();
        }
        if line.trim().is_empty() {
            continue;
        }
        let Some(tag) = line.get(..2).filter(|tag| tag.starts_with('%')) else {
            if let Some((_, value)) = fields.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
            continue;
        };
        let value = line[2..].trim();
        let tag = match tag {
            "%0" => {
                let kind = match value {
                    "Journal Article" => "JOUR",
                    "Book" => "BOOK",
                    "Book Section" => "CHAP",
                    "Edited Book" => "EDBOOK",
                    "Conference Paper" => "CPAPER",
                    "Thesis" => "THES",
                    "Report" => "RPRT",
                    "Web Page" | "Electronic Article" => "WEB",
                    "Dataset" => "DATA",
                    "Magazine Article" => "MGZN",
                    "Newspaper Article" => "NEWS",
                    "Generic" => "GEN",
                    "Manuscript" => "MANSCPT",
                    "Unpublished Work" => "UNPB",
                    "Computer Program" => "COMP",
                    "Patent" => "PAT",
                    "Map" => "MAP",
                    _ => "UNKNOWN",
                };
                fields.push(("TY", kind.into()));
                continue;
            }
            "%A" => "AU",
            "%E" => "ED",
            "%T" => "TI",
            "%D" => "PY",
            "%J" => "JF",
            "%B" => "T2",
            "%V" => "VL",
            "%N" => "IS",
            "%P" => "SP",
            "%I" => "PB",
            "%C" => "CY",
            "%7" => "ET",
            "%@" => "SN",
            "%R" => "DO",
            "%U" => "UR",
            "%X" => "AB",
            "%K" => "KW",
            "%Z" => "N1",
            "%G" => "LA",
            "%S" => "T3",
            "%!" => "ST",
            _ => "OTHER",
        };
        fields.push((tag, value.to_owned()));
    }
    if start == 0 {
        return Err(SourceError::InvalidData);
    }
    Ok(records.finish())
}

/// Lines split at `\r\n`, `\n` or `\r`, numbered from 1.
fn lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let current = rest?;
        match current.find(['\r', '\n']) {
            Some(end) => {
                let skip = if current[end..].starts_with("\r\n") { 2 } else { 1 };
                rest = Some(&current[end + skip..]);
                Some(&current[..end])
            }
            None => {
                rest = None;
                (!current.is_empty()).then_some(current)
            }
        }
    })
    .enumerate()
    .map(|(index, line)| (index + 1, line))
}

/// `XY  - value`: two capitals or a capital and a digit, two spaces, a hyphen.
fn tag(line: &str) -> Option<(&str, &str)> {
    let bytes = line.as_bytes();
    let valid = bytes.len() >= 5
        && bytes[0].is_ascii_uppercase()
        && (bytes[1].is_ascii_uppercase() || bytes[1].is_ascii_digit())
        && &bytes[2..5] == b"  -"
        && bytes.get(5).is_none_or(|b| *b == b' ');
    valid.then(|| (&line[..2], line[5..].trim()))
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    /// Articles: T2 is the periodical.
    Article,
    /// Chapters and papers: a book or proceedings contains the work.
    Part,
    /// Books: T2 is the series, SP the number of pages.
    Book,
    /// Web pages and posts: T2 is the site.
    Web,
    Other,
}

/// The allowlist: an unknown type is refused, never defaulted.
fn kind(ty: &str) -> Option<(&'static str, Group)> {
    use Group::*;
    Some(match ty {
        "JOUR" | "EJOUR" | "INPR" => ("article-journal", Article),
        "MGZN" => ("article-magazine", Article),
        "NEWS" => ("article-newspaper", Article),
        "BOOK" | "EBOOK" | "EDBOOK" => ("book", Book),
        "CHAP" | "ECHAP" => ("chapter", Part),
        "CPAPER" => ("paper-conference", Part),
        "ENCYC" => ("entry-encyclopedia", Part),
        "DICT" => ("entry-dictionary", Part),
        "THES" => ("thesis", Other),
        "RPRT" => ("report", Other),
        "WEB" | "ELEC" => ("webpage", Web),
        "BLOG" => ("post-weblog", Web),
        "DATA" => ("dataset", Other),
        "COMP" => ("software", Other),
        "PAT" => ("patent", Other),
        "MAP" => ("map", Other),
        "UNPB" | "MANSCPT" => ("manuscript", Other),
        "STAND" => ("standard", Other),
        "VIDEO" => ("motion_picture", Other),
        "SOUND" => ("song", Other),
        "ART" => ("graphic", Other),
        "PCOMM" => ("personal_communication", Other),
        "GEN" => ("document", Other),
        _ => return None,
    })
}

const CONFLICTING: RecordProblem = (WarningCause::Conflicting, None);

/// A record's CSL data, and whether a field was dropped.
fn csl(fields: &[(&str, String)]) -> Result<(BTreeMap<String, Value>, bool), RecordProblem> {
    if fields.iter().any(|(tag, _)| tag.is_empty()) {
        return Err((WarningCause::UnexpectedText, None));
    }
    let all = |tags: &[&str]| -> Vec<&str> {
        fields
            .iter()
            .filter(|(tag, value)| tags.contains(tag) && !value.is_empty())
            .map(|(_, value)| value.as_str())
            .collect()
    };
    // One value, the same however often it is given; two different ones refuse.
    let one = |tags: &[&str]| -> Result<Option<&str>, RecordProblem> {
        let values = all(tags);
        match values.first() {
            Some(first) if values.iter().any(|value| !value.eq_ignore_ascii_case(first)) => Err(CONFLICTING),
            first => Ok(first.copied()),
        }
    };
    let kind_tag = one(&["TY"])?.ok_or((WarningCause::MissingField, Some("TY")))?;
    // Portals use CONF for papers and for whole volumes. IEEE's papers name
    // their proceedings and start on a page; anything else stays refused.
    let conference = kind_tag == "CONF";
    let paper = !all(&["C3", "BT", "T2"]).is_empty() && !all(&["SP"]).is_empty() && !all(&["AU", "A1"]).is_empty();
    let kind_tag = if conference && paper { "CPAPER" } else { kind_tag };
    let (kind, group) = kind(kind_tag).ok_or((WarningCause::UnknownType, None))?;
    let mut csl = BTreeMap::new();
    let mut dropped = false;
    csl.insert("type".into(), Value::String(kind.into()));
    let book_title = if group == Group::Book {
        &["TI", "T1", "CT", "BT"][..]
    } else {
        &["TI", "T1", "CT"]
    };
    text(&mut csl, "title", one(book_title)?);
    text(&mut csl, "id", one(&["ID"])?);

    let names = |tags: &[&str]| -> Option<Value> {
        // A person given twice, however spaced, is one person, in the order first given.
        let mut seen = std::collections::HashSet::new();
        let people: Vec<Value> = all(tags)
            .into_iter()
            .filter_map(|name| match initials_first(name.trim()) {
                Some((initials, family)) => person(&format!("{family}, {initials}"), false),
                None => person(name, false),
            })
            .filter(|person| seen.insert(person.to_string()))
            .collect();
        (!people.is_empty()).then_some(Value::Array(people))
    };
    let put_names = |csl: &mut BTreeMap<String, Value>, field: &str, tags: &[&str]| {
        if let Some(people) = names(tags) {
            csl.insert(field.into(), people);
        }
    };
    // Secondary names are never folded into authors; their role is the type's.
    put_names(&mut csl, "author", &["AU", "A1"]);
    let edited = matches!(group, Group::Book | Group::Part);
    put_names(&mut csl, "editor", if edited { &["ED", "A2"] } else { &["ED"] });
    if edited {
        put_names(&mut csl, "collection-editor", &["A3"]);
        put_names(&mut csl, "translator", &["A4"]);
    }

    let publication_dates = all(&["PY", "Y1"]).into_iter().chain(all(&["DA"]));
    let (issued, lost) = date(publication_dates, DateKind::Publication)?;
    dropped |= lost;
    if let Some(issued) = issued.or_else(|| worded_year(&all(&["PY", "Y1", "DA"]))) {
        csl.insert("issued".into(), issued);
    }

    match date(all(&["Y2"]).into_iter().map(without_access_time), DateKind::Access) {
        Ok((accessed, lost)) => {
            if let Some(accessed) = accessed {
                csl.insert("accessed".into(), accessed);
            }
            dropped |= lost;
        }
        Err(_) => dropped = true,
    }

    match group {
        Group::Article => {
            // Beside JF, the full title, T2 can name the same journal otherwise.
            let full = one(&["JF"])?.map_or_else(|| one(&["T2"]), |full| Ok(Some(full)))?;
            // Many publishers name the journal only here, and without it a
            // reference has no journal. Beside a full title it stays the short one.
            let others: Vec<_> = ["JO", "J2", "JA"].iter().flat_map(|tag| all(&[tag])).collect();
            let name = full.or(others.first().copied());
            let short = others.iter().rev().copied().find(|short| Some(*short) != name);
            text(&mut csl, "container-title", name);
            text(&mut csl, "container-title-short", short);
        }
        Group::Part => {
            let container = if conference {
                let (proceedings, meeting) = (one(&["C3", "BT"])?, one(&["T2"])?);
                if proceedings.is_some() && proceedings != meeting {
                    text(&mut csl, "event-title", meeting);
                }
                proceedings.or(meeting)
            } else if kind == "paper-conference" {
                // Zotero uses T2 for the meeting even when the proceedings are absent.
                text(&mut csl, "event-title", one(&["T2"])?);
                one(&["C3", "BT"])?
            } else {
                one(&["T2", "BT"])?
            };
            text(&mut csl, "container-title", container);
            text(&mut csl, "collection-title", one(&["T3"])?);
        }
        Group::Book => text(&mut csl, "collection-title", one(&["T2", "T3"])?),
        Group::Web => text(&mut csl, "container-title", one(&["T2", "JF"])?),
        Group::Other => {}
    }

    let start = one(&["SP"])?;
    let end = one(&["EP"])?;
    match (start, end) {
        (Some(pages), None) if group == Group::Book => text(&mut csl, "number-of-pages", Some(pages)),
        (Some(start), None) => text(&mut csl, "page", Some(start)),
        (Some(start), Some(end)) => {
            let page = match start.split_once(['-', '–', '—']) {
                // A whole range given twice must agree with its end.
                Some((first, written)) if !same_end(first.trim(), written.trim(), end) => return Err(CONFLICTING),
                Some(_) => start.to_owned(),
                None => format!("{start}-{end}"),
            };
            text(&mut csl, "page", Some(&page));
        }
        (None, end) => dropped |= end.is_some(),
    }
    text(&mut csl, "number", one(&["C7"])?);
    for (field, tag) in [
        ("volume", "VL"),
        ("issue", "IS"),
        ("publisher", "PB"),
        ("publisher-place", "CY"),
        ("edition", "ET"),
        ("title-short", "ST"),
        ("language", "LA"),
    ] {
        match one(&[tag]) {
            Ok(value) => text(&mut csl, field, value),
            Err(_) => dropped = true,
        }
    }
    let serial = match group {
        Group::Article => Some(Serial::Issn),
        Group::Book | Group::Part => Some(Serial::Isbn),
        Group::Web | Group::Other => None,
    };
    if let Some(kind) = serial {
        let (value, lost) = serials(kind, &all(&["SN"]));
        text(&mut csl, kind.field(), value.as_deref());
        dropped |= lost;
    }
    // To search and read, as in a .bib. Notes stay out: databases fill them.
    for (field, tags, between) in [("abstract", &["AB", "N2"][..], "\n\n"), ("keyword", &["KW"], ", ")] {
        let mut parts = all(tags);
        parts.dedup();
        text(
            &mut csl,
            field,
            (!parts.is_empty()).then(|| parts.join(between)).as_deref(),
        );
    }
    let dois = all(&["DO"]);
    if let Some(first) = dois.first() {
        match doi(first) {
            Some(value) if dois.iter().all(|other| doi(other).as_ref() == Some(&value)) => {
                text(&mut csl, "DOI", Some(&value));
            }
            _ => dropped = true,
        }
    }
    // Exports list file links beside web addresses; only a public one is kept.
    let public = all(&["UR"])
        .into_iter()
        .find(|url| ibis_core::citable::PublicUrl::new(url).is_some());
    text(&mut csl, "URL", public);
    Ok((csl, dropped))
}

/// Whether `end` is the end of `first`–`written`, which may be abbreviated
/// (`1654–6` ends at 1656).
fn same_end(first: &str, written: &str, end: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    written == end
        || digits(first)
            && digits(written)
            && written.len() < first.len()
            && end == format!("{}{written}", &first[..first.len() - written.len()])
}

fn text(csl: &mut BTreeMap<String, Value>, field: &str, value: Option<&str>) {
    if let Some(value) = value {
        csl.insert(field.to_owned(), Value::String(value.to_owned()));
    }
}

/// Zotero can put the access time after the final slash. CSL needs the date.
fn without_access_time(value: &str) -> &str {
    let Some((date, time)) = value.rsplit_once('/') else {
        return value;
    };
    if date.split('/').count() != 3 {
        return value;
    }
    let mut fields = time.split(':');
    let valid = |part: &str, limit| {
        !part.is_empty()
            && part.len() <= 2
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && part.parse::<u8>().is_ok_and(|number| number <= limit)
    };
    let hour = fields.next().is_some_and(|part| valid(part, 23));
    let minute = fields.next().is_some_and(|part| valid(part, 59));
    let second = fields.next().is_none_or(|part| valid(part, 59));
    if hour && minute && second && fields.next().is_none() {
        date
    } else {
        value
    }
}

fn valid_access_day(year: &str, month: Option<&str>, day: Option<&str>) -> bool {
    let Some(day) = day else {
        return true;
    };
    match (
        year.parse(),
        month.and_then(|month| month.parse().ok()),
        day.parse::<u8>(),
    ) {
        (Ok(year), Some(month), Ok(day)) => day <= crate::days_in_month(year, month),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DateKind {
    Publication,
    Access,
}

/// The year of a date in words, such as `2018 Mar`, `Spring 2018` or
/// `14 March 2018`, or of a day such as `2018-03-14`. Any other word, such as `accessed`, or a second year leaves
/// the date out.
fn worded_year(values: &[&str]) -> Option<Value> {
    const WORDS: &[&str] = &[
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "sept",
        "spring",
        "summer",
        "autumn",
        "fall",
        "winter",
    ];
    let year = |text: &str| -> Option<String> {
        let (mut year, mut month) = (None, false);
        let mut parts = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|part| !part.is_empty());
        let clear = parts.all(|part| {
            let word = part.to_lowercase();
            if part.len() == 4 && part.bytes().all(|b| b.is_ascii_digit()) {
                year.replace(part.to_owned()).is_none()
            } else if WORDS
                .iter()
                .any(|name| *name == word || word.len() == 3 && name.starts_with(&word))
            {
                month = true;
                true
            } else {
                part.len() < 3 && part.parse::<u8>().is_ok_and(|day| (1..=31).contains(&day))
            }
        });
        let numbers: Vec<_> = text.trim().split('-').collect();
        let day = matches!(numbers[..], [year, month, day]
            if year.len() == 4 && month.len() == 2 && day.len() == 2 && valid_access_day(year, Some(month), Some(day)));
        let year = year.filter(|_| clear && (month || day))?;
        if day {
            return Some(year);
        }
        // `2018/19` and `2018-19` are two years.
        let after = text.split_once(&year)?.1;
        let mut after = after.chars().filter(|c| !c.is_whitespace());
        let two = matches!(after.next(), Some('/' | '-' | '–')) && after.next().is_some_and(|c| c.is_ascii_digit());
        (!two).then_some(year)
    };
    let mut years = values
        .iter()
        .filter(|text| !text.trim().is_empty())
        .map(|text| year(text));
    let first = years.next()??;
    years
        .all(|other| other.as_ref() == Some(&first))
        .then(|| date_parts(&first, None, None))
        .flatten()
}

/// Read agreeing dates. Fuller dates must extend shorter ones. Publication
/// dates may be literal text. Access dates must give readable date parts.
fn date<'a>(values: impl IntoIterator<Item = &'a str>, kind: DateKind) -> Result<(Option<Value>, bool), RecordProblem> {
    const INVALID_DATE: RecordProblem = (WarningCause::Date, None);
    let mut dropped = false;
    let mut year = None;
    let mut parts: Vec<Vec<Value>> = vec![];
    // The parts each value states, a text date's known month and day included.
    let mut stated: Vec<Vec<Value>> = vec![];
    let mut literal: Option<&str> = None;
    for text in values {
        let mut pieces = text.split('/');
        let written_year = pieces.next().unwrap_or_default();
        if written_year.len() != 4 || !written_year.bytes().all(|b| b.is_ascii_digit()) {
            // `DA  - MAY` and the like name no year: nothing to cite by.
            dropped = true;
            continue;
        }
        let month = pieces.next().filter(|month| !month.is_empty());
        let day = pieces.next().filter(|day| !day.is_empty());
        let other = pieces.collect::<Vec<_>>().join("/");
        let exact = date_parts(written_year, month, day).filter(|_| other.trim().is_empty());
        if kind == DateKind::Access && (exact.is_none() || !valid_access_day(written_year, month, day)) {
            dropped = true;
            continue;
        }
        if year
            .replace(written_year)
            .is_some_and(|earlier| earlier != written_year)
        {
            return Err(CONFLICTING);
        }
        if let Some(value) = exact {
            let exact = value["date-parts"][0].as_array().ok_or(INVALID_DATE)?.clone();
            stated.push(exact.clone());
            parts.push(exact);
        } else {
            let known = [(month, day), (month, None), (None, None)]
                .into_iter()
                .find_map(|(month, day)| date_parts(written_year, month, day))
                .ok_or(INVALID_DATE)?;
            stated.push(known["date-parts"][0].as_array().ok_or(INVALID_DATE)?.clone());
            if literal.is_some_and(|earlier| earlier != text) {
                return Err(CONFLICTING);
            }
            literal = Some(text);
        }
    }
    stated.sort_by_key(Vec::len);
    if stated
        .iter()
        .any(|shorter| !stated.last().is_some_and(|fullest| fullest.starts_with(shorter)))
    {
        return Err(CONFLICTING);
    }
    parts.sort_by_key(Vec::len);
    let fullest = parts.last();
    let parsed = match (fullest, literal) {
        (Some(fullest), Some(text)) if fullest.len() == 1 => serde_json::json!({"literal": text}),
        (Some(fullest), _) => serde_json::json!({"date-parts": [fullest]}),
        (None, Some(text)) => serde_json::json!({"literal": text}),
        (None, None) => return Ok((None, dropped)),
    };
    Ok((Some(parsed), dropped))
}
