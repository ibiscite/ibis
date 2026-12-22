#![cfg(test)]
use ibis_sources::zotero_local::discovery::{
    DiscoveryRoots, Platform, RecursiveExport, Warning, better_bibtex, discover,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "ibis-discovery-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap_or_else(|_| panic!("create synthetic sandbox"));
        Self(path)
    }

    fn write(&self, path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap_or(&self.0)).unwrap_or_else(|_| panic!("create synthetic parent"));
        std::fs::write(path, contents).unwrap_or_else(|_| panic!("write synthetic file"));
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn profile_root(platform: Platform, home: &Path, appdata: &Path) -> PathBuf {
    match platform {
        Platform::MacOs => home.join("Library/Application Support/Zotero"),
        Platform::Windows => appdata.join("Zotero/Zotero"),
        Platform::Linux => home.join(".zotero/zotero"),
    }
}

#[test]
fn platform_preferences_and_default_are_discovered_from_synthetic_roots() {
    for (platform, prefs, expected) in [
        (
            Platform::MacOs,
            include_str!("../fixtures/zotero/discovery/macos-prefs.js"),
            Some("/Synthetic/研究/Library \"A\""),
        ),
        (
            Platform::Windows,
            include_str!("../fixtures/zotero/discovery/windows-prefs.js"),
            Some("Z:\\Synthetic\\研究\\Library"),
        ),
        (
            Platform::Linux,
            include_str!("../fixtures/zotero/discovery/linux-prefs.js"),
            None,
        ),
    ] {
        let sandbox = Sandbox::new();
        let appdata = sandbox.0.join("roaming");
        let root = profile_root(platform, &sandbox.0, &appdata);
        sandbox.write(&root.join("profiles.ini"), "[General]\nStartWithLastProfile=1\n[Profile0]\nName=synthetic\nIsRelative=1\nPath=Profiles/test.default\nDefault=1\n");
        sandbox.write(&root.join("Profiles/test.default/prefs.js"), prefs);
        let result = discover(&DiscoveryRoots::new(platform, sandbox.0.clone(), Some(appdata)));
        assert!(result.warnings.is_empty(), "{:?}", result.warnings);
        assert_eq!(
            result.directories[0].path(),
            expected
                .map(PathBuf::from)
                .as_deref()
                .unwrap_or(&sandbox.0.join("Zotero"))
        );
    }
}

#[test]
fn missing_configuration_does_not_infer_a_profile_from_a_database() {
    let sandbox = Sandbox::new();
    let roots = DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), None);
    sandbox.write(&sandbox.0.join("Zotero/zotero.sqlite"), "invented");
    assert!(discover(&roots).directories.is_empty());
    sandbox.write(
        &sandbox.0.join(".zotero/zotero/profiles.ini"),
        "[Profile0]\nName=Work\nIsRelative=1\nPath=missing\n",
    );
    let found = discover(&roots);
    assert!(found.directories.is_empty());
    assert!(!found.warnings.is_empty());
}

#[test]
fn paths_are_redacted_from_debug_and_diagnostics() {
    let secret = PathBuf::from("/synthetic-do-not-print");
    let roots = DiscoveryRoots::new(Platform::Linux, secret.clone(), None);
    let result = discover(&roots);
    let debug = format!("{roots:?} {result:?}");
    assert!(!debug.contains("synthetic-do-not-print"));
    assert!(debug.contains("redacted"));
}

#[test]
fn malformed_preferences_do_not_guess_another_library_and_other_profiles_still_load() {
    let sandbox = Sandbox::new();
    let root = sandbox.0.join(".zotero/zotero");
    sandbox.write(
        &root.join("profiles.ini"),
        "[Profile0]\nIsRelative=1\nPath=broken\n[Profile1]\nIsRelative=1\nPath=good\n",
    );
    sandbox.write(
        &root.join("broken/prefs.js"),
        "user_pref(\"extensions.zotero.useDataDir\", true);",
    );
    sandbox.write(&root.join("good/prefs.js"), "// empty defaults");
    let roots = DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), None);
    let result = discover(&roots);
    assert_eq!(result.warnings, [Warning::UnsupportedPreferences]);
    assert_eq!(result.directories.len(), 1);
    sandbox.write(&root.join("good/prefs.js"), "eval('never execute preferences')");
    let result = discover(&roots);
    assert_eq!(result.warnings, [Warning::UnsupportedPreferences]);
    assert!(result.directories.is_empty());
}

