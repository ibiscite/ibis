use super::session::{QUERY_LIMIT, accepts_query};
use unicode_normalization::UnicodeNormalization;

pub(super) fn query(lines: &[String]) -> Option<String> {
    if let Some(doi) = lines.iter().flat_map(|line| line.split_whitespace()).find_map(doi) {
        return Some(doi.to_owned());
    }

    let mut title = String::new();
    for line in lines {
        let cleaned: String = line
            .nfc()
            .filter(|&c| c.is_alphanumeric() || c.is_whitespace() || "-‐‑–—.,:;!?…'‘’\"“”()[]/&".contains(c))
            .collect();
        let line = cleaned.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(stem) = title.strip_suffix(['-', '‐', '‑'])
            && stem.ends_with(char::is_alphabetic)
            && line.starts_with(char::is_lowercase)
        {
            title.truncate(stem.len());
        } else if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(line);
    }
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

fn doi(word: &str) -> Option<&str> {
    let word = word.trim_end_matches(['.', ',', ';', ')', ']']);
    word.match_indices("10.").find_map(|(at, _)| {
        if word[..at].ends_with(|c: char| c.is_alphanumeric() || c == '.') {
            return None;
        }
        let candidate = &word[at..];
        let body = &candidate[3..];
        let digits = body.bytes().take(10).take_while(u8::is_ascii_digit).count();
        let suffix = body[digits..].strip_prefix('/')?;
        ((4..=9).contains(&digits) && !suffix.is_empty() && accepts_query(candidate)).then_some(candidate)
    })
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
                "Invented Tides 10. 210.5555/no 10.1234567890/no",
                "[DOI:10.5555/Tides.2031)],;",
                "10.5555/next"
            ])
            .as_deref(),
            Some("10.5555/Tides.2031")
        );
    }

    #[test]
    fn joins_title_lines_and_repairs_a_split_word() {
        assert_eq!(
            recognized(&["  Biol- ", "ogy\t of the 🌿 Northern-", "Marsh:  Café  "]).as_deref(),
            Some("Biology of the Northern- Marsh: Café")
        );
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
