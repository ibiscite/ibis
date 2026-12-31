//! BibTeX built only from share-safe CSL metadata. Every field is literal text;
//! only this writer supplies entry syntax and TeX commands.
use std::io::{self, Write};

use unicode_normalization::UnicodeNormalization;

use crate::{
    citable::{CitableFields, TextPart, Verbatim},
    model::OTHERS,
};
use serde_json::Value;

pub(super) fn valid_key(key: &str) -> bool {
    Verbatim::key(key).is_some()
}

/// `key` was checked by the catalogue resolver.
/// Stream to the caller's bounded destination, including while escaping.
pub(super) fn write_entry(out: &mut impl Write, key: &str, fields: &CitableFields, classic: bool) -> io::Result<()> {
    let key = Verbatim::key(key).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid BibTeX key"))?;
    let identifiers = fields.identifiers();
    let names = fields;
    let rich_fields = fields.rich_text();
    let fields = fields.plain();
    let item_type = fields.get("type").and_then(Value::as_str).unwrap_or_default();
    let kind = match item_type {
        "article-journal" | "article-magazine" | "article-newspaper" => "article",
        "book" => "book",
        "chapter" => "incollection",
        "paper-conference" => "inproceedings",
        "thesis" if classic => "phdthesis",
        "thesis" => "thesis",
        "report" if classic => "techreport",
        "report" => "report",
        "webpage" | "post-weblog" | "post" if !classic => "online",
        "motion_picture" if !classic => "video",
        "broadcast" if !classic && fields.get("medium").and_then(Value::as_str) == Some("Video") => "video",
        "broadcast" | "song" if !classic => "audio",
        "legal_case" if !classic => "jurisdiction",
        "legislation" | "bill" if !classic => "legislation",
        "dataset" if !classic => "dataset",
        "software" if !classic => "software",
        "patent" if !classic => "patent",
        "manuscript" => "unpublished",
        _ => "misc",
    };
    write!(out, "@{kind}{{")?;
    verbatim(out, &key)?;
    out.write_all(b",\n")?;
    for (csl, bib) in [
        ("title", "title"),
        ("title-short", "shorttitle"),
        (
            "container-title",
            if matches!(kind, "incollection" | "inproceedings") {
                "booktitle"
            } else if classic {
                "journal"
            } else {
                "journaltitle"
            },
        ),
        ("container-title-short", "shortjournal"),
        (
            "publisher",
            match kind {
                "phdthesis" => "school",
                "techreport" | "report" | "thesis" => "institution",
                _ => "publisher",
            },
        ),
        ("publisher-place", if classic { "address" } else { "location" }),
        ("collection-title", "series"),
        ("volume", "volume"),
        ("issue", if kind == "article" { "number" } else { "issue" }),
        ("number", "number"),
        ("page", "pages"),
        ("edition", "edition"),
        ("abstract", "abstract"),
        ("keyword", "keywords"),
        ("language", "langid"),
        ("genre", "type"),
        ("version", "version"),
        ("source", "librarycatalog"),
        ("event-title", "eventtitle"),
        ("section", "section"),
        ("authority", "authority"),
        ("jurisdiction", "jurisdiction"),
        ("medium", "medium"),
        ("dimensions", "duration"),
    ] {
        // An article's issue already owns BibTeX's number field.
        if csl == "number" && kind == "article" && fields.contains_key("issue") {
            continue;
        }
        if let Some(value) = fields.get(csl) {
            match value {
                Value::String(text)
                    if matches!(
                        csl,
                        "title" | "title-short" | "container-title" | "container-title-short"
                    ) =>
                {
                    write!(out, "  {bib} = {{")?;
                    if let Some(parts) = rich_fields.get(csl) {
                        rich(out, parts, classic)?;
                    } else {
                        escape(out, text, classic)?;
                    }
                    out.write_all(b"},\n")?;
                }
                Value::String(text) if csl == "page" => {
                    write!(out, "  {bib} = {{")?;
                    pages(out, text, classic)?;
                    out.write_all(b"},\n")?;
                }
                Value::String(text) => field(out, bib, text, classic)?,
                Value::Number(number) => field(out, bib, &number.to_string(), classic)?,
                _ => {}
            }
        }
    }
    for (csl, bib) in [
        ("DOI", "doi"),
        ("URL", "url"),
        ("ISBN", "isbn"),
        ("ISSN", "issn"),
        ("PMID", "pmid"),
        ("PMCID", "pmcid"),
        ("wikidata", "wikidata"),
    ] {
        if let Some(value) = identifiers.get(csl) {
            // Only biblatex's `doi` and `url` are verbatim fields; an ISBN or
            // ISSN is typeset as text, so `_` in one would stop LaTeX.
            if matches!(bib, "doi" | "url") {
                write!(out, "  {bib} = {{")?;
                verbatim(out, value)?;
                out.write_all(b"},\n")?;
            } else {
                field(out, bib, value.as_str(), classic)?;
            }
        }
    }
    let subtype = match item_type {
        "article-newspaper" => Some("newspaper"),
        "article-magazine" => Some("magazine"),
        "post-weblog" | "post" | "broadcast" | "bill" => Some(item_type),
        "webpage" | "motion_picture" | "song" | "legal_case" | "legislation" if classic => Some(item_type),
        _ => None,
    };
    if let Some(subtype) = subtype {
        field(out, "entrysubtype", subtype, classic)?;
    }
    for (csl, bib) in [
        ("author", "author"),
        ("editor", "editor"),
        ("translator", "translator"),
        ("director", "director"),
        ("host", "host"),
        ("container-author", "bookauthor"),
    ] {
        if !names.names(csl).is_empty() {
            write!(out, "  {bib} = {{")?;
            for (index, name) in names.names(csl).iter().enumerate() {
                if index > 0 {
                    out.write_all(b" and ")?;
                }
                let suffix = name.suffix.as_deref().unwrap_or_default();
                let (family, given, prefix) = name.bibtex_parts();
                let literal = name.literal.as_deref().filter(|s| !s.is_empty());
                // A single name stays whole. A leading comma for a missing
                // family name also makes Biber's name parser abort.
                let single_name = family.trim().is_empty() && prefix.is_none() && suffix.is_empty();
                if name.literal.as_deref() == Some(OTHERS) {
                    // In braces it would be a person of that name.
                    out.write_all(OTHERS.as_bytes())?;
                } else if let Some(literal) =
                    literal.or_else(|| (single_name && !given.trim().is_empty()).then_some(given))
                {
                    out.write_all(b"{")?;
                    escape(out, literal, classic)?;
                    out.write_all(b"}")?;
                } else {
                    if let Some((prefix, _)) = prefix.filter(|_| classic) {
                        // Classic BibTeX reads a lower-case prefix as the von part.
                        plain_name_part(out, &format!("{prefix} {family}"), false, classic)?;
                        out.write_all(b", ")?;
                        if !suffix.is_empty() {
                            plain_name_part(out, suffix, false, classic)?;
                            out.write_all(b", ")?;
                        }
                        plain_name_part(out, given, false, classic)?;
                    } else if let Some((prefix, use_prefix)) = prefix {
                        // Extended names retain whether the prefix belongs
                        // to the family name, without trusting delimiters.
                        out.write_all(b"family={")?;
                        name_part(out, &family, classic)?;
                        out.write_all(b"}, given={")?;
                        name_part(out, given, classic)?;
                        out.write_all(b"}, prefix={")?;
                        name_part(out, prefix, classic)?;
                        write!(out, "}}, useprefix={use_prefix}")?;
                        if !suffix.is_empty() {
                            out.write_all(b", suffix={")?;
                            name_part(out, suffix, classic)?;
                            out.write_all(b"}")?;
                        }
                    } else {
                        // Biber needs each part braced when the suffix contains a comma.
                        let protect_parts = suffix.contains(',');
                        let particle = family
                            .split_whitespace()
                            .any(|word| word.starts_with(char::is_lowercase));
                        plain_name_part(out, &family, protect_parts || particle || family == "others", classic)?;
                        if !suffix.is_empty() {
                            out.write_all(b", ")?;
                            plain_name_part(out, suffix, false, classic)?;
                        }
                        if !given.trim().is_empty() || !suffix.is_empty() {
                            out.write_all(b", ")?;
                            plain_name_part(out, given, protect_parts, classic)?;
                        }
                    }
                }
            }
            out.write_all(b"},\n")?;
        }
    }
    for (csl, bib) in [
        ("issued", "date"),
        ("accessed", "urldate"),
        ("original-date", "origdate"),
        ("event-date", "eventdate"),
    ] {
        if let Some(date) = fields.get(csl) {
            let read = date
                .get("raw")
                .and_then(Value::as_str)
                .filter(|_| date.get("date-parts").is_none());
            let read = read.map(crate::dates::from_raw);
            let date = read.as_ref().unwrap_or(date);
            if classic
                && csl == "issued"
                && let Some(year) = date.pointer("/date-parts/0/0").and_then(Value::as_i64)
            {
                // A bare "-44" is printed as it stands, and biblatex reads it as 45 BC.
                let year = if year < 0 {
                    format!("{} BC", -year)
                } else {
                    year.to_string()
                };
                field(out, "year", &year, classic)?;
                if let Some(month) = date.pointer("/date-parts/0/1").and_then(Value::as_u64) {
                    field(out, "month", &month.to_string(), classic)?;
                }
                if date.pointer("/date-parts/0/2").is_none()
                    && date.pointer("/date-parts/1").is_none()
                    && date.get("circa").and_then(Value::as_bool) != Some(true)
                {
                    continue;
                }
            }
            if let Some(parts) = date.get("date-parts").and_then(Value::as_array) {
                write!(out, "  {bib} = {{")?;
                for (index, date) in parts.iter().filter_map(Value::as_array).enumerate() {
                    if index > 0 {
                        out.write_all(b"/")?;
                    }
                    for (index, number) in date.iter().filter_map(Value::as_i64).enumerate() {
                        if index == 0 {
                            iso_year(out, number)?;
                        } else {
                            write!(out, "-{number:02}")?;
                        }
                    }
                }
                if date.get("circa").and_then(Value::as_bool) == Some(true) {
                    out.write_all(b"~")?;
                }
                out.write_all(b"},\n")?;
            } else if let Some(text) = date.get("literal").and_then(Value::as_str) {
                field(out, if csl == "issued" { "year" } else { bib }, text, classic)?;
            }
        }
    }
    out.write_all(b"}")
}

