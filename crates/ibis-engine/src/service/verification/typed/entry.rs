//! Reading a bibliography entry for verification, pasted references and typed citations.
use super::super::{
    Evidence, Fields, Part, author_name, author_year, identifiers_in, normalize, numbered, public_doi, title_words,
    year_in,
};
use super::{Listed, Person, byline, month_number, spelling};
use ibis_core::model::names_a_group;
use serde_json::Value;

/// `text` as an entry of a reference list, with or without a number.
pub(in crate::service::verification) fn read(text: &str) -> Option<Listed<'_>> {
    let text = text.trim();
    let (number, rest) = split_number(text);
    entry(rest, number)
}

pub(in crate::service::verification) fn split_number(text: &str) -> (Option<u32>, &str) {
    numbered(text).map_or((None, text), |(number, rest)| (Some(number), rest))
}

/// A list definition is not a reference to another numbered entry.
pub(in crate::service::verification) fn definition(text: &str, number: Option<u32>) -> Option<Evidence<'_>> {
    let mut item = entry(text, number)?.evidence;
    item.number = None;
    Some(item)
}

fn entry(text: &str, number: Option<u32>) -> Option<Listed<'_>> {
    // A second date can belong to the same entry. "Reprinted in 2001."
    // otherwise looks like a surname followed by a year.
    if text.starts_with(['(', '[', '‘', '“', '\'', '"'])
        || text.split_whitespace().next().is_some_and(|word| {
            matches!(
                word.to_ascii_lowercase().as_str(),
                "reprint" | "reprinted" | "edition" | "vol." | "volume"
            )
        })
    {
        return None;
    }
    let (before, mut evidence, publication, simple_date) = if let Some(parts) = description(text) {
        parts
    } else {
        // Vancouver puts the year after the journal or publisher.
        let number = number?;
        let (before, rest) = text.split_once(". ")?;
        let year = year_in(rest)?;
        let (title, _) = rest.split_once(". ")?;
        if year.from <= title.len() {
            return None;
        }
        (
            before,
            Evidence {
                year: Some(year.year),
                letter: year.letter,
                title: Some(title),
                shown: rest,
                number: Some(number),
                ..Evidence::identified(identifiers_in(text))
            },
            Part::Unreadable,
            false,
        )
    };
    // In "Revised edition (2001). Other Press." the date belongs to
    // the preceding work. Keep the label and publisher with that work.
    if let Some((label, last)) = before.rsplit_once(char::is_whitespace)
        && !label.trim_end().ends_with(',')
        && matches!(
            last.to_ascii_lowercase().as_str(),
            "edition" | "edition." | "ed." | "translation" | "translation." | "trans."
        )
    {
        return None;
    }
    let head = before.trim_end_matches('.');
    let by = head
        .strip_suffix(" (Eds.)")
        .or_else(|| head.strip_suffix(" (Ed.)"))
        .unwrap_or(head);
    // In Chicago the stop after the last surname ends the byline.
    // In APA the stop after a given initial belongs to the name.
    let initial = by == head && by.contains(',') && by.split_whitespace().next_back().is_some_and(super::initials);
    // "Fen, R., … Vale, A." leaves authors out, like "et al.".
    let authors = if by.ends_with(" et al") || by.contains('…') || by.contains("...") || by.contains(". . .") {
        Part::Unreadable
    } else if !by.contains(',') && names_a_group(by) {
        Part::Read(vec![Person {
            family: normalize(by),
            spelling: spelling(by),
            ..Person::default()
        }])
    } else if let Some(people) = byline(if initial { before } else { by }) {
        Part::Read(people)
    } else {
        Part::Unreadable
    };
    if let Part::Read(people) = &authors {
        evidence.author = Some(people.first()?.family.clone());
        evidence.coauthors = people.iter().skip(1).map(|name| name.family.clone()).collect();
    } else {
        // A damaged byline is still a rival, never an automatic choice.
        evidence.author = Some(author_name(before).or_else(|| before.ends_with('.').then(|| normalize(head)))?);
        evidence.unclear = true;
    }
    Some(Listed {
        text,
        head,
        editors: by != head,
        evidence,
        authors,
        publication,
        simple_date,
        works: Vec::new(),
        rendered: Vec::new(),
    })
}

