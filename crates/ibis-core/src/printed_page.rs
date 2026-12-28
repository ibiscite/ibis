//! A photograph stays in the window. Only the recognized lines and, later,
//! the person's selection and checked page label cross this boundary.
use crate::locator::{MAX_LOCATOR_LEN, is_roman, prefixed_page};

fn number(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| matches!(c, '0'..='9' | '٠'..='٩' | '۰'..='۹' | '０'..='９'))
}

fn folio(line: &str) -> &str {
    let line = line.trim();
    for dash in ['-', '–', '—'] {
        if let Some(inner) = line.strip_prefix(dash).and_then(|s| s.strip_suffix(dash)) {
            return inner.trim();
        }
    }
    if let Some((label, value)) = line.split_once(char::is_whitespace)
        && (label.eq_ignore_ascii_case("p.") || label.eq_ignore_ascii_case("page"))
    {
        return value.trim();
    }
    line
}

/// Suggest a single isolated folio at an edge. Keep the line in the editor:
/// it might still be a chapter number, a footnote, or a recognition error.
pub fn suggestion(text: &str) -> Option<&str> {
    let lines = text.lines().map(folio).filter(|s| !s.is_empty());
    let first = lines.clone().next()?;
    let last = lines.clone().next_back()?;
    let mut numbers = lines.filter(|s| number(s) || is_roman(s) || prefixed_page(s));
    let page = numbers.next()?;
    if numbers.next().is_some() || first == last || (page != first && page != last) {
        return None;
    }
    // Avoid dates, bare pronouns and long identifiers. All remain editable.
    if is_roman(page) {
        return (page.len() > 1).then_some(page);
    }
    (number(page) && page.chars().count() <= 3 && !page.starts_with(['0', '٠', '۰', '０'])).then_some(page)
}

/// Never substitute the whole transcription for an empty selection. Keep
/// line breaks and hyphens as the person reviewed them.
pub fn quotation(selected: &str, page: &str, prefix: &str) -> Option<String> {
    let selected = selected.trim();
    let page = page.trim();
    if selected.is_empty()
        || selected.contains('\0')
        || page.is_empty()
        || page.len() > MAX_LOCATOR_LEN
        || !(number(page) || is_roman(page) || prefixed_page(page))
    {
        return None;
    }
    Some(format!("“{selected}” ({prefix} {page})"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printed_page_suggests_only_one_edge_number() {
        assert_eq!(suggestion("\n 42 \r\nThe lamps went out at 7.\n"), Some("42"));
        assert_eq!(suggestion("A winter ledger\n\nxiv\n"), Some("xiv"));
        assert_eq!(suggestion("— ٧٢ —\nAn orchard in March"), Some("٧٢"));
        assert_eq!(suggestion("Wind along the quay\np. 27"), Some("27"));
        for page in [
            "42",
            "12\nWinter\n— 13 —",
            "Page 12\nWinter\n13",
            "Winter\n½",
            "12\nWinter\n13",
            "5\n6\nLanterns",
            "Winter\n28\nLanterns",
            "Winter 42",
            "I\nkept a ledger.",
            "1999\nA winter ledger",
            "A winter ledger\n4O",
        ] {
            assert_eq!(suggestion(page), None, "{page}");
        }
    }

    #[test]
    fn printed_page_copies_only_the_checked_selection_and_label() {
        assert_eq!(
            quotation("  Frost —\ntwo lamps. ", " 1042 ", "p.").as_deref(),
            Some("“Frost —\ntwo lamps.” (p. 1042)")
        );
        assert_eq!(quotation("Lamps", "iv", "pág.").as_deref(), Some("“Lamps” (pág. iv)"));
        for page in ["", "  ", "12\n13", "4O", "12 or 13"] {
            assert!(quotation("Lamps", page, "p.").is_none());
        }
        assert!(quotation(" \n", "42", "p.").is_none());
    }
}
