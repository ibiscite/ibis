//! One key renamed where a manuscript cites it, or one citation
//! written where a `[cite: …]` mark stands.
use super::store::Locked;
use super::{Proposals, Target, WriteError, WriteProblem, bib, change};
use crate::Cancellation;
use crate::chosen::Chosen;
use crate::logbook::{self, text};
use ibis_core::contract::{Fingerprint, MAX_TEXT_BYTES, Place, TextKind};
use ibis_core::syntax::manuscript;
use ibis_sources::document::without_bom;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;

/// The manuscript at `path`, which must be an absolute plain-text manuscript.
pub(crate) fn target(path: &Path) -> Result<Target, WriteError> {
    if !path.is_absolute() || TextKind::of(path).is_none() {
        return Err(WriteProblem::Invalid.into());
    }
    Target::standing(Chosen::saved(path))
}

pub(crate) struct Keys {
    kind: TextKind,
    read: manuscript::Keys,
    lines: BTreeMap<usize, Line>,
}

struct Line {
    body: Range<usize>,
    keys: Vec<usize>,
}

pub(crate) fn keys(path: &Path, text: &str, cancel: &Cancellation) -> Option<Keys> {
    let kind = TextKind::of(path)?;
    let text = without_bom(text);
    let read = manuscript::keys(kind, text, &|| cancel.is_cancelled())?;
    let mut lines = BTreeMap::new();
    let mut start = 0;
    let mut number = 1;
    let mut cursor = 0;
    for (index, key) in read.cited.iter().enumerate() {
        let Some(range) = &key.range else { continue };
        for (offset, _) in text[cursor..range.start].match_indices('\n') {
            number += 1;
            start = cursor + offset + 1;
        }
        cursor = range.start;
        let line = lines.entry(number).or_insert_with(|| {
            let body = text[start..].split_once('\n').map_or(&text[start..], |(body, _)| body);
            Line {
                body: start..start + body.trim_end_matches('\r').len(),
                keys: Vec::new(),
            }
        });
        line.keys.push(index);
    }
    Some(Keys { kind, read, lines })
}

impl Keys {
    /// The lines that cite a key, in order and counted from 1.
    pub(super) fn lines(&self) -> impl Iterator<Item = usize> {
        self.lines.keys().copied()
    }

    /// The line to change for `key` in a citation that starts on `line`: this one,
    /// or the later one a longer citation puts the key on.
    pub(crate) fn line_of(&self, line: usize, key: &str) -> usize {
        let cites = |row: &Line| {
            row.keys.iter().any(|&index| {
                let cited = &self.read.cited[index];
                cited.value == key && cited.citation_line == line
            })
        };
        self.lines
            .range(line..)
            .find_map(|(&number, row)| cites(row).then_some(number))
            .unwrap_or(line)
    }

    /// Each line that cites something, counted from 1, with the keys it cites.
    pub(super) fn cited(&self) -> BTreeMap<usize, Vec<&str>> {
        let keys = |line: &Line| {
            line.keys
                .iter()
                .map(|&key| self.read.cited[key].value.as_str())
                .collect()
        };
        self.lines.iter().map(|(number, line)| (*number, keys(line))).collect()
    }

    /// The keys `change` replaces, one for each citation.
    pub(super) fn replaced<'a>(&'a self, change: &'a Renamed) -> impl Iterator<Item = (usize, &'a str)> {
        change
            .changed
            .iter()
            .map(|&index| (index, self.read.cited[index].value.as_str()))
    }

    /// Whether `after` cites what the manuscript cited, in the same order, with
    /// each key as `to` names it. A key legal in BibTeX may not fit a marker.
    pub(super) fn cited_as<'a>(
        &'a self,
        after: &str,
        to: impl Fn(usize, &'a str) -> &'a str,
        cancel: &Cancellation,
    ) -> bool {
        let expected = self
            .read
            .cited
            .iter()
            .enumerate()
            .map(|(index, key)| to(index, &key.value));
        after.len() <= MAX_TEXT_BYTES
            && manuscript::keys(self.kind, without_bom(after), &|| cancel.is_cancelled())
                .is_some_and(|read| read.cited.iter().map(|key| key.value.as_str()).eq(expected))
    }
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
    changed: Vec<usize>,
}

