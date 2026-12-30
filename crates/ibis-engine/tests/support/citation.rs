#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, Method, request::KeyCitationRequest};
use ibis_sources::zotero::{ZoteroItem, map_item};
use serde_json::{Value, json};

pub fn engine(name: &str, text: &str) -> (tempfile::TempDir, Engine) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(name);
    std::fs::write(&path, text).unwrap();
    let engine = Engine::new().unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":path}),
            &Cancellation::default(),
        )
        .unwrap();
    (directory, engine)
}

pub fn cite(engine: &Engine, keys: &[&str], output: OutputSpec, form: CitationForm) -> CitationResult {
    engine
        .cite_keys_checked(
            &KeyCitationRequest {
                keys: keys.iter().copied().map(Into::into).collect(),
                output,
                form,
                strict: false,
                output_locale: None,
                keep_order: false,
            },
            &Cancellation::default(),
        )
        .unwrap()
        .value
}

pub fn bib(text: &str) -> Snapshot {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.bib");
    std::fs::write(&path, text).unwrap();
    ibis_sources::load_file(&path).unwrap().snapshot
}

pub fn zotero(fields: Value) -> Snapshot {
    let item: ZoteroItem = serde_json::from_value(fields).unwrap();
    let mapped = map_item(LibraryId::digest(b"invented"), &item).unwrap();
    Snapshot::new(vec![LibraryObject::Record(mapped.record)]).unwrap()
}

pub fn request(snapshot: &Snapshot, style: &str, form: CitationForm) -> CitationRequest {
    serde_json::from_value(json!({
        "items": snapshot.objects().iter().filter_map(|object| match &object.object {
            LibraryObject::Record(record) => Some(json!({"item":record.id})),
            _ => None,
        }).collect::<Vec<_>>(),
        "output":{"kind":"csl","style":style}, "form":form,
    }))
    .unwrap()
}

/// A style's bibliography layout in copied HTML and RTF: the spacing on the
/// body, the hanging indent on each entry as a paragraph, where Word keeps it.
pub struct Layout {
    html: &'static str,
    entry: &'static str,
    close: &'static str,
    rtf: &'static str,
}
pub const APA: Layout = Layout {
    html: "line-height: 2; ",
    entry: "<p class=\"csl-entry\" style=\"margin: 0 0 0em 0.5in; text-indent: -0.5in; \">",
    close: "</p>",
    rtf: r"\li720 \fi-720 \sl480 \slmult1 \sa0 ",
};
pub const IEEE: Layout = Layout {
    html: "line-height: 1.35; ",
    entry: "<div class=\"csl-entry\">",
    close: "</div>",
    rtf: r"\li0 \fi0 \sl240 \slmult1 \sa0 ",
};

pub fn paste(result: &CitationResult, layout: &Layout, text: &str, html: &str, rtf: &str) {
    let html = format!(
        "<div class=\"csl-bib-body\" style=\"{}\">{}</div>",
        layout.html,
        html.replace("<div class=\"csl-entry\">", layout.entry)
            .replace("</div>", layout.close)
    );
    check_paste(result, text, &html, &format!(" {}", layout.rtf), &format!("{rtf}\\par"));
}

pub fn check_paste(result: &CitationResult, text: &str, html: &str, settings: &str, rtf: &str) {
    assert_eq!(result.text, text);
    assert_eq!(result.html.as_deref(), Some(html));
    assert_eq!(
        result.rtf,
        Some(format!(
            "{{\\rtf1\\ansi\\deff0{{\\fonttbl{{\\f0 Times New Roman;}}}}\\f0{settings}\n{rtf}\n}}"
        ))
    );
    assert!(result.copy_content(result.outcomes.len()).is_some());
}
