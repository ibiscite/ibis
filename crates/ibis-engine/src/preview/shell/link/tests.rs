use super::*;
use ibis_sources::pdf::PdfDetails;
use ibis_sources::pdf::{
    checked_details,
    read_details::{details, invented_pdf_with_details},
};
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
        let bytes = invented_pdf_with_details(
            &["Cover", "East wind"],
            &[
                ("Title", "Invented Tides"),
                ("Author", "Ada Vale"),
                ("doi", "10.5555/tides"),
            ],
            None,
        );
        let details = checked_details(details(&bytes).unwrap()).unwrap();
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
            profile: None,
            output: None,
            output_locale: None,
        }
    }

    fn view(&self) -> View {
        self.view_for(self.file.clone())
    }

    fn another_file(&self) -> View {
        let other = self.root.path().join("another.pdf");
        fs::copy(&self.file, &other).unwrap();
        self.view_for(other)
    }

    fn view_for(&self, file: PathBuf) -> View {
        let (source, revision, _) = self
            .engine
            .preview_snapshot(PreviewTarget::File(file), &Cancellation::default())
            .unwrap();
        View {
            info: Some(Arc::new(PreviewDocument {
                local: false,
                source,
                revision,
                pages: 2,
                first: Err(RenderError::Page),
                at: None,
                hit: None,
            })),
            place: Some(PreviewPlace { page: 2, y: 317 }),
            labels: Some(vec![None, Some("xiv".into())]),
            selection: Some(Selection {
                id: 9,
                text: "East wind".into(),
                first: 2,
                last: 2,
                region: None,
                rects: vec![PreviewSelectionPage {
                    page: 2,
                    rects: vec![PreviewRect {
                        left: 1,
                        top: 5,
                        right: 80,
                        bottom: 30,
                    }],
                }],
            }),
            ..View::default()
        }
    }

    fn prepare(&self, view: &mut View, cx: &Context<'_>, restore: bool) -> Reply {
        let result = links::prepare(
            view.info.clone().unwrap(),
            &self.settings,
            cx.engine,
            view.link_library(cx.library.clone()).as_ref(),
            None,
            &Cancellation::default(),
            (!restore).then_some(|| Some(self.details.clone())),
        )
        .unwrap();
        view.finish_link(1, cx, result).unwrap()
    }

    fn begin(&self, view: &mut View) -> Box<PreviewLinkDialog> {
        dialog(self.prepare(view, &self.context(), false))
    }

    fn send(&self, view: &mut View, command: Command) -> Result<Reply, EngineError> {
        view.link(
            PreviewLinkRequest {
                doc: 1,
                turn: view.link_turn,
                command,
            },
            &self.context(),
        )
    }

    fn restored(&self) -> View {
        let mut view = self.view();
        let fresh = Engine::new().unwrap().without_file_watches();
        let file = self.root.path().join("voyages.bib");
        let library = file.exists().then_some(crate::settings::LibrarySetting::Bibtex(file));
        let cx = Context {
            engine: &fresh,
            library,
            ..self.context()
        };
        self.prepare(&mut view, &cx, true);
        assert!(view.info.as_ref().unwrap().attachment_current(&fresh).unwrap());
        view
    }
}

fn dialog(reply: Reply) -> Box<PreviewLinkDialog> {
    let Reply::Link { value } = reply else { panic!() };
    value
}

