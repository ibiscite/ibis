//! One key renamed where a plain-text manuscript cites it, kept and undone
//! like a `.bib` change: the earlier bytes go to the library backups first,
//! and the one undo puts them back only while the file is as the change left it.
use super::{Proposals, Target, WriteError, WriteProblem, bib};
use crate::Cancellation;
use crate::chosen::Chosen;
use ibis_core::contract::{Fingerprint, TextKind};
use std::ops::Range;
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
    let mut lines = text.split_inclusive('\n');
    let start: usize = lines.by_ref().take(line.checked_sub(1)?).map(str::len).sum();
    let body = lines.next()?;
    let body = body.strip_suffix('\n').unwrap_or(body);
    let line = start..start + body.strip_suffix('\r').unwrap_or(body).len();
    let mut cited = keys
        .iter()
        .filter(|key| line.start <= key.start && key.end <= line.end && &text[(*key).clone()] == from)
        .peekable();
    let at = cited.peek()?.start - line.start;
    let mut after = String::with_capacity(line.len() + to.len());
    let mut done = line.start;
    for key in cited {
        after.push_str(&text[done..key.start]);
        after.push_str(to);
        done = key.end;
    }
    after.push_str(&text[done..line.end]);
    Some(Renamed { line, after, at })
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
