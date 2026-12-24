//! The works a document cites, one record each, so one work prints one entry
//! and one number however many libraries it was cited from.

use ibis_core::same_paper::Description;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};

/// What a record says that no reference list prints, and that another source
/// of the same work says differently or leaves out.
const UNPRINTED: [&str; 7] = [
    "id",
    "abstract",
    "accessed",
    "citation-key",
    "keyword",
    "language",
    "source",
];

struct Work {
    description: Description,
    /// Everything it prints, when that is enough to know it by.
    printed: Option<BTreeMap<String, Value>>,
    /// The words the person gave its entry.
    words: Option<String>,
}

#[derive(Default)]
pub(super) struct Works {
    records: Vec<Value>,
    works: Vec<Work>,
    by_uri: BTreeMap<String, usize>,
    /// The addresses citations are kept under, not only name beside their own.
    own: HashSet<String>,
    by_title: HashMap<Vec<String>, Vec<usize>>,
    /// Entries the person worded, by the address they are filed under.
    words: BTreeMap<String, String>,
    /// The library's record of a work cited in this request.
    fresh: BTreeMap<usize, Value>,
}

impl Works {
    /// `words` holds the entries of the bibliography the person worded.
    pub(super) fn new(words: BTreeMap<String, String>) -> Self {
        Self {
            words,
            ..Self::default()
        }
    }

    /// The records, each with its place as its id.
    pub(super) fn records(&self) -> &[Value] {
        &self.records
    }

    /// The work `entry` cites under `uri`, its first. A library is known by
    /// where it is, so the same file on another computer, a renamed key or a
    /// citation Zotero made gives a work a second URI. It stays one work when
    /// a citation names both and nothing speaks against it, or when its
    /// records leave no doubt.
    pub(super) fn cited(
        &mut self,
        uri: &str,
        entry: &Map<String, Value>,
        fresh: &BTreeMap<String, Value>,
    ) -> Option<usize> {
        let known = self.by_uri.get(uri).copied().filter(|_| self.own.contains(uri));
        let new = fresh.get(uri);
        let Some(Value::Object(data)) = new.or_else(|| entry.get("itemData")) else {
            return known.or_else(|| self.by_uri.get(uri).copied());
        };
        let named = entry.get("uris").and_then(Value::as_array).into_iter().flatten();
        let uris: Vec<_> = std::iter::once(uri).chain(named.filter_map(Value::as_str)).collect();
        let found = Work {
            description: Description::of(&data.clone().into()),
            printed: printed(data),
            words: uris.iter().find_map(|uri| self.words.get(*uri)).cloned(),
        };
        let known = known
            .or_else(|| self.linked(&uris, &found))
            .or_else(|| self.alike(&found));
        let work = known.unwrap_or(self.records.len());
        if known.is_none() || new.is_some() {
            let mut data = data.clone();
            data.insert("id".into(), Value::String(format!("w{work}")));
            let data = Value::Object(data);
            let title = self.by_title.entry(found.description.title().to_vec()).or_default();
            if !title.contains(&work) {
                title.push(work);
            }
            if known.is_some() {
                self.records[work] = data;
                self.works[work] = Work {
                    words: found.words.or_else(|| self.works[work].words.take()),
                    ..found
                };
            } else {
                self.records.push(data);
                self.works.push(found);
            }
        }
        if let Some(new) = new {
            self.fresh.insert(work, new.clone());
        }
        self.own.insert(uri.to_owned());
        self.by_uri.insert(uri.to_owned(), work);
        for uri in &uris[1..] {
            self.by_uri.entry((*uri).to_owned()).or_insert(work);
        }
        Some(work)
    }

    /// The work another of the citation's addresses names.
    fn linked(&self, uris: &[&str], found: &Work) -> Option<usize> {
        uris.iter()
            .filter_map(|uri| self.by_uri.get(*uri).copied())
            .find(|work| {
                let work = &self.works[*work];
                work.agrees(found) && !work.description.contradicts(&found.description)
            })
    }

    /// The one work whose record leaves no doubt. Several leave some.
    fn alike(&self, found: &Work) -> Option<usize> {
        let mut alike = self
            .by_title
            .get(found.description.title())
            .into_iter()
            .flatten()
            .copied()
            .filter(|work| {
                let work = &self.works[*work];
                work.agrees(found)
                    && (work.description.same(&found.description)
                        || found.printed.is_some() && work.printed == found.printed)
            });
        alike.next().filter(|_| alike.next().is_none())
    }

    /// Give every URI of a newly cited work the library's record of it, each
    /// under its own name.
    pub(super) fn settle(&self, fresh: &mut BTreeMap<String, Value>) {
        for (uri, work) in &self.by_uri {
            if let Some(data) = self.fresh.get(work)
                && !fresh.contains_key(uri)
            {
                let mut data = data.clone();
                data["id"] = Value::String(uri.clone());
                fresh.insert(uri.clone(), data);
            }
        }
    }

    /// Every URI the work cited as `uri` goes by.
    pub(super) fn uris<'a>(&'a self, uri: &str) -> impl Iterator<Item = &'a String> {
        let work = self.by_uri.get(uri).copied();
        self.by_uri
            .iter()
            .filter(move |(_, other)| Some(**other) == work)
            .map(|(uri, _)| uri)
    }
}

impl Work {
    /// Two entries the person worded differently are two.
    fn agrees(&self, other: &Self) -> bool {
        self.words.is_none() || other.words.is_none() || self.words == other.words
    }
}

/// Everything a record prints, when it names an author's work of one year or a
/// place in a journal. Two editorials of one year can print the same.
fn printed(data: &Map<String, Value>) -> Option<BTreeMap<String, Value>> {
    let has = |field: &str| {
        data.get(field).is_some_and(|value| match value {
            Value::String(text) => !text.trim().is_empty(),
            Value::Array(list) => !list.is_empty(),
            value => !value.is_null(),
        })
    };
    let known =
        has("title") && has("issued") && (has("author") || has("editor") || has("container-title") && has("page"));
    known.then(|| {
        data.iter()
            .filter(|(field, _)| !UNPRINTED.contains(&field.as_str()))
            .map(|(field, value)| (field.clone(), value.clone()))
            .collect()
    })
}