#[test]
fn oversized_and_nonregular_configuration_is_rejected_with_fixed_diagnostics() {
    let sandbox = Sandbox::new();
    let root = sandbox.0.join(".zotero/zotero");
    let roots = DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), None);
    sandbox.write(&root.join("profiles.ini"), &"x".repeat(64 * 1024 + 1));
    assert_eq!(discover(&roots).warnings, [Warning::ConfigurationTooLarge]);
    sandbox.write(&root.join("profiles.ini"), "[Profile0]\nIsRelative=1\nPath=first\n");
    sandbox.write(&root.join("first/prefs.js"), &"x".repeat(1024 * 1024 + 1));
    assert_eq!(discover(&roots).warnings, [Warning::ConfigurationTooLarge]);
    std::fs::remove_file(root.join("first/prefs.js")).unwrap_or_else(|_| panic!("remove owned fixture"));
    std::fs::create_dir(root.join("first/prefs.js")).unwrap_or_else(|_| panic!("create owned fixture directory"));
    let result = discover(&roots);
    assert_eq!(result.warnings, [Warning::NotRegularFile]);
    assert!(!format!("{} {result:?}", result.warnings[0]).contains(&sandbox.0.to_string_lossy().to_string()));
}

#[cfg(unix)]
#[test]
fn symlinked_preferences_are_rejected_before_opening_the_target() {
    let sandbox = Sandbox::new();
    let root = sandbox.0.join(".zotero/zotero");
    sandbox.write(&root.join("profiles.ini"), "[Profile0]\nIsRelative=1\nPath=first\n");
    std::fs::create_dir(root.join("first")).unwrap_or_else(|_| panic!("create owned fixture profile"));
    std::os::unix::fs::symlink(sandbox.0.join("absent"), root.join("first/prefs.js"))
        .unwrap_or_else(|_| panic!("create owned fixture link"));
    let result = discover(&DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), None));
    assert_eq!(result.warnings, [Warning::NotRegularFile]);
    assert!(result.directories.is_empty());
}

fn registry(text: &str) -> (tempfile::TempDir, DiscoveryRoots) {
    let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let profiles = home.path().join("Library/Application Support/Zotero");
    let write = |path: PathBuf, contents: &str| {
        std::fs::create_dir_all(path.parent().unwrap_or(&profiles)).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(path, contents).unwrap_or_else(|e| panic!("{e}"));
    };
    write(profiles.join("profiles.ini"), text);
    for (folder, directory) in [("a", "/invented/one"), ("b", "/invented/two"), ("c", "/invented/three")] {
        let line = format!(
            "user_pref(\"extensions.zotero.dataDir\", \"{directory}\");\nuser_pref(\"extensions.zotero.useDataDir\", true);\n"
        );
        write(profiles.join(folder).join("prefs.js"), &line);
    }
    let roots = DiscoveryRoots::new(Platform::MacOs, home.path().to_path_buf(), None);
    (home, roots)
}

#[test]
fn several_profiles_are_offered_by_a_name_that_is_safe_and_unique() {
    let (_home, roots) = registry(
        "[Profile0]\nName=Work\nIsRelative=1\nPath=a\n\
         [Profile1]\nName=Wo\u{202e}rk\nIsRelative=1\nPath=b\n\
         [Profile2]\nIsRelative=1\nPath=c\n",
    );
    let found = discover(&roots);
    assert_eq!(found.warnings, []);
    let names: Vec<_> = found.directories.iter().map(|found| found.name()).collect();
    assert_eq!(names, ["Work", "Work (2)", "Profile 3"]);
    assert!(
        !format!("{found:?}").contains("invented"),
        "names show, locations never do"
    );
}

#[test]
fn better_bibtex_is_found_in_any_profile_with_its_exports() {
    let sandbox = Sandbox::new();
    let root = profile_root(Platform::Linux, &sandbox.0, &sandbox.0);
    let roots = DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), None);
    assert_eq!(better_bibtex(&roots), Default::default(), "no Zotero at all");
    sandbox.write(
        &root.join("profiles.ini"),
        "[Profile0]\nName=one\nIsRelative=1\nPath=Profiles/one\n[Profile1]\nName=two\nIsRelative=1\nPath=Profiles/two\n",
    );
    sandbox.write(&root.join("Profiles/one/prefs.js"), "");
    let found = better_bibtex(&roots);
    assert!(!found.installed && found.exports.is_empty());
    // The plugin in the second profile, and one export in each.
    sandbox.write(
        &root.join("Profiles/two/extensions/better-bibtex@iris-advies.com.xpi"),
        "",
    );
    for (profile, path) in [("one", "/invented/a.bib"), ("two", "/invented/b.bib")] {
        sandbox.write(
            &root.join(format!("Profiles/{profile}/prefs.js")),
            &format!(
                "user_pref(\"extensions.zotero.translators.better-bibtex.autoExport.x\", \"{{\\\"path\\\":\\\"{path}\\\"}}\");\n"
            ),
        );
    }
    let found = better_bibtex(&roots);
    assert!(found.installed);
    assert_eq!(
        found.exports,
        [PathBuf::from("/invented/a.bib"), PathBuf::from("/invented/b.bib")]
    );
    // A relative path names no file Ibis could compare.
    sandbox.write(
        &root.join("Profiles/one/prefs.js"),
        "user_pref(\"extensions.zotero.translators.better-bibtex.autoExport.x\", \"{\\\"path\\\":\\\"refs.bib\\\"}\");\n",
    );
    assert_eq!(better_bibtex(&roots).exports, [PathBuf::from("/invented/b.bib")]);
}

