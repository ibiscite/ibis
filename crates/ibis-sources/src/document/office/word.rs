//! Editable Word controls. The package adapter owns only the contents of
//! explicitly tagged controls and its own document data.
use super::archive::Archive;
use super::docx::{BODY, bibliography_xml, run_xml, story_part};
use super::xml::{attribute, escape, reference, validate};
use super::{Bibliography, Kind, Refusal, kind};
use crate::document::{WordRefusal, WordScan, WordState, WordWrite, word_rendered, word_visible};
use ibis_core::contract::Fingerprint;
use quick_xml::{
    NsReader, XmlVersion,
    events::{BytesStart, Event},
    name::{NamespaceResolver, ResolveResult},
};
use std::collections::BTreeSet;
use std::ops::Range;

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const PREFIX: &str = "ibis:cite:";
const BIBLIOGRAPHY: &str = "ibis:bibliography";
const DATA_NAMESPACE: &str = "urn:ibiscite:word-citations:1";
const DATA: &str = "customXml/ibis-word.xml";
const DATA_RELS: &str = "customXml/_rels/ibis-word.xml.rels";
const DATA_PROPS: &str = "customXml/ibis-word-properties.xml";
const DOCUMENT_RELS: &str = "word/_rels/document.xml.rels";
const TYPES: &str = "[Content_Types].xml";
const RELS_NAMESPACE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPES_NAMESPACE: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const REL_TYPE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

struct Control {
    depth: usize,
    content: Option<Range<usize>>,
    tag: Option<String>,
    tags: usize,
    safe: bool,
    text: String,
}

struct Document {
    xml: String,
    citations: Vec<Occurrence>,
    bibliography: Range<usize>,
    state: Option<(String, WordState)>,
}

struct Occurrence {
    id: String,
    content: Range<usize>,
    visible: Fingerprint,
}

pub(in crate::document) fn scan(bytes: &[u8]) -> Result<WordScan, WordRefusal> {
    let mut archive = Archive::open(bytes)?;
    let document = read(&mut archive)?;
    Ok(WordScan {
        ids: document.citations.into_iter().map(|occurrence| occurrence.id).collect(),
        state: document.state.map(|(_, state)| state),
    })
}

pub(in crate::document) fn write(bytes: &[u8], updates: &WordWrite) -> Result<Vec<u8>, WordRefusal> {
    let mut archive = Archive::open(bytes)?;
    let mut document = read(&mut archive)?;
    let mut replacements = Vec::new();
    for occurrence in &document.citations {
        let id = &occurrence.id;
        let next = updates.state.citations.get(id).ok_or(Refusal::Mismatch)?;
        let prior = document.state.as_ref().and_then(|(_, state)| state.citations.get(id));
        match updates.citations.get(id) {
            Some(runs) if next.rendered == word_rendered(runs)? && next.visible == word_visible(runs) => {
                replacements.push((
                    occurrence.content.clone(),
                    runs.iter().map(|run| run_xml(&[], run)).collect(),
                ));
            }
            None if prior == Some(next) => {}
            _ => return Err(Refusal::Mismatch.into()),
        }
    }
    if updates.state.citations.len() != document.citations.len()
        || !updates.state.has_exact_references()
        || updates
            .citations
            .keys()
            .any(|id| !updates.state.citations.contains_key(id))
    {
        return Err(Refusal::Mismatch.into());
    }
    let mut bibliography = bibliography_xml(
        &Bibliography {
            at: None,
            entries: updates.entries.clone(),
            hanging_indent: updates.hanging_indent,
        },
        &[],
        &[],
    );
    if bibliography.is_empty() {
        bibliography.push_str("<w:p/>");
    }
    replacements.push((document.bibliography, bibliography));
    replacements.sort_unstable_by_key(|(range, _)| range.start);
    for (range, content) in replacements.into_iter().rev() {
        document.xml.replace_range(
            range,
            &format!(
                "<w:sdtContent xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\">{content}</w:sdtContent>"
            ),
        );
    }

    let data = serde_json::to_string(&updates.state).map_err(|_| Refusal::Damaged)?;
    let data = format!("<citations xmlns=\"{DATA_NAMESPACE}\" json=\"{}\"/>", escape(&data));
    if let Some((name, _)) = &document.state {
        return Ok(archive.rewrite(&[(BODY, document.xml), (name, data)])?);
    }

    let package = initialize(&mut archive)?;
    Ok(archive.rewrite(&[
        (BODY, document.xml),
        (DATA, data),
        (DOCUMENT_RELS, package.document_rels),
        (TYPES, package.types),
        (DATA_RELS, package.data_rels),
        (DATA_PROPS, package.properties),
    ])?)
}

