use ibis_core::contract::LibraryId;
use ibis_engine::Method;
use serde_json::json;

/// Requests stay strict through dispatch: an argument nothing reads is refused,
/// never ignored, for every method. Each request here is valid without it.
#[test]
fn every_method_refuses_a_field_it_does_not_know() {
    use ibis_core::contract::ErrorCode;
    use ibis_engine::{Cancellation, Engine};
    let engine = Engine::new().unwrap_or_else(|_| panic!("engine"));
    let item = json!({"library": LibraryId::digest(b"synthetic"), "key": "record:one"});
    let valid = |method| match method {
        Method::Libraries => json!({"action":"list"}),
        Method::Search => json!({"query":"lantern"}),
        Method::Show | Method::Entry => json!({"item":{"by":"key","value":"one"}}),
        Method::ZoteroLink => json!({"item":{"by":"key","value":"one"},"target":{"kind":"reveal"}}),
        Method::Cite => json!({"items":[{"item":item}],"output":{"kind":"key","syntax":"pandoc"}}),
        Method::Lookup => json!({"identifier":"10.5555/invented"}),
        Method::AddLookup => json!({"record":{"id":"one","type":"book"},"destination":{"kind":"zotero"}}),
        Method::UndoLookup => json!({"path":"invented.bib","undo":{
            "key":"one","file":"0".repeat(64),"offset":0,"length":1,"appended":"0".repeat(64)
        }}),
        Method::RetractionCheck => json!({"target":{"scope":"one","value":"10.5555/invented"}}),
        Method::DeadLinkCheck => json!({"target":{"scope":"one","value":"https://example.invalid/"}}),
        Method::ArchiveLink => json!({"url":"https://example.invalid/"}),
        Method::OpenAccess => json!({"target":{"scope":"one","value":"10.5555/invented"}}),
        Method::CheckIdentifiers | Method::SuggestNames => json!({"target":{"scope":"bib","path":"/invented.bib"}}),
        Method::Records => json!({"records":[{"id":"one","type":"book"}],"output":{"kind":"preset","name":"apa"}}),
        Method::Project => json!({"path":"/synthetic/refs.bib","keys":[]}),
        Method::Bib => json!({"action":"check","path":"/synthetic/refs.bib"}),
        Method::Check => json!({"document":"/synthetic/draft.md","set":"/synthetic/references.json","quotes":true}),
        Method::Verify => json!({"text":"[@one]"}),
        Method::ImportPreflight => json!({"file":"/synthetic/import.ris"}),
        Method::Outline | Method::IndexPdfs | Method::Highlights => json!({"item":{"by":"key","value":"one"}}),
        Method::Format => json!({"document":"/synthetic/draft.docx","output":"/synthetic/finished.docx","style":"apa"}),
        Method::ReferenceSet => json!({"path":"/synthetic/references.json","edit":{"action":"forget","key":"one"}}),
        Method::Read => json!({"attachment":"att:invented"}),
        Method::FindIn => json!({"attachment":"att:invented","query":"lantern"}),
        Method::Quote => json!({"attachment":"att:invented","quote":"lantern"}),
        Method::PageImage => json!({"attachment":"att:invented","pdf_page":1}),
        Method::Share => json!({"items":[{"by":"key","value":"one"}]}),
        Method::ExportBib => json!({"items":[{"by":"key","value":"one"}]}),
        Method::Fields => json!({"app":"word","style":"apa","fields":[]}),
        Method::Clues => json!({"clues":["lantern"]}),
        Method::Styles | Method::Outputs | Method::IndexStatus => json!({}),
        Method::Schema => json!({"method":"cite"}),
        Method::Call => json!({"method":"outputs","params":{}}),
    };
    for method in Method::ALL {
        let mut params = valid(method);
        params["invented"] = json!(true);
        let refused = engine
            .dispatch(method, &params, &Cancellation::default())
            .err()
            .map(|error| error.code);
        assert_eq!(refused, Some(ErrorCode::BadInput), "{}", method.as_str());
    }
    let schema = engine
        .dispatch(Method::Schema, &json!({}), &Cancellation::default())
        .unwrap_or_else(|_| panic!("schema"));
    let listed = schema.data.as_array().cloned().unwrap_or_default();
    assert_eq!(listed.len(), Method::ALL.len());
    assert!(
        listed
            .iter()
            .all(|entry| entry["contract"] == ibis_core::contract::CONTRACT_VERSION)
    );
}
