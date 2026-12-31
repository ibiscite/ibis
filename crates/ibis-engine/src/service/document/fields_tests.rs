use super::*;
use ibis_core::contract::LocatorTerm;

const LIBRARY: &str = "\
@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}}
";

fn open(library: Option<&str>) -> (Engine, tempfile::TempDir) {
    let folder = crate::test_support::scratch().unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    if let Some(library) = library {
        let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
        std::fs::write(&path, library).unwrap();
        engine.open_file(&path, &Cancellation::default()).unwrap();
    }
    (engine, folder)
}

/// A document Word gave back after Zotero refreshed it (`fixtures/zotero/word`).
fn word_fixture(name: &str) -> FieldsRequest {
    let path = format!("{}/../../fixtures/zotero/word/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: Some(fixture["prefs"].as_str().unwrap().into()),
        style: None,
        places: None,
        fields: serde_json::from_value(fixture["fields"].clone()).unwrap(),
    }
}

fn answer(engine: &Engine, request: &FieldsRequest) -> FieldsAnswer {
    match engine.document_fields(request, &Cancellation::default()).unwrap() {
        FieldsResult::Refreshed(answer) => *answer,
        FieldsResult::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

fn refused(engine: &Engine, request: &FieldsRequest) -> FieldsRefusal {
    match engine.document_fields(request, &Cancellation::default()).unwrap() {
        FieldsResult::Refused(refusal) => refusal,
        FieldsResult::Refreshed(answer) => panic!("refreshed: {answer:?}"),
    }
}

fn field(id: &str, note: u32, set: Option<FieldSet>) -> Field {
    Field {
        id: id.into(),
        code: String::new(),
        text: String::new(),
        note,
        endnote: false,
        fixed: false,
        held: false,
        set,
    }
}

fn cite(key: &str, page: Option<&str>) -> FieldCite {
    FieldCite {
        item: ItemSelector::Key(key.into()),
        record: None,
        locator: page.map(|page| Locator {
            term: LocatorTerm::Page,
            value: page.into(),
        }),
        prefix: String::new(),
        suffix: String::new(),
        suppress_author: false,
    }
}

/// The client's side: write each edit, as Word would hold it.
fn apply(request: &mut FieldsRequest, answer: &FieldsAnswer) {
    request.prefs = Some(answer.prefs.clone());
    request.style = None;
    for edit in &answer.edits {
        let field = request.fields.iter_mut().find(|field| field.id == edit.id).unwrap();
        assert_eq!(field.code, edit.expect);
        field.code = edit.code.clone();
        field.text = edit.text.trim_end_matches('\n').replace('\n', "\r");
        field.set = None;
    }
}

fn code_json(code: &str) -> Value {
    let start = code.find('{').unwrap();
    let (json, _) = first_json(&code[start..]).unwrap();
    json
}

/// A citation's JSON without the style Ibis notes in it.
fn unstyled(code: &str) -> Value {
    let mut json = code_json(code);
    json.as_object_mut().unwrap().remove("ibisStyle").unwrap();
    json
}

/// What Undo leaves in Word: the fields as they were, and the preferences as
/// they were stored since.
#[test]
fn citations_an_undo_brought_back_keep_their_own_style_and_language() {
    let (engine, _folder) = open(None);
    let request = word_fixture("apa");
    let restyle = |request: &FieldsRequest, style: &str, locale: Option<&str>| {
        let mut next = request.clone();
        next.style = Some(style.into());
        next.locale = locale.map(str::to_owned);
        let answered = answer(&engine, &next);
        next.style = None;
        next.locale = None;
        apply(&mut next, &answered);
        next
    };
    let style = |request: &FieldsRequest| {
        let codes = request.fields.iter().map(|field| field.code.as_str());
        Field::document_style(request.app, request.prefs.as_deref(), codes)
    };
    let german = restyle(&request, "apa", Some("de-DE"));
    let ieee = restyle(&german, "ieee", Some(""));
    let shown = |request: &FieldsRequest| {
        request
            .fields
            .iter()
            .map(|field| field.text.clone())
            .collect::<Vec<_>>()
    };
    assert_ne!(shown(&ieee), shown(&german));

    // Undone, with or without the preferences of the newer style.
    for prefs in [ieee.prefs.clone(), None] {
        let mut undone = german.clone();
        undone.prefs = prefs;
        // A style for new documents doesn't touch this one.
        undone.style = Some("nature".into());
        undone.default_style = true;
        assert_eq!(style(&undone).as_deref(), Some("apa"));
        let answered = answer(&engine, &undone);
        assert!(answered.prefs.contains(r#"locale="de-DE""#), "{}", answered.prefs);
        assert!(
            answered
                .edits
                .iter()
                .all(|edit| edit.text == undone.fields.iter().find(|f| f.id == edit.id).unwrap().text)
        );
    }
    // Redone, the preferences are those of the newer style again.
    let mut redone = ieee.clone();
    redone.prefs = german.prefs.clone();
    assert_eq!(style(&redone).as_deref(), Some("ieee"));

    // A style Zotero chose since is the document's, even where nothing it shows changed.
    let mut zotero = german.clone();
    zotero.prefs = ieee
        .prefs
        .clone()
        .map(|prefs| prefs.replace("styles/ieee", "styles/nature"));
    assert_eq!(style(&zotero).as_deref(), Some("nature"));

    // Citations pasted from another document take on this one's style.
    let mut pasted = german.clone();
    pasted.prefs = Some(Prefs::fresh("ieee", FieldsApp::Word, "another"));
    assert_eq!(style(&pasted).as_deref(), Some("ieee"));

    // Half an Undo leaves what the preferences say.
    let mut half = ieee.clone();
    half.fields[0] = german.fields[0].clone();
    assert_eq!(style(&half).as_deref(), Some("ieee"));
}

#[test]
fn zotero_fields_require_consent_before_any_host_can_write() {
    let (engine, _folder) = open(None);
    for app in [FieldsApp::Word, FieldsApp::Libreoffice] {
        let mut request = word_fixture("apa");
        request.app = app;
        request.style = Some("chicago-author-date".into());
        request.fields[0].code = request.fields[0].code.replace(
            "urn:ibis:document:item-a",
            "http://zotero.org/users/local/Invented/items/ABC12345",
        );
        request.fields[0].text = "Hand edit".into();
        assert_eq!(refused(&engine, &request), FieldsRefusal::ZoteroConfirmation);
        request.adopt_zotero = true;
        let adopted = answer(&engine, &request);
        let edit = &adopted.edits[0];
        assert!(edit.code_only);
        assert_eq!(edit.text, "Hand edit");
        assert_eq!(
            code_json(&edit.code)["citationItems"],
            code_json(&request.fields[0].code)["citationItems"]
        );
        apply(&mut request, &adopted);
        request.adopt_zotero = false;
        assert!(answer(&engine, &request).edits.is_empty());
    }
}

#[test]
fn a_new_document_gets_zotero_fields_and_preferences() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![
            field("one", 0, Some(FieldSet::Citation(vec![cite("vale2024", Some("7"))]))),
            field(
                "two",
                0,
                Some(FieldSet::Citation(vec![cite("fen2023", None), cite("vale2024", None)])),
            ),
            field("bib", 0, Some(FieldSet::Bibliography)),
        ],
    };
    let first = answer(&engine, &request);
    assert!(!first.notes);
    assert!(first.prefs.contains(r#"zotero-version="10.0""#));
    assert!(first.prefs.contains(r#"<style id="http://www.zotero.org/styles/apa""#));
    assert!(first.prefs.contains(r#"<pref name="fieldType" value="Field"/>"#));
    assert_eq!(first.edits.len(), 3);
    let one = &first.edits[0];
    assert_eq!(one.text, "(Vale, 2024, p. 7)");
    assert!(one.code.starts_with(" ADDIN ZOTERO_ITEM CSL_CITATION {"));
    assert!(one.code.ends_with("} "));
    let json = code_json(&one.code);
    assert_eq!(json["properties"]["plainCitation"], "(Vale, 2024, p. 7)");
    assert_eq!(json["properties"]["noteIndex"], 0);
    let item = &json["citationItems"][0];
    assert_eq!(item["locator"], "7");
    assert_eq!(item["label"], "page");
    assert_eq!(item["itemData"]["title"], "Lanterns of the North");
    assert!(item["uris"][0].as_str().unwrap().starts_with("urn:ibis:"));
    // One work keeps one URI wherever it is cited.
    let two = code_json(&first.edits[1].code);
    assert_eq!(two["citationItems"][1]["uris"], item["uris"]);
    assert_eq!(first.edits[1].text, "(Fen, 2023; Vale, 2024)");
    let bibliography = &first.edits[2];
    assert!(bibliography.code.starts_with(" ADDIN ZOTERO_BIBL "));
    assert!(bibliography.code.ends_with(" CSL_BIBLIOGRAPHY "));
    assert_eq!(bibliography.paragraphs.len(), 2);
    assert_eq!(
        bibliography.indent,
        Some(FieldIndent {
            left_points: 36,
            first_line_points: -36
        })
    );
    assert!(bibliography.text.starts_with("Fen, R. (2023)."));

    // Written back, the document is settled: a second refresh, with no
    // library open, changes nothing.
    apply(&mut request, &first);
    let (bare, _bare_folder) = open(None);
    let again = answer(&bare, &request);
    assert_eq!(again.edits, vec![]);
    assert_eq!(again.prefs, first.prefs);
}

const JOURNALS: &str = "\
@article{fen, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Imaginary Weather}, shortjournal = {J Imag Weather}, year = {2023}, pages = {1--9}, url = {https://example.org/clouds}}
@article{vale, author = {Vale, Avery}, title = {Tides in invented bays}, journal = {Imaginary Tides}, year = {2024}, url = {https://example.org/tides}}
@article{reed, author = {Reed, Robin}, title = {Signals from invented shores}, journal = {Imaginary Shores}, year = {2025}, pages = {12--15}, doi = {10.5555/invented-shores}}
";

fn journal_document() -> FieldsRequest {
    FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![
            field(
                "cite",
                0,
                Some(FieldSet::Citation(vec![
                    cite("fen", None),
                    cite("vale", None),
                    cite("reed", None),
                ])),
            ),
            field("bib", 0, Some(FieldSet::Bibliography)),
        ],
    }
}

fn bibliography(answer: &FieldsAnswer) -> &str {
    &answer.edits.iter().find(|edit| edit.id == "bib").unwrap().text
}

#[test]
fn writer_changes_only_the_chosen_preferences() {
    let app = FieldsApp::Libreoffice;
    let xml = concat!(
        r#"<data data-version="3"><style id='apa' other='A &amp; B' locale="de-DE"/><prefs>"#,
        r#"<pref name="fieldType" value="ReferenceMark"/><pref name="ibisStyle" value="apa de-DE"/>"#,
        r#"<pref value='1' name='includeURL'></pref><!-- <pref name="includeURL" value="false"/> -->"#,
        r#"<pref name='delayCitationUpdates' value='true'/><pref value='A &amp; B'  name="other"/>"#,
        r#"</prefs></data>"#,
    );
    let (style, locale, mut options) = Field::document_preferences(app, Some(xml), std::iter::empty()).unwrap();
    assert_eq!(style, "apa");
    assert_eq!(locale.as_deref(), Some("de-DE"));
    assert!(options.include_url && !options.journal_abbreviations);
    let change = |options, locale| Change {
        style: None,
        locale,
        options: Some(options),
        deferred: false,
    };
    let same = Prefs::read(xml, app, Some(change(options, None))).unwrap();
    assert_eq!(same.xml, xml);

    options.journal_abbreviations = true;
    let on = Prefs::read(xml, app, Some(change(options, Some("")))).unwrap();
    let expected = xml
        .replace(r#" locale="de-DE""#, "")
        .replace("apa de-DE", "apa ")
        .replace(
            "<prefs>",
            r#"<prefs><pref name="automaticJournalAbbreviations" value="true"/>"#,
        );
    assert_eq!(on.xml, expected);
    assert!(on.options.journal_abbreviations && on.options.delay_updates);
    options.include_url = false;
    let off = Prefs::read(&on.xml, app, Some(change(options, None))).unwrap();
    assert_eq!(off.xml, expected.replace("value='1'", r#"value="false""#));
}

#[test]
fn writer_renders_both_options_in_the_same_refresh() {
    let (engine, _folder) = open(Some(JOURNALS));
    let mut request = journal_document();
    request.app = FieldsApp::Libreoffice;
    let options = DocumentOptions {
        include_url: true,
        journal_abbreviations: true,
        ..DocumentOptions::default()
    };
    let FieldsResult::Refreshed(on) = engine
        .document_fields_with_options(&request, Some(options), &Cancellation::default(), &mut |_, _| ())
        .unwrap()
    else {
        panic!("Writer could not format the document");
    };
    assert!(bibliography(&on).contains("https://example.org/clouds"));
    apply(&mut request, &on);
    let again = answer(&engine, &request);
    assert_eq!(again.prefs, on.prefs);
    assert!(again.edits.is_empty());
}

#[test]
fn document_preferences_include_urls_of_paginated_articles() {
    let (engine, _folder) = open(Some(JOURNALS));
    let mut request = journal_document();
    let off = answer(&engine, &request);
    assert!(!bibliography(&off).contains("https://example.org/clouds"));
    assert!(bibliography(&off).contains("https://example.org/tides"));
    assert!(bibliography(&off).contains("https://doi.org/10.5555/invented-shores"));
    assert_eq!(
        code_json(&off.edits[0].code)["citationItems"][0]["itemData"]["URL"],
        "https://example.org/clouds"
    );

    apply(&mut request, &off);
    let original = request.prefs.as_ref().unwrap();
    request.prefs = Some(original.replace(r#"name="includeURL" value="false""#, "value='true' name='includeURL'"));
    let (bare, _bare_folder) = open(None);
    let on = answer(&bare, &request);
    assert_eq!(on.prefs, request.prefs.clone().unwrap());
    assert_eq!(on.edits.len(), 1);
    assert!(bibliography(&on).contains("https://example.org/clouds"));
    apply(&mut request, &on);

    // A document saved before this preference was added uses the default.
    request.prefs = Some(off.prefs.replace(r#"<pref name="includeURL" value="false"/>"#, ""));
    assert_eq!(bibliography(&answer(&bare, &request)), bibliography(&off));
}

/// As Zotero prints them: only a style that abbreviates journals does, with
/// MEDLINE's abbreviation when the document asks for it, else the item's own.
#[test]
fn journals_are_abbreviated_only_by_a_style_that_does() {
    let trial = "@article{vale, author = {Vale, Avery}, title = {Tides}, journal = {The New England Journal of Medicine}, SHORTyear = {2024}, volume = {3}, pages = {1--9}}\n";
    let own = trial.replace("SHORT", "shortjournal = {NEJM}, ");
    let none = trial.replace("SHORT", "");
    let full = "New England Journal of Medicine";
    for (library, style, medline, name) in [
        (&own, "apa", true, full),
        (&own, "apa", false, full),
        (&own, "vancouver", true, "N Engl J Med"),
        (&own, "vancouver", false, "NEJM"),
        (&none, "vancouver", true, "N Engl J Med"),
        (&none, "vancouver", false, full),
    ] {
        let (engine, _folder) = open(Some(library));
        let mut request = journal_document();
        request.style = Some(style.into());
        request.fields[0].set = Some(FieldSet::Citation(vec![cite("vale", None)]));
        let first = answer(&engine, &request);
        let on = r#"name="automaticJournalAbbreviations" value="true""#;
        assert!(first.prefs.contains(on), "a new document has them, as in Zotero");
        apply(&mut request, &first);
        request.prefs = Some(first.prefs.replace(on, &on.replace("true", &medline.to_string())));
        let second = answer(&engine, &request);
        apply(&mut request, &second);
        let shown = &request.fields.iter().find(|field| field.id == "bib").unwrap().text;
        assert!(shown.contains(name), "{style} {medline}: {shown}");
        assert!(
            [full, "N Engl J Med", "NEJM"]
                .iter()
                .all(|other| *other == name || !shown.contains(other)),
            "{shown}"
        );
    }
}

#[test]
fn words_in_an_abandoned_placeholder_belong_to_the_author() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = word_fixture("apa");
    let field = &mut request.fields[0];
    field.code = crate::word::PLACEHOLDER.into();
    field.text = "At the lagoon".into();
    for set in [FieldSet::Citation(vec![cite("vale2024", None)]), on_page("41")] {
        request.fields[0].set = Some(set);
        assert_eq!(refused(&engine, &request), FieldsRefusal::KeptEdited("c1".into()));
    }
}

#[test]
fn writer_makes_a_typed_citation_live_in_the_same_words() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = word_fixture("apa");
    request.app = FieldsApp::Libreoffice;
    request.fields.truncate(1);
    let field = &mut request.fields[0];
    field.code = "ZOTERO_ITEM CSL_CITATION {} RNDinvented".into();
    field.text = "(Vale, 2024)".into();
    field.set = Some(FieldSet::Citation(vec![cite("vale2024", None)]));
    assert_eq!(answer(&engine, &request).edits.len(), 1);
    // Several at once, as when Ibis looks through a whole paper.
    let mut second = request.fields[0].clone();
    second.id = "second".into();
    second.code = "ZOTERO_ITEM CSL_CITATION {} RNDsecond".into();
    request.fields.push(second);
    assert_eq!(answer(&engine, &request).edits.len(), 2);
}

#[test]
fn a_locator_edit_keeps_the_citation_and_refreshes_its_text() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![field(
            "one",
            0,
            Some(FieldSet::Citation(vec![cite("vale2024", Some("7"))])),
        )],
    };
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    let id = code_json(&request.fields[0].code)["citationID"].clone();
    request.fields[0].set = Some(FieldSet::Citation(vec![cite("vale2024", Some("41"))]));
    let edited = answer(&engine, &request);
    assert_eq!(edited.edits.len(), 1);
    assert_eq!(edited.edits[0].text, "(Vale, 2024, p. 41)");
    assert_eq!(code_json(&edited.edits[0].code)["citationID"], id);

    // A whole-cluster edit at the caret must preserve a hand-edited result too.
    request.fields[0].text = "As Vale wrote".into();
    let protected = FieldsRefusal::KeptEdited("one".into());
    assert_eq!(refused(&engine, &request), protected);
    request.fields[0].code = request.fields[0].code.replace("plainCitation", "unknown");
    assert_eq!(refused(&engine, &request), protected);
    request.fields[0].text = "(Vale, 2024, p. 7)".into();
    request.fields[0].code = request.fields[0]
        .code
        .replace("\"unknown\":", "\"dontUpdate\":true,\"plainCitation\":");
    assert!(request.fields[0].code.contains("dontUpdate"));
    assert_eq!(refused(&engine, &request), protected);
}

#[test]
fn zotero_refreshed_word_documents_refresh_without_changes() {
    let (engine, _folder) = open(None);
    // Two documents written in Zotero's format by hand, and two Ibis wrote
    // through `plugins/word/mac.mjs`, each refreshed by Zotero in real Word.
    for name in ["apa", "notes", "ibis-apa", "ibis-notes"] {
        let request = word_fixture(name);
        let answer = answer(&engine, &request);
        let (before, noted) = answer.prefs.split_once(r#"<pref name="ibisStyle""#).unwrap();
        let after = noted.split_once("/>").unwrap().1;
        assert_eq!(format!("{before}{after}"), request.prefs.clone().unwrap(), "{name}");
        assert_eq!(answer.kept, vec![], "{name}");
        // Ibis writes the citations exactly as Zotero did, and only adds the
        // style they are in; the bibliography, which Word reads back as one
        // line, may differ.
        for edit in &answer.edits {
            let zotero = request.fields.iter().find(|field| field.id == edit.id).unwrap();
            assert!(
                zotero.code.contains("ZOTERO_BIBL")
                    || edit.code_only && unstyled(&edit.code) == code_json(&zotero.code),
                "{name}: {edit:?}"
            );
        }
        assert_eq!(answer.notes, name.ends_with("notes"));
    }
}

#[test]
fn a_note_style_numbers_notes_and_shortens_a_repeated_reference() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("notes");
    let mut repeat = request.fields[0].clone();
    repeat.id = "c3".into();
    repeat.note = 3;
    repeat.code = repeat.code.replace("IbisCit1", "Repeat");
    repeat.text = String::new();
    // Refreshed by Ibis, a fresh field shows nothing yet.
    repeat.code = repeat.code.replace(r#""plainCitation":"#, r#""ignored":"#);
    request.fields.insert(2, repeat);
    let answer = answer(&engine, &request);
    let edit = answer.edits.iter().find(|edit| edit.id == "c3").unwrap();
    assert_eq!(edit.text, "Quill, “Lantern Signals in Tidal Estuaries.”");
    assert_eq!(code_json(&edit.code)["properties"]["noteIndex"], 3);
}

#[test]
fn shown_words_without_an_original_are_kept_on_refresh() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    let field = &mut request.fields[0];
    field.code = field.code.replace(r#""plainCitation":"#, r#""ignored":"#);
    field.text = "The hand-written citation".into();
    assert!(field.corrected());
    let refreshed = answer(&engine, &request);
    assert_eq!(refreshed.kept[0].reason, KeptReason::Edited);
    assert!(refreshed.edits.iter().all(|edit| edit.id != "c1" || edit.code_only));
    request.fields[0].set = Some(FieldSet::Restore);
    assert!(
        answer(&engine, &request)
            .edits
            .iter()
            .any(|edit| edit.id == "c1" && !edit.code_only)
    );
}

#[test]
fn a_citation_edited_by_hand_or_marked_dont_update_is_kept() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.fields[0].text = "(Quill, 2019, as reworded)".into();
    request.fields[1].code = request.fields[1]
        .code
        .replace(r#""noteIndex":1"#, r#""noteIndex":1,"dontUpdate":true"#);
    let answer = answer(&engine, &request);
    assert_eq!(
        answer.kept,
        vec![
            KeptField {
                id: "c1".into(),
                reason: KeptReason::Edited,
                correction: None,
            },
            KeptField {
                id: "c2".into(),
                reason: KeptReason::DontUpdate,
                correction: None,
            },
        ]
    );
    assert!(answer.edits.iter().all(|edit| edit.id == "bib" || edit.code_only));
}

#[test]
fn another_paper_never_goes_under_wording_that_stays() {
    let (engine, _folder) = open(Some(LIBRARY));
    let new = CorrectedCite::Cite(cite("vale2024", None));
    let own = |index| CorrectedCite::Kept {
        index,
        was: PickerDetails::default(),
        now: PickerDetails::default(),
    };
    let ask = |change: fn(&mut Field), set: &FieldSet| {
        let mut request = word_fixture("apa");
        change(&mut request.fields[0]);
        request.fields[0].set = Some(set.clone());
        engine.document_fields(&request, &Cancellation::default()).unwrap()
    };
    let correct = |cites| FieldSet::Correct { cites, unsorted: false };
    let reworded: fn(&mut Field) = |field| field.text = "(QUILL, 2019)".into();
    let held: fn(&mut Field) = |field| field.held = true;
    let locked: fn(&mut Field) = |field| {
        field.code = field
            .code
            .replace("\"noteIndex\":", "\"dontUpdate\":true,\"noteIndex\":")
    };
    for (change, refusal) in [
        (reworded, FieldsRefusal::KeptEdited("c1".into())),
        (held, FieldsRefusal::KeptHeld("c1".into())),
        (locked, FieldsRefusal::KeptEdited("c1".into())),
    ] {
        for cites in [vec![new.clone()], vec![own(0), new.clone()]] {
            match ask(change, &correct(cites)) {
                FieldsResult::Refused(said) => assert_eq!(said, refusal),
                FieldsResult::Refreshed(answer) => panic!("{refusal:?}: {answer:?}"),
            }
        }
        // The same paper keeps its place under the person's words.
        assert!(matches!(
            ask(change, &correct(vec![own(0)])),
            FieldsResult::Refreshed(_)
        ));
    }
    assert!(matches!(ask(|_| {}, &correct(vec![new])), FieldsResult::Refreshed(_)));
}

/// Astra: "[1] (see also)" stayed "[1]" after a new citation went before it.
#[test]
fn a_citation_edited_by_hand_is_named_once_its_number_moved() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.style = Some("ieee".into());
    let numbered = answer(&engine, &request);
    apply(&mut request, &numbered);
    assert_eq!(request.fields[0].text, "[1]");
    request.fields[0].text = "[1] (see also)".into();
    let same = answer(&engine, &request);
    assert_eq!((same.kept.len(), same.stale), (1, None));

    let mut repeat = request.clone();
    let mut before = request.fields[1].clone();
    before.id = "before".into();
    repeat.fields.insert(0, before);
    let moved = answer(&engine, &repeat);
    let stale = crate::catalogue::unmarked(moved.stale.as_deref().unwrap());
    assert_eq!(
        stale,
        "Edited by hand and now out of date: “[1] (see also)” would now be “[2]”."
    );
    // Its text stays, and it is named again until the person settles it.
    apply(&mut repeat, &moved);
    assert_eq!(repeat.fields[1].text, "[1] (see also)");
    assert_eq!(answer(&engine, &repeat).stale, moved.stale);
    repeat.fields[1].set = Some(FieldSet::Keep);
    let settled = answer(&engine, &repeat);
    apply(&mut repeat, &settled);
    assert_eq!(answer(&engine, &repeat).stale, None);
}

#[test]
fn a_list_stands_straight_after_a_style_change_and_is_the_persons_otherwise() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    let mut indent = |style: Option<&str>| {
        request.style = style.map(str::to_owned);
        for field in &mut request.fields {
            field.set = (field.id == "bib" && style.is_none()).then_some(FieldSet::Restore);
        }
        let answered = answer(&engine, &request);
        let list = answered.edits.iter().find(|edit| edit.id == "bib").unwrap();
        let indent = list.indent.as_ref().map(|indent| indent.left_points);
        apply(&mut request, &answered);
        indent
    };
    assert_eq!(indent(None), Some(36));
    assert_eq!(indent(Some("vancouver")), Some(0));
    assert_eq!(indent(None), None);
    assert_eq!(indent(Some("apa")), Some(36));
}

proptest::proptest! {
    #[test]
    fn field_codecs_preserve_nested_markup_and_locator_order(text in ".{0,120}", page in 1..9999u16) {
        let value = json!({"citationItems":[{"locator":page,"itemData":{"title":text}},
            {"locator":"七","label":"chapter","itemData":{"title":"<i>عربي & 港"}}]});
        let json = value.as_object().unwrap();
        for app in [FieldsApp::Word, FieldsApp::Libreoffice, FieldsApp::GoogleDocs] {
            let code=citation_code(app,json,"RNDinvented1").unwrap();
            proptest::prop_assert!(Read::parse(&code).unwrap().same(json));
            proptest::prop_assert_eq!(code.ends_with(" RNDinvented1"),app==FieldsApp::Libreoffice);
            let cited=Field::cited(&code).unwrap();
            let locator=|index: usize| cited[index].details.locator.clone().unwrap();
            proptest::prop_assert_eq!(locator(0).value,page.to_string());
            proptest::prop_assert_eq!(locator(1).term, LocatorTerm::Chapter);
        }
    }
}

#[test]
fn what_cannot_be_read_or_cited_is_refused_by_name() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = word_fixture("apa");
    request.prefs = None;
    assert_eq!(refused(&engine, &request), FieldsRefusal::NoStyle);
    request.style = Some("not-a-carried-style".into());
    assert_eq!(
        refused(&engine, &request),
        FieldsRefusal::UnknownStyle("not-a-carried-style".into())
    );
    let mut request = word_fixture("apa");
    request.fields[1].code = " ADDIN ZOTERO_ITEM CSL_CITATION {not json ".into();
    assert_eq!(refused(&engine, &request), FieldsRefusal::UnreadableField("c2".into()));
    let mut request = word_fixture("apa");
    request.fields[1].id = "c1".into();
    assert_eq!(refused(&engine, &request), FieldsRefusal::SameId("c1".into()));
    let mut request = word_fixture("apa");
    request
        .fields
        .push(field("new", 0, Some(FieldSet::Citation(vec![cite("missing", None)]))));
    assert_eq!(
        refused(&engine, &request),
        FieldsRefusal::Reference {
            field: "new".into(),
            problem: KeyProblem::Missing
        }
    );
}

#[test]
fn formatted_citations_are_rtf_as_zotero_writes_them() {
    let italic = DisplayRun {
        italic: true,
        ..plain_run("Paper Harbours")
    };
    assert_eq!(
        rtf(&[plain_run("“A” {x} \\ "), italic]),
        "\\uc0\\u8220{}A\\uc0\\u8221{} \\{x\\} \\\\ {\\i{}Paper Harbours}"
    );
}

/// The CLI and app reach the method through the daemon, which reads the
/// reply back: an edit has to survive the trip.
#[test]
fn a_reply_crosses_the_daemon() {
    let (engine, _folder) = open(Some(LIBRARY));
    let params = json!({"app":"word","style":"apa","fields":[{"id":"b1","code":" ADDIN ZOTERO_ITEM CSL_CITATION {} ","text":"","note":0,"set":{"citation":[{"item":{"by":"key","value":"fen2023"}}]}}]});
    let method = crate::Method::Fields;
    let reply = engine.reply(method, &params, &Cancellation::default()).unwrap().data;
    let back = method.decode_reply(json!(reply)).unwrap();
    assert!(matches!(back, crate::Reply::Fields(FieldsResult::Refreshed(answer)) if answer.edits.len() == 1));
}

#[test]
fn a_kept_copy_gets_its_own_id_and_custom_text_stays() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.fields[0].code = request.fields[0]
        .code
        .replace(r#""noteIndex":0"#, r#""noteIndex":0,"dontUpdate":true"#);
    let mut copy = request.fields[0].clone();
    copy.id = "copy".into();
    request.fields.insert(1, copy);
    request.fields[2].code = request.fields[2]
        .code
        .replace(r#""noteIndex":1"#, r#""noteIndex":1,"custom":"Ostrander, as I put it""#);
    let answer = answer(&engine, &request);
    let kept: Vec<_> = answer.kept.iter().map(|kept| (kept.id.as_str(), kept.reason)).collect();
    assert_eq!(
        kept,
        [
            ("c1", KeptReason::DontUpdate),
            ("copy", KeptReason::DontUpdate),
            ("c2", KeptReason::Edited)
        ]
    );
    let copy = answer.edits.iter().find(|edit| edit.id == "copy").unwrap();
    assert!(copy.code_only && copy.paragraphs.is_empty());
    assert_ne!(code_json(&copy.code)["citationID"], "IbisCit1");
    assert!(answer.edits.iter().all(|edit| edit.id == "bib" || edit.code_only));
}

#[test]
fn a_new_citation_writes_every_citation_of_its_work_with_the_library_record() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![field("old", 0, Some(FieldSet::Citation(vec![cite("vale2024", None)])))],
    };
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    // The document's copy is older than the library's.
    let stale = request.fields[0]
        .code
        .replace("[[2024]]", "[[2023]]")
        .replace("(Vale, 2024)", "(Vale, 2023)");
    request.fields[0].code = stale;
    request.fields[0].text = "(Vale, 2023)".into();
    request
        .fields
        .push(field("new", 0, Some(FieldSet::Citation(vec![cite("vale2024", None)]))));
    let mut delayed = request.clone();
    delayed.prefs = Some(first.prefs.replace(
        "</prefs>",
        r#"<pref name="delayCitationUpdates" value="true"/></prefs>"#,
    ));
    let insert = answer(&engine, &delayed);
    apply(&mut delayed, &insert);
    assert_eq!(delayed.fields[0].text, "(Vale, 2023)");
    let settled = answer(&engine, &delayed);
    apply(&mut delayed, &settled);
    assert_eq!(delayed.fields[0].text, "(Vale, 2024)");
    let answer = answer(&engine, &request);
    let texts: Vec<_> = answer
        .edits
        .iter()
        .map(|edit| (edit.id.as_str(), edit.text.as_str()))
        .collect();
    assert_eq!(texts, [("old", "(Vale, 2024)"), ("new", "(Vale, 2024)")]);
    let old = code_json(&answer.edits[0].code);
    assert_eq!(
        old["citationItems"][0]["itemData"]["issued"],
        json!({"date-parts": [[2024]]})
    );
}

#[test]
fn a_changed_citation_keeps_the_rest_of_it_to_the_letter() {
    let (engine, _folder) = open(Some(LIBRARY));
    // Ibis's library has neither of these. Another program wrote them, with keys of its own.
    // Ibis writes the names of a citation's parts in alphabetical order, as these are.
    let lost = r#"{"id":17,"itemData":{"author":[{"family":"Fen","given":"Bo"}],"id":17,"issued":{"date-parts":[["1999"]]},"title":"Lost Lanterns","type":"book"},"label":"page","locator":"5","prefix":"see ","uris":["http://zotero.org/users/1/items/LOST2345"],"zeta":1}"#;
    let other = r#"{"itemData":{"author":[{"family":"Reed","given":"Di"}],"title":"Other Lanterns","type":"book"},"suppress-author":true,"uris":["http://zotero.org/users/1/items/OTHR2345"]}"#;
    let code = format!(
        r#" ADDIN ZOTERO_ITEM CSL_CITATION {{"citationID":"invented1","properties":{{"noteIndex":0}},"ibisManaged":true,"citationItems":[{lost},{other}]}} "#
    );
    let cited = Field::cited(&code).unwrap();
    let kept = |index: usize, now: &PickerDetails| CorrectedCite::Kept {
        index,
        was: cited[index].details.clone(),
        now: now.clone(),
    };
    let same = |index: usize| kept(index, &cited[index].details);
    let new = |engine: &Engine| {
        let snapshot = engine.snapshot().unwrap();
        let record = snapshot
            .objects()
            .iter()
            .find_map(|object| object.object.as_record())
            .unwrap();
        let (identity, data) = field_record(record).unwrap();
        CorrectedCite::New(PickerWordReference {
            identity,
            item_data: serde_json::to_string(&data).unwrap(),
            locator: None,
            prefix: String::new(),
            suffix: String::new(),
            suppress_author: false,
            in_zotero: false,
        })
    };
    let request = |cites: Vec<CorrectedCite>| FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![Field {
            code: code.clone(),
            ..field("c1", 0, Some(FieldSet::Correct { cites, unsorted: false }))
        }],
    };
    let (nothing, _folder) = open(None);
    for (engine, cites) in [
        (&nothing, vec![same(0), same(1)]),
        (&engine, vec![new(&engine), same(1), same(0)]),
    ] {
        let written = answer(engine, &request(cites)).edits[0].code.clone();
        assert!(written.contains(lost) && written.contains(other), "{written}");
    }
    // Only what was changed is written, and the other reference is as it was.
    let details = PickerDetails {
        prefix: None,
        ..cited[0].details.clone()
    };
    let written = answer(&nothing, &request(vec![kept(0, &details), same(1)])).edits[0]
        .code
        .clone();
    assert!(
        written.contains(&lost.replace(r#","prefix":"see ""#, "")) && written.contains(other),
        "{written}"
    );

    for refused in [
        vec![],
        vec![same(0), same(0)],
        vec![
            same(0),
            CorrectedCite::Kept {
                index: 2,
                was: PickerDetails::default(),
                now: PickerDetails::default(),
            },
        ],
    ] {
        let refused = nothing.document_fields(&request(refused), &Cancellation::default());
        assert_eq!(refused.unwrap_err().code, ErrorCode::BadInput);
    }
}

#[test]
fn an_unsorted_citation_keeps_its_order() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![field(
            "c1",
            0,
            Some(FieldSet::Citation(vec![cite("vale2024", None), cite("fen2023", None)])),
        )],
    };
    let first = answer(&engine, &request);
    assert_eq!(first.edits[0].text, "(Fen, 2023; Vale, 2024)");
    apply(&mut request, &first);
    request.fields[0].code = request.fields[0]
        .code
        .replace(r#""noteIndex":0"#, r#""noteIndex":0,"unsorted":true"#);
    assert_eq!(answer(&engine, &request).edits[0].text, "(Vale, 2024; Fen, 2023)");
}

#[test]
fn a_citation_leaves_its_note_only_with_a_note_style() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    let noted: Vec<_> = request
        .fields
        .iter()
        .filter(|f| f.note != 0)
        .map(|f| f.id.clone())
        .collect();
    assert_eq!(noted, ["c2"]);
    // An explanatory footnote is an ordinary place to cite in an in-text style.
    assert!(answer(&engine, &request).move_fields.is_empty());
    request.style = Some("chicago-author-date".into());
    assert!(answer(&engine, &request).move_fields.is_empty());
    request.style = Some("chicago-notes-bibliography".into());
    request.prefs = Some(answer(&engine, &request).prefs);
    request.style = Some("apa".into());
    assert_eq!(answer(&engine, &request).move_fields, noted);
    // A note style Ibis does not carry is known by the document's own mark.
    request.prefs = request
        .prefs
        .map(|prefs| prefs.replace("chicago-notes-bibliography", "invented-notes"));
    assert_eq!(answer(&engine, &request).move_fields, noted);
}

#[test]
fn a_restyle_between_text_and_notes_says_where_citations_go_and_prefs_must_be_zoteros() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.style = Some("chicago-notes-bibliography".into());
    let restyled = answer(&engine, &request);
    assert!(restyled.notes);
    // c2 is already in a note. The bibliography stays in the body.
    assert_eq!(restyled.move_fields, ["c1"]);
    assert_eq!(
        Field::document_style(FieldsApp::Word, Some(&restyled.prefs), std::iter::empty()).as_deref(),
        Some("chicago-notes-bibliography")
    );
    // With no citation yet, the preferences follow the style.
    request.fields.retain(|field| field.id == "bib");
    let notes = answer(&engine, &request);
    assert!(notes.move_fields.is_empty());
    assert!(notes.notes && notes.prefs.contains(r#"<pref name="noteType" value="1"/>"#));
    request.prefs = Some(notes.prefs);
    request.style = Some("apa".into());
    assert!(!answer(&engine, &request).prefs.contains("noteType"));

    let fixture = word_fixture("apa").prefs.unwrap();
    for prefs in [
        fixture.replace(r#"data-version="3""#, r#"data-version="999""#),
        fixture.trim_end_matches("</data>").into(),
    ] {
        let mut request = word_fixture("apa");
        request.prefs = Some(prefs);
        assert_eq!(refused(&engine, &request), FieldsRefusal::UnreadablePrefs);
    }
}

#[test]
fn a_restyle_answers_for_the_document_as_its_moves_leave_it() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: ["b1", "b2"]
            .map(|id| field(id, 0, Some(FieldSet::Citation(vec![cite("vale2024", None)]))))
            .into(),
    };
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    request.style = Some("chicago-notes-bibliography".into());
    let place = |id: &str, notes_before| CitationPlace {
        ids: vec![id.into()],
        before: "d ".into(),
        notes_before,
        outside: None,
    };
    request.places = Some(vec![place("b1", 0), place("b2", 1)]);
    let whole = answer(&engine, &request);
    assert!(whole.move_fields.is_empty());
    assert_eq!(whole.steps.len(), 2);

    // The same as asking about the document once the moves are done.
    let mut moved = request.clone();
    moved.places = None;
    (moved.fields[0].note, moved.fields[1].note) = (1, 3);
    let again = answer(&engine, &moved);
    assert!(again.steps.is_empty());
    let shown = |answer: &FieldsAnswer| -> Vec<_> {
        answer
            .edits
            .iter()
            .map(|edit| {
                let note = code_json(&edit.code)["properties"]["noteIndex"].clone();
                (edit.id.clone(), edit.text.clone(), note)
            })
            .collect()
    };
    assert_eq!(shown(&whole), shown(&again));

    // Places for other citations than the answer named are refused.
    request.places = Some(vec![place("b1", 0)]);
    assert!(engine.document_fields(&request, &Cancellation::default()).is_err());
}

#[test]
fn a_document_may_cite_more_than_one_selection_can_and_too_many_are_refused_before_any_is_looked_up() {
    let (engine, _folder) = open(Some(LIBRARY));
    let request = |key: &str, count: usize| FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: (0..2)
            .map(|index| {
                let cites = (0..count).map(|_| cite(key, None)).collect();
                field(&format!("c{index}"), 0, Some(FieldSet::Citation(cites)))
            })
            .collect(),
    };
    assert_eq!(answer(&engine, &request("vale2024", 501)).edits.len(), 2);
    assert_eq!(refused(&engine, &request("absent", 10_001)), FieldsRefusal::TooLarge);

    // Those already there count too.
    let mut full = request("vale2024", 5);
    let first = answer(&engine, &full);
    apply(&mut full, &first);
    let there = full.fields[0].clone();
    full.fields = (0..4_000)
        .map(|index| Field {
            id: format!("c{index}"),
            ..there.clone()
        })
        .chain([field("new", 0, Some(FieldSet::Citation(vec![cite("absent", None)])))])
        .collect();
    assert_eq!(refused(&engine, &full), FieldsRefusal::TooLarge);
}

#[test]
fn a_kept_citation_carries_the_newest_record_too() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![field("old", 0, Some(FieldSet::Citation(vec![cite("vale2024", None)])))],
    };
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    // An older copy of the work, reworded by hand.
    request.fields[0].code = request.fields[0]
        .code
        .replace("[[2024]]", "[[2023]]")
        .replace("(Vale, 2024)", "(Vale, 2023)");
    request.fields[0].text = "Vale's (2023) lanterns".into();
    request
        .fields
        .push(field("new", 0, Some(FieldSet::Citation(vec![cite("vale2024", None)]))));
    let second = answer(&engine, &request);
    assert_eq!(second.kept[0].id, "old");
    let old = second.edits.iter().find(|edit| edit.id == "old").unwrap();
    assert!(old.code_only);
    assert_eq!(
        code_json(&old.code)["citationItems"][0]["itemData"]["issued"],
        json!({"date-parts": [[2024]]})
    );
    // So the next refresh, with the library gone, keeps the newer record.
    apply(&mut request, &second);
    request.fields[0].text = "Vale's (2023) lanterns".into();
    let (offline, _folder) = open(None);
    let third = answer(&offline, &request);
    assert!(third.edits.is_empty(), "{:?}", third.edits);
}

#[test]
fn note_placement_and_kind_survive_a_restyle_and_prefs_must_parse() {
    let (engine, _folder) = open(None);
    // A style Ibis does not know, whose citations Zotero put in notes.
    let mut request = word_fixture("notes");
    let prefs = request.prefs.clone().unwrap();
    request.prefs = Some(prefs.replace("styles/chicago-notes-bibliography", "styles/invented-house-notes"));
    request.style = Some("apa".into());
    let back = answer(&engine, &request);
    assert!(!back.notes && !back.prefs.contains("noteType"), "{}", back.prefs);

    // Endnotes stay endnotes from one note style to another.
    let mut request = word_fixture("notes");
    request.prefs = Some(prefs.replace(r#""noteType" value="1""#, r#""noteType" value="2""#));
    request.style = Some("china-national-standard-gb-t-7714-2025-note".into());
    let restyled = answer(&engine, &request);
    assert!(
        restyled.prefs.contains(r#"<pref name="noteType" value="2"/>"#),
        "{}",
        restyled.prefs
    );

    for broken in [
        prefs.replace("</prefs>", "</pref>"),
        prefs.replace(r#"<style id"#, r#"<prefs><style id"#),
        format!("{prefs}<data/>"),
    ] {
        let mut request = word_fixture("notes");
        request.prefs = Some(broken);
        assert_eq!(refused(&engine, &request), FieldsRefusal::UnreadablePrefs);
    }
}

#[test]
fn a_record_the_style_leaves_out_of_its_bibliography_is_still_cited() {
    // Chicago's notes cite a private document but leave it out of the bibliography.
    let (engine, _folder) = open(Some(&format!(
        "{LIBRARY}@misc{{tide2020, author = {{Smith-Jones, Aino}}, title = {{Tide street}}, year = {{2020}}}}\n"
    )));
    let request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::Word,
        prefs: None,
        style: Some("chicago-notes-bibliography".into()),
        places: None,
        fields: vec![
            field("one", 1, Some(FieldSet::Citation(vec![cite("tide2020", None)]))),
            field("two", 2, Some(FieldSet::Citation(vec![cite("vale2024", None)]))),
            field("bib", 0, Some(FieldSet::Bibliography)),
        ],
    };
    let answer = answer(&engine, &request);
    assert_eq!(answer.edits[0].text, "Aino Smith-Jones, “Tide Street,” 2020.");
    let bibliography = &answer.edits[2];
    assert_eq!(bibliography.paragraphs.len(), 1);
    assert!(
        bibliography.text.starts_with("Vale, Avery. Lanterns of the North."),
        "{}",
        bibliography.text
    );
}

#[test]
fn google_docs_named_ranges_refresh_without_word_or_reference_mark_wrappers() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        app: FieldsApp::GoogleDocs,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![
            field("one", 0, Some(FieldSet::Citation(vec![cite("vale2024", Some("7"))]))),
            field("bibl", 0, Some(FieldSet::Bibliography)),
        ],
    };
    let first = answer(&engine, &request);
    assert!(first.prefs.contains(r#"name="fieldType" value="NamedRange""#));
    assert_eq!(first.edits.len(), 2);
    let code = first.edits[0].code.strip_prefix(CITATION).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(code).unwrap()["citationItems"][0]["locator"],
        "7"
    );
    assert!(first.edits[1].code.starts_with(BIBLIOGRAPHY));
    assert!(first.edits[1].code.ends_with(BIBLIOGRAPHY_END));
    apply(&mut request, &first);
    assert!(answer(&engine, &request).edits.is_empty());
    request.style = Some("chicago-author-date".into());
    let restyled = answer(&engine, &request);
    assert!(restyled.prefs.contains("chicago-author-date"));
    assert_eq!(restyled.edits[0].id, "one");
    apply(&mut request, &restyled);
    assert!(answer(&engine, &request).edits.is_empty());
}

/// Whoever can edit a Google document can change the script that asks. So an
/// address alone, or with another work's details, gets nothing back.
#[test]
fn a_google_document_gets_details_only_of_works_it_already_holds() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"google-docs","style":"apa","fields":[{"id":"a","set":{"citation":[cite("vale2024",None)]}}]
    }))
    .unwrap();
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    request.current_library = true;
    let honest = request.fields[0].code.clone();
    let mut ask = |app: FieldsApp, data: Option<Value>| {
        let mut json = code_json(&honest);
        let item = json["citationItems"][0].as_object_mut().unwrap();
        match data {
            Some(data) => item["itemData"] = data,
            None => drop(item.remove("itemData")),
        }
        request.app = app;
        request.fields[0].code = codec::citation_code(app, json.as_object().unwrap(), "").unwrap();
        let result = engine.document_fields(&request, &Cancellation::default()).unwrap();
        let works = match &result {
            FieldsResult::Refreshed(answer) => answer.from_library.clone(),
            FieldsResult::Refused(_) => Vec::new(),
        };
        (serde_json::to_string(&result).unwrap(), works)
    };
    let title = "Lanterns of the North";
    for data in [
        None,
        Some(json!({"type":"book","title":"The"})),
        Some(json!({"type":"book","title":"","issued":{"date-parts":[[2024]]}})),
        // A common title is easily guessed.
        Some(json!({"type":"book","title":title})),
        Some(json!({"type":"book","title":title,"issued":{"date-parts":[[2024]]}})),
        Some(json!({"type":"book","title":title,"author":[{"family":"Fen"}],"issued":{"date-parts":[[2024]]}})),
        Some(json!({"type":"book","title":title,"author":[{"family":"Vale"}],"issued":{"date-parts":[[2023]]}})),
    ] {
        let (said, works) = ask(FieldsApp::GoogleDocs, data);
        assert!(!said.contains("Imaginary Press"), "{said}");
        assert!(works.is_empty());
    }
    let known = json!({"type":"book","title":title,"author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]}});
    let (said, works) = ask(FieldsApp::GoogleDocs, Some(known));
    assert!(said.contains("Imaginary Press"), "{said}");
    assert_eq!(works, [title]);
    // Word's own fields come from the person.
    assert!(ask(FieldsApp::Word, None).0.contains(title));
}

/// What a person allows by name is the list of records in the answer, whatever
/// addresses the document gives them.
#[test]
fn an_update_names_every_record_it_took_from_the_library() {
    let library = "@book{vale2024,title={Lanterns of the North},author={Vale, Avery},year={2024}}\n\
        @book{fen2023,title={Clouds over Hills},author={Fen, Rowan},year={2023}}\n";
    let (engine, _folder) = open(Some(library));
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"google-docs","style":"apa","fields":[
            {"id":"a","set":{"citation":[cite("vale2024",None)]}},
            {"id":"b","set":{"citation":[cite("fen2023",None)]}},
            {"id":"c","set":{"citation":[cite("fen2023",None)]}}
        ]
    }))
    .unwrap();
    let first = answer(&engine, &request);
    assert!(first.from_library.is_empty(), "not an update");
    apply(&mut request, &first);
    for field in &mut request.fields {
        let mut json = code_json(&field.code);
        let item = &mut json["citationItems"][0];
        item["uris"] = json!(["urn:ibis:shared", item["uris"][0]]);
        field.code = codec::citation_code(FieldsApp::GoogleDocs, json.as_object().unwrap(), "").unwrap();
    }
    request.current_library = true;
    let mut named = answer(&engine, &request).from_library;
    named.sort();
    assert_eq!(named, ["Clouds over Hills", "Lanterns of the North"]);
}

#[test]
fn a_source_citation_follows_the_active_library_link_without_changing_its_identity() {
    let (source, folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        app: FieldsApp::Libreoffice,
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![
            field("one", 0, Some(FieldSet::Citation(vec![cite("vale2024", Some("7"))]))),
            field("bib", 0, Some(FieldSet::Bibliography)),
        ],
    };
    let first = answer(&source, &request);
    apply(&mut request, &first);
    let original = code_json(&request.fields[0].code)["citationItems"][0]["uris"].clone();
    let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
    std::fs::write(&path, LIBRARY.replace("Lanterns of the North", "Revised Lanterns")).unwrap();
    let stop = Cancellation::default();
    let open_linked = || {
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&path, &stop).unwrap();
        engine
    };
    let linked = open_linked();
    request.current_library = true;
    let updated = answer(&linked, &request);
    assert_eq!(updated.unresolved, None);
    assert!(bibliography(&updated).contains("Revised Lanterns"));
    apply(&mut request, &updated);
    assert_eq!(code_json(&request.fields[0].code)["citationItems"][0]["uris"], original);
    assert!(answer(&linked, &request).edits.is_empty());

    // An old copy whose source just failed is no correction of the document.
    std::fs::write(&path, LIBRARY).unwrap();
    let stale = open_linked();
    assert!(!answer(&stale, &request).edits.is_empty());
    let source = ibis_sources::library_id(&path);
    stale.shared.failed(&source, ErrorCode::SourceUnavailable).unwrap();
    let kept = answer(&stale, &request);
    assert!(kept.outdated && kept.edits.is_empty());
    let (other, _other) = open(Some(LIBRARY));
    let named = answer(&other, &request).unresolved.unwrap();
    assert!(named.contains("Revised Lanterns"), "{named}");
}

/// The first reference on this page, and the rest of the citation as it is.
fn on_page(page: &str) -> FieldSet {
    FieldSet::Correct {
        cites: vec![CorrectedCite::Kept {
            index: 0,
            was: PickerDetails::default(),
            now: PickerDetails {
                locator: cite("draft", Some(page)).locator,
                ..PickerDetails::default()
            },
        }],
        unsorted: false,
    }
}

#[test]
fn word_docs_return_preserves_citation_identity_and_revised_locator() {
    let (engine, _folder) = open(None);
    for name in ["apa", "notes"] {
        let mut request = word_fixture(name);
        let original = code_json(&request.fields[1].code);
        request.app = FieldsApp::GoogleDocs;
        let docs = answer(&engine, &request);
        apply(&mut request, &docs);
        assert!(answer(&engine, &request).edits.is_empty());
        request.fields[1].set = Some(on_page("41"));
        let revised = answer(&engine, &request);
        apply(&mut request, &revised);
        request.app = FieldsApp::Word;
        let word = answer(&engine, &request);
        apply(&mut request, &word);
        assert!(request.fields.iter().all(|f| f.code.starts_with(" ADDIN ")));
        let returned = code_json(&request.fields[1].code);
        assert_eq!(returned["citationID"], original["citationID"]);
        assert_eq!(returned["properties"]["noteIndex"], original["properties"]["noteIndex"]);
        assert_eq!(returned["citationItems"][0]["locator"], "41");
        assert!(request.fields[1].text.contains("41"));
        assert!(request.fields[2].text.contains("Ostrander"));
        assert!(answer(&engine, &request).edits.is_empty());
    }
}

#[test]
fn a_refresh_keeps_a_bibliography_edited_in_the_document() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"word", "style":"apa", "fields":[
            {"id":"one","set":{"citation":[cite("vale2024",None)]}},
            {"id":"bib","set":"bibliography"}
        ]
    }))
    .unwrap();
    let initial = answer(&engine, &request);
    apply(&mut request, &initial);
    request.fields[1].text.push_str(" My correction.");
    request.style = Some("chicago-author-date".into());
    let refreshed = answer(&engine, &request);
    assert!(refreshed.edits.iter().all(|edit| edit.id != "bib"));
    assert_eq!(refreshed.kept[0].reason, KeptReason::Edited);

    // Its entries can be looked at, and an edit of one leaves the rest as it is.
    let mut set = |change| {
        request.fields[1].set = Some(change);
        (request.fields[1].review(), answer(&engine, &request))
    };
    let (review, looked) = set(FieldSet::EditBibliography(BTreeMap::new()));
    assert_eq!(
        (review.issues, review.actions),
        (vec!["manual"], vec![FieldSet::Restore])
    );
    assert!(looked.edits.is_empty() && looked.entries.len() == 1);
    let one = BTreeMap::from([(looked.entries[0].0.clone(), Some("Another wording".to_owned()))]);
    let (_, changed) = set(FieldSet::EditBibliography(one));
    assert!(changed.edits.iter().all(|edit| edit.id != "bib"));
    // Only Restore writes over it.
    let (_, restored) = set(FieldSet::Restore);
    assert!(restored.kept.is_empty());
    apply(&mut request, &restored);
    assert!(!request.fields[1].text.contains("My correction"));
    assert!(request.fields[1].review().issues.is_empty());
}

