//! A pack of references (#1953): what the receiver gets, and what never
//! leaves. Every library, note and file here is invented.
#![cfg(test)]
use crate::support::zotero as zotero_fixture;
use ibis_core::contract::{ErrorCode, ErrorReason};
use ibis_engine::{Cancellation, Engine, Method, ShareResult};
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;

const LIBRARY: &str = r"@article{aster2026lanterns,
  author = {Aster, Mira and Vale, Tomas},
  title = {Brass lanterns at dusk},
  journal = {Journal of Invented Light},
  publisher = {/home/invented-account/private-library},
  institution = {\textasciitilde{}another-invented-account/hidden-library},
  volume = {4},
  year = {2026},
  doi = {10.5555/lantern.1},
  url = {http://192.168.1.7/private/aster},
  note = {SECRETNOTETEXT},
  annote = {SECRETANNOTATIONTEXT},
  file = {papers/aster.pdf}
}
@book{aster2026guide,
  author = {Aster, Mira},
  title = {Brass lanterns at dusk},
  publisher = {Invented Press},
  year = {2026},
  file = {papers/ASTER-guide.pdf}
}
@misc{fen2025clouds,
  author = {Fen, Ola},
  title = {Counting clouds},
  year = {2025},
  url = {https://example.org/clouds},
  file = {../outside.pdf}
}
";

const ORIGINAL_PDF: &[u8] = b"%PDF-1.7\n/path/already/in/the/original.pdf\n";

struct Fixture {
    _directory: tempfile::TempDir,
    root: std::path::PathBuf,
    engine: Engine,
}

fn fixture() -> Fixture {
    fixture_with_library(LIBRARY)
}

fn fixture_with_library(library_text: &str) -> Fixture {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().to_path_buf();
    std::fs::create_dir_all(root.join("library/papers")).unwrap();
    std::fs::write(root.join("library/papers/aster.pdf"), ORIGINAL_PDF).unwrap();
    std::fs::write(
        root.join("library/papers/ASTER-guide.pdf"),
        b"%PDF-1.7\ninvented guide, longer\n",
    )
    .unwrap();
    std::fs::write(root.join("outside.pdf"), b"%PDF-1.7\noutside the library\n").unwrap();
    let library = root.join("library/refs.bib");
    std::fs::write(&library, library_text).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    Fixture {
        _directory: directory,
        root,
        engine,
    }
}

fn share(engine: &Engine, params: Value) -> Result<ShareResult, ibis_core::contract::EngineError> {
    let mut params = params;
    if params.get("items").is_none() {
        params["items"] = json!([
            {"by":"key","value":"aster2026lanterns"},
            {"by":"key","value":"aster2026guide"},
            {"by":"key","value":"fen2025clouds"},
            {"by":"key","value":"aster2026lanterns"},
        ]);
    }
    let reply = engine.dispatch(Method::Share, &params, &Cancellation::default())?;
    Ok(serde_json::from_value(reply.data).unwrap())
}

fn paths(result: &ShareResult) -> Vec<(String, u64)> {
    result
        .files
        .iter()
        .map(|file| (file.path.clone(), file.bytes))
        .collect()
}

/// Each file of a written zip, by name, read by the zip crate's own reader.
pub(crate) fn unzip(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (file.name().unwrap().into_owned(), bytes)
        })
        .filter(|(name, _)| !name.ends_with('/'))
        .collect()
}

