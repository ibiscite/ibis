//! One key renamed where a plain-text manuscript cites it, kept and undone
//! like a `.bib` change: the earlier bytes go to the library backups first,
//! and the one undo puts them back only while the file is as the change left it.
use super::{Proposals, Target, WriteError, WriteProblem, bib};
use crate::Cancellation;
use ibis_core::contract::Fingerprint;
use std::path::Path;

/// Manuscripts whose citations are plain text Ibis can rewrite in place.
pub(crate) const EXTENSIONS: &[&str] = &["tex", "md", "qmd", "rmd", "typ"];

/// The manuscript at `path`, which must be an absolute plain-text manuscript.
pub(crate) fn target(path: &Path) -> Result<Target, WriteError> {
    let plain = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| EXTENSIONS.iter().any(|known| ext.eq_ignore_ascii_case(known)));
    if !path.is_absolute() || !plain {
        return Err(WriteProblem::Invalid.into());
    }
    let resolved = std::fs::canonicalize(path).map_err(|_| WriteProblem::Unreadable)?;
    Ok(Target {
        library: ibis_sources::library_id(&resolved),
        path: path.to_owned(),
        resolved,
    })
}

fn key_char(c: char) -> bool {
    c.is_alphanumeric() || "_-:./+'".contains(c)
}

/// `line` (counted from 1) with each whole `from` key written as `to`, or
/// `None` when the line does not cite `from`.
pub(crate) fn renamed_line(line: &str, from: &str, to: &str) -> Option<String> {
    if from.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut found = false;
    while let Some(at) = rest.find(from) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + from.len()..].chars().next();
        let whole = before.is_none_or(|c| !key_char(c)) && after.is_none_or(|c| !key_char(c));
        out.push_str(&rest[..at]);
        out.push_str(if whole { to } else { from });
        found |= whole;
        rest = &rest[at + from.len()..];
    }
    out.push_str(rest);
    found.then_some(out)
}

/// The manuscript's text with `from` written as `to` on `line`.
pub(crate) fn renamed(text: &str, line: usize, from: &str, to: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len() + to.len());
    let mut changed = false;
    for (index, piece) in text.split_inclusive('\n').enumerate() {
        if index + 1 == line {
            let (body, end) = piece
                .strip_suffix("\r\n")
                .map(|body| (body, "\r\n"))
                .or_else(|| piece.strip_suffix('\n').map(|body| (body, "\n")))
                .unwrap_or((piece, ""));
            let new = renamed_line(body, from, to)?;
            out.push_str(&new);
            out.push_str(end);
            changed = true;
        } else {
            out.push_str(piece);
        }
    }
    changed.then_some(out)
}

/// Write `from` as `to` on `line` of the manuscript, keeping the earlier
/// bytes for the one undo the returned token names.
pub(crate) fn rename_key(
    store: &Proposals,
    path: &Path,
    line: usize,
    from: &str,
    to: &str,
    original: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let target = target(path)?;
    let _lock = store.lock()?;
    let before = bib::read(path)?;
    if Fingerprint::of_bytes(before.as_bytes()) != *original {
        return Err(WriteProblem::Changed.into());
    }
    let after = renamed(&before, line, from, to).ok_or(WriteProblem::Changed)?;
    bib::replace(store, &target, &before, &after, cancel)
}

/// Put back what the rename `token` names, while the manuscript is as it left it.
pub(crate) fn undo(
    store: &Proposals,
    path: &Path,
    token: &Fingerprint,
    cancel: &Cancellation,
) -> Result<(), WriteError> {
    let target = target(path)?;
    let _lock = store.lock()?;
    let current = bib::read(path)?;
    let backup = store.latest_backup(&target, &current)?.ok_or(WriteProblem::Changed)?;
    let before = bib::read(&backup)?;
    if bib::token(&backup, &before, &current) != *token {
        return Err(WriteProblem::Changed.into());
    }
    bib::replace(store, &target, &current, &before, cancel).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_keys_on_the_named_line_are_renamed() {
        assert_eq!(
            renamed_line(r"see \cite{lantern2025, vale2026}", "lantern2025", "lantern2026").as_deref(),
            Some(r"see \cite{lantern2026, vale2026}")
        );
        assert_eq!(renamed_line("[@lantern2025a]", "lantern2025", "x"), None);
        assert_eq!(
            renamed_line("[@lantern2025]; @lantern2025", "lantern2025", "x").as_deref(),
            Some("[@x]; @x")
        );
        let text = "first [@a]\r\nsecond [@a]\n";
        assert_eq!(
            renamed(text, 2, "a", "b").as_deref(),
            Some("first [@a]\r\nsecond [@b]\n")
        );
        assert_eq!(renamed(text, 3, "a", "b"), None);
    }
}
