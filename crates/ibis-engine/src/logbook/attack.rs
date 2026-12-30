//! Run each probe with a temporary HOME as even the last .bib check
//! consults Better BibTeX discovery. Red assertions are the promises under test.
use super::*;
use crate::test_support::TestHome;
use crate::write::{project, undo};
use ibis_core::contract::{Language, Record as Work};
use std::fs;
use std::process::Command;

fn test_command(cmd: &mut Command, name: &str) {
    cmd.args(["--exact", &format!("logbook::attack::{name}"), "--nocapture"]);
}

fn run(cmd: &mut Command) {
    let output = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

macro_rules! probe {
    ($name:ident, $p:ident, $body:block) => {
        #[test]
        fn $name() {
            let name = stringify!($name);
            if std::env::var("IBIS_ATTACK").as_deref() != Ok(name) {
                let home = TestHome::new().unwrap();
                let mut cmd = home.command(std::env::current_exe().unwrap());
                test_command(&mut cmd, name);
                run(cmd.env("IBIS_ATTACK", name));
                return;
            }
            let $p = Paper::new();
            $body
        }
    };
}

struct Paper {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: Proposals,
    book: Logbook,
}

impl Paper {
    fn new() -> Self {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("refs.bib");
        fs::write(&path, "").unwrap();
        let store = Proposals::beside(&dir.path().join("settings.json"));
        Self {
            _dir: dir,
            path,
            book: store.logbook(),
            store,
        }
    }

    fn save(&self, text: &str) {
        fs::write(&self.path, text).unwrap()
    }

    fn read(&self) -> String {
        fs::read_to_string(&self.path).unwrap()
    }

    fn works(&self, keys: &[&str]) -> Vec<Work> {
        let source = self.path.with_file_name("library.bib");
        let text: String = keys
            .iter()
            .map(|k| {
                format!("@book{{{k},title={{Invented {k}}},author={{Vale, Ada}},year=2026,doi={{10.5555/{k}}}}}\n")
            })
            .collect();
        fs::write(&source, text).unwrap();
        let read = project::keys(&source, None);
        keys.iter().map(|k| read.record(k).unwrap().clone()).collect()
    }

    fn attempt(&self, keys: &[&str], stands: impl Fn() -> bool) -> Result<Option<project::Appended>, WriteError> {
        let works = self.works(keys);
        let file = project::fresh(&self.path, None)?;
        project::append(
            &self.store,
            &file,
            &works.iter().collect::<Vec<_>>(),
            &stands,
            &Cancellation::default(),
        )
    }

    fn add(&self, keys: &[&str]) -> Fingerprint {
        self.attempt(keys, || true).unwrap().unwrap().undo
    }

    fn undo(&self, id: &Fingerprint) -> Result<undo::Undone, WriteError> {
        undo::undo(&self.store, &self.path, id, &Cancellation::default())
    }

    fn news(&self) -> Option<String> {
        self.store.interrupted(Language::English)
    }

    fn engine(&self) -> crate::Engine {
        crate::Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(self.path.with_file_name("settings.json"))
            .with_documents_in_process()
    }
}

probe!(reordered, p, {
    // A formatter moved the last entry to the top and left one LF between entries.
    p.save("% Header\n");
    let id = p.add(&["cedar", "oak"]);
    let text = p.read();
    let file = ibis_sources::bibtex_edit::BibFile::read(&text).unwrap();
    let entry = |k| file.entry(k).unwrap().text();
    p.save(&format!("% Header\n{}\n{}", entry("oak"), entry("cedar")));
    p.undo(&id).unwrap();
    assert_eq!(p.read(), "% Header\n");
});

probe!(same_save, p, {
    // Another writer exports exactly the planned file before the guard refuses the write.
    let stage = p.path.with_file_name("refs.bib.tmp-1");
    let result = p.attempt(&["cedar"], || {
        fs::copy(&stage, &p.path).unwrap();
        false
    });
    let theirs = p.read();
    assert!(theirs.contains("cedar"));
    if let Ok(Some(receipt)) = result {
        p.undo(&receipt.undo).unwrap();
    }
    assert_eq!(p.read(), theirs);
});

probe!(stage_replaced, p, {
    let old = "@book{kept,title={Ten years of notes}}\n";
    p.save(old);
    let result = p.attempt(&["cedar"], || {
        // A sync client replaces the stage by name after the flush.
        let copy = p.path.with_file_name("conflicted copy.bib");
        fs::write(&copy, "@book{cedar,title={Other work},doi={10.5555/wrong}}\n").unwrap();
        fs::rename(copy, p.path.with_file_name("refs.bib.tmp-1")).unwrap();
        true
    });
    let state = result.ok().flatten().map(|r| p.book.record(&r.undo).unwrap().states);
    assert!(p.read().contains(old), "record={state:?}, file={}", p.read());
});

probe!(macro_links, p, {
    let id = p.add(&["cedar", "oak"]);
    let other = "@string{parent = \"cedar\"}\n@inbook{chapter,title={One},crossref=parent}\n@misc{child,xdata=\"o\" # \"ak\"}\n";
    p.save(&(p.read() + other));
    let _ = p.undo(&id);
    let text = p.read();
    assert!(text.contains("@book{cedar,") && text.contains("@book{oak,"), "{text}");
});

probe!(alias, p, {
    let work = p.works(&["cedar"]).remove(0);
    let engine = p.engine();
    let cancel = Cancellation::default();
    engine
        .open_file(&p.path.with_file_name("library.bib"), &cancel)
        .unwrap();
    let writing: crate::settings::writings::Writing = serde_json::from_value(serde_json::json!({
        "name":"Draft","format":"pandoc","bibliography":p.path,"followed":true
    }))
    .unwrap();
    let request = crate::request::KeyCitationRequest {
        strict: false,
        keys: vec!["cedar".into()],
        output: writing.format.clone(),
        form: Default::default(),
        keep_order: false,
        output_locale: None,
    };
    let citation = engine.cite_writing_keys(&writing, &request, &cancel).unwrap();
    assert!(citation.citation.text.contains("@cedar"));
    let Some(crate::ProjectMutation::Appended { undo: id, .. }) = citation.bibliography.unwrap().mutation else {
        panic!("expected citation with its reference")
    };
    p.save(&(p.read() + "@book{other,ids={cedar},title={Other work},doi={10.5555/wrong}}\n"));
    assert_eq!(project::keys(&p.path, None).named("cedar").count(), 2);
    let _ = p.undo(&id);
    let read = project::keys(&p.path, None);
    assert!(
        read.record("cedar").is_some()
            || !read
                .named("cedar")
                .any(|r| ibis_sources::project::another_work(&work, r)),
        "cedar now means another work"
    );
});

fn merge_draft(p: &Paper, draft: PathBuf) {
    use crate::{request::BibRequest, write::bibtools::BibResult};
    let other = p.path.with_file_name("more.bib");
    fs::write(&other, "@book{elm,title={New trees}}\n").unwrap();
    fs::write(&draft, "See [@cedar].").unwrap();
    let engine = p.engine();
    let cancel = Cancellation::default();
    assert!(
        engine
            .manuscript_citations(&draft, &cancel)
            .unwrap()
            .places
            .iter()
            .any(|(key, _)| key == "cedar")
    );
    let merge = |apply| {
        engine
            .bib(
                &BibRequest::Merge {
                    path: p.path.clone(),
                    other: other.clone(),
                    documents: vec![draft.clone()],
                    change_text: false,
                    take: vec![],
                    leave: vec![],
                    revision: None,
                    apply,
                },
                &cancel,
            )
            .unwrap()
    };
    let BibResult::Preview(preview) = merge(None) else {
        panic!("no review")
    };
    assert!(matches!(merge(Some(preview.changes.confirm)), BibResult::Applied(_)));
}

probe!(merge, p, {
    let id = p.add(&["cedar"]);
    let draft = p.path.with_file_name("draft.md");
    merge_draft(&p, draft.clone());
    assert!(p.read().contains("elm"));
    let _ = p.undo(&id);
    assert!(
        p.read().contains("cedar"),
        "orphaned {} in {}",
        fs::read_to_string(draft).unwrap(),
        p.read()
    );
});

probe!(partial, p, {
    let id = p.add(&["cedar", "oak"]);
    p.save(&(p.read() + "@inbook{chapter,crossref={cedar}}\n"));
    let left = p.undo(&id).unwrap();
    assert!(!p.read().contains("@book{oak,"));
    let record = p.book.record(&id).unwrap();
    assert_eq!(
        record.states[0],
        [State::Left(Why::Used("chapter".into())), State::TakenBack]
    );
    let words = crate::catalogue::left(Some(Language::English), &[], &left.claims).unwrap();
    let plain = words.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(
        plain,
        "Took back oak. No text in the file’s folder needs it. cedar stays, because chapter still uses it."
    );
});

probe!(offer, p, {
    let id = p.add(&["cedar", "oak"]);
    let original = p.read();
    p.save(&(original + "@inbook{chapter,crossref={cedar}}\n"));
    assert!(!p.undo(&id).unwrap().refused());
    p.save(&p.read().replace("@inbook{chapter,crossref={cedar}}\n", ""));
    let offered = undo::offer(&p.store, &id).is_some();
    // The record still works when addressed directly.
    p.undo(&id).unwrap();
    assert!(!p.read().contains("cedar"));
    assert!(offered, "a usable Undo disappeared");
});

probe!(absent, p, {
    let id = p.add(&["cedar"]);
    p.save("% co-author removed it\n");
    let settings = p.path.with_file_name("settings.json");
    let claims = crate::abilities::changes::undo(&p.engine(), &settings, id.as_str(), &Cancellation::default());
    let claims = claims.unwrap().unwrap();
    assert_eq!(p.book.record(&id).unwrap().states[0], [State::Gone]);
    assert_eq!(claims.iter().map(|claim| claim.is).collect::<Vec<_>>(), [Became::Gone]);
});

probe!(lost, p, {
    p.add(&["cedar"]);
    fs::remove_dir_all(&p.book.dir).unwrap();
    assert!(p.book.is_lost());
    // The command line writes before the desktop starts.
    p.add(&["oak"]);
    assert!(p.news().is_some(), "loss was forgotten");
});

probe!(closed_tail, p, {
    let id = p.add(&["cedar"]);
    let path = p.book.place(&id);
    let bytes = fs::read_to_string(&path).unwrap();
    let (before, _) = bytes.rsplit_once("\"done\"").unwrap();
    fs::write(&path, before).unwrap();
    let said = p.news();
    assert!(
        said.as_ref().is_some_and(|s| s.contains(id.as_str())),
        "warning={said:?}, states={:?}",
        p.book.record(&id).map(|r| r.states)
    );
});

probe!(versions, p, {
    let id = p.add(&["cedar"]);
    let path = p.book.place(&id);
    let bytes = fs::read_to_string(&path).unwrap();
    let old = p.read();
    for version in [0, 2, 999] {
        fs::write(&path, bytes.replace("\"logbook\":1", &format!("\"logbook\":{version}"))).unwrap();
        assert_eq!(
            p.attempt(&["oak"], || true).err().unwrap().kind(),
            WriteProblem::NewerIbis
        );
        assert_eq!(p.read(), old);
    }
    fs::write(&path, "{").unwrap();
    assert!(p.news().unwrap().contains(id.as_str()));
});

probe!(io_formats, p, {
    for text in [
        "\u{feff}@string{press = \"Pier\"}\r\n@preamble{\"Test\"}\n@comment{notes}\r\n@book{old,publisher=press}\r\nbetween\n@book{last,title={Last}}",
        "@book(old,\r\n  title={Old},\r\n  year=1988\r\n)",
        "% no final newline",
        "\u{feff}",
        "",
    ] {
        p.save(text);
        let id = p.add(&["cedar", "oak"]);
        assert!(p.read().starts_with(text));
        p.undo(&id).unwrap();
        assert_eq!(p.read(), text);
        assert!(p.undo(&id).is_err());
    }
    for bytes in [b"\xff\xfe@\0b\0o\0o\0k\0".as_slice(), b"@book{old,title={Caf\xe9}}"] {
        fs::write(&p.path, bytes).unwrap();
        assert!(p.attempt(&["cedar"], || true).is_err());
        assert_eq!(fs::read(&p.path).unwrap(), bytes);
    }
    for text in [
        "@book{,title={Empty}}",
        "@book{title={No key}}",
        "@book{cedar,title={A}}\n@book{cedar,title={B}}",
        "@book{Cedar,title={A}}\n@book{cedar,title={B}}",
    ] {
        p.save(text);
        if let Ok(Some(r)) = p.attempt(&["cedar"], || true) {
            p.undo(&r.undo).unwrap();
        }
        assert_eq!(p.read(), text);
    }
    fs::File::create(&p.path)
        .unwrap()
        .set_len(ibis_sources::MAX_LIBRARY_BYTES + 1)
        .unwrap();
    assert!(p.attempt(&["oak"], || true).is_err());
});

probe!(order, p, {
    let a = p.add(&["cedar"]);
    let b = p.add(&["oak"]);
    p.undo(&a).unwrap();
    assert!(p.read().contains("oak"));
    p.undo(&b).unwrap();
    assert!(!p.read().contains("oak"));
    let first = p.add(&["first"]);
    for i in 0..MAX_UNDO {
        p.add(&[&format!("key{i}")]);
    }
    assert!(!p.book.record(&first).unwrap().change.steps[0].edits[0].has_way_back());
    assert!(p.undo(&first).is_err() && p.read().contains("first"));
});

probe!(a_request_without_an_answer_keeps_its_words_no_longer_than_an_undo, p, {
    let text = |words: &str| Text {
        bytes: None,
        print: Fingerprint::of_bytes(words.as_bytes()),
        text: Some(words.into()),
        around: None,
    };
    let step = Step {
        document: Document::Zotero {
            library: serde_json::from_value("library".into()).unwrap(),
        },
        edits: vec![Edit {
            spot: "ABCD2345".into(),
            before: None,
            after: Some(text("Invented words")),
            at: None,
            needs: vec![],
        }],
        ..p.list("refs.bib", TREE)
    };
    let lost = p
        .book
        .send_each(plan(vec![step]), |_| Err(WriteProblem::ZoteroWrite.into()));
    assert!(lost.is_err());
    let kept = || {
        let files = fs::read_dir(p.book.dir()).unwrap();
        let mut files = files.map(|file| fs::read_to_string(file.unwrap().path()).unwrap());
        files.any(|text| text.contains("Invented words"))
    };
    assert!(kept(), "its answer can still come");
    for i in 0..MAX_UNDO {
        p.add(&[&format!("key{i}")]);
    }
    assert!(!kept());
});

probe!(moves, p, {
    let moved = p.path.with_file_name("moved.bib");
    let other = p.path.with_file_name("refs (conflicted copy).bib");
    p.save("% original\n");
    fs::write(&other, "% different\n").unwrap();
    assert!(
        p.attempt(&["cedar"], || {
            fs::rename(&p.path, &moved).unwrap();
            true
        })
        .is_err()
    );
    assert!(!p.path.exists());
    fs::rename(&moved, &p.path).unwrap();
    let id = p.add(&["cedar"]);
    fs::rename(&p.path, &moved).unwrap();
    assert!(p.undo(&id).is_err());
    assert!(fs::read_to_string(&moved).unwrap().contains("cedar"));
    fs::rename(&moved, &p.path).unwrap();
    p.undo(&id).unwrap();
    assert_eq!(p.read(), "% original\n");
    assert_eq!(fs::read_to_string(other).unwrap(), "% different\n");
});

#[cfg(unix)]
fn mode(path: &Path, bits: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(bits)).unwrap();
}

