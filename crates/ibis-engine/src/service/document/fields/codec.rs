//! Zotero field envelopes and document preferences. Preserve opaque data
//! when the same manuscript moves between hosts.
use super::{EngineError, ErrorCode, FieldsApp, HeadingEdit, Map, Value, error, random_id};
use crate::settings::custom_styles;
use ibis_csl::DocumentOptions;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};
use serde_json::json;

const IBIS_PREFIX: &str = "https://ibiscite.org/styles/";
const STYLE_PREFIX: &str = "http://www.zotero.org/styles/";
pub(super) const SCHEMA: &str = "https://github.com/citation-style-language/schema/raw/master/csl-citation.json";
pub(super) const CITATION: &str = "ZOTERO_ITEM CSL_CITATION ";
pub(super) const BIBLIOGRAPHY: &str = "ZOTERO_BIBL ";
pub(super) const BIBLIOGRAPHY_END: &str = " CSL_BIBLIOGRAPHY";

/// A field as read: a citation's JSON, or the bibliography's.
pub(super) enum Read {
    Citation { json: Map<String, Value>, suffix: String },
    Bibliography { json: Value, suffix: String },
}

/// The style and language a document's citations are written in, which each
/// one carries. An app's Undo brings its text and codes back, but not the
/// document's preferences, so the citations know better than those do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Written {
    /// The document it was written in: a citation pasted from another counts
    /// only where there is nothing else to go by.
    session: String,
    pub(super) style: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) locale: Option<String>,
}

const WRITTEN: &str = "ibisStyle";

impl Written {
    /// What every citation says; nothing when they differ or one doesn't say.
    fn shared<'a>(codes: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut shared = None;
        for code in codes {
            let Some(Read::Citation { json, .. }) = Read::parse(code) else {
                continue;
            };
            // A field just put in says nothing yet.
            if !json.contains_key("citationItems") {
                continue;
            }
            let own = Self::deserialize(json.get(WRITTEN)?).ok()?;
            if shared.get_or_insert_with(|| own.clone()) != &own {
                return None;
            }
        }
        shared
    }

    pub(super) fn mark(&self, json: &mut Map<String, Value>) -> Result<(), EngineError> {
        let value = serde_json::to_value(self).map_err(|_| error(ErrorCode::Internal))?;
        json.insert(WRITTEN.into(), value);
        Ok(())
    }

    /// How Ibis notes in the preferences what it wrote there. Where the note
    /// and the style differ, another program chose the style since.
    fn note(style: &str, locale: Option<&str>) -> String {
        format!("{style} {}", locale.unwrap_or_default())
    }
}

impl super::FieldsRequest {
    /// A return to a previous style needs stronger evidence than a refresh.
    /// A copied citation, a partial conversion or stale preferences after
    /// Word's Undo must not decide which style to offer.
    pub fn confirmed_word_style(&self) -> Option<String> {
        if self.app != FieldsApp::Word {
            return None;
        }
        let prefs = Prefs::read(self.prefs.as_deref()?, self.app, None)?;
        let mut cited = false;
        for field in &self.fields {
            if let Read::Citation { json, .. } = Read::parse(&field.code)? {
                let written = Written::deserialize(json.get(WRITTEN)?).ok()?;
                if written.session.is_empty()
                    || written != prefs.written
                    || json.get("citationItems")?.as_array()?.is_empty()
                {
                    return None;
                }
                cited = true;
            }
        }
        cited.then_some(prefs.written.style)
    }
}

/// What a request changes in the stored preferences; an empty language
/// leaves it to the style.
#[derive(Clone, Copy, Default)]
pub(super) struct Change<'a> {
    pub(super) style: Option<&'a str>,
    pub(super) locale: Option<&'a str>,
    pub(super) options: Option<DocumentOptions>,
    pub(super) deferred: bool,
}

