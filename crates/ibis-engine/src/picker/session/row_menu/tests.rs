#![allow(clippy::unwrap_used)]

use super::*;

// Candidate index for measuring shared membership across renders. Keep the
// snapshot and its derived data together so the index cannot outlive its input.
struct IndexedPdfs {
    snapshot: Arc<Snapshot>,
    parents: HashSet<ItemRef>,
}

impl IndexedPdfs {
    fn new(snapshot: Arc<Snapshot>) -> Self {
        let parents = snapshot
            .objects()
            .iter()
            .filter_map(|object| pdf_parent(&object.object).cloned())
            .collect();
        Self { snapshot, parents }
    }

    fn menus(&self, session: &PickerSession, engine: &Engine, sections: &[PickerSection]) -> Vec<PickerRowMenu> {
        session.row_menus_with_files(engine, &self.snapshot, sections, &[], &[], |item| RowFiles {
            pdf: self.parents.contains(item),
            choose: false,
        })
    }
}

fn item(key: String) -> ItemRef {
    ItemRef {
        library: LibraryId::digest(b"invented row menu library"),
        key,
    }
}

fn record(number: usize) -> LibraryObject {
    LibraryObject::Record(Record {
        id: item(format!("work-{number:05}")),
        csl: [("title".into(), serde_json::json!(format!("Invented work {number}")))]
            .into_iter()
            .collect(),
        added_at: None,
        citation_keys: vec![],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
    })
}

fn pdf(number: usize, availability: Availability) -> LibraryObject {
    LibraryObject::Attachment(Attachment {
        id: item(format!("pdf-{number:05}")),
        parent: Some(item(format!("work-{number:05}"))),
        title: "Invented PDF".into(),
        media_type: "application/pdf".into(),
        availability,
        content_hash: None,
    })
}

fn section(snapshot: &Snapshot, count: usize) -> PickerSection {
    let rows = snapshot
        .objects()
        .iter()
        .filter_map(|object| crate::picker::row(object, Language::English, Default::default()))
        .take(count)
        .collect();
    PickerSection {
        word: None,
        more: None,
        kind: PickerSectionKind::Best,
        title: None,
        heading: false,
        rows,
    }
}

fn assert_same_menus(left: &[PickerRowMenu], right: &[PickerRowMenu]) {
    assert_eq!(left.len(), right.len());
    for (left, right) in left.iter().zip(right) {
        assert_eq!(left.items, right.items);
        assert!(left.groups == right.groups && left.actions == right.actions);
    }
}

fn pdf_rows(menus: &[PickerRowMenu]) -> Vec<ItemRef> {
    menus
        .iter()
        .filter(|menu| {
            menu.groups
                .iter()
                .flat_map(|group| &group.commands)
                .any(|command| command.id == PickerRowAction::OpenPdf)
        })
        .flat_map(|menu| menu.items.iter().cloned())
        .collect()
}

#[test]
fn bibdesk_links_percent_encode_the_key() {
    assert_eq!(bibdesk_link("vale:2024/b"), "x-bdsk://vale%3A2024%2Fb");
}

#[test]
fn pdf_row_menus_follow_snapshot_refresh() {
    let snapshot = Arc::new(Snapshot::new(vec![record(0), record(1), pdf(0, Availability::OnDisk)]).unwrap());
    let engine = Engine::from_snapshot(snapshot);
    let first = IndexedPdfs::new(engine.snapshot().unwrap());
    let sections = [section(&first.snapshot, 2)];
    let session = PickerSession::default();
    let original = session.row_menus(&engine, &sections, &[], &[]);
    assert_eq!(pdf_rows(&original), [item("work-00000".into())]);
    assert_same_menus(&original, &first.menus(&session, &engine, &sections));

    let fresh = Snapshot::new(vec![
        record(0),
        record(1),
        pdf(0, Availability::Online),
        pdf(1, Availability::CloudPlaceholder),
    ])
    .unwrap();
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            item("work-00000".into()).library,
            LibraryKind::Snapshot,
            crate::SourceCapability::SNAPSHOT,
            fresh,
        ))
        .unwrap();
    let refreshed = IndexedPdfs::new(engine.snapshot().unwrap());
    let updated = session.row_menus(&engine, &sections, &[], &[]);
    assert_eq!(pdf_rows(&updated), [item("work-00001".into())]);
    assert_same_menus(&updated, &refreshed.menus(&session, &engine, &sections));
    assert_same_menus(&original, &first.menus(&session, &engine, &sections));
}

