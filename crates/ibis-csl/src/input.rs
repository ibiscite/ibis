use crate::{FormatError, Limits, catalog};
use ibis_core::citable::{CitableFields, FieldProjection};
use ibis_core::citation::{self, ItemSupport};
use ibis_core::contract::*;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::io::{self, Write};
use std::sync::Arc;

/// What a style's own XML says, so rules hold for every style and not by name.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct StyleTraits {
    /// Its citations are document numbers, by category or by the number itself.
    pub numeric: bool,
    pub citation_has_issued: bool,
    /// Citations are notes: outside a document, the full first note.
    pub note: bool,
    pub bibliography: bool,
    /// The bibliography indents each entry's lines after the first.
    pub hanging_indent: bool,
    /// It separates same-author, same-year works with 2020a and 2020b.
    pub year_suffix: bool,
    /// It prints abbreviated journal titles somewhere.
    pub short_journals: bool,
}

// Read only trusted embedded CSL tags, preserving quoted attributes and skipping
// comments. This is a capability scan, not a validator or an external XML loader.
pub(crate) fn style_traits(mut xml: &str) -> StyleTraits {
    let mut traits = StyleTraits::default();
    let mut stack = Vec::<(&str, Option<&str>)>::new();
    let mut dependencies = BTreeMap::<&str, Vec<&str>>::new();
    let mut issued = Vec::new();
    let mut numbers = Vec::new();
    while let Some(start) = xml.find('<') {
        xml = &xml[start + 1..];
        if let Some(comment) = xml.strip_prefix("!--") {
            xml = comment.split_once("-->").map_or("", |(_, rest)| rest);
            continue;
        }
        let mut quote = None;
        let Some(end) = xml.find(|ch| {
            if quote == Some(ch) {
                quote = None;
            } else if quote.is_none() && matches!(ch, '\'' | '"') {
                quote = Some(ch);
            }
            ch == '>' && quote.is_none()
        }) else {
            break;
        };
        let tag = xml[..end].trim();
        xml = &xml[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if tag.starts_with('/') {
            stack.pop();
            continue;
        }
        let self_closing = tag.ends_with('/');
        let tag = tag.trim_end_matches('/').trim_end();
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let (name, attrs) = tag.split_at(name_end);
        let parent = stack.last().copied();
        let mut scope = parent.and_then(|(_, scope)| scope);
        if name == "category" && parent.is_some_and(|(name, _)| name == "info") {
            // Labels need not be document citation numbers; only numeric falls back.
            traits.numeric |= trait_attribute(attrs, "citation-format").as_deref() == Some("numeric");
        }
        if name == "style" {
            traits.note = trait_attribute(attrs, "class").as_deref() == Some("note");
        }
        if name == "citation" {
            traits.year_suffix = trait_attribute(attrs, "disambiguate-add-year-suffix").as_deref() == Some("true");
        }
        if name == "bibliography" {
            traits.bibliography = true;
            traits.hanging_indent = trait_attribute(attrs, "hanging-indent").as_deref() == Some("true");
        }
        if name == "macro" {
            scope = attribute(attrs, "name");
        } else if name == "layout" && parent.is_some_and(|(name, _)| name == "citation") {
            scope = Some(""); // Citation layout, excluding its sort keys.
        }
        if name == "text" {
            let variable = trait_attribute(attrs, "variable");
            let variable = variable.as_deref().unwrap_or("");
            traits.short_journals |= variable.split_whitespace().any(|name| name == "container-title-short")
                || (variable.split_whitespace().any(|name| name == "container-title")
                    && trait_attribute(attrs, "form").as_deref() == Some("short"));
        }
        if let Some(scope) = scope {
            let variable = trait_attribute(attrs, "variable");
            if matches!(name, "date" | "text") && variable.as_deref() == Some("issued") {
                issued.push(scope);
            }
            if name == "text" && variable.as_deref() == Some("citation-number") {
                numbers.push(scope);
            }
            if let Some(called) = attribute(attrs, "macro") {
                dependencies.entry(scope).or_default().push(called);
            }
        }
        if !self_closing {
            stack.push((name, scope));
        }
    }
    let mut pending = vec![""];
    let mut seen = std::collections::BTreeSet::new();
    while let Some(scope) = pending.pop() {
        if seen.insert(scope) {
            traits.citation_has_issued |= issued.contains(&scope);
            traits.numeric |= numbers.contains(&scope);
            pending.extend(dependencies.get(scope).into_iter().flatten().copied());
        }
    }
    traits
}

fn attribute<'a>(mut attrs: &'a str, key: &str) -> Option<&'a str> {
    while let Some((name, rest)) = attrs.trim_start().split_once('=') {
        let rest = rest.trim_start();
        let quote = rest.chars().next()?;
        if !matches!(quote, '\'' | '"') {
            return None;
        }
        let (value, rest) = rest[1..].split_once(quote)?;
        if name.trim_end() == key {
            return Some(value);
        }
        attrs = rest;
    }
    None
}