#[test]
fn the_preview_is_the_pack_and_nothing_private_leaves() {
    let fixture = fixture();
    let preview = share(&fixture.engine, json!({"pdfs": true})).unwrap();
    assert!(!preview.written);
    // The outside file is not packed, so the clouds reference has no PDF.
    assert_eq!(preview.without_pdf, [2]);
    assert!(!preview.complete());
    let destination = fixture.root.join("Reading pack.zip");
    let written = share(&fixture.engine, json!({"pdfs": true, "destination": destination})).unwrap();
    assert!(written.written);
    assert_eq!(paths(&written), paths(&preview));
    assert_eq!(written.total_bytes, preview.total_bytes);
    let files = unzip(&destination);
    assert_eq!(
        files
            .iter()
            .map(|(name, bytes)| (name.clone(), bytes.len() as u64))
            .collect::<Vec<_>>(),
        paths(&written)
    );
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Reading list.html",
            "Reading list.md",
            "Reading list.txt",
            "References.bib",
            "References.ris",
            "References.json",
            "References.csv",
            "Attachments/Aster 2026 - Brass lanterns at dusk.pdf",
            // The same name to a system that ignores case, numbered in order.
            "Attachments/Aster 2026 - Brass lanterns at dusk (2).pdf",
        ]
    );
    assert!(written.not_in_ris.is_empty());
    assert_eq!(files[7].1, ORIGINAL_PDF);
    let private = [
        "SECRETNOTETEXT",
        "SECRETANNOTATIONTEXT",
        "192.168.1.7",
        "papers/",
        "outside.pdf",
        "invented-account",
        "private-library",
        "another-invented-account",
        "hidden-library",
        fixture.root.to_str().unwrap(),
    ];
    for (name, bytes) in &files {
        let text = String::from_utf8_lossy(bytes);
        for secret in private {
            assert!(!text.contains(secret) && !name.contains(secret), "{secret} in {name}");
        }
    }
    let page = String::from_utf8_lossy(&files[0].1);
    assert!(page.starts_with("<!doctype html>"), "{page}");
    assert!(page.contains("<i>Journal of Invented Light</i>"), "{page}");
    assert!(
        page.contains("<a href=\"https://doi.org/10.5555/lantern.1\">"),
        "{page}"
    );
    assert!(page.contains("<a href=\"https://example.org/clouds\">"), "{page}");
    // Each reference once, though it was picked twice.
    assert_eq!(page.matches("<li>").count(), 3, "{page}");
    let markdown = String::from_utf8_lossy(&files[1].1);
    assert!(markdown.starts_with("# Reading list\n\n"), "{markdown}");
    assert_eq!(
        markdown.lines().filter(|line| line.starts_with("- ")).count(),
        3,
        "{markdown}"
    );
    assert!(
        markdown
            .lines()
            .any(|line| line.ends_with("](<https://doi.org/10.5555/lantern.1>)")),
        "{markdown}"
    );
    assert!(
        markdown
            .lines()
            .any(|line| line.ends_with("](<https://example.org/clouds>)")),
        "{markdown}"
    );
    assert!(
        markdown.find("Brass lanterns").unwrap() < markdown.find("Counting clouds").unwrap(),
        "{markdown}"
    );
    let text = String::from_utf8_lossy(&files[2].1);
    let entries: Vec<_> = text.trim_end().split("\n\n").collect();
    assert_eq!(entries.len(), 3, "{text}");
    assert!(
        entries
            .iter()
            .any(|entry| entry.ends_with("https://doi.org/10.5555/lantern.1")),
        "{text}"
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry.ends_with("https://example.org/clouds")),
        "{text}"
    );
    assert_eq!(text.matches("https://doi.org/10.5555/lantern.1").count(), 1, "{text}");
    let bib = String::from_utf8_lossy(&files[3].1);
    assert_eq!(bib.matches('@').count(), 3, "{bib}");
    assert!(bib.contains("@article{aster2026lanterns,"), "{bib}");
    let ris = String::from_utf8_lossy(&files[4].1);
    assert!(ris.contains("TY  - GEN\r\nTI  - Counting clouds\r\n"), "{ris}");
}