/// A key in a file can move to another entry. The document then keeps what it
/// cites, and says that it was not found, until the work is back.
#[test]
fn a_document_never_takes_another_work_that_got_its_key() {
    let (_, folder) = open(None);
    let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
    let tides = "title={Tides of the North},author={Tern, Kai},year={2021}";
    let reeds = "title={A Field Guide to Reeds},author={Tern, Kai},year={2021}";
    let library = |entries: &[(&str, &str)]| {
        let entries = entries.iter().map(|(key, fields)| format!("@book{{{key},{fields}}}\n"));
        std::fs::write(&path, entries.collect::<String>()).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        engine
    };
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"word","style":"apa","fields":[
            {"id":"a","set":{"citation":[cite("tern2021a",Some("17"))]}},
            {"id":"bib","set":"bibliography"}
        ]
    }))
    .unwrap();
    let first = answer(&library(&[("tern2021a", tides), ("tern2021b", reeds)]), &request);
    apply(&mut request, &first);
    request.current_library = true;
    let before = request.fields[0].code.clone();

    // The keys were swapped, and then the first entry was deleted.
    for entries in [
        &[("tern2021a", reeds), ("tern2021b", tides)][..],
        &[("tern2021a", reeds)],
    ] {
        let answered = answer(&library(entries), &request);
        assert!(
            answered
                .unresolved
                .as_ref()
                .is_some_and(|named| named.contains("Tides"))
        );
        assert!(!json!(answered.edits).to_string().contains("Reeds"));
        apply(&mut request, &answered);
        assert_eq!(
            code_json(&request.fields[0].code)["citationItems"],
            code_json(&before)["citationItems"]
        );
    }

    // A correction of the same work is taken, page and all.
    let corrected = "title={Tides of the Far North},author={Tern, Kai},year={2021},doi={10.5555/tides}";
    let answered = answer(&library(&[("tern2021a", corrected)]), &request);
    assert_eq!(answered.unresolved, None);
    apply(&mut request, &answered);
    let item = &code_json(&request.fields[0].code)["citationItems"][0];
    assert_eq!(item["itemData"]["title"], "Tides of the Far North");
    assert_eq!(item["locator"], "17");
}

