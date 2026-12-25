//! A `.bib` kept in step (`export-bib`): sorted, repeatable, atomic and careful
//! with files it did not write. Every library here is invented.
#![cfg(test)]
use ibis_core::contract::{ErrorCode, ErrorReason};
use ibis_core::syntax::BibDialect;
use ibis_engine::{Cancellation, Engine, ExportBibResult, Method};
use serde_json::{Value, json};

const LIBRARY: &str = r"@article{vale2024lanterns,
  author = {Vale, Tomas},
  title = {Brass lanterns at dusk},
  journal = {Journal of Invented Light},
  year = {2024}
}
@misc{aster2023clouds,
  author = {Aster, Mira},
  title = {Counting clouds},
  year = {2023}
}
";

fn engine(root: &std::path::Path) -> Engine {
    let library = root.join("refs.bib");
    std::fs::write(&library, LIBRARY).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    engine
}

fn export(engine: &Engine, params: Value) -> Result<ExportBibResult, ibis_core::contract::EngineError> {
    let answer = engine.dispatch(Method::ExportBib, &params, &Cancellation::default())?;
    Ok(serde_json::from_value(answer.data).unwrap())
}

fn keys(list: &[&str]) -> Vec<Value> {
    list.iter().map(|key| json!({"by":"key","value":key})).collect()
}

#[test]
fn sorted_by_key_and_unchanged_on_rerun() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let target = dir.path().join("overleaf.bib");
    let first = export(
        &engine,
        json!({"items":keys(&["vale2024lanterns","aster2023clouds"]),"destination":target}),
    )
    .unwrap();
    assert!(first.written);
    assert_eq!(first.keys, ["aster2023clouds", "vale2024lanterns"]);
    let bytes = std::fs::read(&target).unwrap();
    assert_eq!(bytes, first.bibtex.as_bytes());
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.starts_with("% Kept by Ibis."));
    assert!(text.find("aster2023clouds").unwrap() < text.find("vale2024lanterns").unwrap());
    // The other request order, a repeated key and a second run give the same bytes and no write.
    let again = export(
        &engine,
        json!({"items":keys(&["aster2023clouds","vale2024lanterns","aster2023clouds"]),"destination":target}),
    )
    .unwrap();
    assert!(!again.written);
    assert_eq!(again.bibtex, first.bibtex);
    // Without a destination the text comes back and nothing is written.
    let copy = export(&engine, json!({"items":keys(&["vale2024lanterns"])})).unwrap();
    assert!(!copy.written);
    assert!(copy.bibtex.contains("vale2024lanterns"));
}

#[test]
fn a_changed_selection_replaces_only_a_file_ibis_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let target = dir.path().join("overleaf.bib");
    export(
        &engine,
        json!({"items":keys(&["vale2024lanterns"]),"destination":target}),
    )
    .unwrap();
    let more = export(
        &engine,
        json!({"items":keys(&["vale2024lanterns","aster2023clouds"]),"destination":target}),
    )
    .unwrap();
    assert!(more.written);
    let hand = dir.path().join("thesis.bib");
    std::fs::write(&hand, "@book{mine, title={Mine}}\n").unwrap();
    let error = export(&engine, json!({"items":keys(&["vale2024lanterns"]),"destination":hand})).unwrap_err();
    assert_eq!(error.code, ErrorCode::BadInput);
    assert_eq!(error.reason, Some(ErrorReason::DestinationExists));
    assert_eq!(std::fs::read_to_string(&hand).unwrap(), "@book{mine, title={Mine}}\n");
}

#[test]
fn relative_destinations_and_missing_keys_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let error = export(
        &engine,
        json!({"items":keys(&["vale2024lanterns"]),"destination":"out.bib"}),
    )
    .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::DestinationUnwritable));
    assert!(export(&engine, json!({"items":keys(&["nobody2000"])})).is_err());
}

