//! Candidate spans only. Never use approximate wording to verify a quotation.
use std::ops::Range;

/// Byte offsets in the folded text. Borrow words even for a book-sized input.
fn tokens(text: &str) -> impl Iterator<Item = (usize, &str)> + Clone {
    let mut chars = text.char_indices();
    std::iter::from_fn(move || {
        let (start, _) = chars.find(|(_, c)| c.is_alphanumeric())?;
        let end = chars.find(|(_, c)| !c.is_alphanumeric()).map_or(text.len(), |(i, _)| i);
        Some((start, &text[start..end]))
    })
}

/// Allow one changed, added or omitted word, with at least three words
/// still in order. An insertion or omission must have words on both sides.
/// Otherwise every exact quotation would acquire two shorter neighbours.
pub(crate) fn nearby<'a>(
    text: &'a str,
    query: &'a str,
    stopped: &'a dyn Fn() -> bool,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let wanted: Vec<_> = tokens(query).map(|(_, word)| word).collect();
    let mut words = tokens(text);
    std::iter::from_fn(move || {
        if wanted.len() < 4 {
            return None;
        }
        while !stopped() {
            let (start, first) = words.next()?;
            if first != wanted[0] && words.clone().next()?.1 != wanted[1] {
                continue;
            }
            let mut rest = std::iter::once((start, first)).chain(words.clone());
            let mut end = start;
            for (i, &expected) in wanted.iter().enumerate() {
                let (at, actual) = rest.next()?;
                end = at + actual.len();
                if actual == expected {
                    continue;
                }
                let finish = |tail: &[&str]| {
                    let mut after = rest.clone();
                    let mut last = end;
                    for &word in tail {
                        let (at, next) = after.next()?;
                        if next != word {
                            return None;
                        }
                        last = at + word.len();
                    }
                    Some(last)
                };
                let inserted = (i > 0).then(|| finish(&wanted[i..])).flatten();
                let omitted = i > 0 && wanted.get(i + 1) == Some(&actual);
                end = inserted
                    .or_else(|| finish(&wanted[i + 1..]))
                    .or_else(|| omitted.then(|| finish(&wanted[i + 2..])).flatten())
                    .unwrap_or(start);
                break;
            }
            // Don't bridge a long page header or a table of punctuation.
            if end > start && end - start <= query.len().saturating_mul(2) + 32 {
                return Some(start..end);
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_small_change_with_enough_evidence() {
        let query = "the ships reached port";
        for phrase in [
            "our ships reached port",
            "the boats reached port",
            "the ships never reached port",
            "the ships port",
            "the ships reached land",
        ] {
            let text = format!("Été. {phrase}.");
            let spans: Vec<_> = nearby(&text, query, &|| false).map(|span| &text[span]).collect();
            assert_eq!(spans, [phrase]);
        }
        for text in [
            "the boats reached land",
            "the ships reached",
            "the ships",
            "port ships the reached",
        ] {
            assert!(nearby(text, query, &|| false).next().is_none());
        }
        assert!(
            nearby("the ships arrive", "the ships leave", &|| false)
                .next()
                .is_none()
        );
        assert!(nearby(query, query, &|| true).next().is_none());
    }
}