#[test]
fn delayed_updates_leave_the_list_alone_until_refresh() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"word","style":"apa","fields":[
            {"id":"one","set":{"citation":[cite("vale2024",None)]}},
            {"id":"bib","set":"bibliography"}
        ]
    }))
    .unwrap();
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    request.prefs = Some(first.prefs.replace(
        "</prefs>",
        r#"<pref name="delayCitationUpdates" value="true"/></prefs>"#,
    ));
    request.fields[0].text = "Kept by hand".into();
    request
        .fields
        .push(field("two", 0, Some(FieldSet::Citation(vec![cite("fen2023", None)]))));
    let inserted = answer(&engine, &request);
    assert_eq!(inserted.edits.len(), 1);
    assert_eq!(inserted.edits[0].id, "two");
    apply(&mut request, &inserted);
    let settled = answer(&engine, &request);
    assert_eq!(settled.kept[0].reason, KeptReason::Edited);
    assert!(bibliography(&settled).contains("Clouds"));
}

#[test]
fn changing_a_locator_keeps_manual_words_until_explicit_restore() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.fields[0].text = "By hand".into();
    request.fields[0].set = Some(on_page("17"));
    assert_eq!(refused(&engine, &request), FieldsRefusal::KeptEdited("c1".into()));
    assert_eq!(request.fields[0].text, "By hand");
    request.fields[0].set = Some(FieldSet::Restore);
    let restored = answer(&engine, &request);
    apply(&mut request, &restored);
    request.fields[0].set = Some(on_page("17"));
    assert!(answer(&engine, &request).edits[0].text.contains("17"));
}