/// `line` of `original` (counted from 1) with the key `to` gives for each key it
/// cites. One pass over the original: a replacement is never itself a candidate.
/// `None` when nothing on the line changes, or a new key cannot be written there.
pub(crate) fn renamed<'a>(
    original: &str,
    keys: &Keys,
    line: usize,
    to: impl Fn(&str) -> Option<&'a str>,
) -> Option<Renamed> {
    let text = without_bom(original);
    let bom = original.len() - text.len();
    let row = keys.lines.get(&line)?;
    let line = &row.body;
    let start = line.start;
    let mut after = String::new();
    let mut done = start;
    let mut first = None;
    let mut changed = Vec::new();
    for &index in &row.keys {
        let key = &keys.read.cited[index];
        let Some(to) = to(&key.value) else { continue };
        if text.get(key.range.clone()?)? != key.value {
            continue;
        }
        let (range, written) = manuscript::replacement(keys.kind, text, &keys.read, key, to)?;
        if range.start < done || range.end > line.end {
            return None;
        }
        changed.push(index);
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
    Some(Renamed {
        line: bom + start..bom + line.end,
        after,
        at,
        replaced,
        written,
        changed,
    })
}

/// Write `from` as `to` on `line` of the manuscript.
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
    let store = store.lock()?;
    let before = bib::read(path)?;
    if Fingerprint::of_bytes(before.as_bytes()) != *original {
        return Err(WriteProblem::Changed.into());
    }
    let keys = keys(path, &before, cancel).ok_or(WriteProblem::Changed)?;
    let change = renamed(&before, &keys, keys.line_of(line, from), |key| {
        (key == from).then_some(to)
    })
    .ok_or(WriteProblem::Changed)?;
    let mut after = before.clone();
    after.replace_range(change.line, &change.after);
    let places: Vec<_> = change.changed.into_iter().map(|i| (i, to)).collect();
    let step = text::step(&target.resolved, &before, &after, text::Change::Keys(&places))?;
    make(&store, &target, "rename-key", to, step, cancel)
}

/// The mark at `place` of `text`, with its line and what the line becomes.
pub(crate) struct Filled {
    /// The mark in the original, after any byte order mark it starts with.
    range: Range<usize>,
    /// The line in the original, and the mark on it.
    pub line: Range<usize>,
    pub at: usize,
    pub after: String,
}

/// `citation` in place of the mark at `place` that says `words`.
pub(crate) fn filled(original: &str, place: Place, words: &str, citation: &str) -> Option<Filled> {
    let text = without_bom(original);
    let bom = original.len() - text.len();
    let (range, found) = manuscript::left_mark_at(text, place)?;
    if found != words || text.len() - range.len() + citation.len() > MAX_TEXT_BYTES {
        return None;
    }
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = text[range.end..].find('\n').map_or(text.len(), |at| range.end + at);
    Some(Filled {
        at: range.start - start,
        after: format!("{}{citation}{}", &text[start..range.start], &text[range.end..end]),
        line: bom + start..bom + end,
        range: bom + range.start..bom + range.end,
    })
}

/// A citation of `keys` to write where a mark stands.
pub(crate) struct Fill<'a> {
    pub place: Place,
    pub words: &'a str,
    pub citation: &'a str,
    pub keys: &'a [String],
}

/// Write a citation where its mark stands.
pub(crate) fn fill(
    store: &Proposals,
    path: &Path,
    fill: &Fill<'_>,
    original: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let target = target(path)?;
    let store = store.lock()?;
    let before = bib::read(path)?;
    if Fingerprint::of_bytes(before.as_bytes()) != *original {
        return Err(WriteProblem::Changed.into());
    }
    let change = filled(&before, fill.place, fill.words, fill.citation).ok_or(WriteProblem::Changed)?;
    let mut after = before.clone();
    after.replace_range(change.range.clone(), fill.citation);
    let mark = text::Change::Mark(change.range, fill.keys);
    let step = text::step(&target.resolved, &before, &after, mark)?;
    make(&store, &target, "fill-mark", &fill.keys.join(", "), step, cancel)
}

