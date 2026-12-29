use super::*;
use crate::request::{ItemSelector, ZoteroLinkRequest, ZoteroLinkTarget};
use std::num::NonZeroU32;
pub(super) fn link(record: &Record) -> Option<String> {
    let ids = ibis_core::identifier::of_record(record);
    ids.iter()
        .find(|id| id.kind == "url")
        .or_else(|| ids.first())?
        .public_link()
}
#[derive(Default)]
pub(crate) struct Links {
    pub open: Option<String>,
    pub page: Option<(String, Option<NonZeroU32>)>,
    pub zotero: Option<String>,
}

impl Links {
    /// The reference itself in Zotero.
    pub(crate) fn reveal(engine: &Engine, item: &ItemRef, cancel: &Cancellation) -> Option<String> {
        engine
            .zotero_link(
                &ZoteroLinkRequest {
                    item: ItemSelector::Id(item.clone()),
                    target: ZoteroLinkTarget::Reveal {},
                },
                cancel,
            )
            .ok()
            .map(|link| link.value.uri)
    }

    // Browsing must not try to open every attachment on a page.
    pub(crate) fn can_open(record: &ibis_core::contract::Record, zotero: Option<&Engine>) -> bool {
        link(record).is_some()
            || zotero.is_some_and(|engine| Self::reveal(engine, &record.id, &Cancellation::default()).is_some())
            || crate::online::legal::record_case_link(&record.csl).is_some()
    }

    pub fn for_reference(
        engine: &Engine,
        item: Option<&ItemRef>,
        page: Option<NonZeroU32>,
        cancel: &Cancellation,
    ) -> Self {
        let Some(item) = item else { return Self::default() };
        let zotero = Self::reveal(engine, item, cancel);
        let pdf = |page| pdf_link(engine, item, zotero.is_some(), page, cancel).ok();
        let open = pdf(None)
            .map(|(uri, _)| uri)
            .or_else(|| Self::web(engine, item))
            .or_else(|| zotero.clone())
            // An opinion search is a last resort, never a link to copy or share.
            .or_else(|| {
                let snapshot = engine.snapshot().ok()?;
                crate::online::legal::record_case_link(&snapshot.get(item)?.object.as_record()?.csl)
            });
        Self {
            open,
            page: page.and_then(|page| pdf(Some(page))),
            zotero,
        }
    }

    /// Share only a public DOI or the work’s own web address.
    pub(crate) fn share(record: &ibis_core::contract::Record) -> Option<String> {
        let ids = ibis_core::identifier::of_record(record);
        ["doi", "url"].into_iter().find_map(|kind| {
            ids.iter()
                .find(|id| id.kind == kind)?
                .public_link()
                .filter(|url| crate::actions::home::web_link(url))
        })
    }

    /// The page on the web a reference names.
    pub fn web(engine: &Engine, item: &ItemRef) -> Option<String> {
        let snapshot = engine.snapshot().ok()?;
        let LibraryObject::Record(record) = &snapshot.get(item)?.object else {
            return None;
        };
        link(record)
    }
}
/// Where a reference's PDF opens: a Zotero link carries its page itself; a
/// local file's page goes beside it, for the shell to open the way the
/// system's PDF app takes one (a `#page=` fragment reaches no desktop app).
pub(super) fn pdf_link(
    engine: &Engine,
    item: &ItemRef,
    zotero: bool,
    page: Option<NonZeroU32>,
    cancel: &Cancellation,
) -> Result<(String, Option<NonZeroU32>), EngineError> {
    if zotero {
        let uri = engine
            .zotero_link_choosing(
                &ZoteroLinkRequest {
                    item: ItemSelector::Id(item.clone()),
                    target: ZoteroLinkTarget::Pdf { attachment: None, page },
                },
                true,
                cancel,
            )?
            .value
            .uri;
        return Ok((uri, None));
    }
    let uri = engine.reference_pdf(item, cancel)?.ok_or(ErrorCode::NotFound)?;
    Ok((uri, page))
}
