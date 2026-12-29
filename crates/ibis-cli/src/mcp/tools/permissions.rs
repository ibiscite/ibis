//! Discovery, dispatch and delivery use the same permission matrix.
//! A service grant is tested without ever running the online operation.
use super::*;

#[test]
fn tools_keep_their_declared_inputs_and_outputs() {
    let expected: Value = serde_json::from_str(include_str!("../../../../../fixtures/mcp-tools.json")).unwrap();
    let actual = tools().map(|tool| entry(tool, true, true)).collect::<Vec<_>>();
    assert_eq!(actual.len(), expected.as_array().unwrap().len());
    for (item, original) in actual.iter().zip(expected.as_array().unwrap()) {
        assert_eq!(item, original, "{}", item["name"]);
    }
}

#[test]
fn a_revoked_grant_withholds_the_answer_for_every_tool() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("library.bib");
    let settings = dir.path().join("settings.json");
    std::fs::write(dir.path().join(".ibis-test-profile"), "").unwrap();
    std::fs::write(&file, "@book{sand,title={Invented Sand}}").unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_online_settings(settings.clone());
    let cancel = Cancellation::default();
    let id = engine.open_file_id(&file, &cancel).unwrap();
    let session = Session::default()
        .with_formats(settings.clone())
        .with_settings_client(Some("cursor"));
    let matrix: Value = serde_json::from_str(include_str!("../../../tests/commands.json")).unwrap();
    let grant = json!({"by":"settings","time":1});
    let profile = |profile: &str| {
        let has = |what| matches!(profile, "all" | "no-search") || profile == what;
        let mut grants = json!({"adding_denied":!has("add"),"outputs_denied":!has("outputs")});
        if has("edit") {
            grants["edits"] = json!([id, grant]);
        }
        if has("highlights") {
            grants["highlights"] = grant.clone();
        }
        let services: Vec<_> = ["crossref", "orcid", "unpaywall", "websites"]
            .into_iter()
            .filter(|s| has(s))
            .collect();
        let saved = json!({"schema_version":2,"library":{"bibtex":file},"ai_grants":{"cursor":grants},
            "ai_search_denied":if matches!(profile,"none"|"no-search"){json!(["cursor"])}else{json!([])},
            "attachment_text":if has("files")||has("highlights"){json!([id])}else{json!([])},
            "online_actions":has("online")||!services.is_empty(),"online_services":services,"unpaywall_email":"reader@example.org"});
        std::fs::write(&settings, saved.to_string()).unwrap();
    };
    for (name, expected) in matrix["tools"].as_object().unwrap() {
        profile(name);
        let searches = session.search_enabled();
        for tool in tools() {
            if matches!(tool.answer, Answer::Action(Method::PageImage, _)) && !engine.renders_pages() {
                continue;
            }
            let allowed = expected.get(tool.name).is_some();
            assert_eq!(
                permissions(&engine, &session, &cancel, tool).unwrap_or(false),
                allowed,
                "{name} {}",
                tool.name
            );
            assert_eq!(
                still_allowed(&engine, &session, tool, searches, &cancel).is_ok(),
                allowed,
                "after {name} {}",
                tool.name
            );
        }
    }
    profile("all");
    let before = tools()
        .filter(|tool| permissions(&engine, &session, &cancel, tool).unwrap_or(false))
        .collect::<Vec<_>>();
    assert!(!before.is_empty());
    profile("none");
    for tool in before {
        assert!(
            still_allowed(&engine, &session, tool, true, &cancel).is_err(),
            "{}",
            tool.name
        );
    }
}
