use super::*;
use crate::chosen::Chosen;

fn manuscript(rig: &Switching, name: &str, text: &str) -> Chosen {
    crate::chosen::file(Path::new(&rig.file(name, text))).unwrap()
}

#[test]
fn a_first_opening_offers_only_the_named_sibling_and_its_key_syntax() {
    let rig = Switching::new();
    let cancel = Cancellation::default();
    rig.file("refs.bib", "@book{vale,title={Paper bridges},author={Vale, Ann}}");
    rig.file("other.bib", "@book{fen,title={River maps}}");
    let mut picker = rig.picker();
    picker.call(ShellMethod::Open, json!({"language":"en-US"}));
    let before = std::fs::read(&rig.settings).ok();
    for (name, text, expected) in [
        ("draft.tex", r"\bibliography{refs}", r"\cite{vale}"),
        ("draft.md", "---\nbibliography: refs.bib\n---", "[@vale]"),
        ("draft.qmd", "---\nbibliography: [refs.bib]\n---", "[@vale]"),
        ("draft.typ", r#"#bibliography("refs.bib")"#, "@vale"),
    ] {
        let document = manuscript(&rig, name, text);
        let offer = picker.picker.suggest_document_library(&document, &cancel).unwrap();
        assert_eq!(offer.name(), "refs.bib");
        assert!(picker.picker.source().is_none());
        assert_eq!(std::fs::read(&rig.settings).ok(), before);
        let (library, format) = picker
            .picker
            .confirm_document_library(offer, &document, &cancel)
            .unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        crate::picker::open_library(&engine, &library, false, None, &cancel).unwrap();
        let request = serde_json::from_value(json!({
            "keys": [{"key":"vale"}], "output": {"kind":"preset", "name":format}
        }))
        .unwrap();
        assert_eq!(
            engine.cite_keys_checked(&request, &cancel).unwrap().value.text,
            expected
        );
    }
}

#[test]
fn never_guesses_from_the_directory_or_a_partial_list() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    picker.call(ShellMethod::Open, json!({"language":"en-US"}));
    rig.file("one.bib", "");
    rig.file("two.bib", "");
    rig.file("refs.json", "[]");
    std::fs::create_dir(rig.home.path().join("folder.bib")).unwrap();
    std::fs::create_dir(rig.home.path().join("sub")).unwrap();
    rig.file("sub/three.bib", "");
    #[cfg(unix)]
    std::os::unix::fs::symlink("one.bib", rig.home.path().join("linked.bib")).unwrap();
    for text in [
        "No declaration",
        r"\bibliography{missing}",
        r"\bibliography{one,two}",
        r"\bibliography{one,missing}",
        r"\addbibresource{one.bib}\addbibresource{\dynamic}",
        r"\addbibresource{refs.json}",
        r"\bibliography{folder}",
        r"\bibliography{sub/three}",
        r"\bibliography{linked}",
    ] {
        let document = manuscript(&rig, "draft.tex", text);
        assert!(
            picker
                .picker
                .suggest_document_library(&document, &Cancellation::default())
                .is_none(),
            "{text}"
        );
    }
}

#[test]
fn a_press_requires_the_same_document_contents_file_and_screen() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    let cancel = Cancellation::default();
    let library = rig.file("open.bib", "@book{fen,title={River maps}}");
    picker.choose(&library);
    picker.open(false);
    let refs = rig.file("refs.bib", "");
    let text = r"\bibliography{refs}";
    let draft = manuscript(&rig, "draft.tex", text);
    let other = manuscript(&rig, "other.tex", text);
    let offer = picker.picker.suggest_document_library(&draft, &cancel).unwrap();
    assert!(picker.picker.confirm_document_library(offer, &other, &cancel).is_none());
    let offer = picker.picker.suggest_document_library(&draft, &cancel).unwrap();
    rig.file("draft.tex", &format!("Changed\n{text}"));
    assert!(picker.picker.confirm_document_library(offer, &draft, &cancel).is_none());
    let offer = picker.picker.suggest_document_library(&draft, &cancel).unwrap();
    std::fs::remove_file(refs).unwrap();
    assert!(picker.picker.confirm_document_library(offer, &draft, &cancel).is_none());
    rig.file("refs.bib", "");
    let offer = picker.picker.suggest_document_library(&draft, &cancel).unwrap();
    type_in(&mut picker, "River");
    assert!(picker.picker.confirm_document_library(offer, &draft, &cancel).is_none());
    assert_eq!(
        picker.picker.source(),
        Some(&settings::LibrarySetting::Bibtex(library.into()))
    );
}

#[test]
fn a_new_project_invalidates_the_offer_before_a_press() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    let cancel = Cancellation::default();
    rig.file("refs.bib", "");
    let draft = manuscript(&rig, "draft.tex", r"\bibliography{refs}");
    let open = json!({"language":"en-US","app":"org.example.Ink"});
    picker.call(ShellMethod::Open, open.clone());
    let offer = picker.picker.suggest_document_library(&draft, &cancel).unwrap();
    let app = crate::app_context::app_key(picker.picker.target.as_ref().unwrap());
    picker
        .picker
        .owner()
        .change(|saved| {
            let keys = crate::outputs::find("pandoc").unwrap().output.clone();
            let project = settings::writings::create(saved, "Draft".into(), keys, None).unwrap();
            saved.device.writing_apps.insert(app, project.name);
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    assert!(picker.picker.confirm_document_library(offer, &draft, &cancel).is_none());
    picker.call(ShellMethod::Open, open);
    assert!(picker.picker.suggest_document_library(&draft, &cancel).is_none());
}
