//! What a person sees, over the real search.
use super::random::{Desk, app};
use super::view::Cite;
use super::*;

const LIBRARY: &str = "
@book{atlas, title={Quartz Atlas}, author={Vale, Mira}, year={2021}}
@book{census, title={Quartz Census}, author={Okafor, Ada}, year={2019}}
@book{tides, title={Tide Tables}, author={Lind, Bo}, year={2018}}
@book{lanterns, title={Lantern Makers}, author={Vale, Mira}, year={2015}}
";

fn keys(cites: &[Cite]) -> Vec<&str> {
    cites
        .iter()
        .map(|cite| cite.row.citation_key.as_deref().unwrap())
        .collect()
}

fn page(cite: &Cite) -> Option<&str> {
    cite.details.locator.as_ref().map(|page| page.value.as_str())
}

#[test]
fn each_part_of_a_search_keeps_its_own_choice() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("quartz");
    desk.press(Press::Choose(desk.item("census")));
    desk.search("quartz; quartz");
    desk.press(Press::Choose(desk.item("atlas")));
    let screen = desk.search("quartz; quartz; tide");
    assert_eq!(keys(&screen.citation), ["census", "atlas", "tides"]);
    assert!(screen.status.is_empty());
    // A page typed into the first part changes nothing about its paper.
    let screen = desk.search("quartz, p. 4; quartz; tide");
    assert_eq!(keys(&screen.citation), ["census", "atlas", "tides"]);
    assert_eq!(page(&screen.citation[0]), Some("4"));
}

#[test]
fn a_better_match_after_a_reload_waits_for_new_words() {
    let mut desk = Desk::new(LIBRARY);
    let before = desk.search("lantern");
    assert_eq!(keys(&before.citation), ["lanterns"]);
    desk.reload(&format!(
        "{LIBRARY}\n@book{{lea, title={{Lantern}}, author={{Lantern, Lea}}, year={{2026}}}}"
    ));
    let after = desk.screen();
    assert!(after.sections.iter().flat_map(|section| &section.rows).count() > 1);
    assert_eq!(keys(&after.citation), ["lanterns"]);
    assert_eq!(keys(&desk.search("lantern lea").citation), ["lea"]);
}

#[test]
fn undo_brings_a_reference_back_and_leaves_later_pages_alone() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("census; atlas, p. 12");
    let shelf = desk.press(Press::Add);
    assert_eq!(
        (keys(&shelf.citation), shelf.text.as_str()),
        (vec!["census", "atlas"], "")
    );
    let [census, atlas] = [0, 1].map(|at| shelf.shown.added[at]);
    desk.press(Press::Remove(Token::Added(census)));
    let mut details = shelf.citation[1].details.clone();
    details.locator.as_mut().unwrap().value = "28".into();
    desk.press(Press::OpenDetails(Token::Added(atlas)));
    desk.press(Press::ChangeDetails(
        atlas,
        ibis_core::contract::picker::PickerDetailControl::LocatorValue,
        ibis_core::contract::LocatorTerm::Page,
        details,
    ));
    desk.press(Press::Escape);
    let back = desk.press(Press::Undo);
    assert_eq!(keys(&back.citation), ["census", "atlas"]);
    assert_eq!(page(&back.citation[1]), Some("28"));
    assert_eq!(keys(&desk.press(Press::Redo).citation), ["atlas"]);
}

#[test]
fn a_press_takes_only_what_its_screen_offered() {
    let mut desk = Desk::new(LIBRARY);
    // Ordinary Add needs an offer. QuickAdd is the Shift+Return exception.
    desk.type_only("atlas");
    let screen = desk.press(Press::Add);
    assert!(screen.shown.added.is_empty());
    assert_eq!(keys(&screen.citation), ["atlas"]);
    // Shift+Return can put the new page on the shelf without sending it.
    desk.type_only("atlas, p. 7");
    let screen = desk.press_unsettled(Press::QuickAdd);
    assert_eq!((screen.shown.added.len(), page(&screen.citation[0])), (1, Some("7")));
    // Other words do not.
    desk.search("census");
    desk.type_only("tide");
    let screen = desk.press_unsettled(Press::Add);
    assert_eq!((screen.shown.added.len(), screen.text.as_str()), (1, "tide"));
}

