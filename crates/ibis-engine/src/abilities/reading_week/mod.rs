//! The PDF highlights and underlines of the last seven days, newest first.
use super::{Ability, Answer, Known, Online, Reads, Run};
use crate::health::Checked;
use crate::service::reading::Marked;
use ibis_core::contract::ability::{ShownFact, ShownRow, ShownRows};
use ibis_core::contract::{EngineError, ItemRef, utc_minute};
use ibis_core::search::PageWords;
use ibis_sources::zotero_local::{AnnotationKind, open::annotation_uri};
use std::cmp::Reverse;
use std::collections::BTreeMap;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "reading-week",
    docs: "Show up to 100 PDF highlights and underlines added in the last seven days across local Zotero libraries, with comments and links back to each mark.",
    help: include_str!("help.md"),
    after_help: Some("Examples:\n  ibis reading-week --zotero"),
    reads: Reads::LocalZotero,
    takes: &[],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: None,
    run: Run::Plan(|known| Ok(week(known, jiff::Timestamp::now().as_second())?.map(Answer::Rows))),
};

const WEEK: i64 = 7 * 24 * 60 * 60;
const MOST: usize = 100;

fn week(known: &Known, now: i64) -> Result<Checked<ShownRows>, EngineError> {
    let mut newest = Newest::default();
    let source_health = known.pdf_marks(|marked| newest.add(now, &marked))?;
    let rows = newest
        .rows
        .into_iter()
        .map(|((_, item, _), mark)| {
            let mut heading = vec![mark.title];
            heading.extend(
                mark.page
                    .as_deref()
                    .map(|page| known.word_with("word-pane-printed-page", &[("page", page)])),
            );
            heading.extend(known.library_name(&item.library));
            heading.push(mark.added.clone());
            let facts = [
                ("kind", Some(mark.kind.to_owned())),
                ("added", Some(mark.added)),
                ("page", mark.page),
            ];
            ShownRow {
                heading: heading.join(" · "),
                text: mark.text,
                note: mark.note,
                opens: Some(mark.opens),
                item: Some(item),
                facts: facts
                    .into_iter()
                    .filter_map(|(name, value)| {
                        Some(ShownFact {
                            name: name.to_owned(),
                            value: value?,
                        })
                    })
                    .collect(),
            }
        })
        .collect();
    Ok(Checked {
        value: ShownRows {
            title: known.word("reading-week-title"),
            empty: known.word("reading-week-empty"),
            notice: newest.left_out.then(|| known.word("reading-week-limited")),
            only_notes: Some(known.word("reading-week-filter")),
            rows,
        },
        source_health,
    })
}

struct Mark {
    title: String,
    text: String,
    note: Option<String>,
    opens: String,
    page: Option<String>,
    added: String,
    kind: &'static str,
}

/// The newest marks so far. Ties are ordered by paper and annotation.
#[derive(Default)]
struct Newest {
    rows: BTreeMap<(Reverse<i64>, ItemRef, String), Mark>,
    left_out: bool,
}

impl Newest {
    fn add(&mut self, now: i64, marked: &Marked) {
        let mark = marked.mark;
        let Some(added) = mark.added.filter(|time| (now - WEEK..=now).contains(time)) else {
            return;
        };
        let Some(opens) = annotation_uri(marked.library, &mark.attachment, &mark.key) else {
            return;
        };
        let kind = match mark.kind {
            AnnotationKind::Highlight => "highlight",
            AnnotationKind::Underline => "underline",
            AnnotationKind::Note | AnnotationKind::Text => return,
        };
        let key = (Reverse(added), marked.item.clone(), mark.key.clone());
        let full = self.rows.len() == MOST && self.rows.last_key_value().is_some_and(|(last, _)| &key > last);
        if !mark.whole || full {
            self.left_out = true;
            return;
        }
        let text = PageWords::new(&mark.text).text;
        let note = Some(mark.comment.trim())
            .filter(|note| !note.is_empty())
            .map(str::to_owned);
        if text.is_empty() && note.is_none() {
            return;
        }
        let title = marked
            .title
            .as_deref()
            .map(|title| ibis_core::summary::capped(title, 300));
        let page = mark
            .page_label
            .clone()
            .filter(|page| !page.chars().any(char::is_control));
        self.rows.insert(
            key,
            Mark {
                title: title
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| marked.item.key.clone()),
                text,
                note,
                opens,
                page,
                added: utc_minute(added.unsigned_abs() * 1000),
                kind,
            },
        );
        if self.rows.len() > MOST {
            self.rows.pop_last();
            self.left_out = true;
        }
    }
}

#[cfg(test)]
mod tests;