#[test]
fn identifier_precedes_title_and_search_can_choose_another_row() {
    let f = Fixture::new(
        "@book{a,title={Invented Tides},author={Reed, Bo}}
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
    let found = dialog(f.send(&mut view, Command::Search { query: "Grove".into() }).unwrap());
    let stale = PreviewLinkRequest {
        doc: 1,
        turn: second.turn,
        command: Command::Confirm {},
    };
    assert!(matches!(view.link(stale, &f.context()), Err(e) if e.reason == Some(ErrorReason::AdditionChanged)));
    assert!(LocalLibrary::existing(f.root.path()).unwrap().is_none());
    assert_eq!(found.rows[0].title, "Northern Lights");
    let Reply::Linked { title, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert_eq!(title, "Northern Lights");
}

#[test]
fn one_title_match_keeps_place_selection_marks_and_printed_citation() {
    let bib = "@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}";
    let f = Fixture::new(bib);
    let mut cx = f.context();
    let mut view = f.view();
    let before = view.info.clone().unwrap();
    let mut highlight = Act::new(1, Action::Highlight);
    highlight.selection = Some(9);
    view.act(highlight, &mut cx).unwrap();
    let proposal = f.begin(&mut view);
    assert_eq!(proposal.rows.len(), 1);
    assert_eq!(proposal.chosen, Some(0));
    let Reply::Linked {
        reference,
        cite_enabled: true,
        ..
    } = f.send(&mut view, Command::Confirm {}).unwrap()
    else {
        panic!()
    };
    assert_eq!(view.place, Some(PreviewPlace { page: 2, y: 317 }));
    let after = view.info.as_ref().unwrap();
    assert_eq!(before.source.place_key(), after.source.place_key());
    assert_eq!(before.source.identity, after.source.identity);
    assert_eq!(after.source.reference.as_ref(), Some(&reference));
    let mut copy = Act::new(1, Action::CopyWithCitation);
    copy.selection = Some(9);
    let Reply::Effect {
        value: Effect::Copy { text, .. },
    } = view.act(copy, &mut cx).unwrap()
    else {
        panic!()
    };
    assert!(
        text.contains("East wind") && text.contains("xiv") && text.contains("Vale"),
        "{text}"
    );
    for mut current in [view, f.restored()] {
        let Reply::Effect {
            value: Effect::Passages { pages, text },
        } = current.act(Act::new(1, Action::Passages), &mut cx).unwrap()
        else {
            panic!()
        };
        assert_eq!(pages.len(), 1);
        assert!(text.contains("East wind") && text.contains("xiv"));
        assert_eq!(current.info.unwrap().source.reference.as_ref(), Some(&reference));
    }
}

#[test]
fn no_match_and_cancel_leave_the_store_absent() {
    let f = Fixture::new("");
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
    assert!(LocalLibrary::existing(f.root.path()).unwrap().is_none());
}

#[test]
fn create_once_and_link_again_without_copying_the_file() {
    let f = Fixture::new("");
    let mut first = f.view();
    let mut other = f.view();
    for view in [&mut first, &mut other] {
        f.begin(view);
        f.send(view, Command::Create {}).unwrap();
    }
    let Reply::Linked { reference, .. } = f.send(&mut first, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert!(f.send(&mut other, Command::Confirm {}).is_err());
    let mut again = f.view();
    let Reply::Linked { reference: same, .. } = f.prepare(&mut again, &f.context(), false) else {
        panic!()
    };
    assert_eq!(reference, same);
    let local = LocalLibrary::open_in(f.root.path()).unwrap();
    assert_eq!(local.engine().snapshot().unwrap().objects().len(), 1);
    assert!(!local.root.join("pdf").exists());
    assert_eq!(
        local
            .db
            .query_row("SELECT COUNT(*) FROM reader_links", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    for mut view in [first, f.restored()] {
        let Reply::Effect {
            value: Effect::Copy { text, .. },
        } = view.act(Act::new(1, Action::Cite), &mut f.context()).unwrap()
        else {
            panic!()
        };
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
        matches!(f.send(&mut other, Command::Confirm {}), Err(error) if error.reason == Some(ErrorReason::FileChanging))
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
    assert!(!LocalLibrary::has_records(f.root.path()).unwrap());
    assert!(f.restored().info.unwrap().source.reference.is_some());
    fs::set_permissions(path, original).unwrap();
}

#[test]
fn the_same_reader_handle_accepts_link_commands_and_then_cite() {
    use serde_json::json;
    let f = Fixture::new("@book{a,title={Invented Tides},author={Vale, Ada},year={2026}}");
    let mut view = f.view();
    f.begin(&mut view);
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&f.engine);
    let mut shell = Shell::default();
    shell.views.insert(1, (session.view().unwrap(), view));
    let mut call = |method, params| shell.call(method, params, f.context());
    let cite = json!({"action":"cite","doc":1,"page":2});
    let link = json!({"action":"link-reference","doc":1});
    let proposal = dialog(call(ShellMethod::PreviewAct, link).unwrap());
    assert!(proposal.confirm_enabled);
    let proposal = dialog(call(ShellMethod::PreviewAct, cite.clone()).unwrap());
    let confirm = json!({"doc":1,"turn":proposal.turn,"command":{"kind":"confirm"}});
    assert!(matches!(
        call(ShellMethod::PreviewLink, confirm.clone()).unwrap(),
        Reply::Linked { doc: 1, .. }
    ));
    assert!(call(ShellMethod::PreviewLink, confirm).is_err());
    let Reply::Effect {
        value: Effect::Copy { text, .. },
    } = call(ShellMethod::PreviewAct, cite).unwrap()
    else {
        panic!()
    };
    assert!(text.contains("xiv"));
}

#[test]
fn unavailable_source_leaves_local_search_and_creation_available() {
    let f = Fixture::new("@book{stale,title={Invented Tides}}");
    let mut view = f.view();
    view.library_file = Some(f.root.path().join("missing.bib"));
    let proposal = f.begin(&mut view);
    assert!(proposal.notice.is_some() && proposal.rows.is_empty() && proposal.create_enabled);
    f.send(&mut view, Command::Create {}).unwrap();
    let Reply::Linked { title, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert_eq!(title, "Invented Tides");
    let mut view = f.another_file();
    view.library_file = Some(f.root.path().join("missing.bib"));
    let proposal = f.begin(&mut view);
    assert_eq!(proposal.rows[0].title, "Invented Tides");
}

impl Fixture {
    fn create(&self) -> (View, ItemRef) {
        let mut view = self.view();
        self.begin(&mut view);
        self.send(&mut view, Command::Create {}).unwrap();
        let Reply::Linked { reference, .. } = self.send(&mut view, Command::Confirm {}).unwrap() else {
            panic!()
        };
        (view, reference)
    }
}

#[test]
fn sharing_a_linked_file_checks_the_original_bytes_even_after_restore() {
    let f = Fixture::new("");
    let (mut view, _) = f.create();
    let share = |view: &mut View| view.act(Act::new(1, Action::Share), &mut f.context());
    for current in [&mut view, &mut f.restored()] {
        let Reply::Effect {
            value: Effect::File { path, name },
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
    assert!(matches!(share(&mut view), Err(e) if e.reason == Some(ErrorReason::FileChanging)));
}

#[test]
fn citations_and_search_read_the_current_local_record() {
    let f = Fixture::new("");
    let (mut view, item) = f.create();
    let mut restored = f.restored();
    let mut another = f.another_file();
    f.begin(&mut another);
    let mut local = LocalLibrary::open_in(f.root.path()).unwrap();
    let snapshot = local.engine().snapshot().unwrap();
    let row = snapshot.get(&item).unwrap();
    let mut fields = row.object.as_record().unwrap().csl.clone();
    fields.insert("title".into(), "Revised Atlas".into());
    local
        .edit(&item, &row.fingerprints.full, fields, None)
        .unwrap()
        .published
        .unwrap();
    assert!(view.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
    let mut copy = Act::new(1, Action::CopyWithCitation);
    copy.selection = Some(9);
    assert!(restored.act(copy, &mut f.context()).is_err());
    let rows = dialog(
        f.send(
            &mut another,
            Command::Search {
                query: "Revised".into(),
            },
        )
        .unwrap(),
    );
    assert_eq!(rows.rows[0].title, "Revised Atlas");
    let mut fresh = f.restored();
    local
        .decide(
            &local.review().unwrap(),
            &item,
            crate::library::merge::Decision::Trash(true),
        )
        .unwrap();
    assert!(fresh.act(Act::new(1, Action::Cite), &mut f.context()).is_err());
}

#[test]
fn only_the_observed_missing_link_can_be_replaced() {
    use crate::library::merge::Decision;
    let f = Fixture::new("@book{other,title={Invented Tides}}");
    let (_, old) = f.create();
    let mut local = LocalLibrary::open_in(f.root.path()).unwrap();
    local
        .decide(&local.review().unwrap(), &old, Decision::Trash(true))
        .unwrap();
    let mut view = f.restored();
    assert!(view.info.as_ref().unwrap().source.reference.is_none());
    let mut other = f.view();
    f.begin(&mut view);
    f.begin(&mut other);
    f.send(&mut other, Command::Create {}).unwrap();
    local
        .decide(&local.review().unwrap(), &old, Decision::Trash(false))
        .unwrap();
    assert!(f.send(&mut view, Command::Confirm {}).is_err());
    local
        .decide(&local.review().unwrap(), &old, Decision::Trash(true))
        .unwrap();
    let Reply::Linked { reference, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert_ne!(reference, old);
    assert!(f.send(&mut other, Command::Confirm {}).is_err());
    assert_eq!(f.restored().info.unwrap().source.reference.as_ref(), Some(&reference));
    fs::write(f.root.path().join("voyages.bib"), "@book{new,title={Something Else}}").unwrap();
    f.engine
        .open_file_id(&f.root.path().join("voyages.bib"), &Cancellation::default())
        .unwrap();
    let (_, new) = f.create();
    assert_ne!(new, reference);
    assert_eq!(f.restored().info.unwrap().source.reference.as_ref(), Some(&new));
}

#[test]
fn explicit_file_scopes_suggestions_search_and_late_restoration() {
    let f = Fixture::new("@book{default,title={Invented Tides},author={Vale, Ada}}");
    let explicit = f.root.path().join("explicit.bib");
    fs::write(&explicit, "@book{chosen,title={Invented Tides},author={Vale, May}}").unwrap();
    let mut cx = f.context();
    cx.library = Some(LibrarySetting::Bibtex(f.root.path().join("voyages.bib")));
    let mut shell = Shell::default();
    shell.subscribe(Arc::new(|| {}));
    let open = serde_json::json!({"target":{"kind":"file","path":f.file},"library_file":explicit});
    shell.call(ShellMethod::PreviewOpen, open, f.context()).unwrap();
    let (_, view) = shell.views.get_mut(&1).unwrap();
    // Supply the rendered file without depending on PDFium.
    view.info = f.view().info;
    let info = view.info.as_ref().unwrap();
    let loose = info.source.handle_key(&info.revision, view.library_file.as_deref());
    assert_ne!(loose, info.source.handle_key(&info.revision, None));
    let identity = info.source.identity.clone();
    let rows = dialog(f.prepare(view, &cx, false));
    assert_eq!(rows.rows.len(), 1);
    let rows = dialog(f.send(view, Command::Search { query: "Vale".into() }).unwrap());
    assert_eq!(rows.rows.len(), 1);
    assert!(rows.rows[0].byline.contains("May"));
    let Reply::Linked { reference, .. } = f.send(view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    let linked = view.info.as_ref().unwrap();
    assert_eq!(identity, linked.source.identity);
    assert_eq!(
        loose,
        linked.source.handle_key(&linked.revision, view.library_file.as_deref())
    );
    assert_ne!(loose, linked.source.handle_key(&linked.revision, None));
    let fresh = Engine::new().unwrap().without_file_watches();
    cx.engine = &fresh;
    view.info = f.view().info;
    assert!(view.info.as_ref().unwrap().source.reference.is_none());
    assert!(matches!(f.prepare(view, &cx, true), Reply::Linked { .. }));
    let restored = view.info.as_ref().unwrap();
    assert_eq!(
        loose,
        restored
            .source
            .handle_key(&restored.revision, view.library_file.as_deref())
    );
    assert_eq!(restored.source.reference.as_ref(), Some(&reference));
}

#[test]
fn only_the_original_library_can_report_a_missing_reference() {
    let f = Fixture::new("@book{a,title={Invented Tides}}");
    let original = f.root.path().join("voyages.bib");
    let other = f.root.path().join("other.bib");
    fs::write(&other, "@book{b,title={Invented Tides}}").unwrap();
    let mut view = f.view();
    view.library_file = Some(original.clone());
    f.begin(&mut view);
    let Reply::Linked { reference, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    let fresh = Engine::new().unwrap().without_file_watches();
    for file in [None, Some(other), Some(f.root.path().join("missing.bib"))] {
        let mut view = f.view();
        view.library_file = file;
        let cx = Context {
            engine: &fresh,
            ..f.context()
        };
        assert!(matches!(f.prepare(&mut view, &cx, true), Reply::Empty {}));
        let proposal = dialog(f.prepare(&mut view, &cx, false));
        assert_eq!(proposal.notice, Some(word("preview-link-unchecked", &[])));
        assert!(!proposal.create_enabled && !proposal.confirm_enabled && proposal.rows.is_empty());
        let found = dialog(f.send(&mut view, Command::Search { query: "Tides".into() }).unwrap());
        assert!(found.rows.is_empty());
        assert!(f.send(&mut view, Command::Create {}).is_err());
        assert!(f.send(&mut view, Command::Confirm {}).is_err());
        assert_eq!(f.restored().info.unwrap().source.reference.as_ref(), Some(&reference));
    }
    fs::write(original, "@book{b,title={Invented Tides}}").unwrap();
    f.engine
        .open_file_id(&f.root.path().join("voyages.bib"), &Cancellation::default())
        .unwrap();
    let (_, new) = f.create();
    assert_ne!(new, reference);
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
        f.engine.open_file_id(&path, &Cancellation::default()).unwrap();
        assert!(view.authorize(&f.engine).is_ok());
        assert!(view.act(Act::new(1, Action::Passages), &mut f.context()).is_ok());
        assert_eq!(
            view.act(Act::new(1, Action::Cite), &mut f.context()).is_ok(),
            title == "Invented Tides"
        );
    }
}

#[test]
fn citations_finish_in_either_restore_order() {
    let f = Fixture::new("");
    f.create();
    for restore_first in [false, true] {
        for action in [Action::Cite, Action::CiteSelection, Action::CopyWithCitation] {
            let mut view = f.view();
            if restore_first {
                view.labels = Some(vec![Some("xiii".into()), Some("xiv".into())]);
            } else {
                // The first citation must also finish the normal page-label lookup.
                view.labels = None;
                view.confirmed = BTreeMap::from([(1, "xiii".into()), (2, "xiv".into())]);
            }
            let pool = PreviewPool::new(PathBuf::new()).unwrap();
            let mut session = pool.session(&f.engine);
            let handle = session.view().unwrap();
            session.install_test_document(handle, 1, view.info.clone().unwrap(), fs::read(&f.file).unwrap());
            let mut shell = Shell::default();
            shell.subscribe(Arc::new(|| {}));
            shell.session = Some(session);
            shell.views.insert(1, (handle, view));
            let mut start = |act| {
                let Reply::Started { job } = shell
                    .call(ShellMethod::PreviewAct, serde_json::to_value(act).unwrap(), f.context())
                    .unwrap()
                else {
                    panic!()
                };
                job
            };
            let restore = start(Act::new(1, Action::RestoreLink));
            let mut act = Act::new(1, action);
            act.page = Some(1);
            if matches!(action, Action::Cite) {
                act.from_page = Some(2);
            } else {
                act.selection = Some(9);
            }
            let cite = start(act);
            if restore_first {
                assert!(matches!(
                    shell.finish(restore, &mut f.context()).unwrap(),
                    Reply::Linked { .. }
                ));
            }
            let Reply::Effect {
                value: Effect::Copy { text, .. },
            } = shell.finish(cite, &mut f.context()).unwrap()
            else {
                panic!()
            };
            assert!(text.contains("xiv") && text.contains("Vale"), "{text}");
            assert_eq!(text.contains("xiii"), matches!(action, Action::Cite), "{text}");
            assert_eq!(text.contains("East wind"), matches!(action, Action::CopyWithCitation));
            if !restore_first {
                assert!(matches!(
                    shell.finish(restore, &mut f.context()).unwrap(),
                    Reply::Linked { .. }
                ));
            }
        }
    }
}

#[test]
fn unchanged_searches_reuse_the_prepared_index() {
    let f = Fixture::new("");
    f.create();
    let mut view = f.another_file();
    f.begin(&mut view);
    let snapshot = |view: &View| {
        view.dialog
            .as_ref()
            .unwrap()
            .local
            .as_ref()
            .unwrap()
            .snapshot()
            .unwrap()
    };
    let initial = snapshot(&view);
    for query in ["T", "Ti", "Tides", ""] {
        f.send(&mut view, Command::Search { query: query.into() }).unwrap();
        assert!(Arc::ptr_eq(&initial, &snapshot(&view)));
    }
}

#[test]
fn committed_rows_replace_picker_copies_before_ranking() {
    let f = Fixture::new("");
    let (_, item) = f.create();
    let mut local = LocalLibrary::open_in(f.root.path()).unwrap();
    let snapshot = local.engine().snapshot().unwrap();
    f.engine
        .publish_committed(&item.library, &snapshot, None, None)
        .unwrap();
    let mut view = f.another_file();
    let proposal = f.begin(&mut view);
    assert_eq!(proposal.rows.len(), 1);
    assert_eq!(proposal.rows[0].source, word("preview-link-local", &[]));
    let row = snapshot.get(&item).unwrap();
    let mut fields = row.object.as_record().unwrap().csl.clone();
    fields.insert("title".into(), "Revised Tides".into());
    local
        .edit(&item, &row.fingerprints.full, fields, None)
        .unwrap()
        .published
        .unwrap();
    let found = dialog(f.send(&mut view, Command::Search { query: "Tides".into() }).unwrap());
    assert_eq!(found.rows.len(), 1);
    assert_eq!(found.rows[0].title, "Revised Tides");
}
