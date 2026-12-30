use super::*;
use crate::write::undo;

const FEN: &str = "@article{fen2023,title={Cloud ladders of the invented coast},author={Fen, Mira},year={2023}}\n";
const VALE: &str = "@article{vale2024,title={Harbour lanterns},author={Vale, Ada},year={2024}}\n";
const OTHER_VALE: &str = "@book{vale2024,title={Quiet orchards},author={Vale, Bo},year={2024}}\n";
const CHAPTER: &str = "@incollection{moss2020,title={Tide songs},author={Moss, Lee},year={2020},crossref={songs}}\n@book{songs,title={Invented songs},publisher={Shore}}\n";

struct Two {
    folder: tempfile::TempDir,
    engine: Engine,
    kind: &'static str,
}

impl Two {
    /// A first document and a second one, each with its own list.
    fn new(kind: &'static str, first: &str, theirs: &str, second: &str, ours: &str) -> Self {
        let folder = crate::test_support::scratch().unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(folder.path().join("settings.json"));
        let this = Self { folder, engine, kind };
        for (name, list, text, entries) in [("first", "theirs", first, theirs), ("second", "ours", second, ours)] {
            let text = match kind {
                "tex" => format!("\\addbibresource{{{list}.bib}}\n{text}"),
                "typ" => format!("#bibliography(\"{list}.bib\")\n{text}"),
                _ => format!("---\nbibliography: {list}.bib\n---\n{text}"),
            };
            std::fs::write(this.path(&format!("{name}.{kind}")), text).unwrap();
            std::fs::write(this.path(&format!("{list}.bib")), entries).unwrap();
        }
        this
    }

    fn path(&self, name: &str) -> PathBuf {
        ibis_sources::real_path(self.folder.path()).unwrap().join(name)
    }

    fn ask(&self, confirm: Option<Fingerprint>) -> Result<CarryResult, EngineError> {
        let request = CarryRequest {
            document: self.path(&format!("second.{}", self.kind)),
            from: self.path(&format!("first.{}", self.kind)),
            confirm,
        };
        carry(&self.engine, request, &Cancellation::default())
    }

    fn files(&self) -> (String, String) {
        let read = |name: &str| std::fs::read_to_string(self.path(name)).unwrap();
        (read(&format!("second.{}", self.kind)), read("ours.bib"))
    }
}

#[test]
fn undo_of_a_copied_paragraph_takes_everything_back() {
    for (kind, copied, now) in [
        (
            "md",
            "Lanterns stood by the ladders [@vale2024, p. 3; @fen2023] near songs [@moss2020].",
            "[@vale2024a, p. 3; @fen2023]",
        ),
        (
            "tex",
            r"Lanterns stood by the ladders \cite[3]{vale2024} and \cite{fen2023, moss2020}.",
            r"\cite[3]{vale2024a}",
        ),
        (
            "typ",
            "Lanterns stood by the ladders @vale2024[p. 3] and @fen2023 near songs @moss2020.",
            "@vale2024a[p. 3]",
        ),
    ] {
        let own = match kind {
            "tex" => r"Orchards here were quiet \cite{vale2024}.",
            _ => "Orchards here were quiet @vale2024.",
        };
        let two = Two::new(
            kind,
            &format!("{copied}\n"),
            &[FEN, VALE, CHAPTER].concat(),
            &format!("{own}\n\n{copied}\n"),
            OTHER_VALE,
        );
        let before = two.files();
        let shown = two.ask(None).unwrap();
        assert_eq!(two.files(), before, "{kind}: a preview writes nothing");
        assert_eq!((shown.copied, shown.lines.len()), (1, 1), "{kind}: {shown:?}");
        let clash = &shown.changed[..];
        assert!(
            matches!(clash, [one] if one.key == "vale2024" && one.now == "vale2024a"
                && one.title == "Harbour lanterns" && one.here.as_deref() == Some("Quiet orchards")),
            "{kind}: {clash:?}"
        );
        let done = two.ask(shown.confirm).unwrap();
        let (text, list) = two.files();
        assert!(text.contains(own) && text.contains(now), "{kind}: {text}");
        assert!(list.starts_with(OTHER_VALE), "{list}");
        for entry in ["{vale2024a,", "{fen2023,", "{moss2020,", "{songs,"] {
            assert_eq!(list.matches(entry).count(), 1, "{kind}: {entry} {list}");
        }
        // Everything is right by now, so a second look has nothing to do.
        assert!(two.ask(None).unwrap().confirm.is_none());
        let store = two.engine.project_store().unwrap();
        let document = two.path(&format!("second.{kind}"));
        let id = done.undo.unwrap();
        let offer = super::super::undo::offer(&store, &id).unwrap();
        assert!(matches!(offer.step, undo::Step::Named { document: Some(path), .. } if path == document));
        // The first draft cites the papers from its own list, and this one
        // cited them before it had them. So everything goes back.
        let left = undo::undo(&store, &document, &id, &Cancellation::default()).unwrap();
        assert!(!left.refused(), "{kind}: {left:?}");
        assert_eq!(two.files(), before, "{kind}: {left:?}");
    }
}