/// No permission holds the root user of a container back.
#[cfg(unix)]
fn as_root(p: &Paper) -> bool {
    use std::os::unix::fs::MetadataExt;
    p.path.metadata().unwrap().uid() == 0
}

#[cfg(unix)]
probe!(permissions, p, {
    use std::os::unix::fs::{PermissionsExt, symlink};
    if as_root(&p) {
        return;
    }
    mode(&p.path, 0o444);
    assert!(p.attempt(&["cedar"], || true).is_err());
    mode(&p.path, 0o640);
    let id = p.add(&["cedar"]);
    assert_eq!(p.path.metadata().unwrap().permissions().mode() & 0o777, 0o640);
    let moved = p.path.with_file_name("original.bib");
    fs::rename(&p.path, &moved).unwrap();
    symlink(&moved, &p.path).unwrap();
    assert!(p.attempt(&["oak"], || true).is_err());
    fs::remove_file(&p.path).unwrap();
    fs::rename(moved, &p.path).unwrap();
    p.undo(&id).unwrap();
    for dir in [p.book.dir.as_path(), p.path.parent().unwrap()] {
        mode(dir, 0o500);
        let result = p.attempt(&["cedar"], || true);
        mode(dir, 0o700);
        assert!(result.is_err());
        assert!(p.read().is_empty());
    }
});

