#![cfg(unix)]

use crate::home::{
    Words,
    tests::{Fixture, offer},
};
use ibis_core::contract::{Language, home::*};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn page_report(job: HomeJobState) -> HomeReport {
    match job.result {
        Some(HomeResult::Report { report }) => report,
        _ => panic!("{}", job.status),
    }
}

fn checked_pages() -> (Fixture, HomeOffer) {
    use std::os::unix::fs::PermissionsExt;
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{lantern2026, title={An Invented Lantern}, year={2026}, file={exhibit.pdf}}\n",
    )
    .unwrap();
    fs::write(fixture.path("exhibit.pdf"), "%PDF-1.7\n").unwrap();
    let program = PathBuf::from(fixture.path("invented-ibis"));
    fs::write(
        &program,
        r#"#!/bin/sh
cat >/dev/null
printf '%s' '{"read":{"pages":2,"labels":["11","12"],"text":["Lanterns guide every ship home.","The tide turns at dawn here."]}}'
"#,
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    fixture.reader = Some(program);
    let path = fixture.path("brief.md");
    let draft = "\"Lanterns guide every ship\" [@lantern2026, p. 8].\n\n\
                 \"The tide turns at dawn\" [@lantern2026, p. 9].\n\nPlain [@lantern2026, p. 9].\n";
    fs::write(&path, draft).unwrap();
    let checked = page_report(fixture.run(HomeWork::CheckDocument { path }));
    let action = checked
        .actions
        .iter()
        .find(|action| action.label_id == "review-pages-title")
        .expect("no review is offered");
    (fixture, offer(action))
}

#[test]
fn page_review_is_available_even_when_the_first_check_agrees() {
    let (mut fixture, _) = checked_pages();
    let path = fixture.path("brief.md");
    fs::write(&path, "\"Lanterns guide every ship\" [@lantern2026, p. 11].").unwrap();
    let checked = page_report(fixture.run(HomeWork::CheckDocument { path }));
    assert!(
        checked
            .actions
            .iter()
            .any(|action| action.label_id == "review-pages-title")
    );
}

fn select_page(fixture: &mut Fixture, card: &HomeCard, index: usize) -> Box<HomeCard> {
    let act = CardAct::Set {
        row: card.rows[index].id.clone(),
        on: true,
    };
    let job = fixture.run(
        HomeWork::Card {
            revision: card.revision,
            act,
            typed: vec![],
        },
    );
    let Some(HomeResult::Card { card }) = job.result else {
        panic!("{}", job.status)
    };
    card
}

fn save_page(card: &HomeCard, path: &str) -> HomeWork {
    HomeWork::Card {
        revision: card.revision,
        act: CardAct::Press {
            button: CardRole::Main,
            file: Some(path.into()),
        },
        typed: vec![],
    }
}

#[test]
fn a_moved_page_is_saved_only_when_it_is_ticked_in_the_review_on_screen() {
    let (mut fixture, action) = checked_pages();
    let path = fixture.path("brief.md");
    let draft = fs::read_to_string(&path).unwrap();
    let copy = fixture.path("brief-pages.md");
    let review = page_report(fixture.run(HomeWork::Offered { offer: action }));
    assert_eq!(review.findings.len(), 1);
    let card = review.card.unwrap();
    assert!(matches!(&card.buttons[0].ask, Some(CardAsk::Save {file,..}) if file.basename=="brief-pages"));
    assert_eq!(card.buttons.len(), 1);
    assert!(!card.buttons[0].enabled);
    assert_eq!(card.rows.len(), 2);
    assert!(card.rows.iter().all(|row| !row.tick.unwrap().on));
    assert_eq!(card.rows[1].line.as_ref().unwrap().after, "[@lantern2026, p. 12]");
    assert!(fixture.run(save_page(&card, &copy)).result.is_none());
    let selected = select_page(&mut fixture, &card, 1);
    let selected = select_page(&mut fixture, &selected, 1);
    assert!(selected.buttons[0].enabled && selected.rows[1].tick.unwrap().on);
    assert!(fixture.run(save_page(&card, &copy)).result.is_none());
    let saved = page_report(fixture.run(save_page(&selected, &copy)));
    assert_eq!(saved.saved.as_deref(), Some(copy.as_str()));
    assert_eq!(fs::read_to_string(&copy).unwrap(), draft.replacen("p. 9", "p. 12", 1));
    assert_eq!(fs::read_to_string(&path).unwrap(), draft);

    // The review stays on screen after a save, and ends with the text it read.
    fs::write(&path, format!("{draft}More.\n")).unwrap();
    let other = fixture.path("later.md");
    let stale = fixture.run(save_page(&selected, &other));
    assert_eq!(stale.status, Words(Language::default()).get("home-pages-changed"));
    assert!(!Path::new(&other).exists());
}

#[test]
fn page_corrections_never_replace_an_existing_destination() {
    use std::os::unix::fs::symlink;

    let (mut fixture, offer) = checked_pages();
    let review = page_report(fixture.run(HomeWork::Offered { offer }));
    let selected = select_page(&mut fixture, &review.card.unwrap(), 0);
    let file = fixture.path("notes.md");
    let link = fixture.path("link.md");
    let dangling = fixture.path("dangling.md");
    let absent = fixture.path("absent.md");
    fs::write(&file, "Keep these notes.").unwrap();
    symlink(&file, &link).unwrap();
    symlink(&absent, &dangling).unwrap();

    for destination in [&file, &link, &dangling] {
        let refused = fixture.run(save_page(&selected, destination));
        assert_eq!(
            refused.status,
            Words(Language::default()).get("home-finish-destination")
        );
        assert!(refused.result.is_none());
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "Keep these notes.");
    assert_eq!(fs::read_link(link).unwrap(), Path::new(&file));
    assert_eq!(fs::read_link(dangling).unwrap(), Path::new(&absent));
    assert!(!Path::new(&absent).exists());
}

#[test]
fn a_plain_citation_does_not_offer_review_or_accept_an_earlier_button() {
    let (mut fixture, old) = checked_pages();
    let path = fixture.path("brief.md");
    fs::write(&path, "Plain [@lantern2026, p. 9].").unwrap();
    let checked = fixture.report(HomeWork::CheckDocumentLocal { path });
    assert!(!checked.actions.iter().any(|a| a.label_id == "review-pages-title"));
    assert!(fixture.run(HomeWork::Offered { offer: old }).result.is_none());
}
