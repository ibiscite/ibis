use super::*;
use ibis_core::contract::picking::{PickerPanel, PickerSayKind};
use std::fs;

fn actions(scene: &PickerScene, row: usize) -> Vec<&str> {
    scene
        .row_menus
        .iter()
        .find(|m| m.rows.contains(&row))
        .unwrap()
        .groups
        .iter()
        .flat_map(|g| g.buttons.iter().map(String::as_str))
        .collect()
}

fn menu(scene: &PickerScene) -> &[ibis_core::contract::picking::PickerButtonGroup] {
    let Some(PickerPanel::Menu { groups, .. }) = &scene.panel else {
        panic!("Expected a menu")
    };
    groups
}

#[test]
fn the_shelf_previews_the_same_pdf_and_a_missing_copy_never_opens_a_web_link() {
    let rig = Switching::new();
    let mut p = rig.picker();
    let path = rig.file("atlas.pdf", "%PDF-1.7\ninvented");
    p.choose(&rig.file(
        "papers.bib",
        "@book{atlas,title={Invented Atlas},file={atlas.pdf},url={https://example.invalid/a}}",
    ));
    let scene = p.start("atlas");
    let (scene, task) = p.task(&scene, row("quick-look", 0), 67);
    let PickerTask::QuickLook { files, item, .. } = &task.task else {
        panic!()
    };
    assert_eq!(files.len(), 1);
    assert!(files[0].uri.ends_with("/atlas.pdf"));
    let (scene, copied) = p.task(&scene, row("copy-path", 0), 67);
    assert_eq!(copied.clipboard_guard, Some(67));
    assert!(matches!(&copied.task, PickerTask::Copy { text, html:None, rtf:None } if *text == path));
    fs::remove_file(&path).unwrap();
    let scene = p.touch(&scene, row("open-pdf", 0), 2);
    assert!(
        scene
            .says
            .iter()
            .any(|s| s.outside.is_none() && s.text.contains("no local PDF"))
    );
    rig.file("atlas.pdf", "%PDF-1.7\ninvented");
    let shelf = p.touch(&scene, button("add"), 1);
    let reference = &cited(&shelf)[0];
    assert!(
        reference
            .menu
            .iter()
            .flat_map(|g| &g.buttons)
            .any(|b| b == "quick-look")
    );
    assert_eq!(&reference.item, item);
    p.picker
        .runner
        .as_ref()
        .unwrap()
        .session
        .check_row(shelf.number, item)
        .unwrap();
    let (_, look) = p.task(&shelf, reference_button("quick-look", 0), 67);
    assert_eq!(json!(look.task), json!(task.task));
}