#[cfg(unix)]
probe!(hard_link, p, {
    let alias = p.path.with_file_name("also-used.bib");
    fs::hard_link(&p.path, &alias).unwrap();
    let _ = p.attempt(&["cedar"], || true);
    assert_eq!(
        p.read(),
        fs::read_to_string(alias).unwrap(),
        "two names now give different bibliographies"
    );
});

#[cfg(target_os = "macos")]
probe!(finder, p, {
    let attr = "com.apple.metadata:_kMDItemUserTags";
    let tags = r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><array><string>Invented</string></array></plist>"#;
    let xattr = |args: &[&str]| Command::new("/usr/bin/xattr").args(args).arg(&p.path).output().unwrap();
    let custom = "org.example.invented";
    for (name, value) in [(attr, tags), (custom, "notes")] {
        assert!(xattr(&["-w", name, value]).status.success());
    }
    let get = || [attr, custom].map(|name| xattr(&["-p", name]).stdout);
    let before = get();
    assert!(before.iter().all(|s| !s.is_empty()));
    p.add(&["cedar"]);
    assert_eq!(get(), before);
});

// The child shares the parent's files and profile. A pipe holds it at the
// actual last check with the writer lock held and the staged bytes flushed.
#[test]
fn worker() {
    let Ok(action) = std::env::var("IBIS_ATTACK_WORKER") else {
        return;
    };
    let root = std::env::current_dir().unwrap();
    assert!(root.starts_with(ibis_sources::real_path(&std::env::temp_dir()).unwrap()));
    let path = root.join("refs.bib");
    let store = Proposals::beside(&root.join("settings.json"));
    let file = project::fresh(&path, None).unwrap();
    let source = project::keys(&root.join("library.bib"), None);
    let works = [source.record("cedar").unwrap()];
    let stands = || {
        if action == "stop" {
            println!("STAGED");
            std::io::stdout().flush().unwrap();
            std::io::stdin().read_line(&mut String::new()).unwrap();
            std::process::exit(23);
        }
        true
    };
    let result = project::append(&store, &file, &works, &stands, &Cancellation::default());
    match action.as_str() {
        "record" => assert_eq!(result.err().unwrap().kind(), WriteProblem::NotSaved),
        "stage" => assert_eq!(result.err().unwrap().kind(), WriteProblem::NotWritten),
        _ => panic!("did not reach stop"),
    }
}

