use super::*;
use ibis_core::contract::ExitCode;
use serde_json::json;

#[test]
fn every_reply_keeps_its_kind_and_contents() {
    let health = json!({"status":"ok", "findings":[]});
    let hash = "0".repeat(64);
    let snapshot = json!({"cite":hash, "full":hash});
    let record = json!({"id":{"library":"books","key":"one"}, "csl":{"type":"book","title":"Lamps"}});
    let progress = json!({"waiting":0, "ready":1, "failed":0});
    let release = json!({"repo":"styles", "tag":"one", "commit":"abc"});
    let checks = json!({"checks":[], "unresolved_citations":0});

    // The match makes a missing example a compile error.
    macro_rules! examples {
        ($($method:ident => $kind:ident $data:tt)*) => {{
            let replies = [$(Reply::$kind(serde_json::from_value(json!($data)).expect(stringify!($kind)))),*];
            for reply in replies {
                let method = match &reply {
                    $(Reply::$kind(_) => Method::$method,)*
                };
                round_trip(method, reply);
            }
        }};
    }

    examples! {
        Bib => Bib {"outcome":"checked", "findings":[]}
        Libraries => Libraries {"libraries":[], "source_health":health}
        Search => Search {"snapshot":snapshot, "hits":[], "complete":true,
            "parsed_query":{"terms":[]}, "source_health":health}
        Show => Show {"object":{"kind":"record","data":record}, "fingerprints":snapshot,
            "source_health":health}
        ZoteroLink => ZoteroLink {"uri":"zotero://select/library/items/ABCDEFGH", "source_health":health}
        Cite => Citation {"text":"Lamps", "display":{"nodes":[]}, "outcomes":[], "losses":[],
            "notices":[], "content_hash":hash, "source_health":health}
        Project => Project {"name":"books", "keys":[], "damaged_lines":[], "source_health":health}
        Check => Check {"outcome":"refused", "file":"document", "reason":"missing", "source_health":health}
        Authorities => Authorities {"authorities":[], "untraced":[], "paragraphs":false}
        Trials => Trials {"trials":[], "paragraphs":false}
        Verify => Verify {"citations":[], "complete":true, "source_health":health}
        IndexPdfs => PdfIndex {"queued":0, "already_queued_or_indexed":1, "unavailable":0, "progress":progress}
        IndexStatus => IndexStatus progress
        ImportPreflight => ImportPreflight {"name":"books", "accepted":1, "rejected":0, "complete":true, "rejections":[]}
        Format => Format {"outcome":"refused", "reason":"no-markers"}
        CorrectPages => CorrectPages {"outcome":"refused", "reason":"changed", "source_health":health}
        ReferenceSet => ReferenceSet {"outcome":"saved", "keys":["one"]}
        Entry => Entry {"outcome":"entry", "key":"one", "text":"@book{one}", "source_health":health}
        Outline => Outline {"attachments":[], "source_health":health}
        Read => Read {"attachment":"one", "pages":[], "pages_known":true, "source_health":health}
        FindIn => FindIn {"attachment":"one", "passages":[], "complete":true, "pages_known":true, "source_health":health}
        Quote => Quote {"attachment":"one", "quote":"Lamps", "pdf_page":1, "notice":"", "source_health":health}
        ReadingWeek => ReadingWeek {"marks":[], "truncated":false, "source_health":health}
        Highlights => Highlights {"highlights":[], "total":0, "source_health":health}
        PageImage => PageImage {"attachment":"one", "pdf_page":1, "width":1, "height":1,
            "png_base64":"", "source_health":health}
        Share => Share {"written":false, "files":[], "total_bytes":0, "source_health":health}
        ExportBib => ExportBib {"keys":[], "dialect":"bibtex", "written":false, "bibtex":"", "source_health":health}
        Fields => Fields {"outcome":"refused", "reason":"no-style"}
        Placement => Placement {"steps":[]}
        Clues => Clues {"clues":[]}
        Typed => Typed {"citations":[]}
        Styles => Styles {"styles":[], "total":0, "locales":[], "styles_release":release, "locales_release":release}
        Outputs => Outputs {"outputs":[], "default":"key"}
        Choices => Choices {"style":"apa", "style_name":"APA", "citation_history":false, "libraries":[]}
        Schema => Schema []
        Lookup => Lookup {}
        AddLookup => Added {"destination":"existing", "record":record}
        UndoLookup => Undone {"key":"one"}
        RetractionCheck => Retractions checks
        DeadLinkCheck => Links checks
        ArchiveLink => Archive {"status":"no-snapshot"}
        NewWorks => NewWorks {"label":"chapter", "since":"2026-01-31", "works":[], "found":0, "compared":0,
            "unknown":[], "not_checked":0, "unresolved_citations":0, "complete":true}
        GrantReport => GrantReport {"grant":"AB-42", "listed":0, "missing":[], "unresolved_citations":0, "unmatched":0, "references_read":true, "complete":true}
        OpenAccess => OpenAccess {"checks":[], "not_checked":0, "unresolved_citations":0}
        CheckIdentifiers => Changes {"changes":[], "issues":[], "diff":"", "online":false, "not_checked":0, "held_back":0}
    }
}

fn round_trip(method: Method, data: Reply) {
    let kind = std::mem::discriminant(&data);
    let contents = json!(data);
    let reply = MethodReply::new(DispatchResult {
        data,
        exit_code: ExitCode::Ok,
        text: None,
        source_findings: false,
    });
    let received: MethodReply = serde_json::from_value(encode(reply).unwrap()).unwrap();
    let result = received.into_result(method).unwrap();
    assert_eq!(
        std::mem::discriminant(&result.data),
        kind,
        "{method:?} became {:?}",
        result.data
    );
    assert_eq!(json!(result.data), contents, "{method:?}");
}

#[test]
fn call_reads_the_inner_methods_reply() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("books.bib");
    std::fs::write(&path, "@book{one, title={Lamps}, author={Vale, Ada}, year={2026}}\n").unwrap();
    let backend = Backend::Remote(Box::new(Mutex::new(Remote {
        connection: None,
        setup: vec![],
        here: Some(Box::new(Engine::new().unwrap().without_file_watches())),
        lost: false,
        own: true,
    })));
    let params = json!({"method":"bib", "params":{"action":"check", "path":path}});
    let result = backend.reply(Method::Call, &params, &Cancellation::default()).unwrap();
    assert!(matches!(result.data, Reply::Bib(_)));
    assert_eq!(json!(result.data)["outcome"], "checked");
    assert!(Method::Bib.decode_reply(json!({})).is_err());
    assert!(Method::Call.decode_reply(json!({})).is_err());
}
