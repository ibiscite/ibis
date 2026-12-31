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
fn a_selection_stays_in_zotero_order_and_needs_a_fresh_return() {
    let mut desk = Desk::new(LIBRARY);
    desk.session.zotero = true;
    desk.session.offer_selection(vec![]);
    let mut out = Vec::new();
    desk.session.ask(&mut out);
    let [Out::Start(job, Question::Clue(_))] = out.as_slice() else {
        panic!("expected a selection question")
    };
    let snapshot = desk.engine.snapshot().unwrap();
    let rows = Arc::new(
        ["lanterns", "census", "atlas"]
            .map(|key| {
                let object = snapshot.get(&desk.item(key)).unwrap();
                crate::picker::row(object, desk.session.language, Default::default()).unwrap()
            })
            .to_vec(),
    );
    desk.input(Input::Answer {
        job: *job,
        answer: Box::new(Answer::Clue(Some(known::Hint::Selection(rows.clone())))),
    });
    let shown = desk.screen();
    let staged = desk.press(Press::StageSelection(rows));
    assert_eq!(keys(&staged.citation), ["lanterns", "census", "atlas"]);
    assert!(staged.keep_order);
    desk.press_on(shown.shown.number, Press::Cite(Way::Main));
    assert!(desk.orders.is_empty());
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1);
}

#[test]
fn each_part_of_a_search_keeps_its_own_choice() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("quartz");
    desk.press(Press::Choose(desk.item("census")));
    desk.search("quartz; quartz");
    desk.press(Press::Choose(desk.item("atlas")));
    let screen = desk.search("quartz; quartz; tide");
    assert_eq!(keys(&desk.session.citation()), ["census", "atlas", "tides"]);
    assert_eq!(keys(&screen.citation), ["tides", "census", "atlas"]);
    assert!(screen.status.is_empty());
    // A page typed into the first part changes nothing about its paper.
    let screen = desk.search("quartz, p. 4; quartz; tide");
    assert_eq!(keys(&desk.session.citation()), ["census", "atlas", "tides"]);
    assert_eq!(keys(&screen.citation), ["tides", "census", "atlas"]);
    assert_eq!(page(&screen.citation[1]), Some("4"));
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
        Token::Added(atlas),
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
    let screen = desk.press(Press::QuickAdd);
    assert_eq!((screen.shown.added.len(), page(&screen.citation[0])), (1, Some("7")));
    // Other words do not.
    desk.search("census");
    desk.type_only("tide");
    let screen = desk.press(Press::Add);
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
fn cite_hints_at_the_current_copy_key_only_when_pasting() {
    let mut desk = Desk::new(LIBRARY);
    for pastes in [true, false] {
        over_an_app(&mut desk, |front| front.pastes = pastes);
        desk.search("atlas");
        let scene = desk.session.scene(None, false, "APA", &[]);
        let cite = scene.buttons.iter().find(|b| b.id == "cite").unwrap();
        let copy = scene.buttons.iter().find(|b| b.id == "copy").unwrap();
        let key = crate::keys::Binding::from(&copy.keys[0]).label(crate::SYSTEM);
        let hint = crate::catalogue::say(Language::English, "picker-copy-instead", &[("key", &key)]);
        assert_eq!(cite.description.as_ref().is_some_and(|d| d.contains(&hint)), pastes);
    }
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
    assert!(desk.session.notice.is_none());
    let done = receipt(&mut desk, Outcome::Arrived);
    assert!(done.text.is_empty() && done.citation.is_empty());
}

#[test]
fn return_on_a_match_whose_citation_is_being_written_waits_and_cites_once() {
    let shown = |text: &str| {
        let mut desk = Desk::new(LIBRARY);
        over_an_app(&mut desk, |_| {});
        desk.type_only(text);
        let screen = desk.settle_rows();
        assert!(screen.writing && screen.shown.offer.as_ref().unwrap().arrives.is_none());
        desk.press_on(screen.shown.number, Press::Cite(Way::Main));
        assert!(desk.orders.is_empty(), "sent before it was written");
        desk
    };
    let mut desk = shown("atlas");
    desk.settle();
    assert_eq!(desk.orders.len(), 1);
    assert_eq!(desk.session.known.citation_now().unwrap().shown.text, "(Vale, 2021)");
    desk.settle();
    assert_eq!(desk.orders.len(), 1);

    // Typing on, another format, another window or Escape ends the wait.
    let mut desk = shown("atlas");
    desk.type_only("atlas, p. 4");
    desk.settle();
    assert!(desk.orders.is_empty());
    for press in [Press::Style(Some("ieee".into())), Press::Move(1), Press::ClearSearch] {
        let mut desk = shown("atlas");
        desk.press(press);
        assert!(desk.orders.is_empty());
    }
    let mut desk = shown("atlas");
    over_an_app(&mut desk, |front| front.writer = true);
    desk.settle();
    assert!(desk.orders.is_empty());
}