#[test]
fn a_citation_changes_as_a_whole_and_keeps_a_work_no_library_has() {
    let (writer, _folder) = open(Some(LIBRARY));
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"word", "style":"apa",
        "fields":[{"id":"one","set":{"citation":[cite("vale2024",Some("7")), cite("fen2023",None)]}}]
    }))
    .unwrap();
    let first = answer(&writer, &request);
    apply(&mut request, &first);
    let was = code_json(&request.fields[0].code)["citationItems"].clone();

    // The other library has Fen, and never had Vale.
    let (engine, _folder) = open(Some(
        &LIBRARY
            .replace("vale2024", "gone2024")
            .replace("Lanterns of the North", "Other"),
    ));
    let mut correct = |cites: Value| {
        request.fields[0].set =
            Some(serde_json::from_value(json!({"correct":{"cites":cites,"unsorted":false}})).unwrap());
        engine.document_fields(&request, &Cancellation::default())
    };
    let items = |result: Result<FieldsResult, EngineError>| {
        let Ok(FieldsResult::Refreshed(answer)) = result else {
            panic!("refused")
        };
        let edit = &answer.edits[0];
        (code_json(&edit.code)["citationItems"].clone(), edit.text.clone())
    };
    let page = json!({"locator":{"term":"page","value":"7"}});

    // Words around one, and the other left alone, word for word.
    let details =
        json!({"locator":{"term":"chapter","value":"3"},"prefix":"see","suffix":"in short","form":"year-only"});
    let (now, text) = items(correct(
        json!([{"kept":{"index":0,"was":page,"now":details}},{"kept":{"index":1,"was":{},"now":{}}}]),
    ));
    assert_eq!((&now[0]["itemData"], &now[1]), (&was[0]["itemData"], &was[1]));
    assert_eq!(
        (&now[0]["prefix"], &now[0]["label"], &now[0]["suppress-author"]),
        (&json!("see"), &json!("chapter"), &json!(true))
    );
    assert!(text.contains("see 2024") && text.contains("in short"), "{text}");

    // Its page goes, the other one goes, and a work from this library comes in.
    let fen = json!({"cite":{"item":{"by":"key","value":"fen2023"},"locator":{"term":"page","value":"2"}}});
    let (now, _) = items(correct(json!([{"kept":{"index":0,"was":page,"now":{}}},fen])));
    assert_eq!((now.as_array().unwrap().len(), now[0].get("locator")), (2, None));
    assert_eq!(
        (&now[0]["itemData"], &now[1]["locator"]),
        (&was[0]["itemData"], &json!("2"))
    );

    // Nothing left, and a place that is not there.
    for wrong in [json!([]), json!([{"kept":{"index":2,"was":{},"now":{}}}])] {
        assert!(correct(wrong.clone()).is_err(), "{wrong}");
    }
}