#[test]
fn classic_bibtex_by_default_and_biblatex_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("maths.bib");
    std::fs::write(
        &library,
        "@article{beta2021, author={van Dalen, Ina}, title={On the $\\alpha$-decay of Über-lanterns: ∑ x}, journal={Journal of Invented Light}, year={2021}, pages={5--9}}\n",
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
    let classic = export(&engine, json!({"items":keys(&["beta2021"])})).unwrap().bibtex;
    for expected in [
        "journal = {Journal of Invented Light}",
        "year = {2021}",
        "{\\ensuremath{\\alpha}}",
        "{\\ensuremath{\\sum}}",
        "{\\\"U}",
        "pages = {5--9}",
        "author = {van Dalen, Ina}",
    ] {
        assert!(classic.contains(expected), "{expected} in {classic}");
    }
    assert!(classic.is_ascii(), "{classic}");
    let biblatex = export(&engine, json!({"items":keys(&["beta2021"]),"dialect":"biblatex"})).unwrap();
    assert_eq!(biblatex.dialect, BibDialect::Biblatex);
    assert!(
        biblatex.bibtex.contains("journaltitle = {Journal of Invented Light}") && biblatex.bibtex.contains("α"),
        "{}",
        biblatex.bibtex
    );
}

#[test]
fn the_default_dialect_follows_the_manuscript_and_the_libraries() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let classic = export(&engine, json!({"items":keys(&["vale2024lanterns"])})).unwrap();
    assert_eq!(classic.dialect, BibDialect::Bibtex);
    // A kept file chosen as biblatex stays biblatex, so a rerun changes nothing.
    let to = dir.path().join("kept.bib");
    let first = export(
        &engine,
        json!({"items":keys(&["vale2024lanterns"]),"destination":to,"dialect":"biblatex"}),
    )
    .unwrap();
    assert!(first.written);
    assert!(
        first.bibtex.contains("journaltitle = {Journal of Invented Light}"),
        "{}",
        first.bibtex
    );
    let again = export(&engine, json!({"items":keys(&["vale2024lanterns"]),"destination":to})).unwrap();
    assert_eq!(again.dialect, BibDialect::Biblatex);
    assert!(!again.written);
    // A library written for biblatex is exported as biblatex.
    let modern = dir.path().join("modern.bib");
    std::fs::write(
        &modern,
        "@online{fen2025beacons, author={Fen, Rui}, title={Invented beacons}, date={2025-03-01}, url={https://example.org/beacons}}\n",
    )
    .unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":modern}),
            &Cancellation::default(),
        )
        .unwrap();
    let followed = export(&engine, json!({"items":keys(&["fen2025beacons"])})).unwrap();
    assert_eq!(followed.dialect, BibDialect::Biblatex);
    // A kept classic file stays classic though the library is biblatex.
    let classic_kept = dir.path().join("classic.bib");
    let chosen = export(
        &engine,
        json!({"items":keys(&["fen2025beacons"]),"dialect":"bibtex","destination":classic_kept}),
    )
    .unwrap();
    assert_eq!(chosen.dialect, BibDialect::Bibtex);
    assert!(chosen.written, "{}", chosen.bibtex);
    let again = export(
        &engine,
        json!({"items":keys(&["fen2025beacons"]),"destination":classic_kept}),
    )
    .unwrap();
    assert_eq!(again.dialect, BibDialect::Bibtex);
    assert!(!again.written);
}

