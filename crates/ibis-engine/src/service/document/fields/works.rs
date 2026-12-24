//! The works a document cites, one record each, so one work prints one entry
//! and one number however many libraries it was cited from.

use ibis_core::same_paper::Description;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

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

/// One address a document cites, with the record it cites there.
struct Cited {
    uri: String,
    data: Map<String, Value>,
    /// Whether the record is the library's, read for this request.
    fresh: bool,
    /// What each record kept under the address says.
    facts: Vec<Facts>,
    /// The words the person gave its entry.
    words: Option<String>,
}

#[derive(PartialEq)]
struct Facts {
    description: Description,
    /// Everything it prints, when that is enough to know it by.
    printed: Option<BTreeMap<String, Value>>,
}

#[derive(Default)]
pub(super) struct Works {
    cited: Vec<Cited>,
    by_uri: BTreeMap<String, usize>,
    /// The addresses that citations name beside their own, and which name them.
    beside: BTreeMap<String, BTreeSet<usize>>,
    /// Entries the person worded, by the address they are filed under.
    words: BTreeMap<String, String>,
    /// The work of each `cited`, once they are joined.
    works: Vec<usize>,
    records: Vec<Value>,
}

impl Works {
    /// `words` holds the entries of the bibliography the person worded.
    pub(super) fn new(words: BTreeMap<String, String>) -> Self {
        Self {
            words,
            ..Self::default()
        }
    }

    /// Takes in what `entry` cites under `uri`, its first; `join` turns the
    /// number that comes back into a work.
    pub(super) fn cited(
        &mut self,
        uri: &str,
        entry: &Map<String, Value>,
        fresh: &BTreeMap<String, Value>,
    ) -> Option<usize> {
        let new = fresh.get(uri);
        let known = self.by_uri.get(uri).copied();
        let Some(Value::Object(data)) = new.or_else(|| entry.get("itemData")) else {
            return known.or_else(|| self.beside.get(uri)?.first().copied());
        };
        let facts = Facts {
            description: Description::of(&data.clone().into()),
            printed: printed(data),
        };
        let index = known.unwrap_or(self.cited.len());
        if known.is_none() {
            self.by_uri.insert(uri.to_owned(), index);
            self.cited.push(Cited {
                uri: uri.to_owned(),
                data: data.clone(),
                fresh: new.is_some(),
                facts: vec![facts],
                words: None,
            });
        } else if !self.cited[index].facts.contains(&facts) {
            self.cited[index].facts.push(facts);
        }
        let named = entry.get("uris").and_then(Value::as_array).into_iter().flatten();
        for uri in std::iter::once(uri).chain(named.filter_map(Value::as_str)) {
            self.beside.entry(uri.to_owned()).or_default().insert(index);
            if self.cited[index].words.is_none() {
                self.cited[index].words = self.words.get(uri).cloned();
            }
        }
        Some(index)
    }

