use super::*;
use LibraryCommand::*;
use ibis_core::contract::Language;

struct Window {
    path: std::path::PathBuf,
    browser: Browser,
    page: HomeLibraryPage,
}

impl Window {
    fn open(dir: &Path) -> Self {
        let mut browser = Browser::default();
        let path = dir.join("settings.json");
        let page = browser
            .turn(
                &path,
                HomeLibraryRequest {
                    language: Language::English,
                    command: None,
                    revision: 0,
                    selected: vec![],
                    values: vec![],
                },
            )
            .unwrap();
        Self { path, browser, page }
    }
    fn run(&mut self, command: LibraryCommand) {
        self.page = self
            .browser
            .turn(
                &self.path,
                HomeLibraryRequest {
                    language: Language::English,
                    command: Some(command),
                    revision: self.page.revision,
                    values: self.page.fields.iter().map(|f| f.value.clone()).collect(),
                    selected: self
                        .page
                        .rows
                        .iter()
                        .filter(|r| r.selected)
                        .map(|r| r.id.clone())
                        .collect(),
                },
            )
            .unwrap();
    }
    fn set(&mut self, index: usize, value: &str) {
        self.page.fields[index].value = value.into();
    }
    fn add(&mut self, title: &str) {
        self.run(New);
        self.set(0, title);
        self.set(1, "Vale");
        self.set(2, "2026");
        self.run(Save);
    }
    fn batch(&mut self) {
        for r in &mut self.page.rows {
            r.selected = true;
        }
        self.run(Batch);
        self.set(1, "North");
        self.run(Preview);
        assert!(self.page.message.as_ref().unwrap().contains("North"));
    }
}

#[test]
fn a_reference_survives_reopen_rename_trash_and_restore() {
    let dir = crate::test_support::scratch().unwrap();
    let mut w = Window::open(dir.path());
    w.add("Lanterns");
    let id = w.page.rows[0].id.clone();
    w.run(CopyCitation);
    assert!(w.page.copy.as_ref().unwrap().contains("Vale"));
    w.run(Edit);
    w.set(3, "newkey");
    w.set(4, "A collection");
    w.run(Save);
    w.run(Trash);
    assert!(w.page.rows.is_empty());
    let mut w = Window::open(dir.path());
    w.set(2, "Trash");
    w.run(Search);
    assert_eq!(w.page.rows[0].id, id);
    w.page.rows[0].selected = true;
    w.run(Restore);
    let library = read(&LocalLibrary::connect(dir.path()).unwrap()).unwrap();
    let item = &library.items[&id];
    assert!(!item.trash);
    assert_eq!(item.collection, "A collection");
    assert!(item.record.answers_to("newkey"));
    assert_eq!(item.record.aliases.len(), 1);
}

#[test]
fn preview_and_undo_are_atomic_when_another_window_edits_a_row() {
    let dir = crate::test_support::scratch().unwrap();
    let mut w = Window::open(dir.path());
    w.add("North sky");
    w.add("South sky");
    w.batch();
    let edit_other = |title: &str| {
        let mut peer = Window::open(dir.path());
        peer.page.rows[1].selected = true;
        peer.run(Edit);
        peer.set(0, title);
        peer.run(Save);
    };
    edit_other("New sky");
    w.run(Apply);
    assert!(
        read(&LocalLibrary::connect(dir.path()).unwrap())
            .unwrap()
            .items
            .values()
            .all(|i| i.collection.is_empty())
    );
    let mut w = Window::open(dir.path());
    w.batch();
    w.run(Apply);
    w.run(Undo);
    assert!(
        read(&LocalLibrary::connect(dir.path()).unwrap())
            .unwrap()
            .items
            .values()
            .all(|i| i.collection.is_empty())
    );
    w.batch();
    w.run(Apply);
    edit_other("Another sky");
    w.run(Undo);
    let library = read(&LocalLibrary::connect(dir.path()).unwrap()).unwrap();
    assert!(library.items.values().all(|i| i.collection == "North"));
    assert!(
        library
            .items
            .values()
            .any(|i| text(&i.record, "title") == "Another sky")
    );
}

