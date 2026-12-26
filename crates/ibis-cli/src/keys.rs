//! Explicit, bounded key input and advisory spelling suggestions.
use super::{Failure, human::cli};
use ibis_core::contract::*;
use std::{
    io::{BufRead, Read},
    path::Path,
};

pub(super) fn read(input: &mut impl BufRead) -> Result<Vec<ibis_engine::request::KeyItem>, Failure> {
    let mut bytes = Vec::new();
    input
        .take(ibis_engine::protocol::MAX_REQUEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Failure::new(ErrorCode::BadInput, cli("cli-keys-unreadable", &[])))?;
    if bytes.len() > ibis_engine::protocol::MAX_REQUEST_BYTES {
        return Err(Failure::new(ErrorCode::ResourceLimit, cli("cli-keys-too-large", &[])));
    }
    let text =
        std::str::from_utf8(&bytes).map_err(|_| Failure::new(ErrorCode::BadInput, cli("cli-keys-not-utf8", &[])))?;
    let mut keys = Vec::new();
    for line in text.lines() {
        // Tabs mark columns. Trimming the row could move a page into an empty key column.
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            keys.push(item(line)?);
        }
    }
    if keys.is_empty() {
        return Err(Failure::new(ErrorCode::BadInput, cli("cli-keys-empty", &[])));
    }
    Ok(keys)
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn unrepresentable() -> Failure {
    Failure::new(ErrorCode::BadInput, cli("cli-keys-unrepresentable", &[]))
}

/// A search understands joined abbreviations such as "ch3". Keep what was typed
/// if the key list reads it the same way, otherwise spell out the label.
pub(super) fn place(term: LocatorTerm, value: &str, typed: Option<&str>) -> Result<String, Failure> {
    let same =
        |text: &str| super::commands::cite::locator(text).is_ok_and(|read| read.term == term && read.value == value);
    if let Some(text) = typed.map(words).filter(|text| same(text)) {
        return Ok(text);
    }
    let label = ibis_core::locator::short_label(term);
    let text = words(&format!("{label} {value}"));
    same(&text).then_some(text).ok_or_else(unrepresentable)
}

/// One reference as commands hand it on: its key, then after tabs the place to cite and the words
/// before it, each only when there is one.
pub(super) fn line(key: &str, place: Option<&str>, before: Option<&str>) -> Result<String, Failure> {
    // A key must come back unchanged, never as a comment, a page or another row.
    if key.is_empty() || key.starts_with('#') || key.trim() != key || key.contains(['\t', '\r', '\n']) {
        return Err(unrepresentable());
    }
    Ok(format!(
        "{key}\t{}\t{}",
        place.unwrap_or_default(),
        words(before.unwrap_or_default())
    )
    .trim_end()
    .to_owned())
}

/// What [`line`] wrote. A place Ibis can't read is refused, never left out of the citation.
fn item(line: &str) -> Result<ibis_engine::request::KeyItem, Failure> {
    let mut parts = line.split('\t').map(str::trim);
    let mut item = ibis_engine::request::KeyItem::from(parts.next().unwrap_or_default());
    if item.key.is_empty() {
        return Err(Failure::new(ErrorCode::BadInput, cli("cli-key-empty", &[])));
    }
    let place = parts.next().filter(|place| !place.is_empty());
    let before = parts.next().filter(|before| !before.is_empty());
    let read = place.map(super::commands::cite::locator).transpose();
    let (Ok(locator), None) = (read, parts.next()) else {
        return Err(Failure::new(
            ErrorCode::BadInput,
            cli("cli-keys-line", &[("line", &super::human::field(line))]),
        ));
    };
    item.locator = locator;
    item.prefix = before.map(super::commands::cite::plain).unwrap_or_default();
    Ok(item)
}

pub(super) fn file(path: &Path) -> Result<Vec<ibis_engine::request::KeyItem>, Failure> {
    let path = path.to_owned();
    super::bounded(move || {
        if !std::fs::metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
            return Err(Failure::new(
                ErrorCode::SourceUnavailable,
                cli("cli-key-file-unavailable", &[]),
            ));
        }
        let file = std::fs::File::open(&path)
            .map_err(|_| Failure::new(ErrorCode::SourceUnavailable, cli("cli-key-file-unopened", &[])))?;
        if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
            return Err(Failure::new(ErrorCode::BadInput, cli("cli-key-file-not-regular", &[])));
        }
        read(&mut std::io::BufReader::new(file))
    })
    .unwrap_or_else(|| {
        Err(Failure::new(
            ErrorCode::SourceUnavailable,
            cli("cli-key-file-timeout", &[]),
        ))
    })
}

/// Cap objects, keys and key lengths as well as the edit-distance band. This is
/// advice from the already open snapshot, never a second lookup or selection.
pub(super) fn suggestions(engine: &ibis_engine::Engine, key: &str) -> Vec<String> {
    if key.len() > 512 || key.chars().count() > 128 {
        return vec![];
    }
    let Ok(snapshot) = engine.snapshot() else {
        return vec![];
    };
    let target: Vec<_> = key.chars().collect();
    let max = (target.len() / 4).clamp(1, 3);
    let mut close = Vec::new();
    for item in snapshot.objects().iter().take(10_000) {
        let LibraryObject::Record(record) = &item.object else {
            continue;
        };
        for candidate in record.citation_keys.iter().take(4).map(|key| &key.value) {
            if candidate.len() > 512 || candidate.chars().count() > 128 {
                continue;
            }
            let chars: Vec<_> = candidate.chars().collect();
            if let Some(distance) = distance(&target, &chars, max) {
                close.push((distance, candidate.clone()));
            }
        }
    }
    close.sort();
    close.dedup();
    close.into_iter().take(3).map(|(_, key)| key).collect()
}

fn distance(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut previous: Vec<_> = (0..=b.len()).collect();
    let mut row = vec![max + 1; b.len() + 1];
    for (i, left) in a.iter().enumerate() {
        row.fill(max + 1);
        row[0] = i + 1;
        for j in (i + 1).saturating_sub(max).max(1)..=b.len().min(i + 1 + max) {
            row[j] = (previous[j] + 1)
                .min(row[j - 1] + 1)
                .min(previous[j - 1] + usize::from(*left != b[j - 1]));
        }
        if row.iter().copied().min().unwrap_or(max + 1) > max {
            return None;
        }
        std::mem::swap(&mut previous, &mut row);
    }
    (previous[b.len()] <= max).then_some(previous[b.len()])
}