#[test]
fn a_recursive_export_keeps_every_file_of_its_kind_in_its_folder() {
    let sandbox = Sandbox::new();
    let root = profile_root(Platform::Linux, &sandbox.0, &sandbox.0);
    let roots = DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), None);
    sandbox.write(
        &root.join("profiles.ini"),
        "[Profile0]\nName=one\nIsRelative=1\nPath=Profiles/one\n",
    );
    let thesis = sandbox.0.join("thesis");
    let notes = sandbox.0.join("notes");
    for folder in [&thesis, &notes] {
        std::fs::create_dir_all(folder).unwrap();
    }
    // As Better BibTeX stores a job: JSON inside a preference string.
    let job = |name: &str, path: &Path, recursive: bool| {
        let job = serde_json::json!({"path": path, "recursive": recursive}).to_string();
        format!(
            "user_pref(\"extensions.zotero.translators.better-bibtex.autoExport.{name}\", {});\n",
            serde_json::to_string(&job).unwrap()
        )
    };
    let jobs = job("a", &thesis.join("library.bib"), true) + &job("b", &notes.join("plain.bib"), false);
    sandbox.write(&root.join("Profiles/one/prefs.js"), &jobs);
    let found = better_bibtex(&roots);
    assert_eq!(found.exports, [thesis.join("library.bib"), notes.join("plain.bib")]);
    assert_eq!(
        found.recursive,
        [RecursiveExport {
            path: thesis.join("library.bib"),
            below: false
        }]
    );
    let sandbox_path = std::fs::canonicalize(&sandbox.0).unwrap();
    let thesis = sandbox_path.join("thesis");
    let notes = sandbox_path.join("notes");
    // Better BibTeX names these from Zotero's collections; they need not
    // exist yet.
    for kept in ["library.bib", "library-Chapter One.bib", "LIBRARY-Methods.BIB"] {
        assert!(found.keeps(&thesis.join(kept)), "{kept}");
    }
    assert!(!found.keeps(&thesis.join("library-Chapter One.json")));
    assert!(!found.keeps(&sandbox_path.join("library-Chapter One.bib")));
    // With the default separator, `-`, none sit in folders.
    let nested = thesis.join("library/Chapter One/Sources.bib");
    assert!(!found.keeps(&nested));
    // An export that is not recursive keeps only its own file.
    assert!(found.keeps(&notes.join("plain.bib")));
    assert!(!found.keeps(&notes.join("plain-Reading.bib")));

    // A `/` separator makes folders below the export's.
    sandbox.write(
        &root.join("Profiles/one/prefs.js"),
        &(jobs + "user_pref(\"extensions.zotero.translators.better-bibtex.autoExportPathReplaceDirSep\", \"/\");\n"),
    );
    let found = better_bibtex(&roots);
    assert!(found.keeps(&nested));
    assert!(!found.keeps(&notes.join("Reading/plain.bib")));
}

#[test]
fn a_profiles_linked_attachment_base_folder_is_found_when_absolute() {
    for (pref, expected) in [
        ("/Synthetic/論文 \"A\"", Some("/Synthetic/論文 \"A\"")),
        ("relative/papers", None),
        ("", None),
    ] {
        let sandbox = Sandbox::new();
        let appdata = sandbox.0.join("roaming");
        let root = profile_root(Platform::Linux, &sandbox.0, &appdata);
        sandbox.write(&root.join("profiles.ini"), "[General]\nStartWithLastProfile=1\n[Profile0]\nName=synthetic\nIsRelative=1\nPath=Profiles/test.default\nDefault=1\n");
        let pref = pref.replace('\\', "\\\\").replace('"', "\\\"");
        sandbox.write(
            &root.join("Profiles/test.default/prefs.js"),
            &format!("user_pref(\"extensions.zotero.baseAttachmentPath\", \"{pref}\");\nuser_pref(\"extensions.zotero.saveRelativeAttachmentPath\", true);\n"),
        );
        let result = discover(&DiscoveryRoots::new(Platform::Linux, sandbox.0.clone(), Some(appdata)));
        assert_eq!(result.directories[0].path(), sandbox.0.join("Zotero"));
        assert_eq!(result.directories[0].base_folder(), expected.map(Path::new), "{pref}");
    }
}