#[test]
fn return_right_after_the_last_digit_cites_the_page_that_was_typed() {
    for (drawn, text) in [("atlas, p. 1", "atlas, p. 17"), ("atlas", "atlas p. 17")] {
        for settled in [false, true] {
            let mut desk = Desk::new(LIBRARY);
            over_an_app(&mut desk, |_| {});
            desk.type_only(drawn);
            let screen = if settled { desk.settle() } else { desk.settle_rows() };
            desk.type_only(text);
            desk.press_on(screen.shown.number, Press::Cite(Way::Main));
            assert!(desk.orders.is_empty(), "sent before it was written");
            desk.settle();
            assert_eq!(desk.orders.len(), 1, "{drawn} to {text}, {settled}");
            assert_eq!(
                desk.session.known.citation_now().unwrap().shown.text,
                "(Vale, 2021, p. 17)"
            );
        }
    }
    // Another paper is never cited unseen, whatever page was typed.
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    let screen = desk.search("atlas, p. 1");
    desk.type_only("lantern, p. 17");
    desk.press_on(screen.shown.number, Press::Cite(Way::Main));
    desk.settle();
    assert!(desk.orders.is_empty());
    assert_eq!(desk.session.notice, Some(desk.session.say("picker-offer-changed")));
}

#[test]
fn shift_return_right_after_the_last_letter_adds_the_match_that_stood_first() {
    // Two works match, and the first of them was on screen a letter earlier.
    for text in ["vale", "vale, p. 17"] {
        let mut desk = Desk::new(LIBRARY);
        let drawn = desk.search("val");
        assert!(drawn.shown.picks.len() > 1);
        desk.type_only(text);
        desk.press_on(drawn.shown.number, Press::QuickAdd);
        let after = desk.settle();
        assert_eq!(
            keys(&after.citation),
            [drawn.citation[0].row.citation_key.as_deref().unwrap()]
        );
        assert_eq!(page(&after.citation[0]), text.ends_with("17").then_some("17"));
        assert!(
            desk.session.person.field.is_empty(),
            "{text} stays before the next words"
        );
    }
    // Nothing stood there: two matches are still not chosen between.
    let mut desk = Desk::new(LIBRARY);
    let empty = desk.settle();
    desk.type_only("vale");
    desk.press_on(empty.shown.number, Press::QuickAdd);
    desk.settle();
    assert!(desk.shelf().is_empty());
}