#[test]
fn pack_writes_the_other_references_and_reports_the_withheld_title() {
    let mut library = String::new();
    let mut items = Vec::new();
    for i in 0..300 {
        let title = if i == 142 {
            "/home/ada/notes.pdf".to_owned()
        } else {
            format!("Reef {i}")
        };
        library.push_str(&format!(
            "@book{{reef{i},author={{Fen, Ada}},title={{{title}}},year={{2001}}}}\n"
        ));
        items.push(json!({"by":"key","value":format!("reef{i}")}));
    }
    let fixture = fixture_with_library(&library);
    let destination = fixture.root.join("pack");
    let written = share(
        &fixture.engine,
        json!({"items":items,"folder":true,"destination":destination}),
    )
    .unwrap();
    assert!(written.written && !written.complete());
    assert_eq!(written.not_in_csv, [142]);
    let csv = std::fs::read_to_string(destination.join("References.csv")).unwrap();
    assert_eq!(csv.lines().count(), 300);
    assert!(!csv.contains("notes.pdf"));
    let receipt = json!(written);
    assert_eq!(receipt["losses"][0]["field"], "title");
    assert_eq!(receipt["losses"][0]["item"], 142);
}

#[test]
fn pack_keeps_path_shaped_keys_and_filters_home_paths_in_metadata() {
    let fixture = fixture_with_library(
        r"@book{a:/_,
          author = {Aster, Mira},
          title = {Notes at \textasciitilde{}invented-reader/privatetitle},
          year = {2026},
          file = {papers/aster.pdf}
        }",
    );
    let citation = fixture
        .engine
        .cite_keys_checked(
            &serde_json::from_value(json!({
                "keys": [{"key": "a:/_"}],
                "output": {"kind": "preset", "name": "bibtex"},
            }))
            .unwrap(),
            &Cancellation::default(),
        )
        .unwrap()
        .value;
    let copied = citation.copy_content(1).unwrap().text;
    assert!(copied.contains("@book{a:/_,"), "{copied}");
    assert!(copied.contains("/privatetitle"), "{copied}");

    let destination = fixture.root.join("pack");
    let written = share(
        &fixture.engine,
        json!({
            "items": [{"by": "key", "value": "a:/_"}],
            "folder": true,
            "pdfs": true,
            "destination": destination,
        }),
    )
    .unwrap();
    assert_eq!(written.not_in_csv, [0]);
    assert_eq!(json!(written)["losses"][0]["field"], "title");
    let list = std::fs::read_to_string(destination.join("Reading list.html")).unwrap();
    let bib = std::fs::read_to_string(destination.join("References.bib")).unwrap();
    assert!(!list.contains("privatetitle"), "{list}");
    let markdown = std::fs::read_to_string(destination.join("Reading list.md")).unwrap();
    assert!(!markdown.contains("privatetitle"), "{markdown}");
    assert!(!bib.contains("privatetitle"), "{bib}");
    assert!(bib.contains("@book{a:/_,"), "{bib}");
}

#[test]
fn pdfs_stay_out_until_asked_and_a_folder_holds_the_same_files() {
    let fixture = fixture();
    let without = share(&fixture.engine, json!({})).unwrap();
    assert_eq!(
        without.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(),
        [
            "Reading list.html",
            "Reading list.md",
            "Reading list.txt",
            "References.bib",
            "References.ris",
            "References.json",
            "References.csv",
        ]
    );
    // Nothing is missing but the first reference's publisher, a folder of someone's own, and it says so.
    assert_eq!(
        json!(without)["losses"].as_array().map(Vec::len),
        Some(1),
        "{without:?}"
    );
    assert_eq!(json!(without)["losses"][0]["field"], "publisher");
    assert_eq!(json!(without)["losses"][0]["item"], 0);
    assert!(
        without.not_in_csv.is_empty() && without.not_in_ris.is_empty(),
        "{without:?}"
    );
    let destination = fixture.root.join("pack");
    let written = share(
        &fixture.engine,
        json!({"pdfs": true, "folder": true, "destination": destination}),
    )
    .unwrap();
    for file in &written.files {
        let bytes = std::fs::read(destination.join(&file.path)).unwrap();
        assert_eq!(bytes.len() as u64, file.bytes, "{}", file.path);
    }
    assert_eq!(std::fs::read_dir(destination.join("Attachments")).unwrap().count(), 2);
}