#[test]
fn bibliography_overrides_follow_the_work_through_reordering_and_restore() {
    let (engine, _folder) = open(Some(JOURNALS));
    let mut request = journal_document();
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    let edit = |request: &mut FieldsRequest, changes| {
        request.fields[1].set = Some(FieldSet::EditBibliography(changes));
        answer(&engine, request)
    };
    request.style = Some("chicago-author-date".into());
    let review = edit(&mut request, BTreeMap::new());
    assert!(review.edits.is_empty());
    request.style = None;
    let fen = review
        .entries
        .iter()
        .find(|(_, text, _)| text.contains("Clouds"))
        .unwrap()
        .0
        .clone();
    let vale = review
        .entries
        .iter()
        .find(|(_, text, _)| text.contains("Tides"))
        .unwrap()
        .0
        .clone();
    let changed = edit(
        &mut request,
        BTreeMap::from([
            (fen.clone(), Some("Manually corrected".into())),
            (vale.clone(), Some(String::new())),
        ]),
    );
    apply(&mut request, &changed);
    request.style = Some("chicago-author-date".into());
    let restyled = answer(&engine, &request);
    assert!(bibliography(&restyled).contains("Manually corrected"));
    assert!(!bibliography(&restyled).contains("Tides"));
    apply(&mut request, &restyled);
    let restored = edit(&mut request, BTreeMap::from([(fen, None), (vale, None)]));
    assert!(bibliography(&restored).contains("Clouds"));
    assert!(bibliography(&restored).contains("Tides"));
}

#[test]
fn host_round_trip_changes_envelopes_even_for_kept_fields() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.fields[1].text = "確認 <i>عربي & 7".into();
    request.fields[1].code = request.fields[1].code.replace("Paper harbours", "港 <i>عربي & 🐦");
    let citations: Vec<_> = request.fields[..2].iter().map(|f| code_json(&f.code)).collect();
    for (app, kind) in [
        (FieldsApp::Libreoffice, "ReferenceMark"),
        (FieldsApp::Word, "Field"),
        (FieldsApp::GoogleDocs, "NamedRange"),
        (FieldsApp::Word, "Field"),
    ] {
        request.app = app;
        let result = answer(&engine, &request);
        assert_eq!(result.edits.len(), 3);
        assert!(result.edits[1].code_only);
        assert!(result.prefs.contains(&format!(r#"name="fieldType" value="{kind}""#)));
        apply(&mut request, &result);
        for field in &request.fields {
            assert_eq!(field.code.starts_with(" ADDIN "), app == FieldsApp::Word);
            assert_eq!(field.code.contains(" RND"), app == FieldsApp::Libreoffice);
        }
        assert_eq!(
            request.fields[..2]
                .iter()
                .map(|f| unstyled(&f.code))
                .collect::<Vec<_>>(),
            citations
        );
        assert_eq!(request.fields[1].text, "確認 <i>عربي & 7");
        assert!(request.fields[2].text.contains("Ostrander"));
        assert!(answer(&engine, &request).edits.is_empty());
    }
}

#[test]
fn a_file_going_between_writer_and_word_changes_wrappers_and_nothing_else() {
    for name in ["apa", "notes"] {
        let mut request = word_fixture(name);
        // Zotero's own citation goes along without a question, as nothing in it changes.
        request.fields[0].code = request.fields[0].code.replace(
            "urn:ibis:document:item-a",
            "http://zotero.org/users/local/Invented/items/ABC12345",
        );
        request.fields[1].text = "Hand edit".into();
        let carry = |request: &mut FieldsRequest, app| {
            let (prefs, edits) = Field::carry(app, request.prefs.as_deref(), &request.fields);
            assert!(edits.iter().all(|edit| edit.code_only));
            for (field, edit) in request.fields.iter_mut().zip(&edits) {
                assert_eq!(
                    (&field.id, &field.code, &field.text),
                    (&edit.id, &edit.expect, &edit.text)
                );
                field.code.clone_from(&edit.code);
            }
            request.prefs = prefs;
            edits.len()
        };
        let codes = |request: &FieldsRequest| -> Vec<String> {
            request
                .fields
                .iter()
                .map(|field| field.code.trim().to_owned())
                .collect()
        };
        let from_word = codes(&request);
        assert_eq!(carry(&mut request, FieldsApp::Libreoffice), 3);
        assert!(request.prefs.as_ref().unwrap().contains("ReferenceMark"));
        for (field, code) in request.fields.iter().zip(&from_word) {
            let (kept, mark) = field.code.rsplit_once(" RND").unwrap();
            assert_eq!(Some(kept), code.strip_prefix("ADDIN "));
            assert!(!mark.is_empty());
        }
        assert_eq!(carry(&mut request, FieldsApp::Libreoffice), 0);
        assert_eq!(carry(&mut request, FieldsApp::Word), 3);
        assert_eq!(codes(&request), from_word);
        assert!(!request.prefs.as_ref().unwrap().contains("ReferenceMark"));
    }
}

#[test]
fn a_word_document_whose_citations_writer_saved_as_text_says_so() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    let from_writer = request
        .prefs
        .as_ref()
        .unwrap()
        .replace(r#"value="Field""#, r#"value="ReferenceMark""#);
    request.fields.clear();
    assert!(!answer(&engine, &request).lost);
    request.prefs = Some(from_writer);
    assert!(answer(&engine, &request).lost);
    let known = request.prefs.clone().unwrap();
    assert_eq!(answer(&engine, &request).prefs, known, "a refresh keeps saying so");
    request.prefs = Some(known.replace("styles/apa", "styles/invented-local-style"));
    assert_ne!(request.prefs.as_ref(), Some(&known));
    assert!(answer(&engine, &request).lost, "whatever its style");
    request.prefs = Some(known);
    request.app = FieldsApp::Libreoffice;
    assert!(!answer(&engine, &request).lost);
}

#[test]
fn damaged_citations_are_repaired_one_at_a_time_and_the_last_one_settles_the_document() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024", "fen2023", "vale2024"]);
    let list = request.fields[3].clone();
    request.fields[0].code.truncate(120);
    stored(&mut request, 1, |item| {
        item.as_object_mut().unwrap().remove("itemData");
    });
    let named = [0, 1].map(|index: usize| request.fields[index].id.clone());
    assert_eq!(
        refused(&engine, &request),
        FieldsRefusal::UnreadableField(named[0].clone())
    );
    // Repairing the second leaves the first, and everything else, alone.
    request.fields[1].set = Some(FieldSet::Citation(vec![cite("fen2023", None)]));
    let one = answer(&engine, &request);
    assert_eq!(one.damaged, named[..1]);
    assert_eq!(one.edits.iter().map(|edit| &edit.id).collect::<Vec<_>>(), [&named[1]]);
    apply(&mut request, &one);
    assert_eq!(request.fields[3], list);
    request.fields[0].set = Some(FieldSet::Citation(vec![cite("fen2023", None)]));
    let last = answer(&engine, &request);
    assert!(last.damaged.is_empty());
    apply(&mut request, &last);
    let texts: Vec<_> = request.fields.iter().map(|field| field.text.as_str()).collect();
    assert_eq!(texts[..3], ["[1]", "[1]", "[2]"]);
    assert!(texts[3].starts_with("[1]") && texts[3].contains("[2]"), "{}", texts[3]);
}

#[test]
fn writer_names_both_damaged_citations_in_reading_order_before_a_missing_style() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024"; 30]);
    request.app = FieldsApp::Libreoffice;
    request.prefs = None;
    request.fields[16].code = "ZOTERO_ITEM CSL_CITATION {} RNDlost".into();
    request.fields[16].text = "Island".into();
    request.fields[16].note = 4;
    request.fields[22].code = "ZOTERO_ITEM CSL_CIT".into();
    request.fields[22].text = "River".into();
    let list = request.fields.pop().unwrap();
    request.fields.insert(2, list);
    for (style, restore) in [("ieee", false), ("missing-island-style", true)] {
        request.fields[0].set = restore.then_some(FieldSet::Restore);
        request.style = Some(style.into());
        let FieldsRefusal::Damaged { field, message } = refused(&engine, &request) else {
            panic!()
        };
        assert_eq!(field, request.fields[17].id);
        for part in [
            "17",
            "footnote 4",
            "Island",
            "23",
            "River",
            "Save As",
            "Add Citation",
            "Update Citations",
        ] {
            assert!(message.contains(part), "{message}");
        }
        assert_eq!(message.contains(".csl"), style != "ieee");
    }
}

