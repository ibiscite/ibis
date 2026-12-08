//! Pseudo-languages: English rewritten so a reviewer can see what a real
//! translation would change, without reading one (decision 0080).
//!
//! `en-XA` ("accented") swaps every Latin letter for an accented one and
//! doubles the vowels, as Firefox and Android do. Text the catalogue words
//! comes out accented and about a third longer, so plain English on screen is
//! text that skipped the catalogue, and a clipped or wrapped line is one that
//! would clip in German or Russian. It is never a [`crate::contract::Language`]
//! and never ships: the engine and the shells turn it on from [`VARIABLE`]
//! in debug builds alone.
use std::borrow::Cow;

/// The environment variable that turns a pseudo-language on, set to its tag.
pub const VARIABLE: &str = "IBIS_PSEUDO_LANGUAGE";

/// A pseudo-language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pseudo {
    /// `en-XA`: accented and longer.
    Accented,
}

impl Pseudo {
    /// Every pseudo-language.
    pub const ALL: [Self; 1] = [Self::Accented];

    /// Its tag, the value [`VARIABLE`] takes.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Accented => "en-XA",
        }
    }

    /// The pseudo-language a [`VARIABLE`] value names.
    pub fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|each| each.tag().eq_ignore_ascii_case(tag.trim()))
    }

    /// This text in the pseudo-language. Placeholders in braces, such as a
    /// shell table's `{IBIS_VALUE}`, are kept as they are.
    pub fn apply(self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() * 2);
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            out.push_str(&accented(&rest[..open]));
            let Some(close) = rest[open..].find('}') else {
                out.push_str(&accented(&rest[open..]));
                return out;
            };
            out.push_str(&rest[open..=open + close]);
            rest = &rest[open + close + 1..];
        }
        out.push_str(&accented(rest));
        out
    }
}

const LOWER: [char; 26] = [
    'à', 'ƀ', 'ç', 'đ', 'é', 'ƒ', 'ĝ', 'ĥ', 'î', 'ĵ', 'ķ', 'ļ', 'ɱ', 'ñ', 'ö', 'þ', 'ǫ', 'ŕ', 'š', 'ţ', 'û', 'ṽ', 'ŵ',
    'ẋ', 'ý', 'ž',
];
const UPPER: [char; 26] = [
    'À', 'Ɓ', 'Ç', 'Đ', 'É', 'Ƒ', 'Ĝ', 'Ĥ', 'Î', 'Ĵ', 'Ķ', 'Ļ', 'Ṁ', 'Ñ', 'Ö', 'Þ', 'Ǫ', 'Ŕ', 'Š', 'Ţ', 'Û', 'Ṽ', 'Ŵ',
    'Ẋ', 'Ý', 'Ž',
];

/// Pattern text in `en-XA`, for a Fluent bundle's transform, which leaves
/// placeables alone: a name, a title or a count reads as it is.
pub fn accented(text: &str) -> Cow<'_, str> {
    if !text.bytes().any(|byte| byte.is_ascii_alphabetic()) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len() * 2);
    for character in text.chars() {
        let (table, index) = match character {
            'a'..='z' => (&LOWER, character as usize - 'a' as usize),
            'A'..='Z' => (&UPPER, character as usize - 'A' as usize),
            _ => {
                out.push(character);
                continue;
            }
        };
        let swapped = table[index];
        out.push(swapped);
        if matches!(character.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u') {
            out.push(swapped);
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accented_english_is_readable_longer_and_has_no_plain_letter() {
        let text = Pseudo::Accented.apply("Cite a source");
        assert_eq!(text, "Çîîţéé àà šööûûŕçéé");
        assert!(!text.bytes().any(|byte| byte.is_ascii_alphabetic()));
        assert!(text.chars().count() > "Cite a source".len() * 13 / 10);
    }

    #[test]
    fn placeholders_and_other_scripts_are_kept() {
        assert_eq!(
            Pseudo::Accented.apply("{IBIS_VALUE} of {IBIS_VALUE_2}"),
            "{IBIS_VALUE} ööƒ {IBIS_VALUE_2}"
        );
        assert_eq!(Pseudo::Accented.apply("Page 3 – 東京"), "Þààĝéé 3 – 東京");
        assert_eq!(Pseudo::Accented.apply("an {open"), "ààñ {ööþééñ");
    }

    #[test]
    fn the_variable_names_a_pseudo_language_by_tag() {
        assert_eq!(Pseudo::from_tag("en-XA"), Some(Pseudo::Accented));
        assert_eq!(Pseudo::from_tag(" en-xa\n"), Some(Pseudo::Accented));
        assert_eq!(Pseudo::from_tag("en-US"), None);
        assert_eq!(Pseudo::from_tag(""), None);
    }
}