#[cfg(unix)]
probe!(two_processes, p, {
    use std::io::BufRead;
    use std::process::Stdio;
    let _ = p.works(&["cedar"]);
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    test_command(&mut cmd, "worker");
    let mut writer = cmd
        .current_dir(p.path.parent().unwrap())
        .env("IBIS_ATTACK_WORKER", "stop")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = std::io::BufReader::new(writer.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("STAGED") {
        assert_ne!(stdout.read_line(&mut line).unwrap(), 0, "{line}");
    }
    let busy = p.attempt(&["cedar"], || true).err().map(|e| e.kind());
    drop(writer.stdin.take());
    assert_eq!(writer.wait().unwrap().code(), Some(23));
    assert_eq!(busy, Some(WriteProblem::NotSaved));
    assert!(p.read().is_empty());
    let id = p.add(&["cedar"]);
    assert_eq!(p.read().matches("@book{cedar,").count(), 1);
    p.undo(&id).unwrap();
    assert!(p.read().is_empty());
    assert!(
        !p.path.with_file_name("refs.bib.tmp-1").exists(),
        "a full copy survived restart and Undo"
    );
});

#[cfg(unix)]
probe!(short_writes, p, {
    let _ = p.works(&["cedar"]);
    // Only this child is limited. Ignore SIGXFSZ so write_all sees EFBIG. A Mac
    // doesn't hold lines added at the end to the limit: `full_disk` has those.
    let limited = |action: &str, limit: usize| {
        let mut cmd = Command::new("python3");
        cmd.args([
            "-I",
            "-c",
            "import os,resource,signal,sys
signal.signal(signal.SIGXFSZ,signal.SIG_IGN)
n=int(sys.argv[1])
resource.setrlimit(resource.RLIMIT_FSIZE,(n,n))
os.execv(sys.argv[2],sys.argv[2:])",
        ])
        .arg(limit.to_string())
        .arg(std::env::current_exe().unwrap())
        .current_dir(p.path.parent().unwrap())
        .env("IBIS_ATTACK_WORKER", action);
        test_command(&mut cmd, "worker");
        run(&mut cmd);
        drop(p.store.lock().unwrap());
    };
    limited("record", 32);
    assert!(p.read().is_empty());
    p.save(&format!("% {}\n", "x".repeat(8192)));
    let old = p.read();
    limited("stage", 2048);
    assert_eq!(p.read(), old);
});

#[cfg(unix)]
probe!(cleanup, p, {
    if as_root(&p) {
        return;
    }
    // Make the close rename fail, then give the directory back to recovery.
    let result = p.attempt(&["cedar"], || {
        mode(&p.book.dir, 0o500);
        true
    });
    mode(&p.book.dir, 0o700);
    let id = result.unwrap().unwrap().undo;
    assert!(p.book.is_open());
    drop(p.store.lock().unwrap());
    assert_eq!(p.read().matches("@book{cedar,").count(), 1);
    p.undo(&id).unwrap();
    assert_eq!(p.read(), "");
});

probe!(stopped_undo, p, {
    let id = p.add(&["cedar"]);
    // Persist precisely the two operations in undo just before carry_out.
    // The Ibis process stops without sending an order.
    {
        let _files = p.store.lock().unwrap();
        let _turn = p.book.turn().unwrap();
        let open = p.book.dir.join(format!("{OPEN}{}", id.as_str()));
        disk::rename(&p.book.place(&id), &open).unwrap();
        let line = Line::Undo {
            originals: vec![],
            states: vec![vec![State::TakingBack]],
            marks: vec![None],
            at: now(),
        };
        p.book.add(&id, &line, true).unwrap();
    }
    p.save("% Someone else replaced the bibliography\n@book{elm,title={Other}}\n");
    let _ = p.news();
    assert_ne!(p.book.record(&id).unwrap().states[0], [State::TakenBack]);
});

probe!(queue, p, {
    let works = p.works(&["cedar", "oak"]);
    let settle = || project::settle(&p.store, &p.path, None, &works, Undo::Here, &|| true, |_| {});
    let first = settle();
    assert!(first.open.is_empty() && first.undo.is_some());
    let written = p.read();
    let second = settle();
    assert!(second.open.is_empty() && second.undo.is_none());
    assert_eq!(p.read(), written);
    assert_eq!(p.book.undoable().len(), 1);
    p.save("@book{cedar,title={Other},doi={10.5555/unrelated}}\n");
    let clash = settle();
    assert!(matches!(clash.open.as_slice(), [(0, project::Unsettled::Clash(_))]));
    assert!(p.read().contains("unrelated") && p.read().contains("oak"));
});

probe!(cancelled_stage, p, {
    let stage = p.path.with_file_name("refs.bib.tmp-1");
    let other = p.path.with_file_name("incoming.bib");
    fs::write(&other, "% Elsewhere's only copy\n").unwrap();
    let result = p.attempt(&["cedar"], || {
        fs::rename(&other, &stage).unwrap();
        false
    });
    assert!(result.is_err() && p.read().is_empty());
    assert_eq!(
        fs::read_to_string(stage).as_deref().ok(),
        Some("% Elsewhere's only copy\n")
    );
});

/// A real, tiny disk, filled before the write, at its last look, and before Undo.
#[test]
fn full_disk() {
    let Ok(disk) = std::env::var("IBIS_ATTACK_DISK") else {
        return;
    };
    let disk = PathBuf::from(disk);
    let filler = disk.join("filler");
    let fill = || {
        let mut file = fs::OpenOptions::new().create(true).append(true).open(&filler).unwrap();
        for size in [65536, 4096, 512, 1] {
            while file.write_all(&vec![7; size]).is_ok() && file.sync_all().is_ok() {}
        }
    };
    let free = || drop(fs::remove_file(&filler));
    let dir = tempfile::tempdir_in(&disk).unwrap();
    let path = dir.path().join("refs.bib");
    let old = format!("% {}\n", "x".repeat(9000));
    fs::write(&path, &old).unwrap();
    let store = Proposals::beside(&dir.path().join("settings.json"));
    let p = Paper {
        path: path.clone(),
        book: store.logbook(),
        store,
        _dir: dir,
    };
    let works = p.works(&["cedar"]);
    let add = |stands: &dyn Fn() -> bool| {
        let file = project::fresh(&path, None)?;
        project::append(
            &p.store,
            &file,
            &works.iter().collect::<Vec<_>>(),
            stands,
            &Cancellation::default(),
        )
    };
    fill();
    let before = add(&|| true).err().map(|e| e.kind());
    println!(
        "FULL before: {before:?} same={} open={}",
        p.read() == old,
        p.book.is_open()
    );
    free();
    let during = add(&|| {
        fill();
        true
    });
    println!(
        "FULL during: {:?} entries={} states={:?} open={}",
        during.as_ref().map(|r| r.is_some()).map_err(|e| e.kind()),
        p.read().matches("@book{cedar,").count(),
        p.book
            .places()
            .iter()
            .map(|(id, ..)| p.book.record(id).map(|r| r.states))
            .collect::<Vec<_>>(),
        p.book.is_open()
    );
    free();
    drop(p.store.lock().unwrap());
    let id = p.book.undoable().pop().map(|(id, _)| id);
    println!("FULL settled: undoable={} news={:?}", id.is_some(), p.news());
    let Some(id) = id else { return };
    fill();
    let undo = p.undo(&id).map(|u| u.claims).map_err(|e| e.kind());
    println!(
        "FULL undo: {undo:?} entries={} intact={}",
        p.read().matches("@book{cedar,").count(),
        p.read().starts_with(&old)
    );
    free();
    drop(p.store.lock().unwrap());
    let again = p.undo(&id).map(|u| u.claims).map_err(|e| e.kind());
    println!("FULL undo again: {again:?} same={}", p.read() == old);
}

// What Astra’s second attack found, and what held.
const TREE: &str = "@book{cedar,title={Invented Cedar}}\n";
const LEAF: &str = "@inbook{leaf,crossref={cedar}}\n";
const OAK: &str = "@book{oak,title={Invented Oak}}\n";

fn plan(steps: Vec<Step>) -> Change {
    Change {
        action: "invent".into(),
        title: "Invent".into(),
        proposed_by: None,
        answers: None,
        yes: Fingerprint::of_bytes(b"shown"),
        renamed: vec![],
        undo: Undo::Here,
        steps,
    }
}

impl Paper {
    fn list(&self, name: &str, text: &str) -> Step {
        let path = self.path.with_file_name(name);
        fs::write(&path, "").unwrap();
        bib::step(&ibis_sources::real_path(&path).unwrap(), Some(""), text).unwrap()
    }

    fn draft(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.path.with_file_name(name), text).unwrap();
    }

    fn keep_cedar(&self, id: &Fingerprint) {
        let result = self.undo(id);
        assert!(self.read().contains("@book{cedar,"), "Undo returned {result:?}");
    }

    // A stop after the durable Undo line, before the first write.
    fn start_undo(&self, _files: &Locked, id: &Fingerprint) -> Record {
        let _turn = self.book.turn().unwrap();
        let open = self.book.dir.join(format!("{OPEN}{}", id.as_str()));
        disk::rename(&self.book.place(id), &open).unwrap();
        let undo = Line::Undo {
            originals: vec![],
            states: vec![vec![State::TakingBack]],
            marks: vec![Some(Fingerprint::of_bytes(b""))],
            at: now(),
        };
        self.book.add(id, &undo, true).unwrap();
        self.book.record(id).unwrap()
    }
}