#[test]
fn another_work_under_a_key_waits_until_it_is_meant() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    desk.press(Press::Add);
    desk.reload(&LIBRARY.replace(
        "Quartz Atlas}, author={Vale, Mira}, year={2021}",
        "Bird Song}, author={Reed, Una}, year={1990}",
    ));
    let changed = desk.screen();
    assert_eq!(changed.citation[0].row.title, "Quartz Atlas");
    assert!(changed.shown.offer.is_none());
    use ibis_core::contract::picking::{PickerSpot, PickerTouch};
    let offered = desk.session.scene(None, false, "APA", &[]);
    let accept = desk.session.resolve(
        offered.number,
        PickerTouch::Button {
            id: "accept".into(),
            on: Some(PickerSpot::Reference { reference: 0 }),
        },
    );
    desk.press_on(offered.number, accept);
    let meant = desk.settle();
    assert_eq!(meant.citation[0].row.title, "Bird Song");
    assert!(meant.shown.offer.is_some());
}

#[test]
fn a_citation_from_an_earlier_start_comes_back_with_its_pages() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas, p. 9; tide");
    desk.press(Press::Add);
    let kept = desk.saved.clone().unwrap();
    desk.restart();
    desk.input(Input::Restore(kept));
    let screen = desk.settle();
    assert_eq!(keys(&screen.citation), ["atlas", "tides"]);
    assert_eq!(page(&screen.citation[0]), Some("9"));
}

#[test]
fn arrows_count_from_the_screen_they_were_pressed_on() {
    let mut desk = Desk::new(LIBRARY);
    let screen = desk.search("vale");
    let rows: Vec<_> = screen.shown.picks.iter().map(|pick| pick.row.id.clone()).collect();
    assert_eq!(screen.marked.as_ref(), Some(&rows[0]));
    assert_eq!(rows.len(), 2);
    // Both presses name the same screen: no redraw came between.
    let number = screen.shown.number;
    for step in [1, -1, 1] {
        desk.press_on(number, Press::Move(step));
    }
    assert_eq!(desk.settle().marked.as_ref(), Some(&rows[1]));
}

fn over_an_app(desk: &mut Desk, change: impl Fn(&mut Front)) {
    let mut front = Front {
        app: Some(app("com.apple.TextEdit")),
        label: Some("TextEdit".into()),
        pastes: true,
        fields: true,
        format: Some("apa".into()),
        ..Front::default()
    };
    change(&mut front);
    desk.input(Input::Front(front));
    desk.settle();
}

fn receipt(desk: &mut Desk, outcome: Outcome) -> Arc<Screen> {
    let order = desk.orders.last().unwrap().id;
    desk.input(Input::Receipt { order, outcome });
    desk.settle()
}

#[test]
fn return_sends_the_citation_its_screen_offered_once() {
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    // Before the match is on screen, Return only shows it.
    desk.type_only("atlas");
    let screen = desk.press(Press::Cite(Way::Main));
    assert!(desk.orders.is_empty());
    assert_eq!(screen.written.as_ref().unwrap().text, "(Vale, 2021)");
    let screen = desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1);
    assert!(screen.shown.offer.as_ref().unwrap().arrives.is_none());
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1, "one is on its way");
    let done = receipt(&mut desk, Outcome::Arrived);
    assert!(done.text.is_empty() && done.citation.is_empty());
}

#[test]
fn sending_waits_for_a_fresh_press_after_the_page_or_signal_changes() {
    for (text, way) in [("atlas, p. 42", Way::Main), ("see atlas, p. 4", Way::Copy)] {
        let mut desk = Desk::new(LIBRARY);
        over_an_app(&mut desk, |_| {});
        let first = desk.search("atlas, p. 4");
        desk.type_only(text);
        let changed = desk.press_unsettled(Press::Cite(way));
        assert_ne!(
            first.written.as_ref().unwrap().text,
            changed.written.as_ref().unwrap().text
        );
        assert!(desk.orders.is_empty(), "sent {text} before showing it");
        desk.press(Press::Cite(way));
        assert_eq!(desk.orders.len(), 1);
        assert_eq!(
            desk.orders[0].content_hash,
            changed.written.as_ref().unwrap().content_hash
        );
    }
}

#[test]
fn an_arrow_on_older_rows_does_not_choose_for_new_words() {
    let mut desk = Desk::new(LIBRARY);
    let atlas = desk.search("atlas");
    desk.type_only("lantern");
    desk.press_on(atlas.shown.number, Press::Move(1));
    desk.type_only("lantern;tide");
    let shown = desk.settle();
    assert_eq!(keys(&shown.citation), ["lanterns", "tides"]);
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1);
}