#[test]
fn a_library_larger_than_one_citation_request_exports_whole() {
    let dir = tempfile::tempdir().unwrap();
    let library = dir.path().join("large.bib");
    let count = ibis_core::syntax::MAX_CITATION_ITEMS + 5;
    let text: String = (0..count)
        .map(|n| format!("@misc{{lamp{n:04}, author={{Vale, Ann}}, title={{Lamp {n}}}, year={{2020}}}}\n"))
        .collect();
    std::fs::write(&library, text).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":library}),
            &Cancellation::default(),
        )
        .unwrap();
    let names: Vec<String> = (0..count).map(|n| format!("lamp{n:04}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let exported = export(&engine, json!({"items":keys(&names)})).unwrap();
    assert_eq!(exported.keys.len(), count);
    assert!(exported.left_out.is_empty());
    assert_eq!(exported.bibtex.matches("@misc{").count(), count);
}

#[test]
fn the_whole_library_is_kept_in_one_file_that_follows_its_changes() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let target = dir.path().join("library.bib");
    let all = export(&engine, json!({"library":true,"destination":target})).unwrap();
    assert!(all.written);
    assert_eq!(all.keys, ["aster2023clouds", "vale2024lanterns"]);
    // Only one way of naming the references at a time.
    let both = export(&engine, json!({"library":true,"items":keys(&["aster2023clouds"])}));
    assert_eq!(both.unwrap_err().code, ErrorCode::BadInput);
    // The keeper Settings uses writes the same bytes, then nothing while the library stands still.
    let kept = ibis_engine::kept::write(&engine, &target);
    assert_eq!((kept.references, kept.left_out, kept.error), (2, 0, None));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), all.bibtex);
    // A new reference in the library reaches the kept file on the next write.
    std::fs::write(
        dir.path().join("refs.bib"),
        format!("{LIBRARY}@book{{fen2025bridges,\n  author = {{Fen, Rui}},\n  title = {{Invented Bridges}},\n  year = {{2025}}\n}}\n"),
    )
    .unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":dir.path().join("refs.bib")}),
            &Cancellation::default(),
        )
        .unwrap();
    let kept = ibis_engine::kept::write(&engine, &target);
    assert_eq!(kept.references, 3);
    assert!(std::fs::read_to_string(&target).unwrap().contains("fen2025bridges"));
    // A .bib someone wrote by hand is refused before it is ever chosen.
    let hand = dir.path().join("hand.bib");
    std::fs::write(&hand, LIBRARY).unwrap();
    assert_eq!(
        ibis_engine::kept::accepts(&hand).unwrap_err().reason,
        Some(ErrorReason::DestinationExists)
    );
}

#[test]
fn a_file_someone_changed_is_left_alone_until_it_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let target = dir.path().join("library.bib");
    let all = export(&engine, json!({"library":true,"destination":target})).unwrap();
    // Git and editors change line endings by themselves: still Ibis's own.
    let windows = format!("\u{feff}{}", all.bibtex.replace('\n', "\r\n"));
    std::fs::write(&target, &windows).unwrap();
    assert!(
        !export(&engine, json!({"library":true,"destination":target}))
            .unwrap()
            .written
    );
    let smaller = json!({"items":keys(&["vale2024lanterns"]),"destination":target});
    assert!(export(&engine, smaller.clone()).unwrap().written);
    export(&engine, json!({"library":true,"destination":target})).unwrap();
    // One corrected word is someone's work, whoever asks for the write.
    let theirs = all.bibtex.replace("Counting clouds", "Counting Clouds, Twice");
    std::fs::write(&target, &theirs).unwrap();
    let refused = export(&engine, smaller).unwrap_err();
    assert_eq!(refused.reason, Some(ErrorReason::DestinationChanged));
    let kept = ibis_engine::kept::write(&engine, &target);
    assert_eq!(kept.error.unwrap().reason, Some(ErrorReason::DestinationChanged));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), theirs);
}

#[test]
fn both_spellings_of_a_biber_key_are_exported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("both.bib");
    std::fs::write(&path, "@book{Vale2024,title={North}}\n@book{vale2024,title={South}}").unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let result = export(&engine, json!({"items":keys(&["Vale2024","vale2024"])})).unwrap();
    assert_eq!(result.keys, ["Vale2024", "vale2024"]);
    assert!(result.bibtex.contains("North") && result.bibtex.contains("South"));
}