#[test]
fn sending_waits_for_a_fresh_press_after_the_format_or_signal_changes() {
    for (text, way) in [("see atlas, p. 42", Way::Main), ("see atlas, p. 4", Way::Copy)] {
        let mut desk = Desk::new(LIBRARY);
        over_an_app(&mut desk, |_| {});
        let first = desk.search("atlas, p. 4");
        desk.type_only(text);
        let changed = desk.press(Press::Cite(way));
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
    assert_eq!(keys(&desk.session.citation()), ["lanterns", "tides"]);
    assert_eq!(keys(&shown.citation), ["tides", "lanterns"]);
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
fn delivery_consumes_the_sent_format_but_keeps_a_later_choice() {
    for later in [None, Some("pandoc")] {
        let mut desk = Desk::new(LIBRARY);
        over_an_app(&mut desk, |_| {});
        desk.search("atlas; census");
        desk.press(Press::Add);
        desk.press(Press::Style(Some("ieee".into())));
        desk.press(Press::KeepOrder(true));
        desk.press(Press::Cite(Way::Main));
        desk.search("tide");
        desk.press(Press::Add);
        if let Some(style) = later {
            desk.press(Press::Style(Some(style.into())));
        }
        let after = receipt(&mut desk, Outcome::Arrived);
        assert_eq!(keys(&after.citation), ["tides"]);
        assert_eq!(desk.session.held_style(), later);
        assert!(!after.keep_order);
        let saved = desk.saved.as_ref().unwrap();
        assert_eq!(saved.held.as_deref(), later);
        assert!(!saved.keep_order);
        if later.is_some() {
            desk.press(Press::Undo);
            assert_eq!(desk.session.held_style(), None);
            assert_eq!(keys(&desk.settle().citation), ["tides"]);
        }
    }
}

#[test]
fn a_success_saves_the_empty_draft_without_its_one_time_format() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    desk.press(Press::Add);
    desk.press(Press::Style(Some("ieee".into())));
    desk.press(Press::Cite(Way::Main));
    let after = receipt(&mut desk, Outcome::Arrived);
    assert!(after.shown.added.is_empty());
    assert_eq!(desk.saved.as_ref().unwrap().held, None);
    assert_eq!(desk.session.held_style(), None);
    assert!(!after.can_undo);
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
        (vec!["census", "atlas"], "atlas; census")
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
fn page_during_search_only_opens_for_the_work_still_on_screen() {
    use ibis_core::contract::picking::PickerTouch;
    for (next, same) in [("lantern", true), ("quartz", false)] {
        for late in [false, true] {
            let mut desk = Desk::new(LIBRARY);
            desk.search("lante");
            desk.type_only(next);
            let scene = desk.session.scene(None, false, "APA", &[]);
            assert!(scene.searching && scene.marked.is_some());
            if late {
                desk.settle();
            }
            let press = desk.session.resolve(
                scene.number,
                PickerTouch::Button {
                    id: "cmd-Page".into(),
                    on: None,
                },
            );
            desk.press_on(scene.number, press);
            let settled = desk.settle();
            assert_eq!(settled.shown.panel.is_some(), same);
            assert!(desk.orders.is_empty() && settled.shown.added.is_empty());
        }
    }
}

#[test]
fn numbered_delivery_requires_the_same_drawn_row_even_without_double_click() {
    use ibis_core::contract::picking::{PickerSpot, PickerTouch};
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    desk.search("vale");
    let drawn = desk.session.scene(None, false, "APA", &[]);
    assert_eq!(drawn.buttons.iter().find(|b| b.id == "cite-row").unwrap().keys.len(), 9);
    assert!(drawn.row_menus.iter().all(|m| m.activate.is_none()));
    let touch = || PickerTouch::Button {
        id: "cite-row".into(),
        on: Some(PickerSpot::Row { row: 1 }),
    };
    let press = desk.session.resolve(drawn.number, touch());
    assert!(matches!(press, Press::CiteRow(1, _)));
    desk.search("census");
    desk.press_on(drawn.number, press);
    desk.settle();
    assert!(desk.orders.is_empty());

    let shown = desk.search("vale");
    let expected = shown.shown.picks[1].row.id.clone();
    let drawn = desk.session.scene(None, false, "APA", &[]);
    let press = desk.session.resolve(drawn.number, touch());
    desk.press_on(drawn.number, press);
    let after = desk.settle();
    assert_eq!(desk.orders.len(), 1);
    assert_eq!(after.citation[0].row.id, expected);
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

#[test]
fn a_second_page_stays_for_repeat_and_never_relabels_the_first() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas, p. 12");
    let id = desk.press(Press::Add).shown.added[0];
    desk.search("atlas, p. 22");
    let scene = desk.session.scene(None, false, "apa", &[]);
    assert!(
        scene
            .says
            .iter()
            .any(|s| s.text.contains("already in the citation") && !s.text.contains("22"))
    );
    let duplicate = desk.press(Press::Add);
    assert_eq!(duplicate.text, "atlas, p. 22");
    let repeated = desk.press(Press::Repeat(id));
    assert_eq!(
        repeated.citation.iter().map(page).collect::<Vec<_>>(),
        [Some("12"), Some("22")]
    );
    assert!(repeated.text.is_empty());
}

#[test]
fn an_old_screen_cannot_reset_or_reorder_the_next_draft() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas; census");
    desk.press(Press::Add);
    let before = desk.press(Press::KeepOrder(true));
    assert_eq!(before.shown.added.len(), 2);
    desk.search("tide");
    desk.press_on(before.shown.number, Press::StartOver);
    let still = desk.settle();
    assert_eq!(still.shown.added, before.shown.added);
    assert_eq!(still.text, "tide");

    // Even without more typing, the order can change under a delayed press.
    let moved = desk.press(Press::Reorder(before.shown.added[0], 1));
    assert_ne!(moved.shown.added, before.shown.added);
    desk.press_on(still.shown.number, Press::KeepOrder(false));
    assert!(desk.settle().keep_order);
    desk.press_on(still.shown.number, Press::StartOver);
    assert_eq!(desk.shelf(), moved.shown.added);
}

#[test]
fn start_over_clears_the_one_time_format_and_order_in_one_undo_step() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas; census");
    desk.press(Press::Add);
    desk.press(Press::Style(Some("ieee".into())));
    let before = desk.press(Press::KeepOrder(true));
    let cleared = desk.press(Press::StartOver);
    assert!(cleared.shown.added.is_empty() && !cleared.keep_order);
    assert_eq!(desk.session.held_style(), None);
    let restored = desk.press(Press::Undo);
    assert_eq!(restored.shown.added, before.shown.added);
    assert!(restored.keep_order);
    assert_eq!(desk.session.held_style(), Some("ieee"));
    let cleared = desk.press(Press::Redo);
    assert!(cleared.shown.added.is_empty() && !cleared.keep_order);
    assert_eq!(desk.session.held_style(), None);
}

#[test]
fn start_over_resets_the_format_even_before_the_first_add() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    desk.press(Press::Style(Some("ieee".into())));
    let cleared = desk.press(Press::StartOver);
    assert!(cleared.text.is_empty());
    assert_eq!(desk.session.held_style(), None);
    desk.press(Press::Undo);
    assert_eq!(desk.session.held_style(), Some("ieee"));
}

