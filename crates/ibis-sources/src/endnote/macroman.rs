//! EndNote 21.3's scripting `export` hands back its UTF-8 XML as if it were
//! Mac Roman text, so `Å` arrives as `√Ö`. Encoding the text back to Mac
//! Roman bytes recovers the UTF-8 exactly. Whether a given EndNote does this
//! is checked against one field read on every export (see `live`), never
//! assumed.

/// The text as the UTF-8 it was before being read as Mac Roman, or `None`
/// when it cannot have been.
pub(crate) fn repair(text: &str) -> Option<String> {
    // Older exports spell byte 0xDB as ¤ instead of €.
    let normalized;
    let text = if text.contains('¤') {
        normalized = text.replace('¤', "€");
        &normalized
    } else {
        text
    };
    let (bytes, _, unmappable) = encoding_rs::MACINTOSH.encode(text);
    if unmappable {
        return None;
    }
    String::from_utf8(bytes.into_owned()).ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_with_utf8_db_repair_from_current_and_older_mac_roman() {
        // Persian yeh begins with UTF-8 byte 0xDB: Mac Roman renders it €.
        assert_eq!(super::repair("Par€å").as_deref(), Some("Parی"));
        assert_eq!(super::repair("Par¤å").as_deref(), Some("Parی"));
    }

    #[test]
    fn mac_roman_reading_of_utf8_is_undone_and_other_text_is_not() {
        // As EndNote 21.3 exported invented names.
        assert_eq!(
            super::repair("√Öngstr√∂m, S√∏ren; Nguy·ªÖn, Th·ªã").as_deref(),
            Some("Ångström, Søren; Nguyễn, Thị")
        );
        assert_eq!(super::repair("plain").as_deref(), Some("plain"));
        // Not Mac Roman, or not UTF-8 underneath.
        assert_eq!(super::repair("Ångström"), None);
        assert_eq!(super::repair("星"), None);
    }
}