probe!(typst_cite_in_a_printed_binding, p, {
    let id = p.add(&["cedar"]);
    p.draft(
        "book.typ",
        "#let source = cite(<cedar>)\n#source\n#bibliography(\"refs.bib\")",
    );
    p.keep_cedar(&id);
});

probe!(natbib_alias_is_a_citation, p, {
    let id = p.add(&["cedar"]);
    p.draft(
        "book.tex",
        r"\defcitealias{cedar}{Study I}\citepalias{cedar}\bibliography{refs}",
    );
    p.keep_cedar(&id);
});

probe!(utf16_is_not_a_clean_negative, p, {
    let id = p.add(&["cedar"]);
    let text: Vec<_> = "\u{feff}See [@cedar]."
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    p.draft("book.Rmd", text);
    p.keep_cedar(&id);
});

#[cfg(unix)]
probe!(a_text_of_a_kind_ibis_cannot_scan_keeps_what_it_names, p, {
    let id = p.add(&["cedar"]);
    for (name, text) in [
        ("thesis.lyx", "LatexCommand cite\nkey \"cedar\"\n"),
        ("thesis.Rnw", "See \\cite{cedar}."),
        ("notes.org", "See [cite:@cedar]."),
        ("notes.ipynb", "{\"source\": [\"See [@cedar].\"]}"),
    ] {
        p.draft(name, text);
        p.keep_cedar(&id);
        fs::remove_file(p.path.with_file_name(name)).unwrap();
    }
    // Neither what LaTeX makes, a copy of the list, a picture nor another key.
    p.draft("thesis.aux", "\\citation{cedar}");
    p.draft("refs.bib.ibis-backup-1", TREE);
    p.draft("scan.raw", b"\0\0 cedar ");
    p.draft("other.lyx", "key \"cedar-east\"");
    p.undo(&id).unwrap();
    assert!(!p.read().contains("cedar"));
});

probe!(absolute_tex_include_has_a_relative_namesake, p, {
    let id = p.add(&["cedar"]);
    let dir = p.path.parent().unwrap();
    let real = dir.join("parts/one.tex");
    fs::create_dir(dir.join("parts")).unwrap();
    fs::write(&real, r"\cite{cedar}").unwrap();
    // A relative file is no evidence about the absolute input.
    let root = real.ancestors().last().unwrap();
    let shadow = dir.join(real.strip_prefix(root).unwrap());
    fs::create_dir_all(shadow.parent().unwrap()).unwrap();
    fs::write(shadow, "% no citations").unwrap();
    p.draft("book.tex", format!("\\input{{{}}}", real.display()));
    p.keep_cedar(&id);
});

probe!(recovery_rewinds_a_save_made_after_a_good_swap, p, {
    let before = Fingerprint::of_bytes(b"");
    let after = Fingerprint::of_bytes(TREE.as_bytes());
    // The file that came out was exactly the expected one. The editor saw
    // the new entry and saved a further change before recovery.
    let aside = file::aside(&p.path, &before, &after).unwrap();
    fs::write(aside, "").unwrap();
    let latest = format!("{TREE}% Correction after the swap\n");
    p.save(&latest);
    file::settle_beside(&p.store.lock().unwrap(), &p.path).unwrap();
    assert_eq!(p.read(), latest, "report: {:?}", p.news());
});

probe!(open_links_reserve_keys_during_a_rename, p, {
    use crate::request::BibRequest;
    use crate::write::{KeyStyle, bibtools::BibResult};
    let engine = p.engine();
    let fix = |apply| {
        engine
            .bib(
                &BibRequest::Fix {
                    path: p.path.clone(),
                    keys: Some(KeyStyle::AuthorYear),
                    documents: vec![],
                    journals: false,
                    capitals: false,
                    sort: false,
                    files: false,
                    pdfs: false,
                    missing_keys: false,
                    set: vec![],
                    apply,
                },
                &Cancellation::default(),
            )
            .unwrap()
    };
    for link in ["crossref", "xref", "xdata", "related", "entryset"] {
        let leaf = format!("@inbook{{leaf,{link}={{Vale2024}}}}\n");
        p.save(&(leaf.clone() + "@book{other,author={Vale, Ada},year=2024,title={Rocks}}\n"));
        let BibResult::Preview(plan) = fix(None) else {
            panic!("{link}")
        };
        assert!(matches!(fix(Some(plan.changes.confirm)), BibResult::Applied(_)));
        let saved = p.read();
        assert!(
            saved.starts_with(&leaf) && saved.contains("@book{vale2024a,"),
            "{saved}"
        );
    }
});