fn read(archive: &mut Archive<'_>) -> Result<Document, WordRefusal> {
    if kind(archive)? != Kind::Docx {
        return Err(Refusal::Unsupported.into());
    }
    let xml = archive.text(BODY)?.ok_or(Refusal::Damaged)?;
    let mut citations = Vec::new();
    let mut bibliography = None;
    let mut seen = BTreeSet::new();
    for mut occurrence in controls(&xml, true)? {
        if !seen.insert(occurrence.id.clone()) {
            return Err(WordRefusal::AmbiguousControl);
        }
        if let Some(id) = occurrence.id.strip_prefix(PREFIX) {
            if !crate::document::word_id(id) {
                return Err(Refusal::Mismatch.into());
            }
            occurrence.id = id.to_owned();
            citations.push(occurrence);
        } else {
            bibliography = Some(occurrence.content);
        }
    }
    if citations.len() > crate::document::MAX_WORD_CITATIONS {
        return Err(Refusal::TooLarge.into());
    }
    let candidates: Vec<String> = archive
        .names()
        .filter(|name| name.starts_with("customXml/") && name.ends_with(".xml") || story_part(name).is_some())
        .map(str::to_owned)
        .collect();
    let mut state = None;
    for name in candidates {
        let other = archive.text(&name)?.ok_or(Refusal::Damaged)?;
        if story_part(&name).is_some() {
            if !controls(&other, false)?.is_empty() {
                return Err(WordRefusal::AmbiguousControl);
            }
        } else if let Some(data) = read_data(&other)?
            && state.replace((name, data)).is_some()
        {
            return Err(WordRefusal::AmbiguousControl);
        }
    }
    let bibliography = bibliography.ok_or(Refusal::Mismatch)?;
    if citations.is_empty() {
        return Err(Refusal::Mismatch.into());
    }
    if let Some((_, state)) = &state {
        if state.citations.len() != citations.len() || !state.has_exact_references() {
            return Err(Refusal::Mismatch.into());
        }
        for occurrence in &citations {
            let metadata = state.citations.get(&occurrence.id).ok_or(Refusal::Mismatch)?;
            if occurrence.visible != metadata.visible {
                return Err(WordRefusal::ChangedControl);
            }
        }
    }
    Ok(Document {
        xml,
        citations,
        bibliography,
        state,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Node {
    Document,
    Body,
    Paragraph,
    Control,
    Properties,
    Content,
    Text,
    Other,
}

/// Find managed control contents by expanded name. Opaque controls and
/// ordinary document content are never reserialized.
fn controls(xml: &str, main: bool) -> Result<Vec<Occurrence>, WordRefusal> {
    validate(xml)?;
    let mut reader = NsReader::from_str(xml);
    let mut path = Vec::new();
    let mut controls: Vec<Control> = Vec::new();
    let mut found = Vec::new();
    let mut field_depth = 0_usize;
    loop {
        let before = reader.buffer_position() as usize;
        let event = reader.read_event().map_err(|_| Refusal::Damaged)?;
        let after = reader.buffer_position() as usize;
        match event {
            event @ (Event::Start(_) | Event::Empty(_)) => {
                let (Event::Start(element) | Event::Empty(element)) = &event else {
                    return Err(Refusal::Damaged.into());
                };
                let start = matches!(event, Event::Start(_));
                let (namespace, local) = reader.resolver().resolve_element(element.name());
                let word = matches!(namespace, ResolveResult::Bound(namespace) if namespace.0 == WORD);
                let name = if word { local.as_ref() } else { "" };
                if name == "fldChar" {
                    match word_attribute(element, reader.resolver(), "fldCharType")?.as_deref() {
                        Some("begin") => field_depth += 1,
                        Some("end") => field_depth = field_depth.saturating_sub(1),
                        _ => {}
                    }
                }
                let node = match name {
                    "document" => Node::Document,
                    "body" => Node::Body,
                    "p" => Node::Paragraph,
                    "sdt" => Node::Control,
                    "sdtPr" => Node::Properties,
                    "sdtContent" => Node::Content,
                    "t" => Node::Text,
                    _ => Node::Other,
                };
                if let Some(control) = controls.last_mut() {
                    let nested_in_content = path.get(control.depth + 1) == Some(&Node::Content);
                    if nested_in_content && name == "tab" {
                        control.text.push('\t');
                    }
                    if nested_in_content
                        && !matches!(
                            name,
                            "p" | "pPr"
                                | "r"
                                | "rPr"
                                | "t"
                                | "tab"
                                | "ind"
                                | "b"
                                | "bCs"
                                | "i"
                                | "iCs"
                                | "smallCaps"
                                | "u"
                                | "vertAlign"
                        )
                    {
                        control.safe = false;
                    }
                    if path.len() == control.depth + 2 && path.last() == Some(&Node::Properties) {
                        match name {
                            "tag" => {
                                control.tags += 1;
                                if let Some(value) = word_attribute(element, reader.resolver(), "val")?
                                    && (value == BIBLIOGRAPHY || value.starts_with(PREFIX))
                                {
                                    control.tag = Some(value);
                                }
                            }
                            "id" | "alias" | "lock" | "richText" | "rPr" | "placeholder" => {}
                            _ => control.safe = false,
                        }
                    }
                    if path.len() == control.depth + 1
                        && node == Node::Content
                        && control.content.replace(before..after).is_some()
                    {
                        control.safe = false;
                    }
                }
                if start {
                    if node == Node::Control {
                        controls.push(Control {
                            depth: path.len(),
                            content: None,
                            tag: None,
                            tags: 0,
                            safe: field_depth == 0,
                            text: String::new(),
                        });
                    }
                    path.push(node);
                }
            }
            Event::End(_) => {
                let ending = path.pop().ok_or(Refusal::Damaged)?;
                if ending == Node::Content
                    && let Some(control) = controls.last_mut()
                    && path.len() == control.depth + 1
                    && let Some(range) = &mut control.content
                {
                    range.end = after;
                }
                if ending == Node::Control {
                    let control = controls.pop().ok_or(Refusal::Damaged)?;
                    let Some(tag) = control.tag else {
                        continue;
                    };
                    if !main {
                        return Err(WordRefusal::AmbiguousControl);
                    }
                    let expected = if tag == BIBLIOGRAPHY {
                        [Node::Document, Node::Body].as_slice()
                    } else {
                        [Node::Document, Node::Body, Node::Paragraph].as_slice()
                    };
                    if !control.safe || control.tags != 1 || path != expected {
                        return Err(WordRefusal::AmbiguousControl);
                    }
                    found.push(Occurrence {
                        id: tag,
                        content: control.content.ok_or(Refusal::Mismatch)?,
                        visible: Fingerprint::of_bytes(control.text.as_bytes()),
                    });
                }
            }
            Event::Text(text) => {
                if let Some(control) = visible_text(&mut controls, &path) {
                    control.push_str(&text.xml10_content());
                }
            }
            Event::CData(text) => {
                if let Some(control) = visible_text(&mut controls, &path) {
                    control.push_str(&text);
                }
            }
            Event::GeneralRef(entity) => {
                if let Some(control) = visible_text(&mut controls, &path) {
                    control.push(reference(&entity)?);
                }
            }
            Event::Eof => return Ok(found),
            _ => {}
        }
    }
}

fn word_attribute(
    element: &BytesStart<'_>,
    namespaces: &NamespaceResolver,
    name: &str,
) -> Result<Option<String>, Refusal> {
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|_| Refusal::Damaged)?;
        let (namespace, local) = namespaces.resolve_attribute(attribute.key);
        if matches!(namespace, ResolveResult::Bound(namespace) if namespace.0 == WORD) && local.as_ref() == name {
            return attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map(|value| Some(value.into_owned()))
                .map_err(|_| Refusal::Damaged);
        }
    }
    Ok(None)
}

fn visible_text<'a>(controls: &'a mut [Control], path: &[Node]) -> Option<&'a mut String> {
    let current = controls.last_mut()?;
    (path.last() == Some(&Node::Text) && path.get(current.depth + 1) == Some(&Node::Content))
        .then_some(&mut current.text)
}

