//! What a real Zotero answered, recorded in `fixtures/zotero/app.json` by
//! `scripts/dev.sh check real`. Every pretend Zotero asks here first, so a
//! test cannot pass on an address or a method that the app does not have.
#![cfg(test)]
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, sync::OnceLock};

/// One question and its answer. What changes from one run to the next, such as
/// the time, has a fixed value in it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Exchange {
    /// Method and target, `GET /api/users/0/items?limit=1`.
    pub ask: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sent: String,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub answer: Value,
}

pub fn recorded() -> &'static [Exchange] {
    static RECORDED: OnceLock<Vec<Exchange>> = OnceLock::new();
    RECORDED.get_or_init(|| serde_json::from_str(include_str!("../../../../fixtures/zotero/app.json")).unwrap())
}

/// Stop a test whose Ibis asks what the real Zotero was never asked.
/// `ask` is the request's first line, with or without `HTTP/1.1`.
pub fn assert_known(ask: &str) {
    // The recorded Zotero is without Better BibTeX.
    if ask.contains(" /better-bibtex/") {
        return;
    }
    static KNOWN: OnceLock<BTreeSet<String>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let answered = recorded()
            .iter()
            .filter(|one| one.status != 404 || !one.answer.is_null());
        answered.map(|one| shape(&one.ask)).collect()
    });
    let asked = shape(ask);
    assert!(
        known.contains(&asked),
        "Ibis asked Zotero `{asked}`, which no real Zotero has answered yet. Ask it in \
         crates/ibis-engine/src/write/zotero/app.rs and record that with `scripts/dev.sh check real --record`."
    );
}

/// The question without whose and which: `GET /api/LIBRARY/items/KEY?limit`.
fn shape(ask: &str) -> String {
    let mut words = ask.split_whitespace();
    let (method, target) = (words.next().unwrap(), words.next().unwrap());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut parts: Vec<&str> = path.split('/').collect();
    if let Some(at) = parts.iter().position(|part| matches!(*part, "users" | "groups"))
        && at + 1 < parts.len()
    {
        parts.splice(at..at + 2, ["LIBRARY"]);
    }
    for part in &mut parts {
        if part.len() == 8 && part.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) {
            *part = "KEY";
        }
    }
    let mut names: Vec<_> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            // These choose another kind of answer; the others only how much of it.
            Some((name @ ("format" | "itemType"), value)) if path.contains("/items") => format!("{name}={value}"),
            _ => pair.split('=').next().unwrap().to_owned(),
        })
        .collect();
    names.sort();
    format!("{method} {}?{}", parts.join("/"), names.join("&"))
}
