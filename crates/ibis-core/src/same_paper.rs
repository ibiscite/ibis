//! Whether two descriptions name the same paper. Printing a paper twice is a
//! small nuisance and printing the wrong one is not, so doubt means two.

use crate::contract::Csl;
use serde_json::Value;
use std::collections::BTreeMap;

/// Facts whose text says which part of a work, or which form of it, is meant.
const PARTS: [&str; 8] = [
    "volume",
    "issue",
    "number",
    "chapter-number",
    "part",
    "part-number",
    "supplement-number",
    "version",
];

/// What a record says of its paper, in words that can be compared. An empty
/// one says nothing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Description {
    doi: Option<String>,
    title: Vec<String>,
    authors: Vec<Name>,
    translators: Vec<Name>,
    year: Option<String>,
    edition: Vec<String>,
    kind: String,
    language: String,
    container: Vec<String>,
    pages: Vec<String>,
    first_page: String,
    parts: [Vec<String>; PARTS.len()],
}

#[derive(Debug, Clone, PartialEq)]
struct Name {
    family: Vec<String>,
    given: Vec<String>,
}

impl Description {
    pub fn of(csl: &Csl) -> Self {
        let text = |field: &str| match csl.get(field) {
            Some(Value::String(text)) => text.trim().to_owned(),
            Some(Value::Number(number)) => number.to_string(),
            _ => String::new(),
        };
        let names = |field: &str| {
            let names = csl.get(field).and_then(Value::as_array);
            names.into_iter().flatten().map(Name::of).collect::<Vec<_>>()
        };
        let page = text("page");
        Self {
            doi: crate::identifier::csl_doi(csl).map(|doi| doi.to_lowercase()),
            title: words(&text("title")),
            authors: names(if csl.contains_key("author") { "author" } else { "editor" }),
            translators: names("translator"),
            year: crate::summary::issued_year(csl.get("issued")).map(|year| year.to_string()),
            edition: edition(&text("edition")),
            // A document is what a source calls anything it has no name for.
            kind: Some(text("type")).filter(|kind| kind != "document").unwrap_or_default(),
            language: language(&text("language")),
            container: container_words(&text("container-title")),
            pages: pages(&page),
            first_page: pages(page.split(['-', '–', '—', ',']).next().unwrap_or_default()).concat(),
            parts: PARTS.map(|field| words(&text(field)).iter().map(|word| unpadded(word)).collect()),
        }
    }

    /// The title's words, by which descriptions worth comparing are found.
    pub fn title(&self) -> &[String] {
        &self.title
    }

    pub fn doi(&self) -> Option<&str> {
        self.doi.as_deref()
    }

    /// Whether they name different works, even under one key and one DOI:
    /// another title, year, edition or author. A subtitle or names that only
    /// one of them gives say nothing.
    pub fn another_work(&self, other: &Self) -> bool {
        differ(self.year.as_slice(), other.year.as_slice())
            || differ(&self.edition, &other.edition)
            || others(&self.authors, &other.authors)
            || !self.title.starts_with(&other.title) && !other.title.starts_with(&self.title)
    }

    /// Whether none of the people of one wrote the other, and the years differ
    /// too. A preprint and its article share at least one author.
    pub fn by_others_in_another_year(&self, other: &Self) -> bool {
        let mut families = self.authors.iter().map(|name| &name.family);
        differ(self.year.as_slice(), other.year.as_slice())
            && !self.authors.is_empty()
            && !other.authors.is_empty()
            && !families.any(|family| other.authors.iter().any(|name| name.family == *family))
    }

    /// Whether anything both of them say speaks against one paper. A book and
    /// its chapter, a preprint and its article, two translations or the notes
    /// of one issue can share a DOI.
    pub fn contradicts(&self, other: &Self) -> bool {
        self.another_work(other)
            || differ(self.doi.as_slice(), other.doi.as_slice())
            || others(&self.translators, &other.translators)
            || differ(self.kind.as_bytes(), other.kind.as_bytes())
            || differ(self.language.as_bytes(), other.language.as_bytes())
            || self.pages.iter().zip(&other.pages).any(|(one, other)| one != other)
            || self
                .parts
                .iter()
                .zip(&other.parts)
                .any(|(one, other)| differ(one, other))
            || !self.container.is_empty()
                && !other.container.is_empty()
                && !same_container(&self.container, &other.container)
    }

