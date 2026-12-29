use super::*;
use crate::preview_options;
use ibis_core::contract::citation::{DisplayNode, DisplayRun};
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
    let (row, trailing) = reference_row(&reference, None, None, false);
    assert!(trailing.first_child().is_none());
    let content = row.child().unwrap().first_child().unwrap();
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

    let mut command = reference;
    command.full_byline = word("picker-native-select-reference");
    command.bylines = vec![command.full_byline.clone()];
    let disabled = command_row(&command);
    assert!(disabled.tooltip_text().is_none());
    command.title = "Reload Library".into();
    for (binding, label) in [
        ("Escape", "Escape"),
        ("Control+Shift+f", "Shift+Ctrl+F"),
        ("Control+Shift+o", "Shift+Ctrl+O"),
        ("Control+r", "Ctrl+R"),
        ("Control+,", "Ctrl+,"),
        ("Control++", "Ctrl++"),
    ] {
        command.bylines = vec![binding.into()];
        command.full_byline = binding.into();
        let row = command_row(&command);
        let shortcut = row.child().unwrap().last_child().and_downcast::<gtk::Label>().unwrap();
        assert_eq!(shortcut.text(), label);
        assert!(gtk::test_accessible_has_property(&row, gtk::AccessibleProperty::Label));
    }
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
            kind: PickerSectionKind::Best,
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
        says: vec![],
        panel: None,
        buttons: vec![
            button("Send", vec![]),
            button("Keep", vec![Shift]),
            button("Take", vec![Alt]),
        ],
        main: Some("Send".into()),
        footer: vec![],
        stays: false,
        announcement: None,
    }
}

fn window() -> PickerWindow {
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id("org.ibiscite.Test.Lantern")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let window = Picker::new_window(&app, None);
    window.picker.opening.set(Some(8));
    window
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn a_click_finishing_after_a_redraw_names_its_own_scene() {
    let PickerWindow { window, picker } = window();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    picker.sender.replace(Some(tx));
    picker.draw(Arc::new(scene(1, 1)));
    let original = picker.footer.last_child().and_downcast::<gtk::Button>().unwrap();
    picker.draw(Arc::new(scene(2, 2)));
    picker.draw(Arc::new(scene(1, 1)));
    original.emit_clicked();
    assert!(
        matches!(rx.try_recv(),Ok(Message::Press(PickerPress{opening:8,scene:1,what:PickerTouch::Button{id,on:None}})) if id=="Send")
    );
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
            matches!(rx.try_recv(),Ok(Message::Press(PickerPress{opening:8,scene:2,what:PickerTouch::Button{id:pressed,on:None}})) if pressed==id)
        );
        assert!(rx.try_recv().is_err());
    }
    window.destroy();
}

#[gtk::test]
#[ignore = "requires a disposable GTK display"]
fn typing_and_preedit_survive_a_late_field_assignment() {
    let PickerWindow { window, picker } = window();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    picker.sender.replace(Some(tx));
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
    text.emit_by_name::<()>("preedit-changed", &[&"あ"]);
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
fn large_results_fit_four_whole_rows() {
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id("org.ibiscite.Test.PickerRows")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let PickerWindow { window, picker } = Picker::new_window(&app, None);
    picker.opening.set(Some(8));
    let settings = window.settings();
    let dpi = settings.gtk_xft_dpi();
    settings.set_gtk_xft_dpi(2 * 96 * 1024);
    picker.fit_frame();
    let mut large = scene(1, 10);
    large.marked = Some(0);
    picker.draw(Arc::new(large));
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
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id("org.ibiscite.Test.PickerSize")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let PickerWindow { window, picker } = Picker::new_window(&app, None);
    picker.fit_frame();
    window.present();
    let layout = || {
        picker.fit_frame();
        let wait = glib::MainLoop::new(None, false);
        let done = wait.clone();
        glib::timeout_add_local_once(Duration::from_millis(150), move || done.quit());
        wait.run();
        let footer = picker.footer.compute_bounds(&window).unwrap();
        (window.width(), window.height(), footer.y(), footer.height())
    };
    picker.opening.set(Some(8));
    picker.draw(Arc::new(scene(1, 0)));
    let empty = layout();
    picker.search.set_text("lanterns");
    picker.draw(Arc::new(scene(2, 1)));
    assert_eq!(layout(), empty);
    picker.draw(Arc::new(scene(3, 12)));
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
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id("org.ibiscite.Test.PickerFrame")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let PickerWindow { window, picker } = Picker::new_window(&app, None);
    picker.opening.set(Some(8));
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
    changed.says.push(PickerSay {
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

#[test]
fn return_variants_use_the_drawn_buttons_once_even_if_marked_repeatable() {
    use key_presses::{Shortcut, shortcut};
    let first = scene(7, 2);
    let at = Drawn::from(&first);
    for (mods, id) in [
        (gdk::ModifierType::empty(), "Send"),
        (gdk::ModifierType::SHIFT_MASK, "Keep"),
        (gdk::ModifierType::ALT_MASK, "Take"),
    ] {
        for key in [gdk::Key::Return, gdk::Key::KP_Enter] {
            let Some(Shortcut::Press(what)) = shortcut(&first, key, mods, false) else {
                panic!("missing button")
            };
            let mut redraw = scene(8, 1);
            redraw.buttons.clear();
            assert!(matches!(shortcut(&redraw, key, mods, true), Some(Shortcut::Consume)));
            assert_eq!(
                at.press(what),
                PickerPress {
                    opening: 8,
                    scene: 7,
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
    let PickerWindow { window, picker } = window();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    picker.sender.replace(Some(tx));
    picker.draw(Arc::new(scene(1, 1)));
    let task = PickerTaskNews {
        opening: 8,
        id: DeliveryId::try_from("a".repeat(32)).unwrap(),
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
fn a_reordered_occurrence_keeps_the_page_field_and_sends_its_new_place() {
    use ibis_core::contract::{citation::LocatorTerm, picker::PickerDetails};
    let PickerWindow { window, picker } = window();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    picker.sender.replace(Some(tx));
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
        menu: vec![],
    };
    picker.locators.replace(vec![PickerLocator {
        term: LocatorTerm::Page,
        name: "Page".into(),
        short_name: "p.".into(),
    }]);
    let draw = |n, reference, refs| {
        let mut next = scene(n, 1);
        next.citation.as_mut().unwrap().references = refs;
        next.panel = Some(PickerPanel::Details {
            reference,
            forms: vec![],
            close: "Keep".into(),
        });
        picker.draw(Arc::new(next));
    };
    window.present();
    draw(1, 0, vec![occurrence("a"), occurrence("b")]);
    let focus = || gtk::prelude::GtkWindowExt::focus(&window).unwrap();
    let field = focus();
    let entry = field
        .ancestor(adw::EntryRow::static_type())
        .and_downcast::<adw::EntryRow>()
        .unwrap();
    draw(2, 1, vec![occurrence("b"), occurrence("a")]);
    assert_eq!(focus(), field);
    entry.set_text("41");
    assert!(matches!(rx.try_recv(),Ok(Message::Press(PickerPress{
        opening:8,scene:2,what:PickerTouch::Details{reference:1,details}
    })) if details.locator.as_ref().is_some_and(|l|l.value=="41")));
    window.destroy();
}
