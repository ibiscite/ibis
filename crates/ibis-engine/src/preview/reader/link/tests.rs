use super::*;
use crate::settings::LibrarySetting;
use ibis_core::contract::ErrorReason;
use ibis_sources::pdf::{PdfDetails, Said, checked_details, invented::invented_pdf_with_details, read_details::stated};
use std::fs;

struct Fixture {
    root: tempfile::TempDir,
    engine: Engine,
    file: PathBuf,
    settings: PathBuf,
    details: PdfDetails,
}

impl Fixture {
    fn new(bib: &str) -> Self {
        let root = crate::test_support::scratch().unwrap();
        let settings = root.path().join("settings.json");
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(settings.clone());
        if !bib.is_empty() {
            let path = root.path().join("voyages.bib");
            fs::write(&path, bib).unwrap();
            engine.open_file_id(&path, &Cancellation::default()).unwrap();
        }
        let file = root.path().join("loose.pdf");
        let pages = ["Cover", "East wind"];
        let bytes = invented_pdf_with_details(
            &pages,
            &[
                ("Title", "Invented Tides"),
                ("Author", "Ada Vale"),
                ("doi", "10.5555/tides"),
            ],
            None,
        );
        let (info, xmp) = stated(&bytes);
        let text = pages.map(String::from).to_vec();
        let said = Said {
            pages: 2,
            info,
            xmp,
            text,
        };
        let details = checked_details(said).unwrap();
        fs::write(&file, bytes).unwrap();
        Self {
            root,
            engine,
            file,
            settings,
            details,
        }
    }

    fn context(&self) -> Context<'_> {
        Context {
            settings: &self.settings,
            engine: &self.engine,
            picker: None,
            places: None,
            library: None,
            links: Default::default(),
            profile: None,
            output: None,
            output_locale: None,
            loaded: true,
        }
    }

    fn view(&self) -> Screen {
        self.view_for(self.file.clone())
    }

    /// Another PDF, with other contents, that names the same work.
    fn another_file(&self) -> Screen {
        let other = self.root.path().join("another.pdf");
        fs::write(
            &other,
            [fs::read(&self.file).unwrap(), b"\n% another".to_vec()].concat(),
        )
        .unwrap();
        self.view_for(other)
    }

    fn view_for(&self, file: PathBuf) -> Screen {
        let (source, revision, _) = self
            .engine
            .preview_snapshot(PreviewTarget::File(file), &Cancellation::default())
            .unwrap();
        let path = self.root.path().join("voyages.bib");
        Screen {
            links: LibrarySession {
                selection: path.exists().then(|| LibrarySelection::file(path)),
                ..Default::default()
            },
            info: Some(Arc::new(PreviewDocument {
                source,
                revision,
                pages: 2,
                first: Err(RenderError::Page),
                at: None,
                hit: None,
                sought: None,
                shown: None,
                counted: None,
            })),
            place: Some(PreviewPlace { page: 2, y: 317 }),
            labels: Some(vec![None, Some("xiv".into())]),
            ..Screen::default()
        }
    }

    fn select(view: &mut Screen) {
        view.selection = Some(Selection {
            id: 9,
            text: "East wind".into(),
            first: 2,
            last: 2,
            region: None,
            rects: vec![PreviewSelectionPage {
                page: 2,
                rects: vec![rect(1, 5, 79, 25)],
            }],
        });
    }

    /// The library the picker shows, in the settings.
    fn answers(&self, view: &Screen) -> links::Answers {
        links::read(&self.settings, &view.info.as_ref().unwrap().revision).unwrap()
    }

    /// What the file with the answers holds, changed by hand.
    fn edit_answers(&self, change: impl FnOnce(&mut Vec<serde_json::Value>)) {
        let path = self.root.path().join("logbook/reader-links");
        let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(file.as_array_mut().unwrap());
        fs::write(&path, format!("{file}\n")).unwrap();
    }

    fn library(&self) -> String {
        fs::read_to_string(self.root.path().join("voyages.bib")).unwrap()
    }

    fn prepare(&self, view: &mut Screen, cx: &Context<'_>, restore: bool) -> Reply {
        let task = view.task(
            view.info.as_ref().unwrap(),
            &self.settings,
            Operation::Prepare { restore_only: restore },
        );
        let result = task
            .run(cx.engine, &Cancellation::default(), Instant::now() + OPEN_TIME, || {
                Some(self.details.clone())
            })
            .unwrap();
        view.finish_link(1, cx, result).unwrap()
    }

    fn begin(&self, view: &mut Screen) -> Box<PreviewLinkDialog> {
        dialog(self.prepare(view, &self.context(), false))
    }

    fn search(&self, view: &mut Screen, query: &str) -> Box<PreviewLinkDialog> {
        dialog(self.send(view, Command::Search { query: query.into() }).unwrap())
    }

    fn confirm(&self, view: &mut Screen) -> ItemRef {
        let reply = self.send(view, Command::Confirm {}).unwrap();
        let Reply::Linked { reference, resume, .. } = reply else {
            panic!()
        };
        assert!(!resume);
        reference
    }

    fn send(&self, view: &mut Screen, command: Command) -> Result<Reply, EngineError> {
        let turn = view.command(
            PreviewLinkRequest {
                doc: 1,
                turn: view.link_turn,
                command,
            },
            &self.context(),
        )?;
        match turn {
            Turn::Ready(reply) => Ok(reply),
            Turn::Work(task) => {
                let result = task.run(
                    &self.engine,
                    &Cancellation::default(),
                    Instant::now() + OPEN_TIME,
                    || None,
                )?;
                view.finish_link(1, &self.context(), result)
            }
        }
    }

    fn restored(&self) -> Screen {
        let mut view = self.view();
        let fresh = Engine::new().unwrap().without_file_watches();
        let cx = Context {
            engine: &fresh,
            ..self.context()
        };
        self.prepare(&mut view, &cx, true);
        assert!(view.info.as_ref().unwrap().current(&fresh).is_ok());
        view
    }
}