/// A CSL year as biblatex reads it. CSL counts years before the common era
/// as Zotero and citeproc-js do, with no year zero (-44 is 44 BC); biblatex
/// reads ISO 8601's astronomical years, in which 44 BC is -0043.
fn iso_year(out: &mut impl Write, year: i64) -> io::Result<()> {
    match year {
        ..-1 => write!(out, "-{:04}", -(year + 1)),
        -1 => out.write_all(b"0000"),
        year => write!(out, "{year:04}"),
    }
}

/// One part of an extended name. Biber 2.19 never finishes reading a part
/// that holds a double quote, even braced or as `\textquotedbl`, so the quote
/// is written as its character code, which Biber leaves alone.
fn name_part(out: &mut impl Write, text: &str, classic: bool) -> io::Result<()> {
    for (index, piece) in text.split('"').enumerate() {
        if index > 0 {
            out.write_all(b"\\symbol{34}")?;
        }
        escape(out, piece, classic)?;
    }
    Ok(())
}

fn plain_name_part(out: &mut impl Write, text: &str, protect: bool, classic: bool) -> io::Result<()> {
    let protect =
        protect || text.contains([',', '=']) || text.split_whitespace().any(|word| word.eq_ignore_ascii_case("and"));
    if protect {
        out.write_all(b"{")?;
    }
    escape(out, text, classic)?;
    if protect {
        out.write_all(b"}")?;
    }
    Ok(())
}

