//! Local, independent CSL styles. Filenames are content identifiers, so a
//! style cannot shadow a bundled format or change a citation already reviewed.

use crate::outputs::OutputInfo;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, OutputSpec};
use quick_xml::{Reader, events::Event};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const PREFIX: &str = "custom-";
const LIMIT: usize = 64;

struct Style {
    info: OutputInfo,
    zotero: Option<String>,
    xml: Arc<str>,
    language: Option<String>,
}

pub(super) fn directory() -> Option<PathBuf> {
    Some(crate::identity::config_dir()?.join("styles"))
}

fn invalid() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownStyle)
}

fn parse(xml: Arc<str>) -> Result<Style, EngineError> {
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().expand_empty_elements = true;
    reader.config_mut().trim_text(true);
    let mut elements = Vec::<String>::new();
    let mut title = None;
    let mut zotero = None;
    let mut root = false;
    let mut layout = false;
    let mut language = None;
    loop {
        match reader.read_event().map_err(|_| invalid())? {
            Event::Start(tag) => {
                let name = tag.local_name();
                let name = name.as_ref();
                if elements.is_empty() {
                    if root || name != "style" {
                        return Err(invalid());
                    }
                    root = true;
                    let mut namespace = false;
                    for attribute in tag.attributes() {
                        let attribute = attribute.map_err(|_| invalid())?;
                        match attribute.key.as_ref() {
                            "xmlns" => namespace = attribute.value.as_ref() == "http://purl.org/net/xbiblio/csl",
                            "default-locale" => {
                                language = Some(
                                    attribute
                                        .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                                        .map_err(|_| invalid())?
                                        .into_owned(),
                                )
                            }
                            _ => {}
                        }
                    }
                    if !namespace {
                        return Err(invalid());
                    }
                } else if name == "id" && elements.len() == 2 && elements[1] == "info" {
                    let text = reader.read_text(tag.name()).map_err(|_| invalid())?;
                    zotero = zotero_slug(text.trim()).map(|_| text.trim().to_owned());
                    continue;
                } else if name == "title" && elements.len() == 2 && elements[1] == "info" {
                    let text = reader.read_text(tag.name()).map_err(|_| invalid())?;
                    if text.contains('<') {
                        return Err(invalid());
                    }
                    let text = quick_xml::escape::unescape(&text).map_err(|_| invalid())?;
                    if text.trim().is_empty() || text.len() > 256 || text.chars().any(char::is_control) {
                        return Err(invalid());
                    }
                    title = Some(text.trim().to_owned());
                    continue;
                } else if name == "layout" && elements.len() == 2 && elements[1] == "citation" {
                    layout = true;
                }
                if elements.len() >= 64 {
                    return Err(invalid());
                }
                elements.push(name.to_owned());
            }
            Event::End(_) => {
                elements.pop().ok_or_else(invalid)?;
            }
            Event::DocType(_) | Event::PI(_) => return Err(invalid()),
            Event::Text(text) if elements.is_empty() && !text.as_ref().is_empty() => return Err(invalid()),
            Event::Eof => break,
            _ => {}
        }
    }
    let name = title.filter(|_| layout && elements.is_empty()).ok_or_else(invalid)?;
    let hash = Fingerprint::of_bytes(xml.as_bytes());
    let id = format!("{PREFIX}{}", &hash.as_str()[..32]);
    let resolved = ibis_csl::ResolvedOutput::custom(&id, xml.clone(), language.as_deref(), None)
        .map_err(crate::service::formatting::formatter_error)?;
    Ok(Style {
        zotero,
        info: OutputInfo {
            output: OutputSpec::Csl { style: id.clone() },
            id,
            name,
            description: None,
            example: None,
            forms: resolved.forms(),
            exports_records: false,
            entries: resolved.writes_entries(),
            zotero_items: false,
        },
        xml,
        language,
    })
}

fn read(path: &Path) -> Result<Style, EngineError> {
    let bytes = super::read_regular_bytes(path).map_err(|_| ErrorCode::SourceUnavailable)?;
    parse(String::from_utf8(bytes).map_err(|_| invalid())?.into())
}

pub(crate) fn zotero_slug(url: &str) -> Option<&str> {
    let slug = url
        .strip_prefix("http://www.zotero.org/styles/")
        .or_else(|| url.strip_prefix("https://www.zotero.org/styles/"))?;
    (!slug.is_empty() && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))).then_some(slug)
}

pub(crate) fn document_info(id: &str) -> Option<(String, Option<String>)> {
    let style = installed(id)?;
    Some((style.info.name, style.zotero))
}

pub(crate) fn valid(id: &str) -> bool {
    id.strip_prefix(PREFIX).is_some_and(|hash| {
        hash.len() == 32
            && hash
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

fn installed(id: &str) -> Option<Style> {
    if !valid(id) {
        return None;
    }
    let style = read(&directory()?.join(format!("{id}.csl"))).ok()?;
    (style.info.id == id).then_some(style)
}

pub(crate) fn info(id: &str) -> Option<OutputInfo> {
    installed(id).map(|style| style.info)
}

pub(crate) fn list() -> Vec<OutputInfo> {
    let Some(entries) = directory().and_then(|dir| std::fs::read_dir(dir).ok()) else {
        return Vec::new();
    };
    let mut outputs: Vec<_> = entries
        .take(2 * LIMIT)
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension()?.to_str()? == "csl").then_some(())?;
            info(path.file_stem()?.to_str()?)
        })
        .collect();
    outputs.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
    outputs
}

pub(crate) fn resolve(id: &str, locale: Option<&str>) -> Result<ibis_csl::ResolvedOutput, ibis_csl::FormatError> {
    if !id.starts_with(PREFIX) {
        return ibis_csl::ResolvedOutput::new(id, locale);
    }
    let style = installed(id).ok_or(ibis_csl::FormatError::UnsupportedStyle)?;
    ibis_csl::ResolvedOutput::custom(id, style.xml, style.language.as_deref(), locale)
}

pub(super) fn import(file: &Path) -> Result<(), EngineError> {
    if !file.is_absolute() || !file.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("csl")) {
        return Err(invalid());
    }
    let style = read(file)?;
    let directory = directory().ok_or(ErrorCode::SourceUnavailable)?;
    std::fs::create_dir_all(&directory).map_err(|_| ErrorCode::SourceUnavailable)?;
    let target = directory.join(format!("{}.csl", style.info.id));
    let _lock = super::writer_lock(&directory.join("styles")).map_err(|_| ErrorCode::SourceUnavailable)?;
    if target.exists() {
        return if installed(&style.info.id).is_some() {
            Ok(())
        } else {
            Err(invalid())
        };
    }
    if list().len() >= LIMIT {
        return Err(ErrorCode::ResourceLimit.into());
    }
    super::backup::save(&target, &style.xml, false).map_err(|_| ErrorCode::SourceUnavailable.into())
}