#[test]
fn undo_of_a_copied_paragraph_keeps_a_paper_cited_since() {
    use ibis_core::contract::write::Became;
    let copied = "Lanterns stood by the invented ladders [@fen2023].\n";
    // A new citation here, or another text with the same list.
    for (name, text) in [
        ("second.md", "---\nbibliography: ours.bib\n---\nNew words [@fen2023].\n"),
        (
            "third.md",
            "---\nbibliography: ours.bib\n---\nOther words [@fen2023].\n",
        ),
        ("part.md", "Words of a part [@fen2023].\n"),
    ] {
        let two = Two::new("md", copied, FEN, copied, OTHER_VALE);
        let done = two.ask(two.ask(None).unwrap().confirm).unwrap();
        std::fs::write(two.path(name), text).unwrap();
        let store = two.engine.project_store().unwrap();
        let id = done.undo.unwrap();
        let left = undo::undo(&store, &two.path("second.md"), &id, &Cancellation::default()).unwrap();
        let used = |claim: &ibis_core::contract::write::Claim| {
            claim.spot == "fen2023"
                && claim.is == Became::Used
                && claim.by.as_deref().is_some_and(|by| by.ends_with(name))
        };
        assert!(left.claims.iter().any(used), "{name}: {left:?}");
        assert!(two.files().1.contains("{fen2023,"), "{name}");
    }
}

/// A third text that names its own list, without the paper, never got it from
/// this one. In a book the project can name more lists than the text does.
#[test]
fn undo_of_a_copied_paragraph_passes_a_text_with_a_list_of_its_own() {
    let copied = "Lanterns stood by the invented ladders [@fen2023].\n";
    for book in [false, true] {
        let two = Two::new("md", copied, FEN, copied, OTHER_VALE);
        let third = "---\nbibliography: own.bib\n---\nOther words [@fen2023].\n";
        std::fs::write(two.path("third.md"), third).unwrap();
        std::fs::write(two.path("own.bib"), VALE).unwrap();
        if book {
            std::fs::write(two.path("_quarto.yml"), "project:\n  type: book\n").unwrap();
        }
        let before = two.files();
        let done = two.ask(two.ask(None).unwrap().confirm).unwrap();
        let store = two.engine.project_store().unwrap();
        let cancel = Cancellation::default();
        let left = undo::undo(&store, &two.path("second.md"), &done.undo.unwrap(), &cancel);
        if book {
            assert_ne!(two.files(), before);
        } else {
            let claims = left.unwrap().claims;
            assert_eq!(two.files(), before);
            // Both drafts cite it, each as it did before.
            assert!(!claims.is_empty() && claims.iter().all(|claim| !claim.folder_asked));
        }
    }
}

/// The second document already cites another paper, and the copied line keeps its words.
#[test]
fn undo_takes_the_one_added_paper_back_beside_an_older_citation() {
    let copied = "Lanterns stood by the invented ladders [@fen2023].\n";
    let two = Two::new(
        "md",
        copied,
        FEN,
        &format!("Orchards here were quiet [@vale2024].\n\n{copied}"),
        OTHER_VALE,
    );
    let before = two.files();
    let done = two.ask(two.ask(None).unwrap().confirm).unwrap();
    assert!(two.files().1.contains("{fen2023,"));
    let store = two.engine.project_store().unwrap();
    undo::undo(
        &store,
        &two.path("second.md"),
        &done.undo.unwrap(),
        &Cancellation::default(),
    )
    .unwrap();
    assert_eq!(two.files(), before);
}

#[test]
fn a_paper_the_second_list_has_under_another_key_is_cited_by_that_key() {
    let ours = "@article{lanterns,title={Harbour lanterns},author={Vale, Ada},year={2024},doi={10.5555/lamp}}\n";
    let theirs = VALE.replace("year={2024}", "year={2024},doi={10.5555/lamp}");
    let line = "Lanterns stood along the invented harbour [@vale2024].\n";
    let two = Two::new("md", line, &theirs, line, ours);
    let shown = two.ask(None).unwrap();
    assert!(shown.added.is_empty() && shown.changed[0].here.is_none(), "{shown:?}");
    two.ask(shown.confirm).unwrap();
    let (text, list) = two.files();
    assert!(text.contains("[@lanterns]") && list == ours, "{text}");
}

#[test]
fn only_copied_lines_count_and_what_changed_meanwhile_is_not_written_over() {
    let line = "Lanterns stood along the invented harbour [@vale2024].\n";
    let two = Two::new(
        "md",
        line,
        VALE,
        "[@vale2024]\n\nMy own words about it [@vale2024].\n",
        OTHER_VALE,
    );
    assert_eq!(two.ask(None).unwrap().copied, 0);

    let two = Two::new("md", line, VALE, line, OTHER_VALE);
    let shown = two.ask(None).unwrap();
    for name in ["second.md", "ours.bib", "theirs.bib"] {
        let path = two.path(name);
        let kept = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, kept.replace("invented", "distant") + "\n").unwrap();
        let before = two.files();
        let again = two.ask(shown.confirm.clone());
        if name == "theirs.bib" {
            // Its words are not in what is written, so the preview still holds.
            assert!(again.is_ok());
        } else {
            assert!(again.is_err(), "{name}");
            assert_eq!(two.files(), before);
        }
        std::fs::write(&path, kept).unwrap();
    }
    // A key neither list has is named, not guessed.
    let two = Two::new("md", line, FEN, line, OTHER_VALE);
    let shown = two.ask(None).unwrap();
    assert_eq!((shown.unknown, shown.confirm), (vec!["vale2024".to_owned()], None));
}

#[test]
fn a_new_paper_never_answers_another_lines_citation() {
    let line = "Lanterns stood along the invented harbour [@vale2024].\n";
    let second = format!("Something else entirely [@vale2024].\n\n{line}");
    let two = Two::new("md", line, VALE, &second, FEN);
    assert!(two.ask(None).is_err());
}
