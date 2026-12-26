//! One key renamed where a plain-text manuscript cites it, kept and undone
//! like a `.bib` change: the earlier bytes go to the library backups first,
//! and the one undo puts them back only while the file is as the change left it.
use super::{Proposals, Target, WriteError, WriteProblem, bib};
use crate::Cancellation;
use crate::chosen::Chosen;
use ibis_core::contract::{Fingerprint, MAX_TEXT_BYTES, TextKind};
use ibis_core::syntax::manuscript;
use ibis_sources::document::without_bom;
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

pub(crate) struct Keys {
    kind: TextKind,
    cited: Vec<manuscript::Key>,
}

pub(crate) fn keys(path: &Path, text: &str, cancel: &Cancellation) -> Option<Keys> {
    let kind = TextKind::of(path)?;
    let cited = manuscript::keys(kind, without_bom(text), &|| cancel.is_cancelled())?;
    Some(Keys { kind, cited })
}

/// One line with a key changed where it is cited.
pub(crate) struct Renamed {
    /// The line in the text, without its line break.
    pub line: Range<usize>,
    pub after: String,
    /// Where on the line the first change is.
    pub at: usize,
    pub replaced: usize,
    pub written: usize,
}

/// `line` of `text` (counted from 1) with `to` for each `from` it cites, whose
/// `keys` stand there. `None` when the line does not cite `from`.
pub(crate) fn renamed(
    original: &str,
    keys: &Keys,
    line: usize,
    from: &str,
    to: &str,
    cancel: &Cancellation,
) -> Option<Renamed> {
    let text = without_bom(original);
    let bom = original.len() - text.len();
    let mut lines = text.split_inclusive('\n');
    let start: usize = lines.by_ref().take(line.checked_sub(1)?).map(str::len).sum();
    let body = lines.next()?;
    let body = body.strip_suffix('\n').unwrap_or(body);
    let line = start..start + body.strip_suffix('\r').unwrap_or(body).len();
    let changed = |key: &manuscript::Key| {
        key.value == from
            && key
                .range
                .as_ref()
                .is_some_and(|range| line.start <= range.start && range.end <= line.end && &text[range.clone()] == from)
    };
    let mut after = String::new();
    let mut done = start;
    let mut first = None;
    for key in keys.cited.iter().filter(|key| changed(key)) {
        let (range, written) = manuscript::replacement(keys.kind, text, key.range.clone()?, to)?;
        first.get_or_insert((range.start - start, range.len(), written.len()));
        after.push_str(&text[done..range.start]);
        if after.len() + written.len() > MAX_TEXT_BYTES {
            return None;
        }
        after.push_str(&written);
        done = range.end;
    }
    let (at, replaced, written) = first?;
    after.push_str(&text[done..line.end]);

    if text.len() - line.len() + after.len() > MAX_TEXT_BYTES {
        return None;
    }
    // A label elsewhere in the manuscript can change what this line cites.
    let mut draft = text.to_owned();
    draft.replace_range(line.clone(), &after);
    let read = manuscript::keys(keys.kind, &draft, &|| cancel.is_cancelled())?;
    let expected = keys.cited.iter().map(|key| if changed(key) { to } else { &key.value });
    read.iter()
        .map(|key| key.value.as_str())
        .eq(expected)
        .then_some(Renamed {
            line: bom + start..bom + line.end,
            after,
            at,
            replaced,
            written,
        })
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
    let keys = keys(path, &before, cancel).ok_or(WriteProblem::Changed)?;
    let change = renamed(&before, &keys, line, from, to, cancel).ok_or(WriteProblem::Changed)?;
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
    let (backup, before, ()) = store.replaced_by(&target, |backup, before| {
        (bib::token(backup, before, &current) == *token).then_some(())
    })?;
    bib::put_back(store, &target, &current, &backup, &before, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(name: &str, text: &str, line: usize, to: &str) -> Option<String> {
        let cancel = Cancellation::default();
        let keys = keys(Path::new(name), text, &cancel)?;
        let change = renamed(text, &keys, line, "lantern2025", to, &cancel)?;
        let mut after = text.to_owned();
        after.replace_range(change.line, &change.after);
        Some(after)
    }

    #[test]
    fn manuscript_check_writes_keys_in_the_manuscript_syntax() {
        assert_eq!(
            change("a.md", "[@lantern2025; @{lantern2025}; @other]", 1, "o'brien2020").as_deref(),
            Some("[@{o'brien2020}; @{o'brien2020}; @other]")
        );
        assert_eq!(
            change("a.typ", "@lantern2025 #cite(<lantern2025>)", 1, "o'brien2020").as_deref(),
            Some(r#"#cite(label("o'brien2020")) #cite(label("o'brien2020"))"#)
        );
        assert_eq!(
            change("a.typ", r#"@lantern2025 #cite(label("a\\b"))"#, 1, "é\"x").as_deref(),
            Some(r#"#cite(label("é\"x")) #cite(label("a\\b"))"#)
        );
        assert!(change("a.typ", "@lantern2025[p. 5]", 1, "o'brien2020").is_none());
        assert!(change("a.qmd", "[@lantern2025; @other]", 1, "fig-new").is_none());
        assert!(change("a.tex", r"\cite{lantern2025,other}", 1, "a%b").is_none());
        assert!(change("a.typ", "@lantern2025\n= Heading <new>", 1, "new").is_none());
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
