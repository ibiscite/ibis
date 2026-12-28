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

    fn view(&self) -> View {
        self.view_for(self.file.clone())
    }

    /// Another PDF, with other contents, that names the same work.
    fn another_file(&self) -> View {
        let other = self.root.path().join("another.pdf");
        fs::write(
            &other,
            [fs::read(&self.file).unwrap(), b"\n% another".to_vec()].concat(),
        )
        .unwrap();
        self.view_for(other)
    }

    fn view_for(&self, file: PathBuf) -> View {
        let (source, revision, _) = self
            .engine
            .preview_snapshot(PreviewTarget::File(file), &Cancellation::default())
            .unwrap();
        let path = self.root.path().join("voyages.bib");
        View {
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
            })),
            place: Some(PreviewPlace { page: 2, y: 317 }),
            labels: Some(vec![None, Some("xiv".into())]),
            ..View::default()
        }
    }

    fn select(view: &mut View) {
        view.selection = Some(Selection {
            id: 9,
            text: "East wind".into(),
            first: 2,
            last: 2,
            region: None,
            pages: String::new(),
            rects: vec![PreviewSelectionPage {
                page: 2,
                rects: vec![PreviewRect {
                    left: 1,
                    top: 5,
                    right: 80,
                    bottom: 30,
                }],
            }],
        });
    }

    /// The library the picker shows, in the settings.
    fn answers(&self, view: &View) -> links::Answers {
        links::read(&self.settings, &view.info.as_ref().unwrap().revision).unwrap()
    }

    /// What the file with the answers holds, changed by hand.
    fn edit_answers(&self, change: impl FnOnce(&mut Vec<serde_json::Value>)) {
        let path = self.root.path().join("reader-links.json");
        let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        change(file["entries"].as_array_mut().unwrap());
        fs::write(&path, format!("{file}\n")).unwrap();
    }

    fn library(&self) -> String {
        fs::read_to_string(self.root.path().join("voyages.bib")).unwrap()
    }

    fn choose_library(&self) {
        let owner = crate::settings::Owner::open(self.settings.clone());
        owner
            .change(|saved| {
                saved.portable.library = Some(LibrarySetting::Bibtex(self.root.path().join("voyages.bib")));
                Ok::<_, crate::settings::SettingsError>(())
            })
            .unwrap();
    }

    fn prepare(&self, view: &mut View, cx: &Context<'_>, restore: bool) -> Reply {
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

    fn begin(&self, view: &mut View) -> Box<PreviewLinkDialog> {
        dialog(self.prepare(view, &self.context(), false))
    }

    fn search(&self, view: &mut View, query: &str) -> Box<PreviewLinkDialog> {
        dialog(self.send(view, Command::Search { query: query.into() }).unwrap())
    }

    fn confirm(&self, view: &mut View) -> ItemRef {
        let reply = self.send(view, Command::Confirm {}).unwrap();
        let Reply::Linked { reference, resume, .. } = reply else {
            panic!()
        };
        assert!(!resume);
        reference
    }

    fn send(&self, view: &mut View, command: Command) -> Result<Reply, EngineError> {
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

    fn restored(&self) -> View {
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
fn closing_an_unmoved_guess_preserves_the_previous_reader_page() {
    let f = Fixture::new("");
    let places = crate::picker::PdfPlaces::beside(&f.settings);
    let context = || Context {
        places: Some(places.clone()),
        ..f.context()
    };
    let mut view = f.view();
    view.selection = None;
    view.place = Some(PreviewPlace { page: 1, y: 0 });
    view.remember(1, None, &mut context());
    view.similar = true;
    view.place = Some(PreviewPlace { page: 2, y: 317 });
    let pool = PreviewPool::new(std::env::current_exe().unwrap()).unwrap();
    let mut session = pool.session(&f.engine);
    let handle = session.view().unwrap();
    let mut shell = Shell::default();
    shell.views.insert(1, (handle, view));
    shell
        .call(
            ShellMethod::PreviewPlace,
            serde_json::json!({"doc":1,"page":2}),
            context(),
        )
        .unwrap();
    shell
        .call(
            ShellMethod::PreviewPlace,
            serde_json::json!({"doc":1,"page":2,"y":317}),
            context(),
        )
        .unwrap();
    shell
        .call(ShellMethod::PreviewClose, serde_json::json!({"doc":1}), context())
        .unwrap();
    let reopened = f.view().info.unwrap();
    let (place, _) = places
        .reader_place(&reopened.source.place_key(), &reopened.revision)
        .unwrap();
    assert_eq!(place, PreviewPlace { page: 1, y: 0 });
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
    assert!(!f.root.path().join("reader-links.json").exists());
    assert_eq!(found.rows[0].title, "Northern Lights");
    let Reply::Linked { title, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert_eq!(title, "Northern Lights");
}

#[test]
fn a_broken_neighbor_does_not_block_an_explicit_page() {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}\n@book{broken,title={Open");
    let mut view = f.view();
    Fixture::select(&mut view);
    f.begin(&mut view);
    f.confirm(&mut view);
    view.labels = Some(vec![]);
    let mut copy = Act::new(1, Action::CopyWithCitation);
    copy.selection = Some(9);
    assert!(matches!(
        view.act(copy.clone(), &mut f.context()).unwrap(),
        Reply::Effect {
            value: Effect::Page { .. },
            ..
        }
    ));
    copy.pages = Some(PreviewPageField {
        text: "11".into(),
        filled: Some(String::new()),
    });
    let reply = view.act(copy, &mut f.context()).unwrap();
    let Reply::Effect {
        value: Effect::Copy {
            text,
            notice: Some(notice),
            ..
        },
        ..
    } = reply
    else {
        panic!()
    };
    assert!(
        text.contains("East wind") && text.contains("11") && text.contains("Vale"),
        "{text}"
    );
    assert_eq!(notice, word("preview-unverified", &[]));
}

#[test]
fn one_title_match_keeps_place_selection_and_printed_citation() {
    let bib = "@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}";
    let f = Fixture::new(bib);
    let mut cx = f.context();
    let mut view = f.view();
    Fixture::select(&mut view);
    let before = view.info.clone().unwrap();
    let proposal = f.begin(&mut view);
    assert_eq!(proposal.rows.len(), 1);
    assert_eq!(proposal.chosen, Some(0));
    let reference = f.confirm(&mut view);
    assert_eq!(view.place, Some(PreviewPlace { page: 2, y: 317 }));
    let after = view.info.as_ref().unwrap();
    assert_eq!(before.source.place_key(), after.source.place_key());
    assert_eq!(before.source.identity, after.source.identity);
    assert_eq!(after.source.reference.as_ref(), Some(&reference));
    let mut copy = Act::new(1, Action::CopyWithCitation);
    copy.selection = Some(9);
    let text = copied(view.act(copy, &mut cx).unwrap());
    assert!(
        text.contains("East wind") && text.contains("xiv") && text.contains("Vale"),
        "{text}"
    );
    let restored = f.restored();
    assert_eq!(restored.info.unwrap().source.reference.as_ref(), Some(&reference));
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
    assert!(!f.root.path().join("reader-links.json").exists());
}

#[test]
fn create_once_and_link_again_without_copying_the_file() {
    let f = Fixture::new("\n");
    let mut first = f.view();
    let mut other = f.view();
    for view in [&mut first, &mut other] {
        f.begin(view);
        f.send(view, Command::Create {}).unwrap();
    }
    let reference = f.confirm(&mut first);
    assert!(f.send(&mut other, Command::Confirm {}).is_err());
    let mut again = f.view();
    let reply = f.prepare(&mut again, &f.context(), false);
    assert!(matches!(reply, Reply::Linked {reference: same, ..} if same == reference));
    assert_eq!(f.library().matches("Invented Tides").count(), 1);
    assert!(!f.library().contains("file ="), "{}", f.library());
    assert_eq!(f.answers(&again).len(), 1);
    for mut view in [first, f.restored()] {
        let text = copied(view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
        assert!(text.contains("Vale") && text.contains("xiv"), "{text}");
    }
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
fn a_read_only_source_stays_external() {
    let bib = "@book{a,title={Invented Tides}}";
    let f = Fixture::new(bib);
    let path = f.root.path().join("voyages.bib");
    let original = fs::metadata(&path).unwrap().permissions();
    let mut permissions = original.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let bytes = fs::read(&f.file).unwrap();
    let mut view = f.view();
    f.begin(&mut view);
    f.send(&mut view, Command::Confirm {}).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), bib);
    assert_eq!(fs::read(&f.file).unwrap(), bytes);
    assert!(f.restored().info.unwrap().source.reference.is_some());
    fs::set_permissions(path, original).unwrap();
}

#[test]
fn the_citation_that_asked_for_a_link_goes_on_once_it_is_made() {
    use serde_json::json;
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}");
    let mut view = f.view();
    f.begin(&mut view);
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&f.engine);
    let mut shell = Shell::default();
    let handle = session.view().unwrap();
    session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
    let (tx, rx) = std::sync::mpsc::channel();
    shell.subscribe(Arc::new(move || tx.send(()).unwrap()));
    shell.session = Some(session);
    shell.views.insert(1, (handle, view));
    let mut call = |method, params| {
        let reply = shell.call(method, params, f.context())?;
        if let Reply::Started { job, .. } = reply {
            rx.recv_timeout(OPEN_TIME).unwrap();
            assert_eq!(shell.ready(), [job]);
            shell.finish(job, &mut f.context())
        } else {
            Ok(reply)
        }
    };
    let cite = json!({"action":"cite","doc":1,"page":2});
    let link = json!({"action":"link-reference","doc":1});
    let proposal = dialog(call(ShellMethod::PreviewAct, link).unwrap());
    assert!(proposal.confirm_enabled);
    let proposal = dialog(call(ShellMethod::PreviewAct, cite.clone()).unwrap());
    let confirm = json!({"doc":1,"turn":proposal.turn,"command":{"kind":"confirm"}});
    assert!(matches!(
        call(ShellMethod::PreviewLink, confirm.clone()).unwrap(),
        Reply::Linked {
            doc: 1,
            resume: true,
            ..
        }
    ));
    assert!(call(ShellMethod::PreviewLink, confirm).is_err());
    let resume = json!({"action":"resume","doc":1});
    let text = copied(call(ShellMethod::PreviewAct, resume.clone()).unwrap());
    assert!(text.contains("xiv"));
    assert!(call(ShellMethod::PreviewAct, resume).is_err());
    let text = copied(call(ShellMethod::PreviewAct, cite).unwrap());
    assert!(text.contains("xiv"));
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
fn a_listed_pdf_follows_the_library_until_a_person_answers() {
    let list = |a: &str, b: &str| format!("@book{{a,title={{Reed Lamps}}{a}}}\n@book{{b,title={{Tide Tables}}{b}}}");
    let f = Fixture::new(&list(",file={loose.pdf}", ""));
    let write = |text: String| {
        let library = f.root.path().join("voyages.bib");
        fs::write(&library, text).unwrap();
        f.engine.open_file_id(&library, &Cancellation::default()).unwrap();
    };
    let title = |view: &mut View| match f.prepare(view, &f.context(), true) {
        Reply::Linked { title, .. } => Some(title),
        _ => None,
    };
    f.choose_library();
    let mut view = f.view();
    assert_eq!(title(&mut view).as_deref(), Some("Reed Lamps"));
    assert!(f.answers(&view).is_empty());
    copied(view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    // The PDF moves to the other reference: the open window does not cite the
    // old one, and then shows the other.
    write(list("", ",file={loose.pdf}"));
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    assert_eq!(title(&mut view).as_deref(), Some("Tide Tables"));
    assert_eq!(title(&mut f.view()).as_deref(), Some("Tide Tables"));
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
fn removed_work_keeps_its_prefix_when_cited_from_the_reader() {
    use crate::picker::tests::{act, session};
    use serde_json::json;

    let f = Fixture::new("@book{a,title={Wind},author={Vale, Ada},year={2024},file={loose.pdf}}");
    let mut picker = session(&f.engine, "apa");
    let found = act(&mut picker, &f.engine, json!({"intent":"type","query":"see vale"}));
    let toggle = json!({"intent":"toggle","item":found.highlight});
    act(&mut picker, &f.engine, toggle.clone());
    act(&mut picker, &f.engine, toggle);
    let target = PreviewTarget::Item {
        item: ItemSelector::Key("a".into()),
        attachment: None,
    };
    let (source, revision, _) = f.engine.preview_snapshot(target, &Cancellation::default()).unwrap();
    let mut view = f.view();
    let info = Arc::make_mut(view.info.as_mut().unwrap());
    (info.source, info.revision) = (source, revision);
    let mut cx = f.context();
    cx.picker = Some(&mut picker);
    let mut cite = Act::new(1, Action::Cite);
    cite.pages = Some(PreviewPageField {
        text: "17".into(),
        filled: Some(String::new()),
    });
    view.act(cite, &mut cx).unwrap();
    let sent = act(&mut picker, &f.engine, json!({"intent":"enter","run_action":true}));
    assert!(sent.deliver.is_some());
    assert_eq!(sent.citation[0].note.as_deref(), Some("p. 17"));
    assert_eq!(sent.citation[0].details.prefix.as_deref(), Some("see"));
}

#[test]
fn the_picker_takes_the_answer_given_in_the_reader() {
    let f = Fixture::new("@book{a,title={Reed Lamps}}\n@book{b,title={Invented Tides},doi={10.5555/tides}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.search(&mut view, "Reed");
    f.confirm(&mut view);
    let copy = f.root.path().join("copy.pdf");
    fs::copy(&f.file, &copy).unwrap();
    let revision = Fingerprint::of_bytes(&fs::read(&copy).unwrap());
    let told = || links::told(&f.engine, &f.settings, &copy, &revision).unwrap().unwrap();
    assert_eq!(told().unwrap().object.as_record().unwrap().csl["title"], "Reed Lamps");
    // Another work took its place: ask again, and never guess the other reference.
    let library = f.root.path().join("voyages.bib");
    fs::write(&library, "@book{b,title={Invented Tides},doi={10.5555/tides}}").unwrap();
    f.engine.open_file_id(&library, &Cancellation::default()).unwrap();
    assert!(told().is_err());
}

#[test]
fn a_corrected_title_is_cited_after_the_open_window_noticed_it() {
    let f = Fixture::new("@book{a,title={Reed Lamps},doi={10.5555/lamps}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.search(&mut view, "Reed");
    f.confirm(&mut view);
    let path = f.root.path().join("voyages.bib");
    fs::write(&path, "@book{a,title={Reed Lanterns},doi={10.5555/lamps}}").unwrap();
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    let reply = f.prepare(&mut view, &f.context(), true);
    assert!(matches!(reply, Reply::Linked { title, .. } if title == "Reed Lanterns"));
    copied(view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
}

#[test]
fn a_copy_never_inherits_an_answer_whose_reference_became_another_work() {
    let f = Fixture::new("@book{a,title={Reed Lamps}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.search(&mut view, "Reed");
    f.confirm(&mut view);
    fs::write(f.root.path().join("voyages.bib"), "@book{a,title={Tide Tables}}").unwrap();
    let json = f.answers(&view).remove(0).1.replace("Reed Lamps", "Tide Tables");
    let json = json.replace("reed lamps", "tide tables");
    for place in ["0", "~"] {
        f.edit_answers(|entries| {
            entries.retain(|entry| !["0", "~"].contains(&entry["attachment"].as_str().unwrap()));
            let mut other = entries[0].clone();
            other["attachment"] = place.into();
            other["item"] = json.as_str().into();
            entries.push(other);
        });
        let copy = f.root.path().join("third.pdf");
        fs::copy(&f.file, &copy).unwrap();
        assert!(matches!(
            f.prepare(&mut f.view_for(copy), &f.context(), true),
            Reply::Link { .. }
        ));
    }
}

#[test]
fn a_file_name_is_no_title_to_suggest_by() {
    let f = Fixture::new("@book{a,title={Tides}}");
    let named = f.root.path().join("Tides.pdf");
    fs::copy(&f.file, &named).unwrap();
    let dialog = f.begin(&mut f.view_for(named));
    assert!(dialog.rows.is_empty() && dialog.chosen.is_none());
}

#[test]
fn an_answer_holds_for_every_copy_of_a_pdf_until_two_places_disagree() {
    let f = Fixture::new("@book{a,title={Reed Lamps}}\n@book{b,title={Fen Harbors}}");
    let linked = |mut view: View| match f.prepare(&mut view, &f.context(), true) {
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

#[test]
fn a_doi_in_the_pdf_only_suggests() {
    let f = Fixture::new("@book{a,title={Reed Lamps},doi={10.5555/tides}}");
    // It is offered, never decided: it can be a cited work's.
    assert!(matches!(f.prepare(&mut f.view(), &f.context(), true), Reply::Empty {}));
    let rows = f.begin(&mut f.view()).rows;
    assert_eq!(rows[0].reason.as_deref(), Some("Matching identifier"));
}

#[test]
fn a_printed_page_leads_to_one_page_or_asks_which() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    let choices = |found: PreviewGoTo| {
        let PreviewGoTo::Choose { value } = found else {
            panic!("{found:?}")
        };
        value.choices.into_iter().map(|choice| choice.page).collect::<Vec<_>>()
    };
    // Neither "3" nor "Plate 2" can be cited, and both can be gone to.
    let shown = ["xiv", "3", "3", "Plate 2"].map(|label| Some(label.to_owned()));
    view.labels = Some(vec![shown[0].clone(), None, None, None]);
    view.shown = Some(shown.to_vec());
    assert_eq!(view.go_to(" XIV ", 4), PreviewGoTo::Page { page: 1 });
    assert_eq!(view.go_to("plate 2", 4), PreviewGoTo::Page { page: 4 });
    assert_eq!(choices(view.go_to("3", 4)), [2, 3]);
    // Nothing is printed 4, but there is a fourth page. There is no ninth.
    assert_eq!(choices(view.go_to("4", 4)), [4]);
    assert!(choices(view.go_to("9", 4)).is_empty());
    // Without labels the number a person read counts for the pages after it.
    view.shown = Some(vec![None; 4]);
    view.labels = Some(vec![]);
    view.remember(2, Some("52".into()), &mut f.context());
    assert_eq!(view.go_to("53", 4), PreviewGoTo::Page { page: 3 });
}

#[test]
fn an_answer_sends_every_page_whose_number_it_changed() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    view.labels = Some(vec![]);
    view.pages = (1..=3)
        .map(|page| {
            let info = PageInfo {
                page,
                width: 600,
                height: 800,
                rotation: 0,
                label: None,
            };
            (page, info)
        })
        .collect();
    let changed = |view: &mut View| {
        view.remember(2, Some("52".into()), &mut f.context());
        let Reply::Effect { relabeled, .. } = view.relabel(effect(Effect::None {})) else {
            panic!()
        };
        relabeled.into_iter().map(|p| (p.page, p.label)).collect::<Vec<_>>()
    };
    for page in 1..=3 {
        assert_eq!(
            view.serve(page, view.info.as_ref().unwrap().pages, &f.context())
                .unwrap()
                .label,
            None
        );
    }
    let number = |page, label: &str| (page, Some(label.to_owned()));
    assert_eq!(changed(&mut view), [number(2, "52")]);
    // The same answer changes nothing, and nothing is sent twice.
    assert_eq!(changed(&mut view), []);
    // A PDF that numbers some of its pages is not counted, so a page shows
    // no number exactly when its field is empty.
    view.labels = Some(vec![Some("i".into()), None, None]);
    view.renumbered = true;
    assert_eq!(changed(&mut view), [number(1, "i")]);
    assert_eq!(view.range(3, 3), None);
    // Only confirmed numbers can continue a citation.
    view.labels = Some(vec![]);
    view.remember(1, Some("51".into()), &mut f.context());
    let made = Made {
        start: Some(1),
        learned: None,
    };
    view.cited(made, &mut f.context());
    changed(&mut view);
    let through = |view: &View| [1, 2, 3].map(|page| view.served[&page].through.clone());
    assert_eq!(
        through(&view),
        [None, Some(word("preview-cite-range", &[("label", "51–52")])), None]
    );
}

#[test]
fn cancelling_the_link_forgets_the_citation_that_asked_for_it() {
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let mut view = f.view();
    f.begin(&mut view);
    view.after_link = Some(Act::new(1, Action::Cite));
    f.send(&mut view, Command::Cancel {}).unwrap();
    f.begin(&mut view);
    f.confirm(&mut view);
}

/// A new reference goes into the library, so one that cannot be read, or that
/// Ibis only reads, takes none.
#[test]
fn a_reference_is_created_only_where_the_library_takes_it() {
    let f = Fixture::new("@book{stale,title={Invented Tides}}");
    let refused = |path: PathBuf| {
        let mut view = f.view();
        view.links.selection = Some(LibrarySelection::file(path));
        let proposal = f.begin(&mut view);
        assert!(!proposal.create_enabled && proposal.rows.is_empty());
        assert!(f.send(&mut view, Command::Create {}).is_err());
        proposal.notice.is_some()
    };
    assert!(refused(f.root.path().join("missing.bib")));
    let ris = f.root.path().join("other.ris");
    fs::write(&ris, "TY  - BOOK\nTI  - Reed Lamps\nER  - \n").unwrap();
    assert!(!refused(ris));
}

impl Fixture {
    fn create(&self) -> (View, ItemRef) {
        let mut view = self.view();
        self.begin(&mut view);
        self.send(&mut view, Command::Create {}).unwrap();
        let reference = self.confirm(&mut view);
        (view, reference)
    }
}

#[test]
fn open_in_reports_a_moved_pdf() {
    let f = Fixture::new("");
    let mut view = f.view();
    let open = |view: &mut View| view.act(Act::new(1, Action::Open), &mut f.context()).unwrap();
    assert!(matches!(
        open(&mut view),
        Reply::Effect {
            value: Effect::Uri { .. },
            ..
        }
    ));
    fs::remove_file(&f.file).unwrap();
    assert!(matches!(open(&mut view), Reply::Failure { message, .. } if message == word("preview-error-missing", &[])));
}

#[test]
fn sharing_a_linked_file_checks_the_original_bytes_even_after_restore() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    let share = |view: &mut View| view.act(Act::new(1, Action::Share), &mut f.context());
    for current in [&mut view, &mut f.restored()] {
        let Reply::Effect {
            value: Effect::File { path, name },
            ..
        } = share(current).unwrap()
        else {
            panic!()
        };
        assert_eq!(name, "loose.pdf");
        assert_eq!(fs::read(&path).unwrap(), fs::read(&f.file).unwrap());
        let staged = PathBuf::from(path);
        fs::remove_file(&staged).unwrap();
        fs::remove_dir(staged.parent().unwrap()).unwrap();
    }
    fs::write(&f.file, b"%PDF-1.7\nDifferent edition").unwrap();
    assert!(matches!(share(&mut view), Err(e) if e.reason == Some(ErrorReason::PdfChanged)));
}

#[test]
fn citations_and_search_read_the_current_record() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    let mut another = f.another_file();
    assert_eq!(f.begin(&mut another).rows.len(), 1);
    copied(f.restored().act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    for query in ["T", "Ti", "Tides", ""] {
        assert_eq!(f.search(&mut another, query).rows.len(), 1);
    }
    let library = f.root.path().join("voyages.bib");
    fs::write(&library, f.library().replace("Invented Tides", "Revised Tides")).unwrap();
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    let rows = f.search(&mut another, "Tides").rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Revised Tides");
    Fixture::select(&mut view);
    let mut copy = Act::new(1, Action::CopyWithCitation);
    copy.selection = Some(9);
    fs::write(&library, "\n").unwrap();
    assert!(view.act(copy, &mut f.context()).is_err());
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
fn reopening_a_loose_pdf_uses_the_new_implicit_selection() {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada}}");
    let other = f.root.path().join("other.bib");
    fs::write(&other, "@book{b,title={Invented Tides},author={Vale, May}}").unwrap();
    let mut shell = Shell::default();
    shell.subscribe(Arc::new(|| {}));
    let mut open = |path, author: &str| {
        let mut cx = f.context();
        cx.links.selection = Some(LibrarySelection::file(path));
        let request = serde_json::json!({"target":{"kind":"file","path":f.file}});
        shell.call(ShellMethod::PreviewOpen, request, cx).unwrap();
        let view = &mut shell.views.get_mut(&shell.next).unwrap().1;
        view.info = f.view().info;
        let proposal = f.begin(view);
        assert_eq!(proposal.rows.len(), 1);
        assert!(proposal.rows[0].byline.contains(author));
        let info = view.info.as_ref().unwrap();
        info.source.handle_key(&info.revision, view.links.key().as_ref())
    };
    let first = open(f.root.path().join("voyages.bib"), "Ada");
    assert_ne!(first, open(other, "May"));
}

#[test]
fn picker_search_stays_in_a_after_linking_and_citing_from_b() {
    let f = Fixture::new("@book{a,title={Invented Atlas},author={Vale, Ada}}");
    let search = || {
        crate::picker::search(
            &f.engine,
            "Invented",
            &[],
            catalogue::language(),
            Default::default(),
            &Cancellation::default(),
        )
        .unwrap()
        .sections
        .into_iter()
        .flat_map(|s| s.rows)
        .map(|r| r.title)
        .collect::<Vec<_>>()
    };
    assert_eq!(search(), ["Invented Atlas"]);
    let other = f.root.path().join("other.bib");
    fs::write(&other, "@book{b,title={Invented Tides},author={Vale, May},year={2026}}").unwrap();
    let mut view = f.view();
    view.links.selection = Some(LibrarySelection::file(other));
    assert_eq!(f.begin(&mut view).rows.len(), 1);
    assert_eq!(search(), ["Invented Atlas"]);
    f.confirm(&mut view);
    let mut picker = crate::picker::PickerSession::default();
    let mut cx = f.context();
    cx.picker = Some(&mut picker);
    assert!(copied(view.act(Act::new(1, Action::Cite), &mut cx).unwrap()).contains("Vale"));
    assert_eq!(search(), ["Invented Atlas"]);
}

#[test]
fn a_choice_whose_library_is_gone_saves_nothing() {
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let mut view = f.view();
    f.begin(&mut view);
    fs::remove_file(f.root.path().join("voyages.bib")).unwrap();
    assert!(matches!(f.send(&mut view, Command::Confirm {}), Err(e) if e.reason == Some(ErrorReason::AdditionChanged)));
    f.send(&mut view, Command::Create {}).unwrap();
    assert!(f.send(&mut view, Command::Confirm {}).is_err());
    assert!(!f.root.path().join("reader-links.json").exists());
    assert!(!f.root.path().join("voyages.bib").exists());
}

#[test]
fn confirm_checks_the_current_source_before_saving_a_choice() {
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let mut view = f.view();
    f.begin(&mut view);
    fs::write(f.root.path().join("voyages.bib"), "@book{a,title={Another Work}}").unwrap();
    assert!(matches!(f.send(&mut view, Command::Confirm {}), Err(e) if e.reason == Some(ErrorReason::AdditionChanged)));
    assert!(f.restored().info.unwrap().source.reference.is_none());
}

#[test]
fn explicit_file_scopes_suggestions_search_and_late_restoration() {
    let f = Fixture::new("@book{default,title={Invented Tides},author={Vale, Ada}}");
    let explicit = f.root.path().join("explicit.bib");
    fs::write(&explicit, "@book{chosen,title={Invented Tides},author={Vale, May}}").unwrap();
    let mut cx = f.context();
    cx.links.selection = Some(LibrarySelection::file(f.root.path().join("voyages.bib")));
    let mut shell = Shell::default();
    shell.subscribe(Arc::new(|| {}));
    let open = serde_json::json!({"target":{"kind":"file","path":f.file},"library_file":explicit});
    shell.call(ShellMethod::PreviewOpen, open, cx).unwrap();
    let view = &mut shell.views.get_mut(&1).unwrap().1;
    // Supply the rendered file without depending on PDFium.
    view.info = f.view().info;
    let handle = |view: &View| {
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
    let open = serde_json::json!({"target":{"kind":"file","path":f.file}});
    shell.call(ShellMethod::PreviewOpen, open, f.context()).unwrap();
    let view = &mut shell.views.get_mut(&2).unwrap().1;
    view.info = f.view().info;
    let proposal = dialog(f.prepare(view, &f.context(), true));
    assert!(proposal.notice.unwrap().contains("Invented Tides"));
    assert!(!proposal.create_enabled && proposal.rows.is_empty());
    assert!(f.search(view, "Tides").rows.is_empty());
}

#[test]
fn restore_checks_the_work_even_when_the_key_survives() {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.send(&mut view, Command::Confirm {}).unwrap();
    let path = f.root.path().join("voyages.bib");
    for (title, author, year, same) in [
        ("Invented Tides", "Vale", 2025, true),
        ("Invented Tides", "Tern", 2026, true),
        ("Invented Tides", "Tern", 2025, false),
        ("The Invented Tides", "Vale", 2025, false),
        ("Another Title", "Vale", 2026, false),
    ] {
        fs::write(
            &path,
            format!("@book{{a,title={{{title}}},author={{{author}, Ada}},year={{{year}}}}}"),
        )
        .unwrap();
        let view = f.restored();
        assert_eq!(
            view.info.as_ref().unwrap().source.reference.is_some(),
            same,
            "{title} {author} {year}"
        );
        if !same {
            assert_eq!(
                dialog(view.link_reply(1).unwrap()).notice,
                Some(word("preview-link-changed", &[("title", "Invented Tides")]))
            );
        }
    }
    fs::write(&path, "@book{b,title={Other}}\n@book{a,title={Broken").unwrap();
    let proposal = dialog(f.restored().link_reply(1).unwrap());
    assert_eq!(
        proposal.notice,
        Some(word("preview-link-missing", &[("title", "Invented Tides")]))
    );
    assert!(proposal.create_enabled);
    for (doi, title) in [("first", "Invented Tides"), ("second", "Another Book")] {
        let bib = format!("@book{{a,title={{Another Book}},author={{Tern, Kai}},doi={{10.5555/{doi}}}}}");
        fs::write(&path, bib).unwrap();
        let mut view = f.view();
        let proposal = dialog(f.prepare(&mut view, &f.context(), true));
        assert_eq!(proposal.notice, Some(word("preview-link-changed", &[("title", title)])));
        f.search(&mut view, "Tern");
        f.confirm(&mut view);
        assert!(f.restored().info.unwrap().source.reference.is_some());
    }
}

#[test]
fn restoring_a_link_compares_dois_only_when_both_are_present() {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2026},doi={10.5555/tides}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.confirm(&mut view);
    let path = f.root.path().join("voyages.bib");
    for (record, same) in [
        ("title={Invented Tides}", true),
        (
            "title={Another Book},author={Tern, Kai},year={2025},doi={10.5555/TIDES}",
            true,
        ),
        (
            "title={Invented Tides},author={Vale, Ada},year={2026},doi={10.5555/second}",
            false,
        ),
    ] {
        fs::write(&path, format!("@book{{a,{record}}}")).unwrap();
        assert_eq!(f.restored().info.unwrap().source.reference.is_some(), same, "{record}");
    }
}

/// A key that was renamed in the library is followed to the one reference that
/// is the work a person named, and to no other.
#[test]
fn restored_links_follow_a_renamed_key() {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.confirm(&mut view);
    let library = f.root.path().join("voyages.bib");
    let title = || match f.prepare(&mut f.view(), &f.context(), true) {
        Reply::Linked { title, .. } => Some(title),
        _ => None,
    };
    fs::write(&library, "@book{vale,title={Invented Tides},author={Vale, Ada}}").unwrap();
    assert_eq!(title().as_deref(), Some("Invented Tides"));
    fs::write(
        &library,
        "@book{a,title={Reed Lamps}}\n@book{vale,title={Invented Tides},author={Vale, Ada}}",
    )
    .unwrap();
    assert_eq!(title(), None);
}

#[test]
fn a_loose_file_outlives_library_edits_but_citation_checks_its_record() {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}");
    let mut view = f.view();
    f.begin(&mut view);
    f.send(&mut view, Command::Confirm {}).unwrap();
    let path = f.root.path().join("voyages.bib");
    for title in ["Invented Tides", "Changed"] {
        fs::write(
            &path,
            format!("@book{{a,title={{{title}}},author={{Vale, Ada}},year={{2026}}}}\n@book{{b,title={{Other}}}}"),
        )
        .unwrap();
        assert!(view.authorize(&f.engine).is_ok());
        assert_eq!(
            view.act(Act::new(1, Action::Cite), &mut f.context()).is_ok(),
            title == "Invented Tides"
        );
    }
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
        Fixture::select(&mut view);
        view.labels = None;
        view.confirmed = BTreeMap::from([(1, "xiii".into()), (2, "xiv".into())]);
        view.cited_from = Some(2);
        let pool = PreviewPool::new(PathBuf::new()).unwrap();
        let mut session = pool.session(&f.engine);
        let handle = session.view().unwrap();
        session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
        let mut shell = Shell::default();
        let (tx, rx) = std::sync::mpsc::channel();
        shell.subscribe(Arc::new(move || tx.send(()).unwrap()));
        session.hold_links();
        shell.session = Some(session);
        shell.views.insert(1, (handle, view));
        let mut start = |act| {
            let params = serde_json::to_value(act).unwrap();
            let Reply::Started { job, .. } = shell.call(ShellMethod::PreviewAct, params, f.context()).unwrap() else {
                panic!()
            };
            job
        };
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

fn zotero_view(f: &Fixture, title: Arc<Mutex<&'static str>>) -> View {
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
fn zotero_retries_and_checks_edits_and_deletion_before_confirm_and_cite() {
    let f = Fixture::new("");
    let title = Arc::new(Mutex::new("offline"));
    let mut view = zotero_view(&f, title.clone());
    assert!(f.begin(&mut view).notice.is_some());
    *title.recover_lock() = "Invented Tides";
    let found = f.search(&mut view, "Tides");
    assert!(found.notice.is_none());
    assert_eq!(found.rows.len(), 1);
    *title.recover_lock() = "Other Book";
    assert!(f.send(&mut view, Command::Confirm {}).is_err());
    assert!(!f.root.path().join("reader-links.json").exists());
    *title.recover_lock() = "Invented Tides";
    f.confirm(&mut view);
    copied(view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    for next in ["Other Book", "", "offline"] {
        *title.recover_lock() = next;
        assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    }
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
    let Reply::Linked {
        reference,
        zotero: true,
        ..
    } = f.prepare(&mut view, &f.context(), true)
    else {
        panic!()
    };
    assert_eq!(reference, external);
    let reply = view.act(Act::new(1, Action::Zotero), &mut f.context()).unwrap();
    assert!(
        matches!(reply, Reply::Effect { value: Effect::Uri { uri }, .. } if uri == "zotero://select/library/items/SYNTH234")
    );
    *title.recover_lock() = "";
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
}

#[test]
fn explicit_key_never_searches_or_installs_into_the_visible_picker() {
    let f = Fixture::new("@book{shared,title={Picker Book}}\n@book{only,title={Picker Only}}");
    let other = f.root.path().join("other.bib");
    fs::write(&other, "@book{shared,title={Reader Book}}").unwrap();
    let before = f.engine.snapshot().unwrap();
    let mut picker = crate::picker::PickerSession::default();
    let mut shell = Shell::default();
    let (tx, rx) = std::sync::mpsc::channel();
    shell.subscribe(Arc::new(move || tx.send(()).unwrap()));
    // Neither work has a PDF. Recovery names the work the opener actually resolved.
    for (key, expected) in [("shared", "Reader Book"), ("only", "")] {
        let mut cx = f.context();
        cx.picker = Some(&mut picker);
        let open = serde_json::json!({"target":{"kind":"key","key":key},"library_file":other});
        let Reply::Started { job, .. } = shell.call(ShellMethod::PreviewOpen, open, cx).unwrap() else {
            panic!()
        };
        rx.recv_timeout(OPEN_TIME).unwrap();
        assert_eq!(shell.ready(), [job]);
        let Reply::Failure { title, .. } = shell.finish(job, &mut f.context()).unwrap() else {
            panic!()
        };
        assert_eq!(title, expected);
        assert!(Arc::ptr_eq(&before, &f.engine.snapshot().unwrap()));
    }
}

#[test]
fn a_listed_pdf_ibis_cannot_show_says_why_and_offers_what_can_be_opened() {
    let f = Fixture::new("@book{both,title={Both},doi={10.5555/both},file={page.pdf;torn.pdf}}");
    let folder = f.root.path().canonicalize().unwrap();
    let library = folder.join("other.bib");
    fs::write(
        &library,
        "@book{gone,title={Gone},file={gone.pdf}}\n@book{web,title={Web},file={gone.pdf},url={https://example.org/web}}\n\
         @book{torn,title={Torn},file={torn.pdf}}\n@book{page,title={Page},file={page.pdf}}\n@book{bare,title={Bare}}\n\
         @book{two,title={Two},file={page.pdf;torn.pdf}}",
    )
    .unwrap();
    fs::write(folder.join("torn.pdf"), "%PDF-1.7\n1 0 obj\n<</Type/Catalog").unwrap();
    fs::write(folder.join("page.pdf"), "<html>Sign in to read this</html>").unwrap();
    let mut shell = Shell::default();
    let (tx, rx) = std::sync::mpsc::channel();
    shell.subscribe(Arc::new(move || tx.send(()).unwrap()));
    let file = |name: &str| String::from(url::Url::from_file_path(folder.join(name)).unwrap());
    let library_uri = file("other.bib");
    let another = "Open in Another App";
    let mut fails = |target: serde_json::Value, library: Option<&std::path::Path>| {
        let open = serde_json::json!({"target":target,"library_file":library});
        let Reply::Started { job, .. } = shell.call(ShellMethod::PreviewOpen, open, f.context()).unwrap() else {
            panic!()
        };
        rx.recv_timeout(OPEN_TIME).unwrap();
        let Reply::Failure {
            title,
            message,
            no_pdf,
            recovery,
            ..
        } = shell.finish(job, &mut f.context()).unwrap()
        else {
            panic!()
        };
        assert_eq!(no_pdf, message == word("preview-error-no-pdf", &[]));
        (title, message, recovery.map(|button| (button.label, button.uri)))
    };
    for (key, title, error, offered) in [
        ("gone", "Gone", "missing", Some(("Open Library File", library_uri))),
        (
            "web",
            "Web",
            "missing",
            Some(("Open Link", "https://example.org/web".into())),
        ),
        ("torn", "Torn", "damaged", Some((another, file("torn.pdf")))),
        ("page", "Page", "damaged", Some((another, file("page.pdf")))),
        ("bare", "Bare", "no-pdf", None),
        // The first is no PDF, so the second is the one that was tried.
        ("two", "Two", "damaged", Some((another, file("torn.pdf")))),
    ] {
        let said = fails(serde_json::json!({"kind":"key","key":key}), Some(&library));
        let offered = offered.map(|(label, uri)| (label.to_owned(), uri));
        assert_eq!(
            said,
            (title.into(), word(&format!("preview-error-{error}"), &[]), offered),
            "{key}"
        );
    }
    // A DOI finds the reference for the failure as it does for the PDF.
    let torn = Some((another.to_owned(), file("torn.pdf")));
    let doi = fails(serde_json::json!({"kind":"key","key":"10.5555/both"}), None);
    assert_eq!(doi, ("Both".into(), word("preview-error-damaged", &[]), torn));
    // Of several PDFs, the one the person chose.
    let item = ItemSelector::Key("both".into());
    let target = PreviewTarget::Item {
        item: item.clone(),
        attachment: None,
    };
    let (source, _, _) = f.engine.preview_snapshot(target, &Cancellation::default()).unwrap();
    let chosen = serde_json::json!({"kind":"item","item":item,"attachment":source.attachments[0].id});
    let page = Some((another.to_owned(), file("page.pdf")));
    assert_eq!(
        fails(chosen, None),
        ("Both".into(), word("preview-error-damaged", &[]), page)
    );
}

#[test]
fn a_row_of_the_picker_opens_in_the_library_the_picker_shows() {
    let f = Fixture::new("@book{shared,title={Picker Book}}");
    let other = f.root.path().join("other.bib");
    fs::write(&other, "@book{shared,title={Reader Book}}").unwrap();
    let row = f
        .engine
        .snapshot()
        .unwrap()
        .objects()
        .first()
        .unwrap()
        .object
        .as_record()
        .unwrap()
        .id
        .clone();
    let mut picker = crate::picker::PickerSession::default();
    let mut shell = Shell::default();
    shell.subscribe(Arc::new(|| ()));
    // The shells name the library file with every request.
    for (target, separate) in [
        (
            serde_json::json!({"kind":"item","item":{"by":"id","value":row},"attachment":null}),
            false,
        ),
        (serde_json::json!({"kind":"key","key":"shared"}), true),
    ] {
        let mut cx = f.context();
        cx.picker = Some(&mut picker);
        let open = serde_json::json!({"target":target,"library_file":other});
        shell.call(ShellMethod::PreviewOpen, open, cx).unwrap();
        assert_eq!(shell.views[&shell.next].1.explicit.is_some(), separate);
    }
}

#[test]
fn stalled_search_is_cancellable_and_releases_the_link_worker() {
    use std::sync::mpsc;
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let mut view = f.view();
    let turn = f.begin(&mut view).turn;
    let (entered, started) = mpsc::channel();
    let (release, blocked) = mpsc::channel();
    let blocked = Mutex::new(blocked);
    view.links.checks.read_fixture = Some(Arc::new(move |_, _| {
        entered.send(()).unwrap();
        let _ = blocked.recover_lock().recv_timeout(OPEN_TIME);
        Ok(())
    }));
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&f.engine);
    let handle = session.view().unwrap();
    session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
    let mut shell = Shell::default();
    let (tx, rx) = mpsc::channel();
    shell.subscribe(Arc::new(move || {
        let _ = tx.send(());
    }));
    shell.session = Some(session);
    shell.views.insert(1, (handle, view));
    let search = serde_json::json!({"doc":1,"turn":turn,"command":{"kind":"search","query":"Tides"}});
    let Reply::Started { job, .. } = shell
        .call(ShellMethod::PreviewLink, search.clone(), f.context())
        .unwrap()
    else {
        panic!()
    };
    started.recv_timeout(OPEN_TIME).unwrap();
    shell.cancel(job);
    assert_eq!(shell.ready(), [job]);
    shell.views.get_mut(&1).unwrap().1.links.checks.read_fixture = None;
    let Reply::Started { job, .. } = shell.call(ShellMethod::PreviewLink, search, f.context()).unwrap() else {
        panic!()
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
        if shell.ready().contains(&job) {
            break;
        }
    }
    assert_eq!(dialog(shell.finish(job, &mut f.context()).unwrap()).rows.len(), 1);
    release.send(()).unwrap();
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

#[test]
fn citing_through_keeps_the_start_and_a_typed_number_is_the_pages() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    let info = Arc::make_mut(view.info.as_mut().unwrap());
    info.pages = 9;
    view.labels = Some(vec![]);
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&f.engine);
    let handle = session.view().unwrap();
    session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
    let mut shell = Shell::default();
    let (tx, rx) = std::sync::mpsc::channel();
    shell.subscribe(Arc::new(move || tx.send(()).unwrap()));
    shell.session = Some(session);
    shell.views.insert(1, (handle, view));
    let mut call = |action, page, printed: Option<&str>| {
        let mut act = Act::new(1, action);
        act.page = Some(page);
        act.pages = printed.map(|text| PreviewPageField {
            text: text.into(),
            filled: Some(String::new()),
        });
        let params = serde_json::to_value(act).unwrap();
        match shell.call(ShellMethod::PreviewAct, params, f.context())? {
            Reply::Started { job, .. } => {
                rx.recv_timeout(OPEN_TIME).unwrap();
                assert_eq!(shell.ready(), [job]);
                shell.finish(job, &mut f.context())
            }
            reply => Ok(reply),
        }
    };
    let refused = |reply| {
        matches!(
            reply,
            Reply::Effect {
                value: Effect::Page { .. },
                ..
            }
        )
    };
    // Citing through needs both numbers. Typing this page's gives it.
    assert!(refused(call(Action::CiteThrough, 2, None).unwrap()));
    assert!(refused(call(Action::Cite, 2, None).unwrap()));
    assert!(refused(call(Action::Cite, 2, Some("chap.")).unwrap()));
    assert!(refused(call(Action::Cite, 2, Some("")).unwrap()));
    // Deliberately blanking the field cites the work alone.
    assert!(!copied(call(Action::Cite, 2, Some(" ")).unwrap()).contains("p."));
    // Nothing continues from there, so the next range starts at its own page.
    let text = copied(call(Action::CiteThrough, 3, Some("iii")).unwrap());
    assert!(text.contains("p. iii") && !text.contains('–'), "{text}");
    assert!(copied(call(Action::Cite, 2, Some(" ii ")).unwrap()).contains("p. ii"));
    // The number counts for that page from now on.
    assert!(copied(call(Action::Cite, 2, None).unwrap()).contains("p. ii"));
    let text = copied(call(Action::CiteThrough, 5, Some("v")).unwrap());
    assert!(text.contains("pp. ii–v"), "{text}");
    // A range typed for one page teaches nothing about it.
    assert!(copied(call(Action::CopyWithCitation, 8, Some("viii-ix")).unwrap()).contains("viii"));
    assert!(refused(call(Action::CiteThrough, 8, None).unwrap()));
    let text = copied(call(Action::Resume, 8, Some("viii")).unwrap());
    assert!(text.contains("pp. ii–viii"), "{text}");
    // A quotation needs a page, and a number that was refused teaches nothing.
    assert!(refused(call(Action::CopyWithCitation, 9, Some("")).unwrap()));
    assert!(refused(call(Action::CopyWithCitation, 9, Some("chap. 3")).unwrap()));
    assert!(refused(call(Action::Cite, 9, None).unwrap()));
    // A number read off the page can be corrected.
    assert!(copied(call(Action::Cite, 8, Some("ix")).unwrap()).contains("p. ix"));
    assert!(copied(call(Action::Cite, 8, None).unwrap()).contains("p. ix"));
    assert!(copied(call(Action::Cite, 8, Some("viii")).unwrap()).contains("p. viii"));
    assert!(copied(call(Action::Cite, 2, None).unwrap()).contains("p. ii"));
    let text = copied(call(Action::CiteThrough, 8, None).unwrap());
    assert!(text.contains("pp. ii–viii"), "{text}");
    // A citation that failed is not one to cite through from.
    let away = f.file.with_extension("away");
    fs::rename(&f.file, &away).unwrap();
    assert!(call(Action::Cite, 5, None).is_err());
    fs::rename(away, &f.file).unwrap();
    let text = copied(call(Action::CiteThrough, 8, None).unwrap());
    assert!(text.contains("pp. ii–viii"), "{text}");
    // Citing one page starts over, and an earlier page can end the range.
    assert!(copied(call(Action::Cite, 5, None).unwrap()).contains("p. v"));
    let text = copied(call(Action::CiteThrough, 2, None).unwrap());
    assert!(text.contains("pp. ii–v"), "{text}");
}

#[test]
fn the_pdfs_own_number_is_cited_as_printed_and_never_changed() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    Arc::make_mut(view.info.as_mut().unwrap()).pages = 2;
    // Neither a verse nor an empty page.
    view.labels = Some(vec![Some("V.5".into()), Some("P".into())]);
    for (page, label) in [(1, "V.5"), (2, "P")] {
        let mut act = Act::new(1, Action::Cite);
        act.page = Some(page);
        let text = copied(view.act(act.clone(), &mut f.context()).unwrap());
        assert!(text.contains(&format!("p. {label}")), "{text}");
        act.pages = Some(PreviewPageField {
            text: "40".into(),
            filled: Some(label.into()),
        });
        assert!(copied(view.act(act, &mut f.context()).unwrap()).contains("p. 40"));
        assert_eq!(view.label(page).as_deref(), Some(label));
    }
}

#[test]
fn an_answer_sends_the_selections_new_number_once() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    let selected = |view: &mut View| {
        let Reply::Effect { selected, .. } = view.relabel(effect(Effect::None {})) else {
            panic!()
        };
        selected
    };
    view.selection = None;
    assert_eq!(selected(&mut view), None);
    view.labels = Some(vec![Some("7".into()), Some("8".into())]);
    view.selection = Some(Selection {
        id: 9,
        text: "East wind".into(),
        first: 1,
        last: 2,
        pages: "7".into(),
        rects: vec![],
        region: None,
    });
    assert_eq!(selected(&mut view).as_deref(), Some("7–8"));
    assert_eq!(selected(&mut view), None);
}

#[test]
fn an_untouched_page_field_is_the_number_the_page_has() {
    let typed = |text: &str, filled: Option<&str>| {
        PreviewPageField {
            text: text.into(),
            filled: filled.map(Into::into),
        }
        .typed()
        .map(str::to_owned)
    };
    for (text, filled) in [("", None), ("", Some("")), ("12", Some("12"))] {
        assert_eq!(typed(text, filled), None);
    }
    for (text, filled) in [("13", None), ("13", Some("12")), ("13", Some("")), ("", Some("12"))] {
        assert_eq!(typed(text, filled).as_deref(), Some(text));
    }
}

/// A window opened outside the picker reads the library file for itself.
#[test]
fn a_window_with_its_own_library_cites_what_the_file_says_now() {
    let f = Fixture::new("");
    let bib = f.root.path().join("other.bib");
    let write = |title: &str, more: &str| {
        let entry = format!("@book{{tides,title={{{title}}},author={{Vale, Ada}},year={{2020}},file={{loose.pdf}}}}");
        fs::write(&bib, format!("{entry}\n{more}")).unwrap();
    };
    // As `Shell::open` does for a request that names a library file.
    let open = || {
        let engine = f.engine.isolated().unwrap();
        engine.open_file_id(&bib, &Cancellation::default()).unwrap();
        let target = PreviewTarget::Item {
            item: ItemSelector::Key("tides".into()),
            attachment: None,
        };
        let (source, revision, _) = engine.preview_snapshot(target, &Cancellation::default()).unwrap();
        let mut view = f.view();
        view.links = Default::default();
        let mut info = (**view.info.as_ref().unwrap()).clone();
        info.source = source;
        info.revision = revision;
        view.info = Some(Arc::new(info));
        view.explicit = Some(engine);
        view
    };
    let key = |view: &View| {
        let info = view.info.as_ref().unwrap();
        info.source.handle_key(&info.revision, None)
    };
    let title = |view: &View| view.info.as_ref().unwrap().source.title.clone().unwrap();
    write("Wrong Title", "");
    let mut left_open = open();
    // Another reference changes nothing here, so the window stays.
    write("Wrong Title", "@book{lamp,title={Invented Lamp}}");
    assert_eq!(key(&left_open), key(&open()));
    write("Right Title", "@book{lamp,title={Invented Lamp}}");
    // Opened again, the window takes the corrected reference.
    assert_ne!(key(&left_open), key(&open()));
    // Left open, it cites the corrected reference too.
    copied(left_open.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    assert_eq!(title(&left_open), "Right Title");
    // A file that can't be read now leaves what was read.
    fs::remove_file(&bib).unwrap();
    copied(left_open.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    assert_eq!(title(&left_open), "Right Title");
}

/// A reference added after the picker read its library opens from a read of its own.
#[test]
fn a_window_goes_over_to_the_pickers_library_once_that_has_the_reference() {
    let f = Fixture::new("");
    let bib = f.root.path().join("other.bib");
    let write = |title: &str| {
        let entry = format!("@book{{tides,title={{{title}}},author={{Vale, Ada}},year={{2020}},file={{loose.pdf}}}}");
        fs::write(&bib, entry).unwrap();
    };
    write("Wrong Title");
    let own = f.engine.isolated().unwrap();
    let library = own.open_file_id(&bib, &Cancellation::default()).unwrap();
    let target = PreviewTarget::Item {
        item: ItemSelector::Key("tides".into()),
        attachment: None,
    };
    let (source, revision, _) = own.preview_snapshot(target, &Cancellation::default()).unwrap();
    assert_eq!(source.reference.as_ref().unwrap().library, library);
    let mut view = f.view();
    view.links = Default::default();
    let mut info = (**view.info.as_ref().unwrap()).clone();
    (info.source, info.revision) = (source, revision);
    view.info = Some(Arc::new(info));
    (view.explicit, view.until_picked) = (Some(own), true);
    copied(view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    assert!(view.explicit.is_some());
    // The picker has read its library again. This window's own read has no way to.
    write("Right Title");
    f.engine.open_file_id(&bib, &Cancellation::default()).unwrap();
    fs::remove_file(&bib).unwrap();
    copied(view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap());
    assert_eq!(view.info.as_ref().unwrap().source.title.as_deref(), Some("Right Title"));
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

fn selection_shell(f: &Fixture, mut view: View) -> Shell {
    Fixture::select(&mut view);
    Arc::make_mut(view.info.as_mut().unwrap()).pages = 17;
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&f.engine);
    let handle = session.view().unwrap();
    session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
    session.hold_links();
    let mut shell = Shell::default();
    shell.subscribe(Arc::new(|| {}));
    shell.session = Some(session);
    shell.views.insert(1, (handle, view));
    shell
}

fn drag(to: u32, mode: &str) -> Value {
    serde_json::json!({"doc":1,"from":{"page":1,"x":0,"y":0},"to":{"page":to,"x":30000,"y":30000},"mode":mode})
}

fn selection_action(id: u64, action: Action) -> Value {
    let mut act = Act::new(1, action);
    act.selection = Some(id);
    serde_json::to_value(act).unwrap()
}

fn quotation_shell() -> (Fixture, Shell) {
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2020},file={loose.pdf}}");
    let mut view = f.view();
    let target = PreviewTarget::Item {
        item: ItemSelector::Key("a".into()),
        attachment: None,
    };
    let (source, revision, _) = f.engine.preview_snapshot(target, &Cancellation::default()).unwrap();
    let info = Arc::make_mut(view.info.as_mut().unwrap());
    info.source = source;
    info.revision = revision;
    view.labels = Some(vec![]);
    view.offset = Some(10);
    let shell = selection_shell(&f, view);
    (f, shell)
}

#[test]
fn answering_a_page_does_not_confirm_a_similar_passage() {
    let (f, mut shell) = quotation_shell();
    let view = &mut shell.views.get_mut(&1).unwrap().1;
    view.similar = true;
    view.selection = None;
    for action in ["cite", "resume"] {
        let params = serde_json::json!({"doc":1,"action":action,"page":2,"pages":{"text":"12"}});
        let reply = shell.call(ShellMethod::PreviewAct, params, f.context()).unwrap();
        assert!(matches!(reply, Reply::Effect { value: Effect::Page { problem }, .. }
            if problem == word("preview-similar-passage", &[])));
    }
    assert!(shell.views[&1].1.confirmed.is_empty());
}

#[test]
fn a_page_answer_resumes_only_the_requested_quotation() {
    let (f, mut shell) = quotation_shell();
    let call = |shell: &mut Shell, action: &str, page: u32, text: &str| {
        let params = serde_json::json!({
            "doc":1,"action":action,"page":page,"selection":9,"pages":{"text":text,"filled":""}
        });
        shell.call(ShellMethod::PreviewAct, params, f.context())
    };
    let asks = |reply| {
        matches!(
            reply,
            Reply::Effect {
                value: Effect::Page { .. },
                ..
            }
        )
    };
    let preview = |shell: &mut Shell, text: &str| {
        let params = serde_json::json!({
            "doc":1,"action":"cite","page":2,"selection":9,"preview":true,"pages":{"text":text,"filled":""}
        });
        shell.call(ShellMethod::PreviewAct, params, f.context()).unwrap()
    };
    assert!(asks(preview(&mut shell, "")));
    assert!(call(&mut shell, "resume", 2, "12").is_err());
    assert!(asks(call(&mut shell, "cite", 2, "").unwrap()));
    assert!(asks(call(&mut shell, "copy-with-citation", 2, "").unwrap()));
    assert!(call(&mut shell, "resume", 1, "12").is_err());
    assert!(call(&mut shell, "resume", 2, "12").is_err());
    assert!(asks(call(&mut shell, "copy-with-citation", 2, "").unwrap()));
    call(&mut shell, "clear-selection", 2, "").unwrap();
    Fixture::select(&mut shell.views.get_mut(&1).unwrap().1);
    assert!(call(&mut shell, "resume", 2, "12").is_err());
    // An answer for a page we left, even after returning there, is no longer current.
    assert!(asks(call(&mut shell, "copy-with-citation", 2, "").unwrap()));
    for page in [1, 2] {
        shell
            .call(
                ShellMethod::PreviewPlace,
                serde_json::json!({"doc":1,"page":page}),
                f.context(),
            )
            .unwrap();
    }
    assert!(call(&mut shell, "resume", 2, "12").is_err());
    assert!(asks(call(&mut shell, "copy-with-citation", 2, "").unwrap()));
    assert!(copied(call(&mut shell, "copy", 2, "").unwrap()).contains("East wind"));
    assert!(call(&mut shell, "resume", 2, "12").is_err());
    let prompt = call(&mut shell, "copy-with-citation", 1, "31").unwrap();
    assert!(matches!(&prompt, Reply::Effect { selected: Some(pages), .. } if pages.is_empty()));
    assert!(asks(prompt));
    assert!(asks(call(&mut shell, "resume", 1, "").unwrap()));
    assert!(asks(call(&mut shell, "resume", 1, "chap. 3").unwrap()));
    // Neither an invalid preview nor a successful one replaces the pending quotation.
    assert!(asks(preview(&mut shell, "")));
    assert!(matches!(preview(&mut shell, "12"), Reply::Citation { text, .. } if text.contains("p. 12")));
    assert!(shell.views[&1].1.confirmed.is_empty());
    let text = copied(call(&mut shell, "resume", 1, "12").unwrap());
    assert!(
        text.starts_with("“East wind” ") && text.contains("Vale") && text.contains("p. 12"),
        "{text}"
    );
    assert!(call(&mut shell, "resume", 1, "12").is_err());
    assert!(copied(call(&mut shell, "cite-selection", 1, "31").unwrap()).contains("p. 12"));
    assert!(asks(call(&mut shell, "cite", 1, "").unwrap()));
    let text = copied(call(&mut shell, "resume", 1, "11").unwrap());
    assert!(text.contains("p. 11") && !text.contains("East wind"), "{text}");
    assert!(copied(call(&mut shell, "cite-selection", 1, "").unwrap()).contains("p. 12"));
}

#[test]
fn late_page_labels_cannot_replace_a_newer_quotation_prompt() {
    let f = Fixture::new("\n");
    let (mut view, _) = f.create();
    view.labels = None;
    let mut shell = selection_shell(&f, view);
    let request = |action| serde_json::json!({"doc":1, "page":2, "action":action, "selection":9});
    let Reply::Started { job, .. } = shell
        .call(ShellMethod::PreviewAct, request("cite"), f.context())
        .unwrap()
    else {
        panic!("expected a label lookup");
    };
    shell.views.get_mut(&1).unwrap().1.labels = Some(vec![]);
    assert!(matches!(
        shell.call(ShellMethod::PreviewAct, request("copy-with-citation"), f.context()),
        Ok(Reply::Effect {
            value: Effect::Page { .. },
            ..
        })
    ));
    let pending = shell.pending[&job].job;
    shell
        .session
        .as_mut()
        .unwrap()
        .complete_test_job(pending, PreviewResult::Labels(vec![]));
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
    let refused = |shell: &mut Shell| {
        for action in ["share", "copy", "copy-with-citation", "cite", "cite-selection"] {
            let params = serde_json::json!({"doc":1,"action":action,"page":1});
            assert!(
                matches!(
                    shell.call(ShellMethod::PreviewAct, params, f.context()),
                    Ok(Reply::Failure { message, .. }) if !message.is_empty()
                ),
                "{action}"
            );
        }
    };
    refused(&mut shell);
    let Reply::Started { job, .. } = shell
        .call(ShellMethod::PreviewSelect, drag(1, "word"), f.context())
        .unwrap()
    else {
        panic!()
    };
    refused(&mut shell);
    let clear = serde_json::json!({"doc":1,"action":"clear-selection"});
    assert!(matches!(
        shell.call(ShellMethod::PreviewAct, clear, f.context()),
        Ok(Reply::Empty {})
    ));
    assert!(matches!(shell.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
    let share = serde_json::json!({"doc":1,"action":"share"});
    let Ok(Reply::Effect {
        value: Effect::File { path, .. },
        ..
    }) = shell.call(ShellMethod::PreviewAct, share, f.context())
    else {
        panic!()
    };
    let staged = PathBuf::from(path);
    fs::remove_file(&staged).unwrap();
    fs::remove_dir(staged.parent().unwrap()).unwrap();
}

#[test]
fn too_long_a_drag_retires_both_a_selection_and_a_pending_drag() {
    let f = Fixture::new("");
    let mut shell = selection_shell(&f, f.view());
    let refuse = |shell: &mut Shell| {
        let error = shell
            .call(ShellMethod::PreviewSelect, drag(17, "text"), f.context())
            .err()
            .unwrap();
        assert_eq!(error.code, ErrorCode::BadInput);
    };
    refuse(&mut shell);
    for action in [Action::Copy, Action::Share, Action::Cite] {
        let error = shell
            .call(ShellMethod::PreviewAct, selection_action(9, action), f.context())
            .err()
            .unwrap();
        assert_eq!(error.code, ErrorCode::NotFound);
    }
    let Reply::Started { job, .. } = shell
        .call(ShellMethod::PreviewSelect, drag(3, "text"), f.context())
        .unwrap()
    else {
        panic!()
    };
    refuse(&mut shell);
    assert!(!shell.pending.contains_key(&job));
    assert!(matches!(shell.finish(job, &mut f.context()), Ok(Reply::Cancelled {})));
}

#[test]
fn a_region_cannot_leave_after_another_drag_or_a_change_of_edition() {
    for changed in [false, true] {
        let f = Fixture::new("");
        let mut shell = selection_shell(&f, f.view());
        let Reply::Started { job, .. } = shell
            .call(ShellMethod::PreviewSelect, drag(1, "region"), f.context())
            .unwrap()
        else {
            panic!()
        };
        let page = PageInfo {
            page: 1,
            width: 600000,
            height: 800000,
            rotation: 0,
            label: None,
        };
        let pending = shell.pending[&job].job;
        shell
            .session
            .as_mut()
            .unwrap()
            .complete_test_job(pending, PreviewResult::Inspected(vec![(page, None)]));
        let Reply::Selection { value } = shell.finish(job, &mut f.context()).unwrap() else {
            panic!()
        };
        let act = selection_action(value.id, Action::Share);
        let Reply::Started { job, .. } = shell.call(ShellMethod::PreviewAct, act, f.context()).unwrap() else {
            panic!()
        };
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
        let pending = shell.pending[&job].job;
        shell
            .session
            .as_mut()
            .unwrap()
            .complete_test_job(pending, PreviewResult::Tile(tile));
        if changed {
            fs::write(&f.file, b"%PDF-1.7\nOther edition").unwrap();
        } else {
            assert!(
                shell
                    .call(ShellMethod::PreviewSelect, drag(17, "text"), f.context())
                    .is_err()
            );
        }
        let error = shell.finish(job, &mut f.context()).err().unwrap();
        if changed {
            assert_eq!(error.reason, Some(ErrorReason::PdfChanged));
        } else {
            assert_eq!(error.code, ErrorCode::NotFound);
        }
    }
}

#[test]
fn copy_and_share_recheck_the_selected_file() {
    let f = Fixture::new("");
    let mut shell = selection_shell(&f, f.view());
    fs::write(&f.file, b"%PDF-1.7\nOther edition").unwrap();
    for action in [Action::Copy, Action::Share] {
        let error = shell
            .call(ShellMethod::PreviewAct, selection_action(9, action), f.context())
            .err()
            .unwrap();
        assert_eq!(error.reason, Some(ErrorReason::PdfChanged));
    }
}

#[test]
fn a_late_citation_checks_both_the_selection_and_document_revision() {
    for changed in [false, true] {
        let f = Fixture::new("\n");
        let (view, _) = f.create();
        let mut shell = selection_shell(&f, view);
        let params = selection_action(9, Action::CopyWithCitation);
        let Reply::Started { job, .. } = shell.call(ShellMethod::PreviewAct, params, f.context()).unwrap() else {
            panic!()
        };
        let pending = shell.pending[&job].job;
        let reply = effect(Effect::Copy {
            text: "East wind".into(),
            html: None,
            rtf: None,
            notice: None,
        });
        shell.session.as_mut().unwrap().complete_test_job(
            pending,
            PreviewResult::Cited(
                Box::new(reply),
                Made {
                    start: None,
                    learned: None,
                },
            ),
        );
        if changed {
            let view = &mut shell.views.get_mut(&1).unwrap().1;
            Arc::make_mut(view.info.as_mut().unwrap()).revision = Fingerprint::of_bytes(b"second edition");
        } else {
            assert!(
                shell
                    .call(ShellMethod::PreviewSelect, drag(17, "text"), f.context())
                    .is_err()
            );
        }
        let error = shell.finish(job, &mut f.context()).err().unwrap();
        if changed {
            assert_eq!(error.reason, Some(ErrorReason::PdfChanged));
        } else {
            assert_eq!(error.code, ErrorCode::NotFound);
        }
    }
}