#[test]
fn attachment_menu_opens_and_saves_the_selected_file_and_refuses_stale_choices() {
    use crate::picker::tests::{act, session};
    use serde_json::json;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = ibis_sources::plain_path(&dir.path().canonicalize().unwrap());
    for folder in ["draft", "final"] {
        fs::create_dir(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("table.csv"), folder).unwrap();
    }
    fs::write(root.join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    let library = root.join("invented.bib");
    fs::write(
        &library,
        "@book{atlas,title={Invented Atlas},file={atlas.pdf;Draft:draft/table.csv:text/csv;\
        Final:final/table.csv:text/csv;absent.md;https://example.invalid/online.pdf}}",
    )
    .unwrap();
    let engine = Engine::new().unwrap().with_online_settings(root.join("settings.json"));
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "apa");
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"atlas"}));
    let item = shown.highlight.unwrap();
    let commands = &shown.screen.row_menus[0].groups;
    for action in [PickerRowAction::OpenPdf, PickerRowAction::Attachments] {
        assert!(commands.iter().flat_map(|g| &g.commands).any(|c| c.id == action));
    }
    let menu = act(
        &mut picker,
        &engine,
        json!({"intent":"row-action","item":item,"action":"attachments"}),
    );
    let Some(PickerEffect::Attachments { files, .. }) = menu.effect else {
        panic!("file choices")
    };
    assert_eq!(files.len(), 3);
    let mut tables = files.iter().filter(|file| file.label.ends_with("table.csv"));
    let draft = tables.next().unwrap();
    let selected = tables.next().unwrap();
    assert_ne!(draft.id, selected.id);
    assert!(draft.label.contains("Draft") && selected.label.contains("Final"));
    assert!(selected.name.ends_with(".csv") && selected.can_open);
    assert!(
        engine
            .attachment_file(&selected.id, 1024, &Cancellation::default())
            .is_err()
    );
    let open = PickerIntent::OpenAttachment {
        item: item.clone(),
        attachment: selected.id.clone(),
    };
    assert!(matches!(picker.act(&engine, open.clone()).unwrap().effect,
        Some(PickerEffect::Open { uri, page: None }) if uri.ends_with("/final/table.csv")));
    let copy = root.join("copy.csv");
    let save = |replace| PickerIntent::SaveAttachment {
        item: item.clone(),
        attachment: selected.id.clone(),
        destination: copy.to_str().unwrap().to_owned(),
        replace,
    };
    picker.act(&engine, save(false)).unwrap();
    assert_eq!(fs::read(&copy).unwrap(), b"final");
    fs::write(&copy, "unrelated").unwrap();
    assert!(picker.act(&engine, save(false)).is_err());
    fs::write(root.join("final/table.csv"), "new edition").unwrap();
    assert!(picker.act(&engine, open).is_err());
    assert!(picker.act(&engine, save(true)).is_err());
    assert_eq!(fs::read(&copy).unwrap(), b"unrelated");
}

