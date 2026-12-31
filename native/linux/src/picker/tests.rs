use super::*;
use crate::preview_options;
use ibis_core::contract::citation::{DisplayNode, DisplayRun};
use ibis_core::contract::picker::PickerPeek;
#[test]
fn the_launcher_keeps_close_on_the_side_the_desktop_chose() {
    assert_eq!(only_close("close,minimize,maximize:appmenu"), "close:");
    assert_eq!(only_close("appmenu:minimize,maximize,close"), ":close");
    assert_eq!(only_close(""), ":close");
}

#[test]
fn preview_keeps_the_explicit_library_with_the_page() {
    let args = ["--file", "/tmp/invented.bib", "--page", "xiv"].map(std::ffi::OsString::from);
    let options = preview_options(&args).unwrap();
    assert_eq!(options.library.as_deref(), Some("/tmp/invented.bib"));
    assert_eq!(options.page.as_deref(), Some("xiv"));
    assert!(preview_options(&args[..3]).is_none());
}

#[test]
fn rich_preview_marks_styled_runs_and_escapes_text() {
    let run = |text: &str, italic| DisplayRun {
        text: text.to_owned(),
        italic,
        ..DisplayRun::default()
    };
    let display = DisplayTree {
        nodes: vec![DisplayNode {
            item: Some(0),
            content: vec![
                run("Reed & Vale, ", false),
                run("Maps <new>", true),
                run(", 2025", false),
            ],
            blocks: Vec::new(),
        }],
    };
    assert_eq!(
        display_markup(&display, "Reed & Vale, Maps <new>, 2025").as_deref(),
        Some("Reed &amp; Vale, <i>Maps &lt;new&gt;</i>, 2025")
    );
    assert_eq!(display_markup(&display, "different text"), None);
    let plain = DisplayTree {
        nodes: vec![DisplayNode {
            item: None,
            content: vec![run("(Reed, 2025)", false)],
            blocks: Vec::new(),
        }],
    };
    assert_eq!(display_markup(&plain, "(Reed, 2025)"), None);
}