#[test]
fn a_saved_style_cannot_override_the_writer_documents_format() {
    for resume in [false, true] {
        let mut desk = Desk::new(LIBRARY);
        desk.search("atlas");
        desk.press(Press::Style(Some("ieee".into())));
        desk.press(Press::Add);
        let kept = desk.saved.clone().unwrap();
        let mut earlier = desk.restart();
        desk.session.fixed_style = true;
        if resume {
            desk.session.resume(&mut earlier, true);
        } else {
            desk.input(Input::Restore(kept));
        }
        over_an_app(&mut desk, |front| front.writer = true);
        let shown = desk.screen();
        assert_eq!(shown.written.as_ref().unwrap().text, "(Vale, 2021)");
        assert_eq!(
            shown.shown.offer.as_ref().unwrap().arrives.as_ref().unwrap().format,
            "apa"
        );
        desk.press(Press::Cite(Way::Main));
        let order = &desk.orders[0];
        let prepared = desk
            .engine
            .citations()
            .prepared(crate::citations::SessionId::PICKER, &order.ticket, &order.content_hash)
            .unwrap();
        assert_eq!(prepared.word_citation().unwrap().style, "apa");
        assert_eq!(prepared.result().text, shown.written.as_ref().unwrap().text);
    }
}

#[test]
fn a_citation_that_turns_out_plain_is_shown_first() {
    let mut desk = Desk::new(LIBRARY);
    let word = |fields| {
        move |front: &mut Front| {
            front.app = Some(app("com.microsoft.Word"));
            front.fields = fields;
        }
    };
    over_an_app(&mut desk, word(true));
    let screen = desk.search("atlas");
    assert!(screen.shown.offer.as_ref().unwrap().arrives.as_ref().unwrap().live);
    over_an_app(&mut desk, word(false));
    desk.press_on(screen.shown.number, Press::Cite(Way::Main));
    assert!(desk.orders.is_empty());
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1);
}

#[test]
fn a_success_takes_out_what_went_and_nothing_added_since() {
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    desk.search("atlas");
    desk.press(Press::Add);
    desk.press(Press::Cite(Way::Main));
    desk.search("census");
    desk.press(Press::Add);
    let after = receipt(&mut desk, Outcome::Arrived);
    assert_eq!(keys(&after.citation), ["census"]);
    // Undo doesn't bring back what is in the document.
    let undone = desk.press(Press::Undo);
    assert!(undone.citation.is_empty() && !undone.can_undo);
}

#[test]
fn nothing_written_changes_nothing_and_a_doubt_is_never_repeated_by_itself() {
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    desk.search("atlas; census");
    desk.press(Press::Cite(Way::Main));
    let refused = crate::picker::refresh_failed(Language::English, None);
    let screen = receipt(&mut desk, Outcome::NotWritten(refused.clone()));
    assert_eq!(
        (keys(&screen.citation), screen.text.as_str()),
        (vec!["atlas", "census"], "atlas; census")
    );
    assert_eq!(screen.status[0].text, refused.text);
    // The next order has a ticket of its own.
    desk.press(Press::Cite(Way::Main));
    assert_ne!(desk.orders[0].ticket, desk.orders[1].ticket);
    let screen = receipt(&mut desk, Outcome::Unknown);
    assert_eq!(screen.shown.unknown, Some(desk.orders[1].id));
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 2);
    desk.press(Press::Again(true));
    assert_eq!(desk.orders.len(), 3);
    receipt(&mut desk, Outcome::Unknown);
    let there = desk.press(Press::Again(false));
    assert!(there.citation.is_empty());
}

#[test]
fn a_click_cites_the_row_it_hit() {
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    let screen = desk.search("vale");
    let other = screen.shown.picks[1].row.clone();
    desk.press(Press::CiteRow(other.id.clone(), Way::Main));
    assert_eq!(desk.orders.len(), 1);
    assert_eq!(desk.screen().citation[0].row.id, other.id);
}

/// The design allows 4 ms for a screen of a library of 50,000.
#[test]
#[ignore = "a measurement: run it in release"]
fn a_screen_of_a_large_library_is_quick() {
    let library: String = (0..50_000)
        .map(|n| format!("@book{{b{n}, title={{Quartz Atlas {n}}}, author={{Vale, Mira}}, year={{2021}}}}\n"))
        .collect();
    let mut desk = Desk::new(&library);
    desk.search("quartz");
    let began = std::time::Instant::now();
    for _ in 0..1_000 {
        std::hint::black_box(desk.session.scene(None, true, "APA", &[]));
    }
    let mean = began.elapsed() / 1_000;
    println!("a screen takes {mean:?}");
    assert!(mean < std::time::Duration::from_millis(4));
}