// These ASCII trait values cannot contain named XML entities, but may use
// decimal or hexadecimal character references. Decode those exactly once.
fn trait_attribute(attrs: &str, key: &str) -> Option<String> {
    let mut value = attribute(attrs, key)?;
    let mut decoded = String::new();
    while let Some(start) = value.find("&#") {
        decoded.push_str(&value[..start]);
        let (entity, rest) = value[start + 2..].split_once(';')?;
        let code = entity
            .strip_prefix('x')
            .map_or_else(|| entity.parse(), |hex| u32::from_str_radix(hex, 16));
        decoded.push(code.ok().and_then(char::from_u32)?);
        value = rest;
    }
    decoded.push_str(value);
    Some(decoded)
}

/// Which representations the caller uses. A reading list uses checked text
/// and HTML to build its display tree and has no RTF destination.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CitationRepresentations {
    Clipboard,
    ReadingList,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RenderKind {
    Citation(CitationRepresentations),
    Document,
}

impl RenderKind {
    pub(crate) fn includes_rtf(self) -> bool {
        self == Self::Citation(CitationRepresentations::Clipboard)
    }
}

pub(crate) struct Prepared {
    pub json: String,
    /// The rules to run, unpacked once and shared with the worker.
    pub xml: Arc<str>,
    /// The language the citation is written in.
    pub language: String,
    // Eligibility only: output must prove representation coverage before exposure.
    pub outcomes: Vec<ItemOutcome>,
    pub losses: Vec<Loss>,
    pub notices: Vec<Notice>,
    pub warnings: Vec<CitationWarning>,
    /// Candidates lack details: prove output support before refusing their metadata.
    pub missing_details: bool,
    pub empty: bool,
    pub kind: RenderKind,
}

/// Whether the requested style and locale exist, before any item is looked at.
pub(crate) fn check_output(output: &OutputSpec, locale: Option<&str>) -> Result<(), FormatError> {
    let OutputSpec::Csl { style } = output else {
        return Err(FormatError::UnsupportedStyle);
    };
    catalog::resolve(style)?;
    locale.map(catalog::locale_tag).transpose().map(|_| ())
}

/// Whether `style` refuses one reference in `form`, in a citation of `items`
/// references that is written as bibliography entries when `bibliography`.
fn refuses_form(
    style: &catalog::Resolved,
    form: CitationForm,
    bibliography: bool,
    items: usize,
    suppress_author: bool,
) -> bool {
    let traits = style.traits;
    (form == CitationForm::AuthorOnly && (suppress_author || items > 1))
        // A narrative citation is one sentence's subject: one reference.
        || (form == CitationForm::Narrative && (suppress_author || bibliography || items > 1))
        || (traits.numeric && matches!(form, CitationForm::AuthorOnly | CitationForm::YearOnly))
        // A nonempty locator cannot stand in for an absent publication year.
        || (!traits.citation_has_issued && !bibliography && form == CitationForm::YearOnly)
        || ((matches!(form, CitationForm::Full | CitationForm::BibliographyOnly)) != bibliography && !traits.numeric)
        // Only styles whose output for these forms has been checked against
        // Zotero offer them; anywhere else they can print residue ("…, pp.").
        || ((matches!(form, CitationForm::AuthorOnly | CitationForm::YearOnly | CitationForm::Narrative)
            || suppress_author && !bibliography)
            && !style.verified_forms)
}

/// The forms one reference can be cited in with this style, by the same rule
/// that refuses the others.
pub(crate) fn style_forms(id: &str) -> Result<Vec<CitationForm>, FormatError> {
    let style = catalog::resolve(id)?;
    Ok(forms(&style))
}

fn forms(style: &catalog::Resolved) -> Vec<CitationForm> {
    CitationForm::ALL
        .into_iter()
        .filter(|form| {
            let bibliography =
                style.traits.numeric || matches!(form, CitationForm::BibliographyOnly | CitationForm::Full);
            !refuses_form(style, *form, bibliography, 1, false)
        })
        .collect()
}

/// Each style's forms and whether it writes entries, from one read of the
/// catalogue. A style that cannot be read is `None`.
pub(crate) fn describe_styles(ids: &[&str]) -> Vec<Option<(Vec<CitationForm>, bool)>> {
    match catalog::resolve_all(ids) {
        Ok(styles) => styles
            .into_iter()
            .map(|style| style.ok().map(|style| (forms(&style), style.traits.numeric)))
            .collect(),
        Err(_) => vec![None; ids.len()],
    }
}