fn field(out: &mut impl Write, name: &str, text: &str, classic: bool) -> io::Result<()> {
    write!(out, "  {name} = {{")?;
    escape(out, text, classic)?;
    out.write_all(b"},\n")
}

/// Page ranges take TeX's own range dash, `43--50`. Other text stays as it is.
fn pages(out: &mut impl Write, text: &str, classic: bool) -> io::Result<()> {
    for (i, part) in text.split(',').enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        let Some((start, end)) = crate::ris::page_range(part) else {
            escape(out, part, classic)?;
            continue;
        };
        let space = if i > 0 { " " } else { "" };
        write!(out, "{space}{start}--{end}")?;
    }
    Ok(())
}

fn verbatim(out: &mut impl Write, value: &Verbatim) -> io::Result<()> {
    out.write_all(value.as_str().as_bytes())
}

/// `classic` writes characters outside ASCII as TeX commands, for BibTeX and pdfLaTeX.
fn escape(out: &mut impl Write, text: &str, classic: bool) -> io::Result<()> {
    let mut last = ' ';
    for c in text.chars() {
        let repeated = c == last;
        last = c;
        match c {
            '\\' => out.write_all(b"\\textbackslash{}")?,
            '{' => out.write_all(b"\\textbraceleft{}")?,
            '}' => out.write_all(b"\\textbraceright{}")?,
            '~' => out.write_all(b"\\textasciitilde{}")?,
            '^' => out.write_all(b"\\textasciicircum{}")?,
            '#' | '$' | '%' | '&' | '_' => write!(out, "\\{c}")?,
            // TeX draws two in a row as a dash or a quotation mark. One alone is itself.
            '-' | '\'' if repeated => write!(out, "{{{c}}}")?,
            '`' => out.write_all(b"\\textasciigrave{}")?,
            // Control characters have no bibliographic meaning and must not
            // create a new physical entry or TeX input line.
            c if c.is_control() => out.write_all(b" ")?,
            c if classic && !c.is_ascii() => classic_char(out, c)?,
            c => out.write_all(c.encode_utf8(&mut [0; 4]).as_bytes())?,
        }
    }
    Ok(())
}