#[test]
fn damaged_insert_names_the_field_in_word_and_writer() {
    let (engine, _folder) = open(Some(LIBRARY));
    let independent = ibis_csl::styles("", 500, 0)
        .unwrap()
        .styles
        .into_iter()
        .find(|s| {
            s.format.as_deref() == Some("author-date")
                && ibis_csl::ResolvedOutput::new(&s.id, None).is_ok_and(|r| r.independent_citations())
        })
        .unwrap()
        .id;
    for app in [FieldsApp::Word, FieldsApp::Libreoffice] {
        for style in ["apa", "chicago-notes-bibliography", independent.as_str()] {
            let mut request = numbered(&engine, &["vale2024"]);
            request.app = app;
            request.style = Some(style.into());
            request.prefs = None;
            request.fields.truncate(1);
            request.fields[0].code.truncate(120);
            request.fields[0].text = "(Cedarlanternson, 1902)".into();
            request
                .fields
                .push(field("new", 0, Some(FieldSet::Citation(vec![cite("fen2023", None)]))));
            if style == independent {
                let answer = answer(&engine, &request);
                assert!(answer.warning.unwrap().contains("Cedarlanternson"));
                assert_eq!(answer.edits.len(), 1);
                assert_eq!(answer.edits[0].id, "new");
            } else {
                let FieldsRefusal::Damaged { message, .. } = refused(&engine, &request) else {
                    panic!()
                };
                assert!(message.contains("Cedarlanternson"));
                assert_eq!(message.contains("Swap"), app == FieldsApp::Word);
            }
        }
    }
}

#[test]
fn a_new_citation_is_no_repair_of_a_damaged_one() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024"]);
    request.fields[0].code.truncate(120);
    let damaged = request.fields[0].id.clone();
    for code in ["", "ZOTERO_ITEM CSL_CITATION {}", "ADDIN ZOTERO_ITEM CSL_CITATION {}"] {
        let mut request = request.clone();
        let mut new = field("new", 0, Some(FieldSet::Citation(vec![cite("fen2023", None)])));
        new.code = code.into();
        request.fields.insert(1, new);
        assert!(
            matches!(refused(&engine, &request), FieldsRefusal::Damaged { field, message } if field == damaged && message.contains("[1]"))
        );
    }
}

#[test]
fn a_field_that_never_got_its_citation_stops_nothing() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024", "fen2023"]);
    let whole = answer(&engine, &request);
    let mut left = field("left", 0, None);
    left.code = " ADDIN ZOTERO_ITEM CSL_CITATION {} ".into();
    left.text = "0/0/00 0:00:00 AM".into(); // What Word for Mac puts in it.
    request.fields.insert(1, left);
    assert_eq!(answer(&engine, &request).edits, whole.edits);
    let mut new = field("new", 0, Some(FieldSet::Citation(vec![cite("fen2023", None)])));
    new.code.clone_from(&request.fields[1].code);
    request.fields.insert(2, new);
    let cited = answer(&engine, &request);
    assert!(cited.edits.iter().any(|edit| edit.id == "new"));
    assert!(cited.edits.iter().all(|edit| edit.id != "left"));
}

#[test]
fn a_held_citation_or_bibliography_is_named_and_left() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024", "fen2023"]);
    for index in [0, 2] {
        request.fields[index].held = true;
        request.fields[index].set = Some(FieldSet::Restore);
    }
    // Restore would write over what the person has yet to accept or reject.
    for index in [0, 2] {
        let FieldReview { issues, actions } = request.fields[index].review();
        assert_eq!((issues, actions.len()), (vec!["held"], 0));
    }
    let held = [0, 2].map(|index: usize| (request.fields[index].id.clone(), KeptReason::Held));
    for style in ["modern-language-association", "chicago-notes-bibliography"] {
        request.style = Some(style.into());
        let refreshed = answer(&engine, &request);
        let kept = refreshed.kept.iter().map(|field| (field.id.clone(), field.reason));
        assert_eq!(kept.collect::<Vec<_>>(), held);
        for edit in &refreshed.edits {
            assert_eq!(edit.code_only, edit.id != request.fields[1].id, "{style}");
        }
        assert!(refreshed.move_fields.iter().all(|id| *id == request.fields[1].id));
    }
    // The app gives each its reason, so no second sentence counts them again.
    request.app = FieldsApp::Word;
    request.fields[1].held = true;
    let refreshed = answer(&engine, &request);
    assert_eq!((refreshed.kept.len(), refreshed.warning), (3, None));
}

#[test]
fn malformed_codes_and_ambiguous_preferences_are_refused_before_conversion() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.app = FieldsApp::Libreoffice;
    let original = request.fields[1].code.clone();
    request.fields[1].code = format!("{original} {{}}");
    let refusal = refused(&engine, &request);
    assert!(
        matches!(&refusal, FieldsRefusal::Damaged { field, .. } if field == "c2"),
        "{refusal:?}"
    );
    request.fields[1].code = original.replace(r#""locator":"7""#, r#""locator":["7"]"#);
    assert_eq!(refused(&engine, &request), FieldsRefusal::UnreadableField("c2".into()));
    request.fields[1].code = original;
    let prefs = request.prefs.take().unwrap();
    request.prefs = Some(prefs.replace("<style ", "<style id='bogus'/><style "));
    assert_eq!(refused(&engine, &request), FieldsRefusal::UnreadablePrefs);
    request.prefs = Some(
        prefs
            .replace("<style ", "<!-- <style id='bogus'/> --><style\n")
            .replace('"', "'"),
    );
    request.style = Some("chicago-notes-bibliography".into());
    let result = answer(&engine, &request);
    assert!(result.prefs.contains("/chicago-notes-bibliography"));
    assert!(result.prefs.contains("ReferenceMark"));
}

#[test]
fn word_manual_text_survives_revision_until_explicit_restore() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.fields.truncate(1);
    request.fields[0].text = "As Quill observed".into();
    assert_eq!(request.fields[0].review().actions, [FieldSet::Keep, FieldSet::Restore]);
    for set in [
        json!({"correct":{"cites":[{"kept":{"index":0,"was":{},"now":{"locator":{"term":"page","value":"32"}}}}]}}),
        json!("keep"),
        json!("restore"),
    ] {
        request.fields[0].set = Some(serde_json::from_value(set.clone()).unwrap());
        if set.get("correct").is_some() {
            assert_eq!(refused(&engine, &request), FieldsRefusal::KeptEdited("c1".into()));
            continue;
        }
        let result = answer(&engine, &request);
        let [edit] = result.edits.as_slice() else {
            panic!("missing edit for {set}")
        };
        assert_eq!(edit.code_only, set != "restore", "{set}");
        apply(&mut request, &result);
        let field = &request.fields[0];
        let code = code_json(&field.code);
        assert_ne!(code["citationItems"][0]["locator"], "32");
        if set == "restore" {
            assert!(field.review().actions.is_empty());
            assert_eq!(field.text, "(Quill, 2019)");
            assert!(code["properties"].get("dontUpdate").is_none());
        } else {
            assert_eq!(field.text, "As Quill observed");
            if set == "keep" {
                assert_eq!(field.review().actions, [FieldSet::Restore]);
                assert_eq!(code["properties"]["dontUpdate"], true);
            }
        }
        assert!(answer(&engine, &request).edits.is_empty());
    }
}

#[test]
fn a_manual_result_with_missing_data_has_no_destructive_action() {
    let mut field = word_fixture("apa").fields.remove(0);
    field.text = "An author's own wording".into();
    let mut code = code_json(&field.code);
    code["citationItems"][0].as_object_mut().unwrap().remove("itemData");
    field.code = format!("ADDIN {CITATION}{code}");
    assert_eq!(
        serde_json::to_value(field.review()).unwrap(),
        json!({"issues":["manual","missing"],"actions":[]})
    );
}

/// Cite each of `cites` in the document, as the client would, and refresh it.
fn write(engine: &Engine, request: &mut FieldsRequest, cites: Vec<FieldCite>) {
    for cite in cites {
        let id = request.fields.len().to_string();
        let new = field(&id, 0, Some(FieldSet::Citation(vec![cite])));
        request.fields.insert(request.fields.len() - 1, new);
    }
    let answer = answer(engine, request);
    apply(request, &answer);
}

#[test]
fn a_work_cited_from_two_places_is_listed_once() {
    let article = "@article{reed, author = {Reed, Robin}, title = {Signals from invented shores}, journal = {Imaginary Shores}, year = {2025}, doi = {10.5555/invented-shores}, abstract = {Exported}}\n";
    let library = format!("{LIBRARY}{article}");
    let numbers = |request: &FieldsRequest| {
        request
            .fields
            .iter()
            .map(|field| field.text.clone())
            .collect::<Vec<_>>()
    };
    // One .bib on two computers, whose folders have different names.
    let (laptop, _laptop) = open(Some(&library));
    let (desktop, folder) = open(Some(&library));
    let mut request = FieldsRequest {
        app: FieldsApp::Word,
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        prefs: None,
        style: Some("ieee".into()),
        places: None,
        fields: vec![field("bib", 0, Some(FieldSet::Bibliography))],
    };
    write(&laptop, &mut request, vec![cite("vale2024", None), cite("reed", None)]);
    write(&desktop, &mut request, vec![cite("vale2024", Some("9"))]);
    let list = "[1]\tA. Vale, Lanterns of the North. Imaginary Press, 2024.\r[2]\tR. Reed, “Signals from invented shores,” Imaginary Shores, 2025, doi: 10.5555/invented-shores.";
    assert_eq!(numbers(&request), ["[1]", "[2]", "[1, p. 9]", list]);

    // The key renamed, and an article's details completed since it was cited.
    let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
    let later = library
        .replace("vale2024", "lanterns")
        .replace("abstract = {Exported}", "volume = {3}");
    std::fs::write(&path, later).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    write(&engine, &mut request, vec![cite("lanterns", None), cite("reed", None)]);
    let list = list.replace("Shores, 2025", "Shores, vol. 3, 2025");
    assert_eq!(numbers(&request), ["[1]", "[2]", "[1, p. 9]", "[1]", "[2]", &list]);
    // Every citation carries the corrected details under the name it had.
    let first = code_json(&request.fields[1].code)["citationItems"][0].clone();
    let last = code_json(&request.fields[4].code)["citationItems"][0].clone();
    assert_eq!(first["itemData"]["volume"], last["itemData"]["volume"]);
    assert_eq!(first["itemData"]["id"], first["uris"][0]);
    let (bare, _bare) = open(None);
    assert_eq!(answer(&bare, &request).edits, []);

    // Words the person gave an entry stay with it, whichever citation comes first.
    let uri = code_json(&request.fields[2].code)["citationItems"][0]["uris"][0].clone();
    let uri = uri.as_str().unwrap().to_owned();
    let mut moved = request.clone();
    moved.fields.swap(0, 2);
    let words = BTreeMap::from([(uri, Some("Vale, in my words.".to_owned()))]);
    moved.fields.last_mut().unwrap().set = Some(FieldSet::EditBibliography(words));
    write(&engine, &mut moved, vec![]);
    moved.fields.swap(0, 2);
    write(&engine, &mut moved, vec![]);
    assert!(numbers(&moved).last().unwrap().starts_with("[1]\tVale, in my words."));
}

#[test]
fn a_work_zotero_cited_is_not_listed_again_and_doubtful_ones_stay_apart() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        app: FieldsApp::Word,
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        prefs: None,
        style: Some("ieee".into()),
        places: None,
        fields: vec![field("bib", 0, Some(FieldSet::Bibliography))],
    };
    write(
        &engine,
        &mut request,
        vec![cite("vale2024", None), cite("vale2024", None), cite("vale2024", None)],
    );
    let ours = code_json(&request.fields[0].code)["citationItems"][0]["uris"][0].clone();
    let mut change = |index: usize, uris: Value, title: &str| {
        let mut json = code_json(&request.fields[index].code);
        json["citationItems"][0]["uris"] = uris;
        json["citationItems"][0]["itemData"]["title"] = json!(title);
        json["citationItems"][0]["itemData"]["language"] = json!("en");
        request.fields[index].code = citation_code(FieldsApp::Word, json.as_object().unwrap(), "").unwrap();
    };
    let zotero = "http://zotero.org/users/12345/items/ABCD1234";
    change(1, json!([zotero]), "Lanterns of the North");
    // Zotero keeps the old name of an item it merged.
    change(
        2,
        json!(["http://zotero.org/users/12345/items/MERGED12", ours]),
        "Lanterns",
    );
    let shown = |request: &FieldsRequest| {
        let (bare, _bare) = open(None);
        let mut request = request.clone();
        let answer = answer(&bare, &request);
        apply(&mut request, &answer);
        request
            .fields
            .iter()
            .take(3)
            .map(|field| field.text.clone())
            .collect::<Vec<_>>()
    };
    request.adopt_zotero = true;
    assert_eq!(shown(&request), ["[1]", "[1]", "[1]"]);
    // Another title under another name may be another work.
    let mut json = code_json(&request.fields[1].code);
    json["citationItems"][0]["itemData"]["title"] = json!("Lanterns of the South");
    request.fields[1].code = citation_code(FieldsApp::Word, json.as_object().unwrap(), "").unwrap();
    assert_eq!(shown(&request), ["[1]", "[2]", "[1]"]);
}