#[test]
fn a_live_zotero_pack_includes_the_exact_stored_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let storage = dir.path().join("storage/PDFA0001");
    std::fs::create_dir_all(&storage).unwrap();
    let pdf = storage.join("Invented atlas.pdf");
    std::fs::write(&pdf, ORIGINAL_PDF).unwrap();
    let server = zotero_fixture::Server::new();
    server.attachment.lock().unwrap()["data"]["filename"] = json!("Invented atlas.pdf");
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let item = json!({"by":"key","value":"Synthetic2026"});
    let outline = engine
        .dispatch(Method::Outline, &json!({"item":item}), &cancel)
        .unwrap();
    assert_eq!(outline.data["attachments"][0]["text"], "available");

    let outside = dir.path().join("Invented atlas.pdf");
    std::fs::write(&outside, ORIGINAL_PDF).unwrap();
    *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(outside).unwrap().into());
    let preview = share(&engine, json!({"items":[item],"pdfs":true})).unwrap();
    assert_eq!(preview.without_pdf, [0]);

    *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(&pdf).unwrap().into());
    let destination = dir.path().join("pack.zip");
    let packed = share(&engine, json!({"items":[item],"pdfs":true,"destination":destination})).unwrap();
    assert!(packed.without_pdf.is_empty());
    assert!(
        unzip(&destination)
            .into_iter()
            .any(|(name, bytes)| name.starts_with("Attachments/") && bytes == ORIGINAL_PDF)
    );
}

/// ZotFile and Attanger keep files in Zotero's base folder, linked as
/// `attachments:…`; only the running Zotero says where that folder is.
#[test]
fn a_file_in_zoteros_base_folder_reads_and_packs() {
    let dir = tempfile::tempdir().unwrap();
    let papers = dir.path().join("Invented base/Papers");
    std::fs::create_dir_all(&papers).unwrap();
    let pdf = papers.join("Invented atlas.pdf");
    std::fs::write(&pdf, ORIGINAL_PDF).unwrap();
    let server = zotero_fixture::Server::new();
    {
        let mut attachment = server.attachment.lock().unwrap();
        attachment["data"]["linkMode"] = json!("linked_file");
        attachment["data"]["path"] = json!("attachments:Papers/Invented atlas.pdf");
    }
    let engine = Engine::with_zotero_port(server.port).unwrap();
    let cancel = Cancellation::default();
    engine
        .dispatch(Method::Libraries, &json!({"action":"open-zotero"}), &cancel)
        .unwrap();
    let item = json!({"by":"key","value":"Synthetic2026"});

    // A path that does not end with the link names some other file.
    let other = dir.path().join("Invented atlas.pdf");
    std::fs::write(&other, ORIGINAL_PDF).unwrap();
    *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(other).unwrap().into());
    assert_eq!(
        share(&engine, json!({"items":[item],"pdfs":true})).unwrap().without_pdf,
        [0]
    );

    *server.attachment_file_url.lock().unwrap() = Some(url::Url::from_file_path(&pdf).unwrap().into());
    let outline = engine
        .dispatch(Method::Outline, &json!({"item":item}), &cancel)
        .unwrap();
    assert_eq!(outline.data["attachments"][0]["text"], "available");
    let destination = dir.path().join("pack.zip");
    let packed = share(&engine, json!({"items":[item],"pdfs":true,"destination":destination})).unwrap();
    assert!(packed.without_pdf.is_empty());
    assert!(
        unzip(&destination)
            .into_iter()
            .any(|(name, bytes)| name.starts_with("Attachments/") && bytes == ORIGINAL_PDF)
    );
}