    /// Whether it says all of what the other says in names, titles and pages,
    /// for two of one paper: a subtitle, a first name in full, the last page.
    pub fn covers(&self, other: &Self) -> bool {
        let names = |one: &[Name], other: &[Name]| {
            one.len() >= other.len()
                && one
                    .iter()
                    .zip(other)
                    .all(|(one, other)| longer(&one.given, &other.given))
        };
        self.title.len() >= other.title.len()
            && longer(&self.container, &other.container)
            && self.pages.len() >= other.pages.len()
            && names(&self.authors, &other.authors)
            && names(&self.translators, &other.translators)
    }

    /// Whether two entries of files a person joins are one paper, where a copy
    /// may lack the DOI: one DOI, or one title in one year by the same people,
    /// and nothing against it.
    pub fn likely(&self, other: &Self) -> bool {
        let alike = !self.title.is_empty()
            && self.title == other.title
            && self.year == other.year
            && self.edition == other.edition
            && !self.authors.is_empty()
            && self.authors.len() == other.authors.len();
        (alike || self.doi.is_some() && self.doi == other.doi) && !self.contradicts(other)
    }

    /// Whether they are surely one work, where nobody is asked and a wrong yes
    /// would keep a work out: alike in full, and neither says where or in which
    /// part it appeared unless the other says the same. Many works are called
    /// Editorial or Book review.
    pub fn surely(&self, other: &Self) -> bool {
        self.title.len() > 2
            && self.year.is_some()
            && self.likely(other)
            && self.kind == other.kind
            && self.parts == other.parts
            && self.pages == other.pages
            && self.translators.len() == other.translators.len()
            && self.container.is_empty() == other.container.is_empty()
    }

    /// Merge shows corrections to the person choosing between two copies.
    pub fn same_for_merge(&self, other: &Self, same_isbn: bool) -> bool {
        if differ(&self.title, &other.title) || self.translators.is_empty() != other.translators.is_empty() {
            return false;
        }
        let identified = same_isbn || self.doi.is_some() && self.doi == other.doi;
        let described = !self.title.is_empty()
            && self.title == other.title
            && self.year.is_some()
            && self.year == other.year
            && !self.authors.is_empty()
            && !other.authors.is_empty();
        if !identified && !described {
            return false;
        }
        // A new coauthor can appear anywhere after the first. If each list
        // names someone the other lacks, keep both publications.
        let includes =
            |one: &[Name], two: &[Name]| two.iter().all(|name| one.iter().any(|candidate| name.fits(candidate)));
        if !identified && !includes(&self.authors, &other.authors) && !includes(&other.authors, &self.authors) {
            return false;
        }
        // Online first and in print, one DOI and title can carry two years.
        let one_title = !self.title.is_empty() && self.title == other.title;
        let identity = |work: &Self| {
            let mut work = work.clone();
            work.authors.truncate(1);
            if identified {
                if one_title {
                    work.year = None;
                }
                work.pages.clear();
                for (name, part) in PARTS.iter().zip(&mut work.parts) {
                    if matches!(*name, "volume" | "issue" | "number") {
                        part.clear();
                    }
                }
            } else {
                // A supplement page can have several words, as in S 12.
                work.pages.clear();
                if !work.first_page.is_empty() {
                    work.pages.push(std::mem::take(&mut work.first_page));
                }
            }
            work
        };
        !identity(self).contradicts(&identity(other))
    }