#[test]
fn a_chosen_attachment_is_bound_to_its_file_even_while_the_save_dialog_is_open() {
    let rig = Switching::new();
    let mut p = rig.picker();
    for folder in ["draft", "final"] {
        fs::create_dir(rig.home.path().join(folder)).unwrap();
        rig.file(&format!("{folder}/table.csv"), folder);
    }
    rig.file("atlas.pdf", "%PDF-1.7\ninvented");
    rig.file("second.pdf", "%PDF-1.7\nsecond");
    p.choose(&rig.file("papers.bib","@book{atlas,title={Invented Atlas},file={atlas.pdf;Draft:draft/table.csv:text/csv;Final:final/table.csv:text/csv;absent.md;https://example.invalid/online.pdf;second.pdf}}"));
    let scene = p.start("atlas");
    assert!(actions(&scene, 0).contains(&"attachments"));
    let choose = |p: &mut Switcher, scene: &PickerScene| {
        p.press(scene, row("attachments", 0), 1);
        p.scene()
    };
    let choices = choose(&mut p, &scene);
    let groups = menu(&choices);
    assert_eq!(groups.len(), 4);
    assert!(groups[1].label.as_ref().unwrap().contains("Draft"));
    assert!(groups[2].label.as_ref().unwrap().contains("Final"));
    let (scene, read) = p.task(&choices, button("attachment-3-read"), 67);
    let PickerTask::Read {
        item,
        attachment: Some(id),
        ..
    } = &read.task
    else {
        panic!()
    };
    let target = PreviewTarget::Item {
        item: ItemSelector::Id(item.clone()),
        attachment: Some(id.clone()),
    };
    let (source, _, _) = p
        .picker
        .engine
        .preview_snapshot(target, &Cancellation::default())
        .unwrap();
    assert!(source.path.ends_with("second.pdf"));
    let choices = choose(&mut p, &scene);
    let filtered = p.touch(&choices, json!({"touch":"filter","text":"Final"}), 1);
    assert_eq!(menu(&filtered).len(), 1);
    assert_eq!(filtered.main.as_deref(), Some("attachment-2-open"));
    let filtered = p.touch(&choices, button("attachment-0-read"), 1);
    let (scene, open) = p.task(&filtered, button("attachment-2-open"), 67);
    assert!(matches!(&open.task, PickerTask::Open{uri,..} if uri.ends_with("/final/table.csv")));
    let choices = choose(&mut p, &scene);
    let (scene, save) = p.task(&choices, button("attachment-2-save"), 67);
    assert!(matches!(&save.task, PickerTask::SaveFile { replace: false, .. }));
    let dest = rig.home.path().join("copy.csv");
    let chosen = json!({"outcome":"chosen","path":dest});
    p.done(&save, chosen.clone());
    let saved = p.scene();
    assert!(
        saved
            .says
            .iter()
            .any(|s| s.kind == PickerSayKind::Done && s.outside.is_none())
    );
    assert_eq!(fs::read(&dest).unwrap(), b"final");
    fs::write(&dest, "unrelated").unwrap();
    let second = rig.home.path().join("second.csv");
    let another = json!({"outcome":"chosen","path":second});
    p.done(&save, another.clone());
    assert!(!second.exists());
    let choices = choose(&mut p, &scene);
    let (scene, save) = p.task(&choices, button("attachment-2-save"), 67);
    p.done(&save, chosen);
    p.scene();
    assert_eq!(fs::read(&dest).unwrap(), b"unrelated");
    let choices = choose(&mut p, &scene);
    let (scene, save) = p.task(&choices, button("attachment-2-save"), 67);
    rig.file("final/table.csv", "different edition");
    p.done(&save, another);
    assert!(!second.exists());
    assert!(p.scene().says.iter().all(|s| s.outside.is_none()));
    assert_eq!(fs::read(&dest).unwrap(), b"unrelated");
    let choices = p.touch(&scene, row("attachments", 0), 1);
    rig.file("final/table.csv", "another change");
    p.press(&choices, button("attachment-2-open"), 1);
    assert!(p.scene().says.iter().any(|s| s.text.contains("changed")));
}

#[test]
fn executable_attachments_are_save_only_and_links_are_left_out() {
    let rig = Switching::new();
    let mut p = rig.picker();
    let exe = rig.file("notes.exe", "invented");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let script = rig.file("script.txt", "invented");
        fs::set_permissions(script, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(&exe, rig.home.path().join("alias.txt")).unwrap();
    }
    p.choose(&rig.file(
        "papers.bib",
        "@book{atlas,title={Invented Atlas},file={:notes.exe:text/plain;script.txt;alias.txt}}",
    ));
    let scene = p.start("atlas");
    assert!(!actions(&scene, 0).contains(&"open-pdf"));
    let choices = p.touch(&scene, row("attachments", 0), 1);
    let groups = menu(&choices);
    assert_eq!(groups.len(), if cfg!(unix) { 2 } else { 1 });
    assert!(
        groups
            .iter()
            .all(|g| g.buttons.len() == 1 && g.buttons[0].ends_with("-save"))
    );
    let choices = p.touch(&choices, button("attachment-0-open"), 1);
    let (_, save) = p.task(&choices, button("attachment-0-save"), 67);
    let dest = rig.home.path().join("copy.bin");
    p.done(&save, json!({"outcome":"chosen","path":dest}));
    assert_eq!(fs::read(dest).unwrap(), fs::read(exe).unwrap());
}