#[test]
fn an_attachment_without_a_pdf_can_be_saved_but_executables_cannot_be_launched() {
    use crate::picker::tests::{act, session};
    use serde_json::json;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let root = ibis_sources::plain_path(&dir.path().canonicalize().unwrap());
    fs::write(root.join("notes.exe"), "invented bytes").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        fs::write(root.join("script.txt"), "invented").unwrap();
        fs::set_permissions(root.join("script.txt"), fs::Permissions::from_mode(0o700)).unwrap();
        symlink(root.join("notes.exe"), root.join("alias.txt")).unwrap();
    }
    let library = root.join("invented.bib");
    fs::write(
        &library,
        "@book{atlas,title={Invented Atlas},file={:notes.exe:text/plain;script.txt;alias.txt}}",
    )
    .unwrap();
    let engine = Engine::new().unwrap().with_online_settings(root.join("settings.json"));
    engine.open_file_id(&library, &Cancellation::default()).unwrap();
    let mut picker = session(&engine, "apa");
    let shown = act(&mut picker, &engine, json!({"intent":"type","query":"atlas"}));
    let item = shown.highlight.unwrap();
    assert!(pdf_rows(&shown.screen.row_menus).is_empty());
    let menu = act(
        &mut picker,
        &engine,
        json!({"intent":"row-action","item":item,"action":"attachments"}),
    );
    let Some(PickerEffect::Attachments { files, .. }) = menu.effect else {
        panic!("file choices")
    };
    assert_eq!(files.len(), if cfg!(unix) { 2 } else { 1 });
    for file in &files {
        assert!(!file.can_open);
        assert!(
            picker
                .act(
                    &engine,
                    PickerIntent::OpenAttachment {
                        item: item.clone(),
                        attachment: file.id.clone()
                    }
                )
                .is_err()
        );
    }
    let copy = root.join("copy.bin");
    let file = files.iter().find(|file| file.label.ends_with("notes.exe")).unwrap();
    let saved = act(
        &mut picker,
        &engine,
        json!({"intent":"save-attachment","item":item,"attachment":file.id,"destination":copy,"replace":false}),
    );
    assert!(saved.effect.is_none());
    assert_eq!(fs::read(&copy).unwrap(), b"invented bytes");
}