#[test]
fn start_over_remembers_what_the_search_gave_the_shelf() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    desk.press(Press::Add);
    desk.search("see atlas, p. 25; tide");
    let scene = desk.session.scene(None, false, "apa", &[]);
    assert!(
        scene
            .says
            .iter()
            .any(|s| s.text.contains("see") && s.text.contains("25") && s.text.contains("1 more"))
    );
    desk.press(Press::StartOver);
    let restored = desk.press(Press::Undo);
    assert_eq!(keys(&restored.citation), ["atlas"]);
    assert_eq!(page(&restored.citation[0]), Some("25"));
    assert_eq!(restored.citation[0].details.prefix.as_deref(), Some("see"));
}

#[test]
#[cfg(target_os = "windows")]
fn arrows_move_the_same_added_reference_only_outside_text_editing() {
    use ibis_core::contract::picking::{PickerScene, PickerTouch};
    let arrow = |scene: &PickerScene, name: &str| {
        scene
            .buttons
            .iter()
            .find(|b| b.keys.iter().any(|k| k.key == name && k.modifiers.is_empty()))
            .map(|b| PickerTouch::Button {
                id: b.id.clone(),
                on: None,
            })
    };
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas; census");
    desk.press(Press::Add);
    let shelf = desk.press(Press::KeepOrder(true));
    let before = keys(&shelf.citation);
    let first = desk.session.scene(None, false, "APA", &[]);
    let left = desk.session.resolve(first.number, arrow(&first, "Left").unwrap());
    desk.press_on(first.number, left);
    let moved = desk.settle();
    assert_eq!(keys(&moved.citation), [before[1], before[0]]);
    let second = desk.session.scene(None, false, "APA", &[]);
    let right = desk.session.resolve(second.number, arrow(&second, "Right").unwrap());
    desk.press_on(second.number, right);
    assert_eq!(keys(&desk.settle().citation), before);
    desk.search("tide");
    let editing = desk.session.scene(None, false, "APA", &[]);
    assert!(arrow(&editing, "Left").is_none() && arrow(&editing, "Right").is_none());
    let stale = desk.session.resolve(first.number, arrow(&first, "Left").unwrap());
    desk.press_on(first.number, stale);
    assert_eq!(desk.session.person.draft.order(), shelf.shown.added);
}

#[test]
fn focus_follows_one_occurrence_and_backspace_follows_the_style() {
    let mut desk = Desk::new(LIBRARY);
    desk.press(Press::Style(Some("apa".into())));
    desk.search("atlas; census");
    let shelf = desk.press(Press::Add);
    assert_eq!(keys(&shelf.citation), ["census", "atlas"]);
    let atlas = shelf.shown.added[0];
    let left = desk.press(Press::Backspace);
    assert_eq!(keys(&left.citation), ["census"]);
    desk.press(Press::Undo);
    desk.press(Press::Repeat(atlas));
    let focused = desk.press(Press::Focus(Token::Added(atlas)));
    assert!(focused.shown.target == Some(Token::Added(atlas)));
    let panel = desk.press(Press::OpenDetails(focused.shown.target.clone().unwrap()));
    assert!(panel.shown.panel == Some(Token::Added(atlas)));
}

#[test]
fn switching_details_keeps_other_citation_actions_out_of_the_editor() {
    use ibis_core::contract::picking::{PickerPanel, PickerSpot, PickerTouch};
    let button = |id: &str, reference: usize| PickerTouch::Button {
        id: id.into(),
        on: Some(PickerSpot::Reference { reference }),
    };
    let mut desk = Desk::new(LIBRARY);
    desk.search("census; atlas, p. 12");
    let shelf = desk.press(Press::Add);
    let before = desk.session.scene(None, false, "APA", &[]);
    let open = desk.session.resolve(before.number, button("details", 0));
    desk.press_on(before.number, open);
    let first = desk.session.scene(None, false, "APA", &[]);
    assert!(matches!(first.panel, Some(PickerPanel::Details { reference: 0, .. })));
    assert!(first.buttons.iter().any(|b| b.id == "details"));
    assert!(!first.buttons.iter().any(|b| b.id == "cite"));
    for number in [before.number, first.number] {
        let remove = desk.session.resolve(number, button("remove:1", 1));
        assert!(matches!(remove, Press::Rejected));
        assert!(matches!(
            desk.session.resolve(number, PickerTouch::Backspace {}),
            Press::Rejected
        ));
        let drag = PickerTouch::Reorder {
            reference: 1,
            steps: -1,
        };
        assert!(matches!(desk.session.resolve(number, drag), Press::Rejected));
    }
    let switch = desk.session.resolve(first.number, button("details", 1));
    desk.press_on(first.number, switch);
    let second = desk.session.scene(None, false, "APA", &[]);
    assert!(matches!(second.panel, Some(PickerPanel::Details { reference: 1, .. })));
    let late = desk.session.resolve(first.number, button("details", 0));
    assert!(matches!(late, Press::Rejected));
    desk.press_on(second.number, Press::Escape);
    let closed = desk.settle();
    assert_eq!(closed.shown.added, shelf.shown.added);
    assert_eq!(page(&closed.citation[1]), Some("12"));
    assert!(closed.shown.panel.is_none() && desk.orders.is_empty());
}