    /// Whether they are sure to be one paper: one DOI under one title, in one
    /// year and edition, by the same people, and nothing against it. A paper
    /// without an author, such as an editorial, is known by its pages.
    pub fn same(&self, other: &Self) -> bool {
        self.doi.is_some()
            && self.doi == other.doi
            && !self.title.is_empty()
            && self.title == other.title
            && self.year == other.year
            && self.edition == other.edition
            && self.authors.len() == other.authors.len()
            && !(self.authors.is_empty() && (self.pages.is_empty() || other.pages.is_empty()))
            && !self.contradicts(other)
    }
}

/// The papers described more than once, each with all its copies in the order given.
pub fn copies<T>(works: impl IntoIterator<Item = (T, Description)>) -> Vec<Vec<T>> {
    let mut alike: BTreeMap<Vec<String>, Vec<(T, Description)>> = BTreeMap::new();
    for (work, description) in works {
        if !description.title.is_empty() {
            let title = description.title.clone();
            alike.entry(title).or_default().push((work, description));
        }
    }
    let mut found = Vec::new();
    for mut rest in alike.into_values() {
        while rest.len() > 1 {
            let (first, described) = rest.remove(0);
            let others: Vec<_> = rest.extract_if(.., |(_, other)| described.likely(other)).collect();
            if !others.is_empty() {
                found.push(
                    std::iter::once(first)
                        .chain(others.into_iter().map(|(work, _)| work))
                        .collect(),
                );
            }
        }
    }
    found
}

/// Words that a journal's short name leaves out.
const SMALL: [&str; 14] = [
    "a", "and", "de", "der", "des", "di", "du", "et", "for", "la", "of", "on", "the", "und",
];

/// Whether two lists of names can't be one list, or the start of one.
fn others(one: &[Name], other: &[Name]) -> bool {
    one.iter().zip(other).any(|(one, other)| !one.fits(other))
}

/// Whether no word is missing or shorter than in the other.
fn longer(one: &[String], other: &[String]) -> bool {
    one.len() >= other.len()
        && one
            .iter()
            .zip(other)
            .all(|(one, other)| one.chars().count() >= other.chars().count())
}

fn differ<T: PartialEq>(one: &[T], other: &[T]) -> bool {
    !one.is_empty() && !other.is_empty() && one != other
}

/// Container titles can shorten words, as in `Natl` for `National`.
pub fn abbreviated_container(one: &str, other: &str) -> bool {
    let (one, other) = (container_words(one), container_words(other));
    !one.is_empty() && same_container(&one, &other)
}

fn container_words(title: &str) -> Vec<String> {
    words(title)
        .into_iter()
        .filter(|word| !SMALL.contains(&word.as_str()))
        .collect()
}

fn same_container(one: &[String], other: &[String]) -> bool {
    one.len() == other.len() && one.iter().zip(other).all(|(a, b)| shortens(a, b))
}

fn shortens(one: &str, other: &str) -> bool {
    let (short, long) = if one.len() < other.len() {
        (one, other)
    } else {
        (other, one)
    };
    let mut rest = long.chars();
    short.chars().next() == long.chars().next() && short.chars().all(|letter| rest.any(|other| other == letter))
}

impl Name {
    fn of(name: &Value) -> Self {
        let text = |field: &str| name.get(field).and_then(Value::as_str).unwrap_or_default();
        let family = ["dropping-particle", "non-dropping-particle", "family", "literal"]
            .map(text)
            .join(" ");
        let given = text("given")
            .split(|c: char| c.is_whitespace() || matches!(c, '.' | '-' | '‐' | '‑'))
            .flat_map(|part| {
                // AB is A. B., unlike Ab.
                let letters = part.chars().count();
                if (2..=3).contains(&letters) && part.chars().all(char::is_uppercase) {
                    part.chars().map(String::from).collect()
                } else {
                    vec![part.to_owned()]
                }
            })
            .flat_map(|part| words(&part))
            .collect();
        Self {
            family: words(&family),
            given,
        }
    }

    /// Whether they can be one person: `A. Fen` is `Ada Fen`, not `Ben Fen`.
    fn fits(&self, other: &Self) -> bool {
        self.family == other.family
            && self.given.iter().zip(&other.given).all(|(one, other)| {
                let initial = |short: &str, long: &str| short.chars().count() == 1 && long.starts_with(short);
                one == other || initial(one, other) || initial(other, one)
            })
    }
}