#[test]
fn highlights_follow_the_clicked_zotero_row_and_have_distinct_empty_and_failure_messages() {
    let server = crate::service::sources::zotero_fixture::Server::with_pdfs(2);
    *server.highlight.lock().unwrap() = Some(json!([
        {"key":"ANNO0001","itemType":"annotation","parentItem":"PDF00000","annotationType":"highlight",
         "annotationText":"Brass lanterns.","annotationComment":"First claim","annotationPageLabel":"12"},
        {"key":"ANNO0002","itemType":"annotation","parentItem":"PDF00001","annotationType":"underline",
         "annotationText":"Azure glaciers."},
        {"key":"ANNO0003","itemType":"annotation","parentItem":"PDF00001","annotationType":"note",
         "annotationComment":"Separate note"}
    ]));
    let rig = zotero_rig(&server);
    let mut p = rig.picker();
    let scene = p.start("Atlas");
    let at = |title: &str| {
        scene
            .sections
            .iter()
            .flat_map(|s| &s.rows)
            .position(|r| r.title == title)
            .unwrap()
    };
    let first = at("Atlas REF00000");
    let second = at("Atlas REF00001");
    assert!(actions(&scene, second).contains(&"highlights"));
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.contains("/children?itemType=annotation"))
    );
    let show = |p: &mut Switcher, at| {
        let shown = p.touch(&scene, row("highlights", at), 1);
        assert_eq!(shown.marked, scene.marked);
        assert_eq!(json!(shown.citation), json!(scene.citation));
        assert!(shown.main.is_none());
        let Some(PickerPanel::Ask {
            text,
            sends: None,
            changes: None,
            ..
        }) = &shown.panel
        else {
            panic!()
        };
        p.touch(&shown, button("escape"), 1);
        text.clone()
    };
    assert_eq!(show(&mut p, second), ["Atlas REF00001", "Azure glaciers."]);
    assert!(
        !server
            .requests
            .lock()
            .unwrap()
            .iter()
            .any(|s| s.contains("PDF00000/children?itemType=annotation"))
    );
    let own = show(&mut p, first);
    assert_eq!(own.len(), 2);
    assert!(own[1].contains("12") && own[1].contains("Brass lanterns.") && own[1].contains("First claim"));
    let (_, reveal) = p.task(&scene, row("show-zotero", second), 67);
    assert!(
        matches!(&reveal.task,PickerTask::Open{uri,..} if uri.starts_with("zotero://select/") && uri.contains("REF00001"))
    );
    let (_, pdf) = p.task(&scene, row("zotero-pdf", second), 67);
    assert!(
        matches!(&pdf.task,PickerTask::Open{uri,..} if uri.starts_with("zotero://open-pdf/") && uri.contains("PDF00001"))
    );
    *server.highlight.lock().unwrap() = None;
    let empty = show(&mut p, second);
    assert!(empty[1].contains("no saved highlights"));
    server.malformed_response.store(true, Ordering::SeqCst);
    for _ in 0..2 {
        let failed = p.touch(&scene, row("highlights", first), 1);
        assert!(
            failed
                .says
                .iter()
                .any(|s| s.text.contains("couldn’t read") && s.outside.is_none())
        );
        assert!(failed.panel.is_none());
    }
}

#[test]
fn read_shows_the_chosen_plain_note_in_ibis_without_launching_an_app() {
    let rig = Switching::new();
    let mut p = rig.picker();
    rig.file("notes.txt", "An invented note.\nSecond line.");
    p.choose(&rig.file("papers.bib", "@book{atlas,title={Invented Atlas},file={notes.txt}}"));
    let scene = p.start("atlas");
    let choices = p.touch(&scene, row("attachments", 0), 1);
    assert_eq!(choices.main.as_deref(), Some("attachment-0-read"));
    let shown = p.touch(&choices, button("attachment-0-read"), 1);
    let Some(PickerPanel::Ask { text, .. }) = &shown.panel else {
        panic!()
    };
    assert!(text.iter().any(|t| t.contains("An invented note.")));
    assert!(shown.main.is_none());
    p.press(&shown, button("escape"), 1);
    assert!(p.scene().panel.is_none());
}