#[test]
fn a_page_typed_alone_says_why_return_does_nothing() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    desk.press(Press::Add);
    desk.search("p. 12");
    let scene = desk.session.scene(None, false, "APA", &[]);
    let cite = scene.buttons.iter().find(|b| b.id == "cite").unwrap();
    let why = cite.off.clone().unwrap();
    assert_eq!(why, "Clear the search to cite the reference you chose.");
    let said = scene.empty.unwrap().detail.unwrap();
    assert!(said.starts_with(&why), "{said}");
}

#[test]
fn a_removed_page_stays_off_until_typed_again() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    let id = desk.press(Press::Add).shown.added[0];
    desk.search("see atlas, p. 25");
    desk.press(Press::OpenDetails(Token::Added(id)));
    desk.press(Press::ChangeDetails(
        Token::Added(id),
        ibis_core::contract::picker::PickerDetailControl::LocatorValue,
        ibis_core::contract::LocatorTerm::Page,
        PickerDetails::default(),
    ));
    let scene = desk.session.scene(None, false, "APA", &[]);
    let Some(ibis_core::contract::picking::PickerPanel::Details { close, .. }) = &scene.panel else {
        panic!("the details are open")
    };
    let done: Vec<_> = scene
        .buttons
        .iter()
        .filter(|b| b.keys.iter().any(|k| k.key == "Return" && k.modifiers.is_empty()))
        .map(|b| &b.id)
        .collect();
    assert_eq!(done, [close]);
    let closed = desk.press(Press::Escape);
    assert_eq!(page(&closed.citation[0]), None);
    assert_eq!(closed.citation[0].details.prefix.as_deref(), Some("see"));
    let next = desk.search("see atlas, p. 26");
    assert_eq!(page(&next.citation[0]), Some("26"));
}

#[test]
fn reopening_last_is_one_reversible_replacement() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("tide, p. 14");
    let previous = Arc::new(desk.session.delivery_draft());
    desk.session.last = Some(previous.clone());
    desk.search("atlas");
    desk.press(Press::Add);
    desk.search("see atlas, p. 32");
    let recalled = desk.press(Press::Reopen(previous));
    assert_eq!(keys(&recalled.citation), ["tides"]);
    assert_eq!(page(&recalled.citation[0]), Some("14"));
    let back = desk.press(Press::Undo);
    assert_eq!(keys(&back.citation), ["atlas"]);
    assert_eq!(page(&back.citation[0]), Some("32"));
    assert_eq!(back.citation[0].details.prefix.as_deref(), Some("see"));
}

#[test]
fn automatic_peek_never_samples_an_online_hit_or_a_stale_search() {
    let mut desk = Desk::new(LIBRARY);
    desk.session.alongside = true;
    let screen = desk.search("atlas");
    let mut online = screen.citation[0].row.clone();
    online.id.library = crate::online::lookup_library();
    assert!(!known::paper(&online));
    assert!(desk.session.alongside_row().is_some());
    desk.session.unsaved_hit = Some(Arc::new(serde_json::json!({"title":"Island Atlas"})));
    assert!(desk.session.sample_asked().is_none());
    assert!(desk.session.scene(None, false, "APA", &[]).peek.is_none());
    desk.input(Input::Typed {
        text: "tide".into(),
        number: 2,
    });
    assert!(desk.session.scene(None, false, "APA", &[]).peek.is_none());
    desk.settle();
    let scene = desk.session.scene(None, false, "APA", &[]);
    let close = scene.peek.unwrap().close;
    let press = desk.session.resolve(
        scene.number,
        ibis_core::contract::picking::PickerTouch::Button { id: close, on: None },
    );
    desk.press_on(scene.number, press);
    assert!(desk.session.scene(None, false, "APA", &[]).peek.is_none());
}

#[test]
fn publishing_asks_about_the_exact_url_and_a_stale_yes_never_sends_it() {
    use ibis_core::contract::{picker::PickerActionId::SaveArchiveLink, picking::PickerPanel};
    let mut desk = Desk::new(LIBRARY);
    desk.session.online = true;
    let url = "https://example.org/first?edition=2";
    let screen = desk.search(url);
    desk.press(Press::CheckOnline(SaveArchiveLink, url.into()));
    let question = desk.session.scene(None, false, "", &[]);
    let Some(PickerPanel::Ask { text, .. }) = question.panel else {
        panic!("no disclosure")
    };
    assert!(text[0].contains(url));
    assert!(desk.session.fact.is_none());
    desk.search("https://example.org/second");
    desk.press_on(question.number, Press::Publish(url.into(), screen.shown.number));
    assert!(desk.session.fact.is_none());
}

