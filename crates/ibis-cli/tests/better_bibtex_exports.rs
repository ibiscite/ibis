//! One writer for each `.bib` (0079): Ibis refuses to change a file that
//! Better BibTeX's automatic export rewrites from Zotero, and says why.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const BIB: &str = "@book{zeta2026,\n  title = {Invented Tides},\n  year = {2026}\n}\n\n\
@book{alpha2024,\n  title = {An Invented Field Guide},\n  year = {2024}\n}\n";

/// Give `home` one Zotero profile whose preferences list `jobs`, as
/// `(path, enabled)` pairs, the way Better BibTeX 9 stores them.
fn better_bibtex(home: &TestHome, jobs: &[(&Path, Option<bool>)]) {
    let profiles = if cfg!(target_os = "macos") {
        home.path().join("Library/Application Support/Zotero")
    } else if cfg!(windows) {
        // TestHome points APPDATA at its config folder.
        home.config_dir().join("Zotero/Zotero")
    } else {
        home.path().join(".zotero/zotero")
    };
    let profile = profiles.join("Profiles/invented.default");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profiles.join("profiles.ini"),
        "[Profile0]\nName=default\nIsRelative=1\nPath=Profiles/invented.default\nDefault=1\n",
    )
    .unwrap();
    let mut prefs = String::from(
        "user_pref(\"extensions.zotero.translators.better-bibtex.citekeyFormat\", \"auth.lower + year\");\n",
    );
    for (n, (path, enabled)) in jobs.iter().enumerate() {
        let mut job = serde_json::json!({"type": "library", "id": 1, "path": path, "status": "done"});
        if let Some(enabled) = enabled {
            job["enabled"] = (*enabled).into();
        }
        // The job is JSON inside a preference string.
        let value = serde_json::to_string(&job.to_string()).unwrap();
        prefs.push_str(&format!(
            "user_pref(\"extensions.zotero.translators.better-bibtex.autoExport.job{n}\", {value});\n"
        ));
    }
    std::fs::write(profile.join("prefs.js"), prefs).unwrap();
}

fn library(home: &TestHome, name: &str) -> PathBuf {
    let path = home.path().join(name);
    std::fs::write(&path, BIB).unwrap();
    path
}

/// `ibis bib fix PATH --sort --yes`: exit code and everything it printed.
fn sort(home: &TestHome, path: &Path) -> (i32, String) {
    let output = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["bib", "fix"])
        .arg(path)
        .args(["--sort", "--yes"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap(),
    )
}

#[test]
fn a_file_better_bibtex_exports_is_left_alone_with_the_reason() {
    let home = TestHome::new().unwrap();
    let kept = library(&home, "kept.bib");
    better_bibtex(&home, &[(&kept, None)]);
    let (code, errors) = sort(&home, &kept);
    assert_ne!(code, 0, "{errors}");
    assert!(errors.contains("Better BibTeX"), "{errors}");
    assert!(errors.contains("Make the change in Zotero"), "{errors}");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), BIB, "the file is unchanged");
}

#[test]
fn other_files_and_switched_off_exports_are_written() {
    let home = TestHome::new().unwrap();
    let paused = library(&home, "paused.bib");
    let own = library(&home, "own.bib");
    let elsewhere = home.path().join("elsewhere.bib");
    better_bibtex(&home, &[(&paused, Some(false)), (&elsewhere, Some(true))]);
    for path in [&paused, &own] {
        let (code, errors) = sort(&home, path);
        assert_eq!(code, 0, "{errors}");
        let sorted = std::fs::read_to_string(path).unwrap();
        assert!(sorted.find("alpha2024") < sorted.find("zeta2026"), "{sorted}");
    }
}

#[test]
fn the_job_names_the_file_however_its_path_is_spelled() {
    let home = TestHome::new().unwrap();
    let kept = library(&home, "kept.bib");
    std::fs::create_dir(home.path().join("thesis")).unwrap();
    // Through a parent folder and `..`, as a person may have typed it.
    let roundabout = home.path().join("thesis/../kept.bib");
    better_bibtex(&home, &[(&roundabout, Some(true))]);
    let (code, errors) = sort(&home, &kept);
    assert_ne!(code, 0, "{errors}");
    #[cfg(unix)]
    {
        // A link to the kept file reaches the same file.
        let link = home.path().join("link.bib");
        std::os::unix::fs::symlink(&kept, &link).unwrap();
        let (code, errors) = sort(&home, &link);
        assert_ne!(code, 0, "{errors}");
    }
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), BIB);
}

#[test]
fn unreadable_zotero_preferences_do_not_block_writes() {
    let home = TestHome::new().unwrap();
    let own = library(&home, "own.bib");
    better_bibtex(&home, &[]);
    let prefs = if cfg!(target_os = "macos") {
        home.path()
            .join("Library/Application Support/Zotero/Profiles/invented.default/prefs.js")
    } else if cfg!(windows) {
        home.config_dir()
            .join("Zotero/Zotero/Profiles/invented.default/prefs.js")
    } else {
        home.path().join(".zotero/zotero/Profiles/invented.default/prefs.js")
    };
    std::fs::write(prefs, "user_pref(not valid").unwrap();
    let (code, errors) = sort(&home, &own);
    assert_eq!(code, 0, "{errors}");
}
