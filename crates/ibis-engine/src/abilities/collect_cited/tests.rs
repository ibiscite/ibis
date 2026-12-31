use super::*;
use crate::home::tests::Fixture;
use crate::service::sources::zotero_fixture::Server;

#[test]
fn a_check_offers_a_collection_only_in_zotero_and_shows_it_before_it_writes() {
    let server = Server::new();
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    let mut offers = |zotero: bool, text: &str| {
        std::fs::write(&path, text).unwrap();
        let work = HomeWork::CheckDocumentLocal { path: path.clone() };
        let job = if zotero {
            fixture.zotero = Some(server.port);
            std::fs::write(
                &fixture.settings,
                r#"{"library":{"zotero":"user"},"online_actions":false}"#,
            )
            .unwrap();
            fixture.run_from(None, work)
        } else {
            fixture.run(work)
        };
        let Some(HomeResult::Report { report }) = job.result else {
            panic!("{}", job.status);
        };
        let targets = report
            .actions
            .iter()
            .filter(|a| a.label_id.starts_with("collect-cited"));
        targets
            .map(|action| match fixture.target(action) {
                Target::Prepared(prepared) => (action.label_id.clone(), prepared.writes),
                _ => panic!("another kind of button"),
            })
            .collect::<Vec<_>>()
    };
    assert!(
        offers(false, "See [@lantern2026].").is_empty(),
        "a .bib has no collections"
    );
    assert!(offers(true, "Nothing cited.").is_empty());
    assert_eq!(
        offers(true, "See [@Synthetic2026]."),
        [("collect-cited-collection-preview".into(), false)]
    );
}
