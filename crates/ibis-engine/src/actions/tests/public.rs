use crate::actions::ActionId;
use crate::{Cancellation, DispatchResult, Engine, methods};
use ibis_core::contract::actions::Surface;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ExitCode};
use serde_json::{Value, json};
use std::{fs, path::Path};

pub(super) fn case(id: ActionId, engine: &Engine, dir: &Path, file: &str) -> bool {
    let item = json!({"by": "key", "value": "lantern"});
    let doi = json!({"target": {"scope": "one", "value": "10.5555/invented-lantern"}});
    let url = "https://example.net/invented";
    let missing_attachment = "invented-attachment";
    let cancel = Cancellation::default();
    let run = |word, args: Value| {
        super::check_access(id, Surface::Public, word, engine);
        let surface = if word { Surface::WordPane } else { Surface::Public };
        engine.run_action(surface, id, &args, &cancel)
    };
    let public = |args| run(false, args);
    let word = |args| run(true, args);
    let answer =
        |result: Result<DispatchResult, EngineError>| result.unwrap_or_else(|error| panic!("{id:?}: {error:?}"));
    let online_off = |result: Result<DispatchResult, EngineError>| {
        let error = result.unwrap_err();
        assert_eq!(error.code, ErrorCode::SourceUnavailable, "{id:?}");
        assert_eq!(error.reason, Some(ErrorReason::OnlineActionsOff), "{id:?}");
    };

    #[deny(unreachable_patterns)]
    match id {
        ActionId::Libraries => {
            let data = answer(public(json!({"action": "list"}))).data;
            let libraries = data["libraries"].as_array().unwrap();
            assert_eq!(libraries.len(), 1);
            assert_eq!(libraries[0]["objects"], 1);
        }
        ActionId::Search => {
            let data = answer(public(json!({"query": "Invented Lantern", "limit": 1}))).data;
            assert_eq!(
                data["hits"][0]["item"]["object"]["data"]["csl"]["title"],
                "Invented Lantern"
            );
        }
        ActionId::Show => {
            let data = answer(public(json!({"item": item}))).data;
            assert_eq!(data["object"]["data"]["csl"]["title"], "Invented Lantern");
            assert_eq!(data["object"]["data"]["csl"]["URL"], url);
        }
        ActionId::ZoteroLink => {
            let error = public(json!({"item": item, "target": {"kind": "reveal"}})).unwrap_err();
            assert_eq!(error.reason, Some(ErrorReason::ZoteroReferenceNeeded));
        }
        ActionId::Cite => {
            let snapshot = engine.snapshot().unwrap();
            let selected = snapshot.objects()[0].object.id();
            let cited = answer(public(json!({
                "items": [{"item": selected}],
                "output": {"kind": "csl", "style": "apa"}
            })));
            assert_eq!(cited.text.as_deref(), Some("(Vale, 2026)"));
        }
        ActionId::Lookup => online_off(word(json!({"identifier": "10.5555/invented-lantern"}))),
        ActionId::AddLookup => {
            let path = dir.join("addition.bib");
            fs::write(&path, "").unwrap();
            let data = answer(public(addition(&path))).data;
            assert_eq!(data["destination"], "preview");
            assert!(
                data["preview"]["contents"]
                    .as_str()
                    .unwrap()
                    .contains("Invented Beacon")
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), "");
        }
        ActionId::UndoLookup => {
            let path = dir.join("undo-addition.bib");
            fs::write(&path, "").unwrap();
            let mut args = addition(&path);
            let preview = engine
                .call::<methods::AddLookup>(serde_json::from_value(args.clone()).unwrap(), &cancel)
                .and_then(DispatchResult::wire)
                .unwrap();
            args["confirm"] = preview.data["preview"]["changes"]["confirm"].clone();
            let added = engine
                .call::<methods::AddLookup>(serde_json::from_value(args).unwrap(), &cancel)
                .and_then(DispatchResult::wire)
                .unwrap();
            assert_eq!(added.data["destination"], "bibtex");
            let data = answer(public(json!({"undo": added.data["undo"]}))).data;
            assert_eq!(data["key"], added.data["key"]);
            assert_eq!(fs::read_to_string(&path).unwrap(), "");
        }
        ActionId::RetractionCheck => online_off(public(doi)),
        ActionId::DeadLinkCheck => online_off(public(json!({"target": {"scope": "one", "value": url}}))),
        ActionId::ArchiveLink => online_off(public(json!({"url": url, "save": true}))),
        ActionId::NewWorks => {
            let document = dir.join("invented-draft.md");
            online_off(public(json!({"document": document, "since": "2026-01-31"})));
        }
        ActionId::Carry => {
            let list = "---\nbibliography: carried.bib\n---\n";
            let line = "Lanterns stood along the invented harbour [@carried2026].\n";
            let texts = ["carried-from.md", "carried-to.md"].map(|name| dir.join(name));
            for text in &texts {
                std::fs::write(text, format!("{list}{line}")).unwrap();
            }
            std::fs::write(dir.join("carried.bib"), "@book{carried2026,title={Lanterns}}\n").unwrap();
            let found = public(json!({"document": texts[1], "from": texts[0]})).unwrap();
            assert!(serde_json::to_string(&found.data).unwrap().contains("\"copied\":1"));
        }
        ActionId::GrantReport => {
            let document = dir.join("invented-report.md");
            online_off(public(json!({"document": document, "grant": "AB-42"})));
        }
        ActionId::OpenAccess => online_off(public(doi)),
        ActionId::CheckIdentifiers => {
            let data = answer(public(json!({"target": {"scope": "library"}}))).data;
            assert_eq!(data["online"], false);
            assert_eq!(data["issues"], json!([]));
        }
        ActionId::SuggestNames => online_off(public(json!({"target": {"scope": "library"}}))),
        ActionId::Records => {
            let cited = answer(word(json!({
                "records": [{
                    "id": "beacon", "type": "book", "title": "Invented Beacon",
                    "author": [{"family": "Loam"}], "issued": {"date-parts": [[2025]]}
                }],
                "output": {"kind": "csl", "style": "apa"}
            })));
            assert_eq!(cited.text.as_deref(), Some("(Loam, 2025)"));
        }
        ActionId::Project => {
            let result = answer(public(json!({"path": file, "keys": ["lantern", "absent"]})));
            assert_eq!(result.exit_code, ExitCode::Findings);
            assert_eq!(
                result.data["keys"],
                json!([
                    {"key": "lantern", "check": {"status": "in", "line": 1}},
                    {"key": "absent", "check": {"status": "missing"}}
                ])
            );
        }
        ActionId::Bib => {
            let path = dir.join("keyless.bib");
            fs::write(&path, "\n@book{, title={Lanterns}}\n@book{, title={Broken}").unwrap();
            let checked = answer(public(json!({"action": "check", "path": path})));
            assert_eq!(
                checked.data["findings"],
                json!([{"code":"missing-key","line":2}, {"code":"malformed","line":3}])
            );
            let before = fs::read_to_string(file).unwrap();
            let data = answer(public(json!({
                "action": "replace", "path": file, "find": "Lantern",
                "replace": "Beacon", "fields": ["title"]
            })))
            .data;
            assert_eq!(data["outcome"], "preview");
            assert!(data["changes"]["confirm"].is_string());
            assert_eq!(fs::read_to_string(file).unwrap(), before);
        }
        ActionId::Authorities => {
            let document = dir.join("invented-brief.txt");
            fs::write(&document, "Vale v. Harbor Lantern Co., 512 U.S. 100, 104 (1994).").unwrap();
            let data = answer(public(json!({"document": document}))).data;
            assert_eq!(
                data["authorities"][0]["text"],
                "Vale v. Harbor Lantern Co., 512 U.S. 100 (1994)"
            );
            assert_eq!(data["authorities"][0]["places"], json!([1]));
        }
        ActionId::Trials => {
            let document = dir.join("invented-trials.txt");
            fs::write(&document, "Trial registration NCT00000000.").unwrap();
            let data = answer(public(json!({"document": document}))).data;
            assert_eq!(data["trials"][0]["text"], "NCT00000000");
            assert_eq!(data["trials"][0]["places"], json!([1]));
        }
        ActionId::Check => {
            let result = answer(public(json!({
                "kind": "markdown", "text": "A lantern [@lantern].", "cited": true
            })));
            assert_eq!(result.exit_code, ExitCode::Ok);
            assert_eq!(result.data["cited"][0]["cites"][0]["key"], "lantern");
        }
        ActionId::Verify => {
            let data = answer(public(json!({"text": "A lantern [@lantern]."}))).data;
            assert_eq!(data["citations"][0]["status"], "found-in-library");
            assert_eq!(data["citations"][0]["key"], "lantern");
        }
        ActionId::ImportPreflight => {
            let data = answer(public(json!({"file": file}))).data;
            assert_eq!(data["accepted"], 1);
            assert_eq!(data["rejected"], 0);
        }
        ActionId::Format => {
            let document = dir.join("unformatted.docx");
            let output = dir.join("formatted.odt");
            let result = answer(public(json!({"document": document, "output": output, "style": "apa"})));
            assert_eq!(result.exit_code, ExitCode::Findings);
            assert_eq!(result.data, json!({"outcome": "refused", "reason": "output-kind"}));
            assert!(!output.exists());
        }
        ActionId::CorrectPages => {
            let document = dir.join("renumbered.docx");
            let output = dir.join("renumbered-copy.odt");
            let result = answer(public(
                json!({"document": document, "apply": ["0123456789abcdef"], "output": output}),
            ));
            assert_eq!(result.exit_code, ExitCode::Findings);
            assert_eq!(result.data["outcome"], "refused");
            assert_eq!(result.data["reason"], "output-kind");
            assert!(!output.exists());
        }
        ActionId::ReferenceSet => {
            let path = dir.join("reference-set.json");
            let data = answer(public(
                json!({"path": path, "edit": {"action": "mint", "items": [item]}}),
            ))
            .data;
            assert_eq!(data["outcome"], "saved");
            assert_eq!(data["keys"], json!(["lantern"]));
            let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved[0]["title"], "Invented Lantern");
            let draft = dir.join("Lantern.md");
            fs::write(&draft, "[@lantern; @missing] and [@lantern]").unwrap();
            let library = engine.libraries().unwrap().libraries[0].id.clone();
            for confirm in [Value::Null, json!("0".repeat(64))] {
                let err = public(
                    json!({"path":draft,"edit":{"action":"zotero-collection","library":library,"confirm":confirm}}),
                )
                .unwrap_err();
                assert_eq!(err.refusal, Some(crate::write::WriteProblem::CollectionNeedsZotero));
            }
        }
        ActionId::Entry => {
            let data = answer(public(json!({"item": item}))).data;
            assert_eq!(data["key"], "lantern");
            assert!(data["text"].as_str().unwrap().contains("Invented Lantern"));
        }
        ActionId::Outline => {
            let data = answer(word(json!({"item": item}))).data;
            assert_eq!(data["attachments"], json!([]));
        }
        ActionId::Read => {
            let error = word(json!({"attachment": missing_attachment, "first_page": 1})).unwrap_err();
            assert_eq!(error.code, ErrorCode::NotFound);
        }
        ActionId::FindIn => {
            let error = word(json!({"attachment": missing_attachment, "query": "lantern"})).unwrap_err();
            assert_eq!(error.code, ErrorCode::NotFound);
        }
        ActionId::IndexPdfs => {
            let error = public(json!({"item": item})).unwrap_err();
            assert_eq!(error.code, ErrorCode::SourceUnavailable);
        }
        ActionId::IndexStatus => {
            let data = answer(public(json!({}))).data;
            assert_eq!(data["waiting"], 0);
            assert_eq!(data["ready"], 0);
            assert_eq!(data["failed"], 0);
        }
        ActionId::Quote => {
            let error = word(json!({"attachment": missing_attachment, "quote": "An invented lantern"})).unwrap_err();
            assert_eq!(error.code, ErrorCode::NotFound);
        }
        ActionId::Ability => {
            assert!(id.spec().agent.is_none());
            for ability in crate::abilities::ALL {
                let alone = public(json!({"id": ability.id}));
                if ability.takes.is_empty() {
                    assert_eq!(answer(alone).data["rows"], json!([]), "{}", ability.id);
                } else {
                    assert_eq!(alone.unwrap_err().code, ErrorCode::BadInput, "{}", ability.id);
                }
            }
            assert_eq!(public(json!({"id": "gone"})).unwrap_err().code, ErrorCode::Usage);
        }
        ActionId::Highlights => {
            let empty = answer(word(json!({"item":item}))).data;
            assert_eq!(empty["highlights"], json!([]));
            assert_eq!(
                word(json!({"item":item,"from":1})).unwrap_err().code,
                ErrorCode::BadInput
            );
        }
        ActionId::PageImage => {
            let error = word(json!({"attachment": missing_attachment, "pdf_page": 1})).unwrap_err();
            assert_eq!(error.code, ErrorCode::NotFound);
        }
        ActionId::Share => {
            let data = answer(public(json!({"items": [item], "reference_files": false}))).data;
            assert_eq!(data["written"], false);
            let files = data["files"].as_array().unwrap();
            assert_eq!(files.len(), 3);
            for path in ["Reading list.html", "Reading list.md", "Reading list.txt"] {
                assert!(files.iter().any(|file| file["path"] == path));
            }
        }
        ActionId::ExportBib => {
            let destination = dir.join("exported.bib");
            let data = answer(public(json!({"items": [item], "destination": destination}))).data;
            assert_eq!(data["keys"], json!(["lantern"]));
            assert_eq!(data["written"], true);
            assert_eq!(
                fs::read_to_string(&destination).unwrap(),
                data["bibtex"].as_str().unwrap()
            );
        }
        ActionId::Fields => {
            let data = answer(word(json!({
                "app": "word",
                "style": "apa",
                "fields": [{"id": "first-field", "set": {"citation": [{"item": item}]}}]
            })))
            .data;
            assert_eq!(data["outcome"], "refreshed");
            assert_eq!(data["edits"][0]["id"], "first-field");
            assert_eq!(data["edits"][0]["text"], "(Vale, 2026)");
        }
        ActionId::Placement => {
            let at = json!({"selection": "caret", "paragraph": {"text": "way"}, "preceding": "way", "outline": []});
            let insert = json!({"kind": "citation", "code": "invented", "footnote": false});
            let data = answer(word(json!({"at": at, "insert": insert}))).data;
            assert_eq!(data["steps"][0], json!({"step": "insert-text", "text": " "}));
        }
        ActionId::Typed => {
            let list = "Vale, A. (2026). Invented Lantern.";
            let data = answer(word(json!({"paragraphs": ["As shown (Vale, 2026).", list]}))).data;
            let reference = &data["citations"][0]["references"][0];
            assert_eq!(reference["candidates"][0]["key"], "lantern");
            assert!(reference["doubt"].is_null(), "{reference}");
        }
        ActionId::Clues => {
            let data = answer(word(json!({"clues": ["Invented Lantern"]}))).data;
            assert_eq!(data["clues"][0]["references"][0]["candidates"][0]["key"], "lantern");
        }
        ActionId::Styles => {
            let data = answer(word(json!({"query": "apa", "limit": 1}))).data;
            let styles = data["styles"].as_array().unwrap();
            assert_eq!(styles.len(), 1);
            assert_eq!(styles[0]["id"], "apa");
            let error = engine
                .run_action(Surface::WordPane, id, &json!({"limit": 0}), &cancel)
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::BadInput);
        }
        ActionId::Outputs => {
            let data = answer(public(json!({}))).data;
            assert_eq!(data["default"], "apa");
            assert!(
                data["outputs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|output| output["id"] == "bibtex")
            );
        }
        _ => return false,
    }
    true
}

fn addition(path: &Path) -> Value {
    json!({
        "destination": {"kind": "bibtex", "path": path},
        "record": {
            "type": "book", "title": "Invented Beacon",
            "author": [{"family": "Loam"}], "issued": {"date-parts": [[2025]]}
        }
    })
}