#[test]
fn saved_source_search_rechecks_new_imports_and_reports_disconnection() {
    let dir = crate::test_support::scratch().unwrap();
    let file = dir.path().canonicalize().unwrap().join("invented.bib");
    let settings = dir.path().join("settings.json");
    let mut saved = crate::settings::Settings::default();
    saved.portable.library = Some(LibrarySetting::Bibtex(file.clone()));
    std::fs::write(&settings, serde_json::to_vec(&saved).unwrap()).unwrap();
    let first = "@book{b,title={Boreal lanterns}}";
    std::fs::write(&file, first).unwrap();
    let mut w = Window::open(dir.path());
    w.run(Import);
    w.set(0, "lanterns");
    w.set(3, "Title");
    w.set(4, "Connected file");
    w.run(SaveSearch);
    w.set(0, "Lights");
    w.run(Save);
    assert_eq!(w.page.rows.len(), 1);
    std::fs::write(
        &file,
        format!("{first}\n@book{{a,title={{Amber lanterns}}}}\n@book{{c,title={{Clouds}}}}"),
    )
    .unwrap();
    let mut w = Window::open(dir.path());
    w.run(Import);
    w.run(OpenSearch);
    assert_eq!(
        w.page.rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
        ["Amber lanterns", "Boreal lanterns"]
    );
    std::fs::remove_file(file).unwrap();
    let mut w = Window::open(dir.path());
    assert_eq!(w.page.rows.len(), 3);
    w.run(OpenSearch);
    assert!(w.page.rows.is_empty());
    assert!(w.page.message.unwrap().contains("unavailable"));
}

#[test]
fn the_editor_and_picker_share_one_library_and_one_merge_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::open(dir.path());
    let settings = crate::settings::Settings::default();
    assert!(crate::settings::first_run(&window.path, &settings));
    window.add("Invented currents");
    assert!(!crate::settings::first_run(&window.path, &settings));
    window.add("Invented estuaries");
    let mut local = LocalLibrary::open_in(dir.path()).unwrap();
    let before = read(&local).unwrap();
    assert_eq!(before.items.len(), 2);
    let ids: Vec<_> = window
        .page
        .rows
        .iter_mut()
        .map(|row| {
            row.selected = true;
            before.items[&row.id].record.id.clone()
        })
        .collect();
    window.run(Merge);
    window.run(Preview);
    window.run(Apply);
    local.refresh().unwrap();
    let snapshot = local.engine().snapshot().unwrap();
    assert_eq!(snapshot.objects().len(), 1);
    assert_eq!(local.review().unwrap().resolve(&ids[1]), Some(&ids[0]));
    for item in before.items.values() {
        assert_eq!(snapshot.unique_key_owner(&key(&item.record)), Some(&ids[0]));
    }
    let page = super::super::browse(
        HomeBrowseRequest {
            language: Language::English,
            query: HomeLibraryQuery::default(),
        },
        &window.path,
    )
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].item, ids[0]);
    let file = dir.path().join("invented.bib");
    let mut chosen = settings;
    chosen.portable.library = Some(LibrarySetting::Bibtex(file));
    assert!(!crate::settings::first_run(&window.path, &chosen));
}

#[test]
fn batch_undo_preserves_other_collection_memberships() {
    let dir = tempfile::tempdir().unwrap();
    let mut window = Window::open(dir.path());
    window.add("Amber hills");
    let local = LocalLibrary::open_in(dir.path()).unwrap();
    let id = read(&local).unwrap().items.into_values().next().unwrap().record.id;
    for name in ["East", "West"] {
        merge::save(
            &local.db,
            &LibraryObject::Collection(Collection {
                id: ItemRef {
                    library: local.id.clone(),
                    key: random_id().unwrap(),
                },
                name: name.into(),
                parent: None,
                items: vec![id.clone()],
            }),
        )
        .unwrap();
    }
    let before = read(&local).unwrap().items[&id.key].memberships.clone();
    assert_eq!(before.len(), 2);
    let mut window = Window::open(dir.path());
    window.batch();
    window.run(Apply);
    let after = read(&local).unwrap().items[&id.key].memberships.clone();
    assert!(after.iter().any(|(_, name)| name == "North"));
    assert!(after.contains(&before[1]));
    window.run(Undo);
    assert_eq!(read(&local).unwrap().items[&id.key].memberships, before);
}
