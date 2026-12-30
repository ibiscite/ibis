//! Run the plugin suites against Cargo's CLI in an invented home.

use crate::node_tests::node_tests;
use ibis_engine::test_support::TestHome;

// Give restyles and revisions their own paper history and time budget.
// The complementary filters include new tests automatically.
const REVISIONS: &str = "[Rr]estyle|[Cc]hange|[Rr]evis|[Tt]rack";

#[test]
fn word() {
    node_tests("word", "*.test.mjs", &["--test-skip-pattern", REVISIONS]);
}

#[test]
fn word_revisions() {
    node_tests("word", "*.test.mjs", &["--test-name-pattern", REVISIONS]);
}

#[test]
#[ignore = "needs Chromium, and PLAYWRIGHT set to playwright-core's folder"]
fn word_pane() {
    node_tests("word", "taskpane.browser.mjs", &[]);
}

#[test]
#[ignore = "needs Chromium, and PLAYWRIGHT set to playwright-core's folder"]
fn google_docs_sidebar() {
    node_tests("google-docs", "sidebar.browser.mjs", &[]);
}

#[test]
fn google_docs() {
    node_tests("google-docs", "*.test.mjs", &[]);
}

#[test]
fn obsidian() {
    node_tests("obsidian", "*.test.mjs", &[]);
}

// The add-on suite needs a visible Writer window. What needs a headless Writer
// is in writer.rs, which says so where there is none.
#[test]
fn libreoffice() {
    let writer = "--test-skip-pattern=round trip|stopped edit";
    node_tests("libreoffice", "writer.test.mjs", &[writer]);
}

#[test]
#[ignore = "needs a visible LibreOffice Writer with Python scripting"]
fn libreoffice_addon() {
    node_tests("libreoffice", "addon.test.mjs", &[]);
}

#[test]
fn uninstall_plans_writer_cleanup_and_gives_recovery_when_the_extension_tool_is_missing() {
    let home = TestHome::new().unwrap();
    let profile = home.path().join("office/4/user");
    let cache = profile.join("uno_packages/cache");
    let addon = cache.join("uno_packages/fixture/ibis.oxt");
    for name in [
        "python/ibis.py",
        "python/pythonpath/ibis_writer.py",
        "python/pythonpath/ibis_build.py",
    ] {
        let path = addon.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "invented").unwrap();
    }
    let registry = cache.join("registry/com.sun.star.comp.deployment.bundle.PackageRegistryBackend");
    std::fs::create_dir_all(&registry).unwrap();
    std::fs::write(
        registry.join("backenddb.xml"),
        r#"<extension-backend-db><extension url="vnd.sun.star.expand:$UNO_USER_PACKAGES_CACHE/uno_packages/fixture/ibis.oxt"/></extension-backend-db>"#,
    )
    .unwrap();
    let description = addon.join("description.xml");
    let run = |args: &[&str]| {
        let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
        crate::maintenance_home::isolate(&mut command, home.path());
        let out = command
            .env("IBIS_LIBREOFFICE_PROFILE", &profile)
            .env("IBIS_LIBREOFFICE_PROGRAM", home.path().join("missing-soffice"))
            .args(["--json", "uninstall"])
            .args(args)
            .output()
            .unwrap();
        let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let step = answer["data"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|step| step["kind"] == "libreoffice")
            .cloned();
        (out.status.success(), step)
    };
    std::fs::write(
        &description,
        r#"<description><identifier value="other.extension"/><version value="1"/></description>"#,
    )
    .unwrap();
    assert_eq!(run(&["--dry-run"]), (true, None));
    std::fs::write(
        &description,
        r#"<description><identifier value="org.ibiscite.ibis"/><version value="1"/></description>"#,
    )
    .unwrap();
    let (ok, step) = run(&["--dry-run"]);
    assert!(ok);
    assert_eq!(step.unwrap()["outcome"], "planned");
    let (ok, step) = run(&["--yes"]);
    assert!(ok, "{step:?}");
    assert_eq!(step.unwrap()["outcome"], "done");
    assert!(description.is_file());

    // Writer is present but its extension manager is missing.
    std::fs::write(home.path().join("missing-soffice"), "invented").unwrap();
    let (ok, step) = run(&["--yes"]);
    assert!(!ok);
    let step = step.unwrap();
    assert_eq!(step["outcome"], "failed");
    assert!(step["detail"].as_str().unwrap().contains("Extensions"));
    assert!(description.is_file());
}
