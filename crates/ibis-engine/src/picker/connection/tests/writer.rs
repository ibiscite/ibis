//! The same one-use, standard-input opening as the Writer menu. No office process.
use super::*;

fn setup(rig: &Switching, remember: bool) -> Switcher<'_> {
    std::fs::write(
        &rig.settings,
        json!({"recent_citations":remember,"word_fields":true,"paste":false}).to_string(),
    )
    .unwrap();
    books(rig)
}

fn stamp(id: &str, mark: &str) -> String {
    format!(
        r#"<pref name="ibisStep" value="{}:{}"/>"#,
        id.repeat(64),
        mark.repeat(64)
    )
}

fn launch(rig: &Switching, p: &mut Switcher<'_>, path: Option<&str>, step: &str) -> (Value, Arc<PickerScene>) {
    let document = path.map(|path| {
        json!({
            "name":path.rsplit('/').next().unwrap(),
            "identity":Fingerprint::of_bytes(path.as_bytes())
        })
    });
    let prefs = format!(
        r#"<data data-version="3"><style id="http://www.zotero.org/styles/apa"/><prefs><pref name="fieldType" value="ReferenceMark"/>{step}</prefs></data>"#
    );
    let properties = if step == "unlinked" {
        Vec::new()
    } else {
        crate::word::pref_pieces(&prefs)
    };
    let opening: crate::libreoffice::Opening = serde_json::from_value(json!({
        "token":format!("{:032x}",crate::picker::next_offer()),"document":document,"properties":properties
    }))
    .unwrap();
    let token = opening.offer_beside(&rig.settings).unwrap();
    let request = json!({"language":"en-US","app":"soffice.bin","writer_token":token,
        "app_run":"a".repeat(32),"summoned":true,"resume":true,"presentation":{}});
    p.open_with(request.clone());
    (request, p.scene())
}

fn cite(p: &mut Switcher<'_>, scene: &PickerScene, text: &str) {
    let preview = p.search(scene.opening, 1, text);
    let (_, task) = p.task(&preview, button("cite"), 1);
    assert_eq!(handover(&task).action, DeliveryAction::Copy);
    p.done(
        &task,
        json!({"outcome":"delivered","effect":DeliveryEffect::Copied{reason:None}}),
    );
    p.scene();
}

fn history(p: &Switcher<'_>) -> Vec<String> {
    let session = &p.picker.runner.as_ref().unwrap().session;
    p.picker.repeats(session).into_iter().map(|(label, _)| label).collect()
}

fn offers(scene: &PickerScene) -> bool {
    scene.buttons.iter().any(|b| b.id == "send-list")
}

#[test]
fn two_open_writer_copies_keep_separate_citations_across_reload_and_new_marks() {
    let rig = Switching::new();
    let mut a = setup(&rig, true);
    let mut b = rig.picker();
    let original = Some("/bay/Atlas.odt");
    let copy = Some("/reef/Atlas.odt");
    let (_, first) = launch(&rig, &mut a, original, &stamp("a", "1"));
    assert!(a.picker.document_scope().is_some());
    cite(&mut a, &first, "atlas, p. 7");
    let (_, second) = launch(&rig, &mut b, copy, &stamp("a", "1"));
    assert_ne!(a.picker.document_scope(), b.picker.document_scope());
    assert!(offers(&second));
    assert!(history(&b).is_empty());
    cite(&mut b, &second, "tide, p. 42");
    let (mut request, again) = launch(&rig, &mut a, original, &stamp("a", "2"));
    assert!(offers(&again));
    let scope = a.picker.document_scope();
    request["reload"] = json!(true);
    request["summoned"] = json!(false);
    a.open_with(request);
    assert!(offers(&a.scene()));
    assert_eq!(scope, a.picker.document_scope());
    for (p, title, page) in [(&a, "Island Atlas", "7"), (&b, "Tide Tables", "42")] {
        let seen = history(p);
        assert_eq!(seen.len(), 1);
        assert!(seen[0].contains(title) && seen[0].contains(page));
    }
}

#[test]
fn a_writer_move_or_save_as_starts_a_new_history_and_reuse_of_a_path_needs_the_id() {
    let rig = Switching::new();
    let mut p = setup(&rig, true);
    let old = Some("/bay/Atlas.odt");
    let (_, first) = launch(&rig, &mut p, old, &stamp("a", "1"));
    cite(&mut p, &first, "atlas");
    for new in [Some("/reef/Atlas.odt"), Some("/bay/Tides.odt"), None] {
        let (_, changed) = launch(&rig, &mut p, new, &stamp("a", "2"));
        assert!(offers(&changed));
        assert!(history(&p).is_empty());
        assert_eq!(p.picker.document_scope().is_some(), new.is_some());
    }
    let (_, different) = launch(&rig, &mut p, old, &stamp("b", "1"));
    assert!(!offers(&different));
    assert!(history(&p).is_empty());
}

#[test]
fn no_writer_history_or_bibliography_before_the_first_write_after_unlink_or_in_private() {
    for remember in [true, false] {
        let rig = Switching::new();
        let mut p = setup(&rig, remember);
        let path = Some("/bay/Atlas.odt");
        let (_, first) = launch(&rig, &mut p, path, &stamp("a", "1"));
        cite(&mut p, &first, "atlas");
        for step in ["", "unlinked", &stamp("a", "x"), &stamp("a", "2")] {
            if remember && step == stamp("a", "2") {
                continue;
            }
            let (_, scene) = launch(&rig, &mut p, path, step);
            assert!(p.picker.document_scope().is_none());
            assert!(history(&p).is_empty());
            assert!(!offers(&scene));
        }
    }
}