fn unpadded(word: &str) -> String {
    let number = word.trim_start_matches('0');
    if number.is_empty() { word } else { number }.to_owned()
}

/// 2, 2nd ed. and Second Edition are one edition; 2.1 is another.
fn edition(text: &str) -> Vec<String> {
    let mut edition = words(text);
    if edition.len() > 1
        && edition
            .last()
            .is_some_and(|word| ["ed", "edn", "edition"].contains(&word.as_str()))
    {
        edition.pop();
    }
    if let [word] = edition.as_mut_slice() {
        const ORDINALS: [&str; 10] = [
            "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth", "tenth",
        ];
        if let Some(number) = ORDINALS.iter().position(|ordinal| ordinal == word) {
            *word = (number + 1).to_string();
        } else if let Some(number) = ["st", "nd", "rd", "th"].iter().find_map(|end| word.strip_suffix(end))
            && !number.is_empty()
            && number.bytes().all(|byte| byte.is_ascii_digit())
        {
            *word = number.to_owned();
        }
    }
    edition
}

/// The language of a tag such as `en-GB`. A name such as `English` can't be compared.
fn language(text: &str) -> String {
    let tag = text.split(['-', '_']).next().unwrap_or_default().to_lowercase();
    if tag.len() == 2 { tag } else { String::new() }
}

/// The page numbers in order, a range's short end in full: 117–25 is 117, 125.
pub fn pages(text: &str) -> Vec<String> {
    let mut pages: Vec<String> = Vec::new();
    for word in words(text) {
        if pages.is_empty() && ["p", "pp"].contains(&word.as_str()) {
            continue;
        }
        let digits = |word: &str| word.bytes().all(|byte| byte.is_ascii_digit());
        let whole = pages
            .last()
            .filter(|start| digits(start) && digits(&word) && word.len() < start.len())
            .map(|start| format!("{}{word}", &start[..start.len() - word.len()]));
        pages.push(whole.unwrap_or(word));
    }
    pages
}

