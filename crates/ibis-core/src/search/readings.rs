//! One bounded kana, Hangul or Greek reading for an author name or query term.
use unicode_normalization::UnicodeNormalization;

use crate::model::Name;

/// A name with unsupported characters or over 256 NFKC scalars has no alias.
pub(super) fn alias(name: &Name) -> Option<String> {
    let parts: Vec<&str> = if let Some(literal) = &name.literal {
        vec![literal]
    } else {
        // Keep family/given boundaries even when Name::display joins CJK names.
        [
            &name.non_dropping_particle,
            &name.family,
            &name.given,
            &name.dropping_particle,
            &name.suffix,
        ]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect()
    };
    reading(
        parts
            .iter()
            .enumerate()
            .flat_map(|(i, part)| std::iter::once(' ').take(usize::from(i > 0)).chain(part.chars())),
    )
}

/// Query terms use the same reading as written names.
pub(super) fn reading(text: impl Iterator<Item = char>) -> Option<String> {
    let chars: Vec<char> = text
        .nfkc()
        .map(|c| match c {
            '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .take(257)
        .collect();
    if chars.len() > 256 {
        return None;
    }
    let mut words = chars
        .split(|c| c.is_whitespace() || *c == '・')
        .filter(|word| !word.is_empty());
    let first = words.next()?;
    let read_word: fn(&[char]) -> Option<String> = if matches!(first[0], '가'..='힣') {
        hangul
    } else if is_greek(first[0]) {
        greek
    } else {
        kana
    };
    let words = std::iter::once(first)
        .chain(words)
        .map(read_word)
        .collect::<Option<Vec<_>>>()?;
    let alias = super::normalize(&words.join(" "));
    (!alias.is_empty()).then_some(alias)
}

fn is_greek(c: char) -> bool {
    matches!(c, '\u{0386}'..='\u{03CE}' | '\u{1F00}'..='\u{1FFC}')
}

/// Modern Greek in the usual Latin spelling of names (ELOT 743 without its
/// accents): Παπαδόπουλος as papadopoulos, Θεοδωρίδης as theodoridis.
fn greek(chars: &[char]) -> Option<String> {
    let letters: Vec<char> = chars
        .iter()
        .collect::<String>()
        .nfd()
        .filter(|c| !matches!(c, '\u{0300}'..='\u{036F}'))
        .flat_map(char::to_lowercase)
        .collect();
    let mut out = String::new();
    for (i, &c) in letters.iter().enumerate() {
        let before = i.checked_sub(1).map(|at| letters[at]);
        out.push_str(match c {
            'α' => "a",
            'β' => "v",
            'γ' => "g",
            'δ' => "d",
            'ε' => "e",
            'ζ' => "z",
            'η' | 'ι' => "i",
            'θ' => "th",
            'κ' => "k",
            'λ' => "l",
            'μ' => "m",
            'ν' => "n",
            'ξ' => "x",
            'ο' | 'ω' => "o",
            'π' => "p",
            'ρ' => "r",
            'σ' | 'ς' => "s",
            'τ' => "t",
            // ου is ou; αυ and ευ are av and ev; υ alone is y.
            'υ' if before == Some('ο') => "u",
            'υ' if matches!(before, Some('α' | 'ε')) => "v",
            'υ' => "y",
            'φ' => "f",
            'χ' => "ch",
            'ψ' => "ps",
            _ => return None,
        });
    }
    Some(out)
}

/// Orthographic Hepburn with explicit vowels and n' before a vowel or y.
fn kana(chars: &[char]) -> Option<String> {
    // U+3041..U+3096, including empty entries for unsupported small kana.
    const KANA: [&str; 86] = [
        "", "a", "", "i", "", "u", "", "e", "", "o", "ka", "ga", "ki", "gi", "ku", "gu", "ke", "ge", "ko", "go", "sa",
        "za", "shi", "ji", "su", "zu", "se", "ze", "so", "zo", "ta", "da", "chi", "ji", "", "tsu", "zu", "te", "de",
        "to", "do", "na", "ni", "nu", "ne", "no", "ha", "ba", "pa", "hi", "bi", "pi", "fu", "bu", "pu", "he", "be",
        "pe", "ho", "bo", "po", "ma", "mi", "mu", "me", "mo", "", "ya", "", "yu", "", "yo", "ra", "ri", "ru", "re",
        "ro", "", "wa", "wi", "we", "wo", "n", "vu", "", "",
    ];
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let doubled = chars[i] == 'っ';
        i += usize::from(doubled);
        let c = *chars.get(i)?;
        if c == 'ー' && !doubled {
            let vowel = out
                .chars()
                .last()
                .filter(|c| matches!(c, 'a' | 'i' | 'u' | 'e' | 'o'))?;
            out.push(vowel);
            i += 1;
            continue;
        }
        let mut syllable = *KANA.get((c as usize).checked_sub('ぁ' as usize)?)?;
        if syllable.is_empty() {
            return None;
        }
        let contracted = match chars.get(i + 1) {
            Some('ゃ') => Some('a'),
            Some('ゅ') => Some('u'),
            Some('ょ') => Some('o'),
            _ => None,
        };
        if contracted.is_some() {
            syllable = match syllable {
                "ki" => "ky",
                "gi" => "gy",
                "shi" => "sh",
                "ji" => "j",
                "chi" => "ch",
                "ni" => "ny",
                "hi" => "hy",
                "bi" => "by",
                "pi" => "py",
                "mi" => "my",
                "ri" => "ry",
                _ => return None,
            };
        }
        if doubled {
            out.push(match syllable.as_bytes()[0] {
                b'k' => 'k',
                b's' => 's',
                b't' | b'c' => 't',
                b'p' => 'p',
                _ => return None,
            });
        }
        out.push_str(syllable);
        if let Some(vowel) = contracted {
            out.push(vowel);
            i += 1;
        } else if c == 'ん'
            && matches!(
                chars.get(i + 1),
                Some('あ' | 'い' | 'う' | 'え' | 'お' | 'や' | 'ゆ' | 'よ')
            )
        {
            out.push('\'');
        }
        i += 1;
    }
    Some(out)
}

/// Read modern Hangul syllables separately, using Revised Romanization
/// spellings and the ordinary syllable-final sounds.
fn hangul(chars: &[char]) -> Option<String> {
    // Unicode orders syllables by initial consonant, vowel, then final consonant.
    const INITIAL: [&str; 19] = [
        "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h",
    ];
    const VOWEL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu",
        "eu", "ui", "i",
    ];
    const FINAL: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng",
        "t", "t", "k", "t", "p", "t",
    ];
    let mut out = String::new();
    for &c in chars {
        let syllable = (c as usize).checked_sub('가' as usize)?;
        let vowel = syllable / FINAL.len();
        out.push_str(INITIAL.get(vowel / VOWEL.len())?);
        out.push_str(VOWEL[vowel % VOWEL.len()]);
        out.push_str(FINAL[syllable % FINAL.len()]);
    }
    Some(out)
}