#[test]
fn a_page_the_new_style_does_not_print_stops_no_restyle_and_comes_back() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = FieldsRequest {
        app: FieldsApp::Word,
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        prefs: None,
        style: Some("apa".into()),
        places: None,
        fields: vec![field("bib", 0, Some(FieldSet::Bibliography))],
    };
    write(
        &engine,
        &mut request,
        vec![cite("vale2024", Some("7")), cite("fen2023", None)],
    );
    let before = request.clone();
    request.style = Some("nature".into());
    let restyled = answer(&engine, &request);
    assert_eq!(restyled.unprinted, [request.fields[0].id.clone()]);
    assert!(
        restyled
            .style_back
            .as_ref()
            .unwrap()
            .contains("doesn’t print the pages")
    );
    apply(&mut request, &restyled);
    assert_eq!(request.fields[0].text, "1");
    // A page asked for now would be lost in silence, so it is refused.
    let mut asked = request.clone();
    asked.fields.insert(
        0,
        field("new", 0, Some(FieldSet::Citation(vec![cite("vale2024", Some("9"))]))),
    );
    assert_eq!(refused(&engine, &asked), FieldsRefusal::LocatorNotPrinted("new".into()));
    write(&engine, &mut request, vec![cite("vale2024", None)]);
    request.fields.remove(2);
    request.style = Some("apa".into());
    write(&engine, &mut request, vec![]);
    assert_eq!(request.fields[0].text, before.fields[0].text);
}

#[test]
fn a_thesis_of_1200_citations_is_written() {
    let library: String = (0..100)
        .map(|at| {
            format!("@book{{key{at}, author = {{Vale{at}, Avery}}, title = {{Lanterns {at}}}, year = {{2024}}}}\n")
        })
        .collect();
    let (engine, _folder) = open(Some(&library));
    let mut request = FieldsRequest {
        app: FieldsApp::Word,
        adopt_zotero: false,
        default_style: false,
        locale: None,
        current_library: false,
        prefs: None,
        style: Some("ieee".into()),
        places: None,
        fields: (0..1_200)
            .map(|at| {
                let cited = cite(&format!("key{}", at % 100), None);
                field(&at.to_string(), 0, Some(FieldSet::Citation(vec![cited])))
            })
            .collect(),
    };
    let first = answer(&engine, &request);
    apply(&mut request, &first);
    assert_eq!(request.fields[1_199].text, "[100]");
}

/// A paper with `cites` from `library` and a numbered list, refreshed.
fn numbered(engine: &Engine, cites: &[&str]) -> FieldsRequest {
    let mut request = FieldsRequest {
        default_style: false,
        locale: None,
        app: FieldsApp::Word,
        adopt_zotero: true,
        current_library: false,
        prefs: None,
        style: Some("ieee".into()),
        places: None,
        fields: vec![field("bib", 0, Some(FieldSet::Bibliography))],
    };
    write(engine, &mut request, cites.iter().map(|key| cite(key, None)).collect());
    request
}

/// Store other details, or other addresses, in the citation at `index`.
fn stored(request: &mut FieldsRequest, index: usize, change: impl FnOnce(&mut Value)) {
    let mut json = code_json(&request.fields[index].code);
    change(&mut json["citationItems"][0]);
    request.fields[index].code = citation_code(FieldsApp::Word, json.as_object().unwrap(), "").unwrap();
}

fn texts(request: &FieldsRequest) -> Vec<&str> {
    request.fields.iter().map(|field| field.text.as_str()).collect()
}

#[test]
fn another_edition_never_replaces_the_one_a_document_cites() {
    let book = "@book{shore, author = {Reed, Robin}, title = {Signals from invented shores}, publisher = {Imaginary Press}, edition = {2}, year = {2024}, doi = {10.5555/invented-shores}}\n";
    let (engine, _folder) = open(Some(book));
    let mut request = numbered(&engine, &["shore"]);
    stored(&mut request, 0, |item| {
        item["uris"] = json!(["http://zotero.org/users/12345/items/FIRST123"]);
        item["itemData"]["issued"] = json!({"date-parts": [[2012]]});
        item["itemData"]["edition"] = json!("1");
    });
    write(&engine, &mut request, vec![cite("shore", None)]);
    assert_eq!(texts(&request)[..2], ["[1]", "[2]"]);
    let first = &code_json(&request.fields[0].code)["citationItems"][0]["itemData"];
    assert_eq!(first["issued"]["date-parts"], json!([[2012]]));
    let list = texts(&request)[2];
    assert!(list.contains("2012") && list.contains("2024"), "{list}");
}

#[test]
fn works_with_too_few_details_to_tell_apart_are_both_listed() {
    let library = "@article{one, title = {Editorial}, year = {2024}}\n@article{two, title = {Editorial}, year = {2024}}\n@article{three, title = {Editorial}, journal = {Imaginary Shores}, year = {2024}}\n@article{four, title = {Editorial}, journal = {Imaginary Shores}, year = {2024}}\n";
    let (engine, _folder) = open(Some(library));
    let request = numbered(&engine, &["one", "two", "three", "four"]);
    assert_eq!(texts(&request)[..4], ["[1]", "[2]", "[3]", "[4]"]);
}

#[test]
fn two_entries_worded_by_hand_are_both_kept() {
    let article = "@article{reed, author = {Reed, Robin}, title = {Signals from invented shores}, year = {2025}, doi = {10.5555/invented-shores}}\n";
    let (engine, _folder) = open(Some(article));
    let mut request = numbered(&engine, &["reed", "reed"]);
    // As an older Ibis left it: one work under two addresses, each entry in the person's words.
    let zotero = "http://zotero.org/users/12345/items/REED1234";
    stored(&mut request, 1, |item| item["uris"] = json!([zotero]));
    let ours = code_json(&request.fields[0].code)["citationItems"][0]["uris"][0].clone();
    let mut bibliography = code_json(&request.fields[2].code);
    bibliography["ibisEntries"] = json!({ours.as_str().unwrap(): "Reed, my words.", zotero: "Reed, other words."});
    request.fields[2].code = bibliography_code(FieldsApp::Word, &bibliography, "").unwrap();
    write(&engine, &mut request, vec![]);
    let list = texts(&request)[2];
    assert!(
        list.contains("Reed, my words.") && list.contains("Reed, other words."),
        "{list}"
    );
}

#[test]
fn a_key_that_names_different_papers_in_two_libraries_is_asked_about() {
    let article = |title: &str| {
        format!(
            "@article{{reed, author = {{Reed, Robin}}, title = {{{title}}}, year = {{2025}}, doi = {{10.5555/shores}}}}\n"
        )
    };
    for (other, one_paper) in [("Signals from invented shores", true), ("Rivers release carbon", false)] {
        let (engine, folder) = open(Some(&article("Signals from invented shores")));
        let second = ibis_sources::real_path(folder.path()).unwrap().join("second.bib");
        std::fs::write(&second, article(other)).unwrap();
        engine.open_file(&second, &Cancellation::default()).unwrap();
        let request = FieldsRequest {
            app: FieldsApp::Word,
            adopt_zotero: false,
            default_style: false,
            locale: None,
            current_library: false,
            prefs: None,
            style: Some("ieee".into()),
            places: None,
            fields: vec![field("one", 0, Some(FieldSet::Citation(vec![cite("reed", None)])))],
        };
        if one_paper {
            assert_eq!(answer(&engine, &request).edits.len(), 1);
        } else {
            let refusal = refused(&engine, &request);
            assert!(matches!(&refusal, FieldsRefusal::Reference { .. }), "{refusal:?}");
        }
    }
}

#[test]
fn a_record_with_a_gap_never_ties_two_works_together_in_any_order() {
    let entry = |key: &str, volume: &str| {
        format!(
            "@article{{{key}, author = {{Reed, Robin}}, title = {{Signals from invented shores}}, year = {{2025}}, doi = {{10.5555/shores}}{volume}}}\n"
        )
    };
    let library = [
        entry("one", ", volume = {1}"),
        entry("again", ", volume = {1}"),
        entry("gap", ""),
        entry("three", ", volume = {3}"),
    ];
    let (engine, _folder) = open(Some(&library.concat()));
    // Whichever comes first, the gap fits two works and so none of them.
    for cites in [
        ["one", "gap", "three", "again"],
        ["gap", "again", "three", "one"],
        ["three", "gap", "one", "again"],
        ["again", "one", "three", "gap"],
    ] {
        let request = numbered(&engine, &cites);
        let texts = texts(&request);
        let number = |key: &str| texts[cites.iter().position(|cite| *cite == key).unwrap()];
        assert_eq!(number("one"), number("again"), "{texts:?}");
        assert_eq!(
            texts[4].lines().flat_map(|line| line.split('\r')).count(),
            3,
            "{texts:?}"
        );
        for (field, key) in request.fields.iter().zip(cites) {
            let volume = &code_json(&field.code)["citationItems"][0]["itemData"]["volume"];
            let expected = match key {
                "gap" => Value::Null,
                "three" => json!("3"),
                _ => json!("1"),
            };
            assert_eq!(*volume, expected, "{key} in {cites:?}");
        }
    }
    // Where nothing speaks against it, a gap is no reason to list a paper twice.
    let request = numbered(&engine, &["gap", "one", "again"]);
    assert_eq!(texts(&request)[..3], ["[1]", "[1]", "[1]"]);
}

#[test]
fn a_poorer_copy_takes_nothing_from_a_fuller_one() {
    let entry = |key: &str, more: &str| {
        format!(
            "@article{{{key}, author = {{Reed, Robin}}, title = {{Signals from invented shores}}, year = {{2025}}, doi = {{10.5555/shores}}{more}}}\n"
        )
    };
    let library = [
        entry("one", ", volume = {1}"),
        entry("gap", ""),
        entry("three", ", volume = {3}"),
    ];
    let (engine, _folder) = open(Some(&library.concat()));
    // Each is cited by a request of its own, as a person does.
    for cites in [
        ["one", "gap", "three"],
        ["three", "gap", "one"],
        ["gap", "one", "three"],
    ] {
        let mut request = numbered(&engine, &cites[..1]);
        for (index, key) in cites.iter().enumerate().skip(1) {
            let last = request.fields.len() - 1;
            request.fields.insert(
                last,
                field(
                    &format!("new{index}"),
                    0,
                    Some(FieldSet::Citation(vec![cite(key, None)])),
                ),
            );
            let next = answer(&engine, &request);
            apply(&mut request, &next);
            for field in &mut request.fields {
                field.set = None;
            }
            if index == 1 {
                let texts = texts(&request);
                assert_eq!(texts[0], texts[1], "{cites:?}");
                let volume = if cites[..2].contains(&"three") { "3" } else { "1" };
                assert!(texts[2].contains(&format!("vol. {volume}")), "{cites:?}: {texts:?}");
            }
        }
        let texts = texts(&request);
        let number = |key: &str| texts[cites.iter().position(|cite| *cite == key).unwrap()];
        assert_ne!(number("one"), number("three"), "{texts:?}");
        assert!(texts[3].contains("vol. 1") && texts[3].contains("vol. 3"), "{texts:?}");
    }
}

#[test]
fn an_address_that_two_works_go_by_is_no_answer() {
    let (engine, _folder) = open(Some(
        "@book{one, author = {Reed, Robin}, title = {Signals}, year = {2025}}\n\
         @book{two, author = {Fen, Ada}, title = {Clouds over Hills}, year = {2023}}\n",
    ));
    for (cites, known) in [(["one", "two"], false), (["one", "one"], true)] {
        let mut request = numbered(&engine, &cites);
        for field in request.fields.iter_mut().take(2) {
            let mut code = code_json(&field.code);
            code["citationItems"][0]["uris"]
                .as_array_mut()
                .unwrap()
                .push(json!("http://zotero.org/users/1/items/SHARED"));
            field.code = format!("ZOTERO_ITEM CSL_CITATION {code}");
        }
        let mut third = code_json(&request.fields[0].code);
        third["citationID"] = json!("third");
        third["citationItems"][0]["uris"] = json!(["http://zotero.org/users/1/items/SHARED"]);
        third["citationItems"][0].as_object_mut().unwrap().remove("itemData");
        // Also when it comes before those that name it.
        let mut bare = request.fields[0].clone();
        bare.id = "bare".into();
        bare.code = format!("ZOTERO_ITEM CSL_CITATION {third}");
        request.fields.insert(0, bare);
        if known {
            assert!(!answer(&engine, &request).edits.is_empty());
        } else {
            assert_eq!(
                refused(&engine, &request),
                FieldsRefusal::UnreadableField("bare".into())
            );
        }
    }
}

/// A paragraph pasted from another document brings its records with it, also
/// under a key that names another paper here.
#[test]
fn a_pasted_citation_keeps_the_work_it_named_in_the_other_document() {
    let (here, _one) = open(Some(
        "@book{vale2024,title={Quiet orchards},author={Fen, Bo},year={2024}}\n",
    ));
    let (there, _two) = open(Some(
        "@book{vale2024,title={Harbour lanterns},author={Vale, Ada},year={2024}}\n",
    ));
    let mut request = numbered(&here, &["vale2024"]);
    let mut pasted = numbered(&there, &["vale2024"]).fields[0].clone();
    pasted.id = "pasted".into();
    request.fields.insert(1, pasted);
    for library in [false, true] {
        request.current_library = library;
        request.style = Some("apa".into());
        let answered = answer(&here, &request);
        apply(&mut request, &answered);
        assert!(request.fields[0].text.contains("Fen"), "{}", request.fields[0].text);
        assert!(request.fields[1].text.contains("Vale"), "{}", request.fields[1].text);
        let list = &request.fields[2].text;
        assert!(
            list.contains("Quiet orchards") && list.contains("Harbour lanterns"),
            "{list}"
        );
    }
}

#[test]
fn a_document_has_one_bibliography() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024"]);
    let mut second = request.fields[1].clone();
    second.id = "second".into();
    second.code = String::new();
    second.text = String::new();
    second.set = Some(FieldSet::Bibliography);
    request.fields.push(second);
    assert_eq!(refused(&engine, &request), FieldsRefusal::SecondBibliography);
    // A document that has two already is still refreshed.
    let first = request.fields[1].clone();
    request.fields[2] = Field {
        id: "second".into(),
        ..first
    };
    answer(&engine, &request);
}

#[test]
fn a_citation_that_can_not_have_a_note_stays_where_it_is() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024", "vale2024"]);
    request.fields[1].fixed = true;
    request.style = Some("chicago-notes-bibliography".into());
    let restyled = answer(&engine, &request);
    assert_eq!(restyled.move_fields, [request.fields[0].id.clone()]);
    assert!(restyled.edits.iter().any(|edit| edit.id == request.fields[1].id));
}