#[test]
fn a_failed_lookup_can_be_tried_again() {
    let mut desk = Desk::new(LIBRARY);
    desk.session.online = true;
    desk.session.save_entry = true;
    let press = Press::Lookup("10.1234/imaginary".into(), "token".into());
    let fail = |desk: &mut Desk| {
        let mut out = Vec::new();
        desk.session.enabled(press.clone(), &mut out);
        let [Out::Start(job, Question::Lookup(..))] = out.as_slice() else {
            panic!("it did not ask again")
        };
        desk.input(Input::Answer {
            job: *job,
            answer: Box::new(Answer::Lookup(Err("No answer.".into()))),
        });
        let miss = desk.session.scene(None, false, "", &[]).empty.unwrap();
        assert_eq!(miss.detail.as_deref(), Some("No answer."));
        assert_eq!(miss.buttons, ["lookup"]);
    };
    desk.search("10.1234/imaginary");
    // Try Again, twice, and then the same words typed anew.
    fail(&mut desk);
    fail(&mut desk);
    desk.search("");
    desk.search("10.1234/imaginary");
    fail(&mut desk);
}

#[test]
fn a_miss_names_the_library_and_never_offers_to_send_a_file_path() {
    let mut desk = Desk::new(LIBRARY);
    desk.session.online = true;
    desk.session.source = Some(ibis_core::contract::picker::PickerLibrary {
        name: "Test shelf".into(),
        kind: ibis_core::contract::LibraryKind::File,
        condition: ibis_core::contract::picker::PickerLibraryCondition::Ready,
        file: None,
    });
    desk.search("/home/example/unlisted.pdf");
    let scene = desk.session.scene(None, false, "", &[]);
    let miss = scene.empty.unwrap();
    assert!(miss.detail.unwrap().contains("Test shelf"));
    assert!(!miss.buttons.iter().any(|id| id == "lookup"));
}

#[test]
fn a_reference_list_delivers_only_the_run_that_was_shown() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas; tide");
    desk.press(Press::Add);
    let list = Arc::new(desk.session.person.draft.kept());
    desk.press(Press::StartOver);
    let front = Box::new(desk.session.known.front.clone());
    let send = Press::SendList(list.clone(), front, "apa".into());
    desk.press(send.clone());
    assert!(desk.orders.is_empty());
    desk.session.list = Some(list);
    desk.press(send);
    assert_eq!(desk.orders.len(), 1);
    assert_eq!(desk.session.citation().len(), 2);
    assert!(
        desk.session
            .citation()
            .iter()
            .all(|c| c.details.form == Some(ibis_core::contract::CitationForm::BibliographyOnly))
    );
}

#[test]
fn a_lookup_can_be_cited_without_becoming_a_saved_reference() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("a distant moon");
    let record = Arc::new(serde_json::json!({"id":"moon","type":"book","title":"A distant moon",
        "author":[{"family":"Shore"}],"issued":{"date-parts":[[2021]]}}));
    desk.session.offer_lookup(record.clone());
    desk.press(Press::UseHit(record));
    desk.press(Press::Add);
    assert!(desk.session.person.draft.is_empty());
    assert_eq!(desk.session.citation()[0].row.title, "A distant moon");
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1);
}

#[test]
fn word_is_offered_the_citation_when_only_the_paste_keys_are_refused() {
    use ibis_core::destination::{AppId, CopyReason, System};
    let word = "WINWORD.EXE";
    let offered = |app: &str, refusal| {
        let front = Front {
            app: Some(AppId {
                system: System::Windows,
                id: app.into(),
            }),
            refusal: Some(refusal),
            pastes: false,
            fields: true,
            ..Front::default()
        };
        let (plan, live) = front.plan(Language::English, true, false);
        (plan.action != ibis_core::contract::picker::DeliveryAction::Copy, live)
    };
    for refusal in [CopyReason::PasteUnavailable, CopyReason::SecureInput] {
        assert_eq!(offered(word, refusal), (true, true));
        assert_eq!(offered("editor.exe", refusal), (false, false));
    }
    for refusal in [CopyReason::TargetChanged, CopyReason::CopyOnly, CopyReason::NoTarget] {
        assert_eq!(offered(word, refusal), (false, false));
    }
}

