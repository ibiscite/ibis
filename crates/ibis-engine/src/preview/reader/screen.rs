//! One screen per document. Inputs and worker answers have no I/O here.
use super::*;

type Pages = Vec<(PageInfo, Option<PageText>)>;

pub(super) enum Event<'a> {
    Press(&'a mut Act),
    Input(Input),
    Gesture(bool),
    Selected(u64, Select, Pages),
    Found(u32, Pages),
    Marks(Vec<PreviewHighlight>),
}

#[derive(Default)]
pub(super) struct Search {
    id: u64,
    pub(super) more: Option<u64>,
    pub(super) from: u32,
    pub(super) query: String,
    pub(super) recognize: bool,
    follow: bool,
    hits: Vec<PreviewPlace>,
    active: Option<u32>,
    notice: Option<String>,
    scans: Option<String>,
    review: bool,
}

impl Search {
    fn label(&self) -> String {
        let count = self.hits.len();
        let mut label = if count > 0 {
            let index = self.active.map_or(0, |i| i + 1);
            word(
                "preview-match-count",
                &[("index", &index.to_string()), ("count", &count.to_string())],
            )
        } else if self.notice.is_none() && self.more.is_none() && !self.query.is_empty() {
            word("reader-no-matches", &[])
        } else {
            String::new()
        };
        if let Some(note) = &self.notice {
            if !label.is_empty() {
                label.push_str(" · ");
            }
            label.push_str(note);
        }
        label
    }
}

impl Screen {
    pub(super) fn changed(&mut self) {
        self.number += 1;
        self.new_attempt();
        self.edit = None;
    }

    fn go(&mut self, place: PreviewPlace, jump: bool) {
        if let Some(old) = self.place
            && old != place
        {
            if jump {
                self.back.push(old);
                self.forward.clear();
            }
            if old.page != place.page {
                self.changed();
            }
            self.place_confirmed = true;
            self.place = Some(place);
            self.search.follow = false;
        }
    }

    fn choose(&mut self, index: u32) {
        if let Some(&place) = self.search.hits.get(index as usize) {
            self.search.active = Some(index);
            self.go(place, true);
        }
    }

    fn found(&mut self, batch: &PreviewHits) {
        let search = &mut self.search;
        search.hits.extend(batch.hits.iter().map(|h| h.place));
        search.from = batch.searched_pages;
        search.more = search.more.filter(|_| !batch.done).map(|q| q + 1);
        search.scans.clone_from(&batch.scans);
        search.review = batch.review;
        search.notice = batch
            .notice
            .clone()
            .or_else(|| batch.reading.clone())
            .or_else(|| batch.incomplete.clone());
        if !batch.review && search.follow && !search.hits.is_empty() {
            search.follow = false;
            self.choose(0);
        }
    }

    pub(super) fn step(&mut self, doc: u64, event: Event<'_>) -> Result<Reply, EngineError> {
        let count = self.info.as_ref().ok_or(ErrorCode::NotFound)?.pages;
        match event {
            Event::Press(act) => self.press(act),
            Event::Gesture(pending) => {
                self.changed();
                self.selection = None;
                self.selection_unresolved = pending;
                Ok(Reply::Empty {})
            }
            Event::Selected(id, select, pages) => Ok(self.selected(id, &select, pages)),
            Event::Marks(highlights) => {
                self.highlights.clone_from(&highlights);
                Ok(Reply::Highlights {
                    value: PreviewHighlights { highlights },
                })
            }
            Event::Found(end, pages) => {
                let s = &self.search;
                let value = self.find_batch(s.query.clone(), s.from, end, count, s.recognize, pages);
                self.found(&value);
                Ok(Reply::Hits { value })
            }
            Event::Input(input) => {
                self.control(input, count)?;
                Ok(self.view(doc, count))
            }
        }
    }

