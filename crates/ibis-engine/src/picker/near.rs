//! A short sample of the searches the person can try instead.
use super::*;
use crate::service::{SearchHit, SearchResult};
use ibis_core::search::{normalize, query::filter_tokens};

pub(super) fn groups(
    words: &str,
    result: &SearchResult,
    language: Language,
    search: impl Fn(&str) -> Result<(SearchResult, usize), EngineError>,
    draw: impl Fn(&SearchResult, &SearchHit) -> Option<PickerRow>,
) -> Result<Vec<PickerSection>, EngineError> {
    let mut groups = Vec::new();
    if words.len() > 512 || !crate::online::lookup_input::by_word(words) {
        return Ok(groups);
    }
    let filters = filter_tokens(words).map(|token| token.text).collect::<Vec<_>>();
    let terms = &result.parsed_query.terms;
    let mut seen = HashSet::new();
    let mut words = terms
        .iter()
        .filter(|term| term.field.is_none() && !term.negated && !term.phrase)
        .map(|term| term.value.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty() && seen.insert(normalize(word)))
        .peekable();
    let Some(first) = words.next() else { return Ok(groups) };
    if words.peek().is_none() {
        return Ok(groups);
    }
    // Keep the scope while sampling. A press on a heading asks for just its word.
    let scope = filters.join(" ");
    for word in std::iter::once(first).chain(words) {
        let query = format!("{scope} {word}");
        let (found, count) = search(query.trim_start())?;
        let mut rows: Vec<_> = found
            .hits
            .iter()
            .filter(|hit| !hit.partial && !hit.typo)
            .filter_map(|hit| draw(&found, hit))
            .take(4)
            .collect();
        if rows.is_empty() {
            continue;
        }
        let term = normalize(word);
        for row in &mut rows {
            let lines = [&row.title, &row.full_byline]
                .into_iter()
                .chain(&row.bylines)
                .chain(row.line_parts.iter().map(|part| &part.text))
                .chain(&row.about);
            for token in lines.flat_map(|line| line.split(|c: char| !c.is_alphanumeric())) {
                if !token.is_empty() && normalize(token).contains(&term) && !row.marks.iter().any(|mark| mark == token)
                {
                    row.marks.push(token.to_owned());
                }
            }
        }
        groups.push(PickerSection {
            kind: PickerSectionKind::Closest,
            heading: true,
            title: Some(catalogue::say(language, "picker-only-word", &[("word", word)])),
            word: Some(word.to_owned()),
            more: catalogue::count_in(language, "picker-see-all", count),
            rows,
        });
        if groups.len() == 2 {
            break;
        }
    }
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
                return Ok(groups);
            }
            first.rows.retain(|row| row.id != *reserved);
        }
        first.rows.truncate(2);
        second.rows.retain(|row| !first.rows.iter().any(|one| one.id == row.id));
        second.rows.truncate(3 - first.rows.len());
    }
    Ok(groups)
}