/// The preferences the document's citations are written in: those stored,
/// unless an Undo brought back citations from before Ibis last changed them,
/// or the document lost them.
pub(super) fn settled<'a>(
    app: FieldsApp,
    stored: Option<&str>,
    codes: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let stored = stored.filter(|xml| !xml.is_empty());
    let Some(written) = Written::shared(codes) else {
        return stored.map(str::to_owned);
    };
    let change = Change {
        style: Some(&written.style),
        locale: Some(written.locale.as_deref().unwrap_or_default()),
        options: None,
        deferred: false,
    };
    let Some(xml) = stored else {
        let new = Prefs::fresh(&written.style, app, &written.session);
        return Prefs::read(&new, app, Some(change)).map(|prefs| prefs.xml);
    };
    let ours = Prefs::read(xml, app, None).is_some_and(|prefs| {
        prefs.written.session == written.session
            && prefs.written != written
            && prefs.note == Some(Written::note(&prefs.written.style, prefs.written.locale.as_deref()))
    });
    if !ours {
        return Some(xml.to_owned());
    }
    Prefs::read(xml, app, Some(change)).map(|prefs| prefs.xml)
}

/// The document's preferences as stored and the values needed for rendering.
pub(super) struct Prefs {
    stamp: Option<(std::ops::Range<usize>, String)>,
    insert: Option<std::ops::Range<usize>>,
    pub(super) xml: String,
    pub(super) written: Written,
    pub(super) title: Option<String>,
    /// The style and language Ibis last wrote here.
    note: Option<String>,
    pub(super) options: DocumentOptions,
    /// The request takes the document out of a note style.
    pub(super) left_notes: bool,
    /// Writer kept these citations itself. A Word file that still says so was
    /// saved from Writer without turning them into Word's fields.
    pub(super) from_writer: bool,
}

