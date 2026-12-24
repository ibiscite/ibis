//! Zotero field envelopes and document preferences. Preserve opaque data
//! when the same manuscript moves between hosts.
use super::{EngineError, ErrorCode, FieldsApp, Map, Value, error, random_id};
use ibis_csl::DocumentOptions;
use quick_xml::events::Event;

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

/// The document's preferences as stored and the values needed for rendering.
pub(super) struct Prefs {
    pub(super) xml: String,
    pub(super) style: String,
    pub(super) locale: Option<String>,
    pub(super) options: DocumentOptions,
    pub(super) delay_updates: bool,
    /// The request takes the document out of a note style, or it had no style.
    pub(super) left_notes: bool,
    /// Writer kept these citations itself. A Word file that still says so was
    /// saved from Writer without turning them into Word's fields.
    pub(super) from_writer: bool,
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

impl Prefs {
    pub(super) fn new(style: &str, app: FieldsApp) -> Self {
        let notes = ibis_csl::Formatter::style_writes_notes(style).unwrap_or(false);
        let field_type = app.field_type();
        let xml = format!(
            concat!(
                r#"<data data-version="3" zotero-version="10.0"><session id="{session}"/>"#,
                r#"<style id="{prefix}{style}" hasBibliography="1" bibliographyStyleHasBeenSet="0"/>"#,
                r#"<prefs><pref name="fieldType" value="{field_type}"/>{note}"#,
                r#"<pref name="includeURL" value="false"/>"#,
                r#"<pref name="automaticJournalAbbreviations" value="false"/></prefs></data>"#
            ),
            session = random_id(8),
            prefix = STYLE_PREFIX,
            style = quick_xml::escape::escape(style),
            field_type = field_type,
            note = if notes { NOTE_FOOTNOTES } else { "" },
        );
        Self {
            xml,
            style: style.into(),
            locale: None,
            options: DocumentOptions::default(),
            delay_updates: false,
            left_notes: true,
            from_writer: false,
        }
    }

    /// Patch only the host and style settings. Keep unknown elements and
    /// formatting intact, including when no change is necessary.
    pub(super) fn read(xml: &str, app: FieldsApp, requested: Option<&str>) -> Option<Self> {
        let mut reader = quick_xml::Reader::from_str(xml);
        let mut result = Self {
            xml: xml.to_owned(),
            style: String::new(),
            locale: None,
            options: DocumentOptions::default(),
            delay_updates: false,
            left_notes: false,
            from_writer: false,
        };
        let mut depth = 0usize;
        let mut data_end = None;
        let mut prefs = None;
        let mut in_prefs = false;
        let mut field_type = None;
        let mut note = None;
        let mut changes = Vec::new();
        loop {
            let start = reader.buffer_position() as usize;
            let event = reader.read_event().ok()?;
            let end = reader.buffer_position() as usize;
            let opens = matches!(event, Event::Start(_));
            match event {
                Event::Start(mut tag) | Event::Empty(mut tag) => {
                    let mut attrs = Vec::new();
                    for attr in tag.attributes() {
                        let attr = attr.ok()?;
                        let key = attr.key.as_ref().to_owned();
                        let value = attr.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok()?;
                        attrs.push((key, value.into_owned()));
                    }
                    let get = |key: &str| attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
                    match (depth, tag.name().as_ref()) {
                        (0, "data") if opens && data_end.is_none() => {
                            if get("data-version")?.parse::<u32>().ok()? > 3 {
                                return None;
                            }
                        }
                        (0, _) => return None,
                        (1, "style") => {
                            if !result.style.is_empty() {
                                return None;
                            }
                            let id = get("id")?;
                            let old = id.strip_prefix(STYLE_PREFIX).unwrap_or(id);
                            if old.is_empty() {
                                return None;
                            }
                            result.locale = get("locale").filter(|s| !s.is_empty()).map(String::from);
                            result.style = old.into();
                            if let Some(style) = requested.filter(|s| *s != old) {
                                tag.clear_attributes();
                                let id = format!("{STYLE_PREFIX}{style}");
                                for (key, value) in &attrs {
                                    tag.push_attribute((
                                        key.as_str(),
                                        if key == "id" { id.as_str() } else { value.as_str() },
                                    ));
                                }
                                let text = tag.as_ref();
                                changes.push((start..end, format!("<{text}{}>", if opens { "" } else { "/" })));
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
                                "fieldType" | "noteType" => {
                                    if opens && !reader.read_to_end(tag.name()).ok()?.is_empty() {
                                        return None;
                                    }
                                    let slot = if name == "fieldType" {
                                        &mut field_type
                                    } else {
                                        &mut note
                                    };
                                    if slot
                                        .replace((start..reader.buffer_position() as usize, value.to_owned()))
                                        .is_some()
                                    {
                                        return None;
                                    }
                                    continue;
                                }
                                "delayCitationUpdates" => result.delay_updates = enabled,
                                "includeURL" => result.options.include_url = enabled,
                                "automaticJournalAbbreviations" => result.options.journal_abbreviations = enabled,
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
        if depth != 0 || result.style.is_empty() {
            return None;
        }
        result.from_writer = field_type
            .as_ref()
            .is_some_and(|(_, value)| value == FieldsApp::Libreoffice.field_type());
        let mut insert = String::new();
        let kind = app.field_type();
        if field_type.as_ref().is_none_or(|(_, value)| value != kind) {
            let field = format!(r#"<pref name="fieldType" value="{kind}"/>"#);
            if let Some((span, _)) = field_type {
                changes.push((span, field));
            } else {
                insert.push_str(&field);
            }
        }
        if let Some(style) = requested.filter(|s| *s != result.style) {
            // Only the document can say so for a style Ibis does not carry.
            result.left_notes = ibis_csl::Formatter::style_writes_notes(&result.style).unwrap_or_else(|_| {
                note.as_ref()
                    .is_some_and(|(_, kind)| matches!(kind.as_str(), "1" | "2"))
            });
            result.style = style.into();
            let notes = ibis_csl::Formatter::style_writes_notes(style).unwrap_or(false);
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