/// Whether this style's citations are reference entries: a numbered style
/// cannot number one citation without the document.
pub(crate) fn style_writes_entries(id: &str) -> Result<bool, FormatError> {
    Ok(catalog::resolve(id)?.traits.numeric)
}

pub(crate) fn style_writes_notes(id: &str) -> Result<bool, FormatError> {
    Ok(catalog::resolve(id)?.traits.note)
}

pub(crate) fn style_hangs_entries(id: &str) -> Result<bool, FormatError> {
    Ok(catalog::resolve(id)?.traits.hanging_indent)
}

pub(crate) fn prepare(
    snapshot: &Snapshot,
    request: &CitationRequest,
    limits: &Limits,
) -> Result<Prepared, FormatError> {
    let OutputSpec::Csl { style } = &request.output else {
        return Err(FormatError::UnsupportedStyle);
    };
    let resolved = ResolvedOutput::new(style, request.output_locale.as_deref())?;
    prepare_resolved(
        snapshot,
        request,
        limits,
        &resolved,
        CitableFields::new,
        CitationRepresentations::Clipboard,
    )
}

/// Compile only trusted formatting material, without waiting for a library.
pub(crate) fn warm(style: &str, locale: Option<&str>) -> Result<Prepared, FormatError> {
    let output = ResolvedOutput::new(style, locale)?;
    let style = &output.style;
    Ok(Prepared {
        json: json!({"style":style.rules,"numeric":style.traits.numeric,"sentence_titles":style.sentence_titles,
            "items":[],"cites":[],"keep_order":false,"locale":output.locale,"warm":true})
        .to_string(),
        xml: style.xml.clone(),
        language: output.language,
        outcomes: vec![],
        losses: vec![],
        notices: vec![],
        warnings: vec![],
        missing_details: false,
        empty: false,
        kind: RenderKind::Citation(CitationRepresentations::Clipboard),
    })
}

pub(crate) fn prepare_resolved(
    snapshot: &Snapshot,
    request: &CitationRequest,
    limits: &Limits,
    resolved: &ResolvedOutput,
    project_fields: FieldProjection,
    representations: CitationRepresentations,
) -> Result<Prepared, FormatError> {
    prepare_with(
        snapshot,
        request,
        limits,
        resolved,
        project_fields,
        representations,
        None,
    )
}

/// A document's citations as one sequence, `clusters` in document order.
/// Citations, never entries; numbers, year letters, positions and a note
/// style's first and subsequent notes follow the whole document.
pub(crate) fn prepare_document(
    snapshot: &Snapshot,
    request: &CitationRequest,
    limits: &Limits,
    resolved: &ResolvedOutput,
    clusters: &[crate::Cluster],
) -> Result<Prepared, FormatError> {
    let mut seen = vec![false; request.items.len()];
    for index in clusters.iter().flat_map(|cluster| &cluster.items) {
        // Every item in exactly one citation, in order.
        if seen.get(*index).copied() != Some(false) {
            return Err(FormatError::InvalidRequest);
        }
        seen[*index] = true;
    }
    if clusters.iter().any(|cluster| cluster.items.is_empty()) || seen.contains(&false) {
        return Err(FormatError::InvalidRequest);
    }
    prepare_with(
        snapshot,
        request,
        limits,
        resolved,
        CitableFields::new,
        CitationRepresentations::Clipboard,
        Some(clusters),
    )
}