fn make(
    store: &Locked,
    target: &Target,
    action: &str,
    key: &str,
    step: logbook::Step,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    change::may_write(store, &target.resolved)?;
    let name = target.path.file_name().unwrap_or_default().to_string_lossy();
    let title = crate::catalogue::say(
        crate::catalogue::language(),
        "home-fix-renamed",
        &[("document", &name), ("key", key)],
    );
    let change = logbook::Change::by_person(action, title, vec![step])?;
    let check = || {
        super::cancelled(cancel)?;
        if std::fs::canonicalize(&target.path).ok().as_ref() != Some(&target.resolved) {
            return Err(WriteProblem::LinkMoved.into());
        }
        Ok(())
    };
    Ok(store.logbook().make(store, change, &check)?.change)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(name: &str, text: &str, line: usize, to: &str) -> Option<String> {
        let cancel = Cancellation::default();
        let keys = keys(Path::new(name), text, &cancel)?;
        let change = renamed(text, &keys, line, |key| (key == "lantern2025").then_some(to))?;
        let mut after = text.to_owned();
        after.replace_range(change.line, &change.after);
        let checked = manuscript::keys(keys.kind, &after, &|| false)?;
        for index in change.changed {
            assert_eq!(checked.cited[index].value, to);
        }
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
        assert_eq!(
            change("a.typ", "@lantern2025[p. 5]", 1, "o'brien2020").as_deref(),
            Some(r#"#cite(label("o'brien2020"), supplement: [p. 5])"#)
        );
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

    #[test]
    fn manuscript_guard_converts_only_plain_supplements() {
        for body in [
            "p. 2 /* ] */",
            "p. 2 #here()",
            "see [p. 2]",
            "a\nb",
            "$x$",
            "*p.*",
            "a/b",
            r"\]",
            "'x'",
            "\"x\"",
            "`x`",
        ] {
            let text = format!("@lantern2025[{body}]");
            assert!(change("a.typ", &text, 1, "o'brien").is_none(), "{body}");
        }
    }

    #[test]
    fn manuscript_guard_rejects_nested_key_changes() {
        assert!(change("a.typ", "@lantern2025[see @lantern2025]", 1, "o'brien").is_none());
    }

    #[test]
    fn manuscript_guard_distinguishes_footnotes_from_wiki_links() {
        let text = "Text^[[@lantern2025; @b]] note^[[@lantern2025]] [[@lantern2025]]";
        assert_eq!(
            change("a.md", text, 1, "Müller").as_deref(),
            Some("Text^[[@{Müller}; @b]] note^[[@{Müller}]] [[@Müller]]")
        );
    }

    #[test]
    fn reread_wiki_links_keep_the_literal_target() {
        for key in ["Müller", "o'brien"] {
            assert_eq!(change("a.md", "[[@lantern2025]]", 1, key), Some(format!("[[@{key}]]")));
        }
        for key in ["one]", "a|b", "a#b", "a^b"] {
            assert!(change("a.md", "[[@lantern2025]]", 1, key).is_none());
        }
    }

    #[test]
    fn reread_preview_uses_only_cached_keys() {
        let text = "[@lam]\n".repeat(5000);
        let cancel = Cancellation::default();
        let keys = keys(Path::new("paper.md"), &text, &cancel).unwrap();
        assert_eq!(keys.lines[&5000].keys, [4999]);
        let preview = renamed(&text, &keys, 5000, |key| (key == "lam").then_some("lamp")).unwrap();
        assert_eq!(preview.after, "[@lamp]");
    }

    #[test]
    fn reread_typst_labels_keep_the_supplement() {
        for key in ["vale:2024", "vale.2024"] {
            assert_eq!(
                change("a.typ", "@lantern2025[p. 5]", 1, key),
                Some(format!("@{key}[p. 5]"))
            );
        }
    }
}