probe!(open_links_follow_the_string_in_force_at_the_entry, p, {
    let text = "@string{s={o}}\n@inbook{leaf,title={Leaves},crossref=s # {ak}}\n@string{s={x}}\n";
    p.save(text);
    assert!(p.attempt(&["oak"], || true).is_err());
    assert_eq!(p.read(), text);
    p.add(&["xak"]);
    let unread = "@inbook{leaf,title={Leaves},crossref=unknown # {ak}}\n";
    p.save(unread);
    let Err(error) = p.attempt(&["oak"], || true) else {
        panic!("unread link")
    };
    assert_eq!(error.kind(), WriteProblem::Damaged);
    assert_eq!(p.read(), unread);
});

probe!(open_links_in_another_list_keep_a_parent_on_undo, p, {
    let id = p.add(&["cedar"]);
    p.draft("parts.bib", LEAF);
    p.draft("paper.tex", "\\cite{leaf}\n\\bibliography{parts,refs}\n");
    let before = p.read();
    let undo = p.undo(&id).unwrap();
    assert_eq!(p.read(), before);
    assert_eq!(undo.claims[0].is, Became::Used);
    assert!(undo.claims[0].by.as_ref().unwrap().contains("parts.bib"));
    p.draft("paper.tex", "\\bibliography{refs}\n");
    p.undo(&id).unwrap();
    assert_eq!(p.read(), "");
});

probe!(undo_rechecks_a_new_crossref_before_removing_its_parent, p, {
    let id = p.add(&["cedar"]);
    let record = p.book.record(&id).unwrap();
    let step = &record.change.steps[0];
    let carrier = step.document.carrier().unwrap();
    let moves = [Move {
        edit: &step.edits[0],
        back: true,
    }];
    let review = carrier.review(&p.store, &moves, &[]).unwrap();
    assert!(review.needed.is_empty());
    let files = p.store.lock().unwrap();
    let record = p.start_undo(&files, &id);
    let step = record.asked(0);
    let permit = permit(&id, &record, 0, true).unwrap();
    let mut order = step.order(&permit, &record.states[0]);
    order.input = review.input;
    p.save(&(p.read() + "@inbook{leaf,crossref={cedar}}\n"));
    let _ = carrier.carry_out(&order, &|_| permit.check());
    assert!(p.read().contains("@book{cedar,"));
});

probe!(an_older_success_does_not_turn_a_cancelled_retry_into_a_write, p, {
    let id = p.add(&["cedar", "elm"]);
    p.draft("draft.md", "See [@cedar].");
    p.undo(&id).unwrap();
    assert!(p.read().contains("cedar") && !p.read().contains("elm"));
    p.draft("draft.md", "");
    let cancel = Cancellation::default();
    cancel.cancel();
    if let Ok(result) = undo::undo(&p.store, &p.path, &id, &cancel) {
        let words = crate::catalogue::left(Some(Language::English), &[], &result.claims);
        assert!(
            !result
                .claims
                .iter()
                .any(|c| matches!(c.is, Became::Done | Became::TakenBack)),
            "{words:?}"
        );
    }
});

// An earlier change names a draft on a drive that is off, or in a folder that
// hasn't synced. Nobody can tell what it cites.
probe!(a_known_draft_that_is_away_is_not_a_clean_negative, p, {
    let id = p.add(&["cedar"]);
    let list = ibis_sources::real_path(&p.path).unwrap();
    let elsewhere = crate::test_support::scratch().unwrap();
    let draft = ibis_sources::real_path(elsewhere.path()).unwrap().join("second.bib");
    fs::write(&draft, "").unwrap();
    let text = p.read();
    let steps = vec![
        bib::step(&list, Some(&text), &format!("{text}\n@book{{elm,title={{Elm}}}}\n")).unwrap(),
        bib::step(&draft, Some(""), TREE).unwrap(),
    ];
    let files = p.store.lock().unwrap();
    let mut change = plan(steps);
    // Any other document stands in for a manuscript here: only its path counts.
    let away = draft.with_file_name("draft.md");
    change.steps[1].document = Document::Bib { path: away.clone() };
    let other = p.book.begin(change).unwrap();
    let known = p.book.documents_with(&Document::Bib { path: list });
    assert_eq!(known, [away]);
    drop((files, other));
    let cited = needed::Cited::around(
        &p.store,
        &ibis_sources::real_path(&p.path).unwrap(),
        ["cedar".into()],
        &[],
    );
    assert!(
        cited.need("cedar").is_some(),
        "a draft that is away counts as one that doesn't cite"
    );
    let _ = id;
});

probe!(a_merge_forgets_a_draft_it_read_outside_the_folder, p, {
    let id = p.add(&["cedar"]);
    let elsewhere = crate::test_support::scratch().unwrap();
    let draft = elsewhere.path().join("draft.md");
    merge_draft(&p, draft);
    p.keep_cedar(&id);
});

probe!(ordinary_citations_and_cyclic_inputs_keep_only_the_keys_they_use, p, {
    let id = p.add(&["cedar", "pine", "oak", "birch", "elm", "ash", "fir", "yew"]);
    fs::create_dir(p.path.with_file_name("parts")).unwrap();
    p.draft("book.tex", r"\input{parts/one}");
    p.draft(
        "parts/one.tex",
        r"\input{book}\citep[see][p. 5]{cedar,pine} % \cite{yew}",
    );
    p.draft("paper.typ", "@oak and #cite(<birch>) // @yew");
    p.draft("chapter.Rmd", "See [-@elm] and @{ash}.");
    p.draft("more.qmd", "See [@fir].");
    let answer = p.undo(&id).unwrap();
    for claim in &answer.claims {
        let expected = if claim.spot == "yew" {
            Became::TakenBack
        } else {
            Became::Used
        };
        assert_eq!(claim.is, expected, "{claim:?}");
    }
    assert_eq!(answer.claims.len(), 8);
});

probe!(a_huge_include_leaves_the_entry_until_it_can_be_read, p, {
    let id = p.add(&["cedar"]);
    fs::create_dir(p.path.with_file_name("parts")).unwrap();
    p.draft("paper.tex", r"\input{parts/one}");
    let part = p.path.with_file_name("parts/one.tex");
    fs::File::create(&part)
        .unwrap()
        .set_len(ibis_core::contract::MAX_TEXT_BYTES as u64 + 1)
        .unwrap();
    assert_eq!(p.undo(&id).unwrap().claims[0].is, Became::CantTell);
    fs::write(part, "% clear").unwrap();
    assert_eq!(p.undo(&id).unwrap().claims[0].is, Became::TakenBack);
});