fn prepare_with(
    snapshot: &Snapshot,
    request: &CitationRequest,
    limits: &Limits,
    resolved: &ResolvedOutput,
    project_fields: FieldProjection,
    representations: CitationRepresentations,
    clusters: Option<&[crate::Cluster]>,
) -> Result<Prepared, FormatError> {
    let style = &*resolved.style;
    let traits = style.traits;
    let locale = resolved.locale.clone();
    bounded_json(request, limits.input_bytes)?;
    if request
        .input_language
        .as_deref()
        .is_some_and(crate::output::unsupported_controls)
        || request.items.iter().any(|pick| {
            crate::output::unsupported_controls(&pick.item.key)
                || pick
                    .annotation
                    .as_ref()
                    .is_some_and(|id| crate::output::unsupported_controls(&id.key))
                || pick
                    .prefix
                    .iter()
                    .chain(&pick.suffix)
                    .any(|run| crate::output::unsupported_controls(&run.text))
        })
    {
        return Err(FormatError::InvalidRequest);
    }

    // Reference entries when the style numbers them, or when every reference
    // asks for its entry, through the request's form or its own.
    let entry = |form: CitationForm| matches!(form, CitationForm::BibliographyOnly | CitationForm::Full);
    let document = clusters.is_some();
    let mut cluster_size = vec![request.items.len(); request.items.len()];
    for cluster in clusters.into_iter().flatten() {
        for index in &cluster.items {
            cluster_size[*index] = cluster.items.len();
        }
    }
    let bibliography = !document
        && (traits.numeric
            || if request.items.is_empty() {
                entry(request.form)
            } else {
                request
                    .items
                    .iter()
                    .all(|pick| entry(pick.form.unwrap_or(request.form)))
            });
    // The validator may skip items it refuses, so each pick finds its own place.
    let size = |pick: &CitationItem| {
        request
            .items
            .iter()
            .position(|item| std::ptr::eq(item, pick))
            .map_or(request.items.len(), |index| cluster_size[index])
    };
    let checked = citation::check(snapshot, None, request, |pick| ItemSupport {
        details: false,
        locator: true,
        form: !refuses_form(
            style,
            pick.form.unwrap_or(request.form),
            bibliography,
            size(pick),
            pick.suppress_author,
        ),
    })
    .map_err(FormatError::Citation)?;
    // Keep sparse records out of a useful preview. With no detailed candidate,
    // the processor must decide output support before missing-details can win.
    let missing_details = !checked.iter().any(|checked| checked.is_ok_and(citation::has_details));
    let mut items = Vec::new();
    let mut cites = Vec::new();
    let mut ids = BTreeMap::<ItemRef, String>::new();
    let mut citable = BTreeMap::<ItemRef, serde_json::Map<String, Value>>::new();
    let mut outcomes = Vec::new();
    let mut losses = Vec::new();
    let mut notices = Vec::new();
    let mut warnings = Vec::new();
    let mut affixes = Vec::new();
    if document {
        // The whole document is the context these notices ask for.
    } else if traits.numeric {
        notices.extend([Notice::NeedsDocumentContext, Notice::ReferenceEntry]);
    } else if traits.note && !bibliography {
        notices.extend([Notice::NeedsDocumentContext, Notice::FullFirstNote]);
    }
    let mut remaining = limits.input_bytes;
    for (index, pick) in request.items.iter().enumerate() {
        let form = pick.form.unwrap_or(request.form);
        let record = match checked[index] {
            Ok(record) => record,
            Err(error) => {
                outcomes.push(ItemOutcome::Refused { item: index, error });
                continue;
            }
        };
        let has_details = citation::has_details(record);
        warnings.extend(record.warnings.iter().map(|code| CitationWarning {
            item: index,
            code: *code,
        }));
        let record = match citable.entry(pick.item.clone()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let bytes = bounded_json(&record.csl, remaining)?;
                remaining = remaining.saturating_sub(bytes.len());
                let value: serde_json::Map<String, Value> =
                    serde_json::from_slice(&bytes).map_err(|_| FormatError::InvalidRequest)?;
                let mut record = processor_fields(&project_fields(value))?;
                if traits.short_journals {
                    with_medline_abbreviation(&mut record);
                }
                if let Some(options) = resolved.document_options.filter(|_| document) {
                    options.apply(&mut record);
                }
                entry.insert(record)
            }
        };
        if style.sentence_titles
            && bibliography
            && record
                .get("title")
                .and_then(Value::as_str)
                .is_some_and(looks_title_cased)
            && record.get("language").and_then(Value::as_str).is_none_or(|language| {
                language
                    .split('-')
                    .next()
                    .is_some_and(|primary| primary.eq_ignore_ascii_case("en"))
            })
        {
            warnings.push(CitationWarning {
                item: index,
                code: CitationWarningCode::SentenceCaseExpected,
            });
        }
        // Name::OTHERS is source metadata for an incomplete name list, not an
        // institution named "others". citeproc has no data form for that marker.
        // Refuse this item rather than inventing missing authors or printing it.
        // When an item has authors, the in-text layouts of the styles checked
        // against Zotero print only these name lists; every other one is a
        // substitute after `author` or appears only in entries. A note style's
        // citation is a full note, so it is checked like an entry. A document
        // also generates a bibliography, even though its cites are in-text.
        let has_authors = named(record.get("author"));
        let citation_names = |field: &str| {
            traits.note || !has_authors || matches!(field, "author" | "composer" | "interviewer" | "recipient")
        };
        if record
            .iter()
            .filter(|(field, _)| document || bibliography || citation_names(field))
            .filter(|(field, _)| {
                matches!(
                    field.as_str(),
                    "author"
                        | "chair"
                        | "collection-editor"
                        | "compiler"
                        | "composer"
                        | "container-author"
                        | "contributor"
                        | "curator"
                        | "director"
                        | "editor"
                        | "editor-translator"
                        | "editorial-director"
                        | "executive-producer"
                        | "guest"
                        | "host"
                        | "illustrator"
                        | "interviewer"
                        | "narrator"
                        | "organizer"
                        | "original-author"
                        | "performer"
                        | "producer"
                        | "recipient"
                        | "reviewed-author"
                        | "script-writer"
                        | "series-creator"
                        | "translator"
                        | "commenter"
                )
            })
            .filter_map(|(field, value)| value.as_array().map(|names| (field, names)))
            .any(|(_, names)| {
                names
                    .iter()
                    .any(|name| name.get("literal").and_then(Value::as_str) == Some(ibis_core::model::OTHERS))
            })
        {
            outcomes.push(ItemOutcome::Refused {
                item: index,
                error: CitationError::UnsupportedForm,
            });
            continue;
        }
        // A numbered style's citation has no author form to name in a sentence.
        if matches!(form, CitationForm::AuthorOnly | CitationForm::Narrative)
            && (!has_authors || document && traits.numeric)
        {
            outcomes.push(ItemOutcome::Refused {
                item: index,
                error: CitationError::UnsupportedForm,
            });
            continue;
        }
        // A document never carries a citation with nothing to cite it by.
        if !has_details && (document || !missing_details) {
            outcomes.push(ItemOutcome::Refused {
                item: index,
                error: CitationError::MissingDetails,
            });
            continue;
        }
        let id = if let Some(id) = ids.get(&pick.item) {
            id.clone()
        } else {
            let id = format!("ibis-{}", items.len());
            let mut value = with_date_sorts(record);
            // Source identities and keys never become JavaScript object lookup keys.
            value.insert("id".into(), json!(id));
            items.push(Value::Object(value));
            ids.insert(pick.item.clone(), id.clone());
            id
        };
        let mut cite = json!({"id":id});
        for (present, field) in [
            (bibliography && !pick.prefix.is_empty(), LossField::Prefix),
            (bibliography && !pick.suffix.is_empty(), LossField::Suffix),
            // A citation's locator loss is found by rendering (see bridge.js).
            (bibliography && pick.locator.is_some(), LossField::Locator),
            (
                bibliography
                    && (pick.suppress_author || matches!(form, CitationForm::AuthorOnly | CitationForm::YearOnly)),
                LossField::AuthorSuppression,
            ),
        ] {
            if present {
                losses.push(Loss {
                    item: Some(index),
                    field,
                    reason: LossReason::Unsupported,
                });
            }
        }
        if !bibliography {
            if let Some(locator) = &pick.locator {
                cite["label"] = serde_json::to_value(locator.term).map_err(|_| FormatError::InvalidRequest)?;
                cite["locator"] = json!(
                    locator
                        .value
                        .chars()
                        .filter(|ch| !bidi_control(*ch))
                        .collect::<String>()
                );
            }
            // Rich affixes belong to the 0.4 builder. Omitting them is explicit,
            // never citeproc markup that could reinterpret literal input.
            // citeproc-js would read affix text as markup and curl its quotes, so
            // it sees inert placeholders and the bridge writes each affix in
            // every output format afterwards, with citeproc's own escaping.
            for (key, runs) in [("prefix", &pick.prefix), ("suffix", &pick.suffix)] {
                let mut runs = runs.clone();
                for run in &mut runs {
                    run.text.retain(|ch| !bidi_control(ch));
                }
                if runs.iter().any(|run| !run.text.is_empty()) {
                    let placeholder = placeholder(affixes.len(), key, &runs);
                    cite[key] = json!(placeholder);
                    affixes.push(json!({"placeholder": placeholder, "kind": key, "runs": runs}));
                }
            }
            cite["suppress-author"] = json!(pick.suppress_author || form == CitationForm::YearOnly);
            cite["author-only"] = json!(form == CitationForm::AuthorOnly);
            if form == CitationForm::YearOnly {
                cite["year-only"] = json!(true);
            }
            if form == CitationForm::Narrative {
                cite["narrative"] = json!(true);
            }
        }
        cites.push(cite);
        outcomes.push(ItemOutcome::Rendered { item: index });
    }
    if !document && traits.year_suffix && shares_author_and_year(&items) {
        notices.push(Notice::YearSuffixWithheld);
    }
    if bibliography && request.keep_order {
        losses.push(Loss {
            item: None,
            field: LossField::Order,
            reason: LossReason::Unsupported,
        });
    }
    let language = locale.clone().unwrap_or_else(|| style.language.clone());
    let mut body = json!({"style":style.rules,"numeric":traits.numeric,"sentence_titles":style.sentence_titles,"items":items,"cites":cites,"affixes":affixes,"bibliography":bibliography,"keep_order":request.keep_order,"locale":locale});
    if let Some(clusters) = clusters {
        body["clusters"] = json!(clusters);
    }
    let json = String::from_utf8(bounded_json(&body, limits.input_bytes)?).map_err(|_| FormatError::InvalidRequest)?;
    // Each placeholder (in its cite and in the affix list) must be the only
    // place its sentinel occurs, or the bridge could write an affix into a
    // record's own text.
    if json.matches(PLACEHOLDER_OPEN).count() != 2 * affixes.len()
        || json.matches(PLACEHOLDER_CLOSE).count() != 2 * affixes.len()
    {
        return Err(FormatError::InvalidRequest);
    }
    Ok(Prepared {
        json,
        xml: style.xml.clone(),
        language,
        outcomes,
        losses,
        notices,
        warnings,
        missing_details,
        // A document is formatted whole or not at all.
        empty: cites.is_empty() || document && cites.len() != request.items.len(),
        kind: if document {
            RenderKind::Document
        } else {
            RenderKind::Citation(representations)
        },
    })
}