#[track_caller]
fn copied(reply: Reply) -> String {
    match reply {
        Reply::Effect {
            value: Effect::Copy { text, .. },
            ..
        } => text,
        _ => panic!("expected copied citation"),
    }
}

fn dialog(reply: Reply) -> Box<PreviewLinkDialog> {
    let Reply::Link { value } = reply else { panic!() };
    value
}

#[test]
fn identifier_precedes_title_and_search_can_choose_another_row() {
    let f = Fixture::new(
        "@book{a,title={Invented Tides},author={Vale, Ada}}
        @book{b,title={Other Edition},doi={10.5555/TIDES}}
        @book{c,title={Northern Lights},author={Grove, Bea}}",
    );
    let mut view = f.view();
    let proposal = f.begin(&mut view);
    assert_eq!(proposal.rows.len(), 2);
    assert_eq!(proposal.rows[0].title, "Other Edition");
    assert_eq!(proposal.chosen, Some(0));
    assert!(proposal.confirm_enabled);
    assert!(!proposal.count_label.is_empty());
    assert_eq!(dialog(f.send(&mut view, Command::Next {}).unwrap()).chosen, Some(1));
    assert_eq!(dialog(f.send(&mut view, Command::Previous {}).unwrap()).chosen, Some(0));
    let second = dialog(f.send(&mut view, Command::Choose { row: 1 }).unwrap());
    assert_eq!(second.chosen, Some(1));
    let found = f.search(&mut view, "Grove");
    let stale = PreviewLinkRequest {
        doc: 1,
        turn: second.turn,
        command: Command::Confirm {},
    };
    assert!(matches!(view.command(stale, &f.context()), Err(e) if e.reason == Some(ErrorReason::AdditionChanged)));
    assert!(!f.root.path().join("logbook/reader-links").exists());
    assert_eq!(found.rows[0].title, "Northern Lights");
    let Reply::Linked { title, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert_eq!(title, "Northern Lights");
}

#[test]
fn no_match_and_cancel_save_nothing() {
    let f = Fixture::new("\n");
    let mut view = f.view();
    let proposal = f.begin(&mut view);
    assert!(proposal.rows.is_empty() && proposal.empty.is_some());
    assert!(!proposal.confirm_enabled && proposal.chosen.is_none());
    assert!(f.send(&mut view, Command::Confirm {}).is_err());
    let create = dialog(f.send(&mut view, Command::Create {}).unwrap());
    assert!(create.create_selected && create.confirm_enabled);
    assert!(matches!(
        f.send(&mut view, Command::Cancel {}).unwrap(),
        Reply::Empty {}
    ));
    assert!(f.send(&mut view, Command::Confirm {}).is_err());
    assert!(view.info.unwrap().source.reference.is_none());
    assert_eq!(f.library(), "\n");
    assert!(!f.root.path().join("logbook/reader-links").exists());
}

#[test]
fn replacement_cannot_take_an_open_or_saved_link() {
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let mut view = f.view();
    let mut other = f.view();
    f.begin(&mut view);
    f.begin(&mut other);
    f.send(&mut view, Command::Confirm {}).unwrap();
    fs::write(&f.file, b"%PDF-1.7\nDifferent edition").unwrap();
    assert!(
        matches!(f.send(&mut other, Command::Confirm {}), Err(error) if error.reason == Some(ErrorReason::PdfChanged))
    );
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    assert!(f.restored().info.unwrap().source.reference.is_none());
}

#[test]
fn a_pdf_the_library_lists_belongs_to_its_reference() {
    let listed = "@book{a,title={Reed Lamps},year={2042},file={loose.pdf}}\n";
    let f = Fixture::new(&format!(
        "{listed}@book{{b,title={{Invented Tides}},file={{other/loose.pdf}}}}"
    ));
    let mut view = f.view();
    // Opening it is enough: no dialog, and the reference is the one that lists it.
    let Reply::Linked { title, .. } = f.prepare(&mut view, &f.context(), true) else {
        panic!()
    };
    assert_eq!(title, "Reed Lamps");
    // Another PDF under another path is nobody's yet.
    let mut other = f.another_file();
    assert!(matches!(f.prepare(&mut other, &f.context(), true), Reply::Empty {}));
    // Another work under the same key, in a library not loaded again yet, is not it.
    let library = f.root.path().join("voyages.bib");
    fs::write(&library, "@book{b,title={Reed Lamps},file={loose.pdf}}").unwrap();
    let owners = f.engine.pdf_owners(&f.file, || None, None, &Cancellation::default());
    assert!(owners.unwrap().all.is_empty());
    // Two references that list it leave the choice to a person.
    let f = Fixture::new(&format!(
        "{listed}@book{{b,title={{Invented Tides}},file={{loose.pdf}}}}"
    ));
    assert!(matches!(f.prepare(&mut f.view(), &f.context(), true), Reply::Empty {}));
    let rows = f.begin(&mut f.view()).rows;
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.reason.as_deref() == Some("Has this PDF")));
}

