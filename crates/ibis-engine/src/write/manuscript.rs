//! One key renamed where a plain-text manuscript cites it, kept and undone
//! like a `.bib` change: the earlier bytes go to the library backups first,
//! and the one undo puts them back only while the file is as the change left it.
use super::{Proposals, Target, WriteError, WriteProblem, bib};
use crate::Cancellation;
use crate::chosen::Chosen;
use ibis_core::contract::{Fingerprint, TextKind};
use std::ops::Range;
use std::path::Path;

/// The manuscript at `path`, which must be an absolute plain-text manuscript.
pub(crate) fn target(path: &Path) -> Result<Target, WriteError> {
    if !path.is_absolute() || TextKind::of(path).is_none() {
        return Err(WriteProblem::Invalid.into());
    }
    Target::standing(Chosen::saved(path))
}

/// Where a manuscript's text cites each key, read as the check that found the
/// key reads it: never its words, comments or code.
pub(crate) fn keys(path: &Path, text: &str, cancel: &Cancellation) -> Vec<Range<usize>> {
    TextKind::of(path).map_or_else(Vec::new, |kind| {
        ibis_core::syntax::manuscript::keys(kind, text, &|| cancel.is_cancelled())
    })
}

/// One line with a key changed where it is cited.
pub(crate) struct Renamed {
    /// The line in the text, without its line break.
    pub line: Range<usize>,
    pub after: String,
    /// Where on the line the first change is.
    pub at: usize,
}

/// `line` of `text` (counted from 1) with `to` for each `from` it cites, whose
/// `keys` stand there. `None` when the line does not cite `from`.
pub(crate) fn renamed(text: &str, keys: &[Range<usize>], line: usize, from: &str, to: &str) -> Option<Renamed> {
    renamed_lines(text, keys, |number, key| (number == line && key == from).then_some(to))
        .into_iter()
        .next()
        .map(|(_, change)| change)
}

/// One pass over the original ranges. A replacement is never itself a candidate.
pub(super) fn renamed_lines<'a>(
    text: &str,
    keys: &[Range<usize>],
    mut replace: impl FnMut(usize, &str) -> Option<&'a str>,
) -> Vec<(usize, Renamed)> {
    let mut changes = Vec::new();
    let mut keys = keys.iter().peekable();
    let mut start = 0;
    for (i, body) in text.split_inclusive('\n').enumerate() {
        let end = start + body.len();
        let line = start..start + body.trim_end_matches(['\r', '\n']).len();
        let mut after = String::new();
        let mut at = None;
        let mut done = start;
        while let Some(key) = keys.next_if(|key| key.start < end) {
            if key.start >= done
                && key.end <= line.end
                && let Some(to) = replace(i + 1, &text[key.clone()])
            {
                at.get_or_insert(key.start - start);
                after.push_str(&text[done..key.start]);
                after.push_str(to);
                done = key.end;
            }
        }
        if let Some(at) = at {
            after.push_str(&text[done..line.end]);
            changes.push((i + 1, Renamed { line, after, at }));
        }
        start = end;
    }
    changes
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
    let change = renamed(&before, &keys(path, &before, cancel), line, from, to).ok_or(WriteProblem::Changed)?;
    let mut after = before.clone();
    after.replace_range(change.line, &change.after);
    bib::replace(store, &target, &before, &after, cancel)
}

/// Put back what the rename `token` names, while the manuscript is as it left it.
pub(crate) fn undo(
    store: &Proposals,
    path: &Path,
    token: &Fingerprint,
    cancel: &Cancellation,
) -> Result<(), WriteError> {
    undo_and_stamp(store, path, token, cancel).map(|_| ())
}

pub(crate) fn undo_and_stamp(
    store: &Proposals,
    path: &Path,
    token: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let target = target(path)?;
    let _lock = store.lock()?;
    let current = bib::read(path)?;
    let (backup, before, ()) = store.replaced_by(&target, |backup, before| {
        (bib::token(backup, before, &current) == *token).then_some(())
    })?;
    bib::put_back(store, &target, &current, &backup, &before, cancel, &|| Ok(()))?;
    Ok(Fingerprint::of_bytes(before.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(name: &str, text: &str, line: usize, to: &str) -> Option<String> {
        let keys = keys(Path::new(name), text, &Cancellation::default());
        let change = renamed(text, &keys, line, "lantern2025", to)?;
        assert!(change.after[change.at..].starts_with(to));
        let mut after = text.to_owned();
        after.replace_range(change.line, &change.after);
        Some(after)
    }

    #[test]
    fn only_the_cited_key_on_the_named_line_is_renamed() {
        // In Markdown a paragraph is one line, words and citations alike.
        let text = "The lantern2025 file, [see lantern2025 in @lantern2025; @{lantern2025}] `@lantern2025`.\r\n[@lantern2025]\n";
        assert_eq!(
            change("a.md", text, 1, "x").as_deref(),
            Some("The lantern2025 file, [see lantern2025 in @x; @{x}] `@lantern2025`.\r\n[@lantern2025]\n")
        );
        assert_eq!(change("a.md", text, 3, "x"), None);
        assert_eq!(change("a.md", "The lantern2025 file [@lantern2025a].", 1, "x"), None);
        assert_eq!(
            change(
                "a.tex",
                r"\label{lantern2025} \cite{lantern2025, vale2026} % lantern2025",
                1,
                "lantern2026"
            )
            .as_deref(),
            Some(r"\label{lantern2025} \cite{lantern2026, vale2026} % lantern2025")
        );
        assert_eq!(
            change("a.typ", "lantern2025 @lantern2025 #cite(<lantern2025>)", 1, "x").as_deref(),
            Some("lantern2025 @x #cite(<x>)")
        );
    }
}
