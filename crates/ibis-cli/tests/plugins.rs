//! Run the plugin suites against Cargo's CLI in an invented home.

use ibis_engine::test_support::TestHome;
use std::path::Path;

#[test]
fn word() {
    node_tests("word", "*.test.mjs", false);
}

#[test]
fn google_docs() {
    node_tests("google-docs", "*.test.mjs", false);
}

#[test]
fn obsidian() {
    node_tests("obsidian", "*.test.mjs", false);
}

#[test]
fn libreoffice() {
    // The add-on suite needs a visible Writer window. The headless suite can
    // skip its document round trips when Writer with Python is unavailable.
    node_tests("libreoffice", "writer.test.mjs", true);
}

#[test]
#[ignore = "needs a visible LibreOffice Writer with Python scripting"]
fn libreoffice_addon() {
    node_tests("libreoffice", "addon.test.mjs", false);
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
    assert!(!ok);
    let step = step.unwrap();
    assert_eq!(step["outcome"], "failed");
    assert!(step["detail"].as_str().unwrap().contains("Extensions"));
    assert!(description.is_file());
}

fn node_tests(plugin: &str, files: &str, allow_skips: bool) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins").join(plugin);
    let home = TestHome::new().unwrap();
    let out = home
        .command("node")
        .current_dir(folder)
        .env("IBIS", env!("CARGO_BIN_EXE_ibis"))
        .args(["--test", "--test-isolation=none", "--test-reporter=tap", files])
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
    assert!(count("pass").is_some_and(|pass| pass > 0), "{report}");
    assert_eq!(count("todo"), Some(0), "{report}");
    if !allow_skips {
        assert_eq!(count("skipped"), Some(0), "{report}");
    }
}