#[test]
fn an_unread_library_leaves_the_owner_open() {
    let f = Fixture::new("@book{a,title={Tide Tables},file={loose.pdf}}");
    // Another library that lists it cannot be read now.
    let mut view = f.view();
    view.links.selection = Some(LibrarySelection::file(f.root.path().join("missing.bib")));
    assert!(matches!(f.prepare(&mut view, &f.context(), true), Reply::Empty {}));
}

#[test]
fn an_answer_holds_for_every_copy_of_a_pdf_until_two_places_disagree() {
    let f = Fixture::new("@book{a,title={Reed Lamps}}\n@book{b,title={Fen Harbors}}");
    let linked = |mut view: Screen| match f.prepare(&mut view, &f.context(), true) {
        Reply::Linked { title, .. } => Some(title),
        _ => None,
    };
    let copy = |name: &str| {
        let to = f.root.path().join(name);
        fs::copy(&f.file, &to).unwrap();
        linked(f.view_for(to))
    };
    let mut view = f.view();
    f.begin(&mut view);
    f.search(&mut view, "Reed");
    f.confirm(&mut view);
    assert_eq!(copy("moved.pdf").as_deref(), Some("Reed Lamps"));
    // A chapter and its book can share a PDF: each place keeps what was said there.
    f.edit_answers(|entries| {
        let mut other = entries[0].clone();
        other["attachment"] = "elsewhere".into();
        entries.push(other);
    });
    // Two places that say the same are one answer.
    assert_eq!(copy("third.pdf").as_deref(), Some("Reed Lamps"));
    f.edit_answers(|entries| {
        let other = entries
            .iter_mut()
            .find(|entry| entry["attachment"] == "elsewhere")
            .unwrap();
        let mut item: serde_json::Value = serde_json::from_str(other["item"].as_str().unwrap()).unwrap();
        item["item"]["key"] = "record:b".into();
        other["item"] = item.to_string().into();
    });
    assert_eq!(linked(f.view()).as_deref(), Some("Reed Lamps"));
    assert_eq!(copy("fourth.pdf"), None);
}

impl Fixture {
    fn create(&self) -> (Screen, ItemRef) {
        let mut view = self.view();
        self.begin(&mut view);
        self.send(&mut view, Command::Create {}).unwrap();
        let reference = self.confirm(&mut view);
        (view, reference)
    }
}

