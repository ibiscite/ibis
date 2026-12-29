//! A short sample of the searches the person can try instead.
use super::*;
#[derive(Clone)]
pub(super) struct Picked {
    pub item: ItemRef,
    pub group: Option<String>,
}
use crate::service::SearchResult;
use ibis_core::search::{
    normalize,
    query::{ParsedQuery, filter_tokens},
};
use std::sync::mpsc;
use unicode_segmentation::UnicodeSegmentation;

/// How many papers are offered when none matches the whole search.
pub(super) const ROWS: usize = 4;

/// Whether a closest match has two or more of the words typed, a year included.
pub(super) fn together(hit: &crate::service::SearchHit) -> bool {
    hit.partial && hit.clues.iter().filter(|clue| clue.matched && clue.telling).count() > 1
}

/// Keeps the first `count` rows, and the one the person chose among them.
pub(super) fn limit(rows: &mut Vec<PickerRow>, count: usize, picked: Option<&Picked>) {
    if let Some(picked) = picked
        && let Some(index) = rows.iter().position(|row| row.id == picked.item)
        && index >= count
    {
        rows.swap(count - 1, index);
    }
    rows.truncate(count);
}

pub(super) struct Request {
    filters: String,
    words: Vec<String>,
    picked: Option<Picked>,
}

pub(super) fn request(words: &str, result: &SearchResult, picked: Option<&Picked>) -> Option<Request> {
    if words.len() > 512 || !crate::online::lookup_input::by_word(words) {
        return None;
    }
    let filters = filter_tokens(words)
        .map(|token| token.text)
        .collect::<Vec<_>>()
        .join(" ");
    let mut seen = HashSet::new();
    let words: Vec<_> = result
        .parsed_query
        .terms
        .iter()
        .filter(|term| term.field.is_none() && !term.negated && !term.phrase)
        .map(|term| term.value.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty() && seen.insert(normalize(word)))
        .take(4)
        .map(str::to_owned)
        .collect();
    (words.len() >= 2).then(|| Request {
        filters,
        words,
        picked: picked.cloned(),
    })
}

/// The search owns its reader. New typing drops it without waiting.
pub(super) struct Work {
    received: mpsc::Receiver<Sample>,
    cancel: Cancellation,
}

impl Drop for Work {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Work {
    pub(super) fn start(
        engine: Engine,
        request: Request,
        language: Language,
        details: RowDetails,
        sort: PickerSort,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let (send, received) = mpsc::channel();
        let cancel = Cancellation::default();
        let worker = cancel.clone();
        std::thread::Builder::new()
            .name("ibis-picker-words".into())
            .spawn(crate::catalogue::carried(move || {
                if let Ok(sample) = request.read(&engine, language, details, sort, &worker)
                    && send.send(sample).is_ok()
                    && !worker.is_cancelled()
                {
                    wake();
                }
            }))
            .ok()?;
        Some(Self { received, cancel })
    }

