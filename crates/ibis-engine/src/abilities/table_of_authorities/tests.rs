use super::*;
use crate::home::tests::{Fixture, offer};
use std::fs;

#[test]
fn the_table_is_copied_and_saved_as_shown_without_changing_the_brief() {
    let mut fixture = Fixture::new();
    let path = fixture.path("brief.md");
    let brief = "In re Harbor, 123 U.S. 456 (2021).\nId. at 457.\n";
    fs::write(&path, brief).unwrap();
    let checked = fixture.report(HomeWork::OpenDocument { path: path.clone() });
    let action = checked
        .actions
        .iter()
        .find(|a| a.label_id == "table-of-authorities-title")
        .unwrap();
    let report = fixture.report(HomeWork::Offered { offer: offer(action) });
    let card = report.card.unwrap();
    let text = card.message.unwrap();
    assert!(text.contains("Harbor") && text.contains("1, 2"), "{text}");
    assert!(matches!(&report.actions[0].target, HomeTarget::CopyText { text: copied, .. } if copied == &text));
    let save = |file: &str| HomeWork::Card {
        revision: card.revision,
        typed: vec![],
        act: CardAct::Press {
            button: CardRole::Main,
            file: Some(file.to_owned()),
        },
    };
    assert!(fixture.run(save(&path)).result.is_none());
    assert_eq!(fs::read_to_string(&path).unwrap(), brief);
    let output = fixture.path("table.txt");
    let saved = fixture.report(save(&output));
    assert_eq!(saved.saved.as_deref(), Some(output.as_str()));
    assert_eq!(fs::read_to_string(output).unwrap(), text);
    assert_eq!(fs::read_to_string(path).unwrap(), brief);
}