    /// Joins what is one work. A library is known by where it is, so the same
    /// file on another computer, a renamed key or a citation Zotero made gives
    /// a work a second address. They are one work when a citation names both
    /// addresses, or when their records leave no doubt, and nothing any of
    /// them says speaks against another. A record that would tie together two
    /// that contradict each other stays alone. The order they are cited in
    /// decides only which record stands for the work.
    pub(super) fn join(&mut self) -> &[usize] {
        let mut near = vec![BTreeSet::new(); self.cited.len()];
        let mut by_title: HashMap<&[String], BTreeSet<usize>> = HashMap::new();
        for (index, cited) in self.cited.iter().enumerate() {
            for facts in &cited.facts {
                by_title.entry(facts.description.title()).or_default().insert(index);
            }
        }
        let named = self.beside.iter().map(|(uri, naming)| {
            let own = self.by_uri.get(uri).copied();
            (naming.iter().copied().chain(own).collect::<BTreeSet<_>>(), true)
        });
        for (group, linked) in named.chain(by_title.into_values().map(|group| (group, false))) {
            let group: Vec<_> = group.into_iter().collect();
            for (at, &one) in group.iter().enumerate() {
                for &other in &group[at + 1..] {
                    let (left, right) = (&self.cited[one], &self.cited[other]);
                    if (linked || left.alike(right)) && !left.contradicts(right) {
                        near[one].insert(other);
                        near[other].insert(one);
                    }
                }
            }
        }
        let clash = |group: &BTreeSet<usize>| {
            group.iter().any(|one| {
                group
                    .iter()
                    .any(|other| one < other && self.cited[*one].contradicts(&self.cited[*other]))
            })
        };
        let torn: BTreeSet<usize> = (0..near.len()).filter(|index| clash(&near[*index])).collect();
        let mut works = vec![usize::MAX; near.len()];
        let mut count = 0;
        for first in 0..near.len() {
            if works[first] != usize::MAX {
                continue;
            }
            let mut group = BTreeSet::from([first]);
            let mut next = vec![first];
            while let Some(index) = next.pop() {
                if !torn.contains(&index) {
                    next.extend(
                        near[index]
                            .iter()
                            .filter(|other| !torn.contains(other) && group.insert(**other)),
                    );
                }
            }
            if clash(&group) {
                group = BTreeSet::from([first]);
            }
            for index in group {
                works[index] = count;
            }
            count += 1;
        }
        let mut stands: Vec<Option<&Cited>> = vec![None; count];
        for (cited, work) in self.cited.iter().zip(&works) {
            if stands[*work].is_none_or(|stood| cited.fresh && !stood.fresh) {
                stands[*work] = Some(cited);
            }
        }
        self.records = stands
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(work, cited)| {
                let mut data = cited.data.clone();
                data.insert("id".into(), Value::String(format!("w{work}")));
                Value::Object(data)
            })
            .collect();
        self.works = works;
        &self.works
    }

    /// The records of the joined works, each with its place as its id.
    pub(super) fn records(&self) -> &[Value] {
        &self.records
    }

    /// Every address of the work cited as `uri`. One that a citation only
    /// names beside its own is its work's unless it is cited itself.
    pub(super) fn uris<'a>(&'a self, uri: &str) -> impl Iterator<Item = &'a String> {
        let work = self.by_uri.get(uri).map(|index| self.works[*index]);
        self.beside
            .iter()
            .filter(move |(uri, naming)| {
                let index = self.by_uri.get(*uri).or_else(|| naming.first());
                index.map(|index| self.works[*index]) == work
            })
            .map(|(uri, _)| uri)
    }

    /// Give every address of a newly cited work the library's record of it,
    /// each under its own name.
    pub(super) fn settle(&self, fresh: &mut BTreeMap<String, Value>) {
        let mut settled = BTreeSet::new();
        for (cited, work) in self.cited.iter().zip(&self.works) {
            if !cited.fresh || !settled.insert(work) {
                continue;
            }
            for uri in self.uris(&cited.uri) {
                if !fresh.contains_key(uri) {
                    let mut data = cited.data.clone();
                    data.insert("id".into(), Value::String(uri.clone()));
                    fresh.insert(uri.clone(), Value::Object(data));
                }
            }
        }
    }
}

impl Cited {
    fn alike(&self, other: &Self) -> bool {
        self.pairs(other).any(|(one, other)| {
            one.description.same(&other.description) || one.printed.is_some() && one.printed == other.printed
        })
    }

    /// Two entries the person worded differently are two works as well.
    fn contradicts(&self, other: &Self) -> bool {
        self.words.is_some() && other.words.is_some() && self.words != other.words
            || self
                .pairs(other)
                .any(|(one, other)| one.description.contradicts(&other.description))
    }

    fn pairs<'a>(&'a self, other: &'a Self) -> impl Iterator<Item = (&'a Facts, &'a Facts)> {
        self.facts
            .iter()
            .flat_map(|one| other.facts.iter().map(move |other| (one, other)))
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