/// Recognize only CSL's trusted formatting. Everything else, including TeX
/// commands and unknown tags, goes through literal escaping. A stack supplies
/// balanced writer-owned groups even for malformed source markup.
fn rich(out: &mut impl Write, parts: &[TextPart], classic: bool) -> io::Result<()> {
    const TAGS: [(&str, &str, &str); 7] = [
        ("<i>", "</i>", "\\textit{"),
        ("<b>", "</b>", "\\textbf{"),
        ("<sup>", "</sup>", "\\textsuperscript{"),
        ("<sub>", "</sub>", "\\textsubscript{"),
        ("<sc>", "</sc>", "\\textsc{"),
        ("<span class=\"nocase\">", "</span>", "{"),
        ("<span style=\"font-variant:small-caps;\">", "</span>", "\\textsc{"),
    ];
    let mut closes: Vec<&str> = Vec::new();
    for part in parts {
        let TextPart::Markup(tag) = part else {
            if let TextPart::Text(text) = part {
                escape(out, text, classic)?;
            }
            continue;
        };
        if closes.last().is_some_and(|close| tag == close) {
            out.write_all(b"}")?;
            closes.pop();
        } else if let Some((_, close, tex)) = TAGS.iter().find(|(open, _, _)| closes.len() < 64 && tag == open) {
            out.write_all(tex.as_bytes())?;
            closes.push(*close);
        } else {
            escape(out, tag, classic)?;
        }
    }
    for _ in closes {
        out.write_all(b"}")?;
    }
    Ok(())
}