fn zipped(entries: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in entries {
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        archive.start_file(*name, options).unwrap();
        archive.write_all(text.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

struct ReadingShelf {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    engine: Engine,
    picker: PickerSession,
    item: ItemRef,
    files: Vec<ibis_core::contract::picker::PickerAttachment>,
}

impl ReadingShelf {
    /// A picker on one invented reference whose `file` field is `field`.
    fn new(field: &str, write: impl FnOnce(&std::path::Path)) -> Self {
        use crate::picker::tests::{act, session};
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let root = ibis_sources::plain_path(&dir.path().canonicalize().unwrap()).join("library");
        std::fs::create_dir(&root).unwrap();
        write(&root);
        let library = root.join("invented.bib");
        std::fs::write(
            &library,
            format!("@book{{atlas,title={{Invented Atlas}},file={{{field}}}}}"),
        )
        .unwrap();
        let engine = Engine::new().unwrap().with_documents_in_process();
        engine.open_file_id(&library, &Cancellation::default()).unwrap();
        let mut picker = session(&engine, "apa");
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":"atlas"}));
        let item = shown.highlight.unwrap();
        let menu = act(
            &mut picker,
            &engine,
            json!({"intent":"row-action","item":item,"action":"attachments"}),
        );
        let Some(PickerEffect::Attachments { files, .. }) = menu.effect else {
            panic!("file choices")
        };
        Self {
            _dir: dir,
            root,
            engine,
            picker,
            item,
            files,
        }
    }

    fn file(&self, name: &str) -> &ibis_core::contract::picker::PickerAttachment {
        self.files.iter().find(|file| file.label.ends_with(name)).unwrap()
    }

    fn read(&mut self, name: &str, part: Option<u32>) -> ibis_core::contract::picker::PickerReading {
        let intent = PickerIntent::ReadAttachment {
            item: self.item.clone(),
            attachment: self.file(name).id.clone(),
            part,
        };
        match self.picker.act(&self.engine, intent).unwrap().effect {
            Some(PickerEffect::Reading { value }) => value,
            _ => panic!("reading"),
        }
    }
}

#[test]
fn reading_view_shows_web_epub_and_office_words_as_inert_text() {
    let mut shelf = ReadingShelf::new("page.html;book.epub;brief.docx;table.csv;atlas.pdf", |root| {
        std::fs::write(
            root.join("page.html"),
            "<html><head><script>hidden()</script></head><body><h1>Tides</h1>\
             <p>Lanterns &amp; gulls &lt;b&gt;.</p><img src='https://example.invalid/x.png'></body></html>",
        )
        .unwrap();
        let book = zipped(&[
            ("mimetype", "application/epub+zip"),
            (
                "one.xhtml",
                "<html><body><p>Invented first chapter.</p><p>Its end.</p></body></html>",
            ),
        ]);
        std::fs::write(root.join("book.epub"), book).unwrap();
        let word = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
        let package = "http://schemas.openxmlformats.org/package/2006";
        let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
        let brief = zipped(&[
            (
                "[Content_Types].xml",
                format!(
                    "<Types xmlns=\"{package}/content-types\"><Default Extension=\"rels\" \
                     ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                     <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-\
                     officedocument.wordprocessingml.document.main+xml\"/></Types>"
                )
                .as_str(),
            ),
            (
                "_rels/.rels",
                format!(
                    "<Relationships xmlns=\"{package}/relationships\"><Relationship Id=\"rId1\" \
                     Type=\"{office}\" Target=\"word/document.xml\"/></Relationships>"
                )
                .as_str(),
            ),
            (
                "word/document.xml",
                format!(
                    "<w:document xmlns:w=\"{word}\"><w:body><w:p><w:r><w:t>Invented brief.</w:t></w:r></w:p>\
                     <w:p><w:r><w:t>Second paragraph.</w:t></w:r></w:p></w:body></w:document>"
                )
                .as_str(),
            ),
        ]);
        std::fs::write(root.join("brief.docx"), brief).unwrap();
        std::fs::write(root.join("table.csv"), "a,b").unwrap();
        std::fs::write(root.join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    });
    for (name, text) in [
        ("page.html", "Tides\n\nLanterns & gulls <b>."),
        ("book.epub", "Invented first chapter.\n\nIts end."),
        ("brief.docx", "Invented brief.\n\nSecond paragraph."),
    ] {
        assert!(shelf.file(name).can_read, "{name}");
        let shown = shelf.read(name, None);
        assert_eq!(shown.text, text, "{name}");
        assert_eq!(shown.open.as_deref(), Some("Open Original"));
        assert!(shown.position.is_none() && shown.previous.is_none() && shown.next.is_none() && !shown.turned);
    }
    // PDFs stay with the Reader, and a table has no words to show.
    for name in ["table.csv", "atlas.pdf"] {
        assert!(!shelf.file(name).can_read, "{name}");
        let refused = shelf.read(name, None);
        assert!(refused.text.is_empty() && refused.open.is_some(), "{name}");
    }
}

#[test]
fn reading_view_turns_long_text_and_refuses_a_replaced_file() {
    let long = format!("Start.\n\n{}\n\nFinish.", "invented words ".repeat(3_000));
    let mut shelf = ReadingShelf::new("notes.txt", |root| {
        std::fs::write(root.join("notes.txt"), &long).unwrap()
    });
    let first = shelf.read("notes.txt", None);
    assert_eq!(first.text, "Start.");
    assert!(first.position.is_some() && first.previous.is_none());
    let mut words = first.text.clone();
    let mut next = first.next;
    while let Some(turn) = next {
        let shown = shelf.read("notes.txt", Some(turn.part));
        assert!(shown.turned && shown.text.len() <= crate::service::MAX_READ_BYTES);
        assert_eq!(shown.previous.unwrap().part, turn.part - 1);
        words.push(' ');
        words.push_str(&shown.text);
        next = shown.next;
    }
    assert!(words.split_whitespace().eq(long.split_whitespace()));

    std::fs::write(shelf.root.join("notes.txt"), "Another edition.").unwrap();
    let stale = shelf.read("notes.txt", None);
    assert!(stale.text.is_empty() && stale.open.is_none() && stale.file.is_none());
}

#[test]
fn reading_view_never_mixes_editions_when_an_edit_keeps_size_and_time() {
    let edition = |word: &str| format!("{word}.\n\n{}\n\n{word}.", format!("{word} ").repeat(10_000));
    let mut shelf = ReadingShelf::new("notes.txt", |root| {
        std::fs::write(root.join("notes.txt"), edition("gulls")).unwrap()
    });
    let path = shelf.root.join("notes.txt");
    let id = shelf.file("notes.txt").id.clone();
    let turn = shelf.read("notes.txt", None).next.unwrap().part;

    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    std::io::Write::write_all(&mut file, edition("terns").as_bytes()).unwrap();
    file.set_modified(modified).unwrap();
    drop(file);
    // The listing cannot tell the two editions apart.
    let listed = shelf
        .engine
        .picker_attachments(&shelf.item, &Cancellation::default())
        .unwrap();
    assert_eq!(listed[0].id, id);

    let shown = shelf.read("notes.txt", Some(turn)).text;
    assert!(shown.contains("gulls") && !shown.contains("terns"));
    assert_eq!(shelf.read("notes.txt", Some(1)).text, "gulls.");
    // Opening it again reads the file again, and every part is then the new edition.
    assert_eq!(shelf.read("notes.txt", None).text, "terns.");
    let shown = shelf.read("notes.txt", Some(turn)).text;
    assert!(shown.contains("terns") && !shown.contains("gulls"));
}

#[test]
fn reading_view_forgets_its_words_when_it_closes() {
    let long = format!("Start.\n\n{}", "invented words ".repeat(3_000));
    let mut shelf = ReadingShelf::new("notes.txt;short.txt", |root| {
        std::fs::write(root.join("notes.txt"), &long).unwrap();
        std::fs::write(root.join("short.txt"), "Brief.").unwrap();
    });
    let typed = PickerIntent::Type { query: "atlas".into() };
    for close in [PickerIntent::CloseReading {}, typed, PickerIntent::Dismiss] {
        assert!(shelf.read("notes.txt", None).next.is_some());
        assert!(shelf.picker.reading.is_some());
        shelf.picker.act(&shelf.engine, close).unwrap();
        assert!(shelf.picker.reading.is_none());
    }
    // A late turn says so, and does not read the file again.
    shelf.picker.reading = None;
    let shown = shelf.read("notes.txt", Some(2));
    assert!(shown.turned && shown.text.is_empty() && shown.next.is_none() && !shown.note.is_empty());
    // Another file, or a part there is not, ends the reading too.
    for (name, part) in [("short.txt", None), ("short.txt", Some(2)), ("notes.txt", Some(99))] {
        assert!(shelf.read("notes.txt", None).next.is_some());
        shelf.read(name, part);
        assert!(shelf.picker.reading.is_none(), "{name} {part:?}");
    }
}

#[cfg(unix)]
#[test]
fn reading_view_keeps_the_outside_library_setting_while_open_original_still_works() {
    let elsewhere = tempfile::tempdir().unwrap();
    let page = ibis_sources::plain_path(&elsewhere.path().canonicalize().unwrap()).join("page.html");
    std::fs::write(&page, "<p>Private invented words.</p>").unwrap();
    let mut shelf = ReadingShelf::new(page.to_str().unwrap(), |_| {});
    let refused = shelf.read("page.html", None);
    assert!(refused.text.is_empty() && refused.note.contains("outside the library"));
    assert!(refused.open.is_some());
    let open = PickerIntent::OpenAttachment {
        item: shelf.item.clone(),
        attachment: refused.attachment,
    };
    let opened = shelf.picker.act(&shelf.engine, open).unwrap().effect;
    assert!(matches!(opened, Some(PickerEffect::Open { uri, page: None }) if uri.ends_with("/page.html")));

    // Turning the setting off also ends a reading that needed it.
    std::fs::write(
        &page,
        format!("<p>Start.</p><p>{}</p>", "invented words ".repeat(3_000)),
    )
    .unwrap();
    let mut shelf = ReadingShelf::new(page.to_str().unwrap(), |_| {});
    shelf.engine = shelf.engine.with_attachment_text_outside_library(true);
    let next = shelf.read("page.html", None).next.unwrap().part;
    shelf.engine = shelf.engine.with_attachment_text_outside_library(false);
    assert!(shelf.read("page.html", Some(next)).text.is_empty());
    assert!(shelf.picker.reading.is_none());
}
