use super::*;
use crate::library::store::LocalLibrary;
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
        let (source, revision, _) = self
            .engine
            .preview_snapshot(PreviewTarget::File(self.file.clone()), &Cancellation::default())
            .unwrap();
        View {
            info: Some(Arc::new(PreviewDocument {
                local: None,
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

    fn begin(&self, view: &mut View) -> Box<PreviewLinkDialog> {
        let local = links::local_library(&self.settings).unwrap();
        dialog(
            view.begin_link(1, &self.context(), Some(&self.details), local, false)
                .unwrap(),
        )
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
        links::restore(
            Arc::make_mut(view.info.as_mut().unwrap()),
            &self.settings,
            &fresh,
            library.as_ref(),
            None,
            &Cancellation::default(),
        )
        .unwrap();
        assert!(view.info.as_ref().unwrap().reference_current(&fresh).unwrap());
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
    assert!(
        view.link(
            PreviewLinkRequest {
                doc: 1,
                turn: proposal.turn,
                command: Command::Confirm {}
            },
            &f.context()
        )
        .is_err()
    );
    let found = dialog(f.send(&mut view, Command::Search { query: "Grove".into() }).unwrap());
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
    assert_eq!(f.begin(&mut again).rows.len(), 1);
    let Reply::Linked { reference: same, .. } = f.send(&mut again, Command::Confirm {}).unwrap() else {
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
    let proposal = dialog(view.begin_link(1, &f.context(), None, None, true).unwrap());
    assert!(proposal.notice.is_some() && proposal.rows.is_empty() && proposal.create_enabled);
    f.send(&mut view, Command::Create {}).unwrap();
    let Reply::Linked { title, .. } = f.send(&mut view, Command::Confirm {}).unwrap() else {
        panic!()
    };
    assert_eq!(title, "loose");
    let mut view = f.view();
    let local = links::local_library(&f.settings).unwrap();
    let proposal = dialog(view.begin_link(1, &f.context(), None, local, true).unwrap());
    assert_eq!(proposal.rows[0].title, "loose");
}