    fn control(&mut self, input: Input, count: u32) -> Result<(), EngineError> {
        use Input::*;
        let here = self.place.ok_or(ErrorCode::NotFound)?;
        let n = self.number;
        match input {
            Show {} => (),
            Scroll { place } if (1..=count).contains(&place.page) => self.go(place, false),
            Jump { screen, place } if screen == n && (1..=count).contains(&place.page) => self.go(place, true),
            Back { screen } if screen == n => {
                if let Some(p) = self.back.pop() {
                    self.forward.push(here);
                    self.go(p, false);
                }
            }
            Forward { screen } if screen == n => {
                if let Some(p) = self.forward.pop() {
                    self.back.push(here);
                    self.go(p, false);
                }
            }
            Find { query, anchored } => {
                let query = query.trim().to_owned();
                if quotation(&query).map_or(query.len() > 512, |q| q.chars().count() > 1024) {
                    return Err(ErrorCode::BadInput.into());
                }
                self.number += 1;
                self.new_attempt();
                self.find = None;
                let more = (!query.is_empty() && quotation(&query) != Some("")).then_some(self.number << 32);
                self.search = Search {
                    id: self.number,
                    query,
                    more,
                    follow: !anchored,
                    ..Search::default()
                };
            }
            Scans { screen } if screen == n && self.search.scans.is_some() => {
                self.control(
                    Find {
                        query: self.search.query.clone(),
                        anchored: false,
                    },
                    count,
                )?;
                self.search.recognize = true;
            }
            Match { screen, index } if screen == n => self.choose(index),
            Next { screen } | Previous { screen } if screen == n => {
                let len = self.search.hits.len() as u32;
                if len != 0 {
                    let index = if matches!(input, Next { .. }) {
                        self.search.active.map_or(0, |i| (i + 1) % len)
                    } else {
                        (self.search.active.unwrap_or(0) + len - 1) % len
                    };
                    self.choose(index);
                }
            }
            Zoom { factor } => self.zoom = factor.map(|v| v.clamp(250, 4000)),
            Larger { screen, factor } | Smaller { screen, factor } if screen == n => {
                let old = self.zoom.unwrap_or(factor).clamp(250, 4000);
                self.zoom = Some(
                    if matches!(input, Larger { .. }) {
                        old * 5 / 4
                    } else {
                        old * 4 / 5
                    }
                    .clamp(250, 4000),
                );
            }
            Field { screen, text } if screen == n && text.len() <= 4096 => {
                self.edit = Some(text);
                self.attempt += 1;
            }
            Dismiss { screen } if screen == n => {
                self.changed();
            }
            _ => return Err(ErrorCode::Cancelled.into()),
        }
        Ok(())
    }

    pub(super) fn view(&self, doc: u64, count: u32) -> Reply {
        let Some(place) = self.place else {
            return Reply::Empty {};
        };
        let page = self.pages.get(&place.page).map(|p| self.page(p, count));
        let s = &self.search;
        let can_cite = !self.selection_unresolved && page.is_some();
        let quote = self.selection.as_ref().is_some_and(|v| !v.text.is_empty());
        let selected = self.selection.is_some();
        use Action::*;
        let divider = if self.adds_to_picker { Add } else { CiteThrough };
        let buttons = [
            (Copy, "preview-copy", quote),
            (CopyWithCitation, "preview-copy-with-citation", quote),
            (StartComparison, "preview-start-comparison", quote),
            (AddToComparison, "preview-add-to-comparison", quote),
            (CiteSelection, "preview-cite-selection", selected),
            (UseOriginal, "preview-use-original", quote),
            (CompareTranslation, "preview-compare-translation", quote),
            (Add, "key-add-to-citation", can_cite),
            (CiteThrough, "preview-cite-through-page", can_cite),
            (ReadPage, "preview-page-text", true),
            (Print, "preview-print", true),
            (Share, "preview-share", !self.selection_unresolved),
            (Open, "preview-open-in", true),
            (Zotero, "preview-open-zotero", true),
        ]
        .into_iter()
        .filter(|(a, _, _)| match a {
            Add => self.adds_to_picker,
            Zotero => self.in_zotero,
            _ => true,
        })
        .map(|(action, title, enabled)| PreviewButton {
            action,
            title: word(title, &[]),
            enabled,
            separator: action == divider,
        })
        .collect();
        let selection = self.selection.as_ref().map(|v| PreviewSelection {
            id: v.id,
            text: v.text.clone(),
            rects_by_page: v.rects.clone(),
            pages: self.range(v.first, v.last).unwrap_or_default(),
        });
        let on = self
            .selection
            .as_ref()
            .is_some_and(|v| (v.first..=v.last).contains(&place.page))
            || self
                .after_page
                .as_ref()
                .is_some_and(|a| a.action.quotes() || a.action == CiteSelection);
        // A page answer may belong to a selection on a different leaf.
        let safe = can_cite && self.after_page.is_none() && !self.similar && self.unplaced != Some(place.page);
        let mut reader = page.as_ref().and_then(|p| p.reader.clone()).filter(|_| safe);
        if let Some(r) = &mut reader {
            r.typed.clone_from(&self.edit);
        }
        let default = if on {
            selection.as_ref().map(|v| &v.pages)
        } else {
            page.as_ref().and_then(|p| p.label.as_ref())
        };
        let field = self.edit.as_ref().or(default).cloned().unwrap_or_default();
        let through = page.and_then(|p| p.through).filter(|_| can_cite && !on && !quote);
        let submit = if self.after_page.is_some() { Resume } else { Cite };
        Reply::Screen {
            value: Box::new(PreviewScreen {
                doc,
                number: self.number,
                place,
                back: !self.back.is_empty(),
                forward: !self.forward.is_empty(),
                zoom: self.zoom,
                search: s.id,
                more: s.more,
                active: s.active,
                matches: s.label(),
                has_hits: !s.hits.is_empty(),
                scans: s.scans.clone(),
                show_matches: s.hits.len() > 1 || s.review && !s.hits.is_empty(),
                review: s.review,
                selection,
                buttons,
                can_cite,
                quote,
                through,
                field,
                submit,
                reader,
            }),
        }
    }
}