fn invented_row(date: &str) -> Row {
    serde_json::from_value(serde_json::json!({
        "id": { "library": "invented", "key": "lanterns" },
        "cite": "0".repeat(64),
        "title": "Lantern gardens",
        "authors": ["Imani Vale"],
        "first_author": "Vale",
        "author_count": 1,
        "year": null,
        "date_text": date,
        "journal": null,
        "item_type": null,
        "kind": "article",
        "kind_label": "Article",
        "citation_key": "lanterns",
        "full_byline": format!("Imani Vale · {date}"),
        "bylines": ["Imani Vale"],
        "line_parts": [],
        "match_reasons": [],
    }))
    .unwrap()
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn row_keeps_the_literal_date_in_its_byline_and_tooltip() {
    let date = "The first week of spring in the year the imaginary city opened its lantern gardens";
    let mut reference = invented_row(date);
    reference.title = "A very long title about the lantern gardens ".repeat(5);
    let about = "Paper lanterns attract moths.";
    reference.about = Some(about.into());
    let (large, _) = reference_row(&reference, None, None, false, Density::Large);
    assert!(large.tooltip_text().unwrap().contains(about));
    let (row, trailing) = reference_row(&reference, None, None, false, Density::Medium);
    assert!(!row.tooltip_text().unwrap().contains(about));
    assert!(trailing.first_child().is_none());
    let content = row.child().unwrap();
    let byline = content
        .first_child()
        .unwrap()
        .first_child()
        .unwrap()
        .next_sibling()
        .and_downcast::<gtk::Label>()
        .unwrap();
    let title = byline.prev_sibling().and_downcast::<gtk::Label>().unwrap();
    assert_eq!(title.lines(), 2);
    assert_eq!(title.ellipsize(), gtk::pango::EllipsizeMode::End);
    assert!(row.tooltip_text().unwrap().contains(&reference.title));
    let height = |width| byline.measure(gtk::Orientation::Vertical, width).1;
    assert_eq!(height(160), height(680));
    assert_eq!(byline.text(), format!("Imani Vale · {date}"));
    assert!(row.tooltip_text().is_some_and(|text| text.contains(date)));
    assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn command_buttons_show_the_assigned_shortcut() {
    let PickerWindow { window, picker } = window("PickerKeys");
    let mut drawn = scene(1, 0);
    let why = word("picker-native-select-reference");
    drawn.buttons[0].off = Some(why.clone());
    let disabled = picker.button(&drawn, "Send", None).unwrap();
    assert_eq!(disabled.tooltip_text().as_deref(), Some(why.as_str()));
    drawn.buttons[0].off = None;
    for (binding, label) in [
        ("Escape", "Escape"),
        ("Control+Shift+f", "Shift+Ctrl+F"),
        ("Control+Shift+o", "Shift+Ctrl+O"),
        ("Control+r", "Ctrl+R"),
        ("Control+,", "Ctrl+,"),
        ("Control++", "Ctrl++"),
    ] {
        drawn.buttons[0].keys = vec![Binding::parse(binding).unwrap().chord()];
        let row = picker.button(&drawn, "Send", None).unwrap();
        let shortcut = row.child().unwrap().last_child().and_downcast::<gtk::Label>().unwrap();
        assert_eq!(shortcut.text(), label);
        assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
    }
    window.destroy();
}

fn scene(number: u64, count: usize) -> PickerScene {
    use ibis_core::contract::picker::{PickerKeyChord, PickerSection};
    let button = |id: &str, modifiers| PickerButton {
        id: id.to_owned(),
        label: id.to_owned(),
        short: None,
        symbol: None,
        description: None,
        keys: vec![PickerKeyChord {
            key: "Return".into(),
            modifiers,
        }],
        checked: None,
        off: None,
        repeats: true,
    };
    use ibis_core::contract::picker::KeyModifier::{Alt, Shift};
    PickerScene {
        pane: None,
        opening: 8,
        number,
        field: PickerFieldText {
            prompt: "Find a lantern".into(),
            typed: 0,
            set: None,
        },
        sections: vec![PickerSection {
            word: None,
            more: None,
            title: None,
            kind: ibis_core::contract::picker::PickerSectionKind::Best,
            heading: false,
            rows: vec![invented_row("2026"); count],
        }],
        marked: count.checked_sub(1),
        row_menus: vec![],
        count: None,
        searching: false,
        empty: None,
        hint: None,
        filters: vec![],
        clue: None,
        citation: Some(PickerCitationLine {
            references: vec![],
            text: Some("(Vale 2026)".into()),
            display: None,
            writing: false,
            add_page: None,
            replaces: None,
            left_out: None,
            count: None,
        }),
        format: "Lantern".into(),
        format_button: None,
        search_tools: vec![],
        says: vec![],
        panel: None,
        peek: None,
        buttons: vec![
            button("Send", vec![]),
            button("Keep", vec![Shift]),
            button("Take", vec![Alt]),
        ],
        shortcuts: vec![],
        main: Some("Send".into()),
        footer: vec![],
        stays: false,
        size: PickerSize::default(),
        text_size: TextSize::Default,
        library: None,
        tour_step: None,
        announcement: None,
    }
}

fn settle() {
    let wait = glib::MainLoop::new(None, false);
    let done = wait.clone();
    glib::timeout_add_local_once(Duration::from_millis(150), move || done.quit());
    wait.run();
}

pub(super) fn new_window(id: &str) -> PickerWindow {
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id(id)
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    Picker::new_window(&app, None)
}

/// What the picker sent, without what Quit waits for.
struct Sent(tokio::sync::mpsc::UnboundedReceiver<super::connection::Queued>);
impl Sent {
    fn try_recv(&mut self) -> Result<Message, tokio::sync::mpsc::error::TryRecvError> {
        self.0.try_recv().map(|(message, _)| message)
    }
}

fn recording(name: &str) -> (adw::ApplicationWindow, Rc<Picker>, Sent) {
    let PickerWindow { window, picker } = window(name);
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    picker.sender.replace(Some(tx));
    (window, picker, Sent(rx))
}

fn window(name: &str) -> PickerWindow {
    let window = new_window(&format!("org.ibiscite.Test.{name}"));
    window.picker.opening.set(Some(8));
    window
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_click_finishing_after_a_redraw_names_its_own_scene() {
    let (window, picker, mut rx) = recording("PickerClick");
    picker.draw(Arc::new(scene(1, 1)));
    window.present();
    settle();
    let tap = |widget: &gtk::Widget| {
        widget
            .observe_controllers()
            .iter::<glib::Object>()
            .filter_map(|c| c.ok()?.downcast::<gtk::GestureClick>().ok())
            .find(|c| c.propagation_phase() == gtk::PropagationPhase::Capture)
            .unwrap()
    };
    let original = picker.results.row_at_index(0).unwrap();
    let button = picker.footer.last_child().and_downcast::<gtk::Button>().unwrap();
    let pointer = tap(picker.results.upcast_ref());
    let y = f64::from(original.compute_bounds(&picker.results).unwrap().y()) + 5.;
    let count = picker.clipboard_changes.get();
    pointer.emit_by_name::<()>("pressed", &[&1, &5., &y]);
    tap(button.upcast_ref()).emit_by_name::<()>("pressed", &[&1, &5., &5.]);
    picker.search.clipboard().emit_by_name::<()>("changed", &[]);
    let mut next = scene(2, 2);
    next.marked = Some(0);
    picker.draw(Arc::new(next));
    picker.draw(Arc::new(scene(1, 1)));
    settle();
    assert_eq!(picker.results.row_at_index(0).unwrap(), original);
    pointer.emit_by_name::<()>("released", &[&1, &5., &y]);
    assert!(
        matches!(rx.try_recv(),Ok(Message::Press(PickerPress{opening:8,scene:1,clipboard_guard:Some(n),what:PickerTouch::Row{row:0}})) if n==count)
    );
    button.emit_clicked();
    assert!(
        matches!(rx.try_recv(),Ok(Message::Press(PickerPress{opening:8,scene:1,clipboard_guard:Some(n),what:PickerTouch::Button{id,on:None}})) if id=="Send" && n==count)
    );
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            opening: 8, scene: 1, clipboard_guard: Some(n),
            what: PickerTouch::Used {button: Some(id), mouse: true},
        })) if id == "Send" && n == count
    ));
    pointer.emit_by_name::<()>("pressed", &[&1, &5., &y]);
    pointer.emit_by_name::<()>("released", &[&1, &5., &y]);
    let Ok(Message::Press(press)) = rx.try_recv() else {
        panic!("missing second click")
    };
    assert_eq!(press.scene, 2);
    assert_eq!(press.what, PickerTouch::Row { row: 0 });
    assert!(press.clipboard_guard.is_some_and(|later| later > count));
    // The earlier click's work can wait behind the newer press. The
    // clipboard changed between them, so the earlier copy must fail.
    let copy = PickerTaskNews {
        opening: 8,
        id: DeliveryId::try_from("b".repeat(32)).unwrap(),
        clipboard_guard: Some(count),
        task: PickerTask::Copy {
            text: "Lanterns".into(),
            html: None,
            rtf: None,
        },
    };
    glib::MainContext::default().block_on(picker.task(&copy));
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Done(PickerDone {
            outcome: PickerOutcome::Failed {},
            ..
        }))
    ));
    let plain = gdk::ModifierType::empty();
    for (code, mods, id) in [
        (36, plain, "Send"),
        (37, gdk::ModifierType::SHIFT_MASK, "Keep"),
        (38, gdk::ModifierType::ALT_MASK, "Take"),
    ] {
        for _ in 0..2 {
            let _ = picker.key(gdk::Key::Return, code, mods);
        }
        assert!(
            matches!(rx.try_recv(),Ok(Message::Press(PickerPress{opening:8,scene:2,what:PickerTouch::Button{id:pressed,on:None},..})) if pressed==id)
        );
        if !mods.is_empty() {
            assert!(matches!(
                rx.try_recv(),
                Ok(Message::Press(PickerPress {
                    opening: 8, scene: 2,
                    what: PickerTouch::Used {button: Some(pressed), mouse: false}, ..
                })) if pressed == id
            ));
        }
        assert!(rx.try_recv().is_err());
    }
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn dragging_from_the_list_and_citation_uses_the_drawing_at_pointer_down() {
    let (window, picker, mut rx) = recording("PickerDrag");
    picker.draw(Arc::new(scene(1, 2)));
    window.present();
    settle();
    let drag = |widget: &gtk::Widget| {
        widget
            .observe_controllers()
            .iter::<glib::Object>()
            .filter_map(|c| c.ok()?.downcast::<gtk::GestureDrag>().ok())
            .find(|c| c.propagation_phase() == gtk::PropagationPhase::Capture)
            .unwrap()
    };
    let list = drag(picker.results.upcast_ref());
    let row = picker.results.row_at_index(1).unwrap();
    let y = f64::from(row.compute_bounds(&picker.results).unwrap().y()) + 5.;
    list.emit_by_name::<()>("drag-begin", &[&5., &y]);
    list.emit_by_name::<()>("drag-update", &[&1., &1.]);
    assert!(rx.try_recv().is_err());
    list.emit_by_name::<()>("drag-update", &[&90., &0.]);
    list.emit_by_name::<()>("drag-update", &[&110., &0.]);
    let Ok(Message::Press(PickerPress {
        scene: 1,
        what: PickerTouch::Drag {
            row: Some(1),
            provider: first,
        },
        ..
    })) = rx.try_recv()
    else {
        panic!("a drag must name the row that was there at the start")
    };
    assert!(picker.pending_drag.borrow().is_some());
    picker.draw(Arc::new(scene(2, 1)));
    assert!(picker.pending_drag.borrow().is_none());
    list.emit_by_name::<()>("drag-end", &[&110., &0.]);
    let line = drag(&picker.shelf_home.first_child().unwrap().first_child().unwrap());
    line.emit_by_name::<()>("drag-begin", &[&5., &5.]);
    line.emit_by_name::<()>("drag-update", &[&90., &0.]);
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            scene: 2,
            what: PickerTouch::Drag { row: None, provider },
            ..
        })) if provider != first
    ));
    picker.enter_text("harbor");
    assert!(picker.pending_drag.borrow().is_none());
    assert!(matches!(rx.try_recv(), Ok(Message::Typed { .. })));
    line.emit_by_name::<()>("drag-end", &[&90., &0.]);
    assert!(rx.try_recv().is_err());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_reader_page_goes_once_to_the_first_ready_drawing_of_its_own_opening() {
    let (window, picker, mut rx) = recording("PickerReader");
    picker.draw(Arc::new(scene(6, 1)));
    window.present();
    settle();
    let page = PickerReaderPage {
        item: invented_row("2026").id,
        attachment: ibis_core::contract::Fingerprint::of_bytes(b"lantern.pdf"),
        page: 17,
        printed: Some("xii".into()),
        typed: Some("611".into()),
        snapshot: ibis_core::contract::Fingerprint::of_bytes(b"lantern library"),
    };
    picker.open_with_page(true, false, Some(page.clone()));
    let Ok(Message::Native(Turn::Open { .. }, request)) = rx.try_recv() else {
        panic!("the reader must open the picker before sending its page")
    };
    picker.begin_opening(9, request);
    picker.draw(Arc::new(scene(7, 1)));
    let mut loading = scene(1, 0);
    loading.opening = 9;
    loading.searching = true;
    picker.draw(Arc::new(loading));
    assert!(rx.try_recv().is_err());
    for number in [2, 3] {
        let mut next = scene(number, 1);
        next.opening = 9;
        picker.draw(Arc::new(next));
    }
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            opening: 9,
            scene: 2,
            what: PickerTouch::Page { page: sent },
            ..
        })) if sent == page
    ));
    assert!(rx.try_recv().is_err());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn typing_and_preedit_survive_a_late_field_assignment() {
    let (window, picker, mut rx) = recording("PickerPreedit");
    let show = |number, after, id| {
        let mut scene = scene(number, 1);
        scene.field.set = Some(PickerSetText {
            id,
            after,
            text: "Vale".into(),
            selected: true,
        });
        picker.draw(Arc::new(scene));
    };
    picker.search.set_text("V");
    assert!(matches!(rx.try_recv(),Ok(Message::Typed{number:1,text}) if text=="V"));
    show(1, 0, 1);
    assert_eq!(picker.search.text(), "V");
    let text = picker.search.delegate().and_downcast::<gtk::Text>().unwrap();
    picker
        .pending_drag
        .replace(Some(("previous".into(), gtk::GestureDrag::new())));
    text.emit_by_name::<()>("preedit-changed", &[&"あ"]);
    assert!(picker.pending_drag.borrow().is_none());
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            what: PickerTouch::Composing {},
            ..
        }))
    ));
    show(2, 1, 2);
    assert_eq!(picker.search.text(), "V");
    text.emit_by_name::<()>("preedit-changed", &[&""]);
    show(3, 1, 2);
    assert_eq!(picker.search.text(), "Vale");
    assert_eq!(picker.search.selection_bounds(), Some((0, 4)));
    picker.search.set_position(2);
    show(4, 1, 2);
    assert_eq!(picker.search.position(), 2);
    assert!(rx.try_recv().is_err());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_late_reply_cannot_announce_results_for_the_next_search() {
    let PickerWindow { window, picker } = window("PickerSpeech");
    let reply = |number, typed| {
        let mut scene = scene(number, 1);
        scene.field.typed = typed;
        scene.announcement = Some(PickerAnnouncement {
            citation: Vec::new(),
            notice: None,
            hint: None,
            results: Some(PickerResultAnnouncement {
                count: Some("1 result".into()),
                selection: Some("Lanterns".into()),
                keep_count: false,
                delay_ms: 40,
            }),
        });
        picker.draw(Arc::new(scene));
    };
    picker.typed.set(2);
    reply(1, 1);
    assert!(picker.cancel_speech().is_none());
    reply(2, 2);
    assert!(picker.cancel_speech().is_some());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn the_first_rows_come_at_once_and_the_rest_after_them() {
    let PickerWindow { window, picker } = window("PickerRest");
    window.present();
    let count = || (0..).take_while(|&i| picker.results.row_at_index(i).is_some()).count();
    let typed = |number, rows| {
        let mut scene = scene(number, rows);
        scene.field.typed = number;
        scene.marked = Some(0);
        scene
    };
    picker.draw(Arc::new(typed(1, 50)));
    assert!((8..50).contains(&count()), "{}", count());
    settle();
    assert_eq!(count(), 50);
    // No row of the search before stays under the new ones.
    let again = |number, marked| {
        let mut scene = typed(number, 50);
        for row in scene.sections.iter_mut().flat_map(|s| &mut s.rows) {
            row.title.push_str(" again");
        }
        scene.marked = Some(marked);
        scene
    };
    picker.draw(Arc::new(again(2, 0)));
    assert!((8..50).contains(&count()), "{}", count());
    // The marked row is there at once, however far down it is.
    picker.draw(Arc::new(again(3, 30)));
    assert_eq!(picker.results.selected_row().map(|row| row.index()), Some(30));
    settle();
    assert_eq!(count(), 50);
    // A shorter list that comes while rows are still being added ends where it should.
    picker.draw(Arc::new(typed(4, 50)));
    picker.draw(Arc::new(typed(5, 3)));
    settle();
    assert_eq!(count(), 3);
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn large_results_fit_four_whole_rows() {
    let PickerWindow { window, picker } = window("PickerRows");
    let settings = window.settings();
    let dpi = settings.gtk_xft_dpi();
    settings.set_gtk_xft_dpi(2 * 96 * 1024);
    picker.fit_frame();
    let mut large = scene(1, 10);
    large.marked = Some(0);
    picker.draw(Arc::new(large));
    settle();
    for i in 0..10 {
        picker.results.row_at_index(i).unwrap().set_height_request(109);
    }
    window.present();
    let until = Instant::now() + Duration::from_secs(2);
    let view = picker.results.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
    // Large type gets room for at least four whole rows. The viewport
    // must still end on a row boundary if it has room for more.
    let fits = || {
        let bottom = |i| {
            let row = picker.results.row_at_index(i).unwrap();
            row.compute_bounds(&view)
                .filter(|r| r.height() > 0.)
                .map(|r| r.y() + r.height())
        };
        bottom(3).is_some_and(|edge| edge <= view.height() as f32)
            && (3..10).any(|i| bottom(i) == Some(view.height() as f32))
    };
    while !fits() && Instant::now() < until {
        glib::MainContext::default().iteration(false);
    }
    let whole = fits();
    settings.set_gtk_xft_dpi(dpi);
    assert!(whole, "viewport {}", view.height());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn the_list_scrolls_inside_the_same_frame_as_results_change() {
    let PickerWindow { window, picker } = window("PickerSize");
    picker.fit_frame();
    window.present();
    let layout = || {
        picker.fit_frame();
        settle();
        let footer = picker.footer.compute_bounds(&window).unwrap();
        (window.width(), window.height(), footer.y(), footer.height())
    };
    picker.draw(Arc::new(scene(1, 0)));
    let empty = layout();
    picker.search.set_text("lanterns");
    picker.draw(Arc::new(scene(2, 1)));
    assert_eq!(layout(), empty);
    picker.draw(Arc::new(scene(3, 12)));
    settle();
    for i in 0..12 {
        picker.results.row_at_index(i).unwrap().set_height_request(109);
    }
    assert_eq!(layout(), empty);
    let last = picker.results.row_at_index(11).unwrap();
    picker.results.select_row(Some(&last));
    picker.reveal_row(&last);
    assert_eq!(layout(), empty);
    let view = picker.results.ancestor(gtk::ScrolledWindow::static_type()).unwrap();
    let bounds = last.compute_bounds(&view).unwrap();
    assert!(bounds.y() >= 0. && bounds.y() + bounds.height() <= view.height() as f32);
    assert!(picker.results.adjustment().unwrap().value() > 0.);
    window.set_default_size(empty.0, empty.1 - layout_tokens::PICKER_ROW_MEDIUM as i32);
    let smaller = layout();
    assert!(smaller.1 < empty.1 && picker.footer.is_mapped());
    picker.draw(Arc::new(scene(4, 0)));
    assert_eq!(layout(), smaller);
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_message_comes_and_goes_without_moving_the_search_or_the_citation() {
    let PickerWindow { window, picker } = window("PickerFrame");
    picker.draw(Arc::new(scene(1, 1)));
    window.present();
    let places = || {
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until {
            glib::MainContext::default().iteration(false);
        }
        [
            picker.search.upcast_ref::<gtk::Widget>(),
            picker.shelf_home.upcast_ref(),
        ]
        .map(|part| {
            let bounds = part.compute_bounds(&window).expect("a part of the window");
            (bounds.y(), bounds.height())
        })
    };
    let quiet = places();
    assert!(quiet[1].0 > quiet[0].0, "the citation is under the search");
    let mut changed = scene(2, 1);
    changed.announcement = Some(PickerAnnouncement {
        citation: Vec::new(),
        notice: Some("One invented message".into()),
        hint: None,
        results: None,
    });
    changed.says.push(PickerSay {
        outside: None,
        id: 1,
        text: "One invented message".into(),
        kind: PickerSayKind::Done,
        buttons: vec![],
        close: None,
    });
    picker.draw(Arc::new(changed));
    assert_eq!(places(), quiet);
    picker.draw(Arc::new(scene(3, 1)));
    assert_eq!(places(), quiet);
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn commands_pressed_while_reopening_use_the_new_scene_once() {
    let (window, picker, mut rx) = recording("ReopenCommands");
    let commands = |opening, number| {
        let mut drawn = scene(number, 1);
        drawn.opening = opening;
        let mut menu = drawn.buttons[0].clone();
        menu.id = "cmd-Actions".into();
        menu.keys = vec![Binding::parse("Control+k").unwrap().chord()];
        drawn.buttons.push(menu);
        Arc::new(drawn)
    };
    picker.draw(commands(8, 1));
    window.present();
    settle();
    picker.opening.set(None);
    assert!(picker.key(gdk::Key::k, 45, gdk::ModifierType::CONTROL_MASK).is_stop());
    picker.opening.set(Some(9));
    picker.draw(commands(9, 2));
    picker.draw(commands(9, 3));
    let buttons = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|message| match message {
            Message::Press(PickerPress {
                opening,
                scene,
                what: PickerTouch::Button { id, .. },
                ..
            }) => Some((opening, scene, id)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(buttons, [(9, 2, "cmd-Actions".to_owned())]);
    picker.opening.set(Some(10));
    let _ = picker.key(gdk::Key::Return, 36, gdk::ModifierType::empty());
    assert!(picker.commands_on_open.get().is_none());
    assert!(rx.try_recv().is_err());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn return_during_menu_filtering_keeps_the_drawn_command_once() {
    let (window, picker, mut rx) = recording("MenuReturn");
    window.present();
    let show = |number, filter: &str, id: &str| {
        let mut drawn = scene(number, 1);
        drawn.main = Some(id.into());
        drawn.panel = Some(PickerPanel::Menu {
            title: "Lanterns".into(),
            about: None,
            filter: filter.into(),
            preview: None,
            marked: Some(id.into()),
            groups: vec![PickerButtonGroup {
                label: None,
                buttons: vec![id.into()],
            }],
        });
        picker.draw(Arc::new(drawn));
    };
    show(1, "se", "Send");
    picker.filter.set_text("send");
    let press = |code| picker.key(gdk::Key::Return, code, gdk::ModifierType::empty());
    assert!(press(36).is_stop());
    assert!(press(36).is_stop());
    show(2, "sen", "Send");
    show(3, "send", "Send");
    show(4, "send", "Send");
    picker.filter.set_text("keep");
    assert!(press(37).is_stop());
    show(5, "keep", "Keep");
    let pressed = std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|message| match message {
            Message::Press(PickerPress {
                scene,
                what: PickerTouch::Button { id, .. },
                ..
            }) => Some((scene, id)),
            _ => None,
        })
        .collect::<Vec<_>>();
    window.destroy();
    assert_eq!(pressed, [(3, "Send".to_owned())]);
}

#[test]
fn return_variants_use_the_drawn_buttons_once_even_if_marked_repeatable() {
    use key_presses::{Shortcut, shortcut};
    let first = scene(7, 2);
    let at = Drawn {
        connection: None,
        opening: first.opening,
        scene: first.number,
        clipboard: 0,
    };
    for (mods, id) in [
        (gdk::ModifierType::empty(), "Send"),
        (gdk::ModifierType::SHIFT_MASK, "Keep"),
        (gdk::ModifierType::ALT_MASK, "Take"),
    ] {
        for key in [gdk::Key::Return, gdk::Key::KP_Enter] {
            let Some(Shortcut::Button(button)) = shortcut(&first, key, mods, false) else {
                panic!("missing button")
            };
            let mut redraw = scene(8, 1);
            redraw.buttons.clear();
            assert!(matches!(shortcut(&redraw, key, mods, true), Some(Shortcut::Consume)));
            assert_eq!(
                at.press(PickerTouch::Button {
                    id: button.into(),
                    on: None
                }),
                PickerPress {
                    opening: 8,
                    scene: 7,
                    clipboard_guard: Some(0),
                    what: PickerTouch::Button {
                        id: id.into(),
                        on: None
                    }
                }
            );
        }
    }
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_repeated_task_closes_only_once_and_answers_once() {
    let (window, picker, mut rx) = recording("PickerTask");
    picker.draw(Arc::new(scene(1, 1)));
    let task = PickerTaskNews {
        opening: 8,
        id: DeliveryId::try_from("a".repeat(32)).unwrap(),
        clipboard_guard: None,
        task: PickerTask::Close {},
    };
    window.present();
    glib::MainContext::default().block_on(picker.task(&task));
    assert!(!window.is_visible());
    assert!(matches!(rx.try_recv(),Ok(Message::Done(PickerDone{id,outcome:PickerOutcome::Done{}})) if id==task.id));
    window.present();
    glib::MainContext::default().block_on(picker.task(&task));
    assert!(window.is_visible());
    assert!(rx.try_recv().is_err());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn quick_look_owns_return_and_closes_with_the_picker() {
    let (window, picker, mut rx) = recording("PickerQuickLook");
    picker.draw(Arc::new(scene(1, 1)));
    window.present();
    let row = invented_row("2026");
    let task = PickerTaskNews {
        opening: 8,
        id: DeliveryId::try_from("a".repeat(32)).unwrap(),
        clipboard_guard: None,
        task: PickerTask::QuickLook {
            title: "Quick Look PDF".into(),
            item: row.id,
            files: vec![PickerPdf {
                uri: "file:///invented/lanterns.pdf".into(),
                attachment: row.cite,
            }],
        },
    };
    glib::MainContext::default().block_on(picker.task(&task));
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Done(PickerDone {
            outcome: PickerOutcome::Done {},
            ..
        }))
    ));
    let sheet = window.visible_dialog().unwrap();
    assert_eq!(sheet.title(), "Quick Look PDF");
    fn page_control(widget: &gtk::Widget) -> Option<gtk::SpinButton> {
        widget.clone().downcast().ok().or_else(|| {
            std::iter::successors(widget.first_child(), gtk::Widget::next_sibling)
                .find_map(|child| page_control(&child))
        })
    }
    let page = page_control(sheet.upcast_ref()).unwrap();
    assert!(gtk::test_accessible_has_property(&page, gtk::AccessibleProperty::Label));
    let _ = picker.key(gdk::Key::Return, 36, gdk::ModifierType::empty());
    assert!(rx.try_recv().is_err());
    picker.hide();
    assert!(window.visible_dialog().is_none());
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_reordered_occurrence_keeps_the_page_field_and_sends_its_new_place() {
    use ibis_core::contract::{
        citation::LocatorTerm,
        picker::{PickerDetailControl, PickerDetails, PickerLocator},
    };
    let (window, picker, mut rx) = recording("PickerReorder");
    let paper = invented_row("2026");
    let occurrence = |id: &str| PickerReference {
        id: id.to_owned(),
        item: paper.id.clone(),
        label: paper.title.clone(),
        note: None,
        added: true,
        problem: None,
        details: PickerDetails::default(),
        locator_kind: LocatorTerm::Page,
        // Only a part with a menu, as every real one has, takes the focus.
        menu: vec![PickerButtonGroup {
            label: None,
            buttons: vec!["details".into(), "remove".into()],
        }],
    };
    window.present();
    let show = |n, ids: [&str; 2], text: Option<&str>| {
        let mut next = scene(n, 1);
        let mut details = next.buttons[0].clone();
        details.id = "details".into();
        details.label = word("picker-details");
        details.keys.clear();
        next.buttons.push(details);
        let line = next.citation.as_mut().unwrap();
        line.count = Some("2 chosen".into());
        line.references = ids.map(occurrence).into();
        line.text = text.map(str::to_owned);
        line.writing = text.is_none();
        picker.draw(Arc::new(next));
    };
    show(1, ["a", "b"], None);
    let strip = picker.citation_strip().unwrap();
    let settled = |rx: &mut Sent| while rx.try_recv().is_ok() {};
    assert!(
        !strip.is_visible(),
        "formatting chosen references must leave the shelf folded"
    );
    assert!(picker.shelf_home.child_focus(gtk::DirectionType::TabForward));
    let toggle = gtk::prelude::GtkWindowExt::focus(&window)
        .and_downcast::<gtk::ToggleButton>()
        .unwrap();
    settled(&mut rx);
    assert!(!picker.key(gdk::Key::Return, 36, gdk::ModifierType::empty()).is_stop());
    assert!(rx.try_recv().is_err(), "Return on the disclosure must not cite");
    toggle.emit_clicked();
    assert!(strip.is_visible());
    let title = picker.citation_chip(0).and_downcast::<gtk::Button>().unwrap();
    let commands = strip
        .first_child()
        .unwrap()
        .last_child()
        .and_downcast::<gtk::MenuButton>()
        .unwrap();
    assert_eq!(commands.icon_name().as_deref(), Some("view-more-symbolic"));
    settled(&mut rx);
    title.emit_clicked();
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            what: PickerTouch::Button { id, on: Some(PickerSpot::Reference { reference: 0 }) },
            ..
        })) if id == "details"
    ));
    // A part says when it gets the focus.
    assert!(title.grab_focus());
    settled(&mut rx);
    let down = || picker.key(gdk::Key::Down, 116, gdk::ModifierType::empty());
    let right = || picker.key(gdk::Key::Right, 114, gdk::ModifierType::empty());
    assert!(
        !right().is_stop() && rx.try_recv().is_err(),
        "Right only goes to the next part"
    );
    assert!(down().is_stop());
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            scene: 1,
            what: PickerTouch::Reorder { reference: 0, steps: 1 },
            ..
        }))
    ));
    let before = picker.scene.borrow().clone().unwrap();
    show(2, ["b", "a"], Some("(Vale 2026; Vale 2026)"));
    assert_eq!(strip.focus_child(), strip.last_child());
    settled(&mut rx);
    let after = picker.scene.borrow().clone().unwrap();
    assert!(citation::new_order(before.citation.as_ref().unwrap(), after.citation.as_ref().unwrap()).is_some());
    assert!(picker.key(gdk::Key::Up, 111, gdk::ModifierType::empty()).is_stop());
    assert!(matches!(
        rx.try_recv(),
        Ok(Message::Press(PickerPress {
            scene: 2,
            what: PickerTouch::Reorder {
                reference: 1,
                steps: -1
            },
            ..
        }))
    ));
    let draw = |n, reference, refs| {
        let mut next = scene(n, 1);
        next.citation.as_mut().unwrap().references = refs;
        next.panel = Some(PickerPanel::Details {
            reference,
            locators: vec![PickerLocator {
                term: LocatorTerm::Page,
                name: "Page".into(),
            }],
            tab_order: vec![
                PickerDetailControl::LocatorValue,
                PickerDetailControl::Suffix,
                PickerDetailControl::Prefix,
            ],
            forms: vec![],
            examples: None,
            close: "Keep".into(),
        });
        picker.draw(Arc::new(next));
    };
    draw(3, 0, vec![occurrence("a"), occurrence("b")]);
    assert!(
        !picker.fields.is_visible(),
        "Search must be hidden while editing the citation"
    );
    assert_eq!(picker.panel.parent(), picker.shelf_home.first_child());
    let focus = || gtk::prelude::GtkWindowExt::focus(&window).unwrap();
    let field = focus();
    let entry = field
        .ancestor(adw::EntryRow::static_type())
        .and_downcast::<adw::EntryRow>()
        .unwrap();
    entry.set_text("14");
    entry.set_position(1);
    let _ = rx.try_recv().unwrap();
    assert!(!down().is_stop());
    draw(4, 1, vec![occurrence("b"), occurrence("a")]);
    assert_eq!(entry.text(), "14");
    assert_eq!(entry.position(), 1);
    assert_eq!(focus(), field);
    settled(&mut rx);
    entry.insert_text("1", &mut 1);
    assert!(matches!(rx.try_recv(),Ok(Message::Press(PickerPress{
        opening:8,scene:4,what:PickerTouch::Details{reference:1,details,control:PickerDetailControl::LocatorValue,locator_kind:LocatorTerm::Page},..
    })) if details.locator.as_ref().is_some_and(|l|l.value=="114")));
    show(5, ["b", "a"], Some("(Vale 2026; Vale 2026)"));
    assert!(picker.fields.is_visible(), "closing Details must restore Search");
    assert_eq!(picker.panel.parent(), picker.list.parent());
    assert!(strip.is_visible(), "editing must preserve the expanded shelf");
    assert!(
        focus().is_ancestor(&strip) && strip.focus_child() == strip.last_child(),
        "closing Details returns to the same occurrence"
    );
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_menu_and_a_paper_keep_focus_and_scroll_when_news_arrives() {
    let PickerWindow { window, picker } = window("PickerPanels");
    window.present();
    let animations = window.settings().is_gtk_enable_animations();
    window.settings().set_gtk_enable_animations(false);
    for (start, scroll) in [(1, &picker.panel), (3, &picker.paper)] {
        let show = |number| {
            let mut next = scene(number, 2);
            next.searching = number == start;
            if start == 1 {
                let mut buttons = Vec::new();
                for i in 0..24 {
                    let mut button = next.buttons[1].clone();
                    button.id = format!("choice{i}");
                    button.label = format!("Lantern {i}");
                    buttons.push(button.id.clone());
                    next.buttons.push(button);
                }
                if number > start {
                    buttons.remove(1);
                }
                next.panel = Some(PickerPanel::Menu {
                    filter: String::new(),
                    title: "Lanterns".into(),
                    about: None,
                    groups: vec![PickerButtonGroup { label: None, buttons }],
                    marked: None,
                    preview: None,
                });
            } else {
                next.peek = Some(PickerPeekPanel {
                    item: next.sections[0].rows[0].id.clone(),
                    close: "Keep".into(),
                    buttons: vec![],
                    paper: Box::new(PickerPeek {
                        sentence: None,
                        publication: vec!["Lanterns".into(); 30],
                        pending: number == start,
                        heading: "Gardens".into(),
                        citation: None,
                        entry: None,
                        note: None,
                        file_uri: None,
                        history: None,
                    }),
                });
            }
            picker.draw(Arc::new(next));
            settle();
        };
        show(start);
        let body = panels::contents(scroll).unwrap();
        let mut button = body.last_child().unwrap();
        if start == 1 {
            button = button.last_child().unwrap();
        }
        assert!(button.grab_focus());
        settle();
        let adjustment = scroll.vadjustment();
        adjustment.set_value(adjustment.upper() - adjustment.page_size());
        let position = adjustment.value();
        assert!(position > 0.);
        show(start + 1);
        assert!(button.has_focus());
        // The bottom can move when a menu loses a choice or a spinner disappears.
        let adjustment = scroll.vadjustment();
        assert_eq!(
            adjustment.value(),
            position.min(adjustment.upper() - adjustment.page_size())
        );
    }
    window.settings().set_gtk_enable_animations(animations);
    window.destroy();
}

