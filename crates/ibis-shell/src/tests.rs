#![allow(clippy::expect_used)]

use super::*;
use ibis_core::contract::LibraryId;
use ibis_core::contract::picker::{PickerAction, PickerPreviewResult, PickerScreen};

fn item(key: &str) -> ItemRef {
    ItemRef {
        library: LibraryId::new("invented").expect("fixture library"),
        key: key.into(),
    }
}

fn state(revision: u64, query: &str, decided: bool) -> Box<PickerState> {
    Box::new(PickerState {
        revision,
        query: query.into(),
        screen: PickerScreen {
            actions: vec![PickerAction {
                id: PickerActionId::Copy,
                label: "Copy".into(),
                group: None,
                enabled: true,
                refusal: None,
                macos_key: None,
            }],
            empty: None,
            search_prompt: None,
            format_context: None,
            format_owner: None,
            remembered_format_owner: None,
            format_name: String::new(),
            format_accessibility_label: String::new(),
            bar_title: String::new(),
            bar_short_title: String::new(),
            copy_short_title: String::new(),
            paste: false,
        },
        resumed: None,
        notice: None,
        sections: Vec::new(),
        count_label: None,
        highlight: Some(item("lanterns")),
        reads_as: None,
        citation: Vec::new(),
        citation_decided: decided,
        keep_order: false,
        can_keep_order: false,
        can_undo: false,
        format_scope: None,
        format: None,
        format_held: false,
        forms: Vec::new(),
        preview: Some(PickerPreviewResult {
            ticket: "invented-ticket".into(),
            content_hash: "invented-hash".into(),
            text: "Lanterns".into(),
            display: Default::default(),
            warnings: Vec::new(),
            problem: None,
        }),
        status: Vec::new(),
    })
}

fn ready() -> Session {
    Session {
        phase: Some(Phase::Idle),
        ..Session::default()
    }
}

fn typing(query: &str) -> Event {
    Event::Input(Input::Intent(PickerIntent::Type { query: query.into() }))
}

fn enter(query: &str, seen: Option<ItemRef>) -> Event {
    Event::Input(Input::Return {
        query: query.into(),
        seen,
        paste: false,
        delivery: DeliveryId::try_from("0123456789abcdef0123456789abcdef".to_owned()).expect("fixture delivery"),
    })
}

fn turn(actions: &[Action]) -> Token {
    match actions.last().expect("turn action") {
        Action::Act(token, _) => *token,
        _ => unreachable!("expected an intent"),
    }
}

#[test]
fn early_return_delivers_only_a_decided_or_shown_row() {
    for (decided, seen, expected) in [
        (true, None, true),
        (false, None, false),
        (false, Some(item("another")), false),
        (false, Some(item("lanterns")), true),
    ] {
        let mut session = ready();
        let search = turn(&session.advance(typing("lanterns")));
        assert!(session.advance(enter("lanterns", seen)).is_empty());
        let actions = session.advance(Event::State(search, state(1, "lanterns", decided)));
        assert!(matches!(actions.first(), Some(Action::View(View::State(_)))));
        assert_eq!(matches!(actions.last(), Some(Action::Deliver(..))), expected);
        assert!(
            session
                .advance(Event::State(search, state(2, "lanterns", true)))
                .is_empty()
        );
    }
}

#[test]
fn early_return_is_cancelled_by_new_input_and_typing_coalesces() {
    let mut session = ready();
    let first = turn(&session.advance(typing("l")));
    assert!(session.advance(enter("l", None)).is_empty());
    assert!(session.advance(typing("la")).is_empty());
    assert!(session.advance(typing("lanterns")).is_empty());
    let actions = session.advance(Event::State(first, state(1, "l", true)));
    assert!(matches!(&actions[..], [Action::Act(_, PickerIntent::Type { query })] if query == "lanterns"));
    let newest = turn(&actions);
    let actions = session.advance(Event::State(newest, state(2, "lanterns", true)));
    assert!(matches!(&actions[..], [Action::View(View::State(_))]));
}

#[test]
fn a_stale_revision_cannot_supply_a_delivery_ticket() {
    let mut session = ready();
    let first = turn(&session.advance(typing("lanterns")));
    let _ = session.advance(Event::State(first, state(2, "lanterns", true)));
    let next = turn(&session.advance(typing("lanterns")));
    let _ = session.advance(enter("lanterns", None));
    assert!(
        session
            .advance(Event::State(next, state(1, "lanterns", true)))
            .is_empty()
    );
    assert!(session.advance(enter("lanterns", None)).is_empty());
}

