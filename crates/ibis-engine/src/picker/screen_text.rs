use super::session::QUERY_LIMIT;
use ibis_core::identifier::public_doi;
use unicode_normalization::char::is_combining_mark;

/// More lines than a title spans: the area held more than a title.
const MAX_TITLE_LINES: usize = 6;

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

    // A large area holds menus, tabs and sidebars around the title: keep
    // the longest line, the likeliest title, rather than all of them.
    let longest;
    let lines = if lines.iter().filter(|line| !line.trim().is_empty()).count() > MAX_TITLE_LINES {
        longest = lines.iter().max_by_key(|line| line.split_whitespace().count())?.clone();
        std::slice::from_ref(&longest)
    } else {
        lines
    };
    let mut title = String::new();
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
        let line = cleaned.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(stem) = title.strip_suffix(['-', '‐', '‑'])
            && stem.trim_end_matches(is_combining_mark).ends_with(char::is_alphabetic)
            && line.starts_with(char::is_lowercase)
        {
            title.truncate(stem.len());
        } else if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(line);
    }
    // `word:text` on screen is prose, not search syntax.
    let title = title.replace(':', ": ");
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
            Some("Lantern Gardens 10.5555/foobar")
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
            Some("Biology of the Northern- Marsh: Café")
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
    fn colons_on_screen_are_not_search_prefixes() {
        assert_eq!(recognized(&["Tides:a history"]).as_deref(), Some("Tides: a history"));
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