    pub(super) fn take(&self) -> Option<Sample> {
        self.received.try_recv().ok()
    }
}

#[derive(Default)]
pub(super) struct Sample {
    pub(super) sections: Vec<PickerSection>,
    evidence: Evidence,
}

impl Sample {
    pub(super) fn apply(self, found: &mut PickerSearchResult) -> bool {
        if !found.near
            || self.sections.is_empty() && found.sections.iter().all(|section| section.word.is_none())
            || found.same_rows(&self.sections, &self.evidence)
        {
            return false;
        }
        found.sections = self.sections;
        found.count_label = None;
        found.evidence = self.evidence;
        true
    }
}

impl Request {
    pub(super) fn read(
        self,
        engine: &Engine,
        language: Language,
        details: RowDetails,
        sort: PickerSort,
        cancel: &Cancellation,
    ) -> Result<Sample, EngineError> {
        let words = self.words.iter().map(String::as_str).collect::<Vec<_>>();
        let chosen = self.picked.as_ref().map(|picked| &picked.item);
        let samples = engine.sample_words(&self.filters, &words, sort, chosen, cancel)?;
        let flags = engine.online_status();
        let zotero = engine.zotero_reading_now();
        let mut sample = Sample::default();
        for (word, (count, hits)) in words.iter().copied().zip(&samples) {
            if hits.is_empty() {
                continue;
            }
            let query = ParsedQuery::parse(word, &|| cancel.is_cancelled())
                .ok_or(ErrorCode::Cancelled)?
                .explanation();
            let term = normalize(word);
            let rows = hits
                .iter()
                .filter_map(|hit| {
                    let mut row = search_row(
                        engine,
                        &query,
                        hit,
                        flags.as_deref(),
                        zotero.as_ref(),
                        language,
                        details,
                    )?;
                    mark(&mut row, &term);
                    Some(row)
                })
                .collect();
            sample.sections.push(PickerSection {
                kind: PickerSectionKind::Closest,
                heading: true,
                title: Some(catalogue::say(language, "picker-only-word", &[("word", word)])),
                word: Some(word.to_owned()),
                more: catalogue::count_in(language, "picker-see-all", *count),
                rows,
            });
        }
        trim(&mut sample.sections, self.picked.as_ref());
        for (word, (_, hits)) in words.into_iter().zip(samples) {
            for hit in hits {
                if sample.sections.iter().any(|section| {
                    section.word.as_deref() == Some(word)
                        && section.rows.iter().any(|row| &row.id == hit.item.object.id())
                }) {
                    sample.evidence.remember(&hit, false);
                }
            }
        }
        Ok(sample)
    }
}

fn trim(groups: &mut Vec<PickerSection>, picked: Option<&Picked>) {
    // Keep the choice in its group, even if another word now matches it too.
    if let Some(picked) = picked {
        let has = |group: &PickerSection| group.rows.iter().any(|row| row.id == picked.item);
        let chosen = groups
            .iter()
            .position(|group| group.word == picked.group && has(group))
            .or_else(|| groups.iter().position(has));
        for (index, group) in groups.iter_mut().enumerate() {
            if Some(index) != chosen {
                group.rows.retain(|row| row.id != picked.item);
            }
        }
        groups.retain(|group| !group.rows.is_empty());
        if let Some(index) = groups.iter().position(has).filter(|index| *index > 1) {
            groups.swap(1, index);
        }
    }
    groups.truncate(2);
    // A paper can have two of three words. Each arrow stop needs its own paper.
    if let [first, second] = groups.as_mut_slice() {
        let reserved = &second.rows[0].id;
        let take = first.rows.len().min(2);
        if second
            .rows
            .iter()
            .all(|row| first.rows[..take].iter().any(|one| one.id == row.id))
        {
            if take == 1 {
                groups.pop();
                return;
            }
            first.rows.retain(|row| row.id != *reserved);
        }
        limit(&mut first.rows, 2, picked);
        second.rows.retain(|row| !first.rows.iter().any(|one| one.id == row.id));
        limit(&mut second.rows, 3 - first.rows.len(), picked);
    }
}

fn mark(row: &mut PickerRow, term: &str) {
    let who = [row.first_author.as_deref(), row.year.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
    let names = row.authors.join(", ");
    let lines = [&row.title, &row.full_byline, &who, &names]
        .into_iter()
        .chain(&row.bylines)
        .chain(row.line_parts.iter().map(|part| &part.text))
        .chain(&row.journal)
        .chain(&row.about);
    let mut seen = HashSet::new();
    for line in lines.filter(|line| seen.insert(*line)) {
        let ranges = ranges(line, term);
        if !ranges.is_empty() {
            row.marks.push(PickerMark {
                line: line.clone(),
                ranges,
            });
        }
    }
}

// Keep each folded byte with the whole printed character that supplied it.
fn ranges(line: &str, term: &str) -> Vec<PickerRange> {
    if term.is_empty() || !normalize(line).contains(term) {
        return Vec::new();
    }
    let mut folded = String::new();
    let mut source = Vec::new();
    let mut start = 0;
    for letter in line.graphemes(true) {
        let end = start + letter.chars().count();
        let text = normalize(letter);
        if text.is_empty() && letter != "\u{0640}" {
            folded.push(' ');
        } else {
            folded.push_str(&text);
        }
        source.resize(folded.len(), (start, end));
        start = end;
    }
    let mut ranges: Vec<PickerRange> = Vec::new();
    for (at, _) in folded.match_indices(term) {
        let start = source[at].0;
        let end = source[at + term.len() - 1].1;
        if let Some(last) = ranges.last_mut()
            && last.end >= start
        {
            last.end = end;
        } else {
            ranges.push(PickerRange { start, end });
        }
    }
    ranges
}

#[test]
fn marks_keep_vowels_and_only_the_matched_part_of_a_continuous_title() {
    for (line, term, expected) in [
        ("في اَلْكِتَابُ هنا", "الكتاب", "اَلْكِتَابُ"),
        ("𠀀研究中国历史", "中国", "中国"),
        ("Straße", "ss", "ß"),
    ] {
        let marks = ranges(line, term);
        let [mark] = marks.as_slice() else { panic!("{line}") };
        assert_eq!(
            line.chars()
                .skip(mark.start)
                .take(mark.end - mark.start)
                .collect::<String>(),
            expected
        );
    }
}