#[test]
fn markdown_keeps_title_punctuation_literal_and_links_to_bare_domains() {
    let fixture = fixture_with_library(
        r"@misc{wild,
          author = {Aster, Mira},
          title = {Lanterns [at dusk] and *switches* at x^2^},
          year = {2026},
          url = {example.org/path?first=1&second=2}
        }",
    );
    let destination = fixture.root.join("pack");
    share(
        &fixture.engine,
        json!({
            "items": [{"by": "key", "value": "wild"}],
            "folder": true,
            "destination": destination,
        }),
    )
    .unwrap();
    let markdown = std::fs::read_to_string(destination.join("Reading list.md")).unwrap();
    assert!(markdown.contains(r"\[at dusk\]"), "{markdown}");
    assert!(markdown.contains(r"\*switches\*"), "{markdown}");
    assert!(markdown.contains(r"x\^2\^"), "{markdown}");
    assert!(
        markdown.contains("](<https://example.org/path?first=1&amp;second=2>)"),
        "{markdown}"
    );
    let html = std::fs::read_to_string(destination.join("Reading list.html")).unwrap();
    assert!(
        html.contains("href=\"https://example.org/path?first=1&amp;second=2\""),
        "{html}"
    );
}

#[test]
fn nothing_already_there_is_replaced() {
    let fixture = fixture();
    let file = fixture.root.join("taken.zip");
    std::fs::write(&file, b"someone else's file").unwrap();
    let folder = fixture.root.join("taken");
    std::fs::create_dir(&folder).unwrap();
    for (destination, folder_mode) in [(&file, false), (&folder, true), (&file, true), (&folder, false)] {
        let refused = share(
            &fixture.engine,
            json!({"destination": destination, "folder": folder_mode}),
        )
        .unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadInput);
        assert_eq!(refused.reason, Some(ErrorReason::DestinationExists));
    }
    assert_eq!(std::fs::read(&file).unwrap(), b"someone else's file");
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
    let relative = share(&fixture.engine, json!({"destination": "pack.zip"})).unwrap_err();
    assert_eq!(relative.reason, Some(ErrorReason::DestinationUnwritable));
    let missing = share(
        &fixture.engine,
        json!({"destination": fixture.root.join("no such folder/pack.zip")}),
    )
    .unwrap_err();
    assert_eq!(missing.reason, Some(ErrorReason::DestinationUnwritable));
}

#[cfg(unix)]
#[test]
fn a_linked_pdf_is_not_packed() {
    let fixture = fixture();
    let library = fixture.root.join("library");
    std::os::unix::fs::symlink(library.join("papers/aster.pdf"), library.join("papers/linked.pdf")).unwrap();
    std::fs::write(
        library.join("refs.bib"),
        "@book{vale2024links, author={Vale, Tomas}, title={Linked}, year={2024}, file={papers/linked.pdf}}",
    )
    .unwrap();
    fixture
        .engine
        .dispatch(Method::Libraries, &json!({"action":"reload"}), &Cancellation::default())
        .unwrap();
    let result = share(
        &fixture.engine,
        json!({"items":[{"by":"key","value":"vale2024links"}], "pdfs": true}),
    )
    .unwrap();
    assert_eq!(result.without_pdf, [0]);
    assert!(result.files.iter().all(|file| !file.path.starts_with("Attachments/")));
}

#[test]
fn a_hard_link_to_a_pdf_is_left_out() {
    let fixture = fixture();
    let attached = fixture.root.join("library/papers/aster.pdf");
    std::fs::hard_link(attached, fixture.root.join("another-name.pdf")).unwrap();
    let result = share(
        &fixture.engine,
        json!({"items":[{"by":"key","value":"aster2026lanterns"}], "pdfs": true}),
    )
    .unwrap();
    assert_eq!(result.without_pdf, [0]);
    assert!(result.files.iter().all(|file| !file.path.starts_with("Attachments/")));
}