/// Year letters (2026a, 2026b) depend on the document's whole reference list,
/// so the notice appears only when this request already holds two works that
/// may print the same names and year. It errs towards the notice: every name
/// variable counts whatever its role, names compare by particle and family
/// only, and two works without a year count as sharing one.
fn shares_author_and_year(items: &[Value]) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    items.iter().any(|item| {
        let year = year(item.get("issued"));
        let mut signatures: Vec<Vec<String>> = item
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(_, value)| value.as_array())
            .filter(|names| {
                !names.is_empty()
                    && names
                        .iter()
                        .all(|name| name.get("family").or_else(|| name.get("literal")).is_some())
            })
            .map(|names| names.iter().map(name).collect())
            .collect();
        if signatures.is_empty() {
            signatures.push(vec![text(item.get("title"))]);
        }
        signatures.sort();
        signatures.dedup();
        signatures.into_iter().any(|names| !seen.insert((names, year.clone())))
    })
}

fn name(name: &Value) -> String {
    let literal = text(name.get("literal"));
    if !literal.is_empty() {
        return literal;
    }
    [text(name.get("non-dropping-particle")), text(name.get("family"))]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A title looks title-cased when most of its longer words after the first
/// start with a capital. Sentence-case titles and proper nouns stay quiet.
fn looks_title_cased(title: &str) -> bool {
    let words: Vec<&str> = title
        .split(|ch: char| ch.is_whitespace() || ch == '-' || ch == '/')
        .skip(1)
        .map(|word| word.trim_matches(|ch: char| !ch.is_alphabetic()))
        .filter(|word| word.chars().count() >= 4)
        .collect();
    let capitals = words
        .iter()
        .filter(|word| word.chars().next().is_some_and(char::is_uppercase))
        .count();
    !words.is_empty() && capitals * 2 > words.len()
}

fn text(value: Option<&Value>) -> String {
    let value = match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    };
    value.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The year as printed, from date parts, a literal or a raw date.
fn year(issued: Option<&Value>) -> Option<String> {
    let issued = issued?;
    let parts = text(issued.pointer("/date-parts/0/0"));
    if !parts.is_empty() {
        return Some(parts);
    }
    let literal = text(issued.get("literal"));
    if !literal.is_empty() {
        return Some(literal);
    }
    let date = text(issued.get("raw"));
    let digits: String = date.chars().filter(char::is_ascii_digit).collect();
    (digits.len() == 4)
        .then_some(digits)
        .or_else(|| (!date.is_empty()).then_some(date))
}

/// A journal article without an abbreviated journal title of its own gets
/// its journal's MEDLINE abbreviation, when the list names exactly one.
fn with_medline_abbreviation(record: &mut serde_json::Map<String, Value>) {
    if record.get("type").and_then(Value::as_str) != Some("article-journal")
        || !text(record.get("container-title-short")).is_empty()
    {
        return;
    }
    let title = text(record.get("container-title"));
    let issns = text(record.get("ISSN"));
    if title.is_empty() && issns.is_empty() {
        return;
    }
    if let Some(short) = crate::journals::medline_abbreviation(&title, &issns) {
        record.insert("container-title-short".into(), Value::String(short));
    }
}

/// Only the filtered projection enters the processor's mutable envelope.
fn processor_fields(fields: &CitableFields) -> Result<serde_json::Map<String, Value>, FormatError> {
    if record_controls(fields.plain().values()) {
        return Err(FormatError::InvalidRequest);
    }
    let mut value = fields.plain().clone();
    if !fields.rich_text().is_empty() {
        value.insert(
            "ibis-rich-text".into(),
            serde_json::to_value(fields.rich_text()).map_err(|_| FormatError::InvalidRequest)?,
        );
    }
    Ok(value)
}

/// The record the processor reads. Private sort metadata never changes the
/// canonical source date or its rendering. The same year-letter parser owns
/// source detection and this numeric sort projection.
fn with_date_sorts(record: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    let mut value = record.clone();
    let sorts = date_sorts(record);
    if !sorts.is_empty() {
        value.insert("ibis-date-sort".into(), Value::Object(sorts));
    }
    value
}

/// One source record as the processor receives it, without its id.
#[cfg(test)]
pub(crate) fn processor_item(
    csl: serde_json::Map<String, Value>,
) -> Result<serde_json::Map<String, Value>, FormatError> {
    processor_fields(&CitableFields::new(csl)).map(|record| with_date_sorts(&record))
}

fn record_controls<'a>(values: impl Iterator<Item = &'a Value>) -> bool {
    let mut pending: Vec<_> = values.collect();
    while let Some(value) = pending.pop() {
        match value {
            Value::String(text) if crate::output::unsupported_controls(text) => return true,
            Value::Object(map) => pending.extend(map.values()),
            Value::Array(values) => pending.extend(values),
            _ => {}
        }
    }
    false
}

