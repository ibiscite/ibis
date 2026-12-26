//! Source-neutral names, dates and plain-text helpers shared by sources and search.

/// A name, split the way CSL expects. Organizations use `literal`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Name {
    pub family: Option<String>,
    pub given: Option<String>,
    /// Particle that is dropped when sorting, e.g. BibTeX's "van der".
    pub dropping_particle: Option<String>,
    /// Particle that stays with the family name, e.g. "de" in "de Gaulle" for some styles.
    pub non_dropping_particle: Option<String>,
    pub suffix: Option<String>,
    /// A name that must not be split, such as an organization.
    pub literal: Option<String>,
}

/// Marker for a truncated author list ("and others" in BibTeX).
pub const OTHERS: &str = "others";

impl Name {
    /// A literal name.
    pub fn literal(text: &str) -> Self {
        Name {
            literal: Some(text.to_string()),
            ..Name::default()
        }
    }

    /// True for the "and others" marker of a truncated author list.
    pub fn is_others(&self) -> bool {
        self.literal.as_deref() == Some(OTHERS)
    }

    /// Name in natural reading order: "given particle family suffix", family
    /// name first with no space for Chinese, Japanese and Korean names, and
    /// "et al." for a truncated list.
    /// Reads a CSL name; parts that are missing or not text stay empty.
    pub fn from_csl(value: &serde_json::Value) -> Self {
        let text = |name| value.get(name).and_then(serde_json::Value::as_str).map(str::to_owned);
        Self {
            family: text("family"),
            given: text("given"),
            literal: text("literal"),
            dropping_particle: text("dropping-particle"),
            non_dropping_particle: text("non-dropping-particle"),
            suffix: text("suffix"),
        }
    }

    pub fn display(&self) -> String {
        if self.is_others() {
            return "et al.".to_string();
        }
        if let Some(literal) = &self.literal {
            return literal.clone();
        }
        let is_cjk = |s: &Option<String>| s.as_deref().is_some_and(|s| s.chars().any(is_cjk_char));
        if is_cjk(&self.family) && (self.given.is_none() || is_cjk(&self.given)) {
            return [&self.family, &self.given]
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
        }
        [
            &self.given,
            &self.dropping_particle,
            &self.non_dropping_particle,
            &self.family,
            &self.suffix,
        ]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(" ")
    }
}

pub(crate) fn is_cjk_char(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{11ff}'   // Hangul Jamo (including canonically decomposed syllables)
        | '\u{3040}'..='\u{30ff}' // Hiragana, Katakana
        | '\u{3400}'..='\u{4dbf}' // CJK Extension A
        | '\u{4e00}'..='\u{9fff}' // CJK Unified Ideographs
        | '\u{ac00}'..='\u{d7af}' // Hangul syllables
        | '\u{f900}'..='\u{faff}' // CJK Compatibility Ideographs
        | '\u{20000}'..='\u{2fa1f}')
}

/// A calendar date with optional month and day (1-based).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartialDate {
    pub year: i32,
    pub month: Option<u8>,
    pub day: Option<u8>,
}

impl PartialDate {
    pub fn year(year: i32) -> Self {
        PartialDate {
            year,
            month: None,
            day: None,
        }
    }
}

/// A publication date: a single date or a range, possibly approximate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Issued {
    pub start: PartialDate,
    pub end: Option<PartialDate>,
    pub circa: bool,
}

/// Characters that hide text or change how a person sees it: controls other than
/// line breaks and tabs, direction overrides and isolates, invisible formatting
/// marks, and plane 14, whose tag characters spell out text no one can see.
pub fn is_hidden(character: char) -> bool {
    (character.is_control() && !matches!(character, '\n' | '\t'))
        || matches!(character,
            '\u{202a}'..='\u{202e}'
            | '\u{2066}'..='\u{2069}'
            | '\u{2060}'..='\u{2064}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}')
}

/// A MIME type and subtype in registered-name syntax, with no parameters or
/// surrounding whitespace. File-field shorthand is normalized by its source.
pub fn is_media_type(text: &str) -> bool {
    if text.len() > 255 {
        return false;
    }
    let Some((kind, subtype)) = text.split_once('/') else {
        return false;
    };
    fn token(text: &str) -> bool {
        (1..=127).contains(&text.len())
            && text.as_bytes()[0].is_ascii_alphanumeric()
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"!#$&-^_.+".contains(&byte))
    }
    token(kind) && token(subtype)
}