#[test]
fn a_reference_without_a_usable_key_stays_in_the_list_and_out_of_the_bib() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path().join("refs.json");
    std::fs::write(
        &library,
        json!([
            {"id": "one", "type": "book", "title": "Keyed lanterns", "citation-key": "vale2024keyed",
             "author": [{"family": "Vale", "given": "Ada"}], "issued": {"date-parts": [[2024]]}},
            {"id": "two", "type": "book", "title": "Keyless clouds",
             "author": [{"family": "Fen", "given": "Ola"}], "issued": {"date-parts": [[2025]]}},
            {"id": "data", "type": "dataset", "title": "Tides measured in the field",
             "author": [{"literal": "Cove, Ari Institute"}], "issued": {"date-parts": [[2026]]}},
        ])
        .to_string(),
    )
    .unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    let snapshot = engine.snapshot().unwrap();
    let id = |title: &str| {
        let object = snapshot
            .objects()
            .iter()
            .find(|object| serde_json::to_string(&object.object).unwrap().contains(title))
            .unwrap();
        json!({"by": "id", "value": object.object.id()})
    };
    let page = |name: &str, items: Value| {
        let destination = directory.path().join(name);
        let result = share(
            &engine,
            json!({"items": items, "folder": true, "destination": destination}),
        )
        .unwrap();
        let page = std::fs::read_to_string(destination.join("Reading list.html")).unwrap();
        (result, page)
    };
    let (mixed, listed) = page("mixed", json!([id("Keyed lanterns"), id("Keyless clouds")]));
    assert_eq!(mixed.not_in_bibtex, [1]);
    let bib = std::fs::read_to_string(directory.path().join("mixed/References.bib")).unwrap();
    assert!(bib.contains("@book{vale2024keyed,"), "{bib}");
    assert!(mixed.files.iter().any(|file| file.path == "References.bib"));
    assert!(
        listed.contains("Keyless clouds") && listed.contains("References.bib"),
        "{listed}"
    );
    let (keyless, listed) = page("keyless", json!([id("Keyless clouds")]));
    assert_eq!(keyless.not_in_bibtex, [0]);
    assert_eq!(
        keyless.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(),
        [
            "Reading list.html",
            "Reading list.md",
            "Reading list.txt",
            "References.ris",
            "References.csv"
        ]
    );
    let ris = std::fs::read_to_string(directory.path().join("keyless/References.ris")).unwrap();
    assert!(ris.contains("TI  - Keyless clouds"), "{ris}");
    // The page names no file the pack does not hold.
    assert!(
        listed.contains("Keyless clouds") && !listed.contains("References.bib"),
        "{listed}"
    );

    let items = json!([
        id("Keyless clouds"),
        id("Keyless clouds"),
        id("Tides measured in the field")
    ]);
    let preview = share(&engine, json!({"items": items})).unwrap();
    let (with_omission, listed) = page("omission", items);
    assert_eq!(paths(&preview), paths(&with_omission));
    assert_eq!(preview.not_in_ris, [2]);
    assert_eq!(with_omission.not_in_ris, [2]);
    assert!(!with_omission.complete());
    let markdown = std::fs::read_to_string(directory.path().join("omission/Reading list.md")).unwrap();
    for reading_list in [&listed, &markdown] {
        assert!(
            reading_list
                .lines()
                .any(|line| { line.contains("Tides measured in the field") && line.contains("Not included in RIS") }),
            "{reading_list}"
        );
        assert!(
            reading_list
                .lines()
                .any(|line| { line.contains("Keyless clouds") && !line.contains("Not included in RIS") }),
            "{reading_list}"
        );
    }
    let ris = std::fs::read_to_string(directory.path().join("omission/References.ris")).unwrap();
    assert_eq!(ris.matches("TY  - ").count(), 1, "{ris}");
    assert!(!ris.contains("Tides measured in the field"), "{ris}");

    let (unsupported, listed) = page("unsupported", json!([id("Tides measured in the field")]));
    assert_eq!(unsupported.not_in_ris, [0]);
    assert!(unsupported.files.iter().all(|file| file.path != "References.ris"));
    assert!(listed.contains("Not included in RIS"), "{listed}");
    assert!(!listed.contains("Import References.ris"), "{listed}");
}