/// Keep just our document and step identities apart from the preferences
/// a person chose. A change of style can rewrite the rest of the XML.
pub(crate) fn stamp(app: FieldsApp, xml: &str, put: Option<&str>) -> Option<(String, Option<String>)> {
    let prefs = Prefs::read(xml, app, None)?;
    let mut out = xml.to_owned();
    let mut old = None;
    let mut at = match prefs.insert {
        Some(span) if span.is_empty() => span,
        _ if put.is_none() => 0..0,
        _ => return None,
    };
    if let Some((span, held)) = prefs.stamp {
        at = span;
        old = Some(held);
    }
    let new = put
        .map(|value| format!(r#"<pref name="ibisStep" value="{value}"/>"#))
        .unwrap_or_default();
    out.replace_range(at, &new);
    Some((out, old))
}

/// Compare the instruction, without Word's padding or Writer's mark name.
/// The order of works in an array matters. JSON object order does not.
pub(crate) fn instruction(code: &str) -> Option<Value> {
    let mut value = match Read::parse(code)? {
        Read::Citation { json, .. } => Value::Object(json),
        Read::Bibliography { json, .. } => json,
    };
    value.sort_all_objects();
    Some(value)
}

/// Undo of a pasted field keeps the copy's new identity.
pub(crate) fn with_id(app: FieldsApp, code: &str, name: &str) -> Option<String> {
    let Read::Citation { mut json, suffix } = Read::parse(code)? else {
        return None;
    };
    json.insert(
        "citationID".into(),
        Value::String(name.strip_prefix("citation ")?.into()),
    );
    citation_code(app, &json, &suffix).ok()
}

pub(crate) fn spot(code: &str) -> Option<String> {
    match Read::parse(code)? {
        Read::Citation { json, .. } => {
            let id = json.get("citationID")?.as_str()?;
            (!id.trim().is_empty() && !id.contains(char::is_control)).then(|| format!("citation {id}"))
        }
        Read::Bibliography { .. } => Some("bibliography".into()),
    }
}

impl Read {
    pub(super) fn parse(code: &str) -> Option<Self> {
        let code = code.trim_start();
        let code = code.strip_prefix("ADDIN ").unwrap_or(code);
        if let Some(rest) = code.strip_prefix(CITATION) {
            let (json, suffix) = first_json(rest)?;
            Some(Self::Citation {
                json: json.as_object()?.clone(),
                suffix: checked_suffix(suffix)?,
            })
        } else if let Some(rest) = code.strip_prefix(BIBLIOGRAPHY) {
            let (json, suffix) = first_json(rest)?;
            json.is_object().then_some(())?;
            let suffix = suffix.strip_prefix(BIBLIOGRAPHY_END.trim())?.trim();
            Some(Self::Bibliography {
                json,
                suffix: checked_suffix(suffix)?,
            })
        } else {
            None
        }
    }

    pub(super) fn same(&self, json: &Map<String, Value>) -> bool {
        matches!(self, Self::Citation { json: old, .. } if old == json)
    }
}

/// The JSON at the start of `text`, and what follows it (a LibreOffice mark's `RND…`).
pub(super) fn first_json(text: &str) -> Option<(Value, &str)> {
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    let json = values.next()?.ok()?;
    let rest = text[values.byte_offset()..].trim();
    Some((json, rest))
}

pub(super) fn citation_code(app: FieldsApp, json: &Map<String, Value>, suffix: &str) -> Result<String, EngineError> {
    let json = serde_json::to_string(json).map_err(|_| error(ErrorCode::Internal))?;
    Ok(app.wrap(format!("{CITATION}{json}"), suffix))
}

/// The heading Ibis wrote over a list, which the list itself remembers.
const HEADING: &str = "ibisHeading";

/// The code of a list whose heading Ibis writes with it.
pub(crate) fn with_heading(code: &str, heading: &str) -> String {
    if heading_of(code).is_some() {
        return code.to_owned();
    }
    code.replacen('{', &format!("{{\"{HEADING}\":{},", json!(heading.trim())), 1)
}

/// An empty list in the field that was made for it.
pub(super) fn new_list(code: &str) -> Value {
    let mut json = json!({"uncited": [], "omitted": [], "custom": []});
    if let Some(heading) = heading_of(code) {
        json[HEADING] = json!(heading);
    }
    json
}

fn heading_of(code: &str) -> Option<String> {
    let Read::Bibliography { json, .. } = Read::parse(code)? else {
        return None;
    };
    json.get(HEADING)?.as_str().map(str::to_owned)
}

/// The list's new heading, if Ibis wrote the one it has.
pub(super) fn rename_heading(json: &mut Value, heading: &str) {
    if json.get(HEADING).is_some() && !heading.is_empty() {
        json[HEADING] = json!(heading);
    }
}

impl HeadingEdit {
    /// What a change from one code to the other does to the heading Ibis wrote.
    pub(crate) fn between(expect: &str, code: &str) -> Option<Self> {
        let was = heading_of(expect)?;
        let now = heading_of(code).unwrap_or_default();
        (now != was).then_some(Self { was, now })
    }
}

pub(super) fn bibliography_code(app: FieldsApp, json: &Value, suffix: &str) -> Result<String, EngineError> {
    let json = serde_json::to_string(json).map_err(|_| error(ErrorCode::Internal))?;
    Ok(app.wrap(format!("{BIBLIOGRAPHY}{json}{BIBLIOGRAPHY_END}"), suffix))
}

fn checked_suffix(suffix: &str) -> Option<String> {
    if !suffix.is_empty() {
        let id = suffix.strip_prefix("RND")?;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
    }
    Some(suffix.to_owned())
}

impl FieldsApp {
    fn wrap(self, code: String, suffix: &str) -> String {
        match self {
            Self::Word => format!(" ADDIN {code} "),
            Self::GoogleDocs => code,
            Self::Libreoffice if suffix.is_empty() => format!("{code} RND{}", random_id(10)),
            Self::Libreoffice => format!("{code} {suffix}"),
        }
    }

    fn field_type(self) -> &'static str {
        match self {
            Self::Word => "Field",
            Self::Libreoffice => "ReferenceMark",
            Self::GoogleDocs => "NamedRange",
        }
    }

    pub(super) fn needs_conversion(self, code: &str) -> bool {
        let word = code.trim_start().starts_with("ADDIN ");
        let writer = code
            .split_whitespace()
            .next_back()
            .is_some_and(|last| last.starts_with("RND"));
        word != (self == Self::Word) || writer != (self == Self::Libreoffice)
    }
}

/// `code` in `app`'s wrapper, its JSON kept to the letter: what a document's
/// citation is called when another program is about to hold it. None when it
/// is no Zotero field or already right.
pub(super) fn rewrap(app: FieldsApp, code: &str) -> Option<String> {
    if !app.needs_conversion(code) {
        return None;
    }
    let code = code.trim();
    let code = code.strip_prefix("ADDIN ").unwrap_or(code).trim_start();
    if !(code.starts_with(CITATION) || code.starts_with(BIBLIOGRAPHY)) {
        return None;
    }
    let code = match code.rsplit_once(' ') {
        Some((rest, last)) if last.starts_with("RND") && checked_suffix(last).is_some() => rest,
        _ => code,
    };
    Some(app.wrap(code.trim_end().to_owned(), ""))
}

const NOTE_FOOTNOTES: &str = r#"<pref name="noteType" value="1"/>"#;

// Zotero reads id. Keep the exact local file identity alongside it, even
// for a derivative whose author left a bundled style's URL in the file.
fn style_attributes(style: &str) -> String {
    use quick_xml::escape::escape;
    if let Some((title, url)) = custom_styles::document_info(style) {
        let url = url.unwrap_or_else(|| format!("{IBIS_PREFIX}{style}"));
        return format!(
            r#"id="{url}" ibisStyle="{style}" ibisSource="{url}" ibisTitle="{}""#,
            escape(&title)
        );
    }
    format!(r#"id="{STYLE_PREFIX}{}""#, escape(style))
}

impl Prefs {
    /// The preferences of a document that had none.
    pub(super) fn fresh(style: &str, app: FieldsApp, session: &str) -> String {
        let note = Written::note(style, None);
        let notes = custom_styles::resolve(style, None)
            .map(|style| style.writes_notes())
            .unwrap_or(false);
        let field_type = app.field_type();
        // The oldest Zotero these are written for, not the one installed here. Zotero names it
        // only when it is too old for a document, and puts its own number in at its next change.
        format!(
            concat!(
                r#"<data data-version="3" zotero-version="10.0"><session id="{session}"/>"#,
                r#"<style {style} hasBibliography="1" bibliographyStyleHasBeenSet="0"/>"#,
                r#"<prefs><pref name="fieldType" value="{field_type}"/>{note}"#,
                r#"<pref name="includeURL" value="false"/>"#,
                r#"<pref name="automaticJournalAbbreviations" value="true"/>"#,
                r#"<pref name="{written}" value="{noted}"/></prefs></data>"#
            ),
            session = quick_xml::escape::escape(session),
            style = style_attributes(style),
            field_type = field_type,
            note = if notes { NOTE_FOOTNOTES } else { "" },
            written = WRITTEN,
            noted = quick_xml::escape::escape(&note),
        )
    }

    /// Patch only the host settings and the requested changes. Keep unknown
    /// elements, attributes and their formatting intact.
    pub(super) fn read(xml: &str, app: FieldsApp, change: Option<Change<'_>>) -> Option<Self> {
        let requested = change.and_then(|change| change.style);
        let mut reader = quick_xml::Reader::from_str(xml);
        let mut result = Self {
            xml: xml.to_owned(),
            stamp: None,
            insert: None,
            written: Written {
                session: String::new(),
                style: String::new(),
                locale: None,
            },
            title: None,
            note: None,
            options: DocumentOptions::default(),
            left_notes: false,
            from_writer: false,
        };
        let mut depth = 0usize;
        let mut data_end = None;
        let mut prefs = None;
        let mut in_prefs = false;
        let mut field_type = None;
        let mut note = None;
        let mut noted = None;
        let mut urls = Vec::new();
        let mut journals = Vec::new();
        let mut delays = Vec::new();
        let mut changes = Vec::new();
        loop {
            let start = reader.buffer_position() as usize;
            let event = reader.read_event().ok()?;
            let end = reader.buffer_position() as usize;
            let opens = matches!(event, Event::Start(_));
            match event {
                Event::Start(tag) | Event::Empty(tag) => {
                    // The reader borrows each attribute from the tag. Keep its exact
                    // span so that changing one leaves the others byte for byte.
                    let raw: &str = tag.as_ref();
                    let offset = |part: &str| {
                        let at = part.as_ptr().addr().checked_sub(raw.as_ptr().addr())?;
                        (at <= raw.len()).then_some(start + 1 + at)
                    };
                    let mut attrs = Vec::new();
                    for attr in tag.attributes() {
                        let attr = attr.ok()?;
                        let key = attr.key.as_ref().to_owned();
                        let span = offset(attr.key.as_ref())?..offset(&attr.value)? + attr.value.len() + 1;
                        let value = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?;
                        attrs.push((key, value.into_owned(), span));
                    }
                    let attr = |key: &str| attrs.iter().find(|(k, _, _)| k == key);
                    let get = |key: &str| attr(key).map(|(_, v, _)| v.as_str());
                    match (depth, tag.name().as_ref()) {
                        (0, "data") if opens && data_end.is_none() => {
                            if get("data-version")?.parse::<u32>().ok()? > 3 {
                                return None;
                            }
                        }
                        (0, _) => return None,
                        (1, "session") => result.written.session = get("id").unwrap_or_default().into(),
                        (1, "style") => {
                            if !result.written.style.is_empty() {
                                return None;
                            }
                            let id = get("id")?;
                            let external = custom_styles::zotero_slug(id)
                                .or_else(|| id.strip_prefix(IBIS_PREFIX).filter(|s| custom_styles::valid(s)))
                                .unwrap_or(id);
                            // A co-author may have changed id in Zotero.
                            let local =
                                get("ibisStyle").filter(|s| get("ibisSource") == Some(id) && custom_styles::valid(s));
                            let old = local.unwrap_or(external);
                            if local.is_some() && requested.is_none_or(|style| style == old) {
                                result.title = get("ibisTitle")
                                    .filter(|s| !s.is_empty() && s.len() <= 256)
                                    .map(String::from);
                            }
                            if old.is_empty() {
                                return None;
                            }
                            let locale = get("locale").filter(|s| !s.is_empty());
                            let wanted = change.and_then(|change| change.locale);
                            let wanted = wanted.map_or(locale, |locale| Some(locale).filter(|s| !s.is_empty()));
                            result.written.locale = wanted.map(String::from);
                            result.written.style = old.into();
                            let style = requested.unwrap_or(old);
                            if style != old {
                                changes.push((attr("id")?.2.clone(), style_attributes(style)));
                                for key in ["ibisStyle", "ibisSource", "ibisTitle"] {
                                    if let Some((_, _, span)) = attr(key) {
                                        changes.push((span.start - 1..span.end, String::new()));
                                    }
                                }
                            }
                            if wanted != locale {
                                let at = end - if opens { 1 } else { 2 };
                                let span = attr("locale").map_or(at..at, |(_, _, span)| span.start - 1..span.end);
                                let language = wanted.map_or_else(String::new, |tag| {
                                    format!(r#" locale="{}""#, quick_xml::escape::escape(tag))
                                });
                                changes.push((span, language));
                            }
                        }
                        (1, "prefs") => {
                            if prefs.is_some() {
                                return None;
                            }
                            in_prefs = opens;
                            prefs = Some(if opens { end..end } else { end - 2..end });
                        }
                        (2, "pref") if in_prefs => {
                            let name = get("name")?;
                            let value = get("value")?;
                            let enabled = matches!(value, "true" | "1");
                            match name {
                                "fieldType" | "noteType" | WRITTEN | "ibisStep" => {
                                    if opens && !reader.read_to_end(tag.name()).ok()?.is_empty() {
                                        return None;
                                    }
                                    let slot = match name {
                                        "fieldType" => &mut field_type,
                                        "noteType" => &mut note,
                                        "ibisStep" => &mut result.stamp,
                                        _ => &mut noted,
                                    };
                                    if slot
                                        .replace((start..reader.buffer_position() as usize, value.to_owned()))
                                        .is_some()
                                    {
                                        return None;
                                    }
                                    continue;
                                }
                                "delayCitationUpdates" => {
                                    result.options.delay_updates = enabled;
                                    delays.push(attr("value")?.2.clone());
                                }
                                "includeURL" => {
                                    result.options.include_url = enabled;
                                    urls.push(attr("value")?.2.clone());
                                }
                                "automaticJournalAbbreviations" => {
                                    result.options.journal_abbreviations = enabled;
                                    journals.push(attr("value")?.2.clone());
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                    depth += usize::from(opens);
                }
                Event::End(_) => {
                    depth = depth.checked_sub(1)?;
                    if depth == 1 {
                        in_prefs = false;
                    }
                    if depth == 0 {
                        data_end = Some(start);
                    }
                }
                Event::Text(text) if depth == 0 && !text.as_ref().trim().is_empty() => return None,
                Event::DocType(_) | Event::GeneralRef(_) | Event::CData(_) if depth == 0 => return None,
                Event::Eof => break,
                _ => {}
            }
        }
        let end = data_end?;
        result.insert.clone_from(&prefs);
        if depth != 0 || result.written.style.is_empty() {
            return None;
        }
        result.from_writer = field_type
            .as_ref()
            .is_some_and(|(_, value)| value == FieldsApp::Libreoffice.field_type());
        let mut insert = String::new();
        if let Some(options) = change.and_then(|change| change.options) {
            for (name, spans, old, wanted) in [
                ("includeURL", urls, result.options.include_url, options.include_url),
                (
                    "automaticJournalAbbreviations",
                    journals,
                    result.options.journal_abbreviations,
                    options.journal_abbreviations,
                ),
                (
                    "delayCitationUpdates",
                    delays,
                    result.options.delay_updates,
                    options.delay_updates,
                ),
            ] {
                if old != wanted {
                    if spans.is_empty() {
                        insert.push_str(&format!(r#"<pref name="{name}" value="{wanted}"/>"#));
                    }
                    for span in spans {
                        changes.push((span, format!(r#"value="{wanted}""#)));
                    }
                }
            }
            result.options = options;
        }
        let kind = app.field_type();
        if field_type.as_ref().is_none_or(|(_, value)| value != kind) {
            let field = format!(r#"<pref name="fieldType" value="{kind}"/>"#);
            if let Some((span, _)) = field_type {
                changes.push((span, field));
            } else {
                insert.push_str(&field);
            }
        }
        if let Some(style) = requested.filter(|s| *s != result.written.style) {
            // Only the document can say so for a style Ibis does not carry.
            result.left_notes = custom_styles::resolve(&result.written.style, None)
                .map(|style| style.writes_notes())
                .unwrap_or_else(|_| {
                    note.as_ref()
                        .is_some_and(|(_, kind)| matches!(kind.as_str(), "1" | "2"))
                });
            result.written.style = style.into();
            let notes = custom_styles::resolve(style, None)
                .map(|style| style.writes_notes())
                .unwrap_or(false);
            if let Some((span, kind)) = note {
                if !notes {
                    changes.push((span, String::new()));
                } else if kind != "2" && kind != "1" {
                    changes.push((span, NOTE_FOOTNOTES.into()));
                }
            } else if notes {
                insert.push_str(NOTE_FOOTNOTES);
            }
        }
        let signed = Written::note(&result.written.style, result.written.locale.as_deref());
        if change.is_some_and(|c| !c.deferred) && noted.as_ref().is_none_or(|(_, old)| *old != signed) {
            let pref = format!(
                r#"<pref name="{WRITTEN}" value="{}"/>"#,
                quick_xml::escape::escape(&signed)
            );
            if let Some((span, _)) = noted.take() {
                changes.push((span, pref));
            } else {
                insert.push_str(&pref);
            }
            result.note = Some(signed);
        } else {
            result.note = noted.map(|(_, old)| old);
        }
        if !insert.is_empty() {
            changes.push(match prefs {
                Some(span) if span.is_empty() => (span, insert),
                Some(span) => (span, format!(">{insert}</prefs>")),
                None => (end..end, format!("<prefs>{insert}</prefs>")),
            });
        }
        changes.sort_by_key(|(span, _)| (span.start, span.end));
        for (span, replacement) in changes.into_iter().rev() {
            result.xml.replace_range(span, &replacement);
        }
        Some(result)
    }
}