#[test]
fn only_an_intervening_answer_prevents_replacement() {
    let f = Fixture::new("@book{other,title={Invented Tides}}\n@book{old,title={Reed Lamps}}");
    let mut original = f.view();
    f.begin(&mut original);
    f.search(&mut original, "Reed");
    let old = f.confirm(&mut original);
    // The reference it was given for is gone, so both windows ask again.
    let library = f.root.path().join("voyages.bib");
    fs::write(&library, "@book{other,title={Invented Tides}}").unwrap();
    let (mut first, mut second) = (f.view(), f.view());
    for view in [&mut first, &mut second] {
        assert!(f.begin(view).notice.is_some());
    }
    f.send(&mut first, Command::Confirm {}).unwrap();
    assert!(f.send(&mut second, Command::Confirm {}).is_err());
    assert_ne!(f.restored().info.unwrap().source.reference.as_ref(), Some(&old));
    assert!(original.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
}

#[test]
fn explicit_file_scopes_suggestions_search_and_late_restoration() {
    let f = Fixture::new("@book{default,title={Invented Tides},author={Vale, Ada}}");
    let explicit = f.root.path().join("explicit.bib");
    fs::write(&explicit, "@book{chosen,title={Invented Tides},author={Vale, May}}").unwrap();
    let mut cx = f.context();
    cx.links.selection = Some(LibrarySelection::file(f.root.path().join("voyages.bib")));
    let mut shell = Readers::default();
    shell.subscribe(Arc::new(|| {}));
    let open = json!({"target":{"kind":"file","path":f.file},"library_file":explicit});
    shell.call(ShellMethod::PreviewOpen, open, cx).unwrap();
    let view = &mut shell.views.get_mut(&1).unwrap().1;
    // Supply the rendered file without depending on PDFium.
    view.info = f.view().info;
    let handle = |view: &Screen| {
        let info = view.info.as_ref().unwrap();
        info.source.handle_key(&info.revision, view.links.key().as_ref())
    };
    let loose = handle(view);
    assert_ne!(loose, handle(&f.view()));
    assert_eq!(f.begin(view).rows.len(), 1);
    let rows = f.search(view, "Vale");
    assert_eq!(rows.rows.len(), 1);
    assert!(rows.rows[0].byline.contains("May"));
    let reference = f.confirm(view);
    assert_eq!(loose, handle(view));
    view.info = f.view().info;
    let fresh = Engine::new().unwrap().without_file_watches();
    let cx = Context {
        engine: &fresh,
        ..f.context()
    };
    let reply = f.prepare(view, &cx, true);
    assert!(matches!(reply, Reply::Linked { reference: id, .. } if id == reference));
    assert_eq!(loose, handle(view));

    // The next opening on the original engine has no library selection.
    let open = json!({"target":{"kind":"file","path":f.file}});
    shell.call(ShellMethod::PreviewOpen, open, f.context()).unwrap();
    let view = &mut shell.views.get_mut(&2).unwrap().1;
    view.info = f.view().info;
    let proposal = dialog(f.prepare(view, &f.context(), true));
    assert!(proposal.notice.unwrap().contains("Invented Tides"));
    assert!(!proposal.create_enabled && proposal.rows.is_empty());
    assert!(f.search(view, "Tides").rows.is_empty());
}

#[test]
fn cite_joins_restore_and_gets_its_own_reply() {
    let f = Fixture::new("\n");
    for action in [
        Action::LinkReference,
        Action::CiteThrough,
        Action::CiteSelection,
        Action::CopyWithCitation,
        Action::StartComparison,
    ] {
        let mut view = f.view();
        view.labels = None;
        view.confirmed = BTreeMap::from([(1, "xiii".into()), (2, "xiv".into())]);
        view.cited_from = Some(2);
        view.place = Some(PreviewPlace { page: 1, y: 0 });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut shell = selection_shell(&f, view);
        shell.subscribe(Arc::new(move || tx.send(()).unwrap()));
        let handle = shell.views[&1].0;
        let mut start = |act| shell.job(&f, PreviewAct, json!(act));
        let restore = start(Act::new(1, Action::RestoreLink));
        let mut act = Act::new(1, action);
        act.page = Some(1);
        if !matches!(action, Action::CiteThrough) {
            act.selection = Some(9);
        }
        let cite = start(act);
        let session = shell.session.as_ref().unwrap();
        assert!(session.document(handle, 1).is_ok());
        session.run_links();
        rx.recv_timeout(OPEN_TIME).unwrap();
        assert_eq!(shell.ready(), [restore, cite]);
        let restored = shell.finish(restore, &mut f.context()).unwrap();
        let reply = shell.finish(cite, &mut f.context()).unwrap();
        if matches!(action, Action::LinkReference) {
            assert!(matches!(restored, Reply::Empty {}));
            assert!(matches!(reply, Reply::Started { job, .. } if job == cite));
            rx.recv_timeout(OPEN_TIME).unwrap();
            assert_eq!(shell.ready(), [cite]);
            dialog(shell.finish(cite, &mut f.context()).unwrap());
            f.create();
            continue;
        }
        assert!(matches!(restored, Reply::Linked { .. }));
        // The printed page numbers, then the citation.
        let mut reply = reply;
        for _ in 0..2 {
            assert!(matches!(reply, Reply::Started { job, .. } if job == cite));
            rx.recv_timeout(OPEN_TIME).unwrap();
            assert_eq!(shell.ready(), [cite]);
            reply = shell.finish(cite, &mut f.context()).unwrap();
        }
        let text = copied(reply);
        if action == Action::StartComparison {
            // A note names its source by key, whatever this person cites with.
            assert!(text.starts_with("- “East wind") && text.contains("[@"), "{text}");
            assert!(text.ends_with("p. xiv]\n"), "{text}");
            continue;
        }
        assert!(text.contains("xiv") && text.contains("Vale"), "{text}");
        assert_eq!(text.contains("xiii"), matches!(action, Action::CiteThrough), "{text}");
        assert_eq!(text.contains("East wind"), matches!(action, Action::CopyWithCitation));
    }
}

#[test]
fn same_size_replacement_with_the_same_mtime_invalidates_confirm_and_cite() {
    let original = "@book{a,title={Invented Tides}}";
    let f = Fixture::new(original);
    let path = f.root.path().join("voyages.bib");
    let modified = path.metadata().unwrap().modified().unwrap();
    let mut first = f.view();
    f.begin(&mut first);
    f.confirm(&mut first);
    let mut second = f.another_file();
    f.begin(&mut second);
    fs::write(&path, original.replace("Tides", "Winds")).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(path.metadata().unwrap().modified().unwrap(), modified);
    assert!(f.send(&mut second, Command::Confirm {}).is_err());
    assert!(first.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    assert!(f.answers(&second).is_empty());
}

#[test]
fn a_file_replaced_after_the_worker_read_is_rejected_at_delivery() {
    let original = "@book{a,title={Invented Tides}}";
    let f = Fixture::new(original);
    let mut first = f.view();
    f.begin(&mut first);
    f.confirm(&mut first);
    let mut second = f.another_file();
    f.begin(&mut second);
    let path = f.root.path().join("voyages.bib");
    let file = path.clone();
    second.links.checks.read_fixture = Some(Arc::new(move |engine, _| {
        engine.open_file_id(&file, &Cancellation::default())?;
        fs::write(&file, original.replace("Tides", "Winds")).unwrap();
        Ok(())
    }));
    first.links.checks = second.links.checks.clone();
    assert!(f.send(&mut second, Command::Confirm {}).is_err());
    fs::write(&path, original).unwrap();
    assert!(first.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
}

fn zotero(title: &'static str, engine: &Engine) {
    crate::service::sources::picker::install_fixture(
        engine,
        ibis_core::contract::LibraryId::digest(b"invented profile"),
        (!title.is_empty()).then_some(title),
    );
}

fn zotero_view(f: &Fixture, title: Arc<Mutex<&'static str>>) -> Screen {
    let mut view = f.view();
    view.links.selection = Some(LibrarySelection::new(
        LibrarySetting::Zotero(crate::request::ZoteroLibrary::User.into()),
        None,
    ));
    view.links.checks.read_fixture = Some(Arc::new(move |engine, reload| {
        // A warm search can answer from the old snapshot. A delivery cannot.
        let title = if reload {
            *title.recover_lock()
        } else {
            "Invented Tides"
        };
        if title == "offline" {
            return Err(ErrorCode::SourceUnavailable.into());
        }
        zotero(title, engine);
        Ok(())
    }));
    view
}

#[test]
fn a_restored_zotero_link_reveals_its_item() {
    let f = Fixture::new("");
    let title = Arc::new(Mutex::new("Invented Tides"));
    let mut first = zotero_view(&f, title.clone());
    f.begin(&mut first);
    let external = f.confirm(&mut first);
    zotero("Invented Tides", &f.engine);
    let mut view = zotero_view(&f, title.clone());
    let Reply::Linked { reference, .. } = f.prepare(&mut view, &f.context(), true) else {
        panic!()
    };
    let Reply::Screen { value } = view.view(1, 2) else {
        panic!()
    };
    assert!(value.buttons.iter().any(|row| row.action == Action::Zotero));
    assert_eq!(reference, external);
    let reply = view.act(Act::new(1, Action::Zotero), &mut f.context()).unwrap();
    assert!(
        matches!(reply, Reply::Effect { value: Effect::Uri { uri }, .. } if uri == "zotero://select/library/items/SYNTH234")
    );
    *title.recover_lock() = "";
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
}

#[test]
fn a_reference_without_a_title_or_doi_keeps_its_link_until_it_changes() {
    let f = Fixture::new("@book{a,author={Vale, Ada},year={2024}}");
    let mut view = f.view();
    f.begin(&mut view);
    assert_eq!(f.search(&mut view, "Vale").rows.len(), 1);
    f.send(&mut view, Command::Choose { row: 0 }).unwrap();
    f.confirm(&mut view);
    assert!(f.restored().info.unwrap().source.reference.is_some());
    fs::write(
        f.root.path().join("voyages.bib"),
        "@book{a,author={Fen, Rue},year={2024},file={loose.pdf}}",
    )
    .unwrap();
    // Listing the PDF does not replace what a person confirmed.
    assert!(f.restored().info.unwrap().source.reference.is_none());
}

/// What the person told the reader puts no file in the reference, so a drop
/// into the picker still says that the PDF wasn’t added.
#[cfg(unix)]
#[test]
fn a_pdf_the_reader_was_told_about_is_attached_only_when_the_reference_has_it() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Fixture::new("@book{a,title={Reed Lamps}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.search(&mut view, "Reed");
    f.confirm(&mut view);
    let said = Said {
        pages: 1,
        info: Default::default(),
        xmp: Default::default(),
        text: vec![],
    };
    let answer = serde_json::to_string(&ibis_sources::pdf::Answer::Details(Box::new(said))).unwrap();
    let program = f.root.path().join("reader");
    fs::write(&program, format!("#!/bin/sh\ncat >/dev/null\necho '{answer}'\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    f.engine = f.engine.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let cancel = Cancellation::default();
    let dropped = || {
        let local = crate::online::local_pdf_reference(&f.engine, &f.file, &cancel).unwrap();
        (local.existing.unwrap().csl["title"].clone(), local.attached)
    };
    assert_eq!(dropped(), ("Reed Lamps".into(), false));

    // A library that can't be read doesn't hide that another one has it.
    let gone = f.root.path().join("gone.bib");
    fs::write(&gone, "@book{b,title={Tide Tables}}").unwrap();
    f.engine.open_file_id(&gone, &cancel).unwrap();
    fs::remove_file(&gone).unwrap();
    let library = f.root.path().join("voyages.bib");
    fs::write(&library, "@book{a,title={Reed Lamps},file={loose.pdf}}").unwrap();
    f.engine.open_file_id(&library, &cancel).unwrap();
    assert_eq!(dropped(), ("Reed Lamps".into(), true));
}

fn selection_shell(f: &Fixture, mut view: Screen) -> Readers {
    Fixture::select(&mut view);
    Arc::make_mut(view.info.as_mut().unwrap()).pages = 17;
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&f.engine);
    let handle = session.view().unwrap();
    session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
    session.hold_links();
    let mut shell = Readers::default();
    shell.subscribe(Arc::new(|| {}));
    shell.session = Some(session);
    shell.views.insert(1, (handle, view));
    shell
}

fn drag(to: u32, mode: &str) -> Value {
    json!({"doc":1,"from":{"page":1,"x":0,"y":0},"to":{"page":to,"x":30000,"y":30000},"mode":mode})
}

impl Readers {
    fn run(&mut self, f: &Fixture, method: ShellMethod, params: Value) -> Reply {
        self.call(method, params, f.context()).unwrap()
    }

    fn job(&mut self, f: &Fixture, method: ShellMethod, params: Value) -> u64 {
        let Reply::Started { job, .. } = self.run(f, method, params) else {
            panic!()
        };
        job
    }

    fn answer(&mut self, job: u64, result: PreviewResult) {
        self.session
            .as_mut()
            .unwrap()
            .complete_test_job(self.pending[&job].job, result);
    }

    fn draw(&mut self, f: &Fixture, input: Value) -> Box<PreviewScreen> {
        let reply = self.run(f, PlaceMethod, json!({"doc":1, "input":input}));
        let Reply::Screen { value } = reply else { panic!() };
        value
    }
}

use crate::ShellMethod::{PreviewAct, PreviewFind, PreviewPlace as PlaceMethod, PreviewSelect};
use crate::preview::reader::tests::{rect, sheet};
use serde_json::json;

#[test]
fn late_matches_and_drags_are_bound_to_the_question_page_and_handle() {
    let f = Fixture::new("");
    let mut r = selection_shell(&f, f.view());
    let query = json!({"kind":"find","query":"wind","anchored":false});
    let first = r.draw(&f, query.clone());
    let job = r.job(&f, PreviewFind, json!({"doc":1,"question":first.more}));
    r.draw(&f, query);
    r.answer(job, PreviewResult::Inspected(vec![]));
    assert!(matches!(r.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
    let job = r.job(&f, PreviewSelect, drag(1, "word"));
    let next = r.draw(&f, json!({"kind":"scroll","place":{"page":1,"y":0}}));
    assert!(!next.can_cite && next.selection.is_none());
    assert!(!next.buttons.iter().any(|b| b.action == Action::Share && b.enabled));
    assert!(matches!(r.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
    let job = r.job(&f, PreviewSelect, drag(1, "line"));
    r.close(1);
    assert!(matches!(r.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
}

#[test]
fn only_the_visible_page_and_a_proven_number_can_leave_the_reader() {
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.confirm(&mut view);
    view.keep(sheet(1, "West").0);
    view.keep(sheet(2, "East").0);
    view.offset = Some(10);
    let mut r = selection_shell(&f, view);
    let go = json!({"kind":"jump","screen":0,"place":{"page":1,"y":0}});
    let page = r.draw(&f, go);
    assert!(page.back && page.field.is_empty());
    let press = |screen, page| json!({"doc":1,"screen":screen,"page":page,"selection":9,"action":"cite"});
    assert!(matches!(r.run(&f, PreviewAct, press(0, 2)), Reply::Cancelled {}));
    assert!(matches!(r.run(&f, PreviewAct, press(1, 2)), Reply::Cancelled {}));
    assert!(matches!(
        r.run(&f, PreviewAct, press(1, 1)),
        Reply::Effect {
            value: Effect::Page { .. },
            ..
        }
    ));
    let prompt = r.draw(&f, json!({"kind":"show"}));
    assert!(matches!(prompt.submit, Action::Resume));
    let edit = |screen| json!({"kind":"field","screen":screen,"text":"99"});
    r.draw(&f, edit(prompt.number));
    let dismissed = r.draw(&f, json!({"kind":"dismiss","screen":prompt.number}));
    assert!(dismissed.field.is_empty());
    assert!(
        r.call(PlaceMethod, json!({"doc":1,"input":edit(prompt.number)}), f.context())
            .is_err()
    );
    let back = r.draw(&f, json!({"kind":"back","screen":dismissed.number}));
    assert!(back.forward && back.place.page == 2 && back.field == "xiv");
    let mut act = Act::new(1, Action::Cite);
    act.selection = Some(9);
    let view = &mut r.views.get_mut(&1).unwrap().1;
    let reply = view.act(act.clone(), &mut f.context()).unwrap();
    assert!(copied(reply).contains("xiv"));
    let modified = f.file.metadata().unwrap().modified().unwrap();
    let mut data = fs::read(&f.file).unwrap();
    let middle = data.len() / 2;
    data[middle] ^= 1;
    fs::write(&f.file, data).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&f.file)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert!(view.act(act, &mut f.context()).is_err());
}

#[test]
fn a_named_citation_brings_the_page_number_it_read_to_the_page_field() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    view.labels = None;
    let mut shell = selection_shell(&f, view);
    let view = &mut shell.views.get_mut(&1).unwrap().1;
    view.selection = None;
    view.keep(PageInfo {
        page: 2,
        width: 612_000,
        height: 792_000,
        rotation: 0,
        label: Some("xiv".into()),
    });
    let shown = view.serve(2, 17, &f.context()).unwrap();
    assert_eq!(shown.label, None);
    assert_eq!(shell.draw(&f, json!({"kind":"show"})).field, "");
    let act = json!({"doc":1, "screen":0, "page":2, "action":"cite", "preview":true});
    let job = shell.job(&f, PreviewAct, act);
    shell.answer(job, PreviewResult::Labels(vec![None, Some("xiv".into())]));
    let Ok(Reply::Started { .. }) = shell.finish(job, &mut f.context()) else {
        panic!()
    };
    shell.session.as_ref().unwrap().run_links();
    let reply = shell.finish(job, &mut f.context()).unwrap();
    let Reply::Citation { text, relabeled, .. } = reply else {
        panic!()
    };
    assert!(text.contains("xiv"), "{text}");
    let [page] = &relabeled[..] else { panic!() };
    assert_eq!((page.page, page.label.as_deref()), (2, Some("xiv")));
    assert_ne!(page.indicator, shown.indicator);
    assert_eq!(shell.draw(&f, json!({"kind":"show"})).field, "xiv");
}

#[test]
fn late_page_labels_cannot_replace_a_newer_quotation_prompt() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    view.labels = None;
    let mut shell = selection_shell(&f, view);
    let request = |action| json!({"doc":1, "screen":0, "page":2, "action":action, "selection":9});
    let job = shell.job(&f, PreviewAct, request("cite"));
    shell.views.get_mut(&1).unwrap().1.labels = Some(vec![]);
    assert!(matches!(
        shell.run(&f, PreviewAct, request("copy-with-citation")),
        Reply::Effect {
            value: Effect::Page { .. },
            ..
        }
    ));
    shell.answer(job, PreviewResult::Labels(vec![]));
    assert!(matches!(shell.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
    assert_eq!(
        shell.views[&1].1.after_page.as_ref().unwrap().action,
        Action::CopyWithCitation
    );
}

#[test]
fn a_missing_selection_id_never_widens_a_passage_action() {
    let f = Fixture::new("");
    let mut shell = selection_shell(&f, f.view());
    let refused = |shell: &mut Readers| {
        for action in ["share", "copy", "copy-with-citation", "cite", "cite-selection"] {
            let params = json!({"doc":1,"screen":shell.views[&1].1.number,"action":action,"page":2});
            assert!(
                matches!(
                    shell.run(&f,PreviewAct,params),
                    Reply::Failure { message, .. } if !message.is_empty()
                ),
                "{action}"
            );
        }
    };
    refused(&mut shell);
    let job = shell.job(&f, PreviewSelect, drag(1, "word"));
    refused(&mut shell);
    let clear = json!({"doc":1,"screen":1,"action":"clear-selection"});
    assert!(matches!(shell.run(&f, PreviewAct, clear), Reply::Empty {}));
    assert!(matches!(shell.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
    let share = json!({"doc":1,"screen":2,"action":"share"});
    let Reply::Effect {
        value: Effect::File { path, .. },
        ..
    } = shell.run(&f, PreviewAct, share)
    else {
        panic!()
    };
    let staged = PathBuf::from(path);
    fs::remove_file(&staged).unwrap();
    fs::remove_dir(staged.parent().unwrap()).unwrap();
}

#[test]
fn a_region_cannot_leave_after_another_drag_or_a_change_of_edition() {
    for changed in [false, true] {
        let f = Fixture::new("");
        let mut shell = selection_shell(&f, f.view());
        let job = shell.job(&f, PreviewSelect, drag(1, "region"));
        shell.answer(job, PreviewResult::Inspected(vec![sheet(1, "")]));
        assert!(matches!(shell.finish(job, &mut f.context()), Ok(Reply::Empty {})));
        let act = json!({"doc":1,"screen":1,"action":"share","selection":job});
        let job = shell.job(&f, PreviewAct, act);
        let mut cache = cache::Cache::new(8).unwrap();
        let clip = PixelRect {
            x: 0,
            y: 0,
            width: 1,
            height: 2,
        };
        let key = cache::Key {
            revision: Fingerprint::of_bytes(b"invented"),
            renderer: "invented",
            tile: Tile {
                page: 1,
                scale: 1000,
                clip: Some(clip),
            },
            rotation: 0,
        };
        let tile = cache.put(key, clip, &[1; 8]).unwrap();
        shell.answer(job, PreviewResult::Tile(tile));
        if changed {
            fs::write(&f.file, b"%PDF-1.7\nOther edition").unwrap();
        } else {
            assert!(shell.call(PreviewSelect, drag(17, "text"), f.context()).is_err());
        }
        let error = shell.finish(job, &mut f.context()).err().unwrap();
        if changed {
            assert_eq!(error.reason, Some(ErrorReason::PdfChanged));
        } else {
            assert_eq!(error.code, ErrorCode::NotFound);
        }
    }
}