fn description(text: &str) -> Option<(&str, Evidence<'_>, Part<Fields>, bool)> {
    let (before, year, written_year, tail) = author_year(text, None)?;
    let simple_date = tail.starts_with(").");
    let mut month_day = None;
    let shown = if let Some(date) = tail.strip_prefix(',') {
        let (date, title) = date.split_once(").")?;
        let plain = ibis_core::model::strip_markup(date.trim());
        let (month, day) = if let Some((m, d)) = plain.strip_suffix('日').and_then(|s| s.split_once('月')) {
            (m.parse().ok()?, Some(d.parse().ok()?))
        } else {
            let mut words = plain.split_whitespace();
            let month = month_number(words.next()?)?;
            let day = words.next().map(str::parse).transpose().ok()?;
            if words.next().is_some() {
                return None;
            }
            (month, day)
        };
        if !(1..=12).contains(&month) || day.is_some_and(|d| !(1..=31).contains(&d)) {
            return None;
        }
        month_day = Some((month, day));
        title
    } else {
        tail.strip_prefix(").").or_else(|| tail.strip_prefix(". "))?
    }
    .trim();
    let title = shown;
    let mut title_variants = Vec::new();
    let mut boundary = None;
    let mut abbreviated = Vec::new();
    for (at, mark) in title.match_indices(['.', '?', '!']) {
        let end = at + 1;
        if end < title.len() && !title[end..].starts_with(char::is_whitespace) {
            continue;
        }
        let word = title[..at].split_whitespace().next_back().unwrap_or("");
        let abbreviation = mark == "."
            && (word.contains('.')
                || matches!(word, "Dr" | "Mr" | "Mrs" | "Prof" | "St" | "v" | "vs" | "etc")
                || title[end..].trim_start().starts_with('§'));
        if boundary.is_none() && (!abbreviation || end == title.len()) {
            boundary = Some(end);
        } else {
            if boundary.is_none() {
                abbreviated.push(end);
            }
            if title_variants.len() < 8 {
                title_variants.push(title_words(&title[..end]));
            }
        }
    }
    let (title, rest) = title.split_at(boundary.unwrap_or(title.len()));
    // In "Tides in the U.S. Invented Shore, 7, 14." the title may end at the
    // abbreviation. In "“Tides.” Invented Shore, 7." it ends at the quote.
    let quotes = |mark: char| title.matches(mark).count();
    let holds_more = abbreviated
        .iter()
        .any(|end| journal(title[*end..].trim_end_matches('.')).is_some())
        || quotes('“') != quotes('”')
        || quotes('"') % 2 == 1
        || ['”', '"'].iter().any(|mark| title.contains(&format!(".{mark} ")));
    let title = title.trim_matches(['"', '“', '”', '*', '.']);
    if title.is_empty()
        || ["http:", "https:", "doi:", "arxiv:"]
            .iter()
            .any(|prefix| title.to_lowercase().starts_with(prefix))
    {
        return None;
    }
    let known = Evidence::identified(identifiers_in(text));
    let written_doi = known.doi.as_ref().and_then(|doi| {
        text.split_whitespace()
            .map(|word| {
                word.trim_matches(['<', '>', '"', '[', ']'])
                    .trim_end_matches(['.', ',', ';'])
            })
            .find(|word| public_doi(word).as_ref() == Some(doi))
    });
    Some((
        before,
        Evidence {
            shown,
            month_day,
            written_doi,
            written_year: Some(written_year),
            letter: year.letter,
            journal: rest
                .split([',', ';'])
                .next()
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.contains(':') && public_doi(name).is_none())
                .map(title_words),
            year: Some(year.year),
            title: Some(title),
            title_variants,
            ..known
        },
        if holds_more {
            Part::Unreadable
        } else {
            publication(rest)
        },
        simple_date,
    ))
}

fn after_label<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    let text = text.trim();
    text.get(..label.len())?
        .eq_ignore_ascii_case(label)
        .then(|| text[label.len()..].trim_start())
}

fn publication(rest: &str) -> Part<Fields> {
    let rest = rest
        .split_whitespace()
        .filter(|word| {
            *word != "doi:"
                && !ibis_core::identifier::parse_asked(word).is_some_and(|id| match id.kind.as_str() {
                    "doi" | "arxiv" => true,
                    "pmid" => word.contains(':'),
                    _ => false,
                })
        })
        .collect::<Vec<_>>()
        .join(" ");
    let rest = rest.trim_matches(['.', '"', '”', '*', ' ']);
    if rest.is_empty() {
        Part::Absent
    } else {
        journal(rest).map_or(Part::Unreadable, Part::Read)
    }
}

fn journal(rest: &str) -> Option<Fields> {
    let mut fields = Fields::new();
    let mut put = |field: &str, value: Value| fields.insert(field.into(), value);
    // Without a volume the words may be a publisher's.
    let digits = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_digit());
    let volume = |text: &str| -> Option<(String, Option<String>)> {
        let text = after_label(text, "vol.").unwrap_or(text.trim()).replace('*', "");
        let (volume, issue) = match text.strip_suffix(')').and_then(|text| text.split_once('(')) {
            Some((volume, issue)) => (volume.trim().to_owned(), Some(issue.to_owned())),
            None => (text, None),
        };
        (digits(&volume) && issue.as_deref().is_none_or(digits)).then_some((volume, issue))
    };
    let (head, last) = rest.rsplit_once(',')?;
    let (journal, (volume, issue), pages) = match head.rsplit_once(',') {
        Some((left, middle))
            if let Some(issue) = after_label(middle, "no.")
                && digits(issue) =>
        {
            let (journal, number) = left.rsplit_once(',')?;
            let (volume, None) = volume(number)? else { return None };
            (journal, (volume, Some(issue.to_owned())), Some(last.trim()))
        }
        Some((journal, middle)) if let Some(parsed) = volume(middle) => (journal, parsed, Some(last.trim())),
        _ => (head, volume(last)?, None),
    };
    // More than a journal: the end of a title, or a volume before pages
    // such as `14, 18`.
    if journal.contains(['?', '!']) {
        return None;
    }
    put("type", "article-journal".into());
    put(
        "container-title",
        ibis_core::model::strip_markup(journal.trim_matches(['*', ' '])).into(),
    );
    put("volume", volume.into());
    if let Some(issue) = issue {
        put("issue", issue.into());
    }
    if let Some(pages) = pages {
        let pages = after_label(pages, "pp.")
            .or_else(|| after_label(pages, "p."))
            .unwrap_or(pages);
        let page = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '–');
        if !pages.chars().all(page) || !pages.contains(|c: char| c.is_ascii_digit()) {
            return None;
        }
        put("page", pages.replace('–', "-").into());
    }
    Some(fields)
}
