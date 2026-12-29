//! Links to an item or attachment in the correct Zotero library.
use ibis_core::zotero::Library;
use std::num::NonZeroU32;

pub fn item_uri(library: Library, key: &str) -> Option<String> {
    uri("select", library, key)
}

pub fn pdf_uri(library: Library, attachment: &str, page: Option<NonZeroU32>) -> Option<String> {
    let mut uri = uri("open-pdf", library, attachment)?;
    if let Some(page) = page {
        use std::fmt::Write;
        write!(uri, "?page={page}").ok()?;
    }
    Some(uri)
}

/// Opens `attachment` in Zotero's reader at one of its annotations.
pub fn annotation_uri(library: Library, attachment: &str, annotation: &str) -> Option<String> {
    if !super::valid_key(annotation) {
        return None;
    }
    Some(format!(
        "{}?annotation={annotation}",
        uri("open-pdf", library, attachment)?
    ))
}

fn uri(action: &str, library: Library, key: &str) -> Option<String> {
    if !super::valid_key(key) {
        return None;
    }
    let library = match library {
        Library::User => "library".into(),
        Library::Group(0) => return None,
        Library::Group(id) => format!("groups/{id}"),
    };
    Some(format!("zotero://{action}/{library}/items/{key}"))
}
