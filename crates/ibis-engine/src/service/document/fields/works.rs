//! The works a document cites, one record each, so one work prints one entry
//! and one number however many libraries it was cited from.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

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

#[derive(Default)]
pub(super) struct Works {
    records: Vec<Value>,
    by_uri: BTreeMap<String, usize>,
    by_sign: BTreeMap<String, usize>,
    /// The library's record of a work cited in this request.
    fresh: BTreeMap<usize, Value>,
}

impl Works {
    /// The records, each with its place as its id.
    pub(super) fn records(&self) -> &[Value] {
        &self.records
    }

    /// The work `entry` cites under `uri`, its first. A library is known by
    /// where it is, so the same file on another computer, a renamed key or a
    /// citation Zotero made gives a work a second URI. It stays one work when
    /// a citation names both, or when its records leave no doubt.
    pub(super) fn cited(
        &mut self,
        uri: &str,
        entry: &Map<String, Value>,
        fresh: &BTreeMap<String, Value>,
    ) -> Option<usize> {
        let new = fresh.get(uri);
        let Some(Value::Object(data)) = new.or_else(|| entry.get("itemData")) else {
            return self.by_uri.get(uri).copied();
        };
        let uris = || {
            let named = entry.get("uris").and_then(Value::as_array).into_iter().flatten();
            std::iter::once(uri).chain(named.filter_map(Value::as_str))
        };
        let signs = signs(data);
        let known = uris()
            .find_map(|uri| self.by_uri.get(uri))
            .or_else(|| signs.iter().find_map(|sign| self.by_sign.get(sign)))
            .copied();
        let work = known.unwrap_or(self.records.len());
        if known.is_none() || new.is_some() {
            let mut data = data.clone();
            data.insert("id".into(), Value::String(format!("w{work}")));
            let data = Value::Object(data);
            if known.is_some() {
                self.records[work] = data;
            } else {
                self.records.push(data);
            }
        }
        if let Some(new) = new {
            self.fresh.insert(work, new.clone());
        }
        for uri in uris() {
            self.by_uri.entry(uri.to_owned()).or_insert(work);
        }
        for sign in signs {
            self.by_sign.entry(sign).or_insert(work);
        }
        Some(work)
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

/// What two records of one work are sure to share: everything they print, or
/// a DOI under one title. Fewer facts than that are never enough.
fn signs(data: &Map<String, Value>) -> Vec<String> {
    let printed: BTreeMap<_, _> = data
        .iter()
        .filter(|(field, _)| !UNPRINTED.contains(&field.as_str()))
        .collect();
    let mut signs = Vec::new();
    let Some(title) = data.get("title").and_then(Value::as_str) else {
        return signs;
    };
    signs.extend(serde_json::to_string(&printed));
    let words: String = title
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if let Some(doi) = ibis_core::identifier::csl_doi(&data.clone().into())
        && !words.is_empty()
    {
        signs.push(format!("{}\n{words}", doi.to_lowercase()));
    }
    signs
}