/// Whether a name ends as an organisation's does, so it is never split.
pub fn names_a_group(name: &str) -> bool {
    const ENDINGS: &[&str] = &[
        "organization",
        "organisation",
        "collaboration",
        "consortium",
        "institute",
        "laboratory",
        "laboratories",
        "hospital",
        "university",
        "foundation",
        "association",
        "group",
        "team",
        "society",
        "council",
        "committee",
        "commission",
        "agency",
        "ministry",
        "department",
        "company",
        "corporation",
        "inc",
        "ltd",
    ];
    let last = name.split_whitespace().next_back().unwrap_or_default();
    ENDINGS.contains(&last.trim_end_matches(['.', ',']).to_ascii_lowercase().as_str())
}

/// A note or an abstract as it reads: without the tags Zotero and publishers write, a line for each
/// paragraph. Any other `<` stays, as in `p<0.05`.
pub fn reading_text(html: &str) -> String {
    const LINES: [&str; 16] = [
        "p",
        "div",
        "br",
        "li",
        "ul",
        "ol",
        "blockquote",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "tr",
        "title",
        "sec",
    ];
    const INSIDE: [&str; 9] = ["a", "strong", "em", "u", "s", "code", "img", "td", "th"];
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let tag = rest.find('>').map(|end| (&rest[1..end], &rest[end + 1..]));
        let known = tag.and_then(|(tag, after)| {
            let name = tag.trim_start_matches('/').split([' ', '\n', '/']).next()?;
            let name = name.to_ascii_lowercase();
            let name = name.strip_prefix("jats:").unwrap_or(&name);
            let line = LINES.contains(&name);
            (line || INSIDE.contains(&name)).then_some((line, after))
        });
        match known {
            Some((line, after)) => {
                if line {
                    out.push('\n');
                }
                rest = after;
            }
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    strip_markup(&out).trim().to_owned()
}

/// Remove CSL rich-text tags and decode the entities used to escape text.
/// Markup is the tag set the formatter recognises (`crates/ibis-csl/src/bridge.js`);
/// any other `<`, as in `p<0.05`, is text. Citeproc also prints an unbalanced tag
/// as text, which is not mirrored here, so `a<b>c` reads `ac`.
pub fn strip_markup(rich: &str) -> String {
    crate::citable::text::decode_entities(&without_tags(rich, false))
}

// Some exports escape the formatting tags themselves. Only interpret paired
// display tags after decoding, and never decode the title twice.
pub(crate) fn display_title(rich: &str) -> String {
    let text = strip_markup(rich);
    if text.contains("</") {
        without_tags(&text, true)
    } else {
        text
    }
}

fn without_tags(rich: &str, paired: bool) -> String {
    let mut out = String::with_capacity(rich.len());
    let mut rest = rich;
    let mut closings = None;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        match rich_text_tag_len(rest).filter(|_| !paired).or_else(|| {
            let (tag, length) = display_tag(rest)?;
            if !tag.starts_with('/') {
                // Keep literal comparisons like A<B>C and unmatched <I>.
                let ends = closings.get_or_insert_with(|| {
                    let mut ends = std::collections::HashMap::new();
                    for (at, _) in rich.match_indices('<') {
                        if let Some((name, _)) = display_tag(&rich[at..])
                            && let Some(name) = name.strip_prefix('/')
                        {
                            ends.insert(name.to_owned(), at);
                        }
                    }
                    ends
                });
                if *ends.get(&tag)? <= rich.len() - rest.len() {
                    return None;
                }
            }
            Some(length)
        }) {
            Some(length) => rest = &rest[length..],
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

// Accept spelling variants for display only. Citation markup stays as supplied.
fn display_tag(text: &str) -> Option<(String, usize)> {
    let end = text.bytes().take(MAX_TAG_ATTRIBUTES).position(|b| b == b'>')?;
    let body = text[1..end].trim();
    let mut tag = if let Some(name) = body.strip_prefix('/') {
        format!("/{}", name.trim_start())
    } else {
        body.to_owned()
    };
    tag.make_ascii_lowercase();
    let canonical = if let Some((attribute, value)) = tag.split_once('=') {
        format!("<{}={}>", attribute.trim_end(), value.trim_start())
    } else {
        format!("<{tag}>")
    };
    if rich_text_tag_len(&canonical)? != canonical.len() {
        return None;
    }
    tag.truncate(tag.split_whitespace().next()?.len());
    Some((tag, end + 1))
}

/// How far a span's attributes are searched for its `>`, so hostile text stays linear.
const MAX_TAG_ATTRIBUTES: usize = 256;

/// Split a literal tag's name (including any leading slash) from its tail.
/// Recognizing its syntax does not make it supported rich-text formatting.
pub(crate) fn markup_tag(text: &str) -> Option<(&str, &str)> {
    let body = text.strip_prefix('<')?;
    let name = body.strip_prefix('/').unwrap_or(body);
    let length = name.bytes().take_while(u8::is_ascii_alphabetic).count();
    if length == 0 {
        return None;
    }
    Some(body.split_at(body.len() - name.len() + length))
}

/// The length of the rich-text tag `text` starts with, if it starts with one.
pub(crate) fn rich_text_tag_len(text: &str) -> Option<usize> {
    const PLAIN: [&str; 11] = [
        "<i>", "</i>", "<b>", "</b>", "<sc>", "</sc>", "<sub>", "</sub>", "<sup>", "</sup>", "</span>",
    ];
    if let Some(tag) = PLAIN.iter().find(|tag| text.starts_with(**tag)) {
        return Some(tag.len());
    }
    let (name, after_name) = markup_tag(text)?;
    if name != "span" {
        return None;
    }
    let attribute = after_name.trim_start();
    if attribute.len() == after_name.len() {
        return None;
    }
    let after_value = attribute
        .strip_prefix("class=\"no")
        .and_then(|value| value.strip_prefix("case\"").or_else(|| value.strip_prefix("decor\"")))
        .or_else(|| {
            let value = attribute.strip_prefix("style=\"font-variant:")?.trim_start();
            let value = value.strip_prefix("small-caps")?;
            value.strip_prefix(';').unwrap_or(value).strip_prefix('"')
        })?;
    let end = after_value
        .bytes()
        .take(MAX_TAG_ATTRIBUTES)
        .position(|byte| byte == b'>')?;
    Some(text.len() - after_value.len() + end + 1)
}

#[cfg(test)]
mod tests {
    use super::{reading_text, strip_markup};

    #[test]
    fn a_note_or_an_abstract_reads_without_its_tags() {
        for (html, text) in [
            (
                "<div data-schema-version=\"8\"><p>Ask <strong>Marsh</strong>.</p></div>",
                "Ask Marsh.",
            ),
            (
                "<jats:title>Aims</jats:title><jats:p>Tides &amp; sand</jats:p>",
                "Aims\n\nTides & sand",
            ),
            ("if p<0.05 and a < b > c", "if p<0.05 and a < b > c"),
            ("<i>Larus</i> nests", "Larus nests"),
            ("an end <", "an end <"),
        ] {
            assert_eq!(reading_text(html), text);
        }
    }

    #[test]
    fn display_titles_accept_mixed_case_and_spaced_tags() {
        for tag in [
            "<i>海の鳥</i>",
            "<I >海の鳥</i >",
            "< I >海の鳥< / I >",
            "<SPAN CLASS=\"nocase\">海の鳥</SPAN>",
        ] {
            assert_eq!(
                strip_markup(&format!("Two birds {tag} p < 0.05")),
                "Two birds 海の鳥 p < 0.05"
            );
        }
    }

    #[test]
    fn strip_markup_removes_tags_and_decodes_entities() {
        assert_eq!(strip_markup("<i>Q</i> &amp; A"), "Q & A");
        assert_eq!(strip_markup("a &lt;b&gt; &quot;c&quot;"), "a <b> \"c\"");
        // Double-escaped text decodes exactly one level.
        assert_eq!(strip_markup("&amp;lt;x&amp;gt;"), "&lt;x&gt;");
        assert_eq!(strip_markup("&amp;amp;"), "&amp;");
        assert_eq!(strip_markup("&unknown; & <"), "&unknown; & <");
        assert_eq!(strip_markup(""), "");
    }

    #[test]
    fn only_tags_the_formatter_reads_are_markup() {
        assert_eq!(strip_markup("Effect of p<0.05 on tides"), "Effect of p<0.05 on tides");
        assert_eq!(strip_markup("a < b > c"), "a < b > c");
        for literal in [
            "<foo>bar</foo>",
            "Why A<B>C matters",
            "<span>x",
            "<span class=\"math\">x",
            "<I>x",
        ] {
            assert_eq!(strip_markup(literal), literal);
        }
        assert_eq!(
            strip_markup("<span class=\"nocase\">iPhone</span> and <sup>2</sup>H <sc>Ab</sc>"),
            "iPhone and 2H Ab"
        );
        for spelled in [
            "<span  class=\"nocase\">x</span>",
            "<span\tclass=\"nodecor\">x</span>",
            "<span class=\"nocase\" data-origin=\"invented\">x</span>",
            "<span style=\"font-variant:small-caps;\">x</span>",
            "<span style=\"font-variant: small-caps\">x</span>",
        ] {
            assert_eq!(strip_markup(spelled), "x", "{spelled}");
        }
        // A tag that never closes is text, even repeated many times.
        let unclosed = "<span class=\"nocase\"".repeat(10_000);
        assert_eq!(strip_markup(&unclosed), unclosed);
        // A long run of `<` stays linear and literal.
        assert_eq!(strip_markup(&"<".repeat(100_000)), "<".repeat(100_000));
    }
}