/// The words of a text without markup, case, accents or punctuation.
pub fn words(text: &str) -> Vec<String> {
    crate::search::normalize(&crate::model::strip_markup(text))
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn description(change: &Value) -> Description {
        let mut csl = json!({
            "type": "article-journal", "title": "Signals from <i>invented</i> shores", "DOI": "10.5555/Shores",
            "author": [{"family": "Møller", "given": "Mia Kim"}, {"family": "Fen", "given": "Ada"}],
            "issued": {"date-parts": [[2024]]}, "volume": "3", "page": "117-125",
            "container-title": "Journal of the National Shores"
        });
        for (field, value) in change.as_object().unwrap() {
            if value.is_null() {
                csl.as_object_mut().unwrap().remove(field);
            } else {
                csl[field] = value.clone();
            }
        }
        Description::of(&csl.as_object().unwrap().clone().into())
    }

    #[test]
    fn other_people_in_another_year_wrote_another_paper() {
        let paper = description(&json!({}));
        let by = |family: &str, year: u32| json!({"author": [{"family": family}], "issued": {"date-parts": [[year]]}});
        for (other, expected) in [
            (by("Reed", 2019), true),
            (by("Reed", 2024), false),
            // A preprint, and a changed list of authors.
            (by("Moller", 2023), false),
            (json!({"author": null, "issued": {"date-parts": [[2019]]}}), false),
            (json!({"author": [{"family": "Reed"}], "issued": null}), false),
        ] {
            let other = description(&other);
            assert_eq!(paper.by_others_in_another_year(&other), expected);
            assert_eq!(other.by_others_in_another_year(&paper), expected);
        }
    }

    /// Each pair with whether it is sure to be one paper, and whether it
    /// cannot be. Neither means that nobody can tell.
    #[test]
    fn pairs_have_one_answer_in_both_directions() {
        const SAME: (bool, bool) = (true, false);
        const DOUBT: (bool, bool) = (false, false);
        const APART: (bool, bool) = (false, true);
        let paper = json!({});
        let authors = |first: &str, second: &str| json!({"author": [{"family": "Møller", "given": first}, {"family": "Fen", "given": second}]});
        let editorial = |page: Value| json!({"title": "Editorial", "author": null, "page": page});
        for (one, other, expected) in [
            // Another way to write the same.
            (&paper, json!({}), SAME),
            (
                &paper,
                json!({"DOI": "https://doi.org/10.5555/shores", "title": "Signals from Invented Shores."}),
                SAME,
            ),
            (&paper, authors("M. K.", "A."), SAME),
            (&paper, authors("MK", "Ada B."), SAME),
            (&paper, json!({"issued": {"date-parts": [["2024", 5]]}}), SAME),
            (&paper, json!({"page": "117–125"}), SAME),
            (&paper, json!({"page": "pp. 117--25"}), SAME),
            (&paper, json!({"page": "117"}), SAME),
            (&paper, json!({"container-title": "J. Natl. Shores"}), SAME),
            (&paper, json!({"volume": 3, "language": "en-GB"}), SAME),
            (&json!({"language": "en"}), json!({"language": "en-GB"}), SAME),
            (&json!({"edition": "2nd ed."}), json!({"edition": 2}), SAME),
            (&json!({"edition": "Second edition"}), json!({"edition": "2"}), SAME),
            (&editorial(json!("5-6")), editorial(json!("5–6")), SAME),
            // What one of them does not say.
            (
                &paper,
                json!({"volume": null, "page": null, "container-title": null, "abstract": "Exported"}),
                SAME,
            ),
            (
                &paper,
                json!({"title": "Signals from invented shores: a review"}),
                DOUBT,
            ),
            (&paper, json!({"DOI": null}), DOUBT),
            (&paper, json!({"issued": null}), DOUBT),
            (&paper, json!({"edition": "2"}), DOUBT),
            (&paper, json!({"author": [{"family": "Møller", "given": "M."}]}), DOUBT),
            (&editorial(json!("5-6")), editorial(Value::Null), DOUBT),
            (&editorial(Value::Null), editorial(Value::Null), DOUBT),
            (&json!({"title": null}), json!({"title": null}), DOUBT),
            // Two works, most of them under one DOI.
            (&paper, json!({"issued": {"date-parts": [[2012]]}}), APART),
            (&paper, json!({"DOI": "10.5555/preprint"}), APART),
            (&paper, json!({"title": "Rivers release carbon"}), APART),
            (&paper, authors("Mia Kim", "Ben"), APART),
            (
                &json!({"translator": [{"family": "Vale", "given": "Ines"}]}),
                json!({"translator": [{"family": "Vale", "given": "I."}]}),
                SAME,
            ),
            (
                &json!({"translator": [{"family": "Vale", "given": "Ines"}]}),
                json!({"translator": [{"family": "Reed", "given": "Robin"}]}),
                APART,
            ),
            (&paper, authors("Lea", "Ada"), APART),
            (&paper, json!({"volume": 4}), APART),
            (&paper, json!({"page": "117-119"}), APART),
            (
                &paper,
                json!({"container-title": "Annals of the National Shores"}),
                APART,
            ),
            (&paper, json!({"type": "article"}), APART),
            (&editorial(json!("5-6")), editorial(json!("7-8")), APART),
            (&json!({"type": "book"}), json!({"type": "chapter"}), APART),
            (&json!({"edition": "2.1"}), json!({"edition": "2.3"}), APART),
            (&json!({"part-number": "1"}), json!({"part-number": "2"}), APART),
            (&json!({"version": "1.0"}), json!({"version": "2.0"}), APART),
            (&json!({"language": "en"}), json!({"language": "de"}), APART),
        ] {
            let (left, right) = (description(one), description(&other));
            for (left, right) in [(&left, &right), (&right, &left)] {
                assert_eq!((left.same(right), left.contradicts(right)), expected, "{one} {other}");
            }
        }
    }
}