fn focus_x11(window: &impl IsA<gtk::Window>) {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt, InputFocus},
    };
    let id = window
        .upcast_ref::<gtk::Window>()
        .surface()
        .and_downcast::<gdk4_x11::X11Surface>()
        .unwrap()
        .xid();
    let (x, _) = x11rb::connect(None).unwrap();
    x.set_input_focus(InputFocus::PARENT, id as u32, 0u32)
        .unwrap()
        .check()
        .unwrap();
    x.flush().unwrap();
    settle();
}

#[gtk::test]
#[ignore = "requires a disposable X11 display"]
fn a_pinned_picker_cannot_paste_after_a_tab_switch() {
    let (window, picker, mut rx) = recording("PickerTabs");
    picker.delivery.enabled.set(true);
    let editor = gtk::Window::new();
    let tabs = gtk::Notebook::new();
    let first = gtk::Entry::new();
    let second = gtk::Entry::new();
    tabs.append_page(&first, Some(&gtk::Label::new(Some("A"))));
    tabs.append_page(&second, Some(&gtk::Label::new(Some("B"))));
    editor.set_child(Some(&tabs));
    editor.present();
    settle();
    focus_x11(&editor);
    picker.delivery.focus.capture(&window, false);
    assert!(picker.delivery.focus.captured());
    let mut shown = scene(1, 1);
    shown.stays = true;
    picker.draw(Arc::new(shown));
    window.present();
    settle();
    focus_x11(&window);
    let task = PickerTaskNews {
        opening: 8,
        id: DeliveryId::try_from("c".repeat(32)).unwrap(),
        clipboard_guard: Some(picker.clipboard_changes.get()),
        task: PickerTask::Deliver {
            delivery: Box::new(PickerHandOver {
                action: DeliveryAction::Paste,
                before: None,
                text: "(Vale 2026)".into(),
                html: None,
                rtf: None,
                word: None,
                over: None,
                give_back: false,
                reopen: true,
            }),
        },
    };
    // Escape may only fold a panel or clear the field. Test both a late
    // grant and one already waiting for the clipboard writer.
    let mut task = task;
    for (index, id) in ["d", "e"].into_iter().enumerate() {
        task.id = DeliveryId::try_from(id.repeat(32)).unwrap();
        task.clipboard_guard = Some(picker.press_guard());
        let before = picker.clipboard_changes.get();
        glib::MainContext::default().block_on(async {
            let lock = picker.delivery.clipboard.write.lock().await;
            let escape = || {
                let _ = picker.key(gdk::Key::Escape, 9, gdk::ModifierType::empty());
                picker.held.borrow_mut().remove(&9);
            };
            if index == 0 {
                escape();
                drop(lock);
                picker.task(&task).await;
            } else {
                let withdraw = async {
                    escape();
                    drop(lock);
                };
                futures_util::join!(picker.task(&task), withdraw);
            }
        });
        assert!(window.is_visible());
        assert_eq!(picker.clipboard_changes.get(), before);
        assert!(std::iter::from_fn(|| rx.try_recv().ok()).any(|message| matches!(
            message,
            Message::Done(PickerDone {
                outcome: PickerOutcome::Delivered {
                    effect: DeliveryEffect::Stopped {},
                    ..
                },
                ..
            })
        )));
    }
    task.id = DeliveryId::try_from("c".repeat(32)).unwrap();
    task.clipboard_guard = Some(picker.press_guard());
    focus_x11(&editor);
    tabs.set_current_page(Some(1));
    second.grab_focus();
    settle();
    glib::MainContext::default().block_on(picker.task(&task));
    settle();
    let done = std::iter::from_fn(|| rx.try_recv().ok()).find_map(|message| match message {
        Message::Done(done) => Some(done.outcome),
        _ => None,
    });
    let untouched = first.text().is_empty() && second.text().is_empty();
    editor.destroy();
    window.destroy();
    assert!(matches!(
        done,
        Some(PickerOutcome::Delivered {
            effect: DeliveryEffect::Stopped {},
            ..
        })
    ));
    assert!(untouched);
}

