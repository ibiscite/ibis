use crate::home::{
    Target, Words,
    tests::{Fixture, LIBRARY},
};
use crate::{
    Cancellation,
    request::BibRequest,
    write::{WriteProblem, bibtools::BibResult},
};
use ibis_core::contract::{Language, home::*};
use std::fs;

fn offered(fixture: &mut Fixture) -> HomeWork {
    fixture
        .overview()
        .actions
        .into_iter()
        .find_map(|action| match action.target {
            HomeTarget::LibraryReport { offer } => Some(HomeWork::Offered { offer }),
            _ => None,
        })
        .unwrap()
}

fn run_check(fixture: &mut Fixture) -> HomeReport {
    let work = offered(fixture);
    fixture.report(work)
}

#[test]
fn a_changed_saved_library_never_sends_the_replacement_to_a_provider() {
    let server = crate::online::tests::Server::new();
    let mut fixture = Fixture::with_server(&server);
    let work = offered(&mut fixture);
    let other = fixture.path("other.bib");
    fs::write(&other, "@book{k,title={Other Lamp},doi={10.5555/lamp}}").unwrap();
    let saved =
        serde_json::json!({"online_actions":true,"library":crate::settings::LibrarySetting::Bibtex(other.into())});
    fs::write(&fixture.settings, saved.to_string()).unwrap();
    assert!(fixture.run_from(None, work).result.is_none());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn replacing_the_contents_at_the_same_name_does_not_send_new_dois() {
    let server = crate::online::tests::Server::new();
    let mut fixture = Fixture::with_server(&server);
    fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
    let work = offered(&mut fixture);
    fs::write(&fixture.library, "@book{k,title={Other Lamp},doi={10.5555/lamp}}").unwrap();
    assert!(fixture.run(work).result.is_none());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn a_link_that_now_points_elsewhere_sends_nothing() {
    use std::os::unix::fs::symlink;
    let server = crate::online::tests::Server::new();
    let mut fixture = Fixture::with_server(&server);
    fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
    let link = fixture.path("link.bib");
    symlink(&fixture.library, &link).unwrap();
    fixture.library = link.into();
    let work = offered(&mut fixture);
    let other = fixture.path("other.bib");
    fs::write(&other, "@book{k,title={Other Lamp},doi={10.5555/lamp}}").unwrap();
    fs::remove_file(&fixture.library).unwrap();
    symlink(other, &fixture.library).unwrap();
    assert!(fixture.run(work).result.is_none());
    assert!(server.requests.lock().unwrap().is_empty());
}

#[test]
fn changing_local_zotero_profiles_retires_the_offer() {
    let source = serde_json::from_str(r#"{"zotero":"user"}"#).unwrap();
    let mut saved = crate::settings::Settings::default();
    saved.device.zotero_profile = Some("first".into());
    let shown = crate::home::Displayed::read(&Fixture::engine().unwrap(), &source, Some(&saved)).unwrap();
    assert!(shown.chosen(&source, &saved));
    saved.device.zotero_profile = Some("second".into());
    assert!(!shown.chosen(&source, &saved));
}

#[test]
fn the_same_bytes_in_another_library_do_not_keep_a_review_alive() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{k,title={Lantern},doi={https://doi.org/10.5555/lantern}}",
    )
    .unwrap();
    let work = offered(&mut fixture);
    let offer = fixture.report(work.clone()).fixes.unwrap();
    let other = fixture.path("second.bib");
    fs::copy(&fixture.library, &other).unwrap();
    fixture.library = other.into();
    fixture.overview();
    assert!(fixture.jobs.change(HomeChange::Offered { offer, apply: None }).is_err());
    assert!(fixture.run(work).result.is_none());
}

#[test]
fn check_library_shows_the_broken_line_before_offering_changes() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{fen,title={Invented Rivers},doi={https://doi.org/10.5555/rivers}}\n@book{broken,title={Unclosed\n",
    )
    .unwrap();
    let report = run_check(&mut fixture);
    assert!(report.fixes.is_none(), "a damaged file can't preview fixes");
    assert!(report.findings.iter().any(|f| crate::catalogue::unmarked(&f.text).contains("line 2")
        && matches!(&f.action, Some(HomeAction {target: HomeTarget::OpenDocument {path}, ..}) if path == fixture.library.to_str().unwrap())));
    assert_eq!(report.message, "No changes to suggest, 1 other finding.");
    assert!(report.note.as_deref().unwrap().contains("One entry can’t be read"));
}

#[test]
fn check_library_opens_duplicates_and_names_missing_pdfs() {
    let mut fixture = Fixture::new();
    fs::write(fixture.path("here.pdf"), b"%PDF-1.7\n").unwrap();
    fs::write(&fixture.library, "@book{fen,title={Invented Rivers},author={Rook, Mo},year=1999,file={gone.pdf}}\n@book{reed,title={Invented Rivers},author={Rook, Mo},year=1999,file={here.pdf}}\n").unwrap();
    let report = run_check(&mut fixture);
    let duplicate = report
        .findings
        .iter()
        .find(|f| matches!(f.kind, HomeFindingKind::Duplicate))
        .unwrap();
    assert!(
        matches!(&duplicate.action, Some(HomeAction {target: HomeTarget::OpenDocument {path}, ..}) if path == fixture.library.to_str().unwrap())
    );
    let missing = report
        .findings
        .iter()
        .filter(|f| f.text.contains("PDF"))
        .collect::<Vec<_>>();
    assert_eq!(missing.len(), 1);
    assert!(missing[0].text.contains("fen"));
}

#[test]
fn check_library_offline_reports_bad_identifiers_and_hands_back_the_fixes_for_review() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        format!("{LIBRARY}\n@article{{fen2025, author={{Fen, Rui}}, title={{Invented Bridges}}, year={{2025}}, doi={{https://doi.org/10.5555/Bridges}}}}\n"),
    )
    .unwrap();
    let report = run_check(&mut fixture);
    assert_eq!(report.message, "1 change to review, 1 other finding.");
    assert_eq!(report.findings.len(), 1);
    assert!(matches!(report.findings[0].kind, HomeFindingKind::Identifier));
    assert!(report.findings[0].action.is_none());
    assert!(
        report.findings[0].text.contains("not-a-doi"),
        "{}",
        report.findings[0].text
    );
    let offer = report.fixes.unwrap();
    // Reading the overview again must not end the review the check opened.
    assert_eq!(fixture.overview().checked, "Partly checked today");
    let change = fixture.jobs.change(HomeChange::Offered { offer, apply: None }).unwrap();
    let BibRequest::Fix { path, set, .. } = change.request else {
        panic!("expected corrections")
    };
    assert_eq!(path, fixture.library);
    let [entry] = set.as_slice() else {
        panic!("expected one correction")
    };
    assert_eq!(
        (entry.key.as_str(), entry.doi.as_deref()),
        ("fen2025", Some("10.5555/Bridges"))
    );
    let words = Words(Language::default());
    assert_eq!(report.note.unwrap(), words.get("review-offline"));

    fs::write(
        &fixture.library,
        "@article{fen, author={Fen, Rui}, title={Invented Bridges}, year={2025}, doi={10.5555/bridges}}\n",
    )
    .unwrap();
    let report = run_check(&mut fixture);
    assert_eq!(report.note.unwrap(), words.get("review-offline"));
    assert_eq!(
        report.message,
        "No changes to suggest, nothing else found in what was checked."
    );
}

/// Two keys for one paper print it twice, so the check names them. Another
/// edition is a work of its own.
#[test]
fn check_library_names_a_paper_kept_under_two_keys() {
    let mut fixture = Fixture::new();
    let fen = "author={Fen, Rui}, title={Invented Bridges}, year={2025}";
    fs::write(
        &fixture.library,
        format!(
            "@article{{fen2025, {fen}, doi={{10.5555/bridges}}}}\n@article{{fenbridges, {fen}}}\n\
             @book{{moss1, author={{Moss, Ivo}}, title={{Moss}}, year={{2020}}, edition={{1}}}}\n\
             @book{{moss2, author={{Moss, Ivo}}, title={{Moss}}, year={{2020}}, edition={{2}}}}\n"
        ),
    )
    .unwrap();
    let report = run_check(&mut fixture);
    let named: Vec<_> = report.findings.iter().map(|finding| finding.text.as_str()).collect();
    assert_eq!(
        named,
        ["“\u{2068}Invented Bridges\u{2069}” is in this library more than once: \u{2068}fen2025, fenbridges\u{2069}"]
    );
}

/// The file gives the key to another paper after the check, before the change is
/// shown or after.
#[test]
fn a_fix_from_a_check_is_never_written_to_another_paper() {
    let lantern = "@book{k,title={Lantern},doi={https://doi.org/10.5555/lantern}}\n";
    let other = "@book{k,title={Other Lamp},doi={10.5555/lamp}}\n";
    let more = "@book{moss,title={Moss}}\n";
    for named in [false, true] {
        let mut fixture = Fixture::new();
        let file = fixture.library.clone();
        let source = crate::settings::LibrarySetting::Bibtex(file.clone());
        let saved = serde_json::json!({"online_actions": false, "library": source});
        fs::write(&fixture.settings, saved.to_string()).unwrap();
        fs::write(&file, lantern).unwrap();
        let work = offered(&mut fixture);
        let job = fixture.run_from(named.then(|| file.to_str().unwrap().into()), work);
        let Some(HomeResult::Report { report }) = job.result else {
            panic!("{}", job.status)
        };
        let offer = report.fixes.unwrap();
        let engine = Fixture::engine()
            .unwrap()
            .with_online_settings(fixture.settings.clone());
        let ask = |apply| {
            let request = fixture
                .jobs
                .change(HomeChange::Offered { offer, apply })
                .unwrap()
                .request;
            engine.bib(&request, &Cancellation::default()).unwrap()
        };
        let changed = |result| {
            matches!(
                result,
                BibResult::Refused {
                    refusal: WriteProblem::Changed,
                    ..
                }
            )
        };
        // Another entry in the file is no reason to refuse.
        fs::write(&file, format!("{lantern}{more}")).unwrap();
        let BibResult::Preview(shown) = ask(None) else {
            panic!("expected the change")
        };
        fs::write(&file, format!("{other}{more}")).unwrap();
        assert!(changed(ask(None)));
        assert!(changed(ask(Some(shown.changes.confirm.clone()))));
        fs::write(&file, more).unwrap();
        assert!(changed(ask(None)));
        assert_eq!(fs::read_to_string(&file).unwrap(), more);
        fs::write(&file, format!("{lantern}{more}")).unwrap();
        let made = ask(Some(shown.changes.confirm));
        assert!(matches!(made, BibResult::Applied(_)), "{made:?}");
        assert!(fs::read_to_string(&file).unwrap().contains("doi={10.5555/lantern}"));
    }
}

#[test]
fn an_entry_without_a_key_is_named_and_offered_one() {
    let mut fixture = Fixture::new();
    let kept = fs::read_to_string(&fixture.library).unwrap();
    fs::write(
        &fixture.library,
        format!("{kept}\n@book{{, title={{Tide songs}}, author={{Moss, Lee}}, year={{2020}}}}\n"),
    )
    .unwrap();
    let report = run_check(&mut fixture);
    let finding = (report.findings.iter())
        .find(|finding| finding.text.contains("has no citation key"))
        .unwrap();
    let action = finding.action.as_ref().unwrap();
    assert_eq!(action.label_id, "home-give-keys");
    assert!(
        matches!(fixture.target(action), Target::Bib(review) if matches!(review.request,crate::request::BibRequest::Fix{missing_keys:true,..}))
    );
}
