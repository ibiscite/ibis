//! Run the plugin suites against Cargo's CLI in an invented home.

use ibis_engine::test_support::TestHome;
use std::path::Path;
use std::process::Command;

// Give restyles and revisions their own paper history and time budget.
// The complementary filters include new tests automatically.
const REVISIONS: &str = "[Rr]estyle|[Cc]hange|[Rr]evis|[Tt]rack";

#[test]
fn word() {
    node_tests("word", "*.test.mjs", &["--test-skip-pattern", REVISIONS], false);
}

#[test]
fn word_revisions() {
    node_tests("word", "*.test.mjs", &["--test-name-pattern", REVISIONS], false);
}

#[test]
#[ignore = "needs Chromium, and PLAYWRIGHT set to playwright-core's folder"]
fn word_pane() {
    node_tests("word", "taskpane.browser.mjs", &[], false);
}

#[test]
#[ignore = "needs Chromium, and PLAYWRIGHT set to playwright-core's folder"]
fn google_docs_sidebar() {
    node_tests("google-docs", "sidebar.browser.mjs", &[], false);
}

#[test]
fn google_docs() {
    node_tests("google-docs", "*.test.mjs", &[], false);
}

#[test]
fn obsidian() {
    node_tests("obsidian", "*.test.mjs", &[], false);
}

// The add-on suite needs a visible Writer window. The headless suites can skip
// their documents where Writer with Python is unavailable, which is never so on
// GitHub's Linux. Each document is a test of its own: Writer is slow to start,
// and together they can outlast the time a busy computer gives one test.
#[test]
fn libreoffice() {
    node_tests(
        "libreoffice",
        "writer.test.mjs",
        &["--test-skip-pattern=round trip"],
        true,
    );
}

#[test]
fn writer_leaves_what_a_person_wrote_alone() {
    writer_group("1");
}

#[test]
fn writer_leaves_what_a_person_wrote_alone_second_group() {
    writer_group("2");
}

#[test]
fn writer_leaves_what_a_person_wrote_alone_third_group() {
    writer_group("3");
}

#[test]
fn writer_leaves_what_a_person_wrote_alone_fourth_group() {
    writer_group("4");
}

#[test]
fn writer_leaves_what_a_person_wrote_alone_fifth_group() {
    writer_group("5");
}

fn writer_group(group: &str) {
    let home = TestHome::new().unwrap();
    let mut node = home.command("node");
    node.env("IBIS_WRITER_TEST_GROUP", group);
    run_node_tests(&mut node, "libreoffice", "writer_live.test.mjs", &[], true);
}

#[test]
fn libreoffice_round_trip_in_the_text() {
    writer("writer.test.mjs", "round trip with apa$");
}

#[test]
fn libreoffice_round_trip_in_notes() {
    writer("writer.test.mjs", "round trip with chicago-notes-bibliography$");
}

#[test]
fn libreoffice_round_trip_between_in_text_and_notes() {
    writer("writer.test.mjs", "round trip between in-text citations and notes$");
}

#[test]
fn libreoffice_round_trip_keeps_neighbouring_citations_apart() {
    writer("writer.test.mjs", "round trip keeps neighbouring citations apart$");
}

#[test]
fn libreoffice_and_word_files_in_the_text() {
    writer("word_files.test.mjs", "Writer: apa$");
}

#[test]
fn libreoffice_and_word_files_in_notes() {
    writer("word_files.test.mjs", "Writer: notes$");
}

#[test]
fn libreoffice_and_word_files_in_the_text_by_ibis() {
    writer("word_files.test.mjs", "Writer: ibis-apa$");
}

#[test]
fn libreoffice_and_word_files_in_notes_by_ibis() {
    writer("word_files.test.mjs", "Writer: ibis-notes$");
}

fn writer(file: &str, name: &str) {
    node_tests("libreoffice", file, &[&format!("--test-name-pattern={name}")], true);
}

#[test]
#[ignore = "needs a visible LibreOffice Writer with Python scripting"]
fn libreoffice_addon() {
    node_tests("libreoffice", "addon.test.mjs", &[], false);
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

fn node_tests(plugin: &str, files: &str, only: &[&str], allow_skips: bool) {
    let home = TestHome::new().unwrap();
    run_node_tests(&mut home.command("node"), plugin, files, only, allow_skips);
}

fn run_node_tests(node: &mut Command, plugin: &str, files: &str, only: &[&str], allow_skips: bool) {
    let allow_skips = allow_skips && !(cfg!(target_os = "linux") && std::env::var_os("CI").is_some());
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins").join(plugin);
    let out = node
        .current_dir(folder)
        .env("IBIS", env!("CARGO_BIN_EXE_ibis"))
        .args(["--test", "--test-isolation=none", "--test-reporter=tap"])
        .args(only)
        .arg(files)
        .output()
        .unwrap_or_else(|error| panic!("cannot run Node tests for {plugin}: {error}"));
    let report = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{report}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let count = |name| {
        report
            .lines()
            .find_map(|line| line.strip_prefix(&format!("# {name} "))?.parse::<u32>().ok())
    };
    let ran = count("pass").unwrap_or(0) + if allow_skips { count("skipped").unwrap_or(0) } else { 0 };
    assert!(ran > 0, "{report}");
    assert_eq!(count("todo"), Some(0), "{report}");
    if !allow_skips {
        assert_eq!(count("skipped"), Some(0), "{report}");
    }
}
