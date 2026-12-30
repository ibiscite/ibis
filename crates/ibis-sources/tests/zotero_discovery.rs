#![cfg(test)]
use ibis_sources::zotero_local::discovery::{DiscoveryRoots, Platform, RecursiveExport, better_bibtex, discover};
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
fn paths_are_redacted_from_debug_and_diagnostics() {
    let secret = PathBuf::from("/synthetic-do-not-print");
    let roots = DiscoveryRoots::new(Platform::Linux, secret.clone(), None);
    let result = discover(&roots);
    let debug = format!("{roots:?} {result:?}");
    assert!(!debug.contains("synthetic-do-not-print"));
    assert!(debug.contains("redacted"));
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
    assert_eq!(
        result.warnings,
        [ibis_sources::zotero_local::discovery::Warning::NotRegularFile]
    );
    assert!(result.directories.is_empty());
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
    let sandbox_path = ibis_sources::real_path(&sandbox.0).unwrap();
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
