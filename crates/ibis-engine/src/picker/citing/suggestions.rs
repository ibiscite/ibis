//! A suggestion is a local match. Only its own button can put it on the shelf.
use super::known::{Fact, Hint};
use super::*;
use crate::{Cancellation, Engine};
use ibis_core::contract::picker::PickerRow;
use ibis_core::identifier;
use std::collections::HashSet;

pub(super) fn zotero(engine: &Engine, titles: &[String], language: Language, cancel: &Cancellation) -> Option<Hint> {
    let (reading, port) = engine.zotero_reading().ok()?;
    let snapshot = engine.snapshot().ok()?;
    let selected = reading
        .selected_items(port, std::time::Duration::from_secs(1))
        .or_else(|| {
            // Without Better BibTeX use only unambiguous, exact titles from the Zotero window.
            if titles.is_empty() {
                return None;
            }
            let plain = |s: &str| {
                s.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .trim_end_matches('.')
                    .to_lowercase()
            };
            let wanted: Vec<_> = titles.iter().map(|s| plain(s)).collect();
            let mut found = vec![vec![]; wanted.len()];
            for object in snapshot.objects() {
                cancel.check().ok()?;
                if let Some(record) = object.object.as_record()
                    && reading.reads(&record.id.library)
                    && let Some(title) = record.csl.get("title").and_then(serde_json::Value::as_str)
                {
                    let title = plain(title);
                    for (index, name) in wanted.iter().enumerate() {
                        if !name.is_empty() && *name == title {
                            found[index].push(record.id.clone());
                        }
                    }
                }
            }
            Some(
                found
                    .into_iter()
                    .filter_map(|mut ids| (ids.len() == 1).then(|| ids.remove(0)))
                    .collect(),
            )
        })?;
    cancel.check().ok()?;
    let mut seen = HashSet::new();
    let rows: Vec<_> = selected
        .into_iter()
        .filter(|id| seen.insert(id.clone()))
        .filter_map(|id| crate::picker::row(snapshot.get(&id)?, language, Default::default()))
        .collect();
    (!rows.is_empty()).then(|| Hint::Selection(Arc::new(rows)))
}

pub(super) fn clipboard(engine: &Engine, text: &str, language: Language, cancel: &Cancellation) -> Option<Hint> {
    let miss = || Hint::Message(crate::catalogue::say(language, "picker-no-matches", &[]));
    if text.len() > 4096 {
        return Some(miss());
    }
    let mut query = text.trim().trim_start_matches('@');
    if query.to_ascii_lowercase().ends_with(".pdf") && identifier::parse_query(query).is_none() {
        query = query.rsplit(['/', '\\']).next()?;
        query = &query[..query.len() - 4];
    }
    let id = identifier::parse_lookup(query).or_else(|| identifier::parse_query(query));
    if query.is_empty() {
        return Some(miss());
    }
    let snapshot = engine.snapshot().ok()?;
    let mut found = None;
    for object in snapshot.objects() {
        cancel.check().ok()?;
        let Some(record) = object.object.as_record() else {
            continue;
        };
        if record.answers_to(query)
            || record
                .csl
                .get("title")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|title| title.trim().eq_ignore_ascii_case(query))
            || id.as_ref().is_some_and(|id| identifier::of_record(record).contains(id))
        {
            if found.is_some() {
                return Some(miss());
            }
            found = Some(object);
        }
    }
    Some(if let Some(object) = found {
        let row = crate::picker::row(object, language, Default::default())?;
        Hint::Selection(Arc::new(vec![row]))
    } else if let Some(link) = identifier_link(text) {
        Hint::Identifier(link)
    } else {
        miss()
    })
}

fn identifier_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > 512 || text.chars().any(|c| c.is_control() || ibis_core::model::is_hidden(c)) {
        return None;
    }
    crate::online::may_leave(text).ok()?;
    let link = identifier::open_link(text).or_else(|| crate::online::legal::case_link(text))?;
    crate::online::public_link(&link)
}

impl Session {
    pub(in crate::picker) fn offer_selection(&mut self, titles: Vec<String>) {
        if (self.zotero || self.known.library.is_none())
            && self.person.field.number() == 0
            && self.reviews_output()
            && (self.fact.is_none() || matches!(&self.fact, Some(Fact::Zotero(old)) if old.is_empty()))
            && titles.len() <= 50
            && titles.iter().all(|s| s.len() <= 2048)
        {
            self.fact = Some(Fact::Zotero(titles));
        }
    }

    pub(super) fn typed_link(&self) -> Option<String> {
        let rows = self.known.rows_now(&self.person)?;
        if !self.can_use_library
            || self.correction.is_some()
            || self.refused.is_some()
            || self.lookup.is_some()
            || rows.entry.is_some()
            || !(rows.picks.is_empty() || rows.near)
        {
            return None;
        }
        identifier_link(self.person.field.text())
    }

    pub(super) fn stage_selection(&mut self, screen: &Shown, rows: Arc<Vec<PickerRow>>, out: &mut Vec<Out>) {
        let hint = self.fact.as_ref().and_then(|f| self.known.hint(f, self.language));
        if screen.typing != self.person.field.number()
            || screen.added != self.person.draft.order()
            || !matches!(hint, Some(Hint::Selection(now)) if Arc::ptr_eq(now, &rows))
            || !self.can_use_library
            || self.sent().is_some()
            || self.unknown().is_some()
            || self.correction.is_some()
            || self.refused.is_some()
        {
            return;
        }
        self.fact = None;
        if self
            .citation()
            .iter()
            .any(|cite| rows.iter().any(|row| row.id == cite.row.id))
        {
            self.notice = Some(crate::catalogue::say(
                self.language,
                "picker-reference-already-added",
                &[],
            ));
            return;
        }
        let draft = &mut self.person.draft;
        let items = rows
            .iter()
            .map(|row| {
                (
                    draft.items.len(),
                    Item {
                        occurrence: draft.next_occurrence(),
                        kept: KeptItem::new(row, &PickerDetails::default(), false),
                        row: Some(row.clone()),
                    },
                )
            })
            .collect();
        let mut edit = Edit::Insert(items);
        if rows.len() > 1 {
            edit = Edit::Recall(Box::new(edit), true, draft.style.clone());
        }
        self.edit(edit, out);
    }
}