fn bidi_control(ch: char) -> bool {
    matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{206f}')
}

fn date_sorts(fields: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    fields
        .iter()
        .filter_map(|(field, date)| {
            if !matches!(
                field.as_str(),
                "issued"
                    | "event-date"
                    | "accessed"
                    | "original-date"
                    | "publication-date"
                    | "available-date"
                    | "submitted"
                    | "container"
            ) || date
                .get("date-parts")
                .is_some_and(|parts| !parts.as_array().is_some_and(Vec::is_empty))
            {
                return None;
            }
            let literal = date.get("literal").and_then(Value::as_str).or_else(|| {
                // A quoted raw override is a literal to the pinned date parser.
                let raw = date.get("raw")?.as_str()?.trim();
                raw.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
            })?;
            let (year, suffix) = ibis_core::citable::literal_year(literal)?;
            (year != 0).then(|| (field.clone(), json!({"year":year,"suffix":suffix.to_ascii_lowercase()})))
        })
        .collect()
}

/// Abort serialization at the boundary instead of allocating an unbounded JSON copy.
pub(crate) fn bounded_json<T: Serialize>(value: &T, limit: usize) -> Result<Vec<u8>, FormatError> {
    struct Bounded {
        bytes: Vec<u8>,
        limit: usize,
    }
    impl Write for Bounded {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.len() > self.limit.saturating_sub(self.bytes.len()) {
                return Err(io::Error::other("format input limit"));
            }
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Bounded {
        bytes: Vec::new(),
        limit,
    };
    serde_json::to_writer(&mut writer, value).map_err(|_| FormatError::ResourceLimit)?;
    Ok(writer.bytes)
}

/// A name list with at least one name that prints.
fn named(names: Option<&Value>) -> bool {
    names.and_then(Value::as_array).is_some_and(|names| {
        names.iter().any(|name| {
            ["literal", "family", "given"].into_iter().any(|field| {
                name.get(field)
                    .and_then(Value::as_str)
                    .is_some_and(|text| !text.trim().is_empty())
            })
        })
    })
}

/// Sentinels for affix placeholders. Requests whose text contains them are
/// refused, so a placeholder can only ever match itself.
pub(crate) const PLACEHOLDER_OPEN: char = '\u{E000}';
pub(crate) const PLACEHOLDER_CLOSE: char = '\u{E001}';

/// An inert stand-in for one affix. citeproc-js decides delimiter spacing from
/// a suffix's last and a prefix's first character when it is `;`, `.` or `,`,
/// so that character stays visible to it and is part of what gets replaced.
fn placeholder(index: usize, kind: &str, runs: &[TextRun]) -> String {
    let digits: String = index
        .to_string()
        .chars()
        .map(|d| char::from_u32(0xE010 + d.to_digit(10).unwrap_or(0)).unwrap_or(PLACEHOLDER_CLOSE))
        .collect();
    let token = format!("{PLACEHOLDER_OPEN}{digits}{PLACEHOLDER_CLOSE}");
    let text: String = runs.iter().map(|run| run.text.as_str()).collect();
    let edge = if kind == "prefix" {
        text.chars().next()
    } else {
        text.chars().next_back()
    };
    match edge.filter(|c| matches!(c, ';' | '.' | ',')) {
        Some(c) if kind == "prefix" => format!("{c}{token}"),
        Some(c) => format!("{token}{c}"),
        None => token,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_fields_exclude_private_data_before_normalizing_printed_text() {
        let fields = ibis_core::citable::CitableFields::new(
            serde_json::from_value(json!({
                "id": "http://zotero.org/users/12345/items/INVENTED",
                "note": "Private <\u{202e}memo>\ntitle: Invented title\npublisher: Invented Press",
                "annote": "Private annotation", "file": "/home/invented/private.pdf",
                "archive_location": "path=/home/invented/private.pdf",
                "abstract": {"memo": "Private"}, "URL": "https://localhost/private",
                "author": [{"family": "Doe", "given": "path=C:/private", "file": "Private"}],
                "issued": {"date-parts": [[2026]], "file": "Private"},
                "container-title": "Invented\ncontainer"
            }))
            .unwrap(),
        );
        let mut processor = processor_fields(&fields).unwrap();
        processor.remove("ibis-rich-text");
        assert_eq!(
            serde_json::to_value(processor).unwrap(),
            json!({
                "title": "Invented title", "publisher": "Invented Press",
                "author": [{"family": "Doe"}], "issued": {"date-parts": [[2026]]},
                "container-title": "Invented container"
            })
        );
    }

    #[test]
    fn only_a_title_cased_title_draws_the_sentence_case_note() {
        for title in [
            "Deep Learning for Vision",
            "Attention Is All You Need",
            "The Wider World: New Essays",
        ] {
            assert!(looks_title_cased(title), "{title}");
        }
        for title in [
            "Deep learning for vision",
            "Imaginary lanterns",
            "A history of the Rhine valley",
            "Cats",
            "On DNA",
        ] {
            assert!(!looks_title_cased(title), "{title}");
        }
    }
}

/// Rendering preferences stored with an editable document's CSL style.
#[derive(Debug, Clone, Copy, Default)]
pub struct DocumentOptions {
    pub include_url: bool,
    pub journal_abbreviations: bool,
}

impl DocumentOptions {
    fn apply(self, record: &mut serde_json::Map<String, Value>) {
        let kind = record.get("type").and_then(Value::as_str);
        let journal = kind == Some("article-journal");
        if !self.include_url
            && matches!(kind, Some("article-journal" | "article-magazine" | "article-newspaper"))
            && !text(record.get("page")).is_empty()
            && record.remove("URL").is_some()
        {
            record.remove("accessed");
        }
        if self.journal_abbreviations
            && journal
            && let Some(short) = record.get("container-title-short").cloned()
        {
            record.insert("container-title".into(), short);
            if let Some(Value::Object(rich)) = record.get_mut("ibis-rich-text") {
                if let Some(short) = rich.get("container-title-short").cloned() {
                    rich.insert("container-title".into(), short);
                } else {
                    rich.remove("container-title");
                }
            }
        }
    }
}

/// A validated style, language tag and bundled locale, resolved once before item work.
#[derive(Debug, Clone)]
pub struct ResolvedOutput {
    style: std::sync::Arc<catalog::Resolved>,
    locale: Option<String>,
    document_options: Option<DocumentOptions>,
    pub language: String,
}
impl ResolvedOutput {
    pub fn new(style: &str, locale: Option<&str>) -> Result<Self, FormatError> {
        Self::with_style(catalog::resolve(style)?, locale)
    }

    /// Apply editable-document preferences only to the processor's copy of the records.
    pub fn with_document_options(mut self, options: DocumentOptions) -> Self {
        self.document_options = Some(options);
        self
    }

    /// An independent local style already checked by the engine. Its rules go
    /// through the same resource limits as the bundled catalogue.
    pub fn custom(id: &str, xml: Arc<str>, language: Option<&str>, locale: Option<&str>) -> Result<Self, FormatError> {
        let language = language
            .map(catalog::locale_tag)
            .transpose()?
            .unwrap_or("en-US")
            .to_owned();
        let style = Arc::new(catalog::Resolved {
            id: id.to_owned(),
            rules: id.to_owned(),
            traits: style_traits(&xml),
            xml,
            language,
            forced_locale: None,
            sentence_titles: false,
            verified_forms: false,
        });
        Self::with_style(style, locale)
    }

    pub fn forms(&self) -> Vec<CitationForm> {
        forms(&self.style)
    }

    pub fn writes_entries(&self) -> bool {
        self.style.traits.numeric
    }

    fn with_style(style: std::sync::Arc<catalog::Resolved>, locale: Option<&str>) -> Result<Self, FormatError> {
        let locale = locale
            .map(catalog::locale_tag)
            .transpose()?
            .map(str::to_owned)
            .or_else(|| style.forced_locale.clone());
        let language = locale.clone().unwrap_or_else(|| style.language.clone());
        Ok(Self {
            style,
            locale,
            document_options: None,
            language,
        })
    }
}
