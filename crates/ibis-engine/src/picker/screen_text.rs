use super::session::QUERY_LIMIT;
use ibis_core::identifier::public_doi;
use unicode_normalization::char::is_combining_mark;

pub(super) fn query(lines: &[String]) -> Option<String> {
    // Keep resolver and `doi:` prefixes intact so the same parser as search
    // decides what belongs to the identifier, including balanced parentheses.
    if let Some(doi) = lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .find_map(|word| public_doi(word.trim_start_matches(['(', '[', '<', '{', '"', '“', '\'', '‘'])))
    {
        return Some(doi);
    }

    // Lines that continue one another (a hyphen at the end, or a lowercase
    // start) form one run; the area's likeliest title is the best run.
    let mut runs: Vec<String> = Vec::new();
    for line in lines {
        let cleaned: String = line
            .chars()
            .filter(|&c| {
                c.is_alphanumeric()
                    || is_combining_mark(c)
                    || c.is_whitespace()
                    || "-‐‑–—.,:;!?…'‘’\"“”()[]/&".contains(c)
            })
            .collect();
        let line = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() || !line.contains(char::is_alphanumeric) {
            continue;
        }
        let continues = line.starts_with(char::is_lowercase);
        match runs.last_mut() {
            Some(run) if continues || run.ends_with(['-', '‐', '‑']) => {
                if let Some(stem) = run.strip_suffix(['-', '‐', '‑'])
                    && stem.trim_end_matches(is_combining_mark).ends_with(char::is_alphabetic)
                    && continues
                {
                    let stem = stem.len();
                    run.truncate(stem);
                } else {
                    run.push(' ');
                }
                run.push_str(&line);
            }
            _ => runs.push(line),
        }
    }
    let best = runs
        .iter()
        .enumerate()
        .max_by_key(|(at, run)| (title_score(run), std::cmp::Reverse(*at)))?
        .1;
    // A colon on screen is prose, never search syntax ("Notes: compare").
    let title = best.replace(':', " ");
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = if title.len() <= QUERY_LIMIT {
        title.len()
    } else {
        title
            .match_indices(' ')
            .take_while(|(at, _)| *at <= QUERY_LIMIT)
            .last()?
            .0
    };
    let title = &title[..end];
    title.contains(char::is_alphanumeric).then(|| title.to_owned())
}

/// How much a run of text looks like a title: a few to twenty words, most
/// of them capitalised, not a "Label:" line and not a sentence ending in a
/// full stop. Higher is likelier.
fn title_score(run: &str) -> i32 {
    let words: Vec<&str> = run.split_whitespace().collect();
    let count = i32::try_from(words.len().min(20)).unwrap_or(20);
    let capitals = words
        .iter()
        .filter(|word| word.chars().find(|c| c.is_alphabetic()).is_some_and(char::is_uppercase))
        .count();
    let capitalised = i32::try_from(capitals * 10 / words.len().max(1)).unwrap_or(0);
    let label = words
        .first()
        .is_some_and(|first| first.len() > 1 && first.ends_with(':'));
    let sentence = run.ends_with(['.', '…']) && !run.ends_with("et al.");
    let mut score = count.min(12) * 2 + capitalised;
    if count < 2 {
        score -= 10;
    }
    if label {
        score -= 15;
    }
    if sentence {
        score -= 6;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recognized(lines: &[&str]) -> Option<String> {
        query(&lines.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn takes_the_first_doi_from_noisy_lines() {
        assert_eq!(
            recognized(&[
                "Invented Tides 10. 210.5555/no 10.55/no",
                "[DOI:10.5555/Tides.2031)],;",
                "10.5555/next"
            ])
            .as_deref(),
            Some("10.5555/tides.2031")
        );
    }

    #[test]
    fn parses_resolver_urls_and_balanced_parentheses() {
        assert_eq!(
            recognized(&["Read https://doi.org/10.5555/example(1)?source=abstract."]).as_deref(),
            Some("10.5555/example(1)")
        );
        assert_eq!(
            recognized(&["(10.5555/example(1))."]).as_deref(),
            Some("10.5555/example(1)")
        );
    }

    #[test]
    fn an_invalid_doi_does_not_replace_the_title() {
        assert_eq!(
            recognized(&["Lantern Gardens", r"10.5555/foo\bar"]).as_deref(),
            Some("Lantern Gardens")
        );
    }

    #[test]
    fn keeps_combining_marks_in_the_title() {
        assert_eq!(recognized(&["प्रकाश की दुनिया"]).as_deref(), Some("प्रकाश की दुनिया"));
    }

    #[test]
    fn joins_title_lines_and_repairs_a_split_word() {
        assert_eq!(
            recognized(&["  Biol- ", "ogy\t of the 🌿 Northern-", "Marsh:  Café  "]).as_deref(),
            Some("Biology of the Northern- Marsh Café")
        );
    }

    #[test]
    fn a_crowded_area_keeps_its_longest_line() {
        assert_eq!(
            recognized(&[
                "File Edit View",
                "Inbox (3)",
                "Lantern gardens of the northern marsh and their keepers",
                "Search:",
                "Tabs",
                "12:30",
                "Settings",
            ])
            .as_deref(),
            Some("Lantern gardens of the northern marsh and their keepers")
        );
    }

    #[test]
    fn a_small_area_keeps_the_title_line() {
        assert_eq!(
            recognized(&[
                "Reading list for Friday",
                "A Mathematical Theory of Communication",
                "Notes: compare with the 1949 book version, which adds an introduction by Weaver.",
            ])
            .as_deref(),
            Some("A Mathematical Theory of Communication")
        );
    }

    #[test]
    fn colons_on_screen_are_not_search_prefixes() {
        assert_eq!(
            recognized(&["Notes: compare lanterns and tides"]).as_deref(),
            Some("Notes compare lanterns and tides")
        );
        assert_eq!(recognized(&["Tides:a history"]).as_deref(), Some("Tides a history"));
    }

    #[test]
    fn ignores_junk_without_searchable_text() {
        assert_eq!(recognized(&["🪶 @#$", "  — … "]), None);
        assert_eq!(recognized(&[]), None);
    }

    #[test]
    fn cuts_long_text_at_a_word_boundary() {
        let words = "café ".repeat(QUERY_LIMIT / "café ".len());
        assert_eq!(
            recognized(&[&format!("{words}lanterns")]).as_deref(),
            Some(words.trim_end())
        );
    }
}