#[test]
fn a_source_pack_adds_what_the_last_online_checks_found_and_access_dates() {
    let fixture = fixture();
    let settings = fixture.root.join("settings.json");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        fixture.root.join("online-status.json"),
        json!({
            "dois": {"10.5555/lantern.1": {"retraction_checked": now, "retraction": "updates-listed",
                "updates": [{"kind": "retracted", "is_notice": false, "related_doi": null}]}},
            "links": {"https://example.org/clouds": {"checked": now, "status": "alive",
                "snapshot_url": "https://web.archive.org/web/20250102030405/https://example.org/clouds",
                "snapshot_date": "2025-01-02"}},
        })
        .to_string(),
    )
    .unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_online_settings(settings);
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":fixture.root.join("library/refs.bib")}),
            &Cancellation::default(),
        )
        .unwrap();
    // With nothing to add, a source pack's .bib is the usual one.
    let plain = fixture.root.join("plain.zip");
    share(&fixture.engine, json!({"destination": plain})).unwrap();
    let empty = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_online_settings(fixture.root.join("elsewhere/settings.json"));
    empty
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":fixture.root.join("library/refs.bib")}),
            &Cancellation::default(),
        )
        .unwrap();
    let unchanged = fixture.root.join("unchanged.zip");
    share(&empty, json!({"sources": true, "destination": unchanged})).unwrap();
    let bib = |files: Vec<(String, Vec<u8>)>| files.into_iter().find(|(name, _)| name == "References.bib").unwrap().1;
    assert_eq!(bib(unzip(&plain)), bib(unzip(&unchanged)));

    let destination = fixture.root.join("sources.zip");
    share(&engine, json!({"sources": true, "destination": destination})).unwrap();
    let files = unzip(&destination);
    let file = |name: &str| {
        let (_, bytes) = files.iter().find(|(path, _)| path == name).unwrap();
        String::from_utf8(bytes.clone()).unwrap()
    };
    let sources = file("Sources.csv");
    assert!(sources.starts_with("key,title,DOI,crossref,"));
    assert!(sources.contains("aster2026lanterns,Brass lanterns at dusk,10.5555/lantern.1,retraction,"));
    assert!(sources.contains(",https://web.archive.org/web/20250102030405/https://example.org/clouds,2025-01-02,"));
    // The link was found working, so the access date comes from that check.
    assert!(file("References.ris").contains("Y2  - "));
    assert!(file("References.bib").contains("urldate"));
    for (_, bytes) in &files {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains("SECRET") && !text.contains("192.168") && !text.contains("invented-account"));
    }
}

/// A PDF beyond the library's folder joins a pack only while the person's
/// setting allows files elsewhere, and leaves again when it is turned off.
#[test]
fn a_pdf_elsewhere_is_packed_only_while_the_setting_allows_it() {
    let fixture = fixture();
    let settings = fixture.root.join("settings.json");
    let allow = |on: bool| {
        std::fs::write(
            &settings,
            json!({"schema_version":2, "attachment_text_outside_library":on}).to_string(),
        )
        .unwrap();
    };
    let engine = fixture.engine.clone().with_online_settings(settings.clone());
    let fen = json!({"items":[{"by":"key","value":"fen2025clouds"}], "pdfs": true});
    allow(false);
    assert_eq!(share(&engine, fen.clone()).unwrap().without_pdf, [0]);
    allow(true);
    let packed = share(&engine, fen.clone()).unwrap();
    assert!(packed.without_pdf.is_empty());
    assert!(packed.files.iter().any(|file| file.path.starts_with("Attachments/")));
    allow(false);
    assert_eq!(share(&engine, fen).unwrap().without_pdf, [0]);
}

