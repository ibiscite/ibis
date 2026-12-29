//! Run each probe with a temporary HOME as even the last .bib check
//! consults Better BibTeX discovery. Red assertions are the promises under test.
use super::*;
use crate::test_support::TestHome;
use crate::write::{change, project};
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

    fn undo(&self, id: &Fingerprint) -> Result<change::Undone, WriteError> {
        change::undo(&self.store, &self.path, id, &Cancellation::default())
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

probe!(merge, p, {
    use crate::{request::BibRequest, write::bibtools::BibResult};
    let id = p.add(&["cedar"]);
    let other = p.path.with_file_name("more.bib");
    let draft = p.path.with_file_name("draft.md");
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
        "Took back oak. No text in the file’s folder cites it. cedar stays, because chapter still uses it."
    );
});

probe!(offer, p, {
    let id = p.add(&["cedar", "oak"]);
    let original = p.read();
    p.save(&(original + "@inbook{chapter,crossref={cedar}}\n"));
    assert!(!p.undo(&id).unwrap().refused());
    p.save(&p.read().replace("@inbook{chapter,crossref={cedar}}\n", ""));
    let offered = change::offer(&p.store, &id).is_some();
    // The record still works when addressed directly.
    p.undo(&id).unwrap();
    assert!(!p.read().contains("cedar"));
    assert!(offered, "a usable Undo disappeared");
});

probe!(absent, p, {
    let id = p.add(&["cedar"]);
    p.save("% co-author removed it\n");
    let request = crate::request::ProjectRequest {
        path: p.path.clone(),
        keys: vec![],
        append: false,
        undo: Some(id.clone()),
    };
    let result = crate::service::answers::project(&p.engine(), request, &Cancellation::default())
        .unwrap()
        .data
        .value;
    assert_eq!(p.book.record(&id).unwrap().states[0], [State::Gone]);
    let Some(crate::ProjectMutation::Undone { claims }) = result.mutation else {
        panic!("no answer")
    };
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

probe!(ai_version, p, {
    use crate::write::AddReference;
    use ibis_core::contract::system_actions::AiAdditionDecision;
    let id = p.add(&["cedar"]);
    let settings = p.path.with_file_name("settings.json");
    let library = p.path.with_file_name("from.bib");
    fs::write(
        &library,
        "@book{elm,title={Ocean maps},author={Pine, Vera},year=1999}\n",
    )
    .unwrap();
    fs::write(
        &settings,
        serde_json::json!({"online_actions":false, "writings":[
            {"name":"Draft","format":"pandoc","bibliography":p.path,"followed":true}
        ]})
        .to_string(),
    )
    .unwrap();
    let engine = crate::Engine::new().unwrap().without_file_watches();
    let cancel = Cancellation::default();
    engine.open_file(&library, &cancel).unwrap();
    let item = engine.snapshot().unwrap().unique_key_owner("elm").unwrap().clone();
    let before = p.read();
    let request = AddReference::Project {
        project: "Draft".into(),
        item,
    };
    let proposal = engine
        .add_from_ai(&settings, Some("codex"), "Invented", request, &cancel)
        .unwrap();
    assert_eq!(p.read(), before);
    let path = p.book.place(&id);
    let newer = fs::read_to_string(&path)
        .unwrap()
        .replace("\"logbook\":1", "\"logbook\":2");
    fs::write(path, newer).unwrap();
    assert_eq!(p.book.known().unwrap_err().kind(), WriteProblem::NewerIbis);
    let decision = AiAdditionDecision::Add { id: proposal.id };
    let result = engine.review_ai_addition(&settings, decision, &cancel);
    assert_eq!(p.read(), before, "review returned {result:?}");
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
    assert!(root.starts_with(std::env::temp_dir().canonicalize().unwrap()));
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
    let settle = || project::settle(&p.store, &p.path, None, &works, &|| true, |_| {});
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
