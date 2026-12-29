//! Where a page would go in the citation on screen. The reference is cited once more with a page
//! that marks the place, so every style says itself where it goes, or that it drops it.
use super::PickerEntry;
use crate::{Cancellation, Engine};
use ibis_core::contract::{
    DisplayTree, Language, Locator, LocatorTerm, Snapshot,
    citation::DisplayRun,
    picker::{PickerAddPage, PickerPreviewResult},
};
use std::{ops::Range, sync::Arc};

/// No citation has it, so it can only be the page.
const MARK: &str = "7707077";

/// For the reference being cited now, when its page is still missing.
pub(super) fn find(
    engine: &Engine,
    entries: &[PickerEntry],
    page_at: Option<usize>,
    draft: impl FnOnce(Vec<(&super::PickerRow, &super::PickerDetails)>) -> super::Draft,
    shown: &PickerPreviewResult,
    language: Language,
    lookup: Option<&Arc<Snapshot>>,
) -> Option<PickerAddPage> {
    let at = page_at.unwrap_or_else(|| entries.len().saturating_sub(1));
    let last = entries.get(at)?;
    if last.details.locator.is_some() || last.locator_kind != LocatorTerm::Page {
        return None;
    }
    let mut paged = last.details.clone();
    paged.locator = Some(Locator {
        term: LocatorTerm::Page,
        value: MARK.into(),
    });
    let mut items: Vec<_> = entries.iter().map(|entry| (&entry.row, &entry.details)).collect();
    items[at].1 = &paged;
    let request = crate::citations::draft_request(draft(items)).ok()?;
    let marked = engine
        .prepare_picker_citation(&request, lookup, &Cancellation::default())
        .ok()?
        .into_result();
    let place = place(&shown.text, &marked.text)?;
    let runs = runs(&marked.display, &marked.text);
    let mut after = cut(&runs, place.after);
    after.extend(cut(&runs, place.rest));
    let say = |id| crate::catalogue::say(language, id, &[]);
    Some(PickerAddPage {
        before: cut(&runs, place.before),
        label: say("picker-add-page"),
        after,
        description: say("picker-add-page-description"),
        button: "page".into(),
    })
}

/// Parts of the marked citation, in bytes. What stands between them goes with the page: its "p.".
#[derive(Debug)]
struct Place {
    before: Range<usize>,
    /// What closes the page, such as the bracket of a LaTeX option.
    after: Range<usize>,
    rest: Range<usize>,
}

fn place(plain: &str, marked: &str) -> Option<Place> {
    let mark = marked.find(MARK)?;
    let end = mark + MARK.len();
    if marked[end..].contains(MARK) {
        return None;
    }
    let same = |(a, b): &(char, char)| a == b;
    // Some formats wrap a bare key in brackets only once it has a page.
    let prefix = marked[..mark]
        .strip_prefix('[')
        .filter(|body| body.starts_with(plain))
        .map_or(0, |_| 1);
    let before: usize = prefix
        + plain
            .chars()
            .zip(marked[prefix..mark].chars())
            .take_while(same)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
    let rest: usize = plain[before - prefix..]
        .chars()
        .rev()
        .zip(marked[end..].chars().rev())
        .take_while(same)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let marks = |text: &str| text.find(char::is_alphanumeric).unwrap_or(text.len());
    let rest = marked.len() - rest;
    Some(Place {
        before: 0..before + marks(&marked[before..mark]),
        after: end..end + marks(&marked[end..rest]),
        rest: rest..marked.len(),
    })
}

fn runs(display: &DisplayTree, text: &str) -> Vec<DisplayRun> {
    let runs: Vec<_> = display.nodes.iter().flat_map(|node| node.content.clone()).collect();
    if runs.iter().map(|run| run.text.as_str()).collect::<String>() == text {
        return runs;
    }
    vec![DisplayRun {
        text: text.into(),
        ..DisplayRun::default()
    }]
}

fn cut(runs: &[DisplayRun], part: Range<usize>) -> Vec<DisplayRun> {
    let mut at = 0;
    let mut kept = Vec::new();
    for run in runs {
        let here = at..at + run.text.len();
        at = here.end;
        let (from, to) = (part.start.max(here.start), part.end.min(here.end));
        if from < to {
            kept.push(DisplayRun {
                text: run.text[from - here.start..to - here.start].into(),
                ..run.clone()
            });
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_stands_where_each_style_writes_it() {
        for (plain, marked, expected) in [
            ("(Vale, 2024)", "(Vale, 2024, p. 7707077)", Some("(Vale, 2024, +)")),
            ("Vale (2024)", "Vale (2024, p. 7707077)", Some("Vale (2024, +)")),
            ("(Vale 2024: a)", "(Vale 2024: a, 7707077)", Some("(Vale 2024: a, +)")),
            ("[1]", "[1, S. 7707077]", Some("[1, +]")),
            (
                "Vale, Lanterns (Quay, 2024).",
                "Vale, Lanterns (Quay, 2024), 7707077.",
                Some("Vale, Lanterns (Quay, 2024), +."),
            ),
            (
                "\\autocite{vale}",
                "\\autocite[7707077]{vale}",
                Some("\\autocite[+]{vale}"),
            ),
            ("@vale", "[@vale, p. 7707077]", Some("[@vale, +]")),
            ("[@vale]", "[@vale, p. 7707077]", Some("[@vale, +]")),
            ("（谷，2024）", "（谷，2024，第7707077页）", Some("（谷，2024，+）")),
            (
                "(Marsh 2020; Vale 2024)",
                "(Marsh 2020; Vale 2024, 7707077)",
                Some("(Marsh 2020; Vale 2024, +)"),
            ),
            // A style that drops the page.
            ("Vale 2024", "Vale 2024", None),
        ] {
            let text = place(plain, marked).map(|place| {
                let (before, after, rest) = (&marked[place.before], &marked[place.after], &marked[place.rest]);
                format!("{before}+{after}{rest}")
            });
            assert_eq!(text.as_deref(), expected, "{marked}");
        }
    }
}