#[cfg(unix)]
probe!(a_linked_include_is_not_a_clean_negative, p, {
    let id = p.add(&["cedar"]);
    fs::create_dir(p.path.with_file_name("parts")).unwrap();
    p.draft("paper.tex", r"\input{parts/one}");
    p.draft("parts/real.tex", r"\cite{cedar}");
    std::os::unix::fs::symlink("real.tex", p.path.with_file_name("parts/one.tex")).unwrap();
    p.keep_cedar(&id);
});

#[path = "../../../ibis-sources/tests/support/office.rs"]
mod office;

probe!(a_neighbouring_office_draft_that_ibis_can_read, p, {
    for (file, bytes) in [
        ("draft.docx", office::docx("<w:p><w:r><w:t>[@cedar]</w:t></w:r></w:p>")),
        ("draft.odt", office::odt("<text:p>[@cedar]</text:p>")),
    ] {
        let paper = Paper::new();
        let id = paper.add(&["cedar"]);
        paper.draft(file, bytes);
        let found = p
            .engine()
            .manuscript_citations(&paper.path.with_file_name(file), &Cancellation::default())
            .unwrap();
        assert!(found.places.iter().any(|(key, _)| key == "cedar"));
        paper.keep_cedar(&id);
    }
});

probe!(a_draft_outside_the_search_needs_a_scope_notice, p, {
    let id = p.add(&["cedar"]);
    let elsewhere = crate::test_support::scratch().unwrap();
    fs::write(elsewhere.path().join("draft.md"), "See [@cedar].").unwrap();
    let result = p.undo(&id).unwrap();
    let words = crate::catalogue::left(Some(Language::English), &[], &result.claims).unwrap();
    if !p.read().contains("cedar") {
        let plain = words.replace(['\u{2068}', '\u{2069}'], "");
        assert_ne!(plain, "Took back cedar.", "no indication of which drafts were checked");
    }
});

probe!(a_duplicate_after_append_spares_the_other_independent_undo, p, {
    for key in ["cedar", "Cedar"] {
        let id = p.add(&["cedar", "elm"]);
        let second = format!("@book{{{key},title={{Other work}}}}\n");
        p.save(&(p.read() + &second));
        p.undo(&id).unwrap();
        let now = p.read();
        assert!(
            now.contains(&second) && now.matches("@book{").count() == 2 && !now.contains("elm"),
            "{now}"
        );
        p.save("");
    }
});

probe!(a_second_definition_of_a_string_does_not_block_an_independent_edit, p, {
    let first = "@string{press={Cove}}\n";
    let after = format!("{first}\n{TREE}");
    let step = bib::step(&ibis_sources::real_path(&p.path).unwrap(), Some(""), &after).unwrap();
    let id = p
        .book
        .make(&p.store.lock().unwrap(), plan(vec![step]), &|| Ok(()))
        .unwrap()
        .change;
    let second = "@string{PRESS={Valley}}\n";
    p.save(&(p.read() + second));
    p.undo(&id).unwrap();
    let now = p.read();
    assert!(
        now.contains(first.trim()) && now.contains(second.trim()) && !now.contains("cedar"),
        "{now}"
    );
});

#[cfg(target_os = "linux")]
probe!(replacement_preserves_the_posix_access_list, p, {
    // The ACL mask is the group mode bits. The owning group itself has no access.
    let Ok(set) = Command::new("setfacl")
        .args(["-m", "g::---,m::r--"])
        .arg(&p.path)
        .output()
    else {
        return;
    };
    if !set.status.success() {
        return;
    }
    let acl = || Command::new("getfacl").arg("-c").arg(&p.path).output().unwrap().stdout;
    let original = acl();
    p.add(&["cedar"]);
    assert_eq!(acl(), original);
});

probe!(two_temporary_refusals_do_not_hide_an_undo_forever, p, {
    let id = p.add(&["cedar"]);
    let engine = p.engine();
    let settings = p.path.with_file_name("settings.json");
    p.draft("draft.tex", r"\input{missing}");
    for _ in 0..2 {
        let result = engine
            .undo_named(&settings, Some(&id), &Cancellation::default())
            .unwrap();
        assert_eq!(result.claims[0].is, Became::CantTell);
    }
    p.draft("missing.tex", "% Located again");
    let offered = undo::offer(&p.store, &id).is_some();
    p.undo(&id).unwrap();
    assert!(offered && p.read().is_empty());
});

probe!(a_child_added_while_undo_reads_the_drafts, p, {
    let id = p.add(&["cedar"]);
    fn child(path: &Path) {
        let text = fs::read_to_string(path).unwrap();
        fs::write(path, text + "@inbook{leaf,crossref={cedar}}\n").unwrap();
    }
    laws::when(&ibis_sources::real_path(&p.path).unwrap(), "asked", child);
    p.keep_cedar(&id);
    assert!(p.read().contains("@inbook{leaf"));
});

probe!(a_draft_named_like_a_mac_file_counts, p, {
    let id = p.add(&["cedar"]);
    p.draft("._draft.md", "[@cedar]");
    p.keep_cedar(&id);
});

impl Paper {
    fn revise(&self, before: &str, after: &str) -> Fingerprint {
        self.save(before);
        let step = bib::step(&ibis_sources::real_path(&self.path).unwrap(), Some(before), after).unwrap();
        self.book
            .make(&self.store.lock().unwrap(), plan(vec![step]), &|| Ok(()))
            .unwrap()
            .change
    }
}

probe!(returning_a_key_that_was_reused_would_make_two_owners, p, {
    for other in [
        "@book{cedar,title={Other}}",
        "@book{CEDAR,title={Other}}",
        "@book{o,ids={Cedar}}",
    ] {
        let after = TREE.replace("cedar", "pine");
        let id = p.revise(TREE, &after);
        let theirs = after + other;
        p.save(&theirs);
        let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
        assert_eq!(claims[0].is, Became::Changed);
        assert_eq!(p.read(), theirs);
    }
});

probe!(undo_of_a_whole_file_keeps_later_whitespace, p, {
    let other = "@book{ash,title={Ash}}\n";
    let sorted = other.to_owned() + TREE;
    let id = p.revise(&(TREE.to_owned() + other), &sorted);
    let theirs = format!("\n{sorted}\n");
    p.save(&theirs);
    let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::Changed);
    assert_eq!(p.read(), theirs);
});