#[test]
fn a_numbered_pack_holds_every_attached_file_type_in_reading_list_order() {
    let library = LIBRARY.replace("file = {../outside.pdf}", "file = {papers/clouds.docx}");
    let fixture = fixture_with_library(&library);
    std::fs::write(fixture.root.join("library/papers/clouds.docx"), b"PK invented notes").unwrap();
    let destination = fixture.root.join("numbered.zip");
    let packed = share(
        &fixture.engine,
        json!({"pdfs": true, "numbered": true, "reference_files": false, "destination": destination}),
    )
    .unwrap();
    assert!(packed.without_pdf.is_empty(), "{:?}", packed.without_pdf);
    let files = unzip(&destination);
    let list = files
        .iter()
        .find(|(name, _)| name == "Reading list.txt")
        .map(|(_, bytes)| String::from_utf8(bytes.clone()).unwrap())
        .unwrap();
    let attached: Vec<&(String, Vec<u8>)> = files
        .iter()
        .filter(|(name, _)| name.starts_with("Attachments/"))
        .collect();
    assert_eq!(attached.len(), 3, "{files:?}");
    // Each file's number is its reference's number in the reading list.
    let line = |bytes: &[u8]| {
        let (name, _) = attached.iter().find(|(_, held)| held == bytes).unwrap();
        let number = &name["Attachments/".len()..][..2];
        list.lines()
            .find(|line| line.starts_with(&format!("{number} ")))
            .unwrap_or_else(|| panic!("{number} in {list}"))
            .to_owned()
    };
    assert!(line(b"PK invented notes").contains("Counting clouds"), "{list}");
    assert!(line(ORIGINAL_PDF).contains("Journal of Invented Light"), "{list}");
    assert!(
        attached
            .iter()
            .any(|(name, _)| name.ends_with(" Fen 2025 - Counting clouds.docx")),
        "{attached:?}"
    );
    let markdown = files
        .iter()
        .find(|(name, _)| name == "Reading list.md")
        .map(|(_, bytes)| String::from_utf8(bytes.clone()).unwrap())
        .unwrap();
    assert!(markdown.contains("\n01. "), "{markdown}");

    // Unnumbered, the names and the list are as before.
    let plain = share(&fixture.engine, json!({"pdfs": true, "reference_files": false})).unwrap();
    assert!(
        plain
            .files
            .iter()
            .any(|file| file.path == "Attachments/Fen 2025 - Counting clouds.docx")
    );
}

#[test]
fn a_reference_missing_one_of_its_files_is_named_beside_what_was_packed() {
    let fixture = fixture_with_library(
        "@book{vale2024two, author={Vale, Tomas}, title={Two files}, year={2024}, \
         file={:papers/aster.pdf:PDF;:papers/gone.pdf:PDF}}",
    );
    let result = share(
        &fixture.engine,
        json!({"items":[{"by":"key","value":"vale2024two"}], "pdfs": true}),
    )
    .unwrap();
    assert!(result.without_pdf.is_empty());
    assert_eq!(result.files_left_out, [0]);
    assert!(!result.complete());
}

#[test]
fn a_bibdesk_linked_file_is_found_and_packed() {
    // `bdsk-file-1` is a base64 property list naming `papers/aster.pdf`.
    let fixture = fixture_with_library(
        "@book{vale2024desk, author={Vale, Tomas}, title={Desk}, year={2024}, \
         bdsk-file-1={YnBsaXN0MDDRAQJccmVsYXRpdmVQYXRoXxAQcGFwZXJzL2FzdGVyLnBkZggLGAAAAAAAAAEBAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAr}}",
    );
    let result = share(
        &fixture.engine,
        json!({"items":[{"by":"key","value":"vale2024desk"}], "pdfs": true}),
    )
    .unwrap();
    assert!(result.without_pdf.is_empty(), "{:?}", result.without_pdf);
    assert!(result.complete());
}

#[test]
fn a_pack_reports_a_reference_whose_date_ris_could_not_write() {
    let directory = tempfile::tempdir().unwrap();
    let library = directory.path().join("refs.json");
    std::fs::write(
        &library,
        json!([
            {"id": "ancient", "citation-key":"ancient", "type": "book", "title": "Ancient tides",
             "author": [{"family": "Vale", "given": "Ada"}], "issued": {"date-parts": [[-44]]}},
        ])
        .to_string(),
    )
    .unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action": "open-file", "path": library}),
            &Cancellation::default(),
        )
        .unwrap();
    let result = share(&engine, json!({"items":[{"by":"key","value":"ancient"}]})).unwrap();
    assert_eq!(result.ris_dates_shortened, [0]);
    assert!(!result.complete());
}