#[test]
fn word_without_a_mac_permission_says_so_and_offers_it() {
    use ibis_core::{contract::picker::PickerDocument, destination::CopyReason};
    let opened = |refusal: Option<CopyReason>, fact| {
        let mut desk = Desk::new(LIBRARY);
        let mut front = desk.session.known.front.clone();
        front.app = Some(app("com.microsoft.Word"));
        front.pastes = refusal.is_none();
        front.refusal = refusal;
        desk.input(Input::Front(front.clone()));
        desk.session.document(&desk.engine, fact, false);
        (desk, front)
    };

    // Without Accessibility a citation is copied, as in TextEdit.
    let (mut desk, mut front) = opened(Some(CopyReason::NoPermission), PickerDocument::Unavailable {});
    assert_eq!(desk.session.refused, None);
    assert!(desk.session.unread);
    // Once it is given, the document this opening never read is not written to.
    front.pastes = true;
    front.refusal = None;
    desk.input(Input::Front(front));
    assert_eq!(desk.session.refused, Some("picker-document-unavailable"));

    // Without Automation nothing can be cited, and the button asks for it.
    let (mut desk, _) = opened(None, PickerDocument::NeedsAutomation {});
    desk.settle();
    let scene = serde_json::to_string(&desk.session.scene(None, false, "APA", &[])).unwrap();
    assert!(scene.contains("allow-word"), "{scene}");

    // In a header or a text box, opening the picker again there would say the same.
    let (desk, _) = opened(None, PickerDocument::Outside {});
    assert_eq!(desk.session.refused, Some("word-pane-action-selection"));

    // Any other unreadable document stays refused.
    let (desk, _) = opened(None, PickerDocument::Unavailable {});
    assert_eq!(desk.session.refused, Some("picker-document-unavailable"));
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn word_restyle_is_bound_to_the_app_and_a_named_csl_style() {
    use ibis_core::contract::picker::PickerActionId::*;
    let mut desk = Desk::new(LIBRARY);
    assert!(desk.session.word_format(WordRefresh).is_none());
    let mut front = desk.session.known.front.clone();
    front.app = Some(app("com.microsoft.Word"));
    desk.input(Input::Front(front.clone()));
    assert_eq!(desk.session.word_format(WordRestyle), Some(Some("apa".into())));
    assert_eq!(desk.session.word_format(WordRefresh), Some(None));
    front.format = Some("pandoc".into());
    desk.input(Input::Front(front));
    assert_eq!(desk.session.word_format(WordRestyle), None);
}

// The document's style is shown and kept for citations. Only Restyle Document
// offers another one, and it goes to the document, never to a citation.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_word_document_with_a_style_can_be_restyled_from_the_picker() {
    use ibis_core::contract::picker::PickerActionId::WordRestyle;
    use ibis_core::contract::picking::PickerTask;
    let mut desk = Desk::new(LIBRARY);
    desk.session.fixed_style = true;
    over_an_app(&mut desk, |front| {
        front.app = Some(app("com.microsoft.Word"));
    });
    assert!(desk.session.restyles());
    desk.press(Press::Style(Some("ieee".into())));
    assert!(
        matches!(&desk.tasks[..], [PickerTask::Word { change: None, command: WordRestyle, format: Some(style) }] if style == "ieee")
    );
    assert_eq!(desk.session.current_style(), Some("apa"));
    // A format that is no CSL style can't be a document's.
    desk.press(Press::Style(Some("pandoc".into())));
    assert_eq!(desk.tasks.len(), 1);
    over_an_app(&mut desk, |front| front.writer = true);
    desk.press(Press::Style(Some("ieee".into())));
    assert_eq!(desk.tasks.len(), 1);
}

#[test]
fn choosing_one_key_does_not_excuse_a_missing_key_in_an_earlier_part() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("@atlas @nobody2020");
    desk.press(Press::Move(1));
    let both = desk.search("@atlas @nobody2020; tide");
    assert!(both.status.iter().any(|s| s.text.contains("nobody2020")));
    assert!(both.shown.offer.is_none());
    desk.press(Press::Cite(Way::Main));
    assert!(desk.session.sent().is_none());
    assert!(desk.search("@atlas; tide").shown.offer.is_some());
}

#[test]
fn a_lost_editor_answer_does_not_offer_to_send_to_the_spent_request() {
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |front| front.editor = true);
    desk.search("atlas");
    desk.press(Press::Cite(Way::Main));
    receipt(&mut desk, Outcome::Unknown);
    let scene = desk.session.scene(None, false, "APA", &[]);
    assert_eq!(scene.says[0].buttons, ["arrived"]);
    assert_eq!(desk.orders.len(), 1);
}

