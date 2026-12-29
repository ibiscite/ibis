/// A new test file runs only once it is listed here or in Cargo.toml.
#[test]
fn every_test_file_is_built() {
    let manifest = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"));
    let name = env!("CARGO_CRATE_NAME");
    let modules = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/",
        env!("CARGO_CRATE_NAME"),
        ".rs"
    ));
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if path.extension().is_none_or(|e| e != "rs") || stem == name {
            continue;
        }
        assert!(
            modules.contains(&format!("\nmod {stem};")) || manifest.contains(&format!("path = \"tests/{stem}.rs\"")),
            "add `mod {stem};` to tests/{name}.rs"
        );
    }
}
