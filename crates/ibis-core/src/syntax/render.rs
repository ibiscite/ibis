//! Target syntax generation after identity, intent and input validation.
use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::sync::LazyLock;

use serde::{Serialize, Serializer};

use super::escape::*;
use super::*;

fn render(
    caps: &SyntaxCapabilities,
    picks: &[Pick<'_>],
    requested_items: usize,
    project_fields: FieldProjection,
    dialect: super::BibDialect,
) -> Result<String, CitationError> {
    if picks.is_empty() {
        return Ok(String::new());
    }
    let text = match caps.syntax {
        "natbib" => natbib(picks, requested_items),
        "context" => context(caps, picks),
        "csl-json" => return csl_json(picks, project_fields),
        "citation-cff" => return cff(picks, project_fields),
        "csv" => return csv(picks, project_fields),
        "bibtex" | "doi-links" | "ris" => return share(caps.syntax, picks, project_fields, dialect),
        "org-cite" => org(picks),
        "myst" => format!(
            "{{cite:{}}}`{}`",
            if picks[0].form == Narrative { "t" } else { "p" },
            keys(picks, ",")
        ),
        "multi-markdown" => mmd(caps, picks),
        "ascii-doc" => asciidoc(picks),
        "jekyll-scholar" => jekyll(picks),
        "cayw-json" => return cayw_json(caps, picks),
        _ => return Err(CitationError::UnsupportedOutput),
    };
    Ok(text)
}

/// Native shelf ownership is emitted while the syntax is written, never by
/// looking for keys inside the final string (keys may occur in page text too).
pub(super) fn display(
    caps: &SyntaxCapabilities,
    picks: &[Pick<'_>],
    requested: usize,
    project_fields: FieldProjection,
    dialect: super::BibDialect,
) -> Result<DisplayTree, CitationError> {
    if picks.is_empty() {
        return Ok(DisplayTree::default());
    }
    let tree = if let Some(tree) = key_template(caps, picks) {
        tree
    } else {
        match caps.syntax {
            "pandoc" => pandoc(caps, picks),
            "biblatex" => biblatex(caps.command.unwrap_or("autocite"), picks),
            "latex" => latex(picks),
            "typst" => typst(picks),
            _ => DisplayTree {
                nodes: vec![node(
                    (picks.len() == 1).then(|| picks[0].index),
                    render(caps, picks, requested, project_fields, dialect)?,
                )],
            },
        }
    };
    Ok(if picks.len() == 1 {
        DisplayTree {
            nodes: vec![node(Some(picks[0].index), flatten(&tree))],
        }
    } else {
        tree
    })
}
/// Plain key frames use the same field notation as text templates. Keeping
/// group punctuation separate preserves per-item ownership in the picker.
struct KeyTemplate {
    open: &'static str,
    close: &'static str,
    separator: &'static str,
    item: &'static str,
}

static KEY_TEMPLATES: LazyLock<BTreeMap<&str, KeyTemplate>> = LazyLock::new(|| {
    include_str!("key-templates.tsv")
        .lines()
        .filter_map(|line| {
            let [id, frame, separator, item]: [&str; 4] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let (open, close) = frame.split_once("${keys}")?;
            Some((
                id,
                KeyTemplate {
                    open,
                    close,
                    separator,
                    item,
                },
            ))
        })
        .collect()
});

fn key_template(caps: &SyntaxCapabilities, picks: &[Pick<'_>]) -> Option<DisplayTree> {
    let template = KEY_TEMPLATES.get(caps.id)?;
    if !matches!(caps.id, "keys" | "jupyter" | "wiki-link")
        && picks.iter().any(|pick| {
            pick.form != Normal
                || pick.suppress
                || pick.item.locator.is_some()
                || !pick.item.prefix.is_empty()
                || !pick.item.suffix.is_empty()
                || caps.id == "typst" && (!typst_simple_label(pick.key) || pick.key.contains([':', '.']))
        })
    {
        return None;
    }
    let parts = picks
        .iter()
        .map(|pick| {
            let key = match caps.syntax {
                "pandoc" => pandoc_key(pick.key),
                "jupyter" => html_escape(pick.key),
                _ => pick.key.to_owned(),
            };
            template.item.replace("${key}", &key)
        })
        .collect();
    Some(groups(picks, parts, template.separator, template.open, template.close))
}

pub(super) fn flatten(tree: &DisplayTree) -> String {
    tree.nodes
        .iter()
        .flat_map(|node| &node.content)
        .map(|run| run.text.as_str())
        .collect()
}
fn node(item: Option<usize>, text: String) -> DisplayNode {
    DisplayNode {
        blocks: vec![],
        item,
        content: vec![DisplayRun {
            text,
            ..DisplayRun::default()
        }],
    }
}
fn groups(picks: &[Pick<'_>], parts: Vec<String>, separator: &str, prefix: &str, suffix: &str) -> DisplayTree {
    let mut nodes = Vec::new();
    if !prefix.is_empty() {
        nodes.push(node(None, prefix.into()));
    }
    for (index, (pick, text)) in picks.iter().zip(parts).enumerate() {
        if index > 0 && !separator.is_empty() {
            nodes.push(node(None, separator.into()));
        }
        nodes.push(node(Some(pick.index), text));
    }
    if !suffix.is_empty() {
        nodes.push(node(None, suffix.into()));
    }
    DisplayTree { nodes }
}

fn pandoc(caps: &SyntaxCapabilities, picks: &[Pick<'_>]) -> DisplayTree {
    let narrative = picks.iter().any(|pick| pick.form == Narrative);
    // A locator, an affix or an omitted author only means that inside brackets.
    let bare = caps.command == Some("bare")
        && picks.iter().all(|pick| {
            pick.item.locator.is_none() && pick.item.prefix.is_empty() && pick.item.suffix.is_empty() && !pick.suppress
        });
    let parts = picks
        .iter()
        .map(|pick| {
            let prefix = rich(&pick.item.prefix, Escaping::Pandoc);
            let mut suffix = rich(&pick.item.suffix, Escaping::Pandoc);
            let locator = pick.item.locator.as_ref().map(|locator| {
                let text = pandoc_escape(&locator_text(locator, "-", " "));
                if suffix.is_empty() { text } else { format!("{{{text}}}") }
            });
            if locator.is_none() && !suffix.is_empty() {
                // Pandoc's explicit empty locator prevents literal numbers
                // (including styled numbers) from becoming page locators.
                suffix.insert_str(0, "{}");
            }
            let key = pandoc_key(pick.key);
            if pick.form == Narrative {
                let notes = locator
                    .into_iter()
                    .chain((!suffix.is_empty()).then_some(suffix))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "{}@{key}{}",
                    before(&prefix),
                    if notes.is_empty() {
                        String::new()
                    } else {
                        format!(" [{notes}]")
                    }
                )
            } else {
                let mut value = format!("{}{}@{key}", before(&prefix), if pick.suppress { "-" } else { "" });
                for note in locator.into_iter().chain((!suffix.is_empty()).then_some(suffix)) {
                    value.push_str(", ");
                    value.push_str(&note);
                }
                if narrative { format!("[{value}]") } else { value }
            }
        })
        .collect::<Vec<_>>();
    groups(
        picks,
        parts,
        "; ",
        if narrative || bare { "" } else { "[" },
        if narrative || bare { "" } else { "]" },
    )
}

fn before(prefix: &str) -> String {
    if prefix.is_empty() {
        String::new()
    } else {
        format!("{prefix} ")
    }
}

fn biblatex(command: &str, picks: &[Pick<'_>]) -> DisplayTree {
    let notes = |pick: &Pick<'_>| {
        let prefix = rich(&pick.item.prefix, Escaping::Latex);
        let suffix = rich(&pick.item.suffix, Escaping::Latex);
        let suffix = if pick.item.locator.is_none() && !suffix.is_empty() {
            // BibLaTeX otherwise treats numeric or Roman suffixes as pages.
            // Its prefix suppressor works anywhere in the postnote. Append it
            // so other TeX readers cannot consume a leading literal group.
            format!("{suffix}\\nopp")
        } else {
            suffix
        };
        let locator = pick.item.locator.as_ref().map(|locator| {
            if locator.term == LocatorTerm::Page {
                let value = latex_locator_escape(&normalize_dashes(locator.value.trim(), "--"));
                if suffix.is_empty() {
                    value
                } else {
                    // A mixed numeric/text postnote disables BibLaTeX's
                    // automatic page label; keep the typed page explicit.
                    format!(
                        "\\bibstring{{{}}}~{value}",
                        if is_range(&locator.value) { "pages" } else { "page" }
                    )
                }
            } else {
                latex_escape_locator(locator)
            }
        });
        let post = locator
            .into_iter()
            .chain((!suffix.is_empty()).then_some(suffix))
            .collect::<Vec<_>>()
            .join(", ");
        if !prefix.is_empty() {
            format!("[{prefix}][{post}]")
        } else if !post.is_empty() {
            format!("[{post}]")
        } else {
            String::new()
        }
    };
    if let [pick] = picks {
        groups(
            picks,
            vec![format!(
                "\\{command}{}{}{{{}}}",
                if pick.suppress { "*" } else { "" },
                notes(pick),
                pick.key
            )],
            "",
            "",
            "",
        )
    } else {
        groups(
            picks,
            picks
                .iter()
                .map(|pick| format!("{}{{{}}}", notes(pick), pick.key))
                .collect(),
            "",
            &format!("\\{command}s"),
            "",
        )
    }
}

fn natbib(picks: &[Pick<'_>], requested_items: usize) -> String {
    if requested_items != 1 {
        // Natbib has one pre/postnote for the whole cluster. Per-item notes and
        // author suppression were reported as losses before rendering.
        return format!(
            "\\citep{{{}}}",
            picks.iter().map(|pick| pick.key).collect::<Vec<_>>().join(",")
        );
    }
    let pick = &picks[0];
    let command = match pick.form {
        Narrative => "citet",
        CitationForm::AuthorOnly => "citeauthor",
        _ if pick.suppress => "citeyearpar",
        _ => "citep",
    };
    let prefix = rich(&pick.item.prefix, Escaping::Latex);
    let outside = matches!(pick.form, Narrative | CitationForm::AuthorOnly);
    let post = pick
        .item
        .locator
        .as_ref()
        .map(latex_escape_locator)
        .into_iter()
        .chain((!pick.item.suffix.is_empty()).then(|| rich(&pick.item.suffix, Escaping::Latex)))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let notes = if !outside && !prefix.is_empty() {
        format!("[{prefix}][{post}]")
    } else if !post.is_empty() {
        format!("[{post}]")
    } else {
        String::new()
    };
    format!(
        "{}\\{command}{notes}{{{}}}",
        if outside { before(&prefix) } else { String::new() },
        pick.key
    )
}

fn latex(picks: &[Pick<'_>]) -> DisplayTree {
    let parts = picks
        .iter()
        .map(|pick| {
            let prefix = rich(&pick.item.prefix, Escaping::Latex);
            let suffix = rich(&pick.item.suffix, Escaping::Latex);
            let suffix = if pick.item.locator.is_none() && !suffix.is_empty() {
                // The document may define plain \cite through BibLaTeX.
                // A TeX primitive keeps this literal without a package macro.
                format!("{suffix}\\relax")
            } else {
                suffix
            };
            let post = pick
                .item
                .locator
                .as_ref()
                .map(latex_escape_locator)
                .into_iter()
                .chain((!suffix.is_empty()).then_some(suffix))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{}\\cite{}{{{}}}",
                before(&prefix),
                if post.is_empty() {
                    String::new()
                } else {
                    format!("[{post}]")
                },
                pick.key
            )
        })
        .collect::<Vec<_>>();
    groups(picks, parts, ", ", "", "")
}

fn typst(picks: &[Pick<'_>]) -> DisplayTree {
    let parts = picks
        .iter()
        .map(|pick| {
            let prefix = rich(&pick.item.prefix, Escaping::Typst);
            let suffix = rich(&pick.item.suffix, Escaping::Typst);
            let supplement = pick
                .item
                .locator
                .as_ref()
                .map(|locator| typst_literal(&locator_text(locator, "–", " "), false))
                .into_iter()
                .chain((!suffix.is_empty()).then_some(suffix))
                .collect::<Vec<_>>()
                .join(", ");
            let form = match pick.form {
                Narrative => Some("prose"),
                CitationForm::AuthorOnly => Some("author"),
                YearOnly => Some("year"),
                CitationForm::Full => Some("full"),
                _ if pick.suppress => Some("year"),
                _ => None,
            };
            // Explicit labels also preserve punctuation in consumers whose
            // shorthand reader accepts a narrower subset than Typst itself.
            let simple = typst_simple_label(pick.key) && !pick.key.contains([':', '.']);
            let body = if simple && form.is_none() {
                format!(
                    "@{}{}",
                    pick.key,
                    if supplement.is_empty() {
                        String::new()
                    } else {
                        format!("[{supplement}]")
                    }
                )
            } else {
                let label = if simple {
                    format!("<{}>", pick.key)
                } else {
                    format!("label({})", quoted(pick.key))
                };
                let mut args = vec![label];
                if !supplement.is_empty() {
                    args.push(format!("supplement: [{supplement}]"));
                }
                if let Some(form) = form {
                    args.push(format!("form: \"{form}\""));
                }
                format!("#cite({})", args.join(", "))
            };
            format!("{}{body}", before(&prefix))
        })
        .collect::<Vec<_>>();
    groups(picks, parts, " ", "", "")
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn typst_literal(text: &str, isolate: bool) -> String {
    if isolate || text.contains(['~', '-', '\'', '"']) || text.contains("...") {
        // Shorthands, smart quotes and adjacent rich runs must stay literal.
        // A trusted text() call carries string data without reparsing markup.
        format!("#text({})", quoted(text))
    } else {
        typst_markup_escape(text)
    }
}

fn rich(runs: &RichText, escaping: Escaping) -> String {
    if runs.iter().all(|run| run.text.trim().is_empty()) {
        return String::new();
    }
    runs.iter()
        .map(|run| {
            let mut text = match escaping {
                Escaping::Pandoc => pandoc_affix_escape(&run.text),
                Escaping::Latex => latex_affix_escape(&run.text),
                Escaping::Typst => typst_literal(&run.text, runs.len() > 1),
                _ => run.text.clone(),
            };
            match escaping {
                Escaping::Pandoc => {
                    let trimmed = text.trim();
                    let leading = text.len() - text.trim_start().len();
                    let trailing = text.trim_end().len();
                    let mut body = trimmed.to_string();
                    if run.italic && !body.is_empty() {
                        body = format!("*{body}*");
                    }
                    if run.bold && !body.is_empty() {
                        body = format!("**{body}**");
                    }
                    if run.script != Script::Normal && !run.text.chars().any(char::is_whitespace) {
                        let mark = if run.script == Script::Subscript { '~' } else { '^' };
                        // A leading `[^` is a Pandoc footnote, including inside
                        // a rich span or narrative suffix bracket. An empty
                        // span separates the bracket without visible content.
                        body = format!("{}{mark}{body}{mark}", if mark == '^' { "[]{}" } else { "" });
                    }
                    if runs.len() > 1 && (run.italic || run.bold || run.script != Script::Normal) && !body.is_empty() {
                        // Empty-attribute spans isolate adjacent emphasis delimiters
                        // without inserting visible text into the citation.
                        body = format!("[{body}]{{}}");
                    }
                    text = if trimmed.is_empty() {
                        text
                    } else {
                        format!("{}{body}{}", &text[..leading], &text[trailing..])
                    };
                }
                Escaping::Latex => {
                    if run.italic {
                        text = format!("\\emph{{{text}}}");
                    }
                    if run.bold {
                        text = format!("\\textbf{{{text}}}");
                    }
                    if run.script != Script::Normal {
                        text = format!(
                            "\\text{}{{{text}}}",
                            if run.script == Script::Subscript {
                                "subscript"
                            } else {
                                "superscript"
                            }
                        );
                    }
                }
                Escaping::Typst => {
                    if run.italic {
                        text = format!("#emph[{text}]");
                    }
                    if run.bold {
                        text = format!("#strong[{text}]");
                    }
                    if run.script != Script::Normal {
                        text = format!(
                            "#{}[{text}]",
                            if run.script == Script::Subscript {
                                "sub"
                            } else {
                                "super"
                            }
                        );
                    }
                }
                _ => {}
            }
            text
        })
        .collect()
}

fn locator_text(locator: &Locator, dash: &str, space: &str) -> String {
    format!(
        "{}{space}{}",
        locator_label(locator.term, is_range(&locator.value)),
        normalize_dashes(locator.value.trim(), dash)
    )
}

fn latex_escape_locator(locator: &Locator) -> String {
    format!(
        "{}~{}",
        latex_escape(locator_label(locator.term, is_range(&locator.value))),
        latex_locator_escape(&normalize_dashes(locator.value.trim(), "--"))
    )
}

fn locator_label(term: LocatorTerm, plural: bool) -> &'static str {
    match term {
        LocatorTerm::Page => {
            if plural {
                "pp."
            } else {
                "p."
            }
        }
        LocatorTerm::Chapter => "chap.",
        LocatorTerm::Section => "sec.",
        LocatorTerm::Paragraph => "para.",
        LocatorTerm::Figure => "fig.",
        LocatorTerm::Line => {
            if plural {
                "ll."
            } else {
                "l."
            }
        }
        LocatorTerm::Note => "n.",
        LocatorTerm::Volume => "vol.",
        LocatorTerm::Verse => {
            if plural {
                "vv."
            } else {
                "v."
            }
        }
        LocatorTerm::Act => "act",
        LocatorTerm::Appendix => "appendix",
        LocatorTerm::ArticleLocator => "article",
        LocatorTerm::Book => "book",
        LocatorTerm::Canon => "canon",
        LocatorTerm::Column => "column",
        LocatorTerm::Elocation => "elocation",
        LocatorTerm::Equation => "equation",
        LocatorTerm::Folio => "folio",
        LocatorTerm::Issue => "issue",
        LocatorTerm::Opus => "opus",
        LocatorTerm::Part => "part",
        LocatorTerm::Rule => "rule",
        LocatorTerm::Scene => "scene",
        LocatorTerm::SubVerbo => "sub verbo",
        LocatorTerm::Supplement => "supplement",
        LocatorTerm::Table => "table",
        LocatorTerm::Timestamp => "timestamp",
        LocatorTerm::TitleLocator => "title",
        LocatorTerm::Version => "version",
    }
}

/// Serialize one share-safe record at a time into a bounded writer. Repeated
/// records are deduplicated and each filtered map is dropped immediately.
fn csl_json(picks: &[Pick<'_>], project_fields: FieldProjection) -> Result<String, CitationError> {
    #[derive(Serialize)]
    struct RecordExport<'a> {
        id: &'a str,
        #[serde(rename = "citation-key")]
        key: &'a str,
        #[serde(flatten)]
        fields: &'a CitableFields,
    }
    struct Export<'a>(&'a Pick<'a>, FieldProjection);
    impl Serialize for Export<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            let fields = (self.1)(self.0.record.csl.to_map());
            // The id is the key, as a reference set requires
            // (docs/reference-set.md): Pandoc and citeproc cite by `id`, and a
            // source's own id never leaves.
            RecordExport {
                id: self.0.key,
                key: self.0.key,
                fields: &fields,
            }
            .serialize(serializer)
        }
    }
    let mut output = Bounded(Vec::new());
    // A record cited twice is one record: an export repeating its `id` could
    // not be read back.
    let mut seen = HashSet::new();
    let records: Vec<_> = picks
        .iter()
        .filter(|pick| seen.insert(&pick.record.id))
        .map(|pick| Export(pick, project_fields))
        .collect();
    serde_json::to_writer_pretty(&mut output, &records).map_err(|failure| {
        if failure.io_error_kind() == Some(std::io::ErrorKind::FileTooLarge) {
            CitationError::OutputTooLarge
        } else {
            CitationError::InvalidRichText
        }
    })?;
    String::from_utf8(output.0).map_err(|_| CitationError::InvalidRichText)
}

/// One CITATION.cff: the first reference is the work, each record once.
fn cff(picks: &[Pick<'_>], project_fields: FieldProjection) -> Result<String, CitationError> {
    let mut seen = HashSet::new();
    let references: Vec<_> = picks
        .iter()
        .filter(|pick| seen.insert(&pick.record.id))
        .map(|pick| project_fields(pick.record.csl.to_map()))
        .collect();
    let text = crate::cff::document(&references).map_err(|_| CitationError::UnsupportedOutput)?;
    let mut output = Bounded(Vec::new());
    output
        .write_all(text.as_bytes())
        .map_err(|_| CitationError::OutputTooLarge)?;
    Ok(text)
}

/// Ibis's CSV template: the header, then each record once.
fn csv(picks: &[Pick<'_>], project_fields: FieldProjection) -> Result<String, CitationError> {
    let mut output = Bounded(Vec::new());
    let mut write = |text: &str| {
        output
            .write_all(text.as_bytes())
            .map_err(|_| CitationError::OutputTooLarge)
    };
    write(&crate::csv::header())?;
    let mut seen = HashSet::new();
    for pick in picks.iter().filter(|pick| seen.insert(&pick.record.id)) {
        let row =
            crate::csv::record(&project_fields(pick.record.csl.to_map())).ok_or(CitationError::UnsupportedOutput)?;
        write(&row)?;
    }
    String::from_utf8(output.0).map_err(|_| CitationError::InvalidRichText)
}

/// All record exports stream into this limit, including escaping expansion.
struct Bounded(Vec<u8>);
impl Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > MAX_OUTPUT_BYTES.saturating_sub(self.0.len()) {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn share(
    syntax: &str,
    picks: &[Pick<'_>],
    project_fields: FieldProjection,
    dialect: super::BibDialect,
) -> Result<String, CitationError> {
    let mut output = Bounded(Vec::new());
    let mut seen = HashSet::new();
    for pick in picks.iter().filter(|pick| seen.insert(&pick.record.id)) {
        if let Some(ris) = &pick.ris {
            output
                .write_all(ris.as_bytes())
                .map_err(|_| CitationError::OutputTooLarge)?;
            continue;
        }
        if !output.0.is_empty() {
            output
                .write_all(if syntax == "bibtex" { b"\n\n" } else { b"\n" })
                .map_err(|_| CitationError::OutputTooLarge)?;
        }
        if syntax == "bibtex" {
            let fields = project_fields(pick.record.csl.to_map());
            super::bibtex::write_entry(&mut output, pick.key, &fields, dialect == super::BibDialect::Bibtex)
                .map_err(|_| CitationError::OutputTooLarge)?;
        } else {
            let link = pick.doi_link.as_ref().ok_or(CitationError::MissingDoi)?;
            output
                .write_all(link.as_str().as_bytes())
                .map_err(|_| CitationError::OutputTooLarge)?;
        }
    }
    String::from_utf8(output.0).map_err(|_| CitationError::InvalidRichText)
}

fn keys(picks: &[Pick<'_>], separator: &str) -> String {
    picks.iter().map(|pick| pick.key).collect::<Vec<_>>().join(separator)
}

/// Plain affix text where the target carries it, after the typed losses.
fn plain(caps: &SyntaxCapabilities, runs: &RichText, suffix: bool) -> String {
    if !carries(caps.escaping, runs, suffix) {
        return String::new();
    }
    runs.iter()
        .map(|run| run.text.as_str())
        .collect::<String>()
        .trim()
        .to_string()
}

/// Org 9.5 citations: `[cite/style:prefix @key, locator, suffix; ...]`.
fn org(picks: &[Pick<'_>]) -> String {
    let caps = CAPABILITIES
        .iter()
        .find(|caps| caps.syntax == "org-cite")
        .unwrap_or(&CAPABILITIES[0]);
    let style = match picks[0].form {
        Narrative => "/t",
        CitationForm::AuthorOnly => "/a",
        _ if picks.len() == 1 && picks[0].suppress => "/na",
        _ => "",
    };
    let items = picks
        .iter()
        .map(|pick| {
            let prefix = plain(caps, &pick.item.prefix, false);
            let notes = pick
                .item
                .locator
                .as_ref()
                .map(|locator| locator_text(locator, "–", " "))
                .into_iter()
                .chain(Some(plain(caps, &pick.item.suffix, true)).filter(|suffix| !suffix.is_empty()))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "{}@{}{}",
                before(&prefix),
                pick.key,
                if notes.is_empty() {
                    String::new()
                } else {
                    format!(", {notes}")
                }
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!("[cite{style}:{items}]")
}

/// MultiMarkdown 6: `[locator, suffix][#key]`, or `[#key][]` without notes.
fn mmd(caps: &SyntaxCapabilities, picks: &[Pick<'_>]) -> String {
    picks
        .iter()
        .map(|pick| {
            let notes = pick
                .item
                .locator
                .as_ref()
                .map(|locator| locator_text(locator, "–", " "))
                .into_iter()
                .chain(Some(plain(caps, &pick.item.suffix, true)).filter(|suffix| !suffix.is_empty()))
                .collect::<Vec<_>>()
                .join(", ");
            if notes.is_empty() {
                format!("[#{}][]", pick.key)
            } else {
                format!("[{notes}][#{}]", pick.key)
            }
        })
        .collect()
}

/// ConTeXt publications: `\cite[alternative=year,righttext={...}][key]`. Styles
/// differ in what they put around the texts: apa and chicago add a space and a
/// comma, default and aps nothing. Checked in all four, a trailing space and a
/// right text that clears punctuation before its own comma read right in each.
fn context(caps: &SyntaxCapabilities, picks: &[Pick<'_>]) -> String {
    let first = &picks[0];
    let alternative = match first.form {
        CitationForm::AuthorOnly => Some("author"),
        YearOnly => Some("year"),
        CitationForm::Full => Some("entry"),
        _ => None,
    };
    let (mut left, mut right) = (String::new(), String::new());
    if let [pick] = picks {
        left = plain(caps, &pick.item.prefix, false);
        right = pick
            .item
            .locator
            .as_ref()
            .map(|locator| locator_text(locator, "–", " "))
            .into_iter()
            .chain(Some(plain(caps, &pick.item.suffix, true)).filter(|suffix| !suffix.is_empty()))
            .collect::<Vec<_>>()
            .join(", ");
    }
    let settings = alternative
        .map(|alternative| format!("alternative={alternative}"))
        .into_iter()
        .chain((!left.is_empty()).then(|| format!("lefttext={{{{{}\\space}}}}", context_escape(&left))))
        .chain((!right.is_empty()).then(|| {
            format!(
                "righttext={{{{\\removeunwantedspaces\\removepunctuation, {}}}}}",
                context_escape(&right)
            )
        }))
        .collect::<Vec<_>>()
        .join(",");
    let keys = keys(picks, ",");
    if settings.is_empty() {
        format!("\\cite[{keys}]")
    } else {
        format!("\\cite[{settings}][{keys}]")
    }
}

/// asciidoctor-bibtex: `cite:[key(12), other(3)]`. Only pages are supported.
fn asciidoc(picks: &[Pick<'_>]) -> String {
    let items = picks
        .iter()
        .map(|pick| match &pick.item.locator {
            Some(locator) => {
                format!("{}({})", pick.key, normalize_dashes(locator.value.trim(), "–"))
            }
            None => pick.key.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("cite:[{items}]")
}

/// Jekyll Scholar: `{% cite a b %}`, with one locator for one reference.
fn jekyll(picks: &[Pick<'_>]) -> String {
    let locator = match picks {
        [pick] => pick.item.locator.as_ref().map(|locator| {
            let value = locator.value.trim();
            if locator.term == LocatorTerm::Page {
                format!(" --locator {value}")
            } else {
                let label = serde_json::to_value(locator.term)
                    .ok()
                    .and_then(|term| term.as_str().map(str::to_string))
                    .unwrap_or_default();
                format!(" --label {label} --locator {value}")
            }
        }),
        _ => None,
    };
    format!("{{% cite {}{} %}}", keys(picks, " "), locator.unwrap_or_default())
}

/// Better BibTeX's Cite as You Write `pick` shape: the picks themselves.
fn cayw_json(caps: &SyntaxCapabilities, picks: &[Pick<'_>]) -> Result<String, CitationError> {
    let picks: Vec<_> = picks
        .iter()
        .map(|pick| {
            let mut value = serde_json::json!({ "citationKey": pick.key });
            if let Some(locator) = &pick.item.locator {
                value["label"] = serde_json::to_value(locator.term).unwrap_or_default();
                value["locator"] = locator.value.trim().into();
            }
            for (field, runs, suffix) in [
                ("prefix", &pick.item.prefix, false),
                ("suffix", &pick.item.suffix, true),
            ] {
                let text = plain(caps, runs, suffix);
                if !text.is_empty() {
                    value[field] = text.into();
                }
            }
            if pick.suppress {
                value["suppressAuthor"] = true.into();
            }
            value
        })
        .collect();
    serde_json::to_string(&picks).map_err(|_| CitationError::InvalidRichText)
}