#[test]
fn delivery_waits_for_native_effect_and_acknowledgement() {
    for copied in [false, true] {
        let mut session = ready();
        let first = turn(&session.advance(typing("lanterns")));
        let _ = session.advance(Event::State(first, state(1, "lanterns", true)));
        let actions = session.advance(enter("lanterns", None));
        let [Action::Deliver(token, request)] = &actions[..] else {
            unreachable!("delivery request")
        };
        let token = *token;
        assert_eq!(request.ticket, "invented-ticket");
        assert!(session.advance(Event::Written(token, true)).is_empty());
        let grant = || PickerDeliverResult {
            text: "Lanterns".into(),
            html: None,
            rtf: None,
            paste: false,
        };
        assert!(
            matches!(&session.advance(Event::Granted(token, grant()))[..], [Action::Write(active, _)] if *active == token)
        );
        assert!(session.advance(Event::Granted(token, grant())).is_empty());
        assert!(session.advance(enter("lanterns", None)).is_empty());
        assert!(
            matches!(&session.advance(Event::Written(token, copied))[..], [Action::Acknowledge(active, result)] if *active == token && *result == copied)
        );
        assert!(session.advance(Event::Written(token, copied)).is_empty());
        assert!(matches!(&session.advance(Event::Acknowledged(token))[..], [
            Action::View(View::DeliveryFinished { copied: result }),
            Action::Act(_, PickerIntent::Type { query }),
        ] if *result == copied && query == if copied { "" } else { "lanterns" }));
    }
}

#[test]
fn reconnect_resumes_the_opening_and_discards_queued_and_in_flight_work() {
    let mut session = Session::default();
    let actions = session.advance(Event::Input(Input::Open(PickerOpenRequest {
        file: None,
        app: Some("org.example.Writer".into()),
        identity: None,
        site: None,
        language: Default::default(),
        resume: false,
        reload: true,
    })));
    let [Action::Connect(link)] = actions[..] else {
        unreachable!("connect action")
    };
    assert!(matches!(session.advance(Event::Connected(link))[..], [Action::Handshake(active)] if active == link));
    let actions = session.advance(Event::Handshaken(link));
    assert!(matches!(&actions[..], [Action::Open(_, request)] if request.reload && !request.resume));

    let _ = session.advance(typing("lanterns"));
    let _ = session.advance(enter("lanterns", None));
    let actions = session.advance(Event::Disconnected(link));
    let [
        Action::Disconnect(_),
        Action::View(View::Disconnected),
        Action::Connect(new_link),
    ] = actions[..]
    else {
        unreachable!("recovery actions")
    };
    assert!(session.queue.is_empty());
    assert!(session.pending_return.is_none());
    assert!(session.advance(Event::Handshaken(link)).is_empty());
    let _ = session.advance(Event::Connected(new_link));
    let actions = session.advance(Event::Handshaken(new_link));
    assert!(matches!(&actions[..], [Action::Open(_, request)]
        if request.resume && !request.reload && request.app.as_deref() == Some("org.example.Writer")));
}

#[test]
fn reconnect_does_not_repeat_a_write_when_the_ack_is_lost() {
    let link = Token(1);
    let mut session = Session {
        serial: 1,
        link: Some(link),
        ..ready()
    };
    let first = turn(&session.advance(typing("lanterns")));
    let _ = session.advance(Event::State(first, state(1, "lanterns", true)));
    let actions = session.advance(enter("lanterns", None));
    let [Action::Deliver(token, _)] = &actions[..] else {
        unreachable!("delivery request")
    };
    let token = *token;
    let _ = session.advance(Event::Granted(
        token,
        PickerDeliverResult {
            text: "Lanterns".into(),
            html: None,
            rtf: None,
            paste: false,
        },
    ));
    let _ = session.advance(Event::Written(token, true));
    assert!(matches!(
        &session.advance(Event::Disconnected(link))[..],
        [
            Action::View(View::DeliveryFinished { copied: true }),
            Action::Disconnect(_),
            Action::View(View::Disconnected),
        ]
    ));
    assert!(session.advance(Event::Written(token, true)).is_empty());
    assert!(session.advance(Event::Acknowledged(token)).is_empty());
}

#[test]
fn settled_return_uses_the_highlight_actually_shown() {
    let mut session = ready();
    let search = turn(&session.advance(typing("lanterns")));
    let _ = session.advance(Event::State(search, state(1, "lanterns", false)));
    assert!(session.advance(enter("lanterns", Some(item("another")))).is_empty());
    assert!(matches!(
        &session.advance(enter("lanterns", Some(item("lanterns"))))[..],
        [Action::Deliver(..)]
    ));
}

#[test]
fn correcting_queued_details_preserves_other_references() {
    use ibis_core::contract::{Locator, LocatorTerm};
    let mut session = ready();
    let details = |key: &str, page: &str| {
        Event::Input(Input::Intent(PickerIntent::Details {
            item: item(key),
            details: ibis_core::contract::picker::PickerDetails {
                locator: Some(Locator {
                    term: LocatorTerm::Page,
                    value: page.into(),
                }),
                ..Default::default()
            },
        }))
    };
    let first = turn(&session.advance(details("lanterns", "1")));
    let _ = session.advance(details("lanterns", "12"));
    let _ = session.advance(details("lanterns", "1"));
    let _ = session.advance(details("another", "3"));
    let actions = session.advance(Event::State(first, state(1, "", true)));
    assert!(
        matches!(&actions[..], [Action::Act(_, PickerIntent::Details { item, details })]
        if item.key == "lanterns" && details.locator.as_ref().is_some_and(|locator| locator.value == "1"))
    );
    let second = turn(&actions);
    let actions = session.advance(Event::State(second, state(2, "", true)));
    assert!(matches!(&actions[..], [Action::Act(_, PickerIntent::Details { item, .. })] if item.key == "another"));
}