#[gtk::test]
#[ignore = "requires a disposable X11 display"]
fn unicode_return_and_escape_belong_to_the_input_method() {
    let (window, picker, mut rx) = recording("PickerUnicode");
    let mut shown = scene(1, 1);
    let mut escape = shown.buttons[0].clone();
    escape.id = "Close".into();
    escape.keys[0].key = "Escape".into();
    shown.buttons.push(escape);
    picker.draw(Arc::new(shown));
    window.present();
    settle();
    focus_x11(&window);
    picker.search.grab_focus_without_selecting();
    picker.enter_text("Abara");
    for key in ["Escape", "Return"] {
        assert!(
            std::process::Command::new("xdotool")
                .args(["key", "--clearmodifiers", "ctrl+shift+u", "0", "0", "4", "2", key])
                .status()
                .unwrap()
                .success()
        );
        settle();
    }
    let text = picker.search.text();
    let buttons = std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|message| {
            matches!(
                message,
                Message::Press(PickerPress {
                    what: PickerTouch::Button { .. },
                    ..
                })
            )
        })
        .count();
    window.destroy();
    assert_eq!(buttons, 0);
    assert_eq!(text, "AbaraB");
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn choosing_for_share_returns_only_the_answer_and_only_once() {
    let (window, picker, mut rx) = recording("ChooseForShare");
    picker.choose.set(Some(PickerChoose::Many));
    picker.open(true, false);
    let Ok(Message::Native(Turn::Open { choose, .. }, request)) = rx.try_recv() else {
        panic!("expected a picker opening");
    };
    assert_eq!(choose, Some(PickerChoose::Many));
    picker.begin_opening(8, request);
    picker.draw(Arc::new(scene(1, 1)));
    let returned = Rc::new(RefCell::new(Vec::new()));
    let seen = returned.clone();
    assert!(
        picker
            .share
            .set(Box::new(move |items| seen.borrow_mut().push(items)))
            .is_ok()
    );
    let item = invented_row("2026").id;
    let task = PickerTaskNews {
        opening: 8,
        id: DeliveryId::try_from("a".repeat(32)).unwrap(),
        clipboard_guard: None,
        task: PickerTask::Chosen {
            works: vec![PickedWork {
                item: item.clone(),
                cite: ibis_core::contract::Fingerprint::of_bytes(b"shore"),
            }],
        },
    };
    window.present();
    for _ in 0..2 {
        glib::MainContext::default().block_on(picker.task(&task));
    }
    assert_eq!(*returned.borrow(), [vec![item]]);
    assert!(!window.is_visible());
    window.destroy();
}