/// One character outside ASCII as classic BibTeX and pdfLaTeX read it: maths
/// and Greek as `\ensuremath` commands, accents as TeX accents, dashes and
/// quotes as TeX ligatures. Other scripts are written as they are.
fn classic_char(out: &mut impl Write, c: char) -> io::Result<()> {
    // Greek is written without its accents, which maths mode has no place for.
    let c = match std::iter::once(c).nfd().next() {
        Some(base @ ('\u{0391}'..='\u{03C9}')) => base,
        _ => c,
    };
    let maths = match c {
        'α' => "alpha",
        'β' => "beta",
        'γ' => "gamma",
        'δ' => "delta",
        'ε' => "epsilon",
        'ϵ' => "epsilon",
        'ζ' => "zeta",
        'η' => "eta",
        'θ' => "theta",
        'ϑ' => "vartheta",
        'ι' => "iota",
        'κ' => "kappa",
        'λ' => "lambda",
        'μ' | 'µ' => "mu",
        'ν' => "nu",
        'ξ' => "xi",
        'π' => "pi",
        'ρ' => "rho",
        'σ' => "sigma",
        'ς' => "varsigma",
        'τ' => "tau",
        'υ' => "upsilon",
        'φ' => "phi",
        'ϕ' => "phi",
        'χ' => "chi",
        'ψ' => "psi",
        'ω' => "omega",
        'Γ' => "Gamma",
        'Δ' => "Delta",
        'Θ' => "Theta",
        'Λ' => "Lambda",
        'Ξ' => "Xi",
        'Π' => "Pi",
        'Σ' => "Sigma",
        'Υ' => "Upsilon",
        'Φ' => "Phi",
        'Ψ' => "Psi",
        'Ω' => "Omega",
        '∑' => "sum",
        '∏' => "prod",
        '∫' => "int",
        '∞' => "infty",
        '±' => "pm",
        '∓' => "mp",
        '×' => "times",
        '÷' => "div",
        '·' | '⋅' => "cdot",
        '≤' => "leq",
        '≥' => "geq",
        '≠' => "neq",
        '≈' => "approx",
        '≡' => "equiv",
        '∼' => "sim",
        '∝' => "propto",
        '→' => "rightarrow",
        '←' => "leftarrow",
        '↔' => "leftrightarrow",
        '⇒' => "Rightarrow",
        '∂' => "partial",
        '∇' => "nabla",
        '√' => "surd",
        '∈' => "in",
        '∉' => "notin",
        '⊂' => "subset",
        '⊆' => "subseteq",
        '∪' => "cup",
        '∩' => "cap",
        '∀' => "forall",
        '∃' => "exists",
        '∅' => "emptyset",
        '°' => "^\\circ",
        '′' => "prime",
        // Capitals written as Latin letters, and omicron.
        'Α' => "mathrm{A}",
        'Β' => "mathrm{B}",
        'Ε' => "mathrm{E}",
        'Ζ' => "mathrm{Z}",
        'Η' => "mathrm{H}",
        'Ι' => "mathrm{I}",
        'Κ' => "mathrm{K}",
        'Μ' => "mathrm{M}",
        'Ν' => "mathrm{N}",
        'Ο' => "mathrm{O}",
        'Ρ' => "mathrm{P}",
        'Τ' => "mathrm{T}",
        'Χ' => "mathrm{X}",
        'ο' => "mathit{o}",
        _ => "",
    };
    if !maths.is_empty() {
        let space = if maths.starts_with('^') { "" } else { "\\" };
        return write!(out, "{{\\ensuremath{{{space}{maths}}}}}");
    }
    let text = match c {
        '–' => "--",
        '—' => "---",
        '‘' => "`",
        '’' => "'",
        '“' => "``",
        '”' => "''",
        '…' => "\\ldots{}",
        '\u{a0}' => "~",
        'ß' => "{\\ss}",
        'æ' => "{\\ae}",
        'Æ' => "{\\AE}",
        'œ' => "{\\oe}",
        'Œ' => "{\\OE}",
        'ø' => "{\\o}",
        'Ø' => "{\\O}",
        'ł' => "{\\l}",
        'Ł' => "{\\L}",
        'ı' => "{\\i}",
        'đ' => "{\\dj}",
        _ => "",
    };
    if !text.is_empty() {
        return out.write_all(text.as_bytes());
    }
    // A letter with one accent, such as Ü or č, as `{\"U}` or `{\v{c}}`.
    let mut parts = std::iter::once(c).nfd();
    if let (Some(letter), Some(mark), None) = (parts.next(), parts.next(), parts.next())
        && letter.is_ascii_alphabetic()
    {
        let (accent, symbol) = match mark {
            '\u{300}' => ("`", true),
            '\u{301}' => ("'", true),
            '\u{302}' => ("^", true),
            '\u{303}' => ("~", true),
            '\u{304}' => ("=", true),
            '\u{307}' => (".", true),
            '\u{308}' => ("\"", true),
            '\u{306}' => ("u", false),
            '\u{30A}' => ("r", false),
            '\u{30B}' => ("H", false),
            '\u{30C}' => ("v", false),
            '\u{327}' => ("c", false),
            '\u{328}' => ("k", false),
            _ => ("", true),
        };
        if !accent.is_empty() {
            // Dotless i and j take an accent in place of their dot.
            let letter = match letter {
                'i' => "\\i".to_owned(),
                'j' => "\\j".to_owned(),
                letter => letter.to_string(),
            };
            return if symbol {
                write!(out, "{{\\{accent}{letter}}}")
            } else {
                write!(out, "{{\\{accent}{{{letter}}}}}")
            };
        }
    }
    out.write_all(c.encode_utf8(&mut [0; 4]).as_bytes())
}
