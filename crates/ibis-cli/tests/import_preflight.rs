use ibis_engine::test_support::TestHome;
use serde_json::Value;

#[test]
fn preflight_reports_rejections_without_writing_and_key_outputs_refuse_them() {
    let home = TestHome::new().unwrap();
    let run = |args: &[&str]| {
        let result = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(home.path())
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&result.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&result.stderr)))
    };
    for (name, input, rejected) in [
        (
            "refs.bib",
            "@book{vale,title={Invented atlas}}\n@book{zotero-item,title={Invented temporary key}}\n@book{Lantern,title={Invented lanterns}}\n@book{lantern,title={Invented variations}}",
            1,
        ),
        (
            "refs.ris",
            "TY  - BOOK\nTI  - Invented atlas\nER  -\nTY  - BOOK\nTI  - Invented unfinished record\n",
            1,
        ),
        (
            "refs.xml",
            "<xml><records><record><ref-type>6</ref-type><titles><title>Invented atlas</title></titles></record><record><ref-type>6</ref-type></record></records></xml>",
            1,
        ),
    ] {
        let file = home.path().join(name);
        std::fs::write(&file, input).unwrap();
        let report = run(&["import-preview", name]);
        // Biber distinguishes Lantern and lantern. Only the temporary key is rejected.
        assert_eq!(
            report["data"]["accepted"],
            if name == "refs.bib" { 3 } else { 1 },
            "{report}"
        );
        assert_eq!(report["data"]["rejected"], rejected, "{report}");
        assert_eq!(report["data"]["rejections"].as_array().unwrap().len(), rejected);
        assert_eq!(std::fs::read_to_string(file).unwrap(), input);
    }
    let entry = run(&["cite", "zotero-item", "--format", "pandoc", "--file", "refs.bib"]);
    assert!(
        !entry["data"]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("zotero-item")
    );
    assert!(entry.to_string().contains("invalid-key"), "{entry}");
    let export = run(&["cite", "Lantern", "--format", "bibtex", "--file", "refs.bib"]);
    assert!(
        export["data"]["text"].as_str().unwrap().contains("@book{Lantern,"),
        "{export}"
    );
}