fn read_data(xml: &str) -> Result<Option<WordState>, Refusal> {
    let mut reader = NsReader::from_str(xml);
    loop {
        match reader.read_event().map_err(|_| Refusal::Damaged)? {
            Event::Start(element) | Event::Empty(element) => {
                let (namespace, local) = reader.resolver().resolve_element(element.name());
                if !matches!(namespace, ResolveResult::Bound(namespace) if namespace.0 == DATA_NAMESPACE)
                    || local.as_ref() != "citations"
                {
                    return Ok(None);
                }
                validate(xml)?;
                let json = attribute(&element, b"json")?.ok_or(Refusal::Damaged)?;
                let state: WordState = serde_json::from_str(&json).map_err(|_| Refusal::Damaged)?;
                return Ok(Some(state));
            }
            Event::DocType(_) => return Err(Refusal::Unsafe),
            Event::Eof => return Ok(None),
            _ => {}
        }
    }
}

struct Package {
    document_rels: String,
    types: String,
    data_rels: String,
    properties: String,
}

fn initialize(archive: &mut Archive<'_>) -> Result<Package, Refusal> {
    if [DATA, DATA_RELS, DATA_PROPS].into_iter().any(|name| archive.has(name)) {
        return Err(Refusal::Mismatch);
    }
    let rels = archive
        .text(DOCUMENT_RELS)?
        .unwrap_or_else(|| format!("<Relationships xmlns=\"{RELS_NAMESPACE}\"></Relationships>"));
    let types = archive.text(TYPES)?.ok_or(Refusal::Damaged)?;
    let document_rels = add_child(
        rels,
        RELS_NAMESPACE,
        "Relationships",
        b"Id",
        &["ibisWordCitations"],
        &format!(
            "<Relationship xmlns=\"{RELS_NAMESPACE}\" Id=\"ibisWordCitations\" Type=\"{REL_TYPE}/customXml\" Target=\"../{DATA}\"/>"
        ),
    )?;
    let data_name = format!("/{DATA}");
    let props_name = format!("/{DATA_PROPS}");
    let types = add_child(
        types,
        TYPES_NAMESPACE,
        "Types",
        b"PartName",
        &[&data_name, &props_name],
        &format!(
            "<Override xmlns=\"{TYPES_NAMESPACE}\" PartName=\"{data_name}\" ContentType=\"application/xml\"/><Override xmlns=\"{TYPES_NAMESPACE}\" PartName=\"{props_name}\" ContentType=\"application/vnd.openxmlformats-officedocument.customXmlProperties+xml\"/>"
        ),
    )?;
    let data_rels = format!(
        "<Relationships xmlns=\"{RELS_NAMESPACE}\"><Relationship Id=\"rId1\" Type=\"{REL_TYPE}/customXmlProps\" Target=\"ibis-word-properties.xml\"/></Relationships>"
    );
    let mut uuid = [0; 16];
    getrandom::fill(&mut uuid).map_err(|_| Refusal::Unavailable)?;
    uuid[6] = (uuid[6] & 0x0f) | 0x40;
    uuid[8] = (uuid[8] & 0x3f) | 0x80;
    let hex = format!("{:032X}", u128::from_be_bytes(uuid));
    let id = format!(
        "{{{}-{}-{}-{}-{}}}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    );
    let properties = format!(
        "<ds:datastoreItem xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\" ds:itemID=\"{id}\"><ds:schemaRefs><ds:schemaRef ds:uri=\"{DATA_NAMESPACE}\"/></ds:schemaRefs></ds:datastoreItem>"
    );
    Ok(Package {
        document_rels,
        types,
        data_rels,
        properties,
    })
}

fn add_child(
    mut xml: String,
    uri: &str,
    root: &str,
    key: &[u8],
    reserved: &[&str],
    children: &str,
) -> Result<String, Refusal> {
    validate(&xml)?;
    let mut reader = NsReader::from_str(&xml);
    let mut depth = 0_usize;
    loop {
        let start = reader.buffer_position() as usize;
        match reader.read_event().map_err(|_| Refusal::Damaged)? {
            event @ (Event::Start(_) | Event::Empty(_)) => {
                let (Event::Start(element) | Event::Empty(element)) = &event else {
                    return Err(Refusal::Damaged);
                };
                if depth == 0 {
                    let (namespace, local) = reader.resolver().resolve_element(element.name());
                    if local.as_ref() != root || !matches!(namespace, ResolveResult::Bound(ns) if ns.0 == uri) {
                        return Err(Refusal::Damaged);
                    }
                    if matches!(event, Event::Empty(_)) {
                        let end = reader.buffer_position() as usize;
                        let name = element.name();
                        let name = name.into_inner();
                        let tail = format!(">{children}</{name}>");
                        xml.replace_range(end - 2..end, &tail);
                        return Ok(xml);
                    }
                }
                if depth == 1
                    && attribute(element, key)?
                        .is_some_and(|value| reserved.iter().any(|candidate| value.eq_ignore_ascii_case(candidate)))
                {
                    return Err(Refusal::Mismatch);
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => {
                depth = depth.checked_sub(1).ok_or(Refusal::Damaged)?;
                if depth == 0 {
                    xml.insert_str(start, children);
                    return Ok(xml);
                }
            }
            Event::Eof => return Err(Refusal::Damaged),
            _ => {}
        }
    }
}