/// A new citation of a work that got an old key says nothing about the old citation.
#[test]
fn citing_the_work_that_got_a_key_leaves_the_earlier_citation_alone() {
    let (_, folder) = open(None);
    let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
    let library = |fields: &str| {
        std::fs::write(&path, format!("@book{{tern2021,{fields}}}\n")).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        engine
    };
    let mut request: FieldsRequest = serde_json::from_value(json!({
        "app":"word","style":"apa","fields":[
            {"id":"a","set":{"citation":[cite("tern2021",Some("17"))]}},
            {"id":"bib","set":"bibliography"}
        ]
    }))
    .unwrap();
    let tides = library("title={Tides of the North},author={Tern, Kai},year={2021},doi={10.5555/tides}");
    let first = answer(&tides, &request);
    apply(&mut request, &first);
    let before = request.fields[0].code.clone();

    // Another program gives the key to another paper, which is then cited too.
    let reeds = library("title={A Field Guide to Reeds},author={Sedge, Ana},year={1998},doi={10.5555/reeds}");
    request
        .fields
        .insert(1, field("b", 0, Some(FieldSet::Citation(vec![cite("tern2021", None)]))));
    assert_eq!(refused(&reeds, &request), FieldsRefusal::AnotherWork("a".into()));
    // The picker's own delivery carries its records and looks nothing up.
    let mut carried = request.clone();
    let snapshot = reeds.snapshot().unwrap();
    let (identity, data) = field_record(snapshot.objects()[0].object.as_record().unwrap()).unwrap();
    let reference = |in_zotero| ibis_core::contract::picker::PickerWordReference {
        identity: identity.clone(),
        item_data: serde_json::to_string(&data).unwrap(),
        locator: None,
        prefix: String::new(),
        suffix: String::new(),
        suppress_author: false,
        in_zotero,
    };
    carried.fields[1].set = Some(FieldSet::ResolvedCitation(vec![reference(false)]));
    assert_eq!(refused(&reeds, &carried), FieldsRefusal::AnotherWork("a".into()));
    // Zotero never gives an item's address to another: this is the same one, rewritten.
    carried.fields[1].set = Some(FieldSet::ResolvedCitation(vec![reference(true)]));
    answer(&reeds, &carried);

    // Under a key of its own it is cited beside the other.
    std::fs::write(
        &path,
        "@book{sedge1998,title={A Field Guide to Reeds},author={Sedge, Ana},year={1998},doi={10.5555/reeds}}\n",
    )
    .unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    request.fields[1].set = Some(FieldSet::Citation(vec![cite("sedge1998", None)]));
    let answered = answer(&engine, &request);
    apply(&mut request, &answered);
    let item = |index: usize| code_json(&request.fields[index].code)["citationItems"][0].clone();
    assert_eq!(item(0), code_json(&before)["citationItems"][0]);
    assert_eq!(item(1)["itemData"]["title"], "A Field Guide to Reeds");
}

#[test]
fn words_in_the_middle_have_no_one_press_correction() {
    let (engine, _folder) = open(Some(LIBRARY));
    let mut request = numbered(&engine, &["vale2024", "fen2023"]);
    request.fields[0].set = Some(on_page("17"));
    let result = answer(&engine, &request);
    apply(&mut request, &result);
    request.fields.swap(0, 1);
    let field = &mut request.fields[1];
    field.text = field.text.replacen("1,", "1 (see also),", 1);
    let original = field.text.clone();
    assert!(original.contains("see also"));
    let result = answer(&engine, &request);
    assert!(result.stale.is_some());
    assert!(result.kept[0].correction.is_none());
    apply(&mut request, &result);
    assert_eq!(request.fields[1].text, original);
}

#[test]
fn an_exact_addition_can_become_an_affix_in_one_correction() {
    let (engine, _folder) = open(Some(LIBRARY));
    for (shown, key) in [("[1 (see also)]", "suffix"), ("[see also 1]", "prefix")] {
        let mut request = numbered(&engine, &["vale2024", "fen2023"]);
        request.fields.swap(0, 1);
        request.fields[1].text = shown.into();
        let stale = answer(&engine, &request);
        assert!(stale.stale.is_some());
        request.fields[1].set = Some(stale.kept[0].correction.clone().unwrap());
        let updated = answer(&engine, &request);
        apply(&mut request, &updated);
        let field = &request.fields[1];
        assert!(
            field.text.contains('2') && field.text.contains("see also"),
            "{}",
            field.text
        );
        assert_eq!(
            code_json(&field.code)["citationItems"][0][key].as_str().unwrap().trim(),
            if key == "prefix" { "see also" } else { "(see also)" }
        );
        assert!(answer(&engine, &request).kept.is_empty());
    }
    let mut request = numbered(&engine, &["vale2024"]);
    let mut data = code_json(&request.fields[0].code);
    data["properties"]["plainCitation"] = json!("[2, p. 17]");
    data["citationItems"][0]["locator"] = json!("17");
    request.fields[0].code = citation_code(FieldsApp::Word, data.as_object().unwrap(), "").unwrap();
    request.fields[0].text = "[2, p. 17 (see also)]".into();
    assert_eq!(affix_correction(&request.fields[0]).unwrap().1, " (see also)");
    let mut request = numbered(&engine, &["vale2024"]);
    for shown in [
        "[1 and 1]",
        "[see 1 also]",
        "by hand",
        "[3]",
        "[12]",
        "[1, 2]",
        "[1–5]",
        "[1, ٢]",
        "[1, …]",
        "[1, 2031]",
        "[1; Lee, 2031]",
        "[1a]",
    ] {
        request.fields[0].text = shown.into();
        assert!(affix_correction(&request.fields[0]).is_none());
    }
    let mut date = request.fields[0].clone();
    let mut data = code_json(&date.code);
    data["properties"]["plainCitation"] = json!("(Vale, 2024)");
    date.code = citation_code(FieldsApp::Word, data.as_object().unwrap(), "").unwrap();
    for addition in [", 2031", "; Lee, 2031", "a"] {
        date.text = format!("(Vale, 2024{addition})");
        assert!(affix_correction(&date).is_none());
    }
    stored(&mut request, 0, |item| item["suffix"] = json!("already"));
    request.fields[0].text = "[1 also]".into();
    assert!(affix_correction(&request.fields[0]).is_none());
}

#[test]
fn going_back_names_only_an_existing_different_style() {
    let (engine, _folder) = open(None);
    let mut request = word_fixture("apa");
    request.style = Some("apa".into());
    assert!(answer(&engine, &request).style_back.is_none());
    request.style = Some("ieee".into());
    assert!(
        answer(&engine, &request)
            .style_back
            .unwrap()
            .contains(ibis_csl::style_title("apa").unwrap())
    );
    request.prefs = None;
    request.fields.clear();
    assert!(answer(&engine, &request).style_back.is_none());
}

#[test]
fn writer_insertions_match_a_fresh_document_after_each_change() {
    let library = format!(
        "{LIBRARY}
@book{{vale2, author = {{Vale, Avery}}, title = {{Amber}}, year = {{2024}}}}
@book{{vale3, author = {{Vale, Robin}}, title = {{Harbours}}, year = {{2024}}}}"
    );
    for style in ["apa", "ieee", "chicago-notes-bibliography"] {
        let (engine, _folder) = open(Some(&library));
        let mut request = word_fixture("apa");
        request.app = FieldsApp::Libreoffice;
        request.style = Some(style.into());
        request.prefs = None;
        request.fields = vec![field("list", 0, Some(FieldSet::Bibliography))];
        for (i, key) in ["vale2024", "vale2024", "fen2023", "vale2", "vale3", "vale2024"]
            .iter()
            .enumerate()
        {
            let at = if i == 2 { 0 } else { i };
            request.fields.insert(
                at,
                field(&i.to_string(), 0, Some(FieldSet::Citation(vec![cite(key, None)]))),
            );
            if style.starts_with("chicago") {
                for (index, each) in request.fields[..=i].iter_mut().enumerate() {
                    each.note = index as u32 + 1;
                }
            }
            let changed = answer(&engine, &request);
            if i == 1 {
                assert!(changed.edits.iter().all(|edit| edit.id != "0"));
            }
            apply(&mut request, &changed);
            let (fresh, _dir) = open(None);
            let mut rebuilt = request.clone();
            for each in &mut rebuilt.fields {
                each.set = Some(FieldSet::Restore);
            }
            let full = answer(&fresh, &rebuilt);
            assert_eq!(full.edits.len(), rebuilt.fields.len());
            apply(&mut rebuilt, &full);
            assert_eq!(request.fields, rebuilt.fields, "{style} {i}");
        }
    }
}

/// Works that share a key but for its capitals, a title, a year or their
/// authors. Each journal or publisher
/// is there once, so it tells which work a text means.
const ALIKE: &str = "\
@article{moor2020,title={Harbour Lamps},author={Moor, Ada},year={2020},journal={Alpha Notes}}
@article{moor2020b,title={Tidal Bells},author={Moor, Ada},year={2020},journal={Bravo Notes}}
@article{Moor2020,title={Harbour Lamps},author={Moor, Ada},year={2020},journal={Charlie Notes}}
@article{moor2021,title={Harbour Lamps},author={Moor, Ada},year={2021},journal={Delta Notes}}
@article{fen2011,title={Harbour Lamps},author={Fen, Bo},year={2011},journal={Echo Notes}}
@article{umoor2020,title={Salt Roads},author={Moor, Ulla},year={2020},journal={Foxtrot Notes}}
@article{team2020,title={Grey Wells},author={Moor, Ada and Ash, Di and Birch, Cy and Dale, Jo},year={2020},journal={Golf Notes}}
@article{crew2020,title={Red Wells},author={Moor, Ada and Ash, Di and Cedar, Lu and Dale, Jo},year={2020},journal={Hotel Notes}}
@book{plain,title={Harbour Lamps},year={2020},publisher={India Press}}
@book{plain2,title={Harbour Lamps},year={2020},publisher={Juliett Press}}
";

/// What tells a citation's work in its text from others by the same people:
/// its number, or its year with the letter.
fn mark(shown: &str) -> &str {
    let last = shown.rsplit([' ', ',']).next().unwrap();
    last.trim_matches(['(', ')', '[', ']'])
}

/// Each citation stands for its own work in the text, the list and what the
/// document keeps, also after the works beside it are taken out.
#[test]
fn works_that_look_alike_are_never_taken_for_each_other() {
    let (engine, _folder) = open(Some(ALIKE));
    let works: Vec<(&str, &str)> = ALIKE
        .lines()
        .map(|line| {
            let key = &line[line.find('{').unwrap() + 1..line.find(',').unwrap()];
            let place = line.rsplit('{').next().unwrap().trim_end_matches('}');
            (key, place)
        })
        .collect();
    // From the last work to the first and back, so no order helps.
    let order: Vec<_> = works.iter().rev().chain(&works).copied().collect();
    for (style, notes) in [
        ("apa", false),
        ("chicago-author-date", false),
        ("harvard-cite-them-right", false),
        ("ieee", false),
        ("vancouver", false),
        ("chicago-notes-bibliography", true),
        ("oscola", true),
    ] {
        let cited = |at: usize| Some(FieldSet::Citation(vec![cite(order[at].0, None)]));
        let note = |at: usize| if notes { u32::try_from(at).unwrap() + 1 } else { 0 };
        let mut fields: Vec<_> = (0..order.len())
            .map(|at| field(&at.to_string(), note(at), cited(at)))
            .collect();
        fields.push(field("list", 0, Some(FieldSet::Bibliography)));
        let mut request = FieldsRequest {
            adopt_zotero: false,
            default_style: false,
            locale: None,
            current_library: false,
            app: FieldsApp::Word,
            prefs: None,
            style: Some(style.into()),
            places: None,
            fields,
        };
        let first = answer(&engine, &request);
        apply(&mut request, &first);
        let check = |request: &FieldsRequest| {
            let (list, citations) = request.fields.split_last().unwrap();
            let entries: Vec<&str> = list.text.split('\r').filter(|entry| !entry.is_empty()).collect();
            let mut shown = BTreeMap::new();
            for one in citations {
                let (key, place) = order[one.id.parse::<usize>().unwrap()];
                let kept = code_json(&one.code)["citationItems"][0]["itemData"].to_string();
                assert!(kept.contains(place), "{style} {key}: {kept}");
                let entry: Vec<_> = entries.iter().filter(|entry| entry.contains(place)).collect();
                let [entry] = entry[..] else {
                    panic!("{style} {key}: {entries:?}")
                };
                if notes {
                    // A first note names the work in full; a later one may point to it.
                    let known = shown.insert(key, one.text.clone()).is_some();
                    assert!(known || one.text.contains(place), "{style} {key}: {}", one.text);
                    continue;
                }
                assert!(entry.contains(mark(&one.text)), "{style} {key}: {} {entry}", one.text);
                if let Some(other) = shown.insert(one.text.as_str(), key.to_owned()) {
                    assert_eq!(other, key, "{style}: both are {}", one.text);
                }
            }
            assert_eq!(entries.len(), shown.len(), "{style}: {entries:?}");
        };
        check(&request);
        for gone in ["moor2020", "plain", "team2020"] {
            request
                .fields
                .retain(|field| field.id.parse::<usize>().is_ok_and(|at| order[at].0 != gone) || field.id == "list");
            let next = answer(&engine, &request);
            apply(&mut request, &next);
            check(&request);
        }
        let texts: Vec<_> = request.fields.iter().map(|field| field.text.as_str()).collect();
        if style == "apa" {
            assert!(
                texts.contains(&"(A. Moor, 2020a)") && texts.contains(&"(A. Moor, 2020b)"),
                "{texts:?}"
            );
            assert!(texts.contains(&"(Harbour Lamps, 2020)"), "{texts:?}");
        }
    }
}