#[test]
fn a_project_notice_never_precedes_the_refusal_of_a_new_copy() {
    use ibis_core::contract::picker::{ProjectOpenReference, ProjectReferenceAction, ProjectReferenceDecision};
    let mut desk = Desk::new(LIBRARY);
    over_an_app(&mut desk, |_| {});
    desk.search("atlas");
    desk.session.project_problem = Some(ProjectOpenReference {
        id: ibis_core::contract::Fingerprint::of_bytes(b"project"),
        title: "Atlas".into(),
        text: "Previous conflict".into(),
        actions: vec![ProjectReferenceAction {
            decision: ProjectReferenceDecision::Dismiss,
            label: "Dismiss".into(),
        }],
    });
    desk.press(Press::Cite(Way::Copy));
    assert!(desk.session.scene(None, false, "APA", &[]).says.is_empty());
    receipt(
        &mut desk,
        Outcome::NotWritten(crate::picker::details::not_taken("Conflicting key")),
    );
    let scene = desk.session.scene(None, false, "APA", &[]);
    assert_eq!(scene.says[0].text, "Conflicting key");
    assert_eq!(scene.says[1].text, "Previous conflict");
    assert_eq!(scene.says[1].buttons, ["project-0"]);
}

#[test]
fn a_copy_of_a_pasted_paper_takes_the_first_ones_place() {
    let mut desk = Desk::new(
        "@article{ours, title={Quartz Atlas}, author={Vale, Mira}, year={2021}, doi={10.5555/atlas}}
        @article{theirs, title={Quartz Atlas}, author={Vale, Mira}, year={2021}, doi={10.5555/atlas}}
        @article{tides, title={Tide Tables}, author={Lind, Bo}, year={2018}, doi={10.5555/tides}}",
    );
    let shown = desk.search("10.5555/atlas\n10.5555/tides");
    let listed: Vec<_> = shown.shown.picks.iter().map(|pick| pick.row.id.clone()).collect();
    assert_eq!(listed, ["ours", "theirs", "tides"].map(|key| desk.item(key)));
    let cited = |desk: &Desk| keys(&desk.session.citation()).join(" ");
    assert_eq!(cited(&desk), "ours tides");
    desk.press(Press::Choose(desk.item("theirs")));
    assert_eq!(cited(&desk), "theirs tides");
    // Taken out, the paper stays out, and no other copy comes in for it.
    let screen = desk.screen();
    let token = screen.citation.iter().find(|cite| cite.row.id == desk.item("theirs"));
    desk.press(Press::Remove(token.unwrap().token.clone()));
    assert_eq!(cited(&desk), "tides");
    desk.press(Press::Choose(desk.item("tides")));
    assert_eq!(cited(&desk), "tides");
    desk.search("10.5555/tides\n10.5555/atlas");
    let added = desk.press(Press::AddRow(2));
    assert_eq!(added.shown.added.len(), 2);
    assert_eq!(cited(&desk), "tides theirs");
}

#[test]
fn undo_keeps_a_cleared_page_cleared_until_its_own_words_change() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas");
    let shelf = desk.press(Press::Add);
    let atlas = shelf.shown.added[0];
    let shown = desk.search("see atlas, p. 4");
    assert_eq!(page(&shown.citation[0]), Some("4"));
    desk.press(Press::OpenDetails(Token::Added(atlas)));
    use ibis_core::contract::picker::PickerDetailControl::{LocatorValue, Prefix};
    for control in [LocatorValue, Prefix] {
        desk.press(Press::ChangeDetails(
            Token::Added(atlas),
            control,
            ibis_core::contract::LocatorTerm::Page,
            Default::default(),
        ));
    }
    desk.press(Press::Remove(Token::Added(atlas)));
    desk.search("see atlas, p. 4; census");
    let back = desk.press(Press::Undo);
    let cite = back
        .citation
        .iter()
        .find(|cite| cite.occurrence() == Some(atlas))
        .unwrap();
    assert_eq!((page(cite), &cite.details.prefix), (None, &None));
    let typed = desk.search("see atlas, p. 5; census");
    let cite = typed
        .citation
        .iter()
        .find(|cite| cite.occurrence() == Some(atlas))
        .unwrap();
    assert_eq!(page(cite), Some("5"));
}

#[test]
fn a_search_without_a_match_keeps_the_button_and_says_how_to_cite_the_chosen() {
    let mut desk = Desk::new(LIBRARY);
    desk.search("atlas; tide");
    desk.press(Press::Add);
    desk.search("zzqx");
    let scene = desk.session.scene(None, false, "APA", &[]);
    assert_eq!(scene.main.as_deref(), Some("cite"));
    let button = scene.buttons.iter().find(|b| b.id == "cite").unwrap();
    assert!(button.off.as_deref().unwrap().contains('2'));
    let press = desk.session.resolve(
        scene.number,
        ibis_core::contract::picking::PickerTouch::Button {
            id: "cite".into(),
            on: None,
        },
    );
    desk.press_on(scene.number, press);
    assert!(desk.orders.is_empty());
    desk.search("");
    let scene = desk.session.scene(None, false, "APA", &[]);
    assert!(scene.buttons.iter().any(|b| b.id == "cite" && b.off.is_none()));
    desk.press(Press::Cite(Way::Main));
    assert_eq!(desk.orders.len(), 1);
}