probe!(a_keyless_entry_returning_twice_must_not_hold_an_independent_edit, p, {
    let blank = "@book{,title={Maple}}\n";
    let keyed = blank.replace("{,", "{maple,");
    let id = p.revise(blank, &(keyed.clone() + "\n" + TREE));
    let theirs = format!("{keyed}{blank}{blank}");
    p.save(&(theirs.clone() + "\n" + TREE));
    let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(
        claims.iter().map(|c| c.is).collect::<Vec<_>>(),
        [Became::Changed, Became::TakenBack]
    );
    assert_eq!(p.read(), theirs);
});

probe!(crossref_to_a_longer_key_does_not_use_its_prefix, p, {
    let id = p.add(&["cedar"]);
    let child = "@inbook{child,crossref={cedar-east}}\n";
    p.save(&(p.read() + child));
    p.undo(&id).unwrap();
    assert_eq!(p.read(), child);
});

probe!(a_macro_alias_can_take_over_the_citation, p, {
    let id = p.add(&["cedar"]);
    let other = "@string{stem={ce}}\n@book{other,ids=stem # {dar}}\n";
    let both = p.read() + other;
    p.save(&both);
    let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::Changed);
    assert_eq!(p.read(), both);
});

probe!(
    a_later_step_must_not_cite_a_parent_lost_during_an_independent_step,
    p,
    {
        let parent = p.list("refs.bib", TREE);
        let other = p.list("other.bib", OAK);
        let mut child = p.list("child.bib", LEAF);
        child.edits[0].needs.push((0, 0));
        laws::when(other.document.file().unwrap(), "carried", |path| {
            fs::write(path.with_file_name("refs.bib"), "% Removed by a co-author\n").unwrap();
        });
        let change = plan(vec![parent, other, child]);
        let made = p.book.make(&p.store.lock().unwrap(), change, &|| Ok(())).unwrap();
        assert_eq!(made.claims[2].is, Became::NotDone);
        assert_eq!(p.read(), "% Removed by a co-author\n");
        assert_eq!(fs::read_to_string(p.path.with_file_name("other.bib")).unwrap(), OAK);
        assert_eq!(fs::read_to_string(p.path.with_file_name("child.bib")).unwrap(), "");

        // A newly created parent counts until someone replaces that file,
        // even if the replacement has the very same bytes.
        let parent_path = ibis_sources::real_path(&p.path).unwrap().with_file_name("new.bib");
        for replace in [false, true] {
            let parent = bib::step(&parent_path, None, TREE).unwrap();
            let mut child = p.list("child.bib", LEAF);
            child.edits[0].needs.push((0, 0));
            if replace {
                laws::when(child.document.file().unwrap(), "carry", |path| {
                    let parent = path.with_file_name("new.bib");
                    fs::rename(&parent, path.with_file_name("original.bib")).unwrap();
                    fs::write(parent, TREE).unwrap();
                });
            }
            let change = plan(vec![parent, child]);
            let made = p.book.make(&p.store.lock().unwrap(), change, &|| Ok(())).unwrap();
            assert_eq!(made.claims[1].is, if replace { Became::NotDone } else { Became::Done });
            assert_eq!(
                fs::read_to_string(p.path.with_file_name("child.bib")).unwrap(),
                if replace { "" } else { LEAF }
            );
            fs::remove_file(&parent_path).unwrap();
        }
    }
);

probe!(an_unknown_dependent_can_still_need_its_parent, p, {
    let parent = p.list("refs.bib", TREE);
    let mut child = p.list("child.bib", LEAF);
    child.edits[0].needs.push((0, 0));
    let change = plan(vec![parent, child]);
    let files = p.store.lock().unwrap();
    let id = p.book.begin(change.clone()).unwrap();
    for (at, step) in change.steps.iter().enumerate() {
        let permit = p.book.start(&id, at).unwrap();
        let order = step.order(&permit, &[State::Started]);
        step.document
            .carrier()
            .unwrap()
            .carry_out(&order, &|_| permit.check())
            .unwrap();
        // The second document took the write but its answer was lost.
        p.book
            .ended(&permit, if at == 0 { State::Done } else { State::Unknown })
            .unwrap();
    }
    let claims = p.book.undo(&files, &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::CantTell);
    assert_eq!(p.read(), TREE);
    assert_eq!(fs::read_to_string(p.path.with_file_name("child.bib")).unwrap(), LEAF);
});

probe!(undo_waits_for_an_open_change_on_the_same_document, p, {
    let id = p.revise("", TREE);
    let files = p.store.lock().unwrap();
    let step = bib::step(
        &ibis_sources::real_path(&p.path).unwrap(),
        Some(TREE),
        &format!("{TREE}{OAK}"),
    )
    .unwrap();
    let open = p.book.begin(plan(vec![step])).unwrap();
    let permit = p.book.start(&open, 0).unwrap();
    let undo = || p.book.undo(&files, &id, &Default::default());
    assert_eq!(undo().unwrap_err().kind(), WriteProblem::Busy);
    assert_eq!(p.read(), TREE);
    p.book.ended(&permit, State::NotDone).unwrap();
    assert_eq!(undo().unwrap()[0].is, Became::TakenBack);
    assert_eq!(p.read(), "");
});

probe!(a_partial_undo_reports_the_file_it_already_changed, p, {
    let first = p.list("refs.bib", TREE);
    let last = p.list("other.bib", OAK);
    let files = p.store.lock().unwrap();
    let id = p.book.make(&files, plan(vec![first, last]), &|| Ok(())).unwrap().change;
    laws::when(&ibis_sources::real_path(&p.path).unwrap(), "carry", |path| {
        fs::rename(path, path.with_file_name("away.bib")).unwrap();
    });
    let claims = p.book.undo(&files, &id, &Default::default()).unwrap();
    let said: Vec<_> = claims.iter().map(|claim| (claim.spot.as_str(), claim.is)).collect();
    assert_eq!(said, [("cedar", Became::Unknown), ("oak", Became::TakenBack)]);
    assert_eq!(fs::read_to_string(p.path.with_file_name("away.bib")).unwrap(), TREE);
    assert_eq!(fs::read_to_string(p.path.with_file_name("other.bib")).unwrap(), "");
});

probe!(a_permit_for_one_step_cannot_write_another_in_the_same_file, p, {
    let first = p.list("refs.bib", TREE);
    let other = p.list("refs.bib", OAK);
    let files = p.store.lock().unwrap();
    assert!(project::make(&files, plan(vec![first.clone(), other.clone()]), &|| Ok(())).is_err());
    assert_eq!(p.read(), "");
    let id = p.book.begin(plan(vec![first])).unwrap();
    let permit = p.book.start(&id, 0).unwrap();
    let order = other.order(&permit, &[State::Started]);
    assert!(
        other
            .document
            .carrier()
            .unwrap()
            .carry_out(&order, &|_| permit.check())
            .is_err()
    );
    assert_eq!(p.read(), "");
});
