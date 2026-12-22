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
    let library = store::load(&w.path).unwrap();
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
        store::load(&w.path)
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
        store::load(&w.path)
            .unwrap()
            .items
            .values()
            .all(|i| i.collection.is_empty())
    );
    w.batch();
    w.run(Apply);
    edit_other("Another sky");
    w.run(Undo);
    let library = store::load(&w.path).unwrap();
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
