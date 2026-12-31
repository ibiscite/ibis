use super::*;
use crate::home::card::Held;
use crate::home::library::intake::{Review, Row, State};
use HomeLibraryChange::*;
use ibis_core::contract::Language;
use ibis_os::sync::MutexExt;

#[test]
fn the_type_filter_names_cases_even_outside_the_editors_types() {
    let words = Words(Language::English);
    assert_eq!(fields::type_label(words, "legal_case"), "Legal case");
    assert_eq!(fields::type_label(words, "invented"), "invented");
}

/// A Home window on an invented `.bib`, which it opens as the person chose it.
struct Page {
    dir: tempfile::TempDir,
    session: crate::home::Session,
    work: Work,
    /// What was cited since Ibis opened.
    opening: Vec<crate::recents::RecentGroup>,
}
impl Page {
    fn new(text: &str) -> Self {
        Self::named("library.bib", text)
    }
    fn named(name: &str, text: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let file = ibis_sources::real_path(dir.path()).unwrap().join(name);
        std::fs::write(&file, text).unwrap();
        let settings = dir.path().join("settings.json");
        std::fs::write(&settings, json!({"library":{"bibtex":file}}).to_string()).unwrap();
        Self::open(dir)
    }
    fn open(dir: tempfile::TempDir) -> Self {
        let settings = dir.path().join("settings.json");
        let session = crate::home::Session::default();
        let work = Work::local(
            &settings,
            Words(Language::English),
            crate::Engine::new().unwrap().without_file_watches(),
        );
        let mut page = Self {
            dir,
            session,
            work,
            opening: Vec::new(),
        };
        assert_eq!(page.overview().problem, None);
        page
    }
    fn overview(&mut self) -> HomeLibraryOverview {
        let request = HomeOverviewRequest {
            language: Language::English,
            library_file: None,
            again: false,
        };
        let (engine, settings) = (self.work.engine.clone(), self.work.settings.clone());
        self.session.overview(request, engine, settings).unwrap()
    }
    fn settings(&self, more: Value) {
        let mut settings: Value = serde_json::from_slice(&std::fs::read(&self.work.settings).unwrap()).unwrap();
        settings
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        std::fs::write(&self.work.settings, settings.to_string()).unwrap();
    }
    fn path(&self, name: &str) -> PathBuf {
        ibis_sources::real_path(self.dir.path()).unwrap().join(name)
    }
    fn text(&self) -> String {
        std::fs::read_to_string(self.path("library.bib")).unwrap()
    }
    fn browse(
        &mut self,
        query: HomeLibraryQuery,
        all: bool,
        selection: Option<Vec<ItemRef>>,
    ) -> Result<HomeLibraryView, EngineError> {
        let request = HomeBrowseRequest {
            selection,
            query,
            select_all: all.then_some(true),
            language: Language::English,
        };
        let beside = Beside {
            settings: &self.work.settings,
            opening: self.opening.clone(),
        };
        self.session.browse.read(request, beside)
    }
    fn read(&mut self, query: HomeLibraryQuery) -> HomeLibraryView {
        self.browse(query, false, None).unwrap()
    }
    fn all(&mut self) -> HomeLibraryView {
        self.read(Default::default())
    }
    fn details(&mut self, item: ItemRef) -> HomeLibraryRow {
        self.browse(Default::default(), false, Some(vec![item]))
            .unwrap()
            .selected
            .unwrap()
    }
    fn key(&mut self, title: &str) -> String {
        let rows = self.all().rows;
        rows.into_iter().find(|row| row.title == title).unwrap().key
    }
    fn record(&self, key: &str) -> Record {
        let snapshot = self.work.engine.snapshot().unwrap();
        let item = snapshot.unique_key_owner(key).unwrap();
        snapshot.get(item).unwrap().object.as_record().unwrap().clone()
    }
    fn try_change(&self, ask: impl Into<Ask>) -> Result<HomeResult, String> {
        let Answer {
            mut revision,
            turned,
            button,
            typed,
        } = match ask.into() {
            Ask::Change(change) => return self.work.change_library(change),
            Ask::Answer(answer) => answer,
        };
        for (row, on) in turned {
            let act = CardAct::Set {
                row: row.to_string(),
                on,
            };
            let Some(HomeResult::Card { card }) = self.work.answer_held(None, revision, &act, &[]) else {
                return Err("The tick was refused.".into());
            };
            revision = card.revision;
        }
        self.work
            .answer_card(revision, CardAct::Press { button, file: None }, &typed)
    }
    fn change(&self, ask: impl Into<Ask>) -> HomeResult {
        self.try_change(ask).unwrap()
    }
    fn manual(&self, draft: RecordDraft) -> HomeLibraryChange {
        let library = self.work.engine.add_library();
        Save { library, draft }
    }
    fn save(&self, draft: RecordDraft) {
        assert!(matches!(
            self.change(self.manual(draft)),
            HomeResult::LibraryChanged { .. }
        ));
    }
    fn rejected(&self, draft: RecordDraft) -> RecordForm {
        let HomeResult::RecordProblems { form } = self.change(self.manual(draft)) else {
            panic!("expected the form")
        };
        *form
    }
    /// Press Undo as the page shows it.
    fn take_back(&mut self) {
        let undo = self.all().undo.unwrap();
        self.change(Undo { change: undo.change });
    }
    fn review(&self, ask: impl Into<Ask>) -> Review {
        let HomeResult::Card { card } = self.change(ask) else {
            panic!("expected a card")
        };
        match self.work.card.recover_lock().as_ref() {
            Some(Held::Intake(held)) if held.revision() == card.revision => held.review.clone(),
            _ => panic!("expected a review"),
        }
    }
    fn look_up(&self, review: &Review, picks: &[usize]) -> Review {
        self.review(Answer {
            button: CardRole::More,
            ..pick(review, picks)
        })
    }
    fn pasted(&self, text: &str) -> Review {
        self.review(ReadIntake {
            paths: vec![],
            text: text.into(),
        })
    }
    fn files(&self, paths: &[&Path]) -> Review {
        self.review(ReadIntake {
            paths: paths.iter().map(|path| path.display().to_string()).collect(),
            text: String::new(),
        })
    }
}

fn attach_pdf(row: &HomeLibraryRow, path: String) -> HomeLibraryChange {
    AttachPdf {
        item: row.item.clone(),
        title: row.title.clone(),
        author: row.author.clone(),
        year: row.year.clone(),
        path,
    }
}

/// What a test asks of the window: something new, or an answer to a card.
enum Ask {
    Change(HomeLibraryChange),
    Answer(Answer),
}
impl From<HomeLibraryChange> for Ask {
    fn from(change: HomeLibraryChange) -> Self {
        Self::Change(change)
    }
}
impl From<Answer> for Ask {
    fn from(answer: Answer) -> Self {
        Self::Answer(answer)
    }
}

/// Ticks to turn over, and then a button.
struct Answer {
    revision: u64,
    turned: Vec<(usize, bool)>,
    button: CardRole,
    typed: Vec<CardTyped>,
}

/// Exactly these rows ticked, and the main button.
fn pick(review: &Review, rows: &[usize]) -> Answer {
    let wanted: BTreeSet<_> = rows.iter().copied().collect();
    let ticked = review.rows.iter().enumerate();
    let ticked = ticked.filter(|(_, row)| row.state == State::Ticked).map(|(i, _)| i);
    Answer {
        revision: review.revision,
        turned: wanted
            .symmetric_difference(&ticked.collect())
            .map(|&i| (i, wanted.contains(&i)))
            .collect(),
        button: CardRole::Main,
        typed: vec![],
    }
}

/// The main button, with the ticks the review starts with.
fn ticked(review: &Review) -> Answer {
    Answer {
        turned: vec![],
        ..pick(review, &[])
    }
}

fn entered(row: usize, text: &str) -> CardTyped {
    CardTyped {
        row: row.to_string(),
        text: text.into(),
    }
}

fn titles(review: &Review) -> Vec<&str> {
    review.rows.iter().map(|row| row.title.as_str()).collect()
}

fn form(draft: Option<RecordDraft>) -> RecordForm {
    record_form(HomeRecordRequest {
        language: Language::English,
        draft,
    })
}
fn draft(values: &[(&str, &str)]) -> RecordDraft {
    let mut draft = typed(&form(None));
    for (id, value) in values {
        set(&mut draft, id, value);
    }
    draft
}
fn typed(form: &RecordForm) -> RecordDraft {
    RecordDraft {
        item_type: form.item_type.clone(),
        people: form.people.iter().map(|p| p.person.clone()).collect(),
        values: form
            .fields
            .iter()
            .map(|f| RecordValue {
                id: f.id.clone(),
                value: f.value.clone(),
            })
            .collect(),
    }
}
fn set(d: &mut RecordDraft, id: &str, value: &str) {
    d.values.iter_mut().find(|f| f.id == id).unwrap().value = value.into();
}

#[test]
fn the_window_and_the_picker_read_a_search_the_same_way() {
    let mut page = Page::new(
        "@book{lantern,title={Invented Lamp},year={2020},file={lamp.pdf},keywords={harbour},groups={Light}}\n\
         @article{reef,title={Invented Reef},year={2024},doi={10.5555/reef}}\n\
         @book{invented,title={Invented River}}\n\
         @comment{jabref-meta: grouping:\n0 AllEntriesGroup:;\n1 StaticGroup:Light\\;0\\;1\\;\\;\\;\\;;\n}",
    );
    std::fs::write(page.path("lamp.pdf"), b"%PDF-1.4\ninvented").unwrap();
    let overview = page.overview();
    assert_eq!(
        (overview.problem, overview.references),
        (None, Some("3 references".into()))
    );
    for (text, expected) in [
        // One reference goes by this key.
        ("invented", "River"),
        ("invent", "Lamp Reef River"),
        ("invented has:pdf", "Lamp"),
        ("-has:pdf", "Reef River"),
        ("has:doi", "Reef"),
        ("type:book invented", "Lamp River"),
        ("y:>2021", "Reef"),
        ("in:Light", "Lamp"),
        ("#harbour", "Lamp"),
        ("https://doi.org/10.5555/reef", "Reef"),
        ("in:nothing invented", ""),
    ] {
        let query = HomeLibraryQuery {
            query: text.into(),
            ..Default::default()
        };
        let rows = page.read(query).rows;
        let request = serde_json::from_value(json!({"query":text,"limit":50})).unwrap();
        let hits = page.work.engine.search(&request, &Default::default()).unwrap().hits;
        let names = |titles: Vec<String>| {
            let names: BTreeSet<_> = titles.iter().map(|title| title.replace("Invented ", "")).collect();
            names.into_iter().collect::<Vec<_>>().join(" ")
        };
        let picker = hits
            .iter()
            .map(|hit| field(hit.item.object.as_record().unwrap(), "title").to_owned());
        assert_eq!(names(picker.collect()), expected, "the picker: {text}");
        let window = rows.into_iter().map(|row| row.title);
        assert_eq!(names(window.collect()), expected, "the window: {text}");
    }
}

#[test]
fn a_pdf_listed_in_the_file_shows_filters_and_opens() {
    let mut page = Page::new(
        "@book{lantern,title={Invented lamp},file={Lamp Notes.pdf}}\n\
         @book{web,title={Invented reef},file={Reef:https\\://example.org/reef.pdf:application/pdf}}\n\
         @book{drift,title={Invented cloud}}",
    );
    assert!(page.all().knows_pdfs);
    let mut read = |pdf, selected| {
        page.read(HomeLibraryQuery {
            pdf,
            selected,
            ..Default::default()
        })
    };
    let with = read(Some(HomeLibraryPdf::With), None);
    let titles: Vec<_> = with.rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Invented lamp"]);
    assert!(with.rows[0].has_pdf && with.rows[0].can_open);
    assert_eq!(read(Some(HomeLibraryPdf::Without), None).total, 2);
    let details = read(None, Some(with.rows[0].item.clone())).selected.unwrap().details;
    assert!(
        details.iter().any(|row| row.label == "Files" && row.value == "PDF"),
        "{:?}",
        details.iter().map(|row| (&row.label, &row.value)).collect::<Vec<_>>()
    );
}

#[test]
fn rows_keep_the_year_and_distinguish_titles_that_differ_after_the_visible_lines() {
    let prefix = "Invented journeys in very distant places ".repeat(5);
    let mut page = Page::new(&format!(
        "@article{{north,title={{{prefix}north}},author={{{prefix}}},journal={{First}},year=2025}}\n\
         @article{{south,title={{{prefix}south}},author={{{prefix}}},journal={{Second}},year=2025}}\n\
         @article{{east,title={{{prefix}east}},author={{{prefix}}},journal={{First}},year=2026}}"
    ));
    for row in page.all().rows {
        assert!(row.metadata.starts_with(&row.year));
        assert_eq!(
            row.metadata.contains(&format!("Citation key: {}", row.key)),
            row.year == "2025"
        );
    }
}

#[test]
fn only_lookalikes_in_the_current_list_need_keys() {
    let mut page = Page::new(
        "@article{a,title={Invented lamp},journal={Reeds},year=2024}\n\
         @article{b,title={Invented lamp},journal={Reeds},year=2024}\n\
         @article{c,title={Invented lamp},journal={Tides},year=2024}",
    );
    let view = page.all();
    for row in view.rows {
        assert_eq!(row.metadata.contains("Citation key"), row.key != "c");
        assert!(row.metadata.contains(if row.key == "c" { "Tides" } else { "Reeds" }));
    }
    let narrowed = page.read(HomeLibraryQuery {
        year: Some("2024".into()),
        ..Default::default()
    });
    assert!(narrowed.scope.contains("2024"));
    assert_eq!(
        crate::catalogue::unmarked(&narrowed.selection_label.replace("%n", "2")),
        "2 of 3 selected"
    );
}

#[test]
fn source_and_year_filter_and_a_missing_file_is_visible() {
    let mut page = Page::new(
        "@book{lantern,title={Invented lamp},year={2024},url={https://example.org/lamp}}\n\
         @book{drift,title={Invented cloud},year={2023}}",
    );
    let all = page.read(HomeLibraryQuery {
        query: "lantern".into(),
        ..Default::default()
    });
    assert_eq!((all.total, all.sort), (1, HomeLibrarySort::Relevance));
    assert!(all.can_select_all && all.can_add && all.rows[0].can_open);
    assert_eq!(all.years, ["2024", "2023"]);
    let query = HomeLibraryQuery {
        source: Some(all.sources[0].id.clone()),
        year: Some("2024".into()),
        ..Default::default()
    };
    let view = page.read(query.clone());
    assert_eq!((view.total, view.sort), (1, HomeLibrarySort::DateAdded));
    assert_eq!(view.rows[0].item, all.rows[0].item);
    assert_eq!(view.rows[0].key, "lantern");
    assert!(view.sources[0].problem.is_none());
    std::fs::remove_file(page.path("library.bib")).unwrap();
    assert!(page.overview().problem.is_some());
    let view = page.read(query);
    assert!(!view.can_add);
    assert!(view.sources.iter().all(|source| source.problem.is_some()));
}

/// Ibis changes no reference, and says where it is kept instead.
#[test]
fn a_reference_says_where_to_change_it() {
    let mut page = Page::new("@book{lantern,title={Invented lamp}}");
    let row = page.all().rows.remove(0);
    assert!(row.edit.is_none(), "only the details offer it");
    let edit = page.details(row.item).edit.unwrap();
    let file = page.path("library.bib").display().to_string();
    assert_eq!(json!(edit.target), json!({"command":"reveal","path":file}));
}

/// The details say when a page was read, in words, and leave out what only a program reads.
#[test]
fn details_give_the_access_date_and_no_number_of_the_source() {
    let mut page = Page::named(
        "library.json",
        r#"[{"id":"4711","citation-key":"lamp","type":"webpage","title":"Invented lamp",
            "accessed":{"date-parts":[[2026,3,9]]}}]"#,
    );
    let item = page.all().rows.remove(0).item;
    let details = json!(page.details(item));
    let shown = details.to_string();
    assert!(shown.contains("2026"), "{shown}");
    assert!(!shown.contains(r#""label":"id""#), "{shown}");
    assert!(!shown.contains("date-parts"), "{shown}");
}

#[test]
fn a_form_stays_with_the_library_it_named() {
    let mut first = Page::new("");
    let other = Page::new("");
    let form = Save {
        library: first.overview().destination,
        draft: draft(&[("title", "Invented reed")]),
    };
    let HomeResult::RecordProblems { form } = other.change(form) else {
        panic!("saved to a different library")
    };
    assert!(form.problem.is_some());
    assert_eq!(other.text(), "");
}

/// Nobody can add to a format Ibis only reads.
#[test]
fn a_library_ibis_only_reads_offers_no_new_reference() {
    let ris = "TY  - BOOK\nTI  - Invented tides\nER  - \n";
    let mut page = Page::named("library.ris", ris);
    let view = page.all();
    assert_eq!((view.total, view.can_add), (1, false));
    let failed = page.rejected(draft(&[("title", "Invented reeds")]));
    assert!(failed.problem.is_some());
    assert_eq!(std::fs::read_to_string(page.path("library.ris")).unwrap(), ris);
}

#[test]
fn year_menu_is_numeric_and_selection_stays_in_scope() {
    let mut page = Page::named(
        "library.csljson",
        r#"[
        {"id":"early","type":"book","title":"Early","issued":{"date-parts":[[980]]}},
        {"id":"late","type":"book","title":"Late","issued":{"date-parts":[[2024]]}}
    ]"#,
    );
    let all = page.all();
    assert_eq!(all.years, ["2024", "980"]);
    let query = HomeLibraryQuery {
        year: Some("980".into()),
        ..Default::default()
    };
    let chosen = all.rows.into_iter().map(|row| row.item).collect();
    let filtered = page.browse(query, false, Some(chosen)).unwrap();
    assert_eq!(filtered.positions, [0]);
    assert_eq!(filtered.selected.unwrap().title, "Early");
}

#[test]
fn many_works_sort_before_paging() {
    const WORKS: usize = 20_000;
    let text: String = (1..=WORKS)
        .map(|i| format!("@book{{k{i},title={{A{:05}}}}}\n", WORKS + 1 - i))
        .collect();
    let mut page = Page::new(&text);
    let start = std::time::Instant::now();
    let query = HomeLibraryQuery {
        offset: WORKS - 1000,
        sort: Some(HomeLibrarySort::Title),
        ..Default::default()
    };
    let view = page.read(query);
    assert_eq!((view.total, view.can_select_all), (WORKS, false));
    assert_eq!(view.rows.len(), PAGE_ROWS);
    assert_eq!(view.rows[0].title, "A19001");
    let selected = view.rows[0].item.clone();
    let revision = view.query.revision;
    let next = page.read(HomeLibraryQuery {
        offset: WORKS - 700,
        selected: Some(selected.clone()),
        ..view.query
    });
    assert_eq!(next.selected.unwrap().item, selected);
    assert_eq!(next.query.revision, revision);
    assert_eq!(next.positions, [WORKS - 1000]);
    assert_eq!(next.rows[0].title, "A19301");
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

#[test]
fn sorting_by_name_goes_by_family_and_ignores_accents() {
    let mut page = Page::new(
        "@book{a,title={Invented yard},author={Reed, Ada}}\n@book{b,title={{\\'E}cluse},author={Álvarez, Zoë}}\n\
         @book{c,title={Invented zone}}\n@book{d,title={Invented dune},author={Fen, Mira}}",
    );
    let mut sorted = |sort| {
        let query = HomeLibraryQuery {
            sort: Some(sort),
            ..Default::default()
        };
        let rows = page.read(query).rows.into_iter();
        rows.map(|row| row.title).collect::<Vec<_>>()
    };
    let by_author = ["Écluse", "Invented dune", "Invented yard", "Invented zone"];
    assert_eq!(sorted(HomeLibrarySort::Author), by_author);
    assert_eq!(sorted(HomeLibrarySort::Title), by_author);
}

#[test]
fn every_kind_of_file_the_import_dialog_offers_is_imported() {
    const BIB: &str = "@book{harbour, title = {An Invented Harbour}, author = {Vale, Iris}, year = {2031}}";
    const RIS: &str = "TY  - BOOK\nTI  - An Invented Harbour\nAU  - Vale, Iris\nPY  - 2031\nER  - \n";
    const JSON: &str = r#"[{"id":"harbour","type":"book","title":"An Invented Harbour",
        "author":[{"family":"Vale","given":"Iris"}],"issued":{"date-parts":[[2031]]}}]"#;
    let offered = crate::home::model(HomeReadRequest {
        language: Language::English,
    })
    .library_import_extensions;
    for ending in offered {
        let text = match ending.as_str() {
            "bib" | "bibtex" | "biblatex" => BIB,
            "json" | "csljson" => JSON,
            "ris" | "txt" => RIS,
            "csv" => "type,title,author,issued\nbook,An Invented Harbour,\"Vale, Iris\",2031\n",
            "xml" => {
                "<xml><records><record><ref-type name=\"Book\">6</ref-type><contributors><authors><author>Vale, Iris</author>\
                 </authors></contributors><titles><title>An Invented Harbour</title></titles><dates><year>2031</year></dates>\
                 </record></records></xml>"
            }
            "enw" => "%0 Book\n%T An Invented Harbour\n%A Vale, Iris\n%D 2031\n",
            // `intake_attaches_pdfs_and_undo_takes_them_away` imports PDFs.
            "pdf" => continue,
            new => panic!("The import dialog offers .{new}: add a file of that kind here"),
        };
        let mut page = Page::new("");
        let file = page.path(&format!("export.{ending}"));
        std::fs::write(&file, text).unwrap();
        let found = page.files(&[&file]);
        assert_eq!(titles(&found), ["An Invented Harbour"], ".{ending}");
        page.change(ticked(&found));
        let saved = page.all().rows;
        let saved: Vec<_> = saved.iter().map(|row| [&row.title, &row.author, &row.year]).collect();
        assert_eq!(saved, [["An Invented Harbour", "Iris Vale", "2031"]], ".{ending}");
    }
}

#[test]
fn refresh_finds_selected_works_that_moved_to_another_page() {
    let mut page = Page::new("@book{a,title={A}}\n@book{z,title={Z}}");
    let chosen = page.all().rows.into_iter().map(|r| r.item).collect::<Vec<_>>();
    let extra: String = (0..301).map(|i| format!("@book{{b{i},title={{B{i}}}}}\n")).collect();
    std::fs::write(page.path("library.bib"), page.text() + "\n" + &extra).unwrap();
    page.overview();
    let query = HomeLibraryQuery {
        sort: Some(HomeLibrarySort::Title),
        ..Default::default()
    };
    let view = page.browse(query, false, Some(chosen)).unwrap();
    assert_eq!(view.positions, [0, 302]);
    assert_eq!(view.selection.len(), 2);
    let query = HomeLibraryQuery {
        query: "B300".into(),
        ..Default::default()
    };
    let singleton = page.browse(query, true, None).unwrap();
    assert_eq!(singleton.selected.unwrap().item, singleton.selection[0]);
}

#[test]
fn select_all_crosses_page_boundaries_and_never_silently_truncates() {
    let bib: String = (0..=SELECTION_LIMIT)
        .map(|i| {
            let year = if i <= PAGE_ROWS { 2020 } else { 2021 };
            format!("@book{{sky{i},title={{Sky {i}}},year={{{year}}}}}\n")
        })
        .collect();
    let mut page = Page::new(&bib);
    let query = HomeLibraryQuery {
        offset: PAGE_ROWS,
        year: Some("2020".into()),
        ..Default::default()
    };
    let view = page.browse(query, true, None).unwrap();
    assert_eq!(view.query.offset, 0);
    assert!(view.limit.is_none());
    assert_eq!(view.selection.len(), PAGE_ROWS + 1);
    let shown: Vec<_> = view.rows.into_iter().map(|row| row.item).collect();
    assert_eq!(shown, view.selection, "the list shows every reference Select All chose");
    let list = page.all();
    assert_eq!(list.total, SELECTION_LIMIT + 1);
    assert!(list.limit.unwrap().contains("references"));
    assert!(page.browse(Default::default(), true, None).is_err());
}

#[test]
fn a_new_reference_goes_into_the_file_and_undo_takes_it_out() {
    let before = "@book{moon,\n  title = {Invented moon},\n}\n";
    let mut page = Page::new(before);
    let mut d = draft(&[
        ("title", "Invented Atlas"),
        ("issued", "2024-02"),
        ("DOI", "10.1234/atlas"),
        ("URL", "https://example.org/atlas"),
    ]);
    d.people = [
        RecordName::Person {
            family: "Vale".into(),
            given: "Ada".into(),
        },
        RecordName::Organization {
            name: "Harbor; Union".into(),
        },
    ]
    .into_iter()
    .map(|name| RecordPerson {
        role: RecordRole::Author,
        name,
    })
    .collect();
    let HomeResult::LibraryChanged { items, undo, .. } = page.change(page.manual(d)) else {
        panic!()
    };
    let view = page.read(HomeLibraryQuery {
        selected: items.into_iter().next(),
        ..Default::default()
    });
    assert_eq!(view.total, 2);
    assert!(view.undo.unwrap().change == undo.unwrap().change);
    let row = view.selected.unwrap();
    assert_eq!(row.title, "Invented Atlas");
    assert_eq!(row.details.iter().filter(|row| row.link.is_some()).count(), 2);
    let record = page.record(&row.key);
    assert_eq!(record.csl["issued"], json!({"date-parts":[[2024,2]]}));
    assert_eq!(record.csl["author"][1], json!({"literal":"Harbor; Union"}));
    assert!(page.text().starts_with(before));
    page.take_back();
    assert_eq!(page.text(), before);
    let view = page.all();
    assert!(view.total == 1 && view.undo.is_none());
}

/// Undo finds the entry in the file by its key and fingerprint, so no words are kept.
#[test]
fn an_addition_can_be_undone_while_citation_history_is_off() {
    let before = "@book{moon,\n  title = {Invented moon},\n}\n";
    let page = Page::new(before);
    page.settings(json!({"recent_citations": false}));
    page.save(draft(&[("title", "Invented reeds"), ("citation-key", "reeds")]));
    let book = page.work.settings.with_file_name("logbook");
    for entry in std::fs::read_dir(book).unwrap() {
        let kept = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!kept.contains("Invented reeds"), "{kept}");
    }
    let mut page = Page::open(page.dir);
    let added = page.text();
    // Someone who cites it, and someone who edited it, keep it.
    std::fs::write(page.path("paper.md"), "As shown [@reeds].\n").unwrap();
    let undo = page.all().undo.unwrap();
    assert!(
        page.try_change(Undo {
            change: undo.change.clone()
        })
        .is_err()
    );
    assert_eq!(page.text(), added);
    std::fs::remove_file(page.path("paper.md")).unwrap();
    std::fs::write(page.path("library.bib"), added.replace("reeds}", "sedges}")).unwrap();
    assert!(page.try_change(Undo { change: undo.change }).is_err());
    std::fs::write(page.path("library.bib"), &added).unwrap();
    crate::recents::clear_disabled(&page.work.settings).unwrap();
    page.take_back();
    assert_eq!(page.text(), before);
    assert!(page.all().undo.is_none());
}

/// What someone wrote since is theirs, and Undo is refused rather than guessed.
#[test]
fn undo_leaves_what_was_edited_since() {
    let mut page = Page::new("");
    page.save(draft(&[("title", "Invented reeds"), ("citation-key", "reeds")]));
    let undo = page.all().undo.unwrap();
    let edited = page.text().replace("Invented reeds", "Invented sedges");
    std::fs::write(page.path("library.bib"), &edited).unwrap();
    assert_eq!(page.all().undo.as_ref(), Some(&undo));
    let why = page
        .try_change(Undo {
            change: undo.change.clone(),
        })
        .err()
        .expect("an edited entry stays");
    assert!(why.contains("reeds") && why.contains("changed"), "{why}");
    assert_eq!(page.all().undo, Some(undo));
    assert_eq!(page.text(), edited);
}

#[test]
fn undo_never_treats_an_ordinary_add_in_another_library_as_a_project_addition() {
    let mut page = Page::new("");
    page.save(draft(&[("title", "Invented tide")]));
    let change = page.all().undo.unwrap().change;
    let before = page.text();
    let other = page.path("other.bib");
    std::fs::write(&other, "").unwrap();
    page.settings(json!({
        "schema_version": 2,
        "library": {"bibtex": other},
        "writings": [{"name":"Thesis", "format":"pandoc", "bibliography":page.path("library.bib")}]
    }));
    let mut reopened = Page::open(page.dir);
    assert!(reopened.all().undo.is_none());
    assert!(reopened.try_change(Undo { change }).is_err());
    assert_eq!(reopened.text(), before);
}

#[test]
fn undo_takes_back_the_change_it_names_and_no_newer_one() {
    let mut page = Page::new("");
    page.save(draft(&[("title", "Invented tide")]));
    let first = page.all().undo.unwrap();
    assert!(first.label.contains("library"));
    let undo = Undo { change: first.change };
    assert_eq!(page.all().total, 1);
    page.save(draft(&[("title", "Invented shore")]));
    assert!(page.try_change(undo).is_err());
    assert_eq!(page.all().total, 2);
    page.take_back();
    assert_eq!(page.all().rows[0].title, "Invented tide");
}

#[test]
fn undo_steps_back_through_every_addition_the_newest_first() {
    let mut page = Page::new("");
    let titles = ["Invented tide", "Invented shore", "Invented reef"];
    for title in titles {
        page.save(draft(&[("title", title)]));
    }
    // The list is in the profile, not in the window.
    page.session = crate::home::Session::default();
    page.overview();
    for left in (0..titles.len()).rev() {
        page.take_back();
        assert_eq!(page.all().total, left);
    }
    assert!(page.all().undo.is_none());
    assert_eq!(page.text(), "");
}

#[test]
fn a_changed_entry_does_not_replace_its_undo_with_an_older_one() {
    let mut page = Page::new("");
    page.save(draft(&[("title", "Invented tide")]));
    let first = page.all().undo.unwrap();
    page.save(draft(&[("title", "Invented shore")]));
    let last = page.all().undo.unwrap();
    let saved = page.text();
    let edited = saved.replace("Invented shore", "Invented coast");
    std::fs::write(page.path("library.bib"), &edited).unwrap();
    assert_eq!(page.all().undo.unwrap().change, last.change);
    assert!(
        page.try_change(Undo {
            change: first.change.clone()
        })
        .is_err()
    );
    assert!(page.try_change(Undo { change: last.change }).is_err());
    assert_eq!(page.text(), edited);
    std::fs::write(page.path("library.bib"), saved).unwrap();
    page.take_back();
    assert_eq!(page.all().undo.unwrap().change, first.change);
    page.take_back();
    assert_eq!(page.text(), "");
    assert!(page.all().undo.is_none());
}

#[test]
fn a_refused_undo_works_once_the_text_is_back() {
    let mut page = Page::new("");
    page.save(draft(&[("title", "Invented tide")]));
    let saved = page.text();
    let change = page.all().undo.unwrap().change;
    std::fs::write(page.path("library.bib"), saved.replace("tide", "coast")).unwrap();
    assert_eq!(page.all().undo.unwrap().change, change);
    assert!(page.try_change(Undo { change: change.clone() }).is_err());
    assert_eq!(page.all().undo.unwrap().change, change);
    std::fs::write(page.path("library.bib"), saved).unwrap();
    page.take_back();
    assert_eq!(page.text(), "");
}

#[test]
fn the_form_names_every_problem_and_gives_back_what_was_typed() {
    let mut page = Page::new("");
    let mut d = draft(&[
        ("title", " "),
        ("issued", "2025-02-29"),
        ("DOI", "missing prefix"),
        ("publisher", "Reed"),
    ]);
    d.people.push(RecordPerson {
        role: RecordRole::Editor,
        name: RecordName::Organization { name: String::new() },
    });
    let failed = page.rejected(d.clone());
    assert_eq!(failed.fields.iter().filter(|f| f.problem.is_some()).count(), 3);
    assert!(failed.people[0].problem.is_some());
    assert_eq!(json!(typed(&failed)), json!(d));
    assert_eq!(page.text(), "");
    let mut fixed = typed(&failed);
    set(&mut fixed, "title", "Invented lantern");
    set(&mut fixed, "issued", "2024-02");
    set(&mut fixed, "DOI", "10.1234/lantern");
    fixed.people[0].name = RecordName::Organization {
        name: "Lantern Group".into(),
    };
    page.save(fixed);
    let item = page.all().rows.remove(0).item;
    let details = page.details(item).details;
    assert!(
        details
            .iter()
            .any(|row| row.label == "Editor" && row.value == "Lantern Group")
    );
}

#[test]
fn type_changes_keep_text_and_a_taken_key_is_named() {
    let page = Page::new("@book{river,title={Invented river}}");
    let mut d = draft(&[
        ("title", "Typed title"),
        ("issue", " 04 "),
        ("issued", "in press"),
        ("citation-key", "RIVER"),
    ]);
    assert_eq!(d.item_type, "article-journal");
    let before = json!(d);
    for kind in ["book", "article-journal"] {
        d.item_type = kind.into();
        let changed = form(Some(d));
        let issue = changed.fields.iter().find(|f| f.id == "issue").unwrap();
        assert_eq!(issue.visible, kind == "article-journal");
        d = typed(&changed);
    }
    assert_eq!(json!(d), before);
    let failed = page.rejected(d);
    let key = failed.fields.iter().find(|f| f.id == "citation-key").unwrap();
    assert!(key.problem.is_some());
    let mut fixed = typed(&failed);
    set(&mut fixed, "citation-key", "atlas");
    page.save(fixed);
    assert_eq!(field(&page.record("atlas"), "title"), "Typed title");
}

/// A work that is there is not added a second time.
#[test]
fn a_reference_the_file_has_is_not_typed_in_again() {
    let page = Page::new("@book{river,title={Invented river},doi={10.5555/river}}");
    let before = page.text();
    let failed = page.rejected(draft(&[("title", "Invented stream"), ("DOI", "10.5555/river")]));
    assert!(failed.problem.is_some());
    assert_eq!(page.text(), before);
}

#[test]
fn library_rows_show_the_pickers_entry_warning() {
    let mut page =
        Page::new("@book{a,title={Invented Shore}}\n@book{b,title={Invented Bay}}\n@book{broken,title={Unclosed\n");
    assert_eq!(page.all().matches, "2 references · 1 entry to check");
}

#[test]
fn the_library_says_how_many_entries_it_left_out() {
    let lantern = "@book{lantern,title={Invented Lantern}}";
    let mut page = Page::new(&format!(
        "{lantern}\n@book{{lantern,title={{Another}}}}\n{lantern}\n@book{{tide,title={{Invented Tide}}}}"
    ));
    let overview = page.overview();
    assert_eq!(overview.problem, None);
    let expected = [("home-library-references", 2), ("home-library-unread", 1)];
    let expected = expected.map(|(id, count)| page.work.words.counted(id, &[("count", count)]));
    assert_eq!(overview.references, Some(expected.join(" · ")));
}

/// The window lists a thousand works. One more row stands for the others.
#[test]
fn intake_saves_a_whole_library_and_knows_it_the_second_time() {
    let mut page = Page::new("");
    let path = page.path("whole.bib");
    let mut text: String = (0..2599)
        .map(|i| format!("@book{{k{i},title={{Invented volume {i}}},year=1999,doi={{10.5555/{i}}}}}\n"))
        .collect();
    // Another work under a key the file already used is a row like any other.
    text += "@book{k7,title={Invented appendix},year=2001,doi={10.5555/appendix}}";
    std::fs::write(&path, text).unwrap();
    let open = page.files(&[&path]);
    assert_eq!(open.rows.len(), 1001);
    let words = page.work.words;
    assert_eq!(open.rows[0].heading, words.get("intake-new"));
    assert_eq!(open.rows.iter().map(|row| row.weight).sum::<usize>(), 2600);
    assert_eq!(open.message.as_ref().unwrap().matches("whole.bib").count(), 1);
    assert!(!open.message.as_ref().unwrap().contains("Couldn’t read"));
    let rest = open.rows.last().unwrap();
    assert_eq!(rest.weight, 1600);
    assert_eq!(rest.title, words.counted("intake-rest", &[("count", 1600)]));
    assert!(matches!(
        page.change(ticked(&open)),
        HomeResult::LibraryChanged {
            items,
            problem: false,
            ..
        } if items.is_empty()
    ));
    assert_eq!(page.all().total, 2600);

    let again = page.files(&[&path]);
    assert!(
        again
            .rows
            .iter()
            .all(|row| row.state == State::Blocked && row.weight == 0)
    );
    assert!(!again.rows[0].comparison.is_empty());
    // Neither the row for the rest nor a hidden one can be picked then.
    for row in [0, 1000, 1001] {
        assert!(page.try_change(pick(&again, &[row])).is_err());
    }
    // Only what the person ticks is saved.
    let one = "@book{k9999,title={Invented last volume},year=1999}";
    std::fs::write(&path, std::fs::read_to_string(&path).unwrap() + one).unwrap();
    page.change(ticked(&page.files(&[&path])));
    assert_eq!(page.all().total, 2601);
}

#[test]
fn the_rest_never_includes_an_unlisted_decision() {
    let held: String = (0..1001)
        .map(|i| format!("@book{{h{i},title={{Invented tide {i}}}}}\n"))
        .collect();
    let mut page = Page::new(&held);
    let mut incoming: String = (0..1001)
        .map(|i| format!("@book{{n{i},title={{Invented tide {i}}},year=2021}}\n"))
        .collect();
    incoming.push_str("@book{only,title={Invented harbour}}");
    let path = page.path("editions.bib");
    std::fs::write(&path, incoming).unwrap();
    let review = page.files(&[&path]);
    assert_eq!(review.rows.last().unwrap().weight, 1);
    match page.change(ticked(&review)) {
        HomeResult::LibraryChanged { problem: false, .. } => {}
        HomeResult::Card { card } => panic!("the review reopened: {:?}", card.message),
        _ => panic!("the addition did not finish"),
    }
    assert_eq!(page.all().total, 1002);
    assert_eq!(page.record("only").summary().title.as_deref(), Some("Invented harbour"));
}

/// Two papers can share a title, authors and year. The DOI says which is meant.
#[test]
fn intake_finds_a_work_by_its_doi_before_its_title() {
    let page = Page::new(
        "@book{k1,title={Invented tides},year=2020,doi={10.5555/tide.1}}\n\
         @book{k2,title={Invented tides},year=2020,doi={10.5555/tide.2}}",
    );
    let entry = |n: u8| format!("@book{{n{n},title={{Invented tides}},year=2020,doi={{10.5555/tide.{n}}}}}");
    assert!(page.pasted(&entry(2)).rows[0].state == State::Blocked);
    assert!(page.pasted(&entry(3)).rows[0].state == State::Ticked);
}

/// A saved book without a year can be either edition. Only the person knows.
#[test]
fn intake_lets_the_person_add_an_edition_of_a_saved_book() {
    let mut page = Page::new("@book{k,title={Invented tides}}");
    let editions = "@book{a,title={Invented tides},year=2020}\n@book{b,title={Invented tides},year=2021}";
    let open = page.pasted(editions);
    assert_eq!(open.rows.len(), 2);
    assert!(open.rows.iter().all(|row| row.state == State::Unticked));
    assert!(
        open.rows
            .iter()
            .all(|row| row.comparison.iter().any(|field| field.value == "k"))
    );
    assert_eq!(open.rows[0].heading, "Needs review");
    assert!(open.rows[1].heading.is_empty());
    page.change(pick(&open, &[1]));
    assert_eq!(page.all().total, 2);
    assert_eq!(page.key("Invented tides").len(), 1);
}

/// The first of two to state a key keeps it, and a key Ibis makes up is never
/// one that a later work states.
#[test]
fn intake_gives_no_work_a_key_that_another_one_states() {
    let mut page = Page::new("@book{x,title={Invented moss}}");
    let entries = [
        ("k", "Invented hills"),
        ("k", "Reeds"),
        ("reeds", "Invented lakes"),
        ("X", "Invented dunes"),
    ];
    let paths: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(i, (key, title))| {
            let path = page.path(&format!("{i}.bib"));
            std::fs::write(&path, format!("@book{{{key},title={{{title}}}}}")).unwrap();
            path
        })
        .collect();
    let open = page.files(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>());
    page.change(ticked(&open));
    assert_eq!(page.key("Invented hills"), "k");
    assert_eq!(page.key("Invented lakes"), "reeds");
    assert_ne!(page.key("Reeds"), "reeds");
    assert_ne!(page.key("Invented dunes").to_lowercase(), "x");
    assert_eq!(page.all().total, 5);
}

/// A key the review showed as free can be used elsewhere before Save.
#[test]
fn intake_is_read_again_when_its_key_was_taken_since() {
    let mut page = Page::new("");
    let open = page.pasted("@book{k,title={Invented reeds}}");
    page.save(draft(&[("title", "Invented hills"), ("citation-key", "k")]));
    let again = page.review(ticked(&open));
    let taken = page.work.words.get("intake-key");
    assert!(again.rows[0].reason.contains(&taken), "{}", json!(again.rows));
    page.change(ticked(&again));
    assert_eq!(page.all().total, 2);
}

/// Works left out with the row for the rest stay out once they are listed.
#[test]
fn intake_keeps_the_rest_left_out_when_it_is_read_again() {
    let page = Page::new("");
    let path = page.path("whole.bib");
    let entries = |from: usize| -> String {
        (from..1002)
            .map(|i| format!("@book{{k{i},title={{Invented volume {i}}}}}\n"))
            .collect()
    };
    std::fs::write(&path, entries(0)).unwrap();
    let open = page.files(&[&path]);
    let without_rest: Vec<_> = (0..1000).collect();
    std::fs::write(&path, entries(1)).unwrap();
    let again = page.review(pick(&open, &without_rest));
    assert_eq!(again.rows.len(), 1001);
    let left_out = |index: usize| again.rows[index].state == State::Unticked;
    assert!(!left_out(998) && left_out(999) && left_out(1000));
}

/// The row for the rest only counts them, so Look Up sends nothing of theirs.
#[test]
fn look_up_sends_nothing_of_a_work_that_has_no_row() {
    for (listed, sent) in [(1, true), (1000, false)] {
        let mut page = Page::new("");
        let server = crate::online::tests::Server::new();
        page.work.engine.online_test_http = Some(Arc::new(server.http()));
        page.settings(json!({"online_actions":true,"online_services":["crossref"]}));
        read_papers(page.dir.path(), &mut page.work);
        let list = page.path("whole.bib");
        let entries: String = (0..listed)
            .map(|i| format!("@book{{k{i},title={{Invented volume {i}}}}}\n"))
            .collect();
        std::fs::write(&list, entries).unwrap();
        let pdf = PathBuf::from(paper(page.dir.path(), "moon", "Invented moon", "10.5555/moon"));
        let open = page.files(&[&list, &pdf]);
        assert!(open.look_up.is_some());
        page.look_up(&open, &(0..open.rows.len()).collect::<Vec<_>>());
        let requests = server.requests.lock().unwrap();
        assert_eq!(
            requests.iter().any(|request| request.line.contains("moon")),
            sent,
            "{listed}"
        );
    }
}

/// Two chapters of one book share its ISBN, and even their title.
#[test]
fn intake_keeps_two_chapters_of_one_book_apart() {
    let chapter = |n: u8| {
        format!(
            "@incollection{{c{n},title={{Introduction}},year=2020,isbn={{9780306406157}},doi={{10.5555/part.{n}}}}}"
        )
    };
    let page = Page::new(&chapter(1));
    let other = page.pasted(&chapter(2));
    assert!(other.rows[0].state == State::Unticked, "{}", json!(other.rows));
    let both = page.pasted(&format!("{}\n{}", chapter(2), chapter(3)));
    assert_eq!(both.rows.len(), 2);
}

#[test]
fn intake_says_on_the_reference_that_its_pdf_is_missing() {
    let page = Page::new("");
    let file = page.path("two.bib");
    std::fs::write(
        &file,
        "@book{a,title={Invented lake},year=2020,file={gone.pdf}}\n@book{b,title={Invented reeds},year=2021}",
    )
    .unwrap();
    let review = page.files(&[&file]);
    let said = json!(review).to_string();
    assert_eq!(review.rows.len(), 2, "{said}");
    assert!(review.rows.iter().all(|row| row.state == State::Ticked), "{said}");
    assert!(review.rows[0].reason.contains("PDF"), "{said}");
    let message = review.message.unwrap();
    assert!(!message.contains("read: 0") && message.contains("open: 1"), "{message}");
}

#[test]
fn intake_recognizes_the_attached_file_even_under_another_name() {
    let mut page = Page::new("@book{moon,title={Invented moon},file={moon.pdf}}\n");
    page.settings(json!({"online_actions":false}));
    read_papers(page.dir.path(), &mut page.work);
    let original = PathBuf::from(paper(page.dir.path(), "moon", "Other metadata", "10.5555/moon"));
    let other = page.path("copy.pdf");
    std::fs::copy(&original, &other).unwrap();
    for path in [original, other] {
        let review = page.files(&[&path]);
        let row = &review.rows[0];
        assert!(row.state == State::Unticked);
        assert!(row.reason.contains("Invented moon"), "{}", row.reason);
        assert_eq!(row.existing.as_ref(), Some(&page.record("moon").id));
        if path == page.path("copy.pdf") {
            assert!(
                matches!(page.change(pick(&review, &[0])), HomeResult::LibraryChanged { .. }),
                "{}",
                page.text()
            );
            assert_eq!(page.all().total, 2);
        }
    }
}

/// Undo removes the entries and leaves their PDFs beside the library.
#[test]
#[cfg(unix)]
fn intake_attaches_pdfs_and_undo_takes_them_away() {
    let mut page = Page::new("@book{moon,title={Invented moon},file={papers/moon.pdf}}\n");
    let before = page.text();
    std::fs::create_dir(page.path("papers")).unwrap();
    std::fs::write(page.path("papers/moon.pdf"), b"%PDF-1.4\nmoon").unwrap();
    let incoming = page.path("incoming");
    std::fs::create_dir(&incoming).unwrap();
    read_papers(page.dir.path(), &mut page.work);
    let papers = ["tide", "reef"].map(|name| {
        let title = format!("Invented {name}");
        PathBuf::from(paper(&incoming, name, &title, &format!("10.5555/{name}")))
    });
    let beside = page.path("papers");
    let kept = || -> BTreeSet<_> {
        let files = std::fs::read_dir(&beside).unwrap();
        files.map(|file| std::fs::read(file.unwrap().path()).unwrap()).collect()
    };
    let old = kept();
    let open = page.files(&[&incoming]);
    assert_eq!(open.rows.len(), 2, "{}", json!(open.rows));
    page.change(ticked(&open));
    let view = page.all();
    assert_eq!(view.total, 3);
    assert!(view.rows.iter().all(|row| row.has_pdf), "{}", page.text());
    let new: BTreeSet<_> = papers.iter().map(|path| std::fs::read(path).unwrap()).collect();
    assert_eq!(kept(), &old | &new);
    // Undo leaves the PDFs and says where, and the next try names the same ones.
    let undo = page.all().undo.unwrap();
    let HomeResult::LibraryChanged { message, .. } = page.change(Undo { change: undo.change }) else {
        panic!("expected the undo")
    };
    assert_eq!(
        crate::catalogue::unmarked(&message),
        "Addition undone. 2 PDFs stay in the folder papers."
    );
    assert_eq!(page.text(), before);
    assert_eq!(kept(), &old | &new);
    let files = || std::fs::read_dir(&beside).unwrap().count();
    let count = files();
    let open = page.files(&[&incoming]);
    page.change(ticked(&open));
    assert_eq!((page.all().total, files()), (3, count));
    assert!(papers.iter().all(|path| path.exists()));
}

/// Such as a list that another program holds open on Windows.
#[test]
fn an_undo_that_could_not_run_is_offered_again() {
    let mut page = Page::new("@book{moon,title={Invented moon}}\n");
    let incoming = page.path("incoming");
    std::fs::create_dir(&incoming).unwrap();
    std::fs::write(incoming.join("reef.bib"), "@book{reef,title={Invented reef}}\n").unwrap();
    let open = page.files(&[&incoming.join("reef.bib")]);
    page.change(ticked(&open));
    let change = page.all().undo.unwrap().change;
    let other = page.path("second-name");
    std::fs::hard_link(page.path("library.bib"), &other).unwrap();
    let HomeResult::LibraryChanged { undo, problem, .. } = page.change(Undo { change: change.clone() }) else {
        panic!("expected the refusal")
    };
    assert!(problem && undo.is_some_and(|undo| undo.change == change));
    assert!(page.text().contains("reef"));
    std::fs::remove_file(other).unwrap();
    page.change(Undo { change });
    assert!(!page.text().contains("reef"));
}

#[test]
fn intake_mixes_sources_reviews_without_writing_and_undoes_once() {
    let mut page = Page::new("@book{moon,title={Invented moon}}\n");
    let before = page.text();
    let folder = page.path("incoming");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(
        folder.join("a.bib"),
        "@book{one,title={Invented delta},year=2026}\n@book{two,title={Invented lake}}",
    )
    .unwrap();
    std::fs::write(folder.join("b.ris"), "TY  - JOUR\nTI  - Invented sky\nER  - \n").unwrap();
    std::fs::write(folder.join("c.json"), "broken").unwrap();
    std::fs::write(
        folder.join("d.enw"),
        "%0 Book\n%T Invented plain\n%A Marsh, Lee\n%D 2026\n%X Invented summary\n%K reeds\n\n",
    )
    .unwrap();
    let proposed = |page: &Page| {
        page.review(ReadIntake {
            paths: vec![folder.display().to_string()],
            text: "@book{third,title={Invented delta},publisher={Reed},year=2024}".into(),
        })
    };
    let first = proposed(&page);
    assert_eq!(first.rows.len(), 6, "{}", json!(first.rows));
    assert!(first.rows[5].state == State::Blocked);
    assert!(crate::catalogue::unmarked(&first.message.unwrap()).contains("5 new"));
    assert_eq!(page.text(), before);
    let HomeResult::LibraryChanged { message, items, .. } = page.change(ticked(&proposed(&page))) else {
        panic!()
    };
    assert_eq!(items.len(), 5);
    assert_eq!(message, page.work.words.counted("claim-intake", &[("count", 5)]));
    let view = page.all();
    assert_eq!(view.total, 6);
    let key = page.key("Invented plain");
    let plain = page.record(&key);
    assert_eq!(field(&plain, "abstract"), "Invented summary");
    // Alike by title, nothing is ticked for the person.
    let again = proposed(&page);
    assert!(again.rows.iter().all(|row| row.state != State::Ticked));
    page.take_back();
    assert_eq!(page.text(), before);
}

#[test]
fn intake_reads_one_work_once_and_keeps_two_that_disagree_apart() {
    let mut page = Page::new("");
    // The undated entry matches both dated ones, which are two works.
    let text = "@book{a,title={Invented tides}}\n@book{b,title={Invented tides},year=2020}\n\
        @book{c,title={Invented tides},year=2021}\n@book{d,title={Invented tides},year=2021,publisher={Reed}}";
    let all = page.pasted(text);
    assert_eq!(titles(&all), ["Invented tides", "Invented tides"]);
    assert!(all.rows.iter().all(|row| row.state == State::Ticked));
    page.change(ticked(&all));
    let years: BTreeSet<_> = page.all().rows.into_iter().map(|row| row.year).collect();
    assert_eq!(years.len(), 2);

    // Neither conflicting paper can disappear behind the last checkbox.
    let mut entries: String = (0..999)
        .map(|i| format!("@book{{b{i},title={{Invented ordinary {i}}}}}\n"))
        .collect();
    entries.push_str(
        "@article{e,title={Invented Shores},eprinttype={arxiv},eprint={2301.12345}}\n\
         @article{f,title={Invented Harbors},eprinttype={arxiv},eprint={2301.12345}}",
    );
    let file = page.path("pair.bib");
    std::fs::write(&file, entries).unwrap();
    let twice = page.files(&[&file]);
    assert_eq!(&titles(&twice)[..2], ["Invented Shores", "Invented Harbors"]);
    assert!(twice.rows[..2].iter().all(|row| row.state == State::Unticked));
    assert_eq!(twice.rows.last().unwrap().weight, 1);
    page.change(pick(&twice, &[1]));
    assert_eq!(page.all().total, 3);
    // The number is kept as the page it names.
    assert_eq!(field(&page.record("f"), "URL"), "https://arxiv.org/abs/2301.12345");
}

#[test]
fn intake_keeps_a_review_when_something_else_changes() {
    let mut page = Page::new("@book{reed,title={Invented reeds},doi={10.5555/reeds}}\n");
    let open = page.pasted("@book{reed,title={Invented sedges}}");
    assert!(open.rows[0].reason.contains(&page.work.words.get("intake-key")));
    // Someone else adds an entry in the meantime, in any program.
    let more = page.text() + "@book{x,title={Invented rushes}}\n";
    std::fs::write(page.path("library.bib"), more).unwrap();
    page.change(ticked(&open));
    assert_eq!(page.all().total, 3);

    // The very work the review would add does ask again.
    let open = page.pasted("@book{y,title={Invented marsh},doi={10.5555/marsh}}");
    let more = page.text() + "@book{z,title={Invented marsh},doi={10.5555/marsh}}\n";
    std::fs::write(page.path("library.bib"), more).unwrap();
    let again = page.review(ticked(&open));
    assert!(again.message.is_some());
    assert_eq!(page.text().matches("10.5555/marsh").count(), 1);
}

#[test]
fn replacing_the_edition_requires_another_decision() {
    let page = Page::new("@book{old,title={Invented tides},publisher={Reed}}");
    let review = page.pasted("@book{new,title={Invented tides},year=2022}");
    let replacement = "@book{old,title={Invented tides},publisher={Rush}}";
    std::fs::write(page.path("library.bib"), replacement).unwrap();
    let again = page.review(pick(&review, &[0]));
    assert_eq!(page.text(), replacement);
    assert!(again.rows[0].state == State::Unticked);
}

/// A file that needs mending first takes nothing, and says so.
#[test]
fn nothing_is_added_to_a_file_that_cannot_be_read_whole() {
    let page = Page::new("@book{reed,title={Invented reeds}}\n");
    let open = page.pasted("@book{sedge,title={Invented sedges}}");
    let broken = page.text() + "@book{x,title={Invented rushes}\n";
    std::fs::write(page.path("library.bib"), &broken).unwrap();
    assert!(page.try_change(ticked(&open)).is_err());
    assert_eq!(page.text(), broken);
}

#[test]
fn intake_offers_both_papers_under_one_key_and_gives_the_second_its_own() {
    let mut page = Page::new("");
    let path = page.path("refs.bib");
    let text = "@book{reed,title={Invented reeds},year=2024} @book{reed,title={Invented sedges},year=2025}\n\
                @book{reed,title={Invented reeds},year=2024}\n@book{reed,title={Invented";
    std::fs::write(&path, text).unwrap();
    let open = page.files(&[&path]);
    let offered: Vec<_> = open.rows.iter().filter(|row| row.state == State::Ticked).collect();
    let names: Vec<_> = offered.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(names, ["Invented reeds", "Invented sedges"]);
    let new_key = page.work.words.get("intake-key");
    assert!(!offered[0].reason.contains(&new_key) && offered[1].reason.contains(&new_key));
    page.change(ticked(&open));
    assert_eq!(page.key("Invented reeds"), "reed");
    assert_ne!(page.key("Invented sedges"), "reed");
}

#[test]
fn intake_changed_file_saves_nothing_then_refreshes() {
    let mut page = Page::new("");
    let paths = ["a.bib", "b.bib"].map(|file| page.path(file));
    for (i, path) in paths.iter().enumerate() {
        std::fs::write(path, format!("@book{{k{i},title={{Invented {i}}}}}")).unwrap();
    }
    let review = page.files(&[&paths[0], &paths[1]]);
    std::fs::write(&paths[1], "@book{k1,title={Invented 2}}").unwrap();
    let save = |review: &Review| pick(review, &[0, 1]);
    let review = page.review(save(&review));
    assert!(review.message.is_some());
    assert_eq!(review.rows[1].title, "Invented 2");
    assert_eq!(page.text(), "");
    page.change(save(&review));
    assert_eq!(page.all().total, 2);
    page.take_back();
    assert_eq!(page.text(), "");
}

#[test]
#[cfg(unix)]
fn intake_follows_a_link_once() {
    use std::os::unix::fs::symlink;
    let page = Page::new("");
    let (real, other) = (page.path("real.bib"), page.path("other.bib"));
    std::fs::write(&real, "@book{a,title={Invented reeds}}").unwrap();
    std::fs::write(&other, "@book{b,title={Invented moss}}").unwrap();
    std::fs::write(page.path("notes.txt"), "Invented notes").unwrap();
    let (link, wrong) = (page.path("link.bib"), page.path("wrong.bib"));
    symlink(&real, &link).unwrap();
    symlink(page.path("notes.txt"), &wrong).unwrap();
    let first = page.files(&[&link, &wrong]);
    assert_eq!(titles(&first), ["Invented reeds", "wrong.bib"]);
    assert!(first.rows[1].state == State::Blocked);

    // The link leads elsewhere now, but the review stays with the first file.
    std::fs::remove_file(&link).unwrap();
    symlink(&other, &link).unwrap();
    std::fs::write(&real, "@book{a,title={Invented reeds again}}").unwrap();
    let again = page.review(ticked(&first));
    assert_eq!(titles(&again), ["Invented reeds again", "wrong.bib"]);
}

#[test]
fn intake_keeps_every_decision_when_it_is_read_again() {
    let page = Page::new("@book{reed,title={Invented reeds}}");
    let file = page.path("more.bib");
    let entries =
        "@book{a,title={Invented reeds},year=2026}\n@book{b,title={Invented tides}}\n@book{c,title={Invented lakes}}";
    std::fs::write(&file, entries).unwrap();
    let open = page.files(&[&file]);
    assert_eq!(titles(&open), ["Invented reeds", "Invented tides", "Invented lakes"]);
    assert!(open.rows[0].state == State::Unticked);
    // The first ticked by hand, the second left out.
    std::fs::write(&file, format!("{entries}\n@book{{d,title={{Invented hills}}}}")).unwrap();
    let again = page.review(pick(&open, &[0, 2]));
    let states: Vec<_> = again
        .rows
        .iter()
        .map(|row| (row.title.as_str(), row.state == State::Ticked))
        .collect();
    assert_eq!(
        states,
        [
            ("Invented reeds", true),
            ("Invented tides", false),
            ("Invented lakes", true),
            ("Invented hills", true)
        ]
    );
}

/// Answers a DOI and finds nothing else, and tells every request it got.
fn catalogue() -> (crate::online::http::Http, std::sync::mpsc::Receiver<String>) {
    use std::io::{BufRead, BufReader, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    let (asked, requests) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(&stream).lines().map_while(std::result::Result::ok);
            let request: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
            let found = request[0].contains("reeds");
            if asked.send(request[0].clone()).is_err() {
                return;
            }
            let body = r#"{"DOI":"10.5555/reeds","type":"book","title":"Invented reeds"}"#;
            let (status, body) = if found { ("200 OK", body) } else { ("404 Not Found", "") };
            let length = body.len();
            let reply = format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}");
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (crate::online::http::Http::local(url.parse().unwrap()), requests)
}

/// A stand-in for `ibis __extract-pdf`: each [`paper`] holds its own answer.
fn read_papers(dir: &Path, work: &mut Work) {
    #[cfg(unix)]
    let program = {
        use std::os::unix::fs::PermissionsExt;
        let program = dir.join("invented-ibis");
        std::fs::write(&program, "#!/bin/sh\ngrep -a '^{'\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        program
    };
    #[cfg(windows)]
    let program = {
        let program = dir.join("invented-ibis.cmd");
        // The reader may start no other program and has no PATH: cmd reads and answers by itself.
        let script = "@setlocal enabledelayedexpansion\r\n@set /p paper=\r\n@echo(!paper:*{={!\r\n";
        std::fs::write(&program, script).unwrap();
        program
    };
    work.engine = work
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
}

fn paper(dir: &Path, name: &str, title: &str, doi: &str) -> String {
    let doi = Some(doi.to_owned());
    paper_that_says(
        dir,
        name,
        title,
        ibis_sources::pdf::Stated {
            doi,
            ..Default::default()
        },
    )
}

fn paper_that_says(dir: &Path, name: &str, title: &str, said: ibis_sources::pdf::Stated) -> String {
    use ibis_sources::pdf::{Answer, Said, Stated};
    let info = Stated {
        title: (!title.is_empty()).then(|| title.into()),
        ..said
    };
    let said = Said {
        pages: 1,
        info,
        xmp: Stated::default(),
        text: vec![],
    };
    let answer = serde_json::to_string(&Answer::Details(Box::new(said))).unwrap();
    let path = dir.join(name).with_extension("pdf");
    std::fs::write(&path, format!("%PDF-1.7\n{answer}\n")).unwrap();
    path.display().to_string()
}

/// A page's address can hold more than the page's name. A DOI goes at once, as Welcome says.
#[test]
fn a_pasted_link_shows_in_its_row_before_it_is_sent() {
    let mut page = Page::new("");
    let (http, requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref","openalex","websites"]}));
    let link = "https://example.org/tides?token=private";
    let first = page.review(ReadIntake {
        paths: vec![],
        text: format!("10.5555/reeds\n{link}"),
    });
    let asked = requests.try_iter().collect::<Vec<_>>();
    assert!(!asked.is_empty(), "the DOI goes at once");
    assert!(asked.iter().all(|line| line.contains("reeds")), "{asked:?}");
    assert!(first.look_up.is_some());
    let at = first.rows.iter().position(|row| row.title.contains(link)).unwrap();

    page.look_up(&first, &[at]);
    let asked = requests.try_iter().collect::<Vec<_>>().join("\n");
    assert!(asked.contains("tides?token=private"), "{asked}");
}

/// It can belong to another work, so the person sees it before it goes out.
#[test]
fn a_doi_printed_in_a_pdf_shows_in_its_row_before_it_is_sent() {
    use ibis_sources::pdf::{Answer as Reply, Said, Stated};
    let mut page = Page::new("");
    let (http, requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref"]}));
    read_papers(page.dir.path(), &mut page.work);
    let said = Said {
        pages: 1,
        info: Stated {
            title: Some("An invented tide".into()),
            ..Default::default()
        },
        xmp: Stated::default(),
        text: vec!["We follow https://doi.org/10.5555/reeds in this.".into()],
    };
    let path = page.dir.path().join("tide.pdf");
    let answer = serde_json::to_string(&Reply::Details(Box::new(said))).unwrap();
    std::fs::write(&path, format!("%PDF-1.7\n{answer}\n")).unwrap();

    let shown = page.files(&[&path]);
    assert_eq!(requests.try_iter().count(), 0);
    assert!(shown.look_up.is_some());
    assert!(
        shown.rows[0].reason.contains("10.5555/reeds"),
        "{}",
        shown.rows[0].reason
    );

    let found = page.look_up(&shown, &[0]);
    assert!(requests.try_iter().all(|line| line.contains("reeds")));
    assert_eq!(found.rows[0].title, "An invented tide");
    // It was another work's, and the row says so instead of only dropping it.
    assert!(found.look_up.is_none());
    let said = &found.rows[0].reason;
    assert!(said.contains("10.5555/reeds") && said.contains("belongs to"), "{said}");
}

/// Two files can be one row, whose lookup sends what both of them name.
#[test]
fn a_row_of_two_pdfs_names_every_doi_it_sends() {
    use ibis_sources::pdf::{Answer as Reply, Said, Stated};
    let mut page = Page::new("");
    let (http, requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref"]}));
    read_papers(page.dir.path(), &mut page.work);
    let paths = ["reeds", "shore"].map(|doi| {
        let said = Said {
            pages: 1,
            info: Stated {
                title: Some("An invented tide".into()),
                ..Default::default()
            },
            xmp: Stated::default(),
            text: vec![format!("We follow https://doi.org/10.5555/{doi} in this.")],
        };
        let path = page.dir.path().join(doi).with_extension("pdf");
        let answer = serde_json::to_string(&Reply::Details(Box::new(said))).unwrap();
        std::fs::write(&path, format!("%PDF-1.7\n{answer}\n")).unwrap();
        path
    });
    let shown = page.files(&[&paths[0], &paths[1]]);
    assert_eq!((shown.rows.len(), requests.try_iter().count()), (1, 0));
    let said = &shown.rows[0].reason;
    assert!(
        said.contains("10.5555/reeds") && said.contains("10.5555/shore"),
        "{said}"
    );
    page.look_up(&shown, &[0]);
    assert_eq!(
        requests
            .try_iter()
            .filter(|line| !line.contains("reeds") && !line.contains("shore"))
            .count(),
        0
    );
}

/// The rows stay as they were, or the papers would look looked up.
#[test]
fn a_lookup_that_reaches_nobody_says_so_and_can_be_pressed_again() {
    let mut page = Page::new("");
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let url = format!("http://{closed}/").parse().unwrap();
    page.work.engine.online_test_http = Some(Arc::new(crate::online::http::Http::local(url)));
    page.settings(json!({"online_actions":true,"online_services":["crossref"]}));
    read_papers(page.dir.path(), &mut page.work);
    let said = |doi: &str| ibis_sources::pdf::Stated {
        doi: Some(doi.into()),
        ..Default::default()
    };
    let paths = vec![
        paper_that_says(page.dir.path(), "tide", "An invented tide", said("10.5555/reeds")),
        paper_that_says(page.dir.path(), "shore", "An invented shore", said("10.5555/shore")),
    ];
    let shown = page.review(ReadIntake {
        paths,
        text: String::new(),
    });
    let mut review = page.look_up(&shown, &[0, 1]);
    for _ in 0..2 {
        let why = page.work.words.get("reason-online-offline");
        assert_eq!(review.message.as_deref().unwrap_or_default().matches(&why).count(), 1);
        assert_eq!(review.look_up, shown.look_up);
        assert_eq!(json!(review.rows), json!(shown.rows));
        review = page.look_up(&review, &[0, 1]);
    }
    let (http, _requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    let answered = page.look_up(&review, &[0, 1]);
    let why = page.work.words.get("reason-online-offline");
    assert!(!answered.message.unwrap_or_default().contains(&why));
}

#[test]
fn a_lookup_sends_only_the_ticked_rows() {
    let mut page = Page::new("");
    let (http, requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref","openalex","websites"]}));
    read_papers(page.dir.path(), &mut page.work);
    let papers = ["open-paper", "private-paper"].map(|name| {
        paper(
            page.dir.path(),
            name,
            &format!("An invented {name}"),
            &format!("10.5555/{name}"),
        )
    });
    let first = page.review(ReadIntake {
        paths: papers.to_vec(),
        text: "10.5555/reeds\nAn open invented finding\nA private invented finding".into(),
    });
    assert!(first.look_up.is_some());
    let asked = requests.try_iter().collect::<Vec<_>>();
    assert!(
        !asked.is_empty() && asked.iter().all(|line| line.contains("reeds")),
        "{asked:?}"
    );
    let rows = first.rows.iter().enumerate();
    let picks: Vec<_> = rows
        .filter(|(_, row)| row.title.contains("open"))
        .map(|(i, _)| i)
        .collect();
    let reeds = |review: &Review| titles(review).contains(&"Invented reeds");
    assert!(reeds(&first), "{}", json!(first.rows));
    assert_eq!((picks.len(), first.rows.len()), (2, 5));

    let again = page.look_up(&first, &picks);
    let asked = requests.try_iter().collect::<Vec<_>>().join("\n");
    assert!(asked.contains("title+has+open"), "{asked}");
    assert!(asked.contains("open-paper"), "{asked}");
    assert!(!asked.contains("private") && !asked.contains("reeds"), "{asked}");
    // What was found before stays, and what stayed here can still be asked about.
    assert!(reeds(&again) && again.look_up.is_some(), "{}", json!(again.rows));
    let left_out = again.rows.iter().filter(|row| row.state == State::Unticked);
    assert_eq!(left_out.count(), 3, "{}", json!(again.rows));
}

#[test]
fn a_lookup_sends_nothing_unticked_changed_or_alike() {
    let mut page = Page::new("");
    let (http, requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref","openalex","websites"]}));
    read_papers(page.dir.path(), &mut page.work);
    let paths = vec![
        paper(page.dir.path(), "first", "An invented pair", "10.5555/first"),
        paper(page.dir.path(), "second", "An invented pair", "10.5555/second"),
        paper(page.dir.path(), "third", "An invented third", "10.5555/third"),
    ];
    let first = page.review(ReadIntake {
        paths,
        // Its lookup failed once, before anything was ticked.
        text: "10.5555/unknown".into(),
    });
    let asked = || requests.try_iter().collect::<Vec<_>>().join("\n");
    let at_first = asked();
    assert!(
        at_first.contains("unknown") && !at_first.contains("first"),
        "{at_first}"
    );
    assert_eq!(first.look_up.as_deref(), Some("Try Again"));
    assert_eq!(first.rows.len(), 4, "{}", json!(first.rows));

    let none = page.look_up(&first, &[]);
    assert_eq!(asked(), "");
    assert!(none.look_up.is_some());

    // Two papers under one title: only the ticked one is asked about.
    let row = |review: &Review, holds: &str| {
        let holds = |row: &Row| json!(row.details).to_string().contains(holds);
        review.rows.iter().position(holds).unwrap()
    };
    let one = page.look_up(&none, &[row(&none, "10.5555/second")]);
    let sent = asked();
    assert!(sent.contains("second"), "{sent}");
    assert!(
        !["first", "third", "unknown"].iter().any(|other| sent.contains(other)),
        "{sent}"
    );

    // The person was never shown what the file holds now.
    let third = row(&one, "10.5555/third");
    paper(page.dir.path(), "third", "A private invented third", "10.5555/private");
    let changed = page.look_up(&one, &[third]);
    assert_eq!(asked(), "");
    assert!(changed.message.as_ref().is_some_and(|text| text.contains("changed")));
    assert!(changed.look_up.is_some());

    // Saving asks nothing, also when it has to show the review again.
    let private = row(&changed, "10.5555/private");
    let unknown = row(&changed, "10.5555/unknown");
    let changed = page.review(pick(&changed, &[unknown]));
    assert_eq!(page.text(), "");
    assert_eq!(asked(), "");
    paper(page.dir.path(), "third", "Another invented third", "10.5555/another");
    let again = page.review(pick(&changed, &[private]));
    assert_eq!(asked(), "");
    assert!(titles(&again).contains(&"Another invented third"));
}

#[test]
fn a_tick_stays_with_the_file_it_was_given_to() {
    let mut page = Page::new("");
    let (http, requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref","openalex","websites","arxiv"]}));
    read_papers(page.dir.path(), &mut page.work);
    // Under one title, another DOI makes another work and another journal a repeat.
    for second in ["10.5555/second", ""] {
        let said = |name: &str, doi: &str| ibis_sources::pdf::Stated {
            doi: (!doi.is_empty()).then(|| doi.into()),
            container: Some(format!("The {name} journal")),
            ..Default::default()
        };
        let paper = |name, doi| paper_that_says(page.dir.path(), name, "An invented pair", said(name, doi));
        let paths = vec![paper("first", "10.5555/first"), paper("second", second)];
        let given = ReadIntake {
            paths: paths.clone(),
            text: String::new(),
        };
        let shown = page.review(given);
        assert_eq!(shown.rows.len(), 2, "{}", json!(shown.rows));
        let holds = |row: &Row| json!(row.details).to_string().contains("second.pdf");
        let ticked = shown.rows.iter().position(holds).unwrap();
        std::fs::remove_file(&paths[1]).unwrap();
        let left = page.look_up(&shown, &[ticked]);
        let ticked = left.rows.iter().enumerate();
        let ticked = ticked.filter(|(_, row)| row.state == State::Ticked);
        let ticked: Vec<_> = ticked.map(|(index, _)| index).collect();
        assert_eq!(json!(ticked), json!([]), "{}", json!(left.rows));
        page.look_up(&left, &ticked);
        let sent = requests.try_iter().collect::<Vec<_>>().join("\n");
        assert_eq!(sent, "", "{}", json!(left.rows));
    }
}

#[test]
fn a_pdf_that_says_no_title_asks_for_one_and_keeps_its_file() {
    let mut page = Page::new("");
    page.settings(json!({"online_actions":false}));
    read_papers(page.dir.path(), &mut page.work);
    let scan = paper_that_says(page.dir.path(), "scan", "", Default::default());
    let given = |paths: &[&String]| ReadIntake {
        paths: paths.iter().map(|path| (*path).clone()).collect(),
        text: String::new(),
    };
    let shown = page.review(given(&[&scan]));
    let row = &shown.rows[0];
    assert!(row.needs_title && row.state == State::Ticked, "{}", json!(row));
    let HomeResult::Card { card } = page.change(ticked(&shown)) else {
        panic!("it asks for the title")
    };
    assert!(card.message.unwrap().contains("title") && card.focus.as_deref() == Some("0"));
    assert_eq!(page.text(), "");
    let titled = page.review(Answer {
        typed: vec![entered(0, "Invented harbour map")],
        ..ticked(&shown)
    });
    let row = &titled.rows[0];
    assert!(
        !row.needs_title && row.title == "Invented harbour map",
        "{}",
        json!(row)
    );
    page.change(ticked(&titled));
    let text = page.text();
    assert!(text.contains("Invented harbour map") && text.contains(".pdf"), "{text}");

    // Among others, one without a title waits unticked and holds up nothing.
    let another = ibis_sources::pdf::Stated {
        container: Some("An invented journal".into()),
        ..Default::default()
    };
    let other = paper_that_says(page.dir.path(), "IMG 0042", "", another);
    let paper = paper(page.dir.path(), "tides", "Invented tides", "10.5555/tides");
    let shown = page.review(given(&[&other, &paper]));
    let state = |title: &str| shown.rows.iter().find(|row| row.title == title).unwrap().state;
    assert!(state("IMG 0042") == State::Unticked, "{}", json!(shown.rows));
    assert!(state("Invented tides") == State::Ticked);
}

#[test]
fn scan_titles_follow_the_file_contents_and_duplicate_names_show_the_folder() {
    let mut page = Page::new("");
    page.settings(json!({"online_actions":false}));
    read_papers(page.dir.path(), &mut page.work);
    let scan = |folder: &str, journal: &str| {
        let dir = page.path(folder).join("papers");
        std::fs::create_dir_all(&dir).unwrap();
        paper_that_says(
            &dir,
            "scan",
            "",
            ibis_sources::pdf::Stated {
                container: Some(journal.into()),
                ..Default::default()
            },
        )
    };
    let shown = page.review(ReadIntake {
        paths: vec![scan("West", "Invented tides"), scan("East", "Invented hills")],
        text: String::new(),
    });
    let index = |review: &Review, folder: &str| {
        let expected = Path::new(folder).join("papers").join("scan.pdf");
        review
            .rows
            .iter()
            .position(|row| {
                row.details
                    .iter()
                    .any(|field| field.value == expected.to_string_lossy())
            })
            .unwrap()
    };
    let drafts = vec![
        entered(index(&shown, "West"), "Old draft"),
        entered(index(&shown, "East"), "Keep this draft"),
    ];
    scan("West", "Invented shore");
    let again = page.review(Answer {
        button: CardRole::Main,
        typed: drafts,
        ..pick(&shown, &[0, 1])
    });
    let replaced = &again.rows[index(&again, "West")];
    assert!(replaced.draft.is_empty() && replaced.state == State::Unticked);
    let same = &again.rows[index(&again, "East")];
    assert_eq!(same.draft, "Keep this draft");
    assert!(same.state == State::Ticked);
}

#[test]
fn a_title_the_person_typed_stands_when_the_paper_is_found_online() {
    let mut page = Page::new("");
    let (http, _requests) = catalogue();
    page.work.engine.online_test_http = Some(Arc::new(http));
    page.settings(json!({"online_actions":true,"online_services":["crossref"]}));
    read_papers(page.dir.path(), &mut page.work);
    let scan = paper(page.dir.path(), "scan", "", "10.5555/reeds");
    let shown = page.review(ReadIntake {
        paths: vec![scan],
        text: String::new(),
    });
    let titled = page.review(Answer {
        typed: vec![entered(0, "My own name for it")],
        ..pick(&shown, &[0])
    });
    let found = page.look_up(&titled, &[0]);
    assert_eq!(found.rows[0].title, "My own name for it");
    assert!(
        json!(found.rows[0].details).to_string().contains("Book"),
        "{}",
        json!(found.rows)
    );
}

#[test]
fn intake_preserves_a_book_title_starting_with_grant() {
    let page = Page::new("");
    page.settings(json!({"online_actions":false}));
    let review = page.pasted("Grant: A Biography");
    assert_eq!(review.rows.len(), 1);
    assert_eq!(review.rows[0].title, "Grant: A Biography");
    assert!(!review.rows[0].reason.contains("Search for this grant"));
}

#[test]
fn intake_offline_keeps_what_was_given_and_reads_a_case_here() {
    let page = Page::new("");
    page.settings(json!({"online_actions":false}));
    let all =
        page.pasted("10.1234/invented\n9780306406157\narXiv:2301.12345\n12345678\nhttps://example.org/invented/page");
    assert_eq!(all.rows.len(), 5);
    let off = |row: &Row| row.reason.contains("Online actions are off");
    assert!(all.rows.iter().all(off), "{}", json!(all.rows));
    assert!(all.rows.iter().all(|row| row.reason.contains("Not looked up yet")));
    // Nothing is saved without a title.
    let all = page.review(pick(&all, &[0]));
    assert_eq!(page.text(), "");
    assert!(all.rows.iter().all(|row| row.needs_title));
    let name = all.rows[0].title.clone();
    let draft = |review: &Review, text: &str| Answer {
        typed: vec![entered(0, text)],
        ..pick(review, &[0])
    };
    let all = page.review(draft(&all, "10.1234/invented"));
    assert!(
        all.rows
            .iter()
            .any(|r| r.title == name && r.draft == "10.1234/invented")
    );
    let titled = page.review(draft(&all, "Invented tides"));
    let index = titled
        .rows
        .iter()
        .position(|row| row.title == "Invented tides")
        .unwrap();
    page.change(pick(&titled, &[index]));
    assert!(page.text().contains("Invented tides"));
    let case = page.pasted("Reed v. Marsh, 410 U.S. 113 (1973)");
    assert!(!off(&case.rows[0]), "{}", json!(case.rows));
    assert!(case.rows[0].details.len() > 2, "{}", json!(case.rows));
}

#[test]
fn a_pasted_reference_is_read_into_its_parts_and_met_in_the_library() {
    let page = Page::new("");
    page.settings(json!({"online_actions":false}));
    let pasted = "Vale, A., & Fen, B. (2024). Lanterns at dusk. Invented Shore, 7(2), 14–24.";
    let first = page.pasted(pasted);
    assert_eq!(first.rows[0].title, "Lanterns at dusk");
    page.change(pick(&first, &[0]));
    let text = page.text();
    for part in [
        "{Lanterns at dusk}",
        "Vale, A. and Fen, B.",
        "Invented Shore",
        "{7}",
        "{2}",
        "14--24",
        "2024",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    let again = page.pasted(pasted);
    assert!(again.rows[0].state != State::Ticked, "{}", json!(again.rows));
    // Words that may be a publisher's stay with the rest of the line.
    // So does all of it when a part has two readings.
    for unclear in [
        "Vale, A., & Fen, B. (2023). Lamps by day. Imaginary Press.",
        "Fen, R. (2020). Why? A history of lamps. Lantern Studies, 12(3), 4–9.",
        "Vale, A. (2021). Lanterns at noon. Invented Shore, 7(2), 14, 18.",
    ] {
        assert_eq!(page.pasted(unclear).rows[0].title, unclear);
    }
}

#[test]
fn a_failed_intake_save_can_be_tried_again() {
    let mut page = Page::new("");
    let review = page.pasted("@book{reed,title={Invented reeds}}");
    let no_such_row = Answer {
        turned: vec![(9, true)],
        ..ticked(&review)
    };
    assert!(page.try_change(no_such_row).is_err());
    assert_eq!(page.text(), "");
    // Neither does a review that was cancelled, or a file whose reading was.
    page.work.cancel.cancel();
    let again = ReadIntake {
        paths: vec![],
        text: "Invented sedges".into(),
    };
    assert!(page.try_change(again).is_err());
    assert!(page.try_change(ticked(&review)).is_err());
    assert_eq!(page.text(), "");
    page.work.cancel = Default::default();
    page.change(ticked(&review));
    assert_eq!(page.all().total, 1);
}

/// A small file that begins as a PDF does, where `path` says.
fn pdf(path: &Path) -> String {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"%PDF-1.4\n% invented\n%%EOF\n").unwrap();
    path.to_str().unwrap().into()
}

#[test]
fn a_pdf_is_named_in_its_entry_where_it_is_and_undo_only_takes_out_the_name() {
    const BIB: &str =
        "% kept\n@book{moon,\n  title = {Invented moon},\n}\n\n@book{reed,\n  title = {Invented reed},\n}\n";
    let mut page = Page::new(BIB);
    let elsewhere = tempfile::tempdir().unwrap();
    let elsewhere = ibis_sources::real_path(elsewhere.path()).unwrap();
    for (path, written) in [
        (
            page.path("papers/Moon; one: two.pdf"),
            Some("papers/Moon\\; one\\: two.pdf"),
        ),
        (elsewhere.join("Moon.pdf"), None),
    ] {
        // A file name on Windows has no colon.
        if cfg!(windows) && written.is_some() {
            continue;
        }
        let path = pdf(&path);
        let item = page.all().rows.into_iter().find(|row| row.key == "moon").unwrap();
        assert!(item.can_attach && !item.has_pdf);
        let attach = || attach_pdf(&item, path.clone());
        page.change(attach());
        let text = page.text();
        if let Some(written) = written {
            assert!(text.contains(&format!("file = {{{written}}}")), "{text}");
        }
        assert!(text.starts_with("% kept\n") && text.ends_with("@book{reed,\n  title = {Invented reed},\n}\n"));
        let rows = page.all().rows;
        let with: Vec<_> = rows.iter().filter(|row| row.has_pdf).map(|row| &row.key).collect();
        assert_eq!(with, ["moon"]);
        // Again changes nothing, and leaves Undo for the change that was made.
        page.change(attach());
        assert_eq!(page.text(), text);
        let undo = page.all().undo.unwrap();
        assert!(undo.label.contains("Attach PDF"), "{}", undo.label);
        let HomeResult::LibraryChanged {
            message, items: stays, ..
        } = page.change(Undo { change: undo.change })
        else {
            panic!("expected the change")
        };
        // The reference stays open, and the words say what was undone.
        assert_eq!(stays, std::slice::from_ref(&item.item));
        assert!(
            message.contains("Moon") && message.ends_with("no longer attached."),
            "{message}"
        );
        assert_eq!(page.text(), BIB);
        assert!(Path::new(&path).is_file(), "the PDF is the person's own");
    }
}

#[test]
fn a_pdf_dropped_on_a_reference_reopens_on_that_reference_after_relaunch() {
    let moon = "@book{moon,title={Invented moon}}\n";
    let reed = "@book{reed,title={Invented reed},file={original.pdf}}\n";
    let mut page = Page::new(&format!("{moon}{reed}"));
    let original = pdf(&page.path("original.pdf"));
    let dropped = pdf(&page.path("papers/Moon.PDF"));
    let target = page.all().rows.into_iter().find(|row| row.key == "moon").unwrap();
    // The provider replies after a reorder and a change of selection.
    std::fs::write(page.path("library.bib"), format!("{reed}{moon}")).unwrap();
    page.overview();
    let other = page.record("reed").id;
    page.details(other.clone());
    page.change(attach_pdf(&target, dropped.clone()));

    let mut reopened = Page::open(page.dir);
    let view = reopened.all();
    assert_eq!(view.total, 2);
    assert!(view.rows.iter().all(|row| row.has_pdf && row.can_open));
    for (item, path) in [(target.item, dropped), (other, original)] {
        let work = &reopened.work;
        let uri = work.engine.reference_pdf(&item, &work.cancel).unwrap().unwrap();
        let opened = url::Url::parse(&uri).unwrap().to_file_path().unwrap();
        assert_eq!(
            ibis_sources::real_path(&opened).unwrap(),
            ibis_sources::real_path(Path::new(&path)).unwrap()
        );
    }
}

#[test]
fn only_a_pdf_that_is_there_is_attached() {
    let mut page = Page::new("@book{moon,title={Invented moon}}\n");
    let row = page.all().rows.remove(0);
    let text = page.path("moon.txt");
    std::fs::write(&text, "notes").unwrap();
    for path in [page.path("gone.pdf"), text, page.path("")] {
        let path = path.to_str().unwrap().to_owned();
        assert!(page.try_change(attach_pdf(&row, path)).is_err());
    }
    assert_eq!(page.text(), "@book{moon,title={Invented moon}}\n");
}

#[test]
fn the_list_filters_on_a_whole_tag_across_references() {
    let mut page = Page::new(
        "@book{reeds,title={Reeds},keywords={sea ice,sea ice}}\n@article{shore,title={Shore},keywords={Sea Ice;reef}}\n@book{tide,title={Tide},keywords={ice}}\n",
    );
    let all = page.all();
    let tag = all
        .lists
        .iter()
        .find(|list| matches!(&list.id, HomeLibraryListId::Tag { name } if name == "sea ice"))
        .unwrap();
    assert_eq!(tag.count, 2);
    let view = page.read(HomeLibraryQuery {
        list: Some(tag.id.clone()),
        ..Default::default()
    });
    assert_eq!(view.rows.len(), 2);
    assert!(view.rows.iter().all(|row| row.key != "tide"));
}

#[test]
fn the_list_shows_one_kind_of_reference_alone() {
    let mut page = Page::new(
        "@book{reeds, title={Invented Reeds}}\n@article{shore, title={Invented Shore}}\n@book{tide, title={Invented Tide}}\n",
    );
    let all = page.all();
    let kinds: Vec<_> = all
        .lists
        .iter()
        .filter(|list| matches!(list.id, HomeLibraryListId::Kind { .. }))
        .collect();
    let named: Vec<_> = kinds.iter().map(|list| (list.title.as_str(), list.count)).collect();
    assert_eq!(named, [("Book", 2), ("Journal Article", 1)]);
    let books = page.read(HomeLibraryQuery {
        list: Some(kinds[0].id.clone()),
        ..Default::default()
    });
    assert!(books.rows.iter().all(|row| row.key != "shore"));
    // It is a filter like any other: it is not sorted by when it was cited.
    assert_eq!((books.rows.len(), books.sort), (2, HomeLibrarySort::DateAdded));

    std::fs::write(page.path("library.bib"), "@book{reeds, title={Invented Reeds}}\n").unwrap();
    page.overview();
    let refreshed = page.read(books.query);
    assert_eq!(refreshed.total, 1);
    assert_eq!(refreshed.rows[0].key, "reeds");

    // One kind alone filters nothing, so it isn't offered after clearing it.
    let plain = page.all();
    assert!(
        plain
            .lists
            .iter()
            .all(|list| !matches!(list.id, HomeLibraryListId::Kind { .. }))
    );
}

#[test]
fn the_list_shows_what_was_cited_alone_by_document_with_the_latest_first() {
    let mut page = Page::new(
        "@book{reeds, title={Invented Reeds}}\n@book{shore, title={Invented Shore}}\n@book{tide, title={Invented Tide}}\n",
    );
    let item = |page: &Page, key: &str| page.record(key).id;
    let (reeds, tide) = (item(&page, "reeds"), item(&page, "tide"));
    let gone = ItemRef {
        library: reeds.library.clone(),
        key: "record:gone".into(),
    };
    let group = |app: &str, document: Option<&str>, items: &[&ItemRef]| json!({"app": app, "document": document.map(|name| json!({"name": name, "identity": "a".repeat(64)})), "items": items});
    let history = json!({"groups": [
        group("com.example.writer", Some("Invented thesis"), &[&tide, &gone]),
        group("com.example.notes", None, &[&reeds, &tide]),
        group("com.example.empty", None, &[&gone]),
    ], "search": []});
    std::fs::write(page.work.settings.with_file_name("recents.json"), history.to_string()).unwrap();
    page.opening = serde_json::from_value(json!([history["groups"][1]])).unwrap();

    let all = page.all();
    assert_eq!((all.rows.len(), all.sort), (3, HomeLibrarySort::DateAdded));
    let titles: Vec<_> = all.lists.iter().map(|list| (list.title.as_str(), list.count)).collect();
    assert_eq!(titles[..2], [("Cited", 2), ("Cited Since Opening", 2)]);
    assert!(titles[2].0.contains("Invented thesis") && titles[2].1 == 1);
    assert_eq!((titles[3].1, titles[4]), (2, ("AI Requests", 0)));
    assert_eq!(all.lists[2].app.as_deref(), Some("com.example.writer"));

    let show = |page: &mut Page, list: &HomeLibraryListId, sort| {
        let query = HomeLibraryQuery {
            list: Some(list.clone()),
            sort,
            ..Default::default()
        };
        page.read(query)
    };
    let keys = |view: &HomeLibraryView| view.rows.iter().map(|row| row.key.clone()).collect::<Vec<_>>();
    let cited = show(&mut page, &HomeLibraryListId::Cited {}, None);
    assert_eq!(
        (keys(&cited), cited.sort),
        (vec!["tide".into(), "reeds".into()], HomeLibrarySort::LastCited)
    );
    assert!(cited.sorts.iter().any(|row| row.sort == HomeLibrarySort::LastCited));
    assert!(all.sorts.iter().all(|row| row.sort != HomeLibrarySort::LastCited));
    for stale in [HomeLibrarySort::LastCited, HomeLibrarySort::Relevance] {
        let query = HomeLibraryQuery {
            sort: Some(stale),
            ..Default::default()
        };
        let back = page.read(query);
        assert_eq!((keys(&back), back.sort), (keys(&all), HomeLibrarySort::DateAdded));
    }
    assert_eq!(
        keys(&show(
            &mut page,
            &HomeLibraryListId::Cited {},
            Some(HomeLibrarySort::Title)
        )),
        ["reeds", "tide"]
    );
    let thesis = show(&mut page, &all.lists[2].id, None);
    assert_eq!(keys(&thesis), ["tide"]);
    let gone = show(
        &mut page,
        &HomeLibraryListId::CitedIn {
            place: ibis_core::contract::Fingerprint::of_bytes(b"gone"),
        },
        None,
    );
    assert_eq!((gone.rows.len(), gone.matches.as_str()), (0, "No matching references"));

    // A new citation shows at once, though neither the question nor the library changed.
    let shore = item(&page, "shore");
    let newer = json!({"groups": [group("com.example.writer", None, &[&shore])], "search": []});
    std::fs::write(page.work.settings.with_file_name("recents.json"), newer.to_string()).unwrap();
    assert_eq!(keys(&show(&mut page, &HomeLibraryListId::Cited {}, None)), ["shore"]);

    page.settings(json!({"recent_citations": false}));
    let off = show(&mut page, &HomeLibraryListId::Cited {}, None);
    assert_eq!(
        (off.rows.len(), off.matches.as_str()),
        (0, "Recent citation history is off.")
    );
    assert_eq!(off.lists.len(), 2);
}

#[test]
fn the_list_shows_what_an_ai_app_added_until_the_person_looked_at_it() {
    let mut page = Page::new("@book{reeds, title={Invented Reeds}}\n");
    page.settings(json!({"ai_access":{"apps":{"codex":{"add":true}}}}));
    let stop = crate::Cancellation::default();
    let fields = json!({"type":"book","title":"Invented Harbour","issued":{"date-parts":[[2024]]}});
    let request = crate::write::AddReference {
        library: None,
        identifier: None,
        fields: fields.as_object().unwrap().clone(),
    };
    let settings = page.work.settings.clone();
    let proposal = page
        .work
        .engine
        .add_from_ai(&settings, Some("codex"), "Invented", request, &stop)
        .unwrap();
    assert_eq!(page.all().lists.last().unwrap().count, 1);
    if !page.text().contains("Invented Harbour") {
        let pending = page.read(HomeLibraryQuery {
            list: Some(HomeLibraryListId::AddedByAi {}),
            ..Default::default()
        });
        assert!(pending.rows.is_empty());
        assert_eq!(pending.matches, "One request from an AI app awaits review");
        page.work
            .engine
            .review_ai_addition(
                &settings,
                AiAdditionDecision::Add {
                    id: proposal.id.clone(),
                },
                &stop,
            )
            .unwrap();
    }
    page.overview();
    let query = HomeLibraryQuery {
        list: Some(HomeLibraryListId::AddedByAi {}),
        ..Default::default()
    };
    let added = page.read(query.clone());
    assert_eq!((added.rows.len(), added.note.is_none()), (1, true));
    assert_eq!(added.rows[0].title, "Invented Harbour");
    let review = added.rows[0].to_review.as_ref().unwrap();
    assert_eq!(review.id, proposal.id);
    assert!(review.detail.starts_with("Codex · "), "{}", review.detail);
    // Only what Ibis could check is kept all at once.
    assert_eq!(added.keep_all.is_some(), proposal.unverified.is_none());
    assert!(page.all().rows.iter().any(|row| row.to_review.is_none()));

    let keep = AiAdditionDecision::Keep { id: proposal.id };
    page.work.engine.review_ai_addition(&settings, keep, &stop).unwrap();
    let done = page.read(query);
    assert_eq!((done.rows.len(), done.matches.as_str()), (0, "All requests reviewed"));
}

/// The button names the file as the rest of the app does, without its ending.
#[test]
fn saving_names_the_library_as_everywhere_else() {
    let mut page = Page::new("");
    let review = page.pasted("@book{tide, title={Invented Tide}}");
    assert_eq!(crate::catalogue::unmarked(&review.heading), "Save to library");
    assert_eq!(
        (page.overview().name.as_str(), page.all().sources[0].name.as_str()),
        ("library", "library")
    );
}

#[test]
fn a_pdf_is_never_attached_to_another_work_that_got_the_key() {
    let chosen = "@book{moon,title={Introduction},author={Vale, Mira},year={2021}}\n";
    for after in [
        "@book{moon,title={Paper bridges},author={Vale, Mira},year={2021}}\n",
        "@book{moon,title={Introduction},author={Fen, Ada},year={2021}}\n",
        "@book{moon,title={Introduction},author={Vale, Mira},year={2019}}\n",
    ] {
        let mut page = Page::new(chosen);
        let path = pdf(&page.path("papers/moon.pdf"));
        let row = page.all().rows.remove(0);
        // Another program saves the file while the person chooses the PDF.
        std::fs::write(page.path("library.bib"), after).unwrap();
        assert!(page.try_change(attach_pdf(&row, path)).is_err());
        assert_eq!(page.text(), after);
    }
}

#[test]
fn attaching_a_pdf_appends_to_literal_parts_once_and_undo_restores_the_expression() {
    for (parts, added, count) in [
        (r#""papers/" # "scan.pdf""#, r"papers/new\; copy.pdf", 2),
        (
            "\":papers/\" # % folder\n    {scan.pdf:PDF;:papers/notes.pdf:PDF}",
            r":papers/new\; copy.pdf:PDF",
            3,
        ),
    ] {
        let before = format!("@book{{moon, title={{Invented moon}},\n  FILE = {parts}, % keep\n}}\n");
        let mut page = Page::new(&before);
        let scan = pdf(&page.path("papers/scan.pdf"));
        let new = pdf(&page.path("papers/new; copy.pdf"));
        let row = page.all().rows.remove(0);
        page.change(attach_pdf(&row, scan));
        assert_eq!(page.text(), before);
        page.change(attach_pdf(&row, new.clone()));
        let after = before.replace(parts, &format!("{parts} # {{;{added}}}"));
        assert_eq!(page.text(), after);
        page.change(attach_pdf(&row, new));
        assert_eq!(page.text(), after);
        let snapshot = page.work.engine.snapshot().unwrap();
        let files = snapshot
            .objects()
            .iter()
            .filter(|row| matches!(&row.object, LibraryObject::Attachment(file) if is_local_pdf(file)));
        assert_eq!(files.count(), count);
        page.take_back();
        assert_eq!(page.text(), before);
    }
}

#[test]
fn attaching_a_pdf_keeps_spaces_around_an_existing_path() {
    for (old, appended) in [
        ("{old.pdf }", "{old.pdf ;new.pdf}"),
        (r#""old" # ".pdf ""#, r#""old" # ".pdf " # {;new.pdf}"#),
    ] {
        let before = format!("@book{{moon, title={{Invented moon}}, file = {old}}}\n");
        let mut page = Page::new(&before);
        let row = page.all().rows.remove(0);
        page.change(attach_pdf(&row, pdf(&page.path("new.pdf"))));
        assert_eq!(page.text(), before.replace(old, appended));
        page.take_back();
        assert_eq!(page.text(), before);
    }
}

#[test]
fn attaching_a_pdf_recognizes_hard_links_on_this_and_other_entries() {
    let before = r#"@book{moon, title={Invented moon}, file = "papers/" # "scan.pdf"}
@book{reef, title={Invented reef}, file = {papers/} # {reef.pdf}}"#;
    let mut page = Page::new(before);
    let row = page.all().rows.into_iter().find(|row| row.key == "moon").unwrap();
    for (name, ours) in [("scan", true), ("reef", false)] {
        let path = pdf(&page.path(&format!("papers/{name}.pdf")));
        let alias = page.path(&format!("{name}.pdf"));
        std::fs::hard_link(path, &alias).unwrap();
        let result = page.try_change(attach_pdf(&row, alias.display().to_string()));
        assert_eq!(result.is_ok(), ours);
        assert_eq!(page.text(), before);
    }
}

#[test]
fn attaching_a_pdf_in_parts_does_not_give_a_chapter_its_books_new_file() {
    for (link, allowed) in [
        ("crossref={moon}", false),
        ("xdata={moon}", false),
        ("crossref={moon}, file={chapter.pdf}", true),
    ] {
        let before = format!(
            "@book{{moon, title={{Invented moon}}, file = \"papers/\" # \"scan.pdf\"}}\n\
            @inbook{{tides, title={{Invented tides}}, {link}}}\n"
        );
        let mut page = Page::new(&before);
        let row = page.all().rows.into_iter().find(|row| row.key == "moon").unwrap();
        let result = page.try_change(attach_pdf(&row, pdf(&page.path("new.pdf"))));
        assert_eq!(result.is_ok(), allowed, "{link}");
        if allowed {
            assert!(page.text().contains(" # {;new.pdf}"));
            page.take_back();
        }
        assert_eq!(page.text(), before);
    }
}

#[test]
fn attaching_a_pdf_never_hides_a_local_bibdesk_link() {
    // BibDesk bookmark for first.pdf.
    let before = "@book{moon, title={Invented moon}, bdsk-file-1={YnBsaXN0MDDRAQJccmVsYXRpdmVQYXRoWWZpcnN0LnBkZggLGAAAAAAAAAEBAAAAAAAAAAMAAAAAAAAAAAAAAAAAAAAi}}";
    let mut page = Page::new(before);
    pdf(&page.path("first.pdf"));
    let new = pdf(&page.path("new.pdf"));
    let row = page.all().rows.into_iter().next().unwrap();
    assert!(row.has_pdf);
    assert!(page.try_change(attach_pdf(&row, new)).is_err());
    assert_eq!(page.text(), before);
    assert!(page.all().rows[0].has_pdf);
}

#[test]
fn attaching_a_pdf_to_a_chapter_never_masks_an_inherited_file() {
    let before = r#"@book{moon, title={Invented moon}, file="papers/" # "scan.pdf"}
@inbook{tides, title={Invented tides}, crossref={moon}}
@xdata{volume, crossref={moon}}
@inbook{waves, title={Invented waves}, xdata={volume}}
@inbook{unknown, title={Invented shore}, crossref={missing}}
@book{reef, title={Invented reef}}
@inbook{coral, title={Invented coral}, crossref={reef}}"#;
    let mut page = Page::new(before);
    pdf(&page.path("papers/scan.pdf"));
    let new = pdf(&page.path("new.pdf"));
    let rows = page.all().rows;
    for key in ["tides", "waves", "unknown", "coral"] {
        let row = rows.iter().find(|row| row.key == key).unwrap();
        assert_eq!(row.has_pdf, matches!(key, "tides" | "waves"), "{key}");
        let result = page.try_change(attach_pdf(row, new.clone()));
        if key == "coral" {
            result.unwrap();
            assert!(page.text().contains("file = {new.pdf}"));
            page.take_back();
        } else {
            assert!(result.is_err(), "{key}");
        }
        assert_eq!(page.text(), before, "{key}");
    }
}

#[test]
fn attaching_a_pdf_refuses_an_ambiguous_or_shared_file_in_parts() {
    for before in [
        r#"@book{moon, title={Invented moon}, File = {other.pdf}, file = "papers/" # "old.pdf"}"#,
        r#"@book{moon, title={Invented moon}, file = "papers/" # {old.pdf;bad:token}}"#,
        r#"@book{moon, title={Invented moon}, file = "papers/" # "old.pdf"}
@book{reef, title={Invented reef}, file = {./papers/} # "new.pdf"}"#,
    ] {
        let mut page = Page::new(before);
        let row = page.all().rows.into_iter().find(|row| row.key == "moon").unwrap();
        let new = pdf(&page.path("papers/new.pdf"));
        assert!(page.try_change(attach_pdf(&row, new)).is_err());
        assert_eq!(page.text(), before);
    }
}

#[test]
fn attaching_a_pdf_keeps_a_file_field_written_in_parts() {
    let mut page = Page::new(
        "@string{papers = \"papers/\"}\n@book{moon,\n  title = {Invented moon},\n  file = papers # \"old.pdf\",\n}\n",
    );
    pdf(&page.path("papers/old.pdf"));
    let path = pdf(&page.path("papers/new.pdf"));
    let row = page.all().rows.remove(0);
    let before = page.text();
    assert!(page.try_change(attach_pdf(&row, path)).is_err());
    assert_eq!(page.text(), before);
}

/// What a file field separates paths with can stand in a folder's name.
#[test]
fn an_imported_pdf_is_linked_in_a_folder_with_a_semicolon() {
    let mut page = Page::new("@book{moon,title={Invented moon},file={papers\\; old/moon.pdf}}\n");
    let before = page.text();
    pdf(&page.path("papers; old/moon.pdf"));
    let incoming = page.path("incoming");
    std::fs::create_dir(&incoming).unwrap();
    read_papers(page.dir.path(), &mut page.work);
    paper(&incoming, "tide", "Invented tide", "10.5555/tide");
    page.change(ticked(&page.files(&[&incoming])));
    let view = page.all();
    assert_eq!(view.total, 2);
    assert!(view.rows.iter().all(|row| row.has_pdf), "{}", page.text());
    assert_eq!(std::fs::read_dir(page.path("papers; old")).unwrap().count(), 2);
    page.take_back();
    assert_eq!(page.text(), before);
}

/// The review compares with one library and its button names it.
#[test]
fn an_import_never_goes_to_a_library_opened_after_its_review() {
    let mut page = Page::new("@book{moon,title={Invented moon}}\n");
    let open = page.pasted("@book{reeds,title={Invented reeds}}");
    let before = page.text();
    let other = page.path("other.bib");
    std::fs::write(&other, "@book{hills,title={Invented hills}}\n").unwrap();
    let unread = std::fs::read_to_string(&other).unwrap();
    // As choosing another library does.
    let engine = crate::Engine::new().unwrap().without_file_watches();
    engine.open_file(&other, &Default::default()).unwrap();
    page.work.engine = engine;
    let again = page.review(ticked(&open));
    assert_eq!(titles(&again), ["Invented reeds"]);
    assert_eq!(
        (page.text(), std::fs::read_to_string(&other).unwrap()),
        (before, unread)
    );
}

#[test]
fn hidden_fields_stay_in_the_draft_only() {
    let mut form = form(Some(draft(&[
        ("title", "Invented Atlas"),
        ("issue", "4"),
        ("page", "11-19"),
        ("container-title", "Invented Letters"),
    ])));
    form.item_type = "book".into();
    let (saved, _) = fields::checked(&mut form, Words(Language::English)).unwrap();
    for id in ["issue", "page", "container-title"] {
        assert!(!saved.contains_key(id), "{id}");
    }
    assert!(form.fields.iter().any(|f| f.id == "issue" && f.value == "4"));
}

#[test]
fn a_reused_key_shows_one_ai_review_in_this_library() {
    let original = "@book{reeds, title={Invented Reeds}}\n";
    let mut page = Page::new(original);
    page.settings(json!({"ai_access":{"apps":{"codex":{"add":true}}}}));
    let stop = crate::Cancellation::default();
    let add = || {
        let settings = &page.work.settings;
        let request = crate::write::AddReference {
            library: None,
            identifier: None,
            fields: json!({"type":"book","title":"Invented Harbour","issued":{"date-parts":[[2024]]}})
                .as_object()
                .unwrap()
                .clone(),
        };
        let proposal = page
            .work
            .engine
            .add_from_ai(settings, Some("codex"), "Invented", request, &stop)
            .unwrap();
        if !page.text().contains("Invented Harbour") {
            page.work
                .engine
                .review_ai_addition(
                    settings,
                    AiAdditionDecision::Add {
                        id: proposal.id.clone(),
                    },
                    &stop,
                )
                .unwrap();
        }
        proposal.id
    };
    let old = add();
    std::fs::write(page.path("library.bib"), original).unwrap();
    let latest = add();
    assert_ne!(old, latest);
    page.overview();
    let added = page.read(HomeLibraryQuery {
        list: Some(HomeLibraryListId::AddedByAi {}),
        ..Default::default()
    });
    assert_eq!(added.rows.len(), 1);
    assert_eq!(added.note, None);
    assert_eq!(added.rows[0].to_review.as_ref().unwrap().id, latest);
    if let Some(AiAdditionDecision::KeepAll { ids }) = added.keep_all {
        assert_eq!(ids, [latest]);
    }
}

#[test]
fn mixed_pdf_search_keeps_words_after_scanned_and_broken_pages() {
    let mut page = Page::new("@book{atlas,title={Atlas},file={atlas.pdf}}");
    read_papers(page.dir.path(), &mut page.work);
    let answer = json!({"read":{"pages":4,"labels":null,"text":["Maps"," -- ","","Brass lantern"]}});
    std::fs::write(page.path("atlas.pdf"), format!("%PDF-1.7\n{answer}\n")).unwrap();
    page.overview();
    // Wait for the Library's own background reader before checking either result.
    let engine = page.session.browse.engine.as_ref().unwrap();
    let request = serde_json::from_value(json!({"query":"brass lantern"})).unwrap();
    let found = engine
        .command_search(&request, &crate::Cancellation::default())
        .unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(found.hint.is_some());
    for (query, hits) in [("brass lantern", 1), ("periwinkle", 0)] {
        let view = page.read(HomeLibraryQuery {
            query: query.into(),
            ..Default::default()
        });
        assert_eq!(view.rows.len(), hits);
        assert!(view.matches.contains("1 PDF (only partly read)"), "{}", view.matches);
    }
}

#[test]
fn refreshing_a_library_search_picks_up_pdf_text_without_a_new_snapshot() {
    let mut page = Page::new("@book{wharf,title={Quiet harbor},file={wharf.pdf}}");
    let answer = json!({"read":{"pages":1,"labels":null,"text":["A brass sundial"]}});
    std::fs::write(page.path("wharf.pdf"), format!("%PDF-1.7\n{answer}\n")).unwrap();
    let query = HomeLibraryQuery {
        query: "sundial".into(),
        ..Default::default()
    };
    let result = page.read(query);
    assert!(result.matches.contains("reading switched off"), "{}", result.matches);
    assert!(result.rows.is_empty());

    read_papers(page.dir.path(), &mut page.work);
    page.session.browse.engine = Some(page.work.engine.clone());
    // Wait for the text to be published without reopening the bibliography.
    let request = serde_json::from_value(json!({"query":"sundial"})).unwrap();
    let found = page
        .work
        .engine
        .command_search(&request, &crate::Cancellation::default())
        .unwrap();
    assert_eq!(found.hits.len(), 1);

    let before = result.query.revision;
    let refreshed = page.read(result.query);
    assert_eq!(refreshed.rows[0].title, "Quiet harbor");
    assert_ne!(refreshed.query.revision, before);
    let after = refreshed.query.revision;
    let next = page.read(HomeLibraryQuery {
        offset: PAGE_ROWS,
        ..refreshed.query
    });
    assert!(next.rows.is_empty());
    assert_eq!(next.query.revision, after);
}

fn main(card: &HomeCard) -> &CardButton {
    card.buttons
        .iter()
        .find(|button| button.role == CardRole::Main)
        .unwrap()
}

/// A tick that the held card answers alone.
fn tick(page: &Page, revision: u64, row: &CardRow) -> Option<HomeCard> {
    let act = CardAct::Set {
        row: row.id.clone(),
        on: !row.tick.unwrap().on,
    };
    let library = page.path("library.bib");
    match page.work.answer_held(Some(&library), revision, &act, &[])? {
        HomeResult::Card { card } => Some(*card),
        _ => None,
    }
}

fn apply(page: &Page, card: &HomeCard) -> Result<HomeResult, String> {
    let press = CardAct::Press {
        button: CardRole::Main,
        file: None,
    };
    page.work.answer_card(card.revision, press, &[])
}

#[test]
fn import_and_merge_can_only_apply_the_current_review() {
    let page = Page::new("");
    let file = page.path("incoming.bib");
    std::fs::write(&file, "@book{mist,title={Invented Mist}}").unwrap();
    let first = page.files(&[&file]);
    let HomeResult::Card { card } = page.change(DropFiles {
        paths: vec![file.display().to_string()],
    }) else {
        panic!("expected a merge");
    };
    assert!(main(&card).enabled);
    let lost = main(&card).lost.as_deref().unwrap();
    assert!(lost.contains("can’t tell") && lost.contains(".bib"), "{lost}");
    assert!(page.try_change(ticked(&first)).is_err());
    let latest = page.files(&[&file]);
    assert!(apply(&page, &card).is_err());
    assert_eq!(page.text(), "");
    assert!(matches!(
        page.change(ticked(&latest)),
        HomeResult::LibraryChanged { .. }
    ));
    assert!(page.try_change(ticked(&latest)).is_err());
}

#[test]
fn a_merge_shows_all_five_thousand_changes_without_saving() {
    let page = Page::new("");
    let path = page.path("long.bib");
    let source = (0..5000)
        .map(|i| format!("@book{{book{i},title={{Invented volume {i}}},doi={{10.5555/volume{i}}}}}\n"))
        .collect::<String>();
    std::fs::write(&path, source).unwrap();
    let HomeResult::Card { card } = page.change(ReadMerge {
        path: path.display().to_string(),
    }) else {
        panic!("expected the whole review");
    };
    assert_eq!(card.rows.len(), 5000);
    assert_eq!(card.rows.iter().map(|row| &row.id).collect::<BTreeSet<_>>().len(), 5000);
    let on = CardTick {
        on: true,
        enabled: true,
    };
    assert!(card.rows.iter().all(|row| row.tick == Some(on)));
    let mut revision = card.revision;
    for row in card.rows.iter().take(10) {
        let changed = tick(&page, revision, row).expect("an independent tick should use the held rows");
        revision = changed.revision;
        assert_eq!(changed.focus.as_ref(), Some(&row.id));
        let changed = changed.rows.iter().find(|one| one.id == row.id).unwrap();
        assert!(!changed.tick.unwrap().on);
    }
    assert_eq!(page.text(), "");
}

#[test]
fn a_merge_rechecks_only_interdependent_additions() {
    let page = Page::new("");
    let path = page.path("other.bib");
    std::fs::write(
        &path,
        "@string{shorepress = {Shore Press}}\n\
         @book{whole,title={Invented Shore}}\n\
         @inbook{part,title={A sail},crossref={whole}}\n\
         @book{sea,title={Seagulls},publisher=shorepress}\n\
         @book{solo,title={Hills}}",
    )
    .unwrap();
    let HomeResult::Card { card } = page.change(ReadMerge {
        path: path.display().to_string(),
    }) else {
        panic!()
    };
    let tick = |name: &str| {
        let mut rows = card.rows.iter();
        let row = rows.find(|row| row.title.as_ref().unwrap().contains(name)).unwrap();
        tick(&page, card.revision, row)
    };
    assert!(tick("Shore").is_none());
    assert!(tick("sail").is_none());
    assert!(tick("Seagulls").is_none());
    assert!(tick("Hills").is_some());
}

#[test]
fn an_ordinary_field_on_a_shared_paper_uses_the_held_review() {
    let page = Page::new("@article{fen,doi={10.5555/sea},pages={401-420}}");
    let path = page.path("other.bib");
    std::fs::write(&path, "@article{fen,doi={10.5555/sea},pages={401-422}}").unwrap();
    let HomeResult::Card { card } = page.change(ReadMerge {
        path: path.display().to_string(),
    }) else {
        panic!()
    };
    assert!(!main(&card).enabled);
    let card = tick(&page, card.revision, &card.rows[0]).expect("a page range is independent");
    assert!(card.rows[0].tick.unwrap().on && main(&card).enabled);
    apply(&page, &card).unwrap();
    assert!(page.text().contains("401-422"));
}

#[test]
fn a_list_cannot_be_merged_with_itself_under_another_name() {
    let page = Page::new("@book{a,title={Fens}}");
    let original = page.path("library.bib");
    let check = |file: PathBuf| {
        let result = page.try_change(DropFiles {
            paths: vec![file.display().to_string()],
        });
        assert_eq!(result.err().unwrap(), page.work.words.get("home-merge-same"));
    };
    let alias = page.path("other.bib");
    std::fs::hard_link(&original, &alias).unwrap();
    check(alias);
    let upper = page.path("LIBRARY.BIB");
    if upper.exists() {
        check(upper);
    }
    #[cfg(unix)]
    {
        let link = page.path("linked.bib");
        std::os::unix::fs::symlink(&original, &link).unwrap();
        check(link);
    }
}

#[test]
fn a_bib_folder_or_another_destination_still_gets_import() {
    for name in ["library.bib", "library.biblatex", "library.bibtex"] {
        let mut page = Page::named(name, "@book{hill,title={Hill}}");
        let list = page.path("other.bib");
        let eligible = name == "library.bib";
        assert_eq!(
            page.overview()
                .actions
                .iter()
                .any(|a| matches!(a.target, ibis_core::contract::home::HomeTarget::Merge { .. })),
            eligible
        );
        let file = if eligible {
            std::fs::create_dir(&list).unwrap();
            list.join("inside.bib")
        } else {
            list.clone()
        };
        std::fs::write(file, "@book{mist,title={Invented Mist}}").unwrap();
        assert!(matches!(
            page.change(DropFiles {
                paths: vec![list.display().to_string()]
            }),
            HomeResult::Card { .. }
        ));
    }
}

#[test]
fn chosen_short_words_never_turn_into_the_first_work() {
    let mut page = Page::new("");
    let server = crate::online::tests::Server::new();
    page.work.engine.online_test_http = Some(Arc::new(server.http()));
    page.settings(json!({"online_actions":true,"online_services":["openalex"]}));
    let first = page.pasted("lanterns");
    let again = page.look_up(&first, &[0]);
    assert_eq!(titles(&again), ["lanterns"]);
}

#[test]
fn chosen_link_waits_in_its_intake_row() {
    let mut page = Page::new("");
    let server = crate::online::tests::Server::new();
    page.work.engine.online_test_http = Some(Arc::new(server.http()));
    page.settings(json!({"online_actions":true,"online_services":["crossref"]}));
    let link = "https://press.example/10.5555/lamp/privatepass?token=quiet#memo";
    let first = page.pasted(link);
    assert!(first.rows[0].reason.contains("privatepass?token=quiet"));
    assert!(!first.rows[0].reason.contains("#memo"));
}

/// Stop between preparing and publishing to try both orders without a timer or a server.
#[test]
fn card_intake_edits_overtake_a_lookup_without_selecting_a_different_work() {
    use crate::home::{Job, Progress};
    use std::sync::Arc;
    for published in [false, true] {
        let mut page = Page::new("");
        let first = page.pasted("@book{atlas,title={Invented atlas}}");
        let changes = Arc::new(crate::events::Feed::default().subscribe(|| {}).unwrap());
        page.session.card = page.work.card.clone();
        {
            let mut pending = page.work.card.recover_lock();
            let Some(Held::Intake(held)) = pending.as_mut() else {
                panic!()
            };
            held.review.look_up = Some("Look up".into());
        }
        let button = HomeWork::Card {
            revision: first.revision,
            act: CardAct::Press {
                button: CardRole::More,
                file: None,
            },
            typed: vec![],
        };
        let mut job = Job::new(1, page.work.words, changes.clone(), false, true);
        let stop = job.cancel.clone();
        assert!(!page.work.start_card(&button, &mut job));
        let Some(HomeResult::Card { card }) = &job.state.result else {
            panic!("missing busy card")
        };
        assert!(job.state.running && !main(card).enabled);
        page.session.state.recover_lock().last = Some(job);
        page.session.next = 1;
        let progress = Progress {
            id: 1,
            session: Arc::downgrade(&page.session.state),
        };
        page.work.progress = progress.clone();
        let next = page.change(ReadIntake {
            paths: vec![],
            text: "@book{tide,title={Different tide}}".into(),
        });
        if published {
            progress.finish(Ok(next.clone()), None, |_, _| {});
        }
        let edit = HomeWork::Card {
            revision: first.revision,
            act: CardAct::Set {
                row: "0".into(),
                on: false,
            },
            typed: vec![],
        };
        let start = |session: &mut crate::home::Session, work| {
            session
                .start(
                    HomeStartRequest {
                        basis: Some(HomeBasis {
                            library: crate::home::basis::chosen(None, &page.work.settings),
                            check: None,
                        }),
                        work,
                        language: Language::English,
                        library_file: None,
                    },
                    crate::Engine::new,
                    page.work.settings.clone(),
                    changes.clone(),
                )
                .unwrap()
        };
        let changed = start(&mut page.session, edit.clone());
        assert!(!changed.running && stop.is_cancelled());
        progress.finish(Ok(next), None, |_, _| {});
        let again = start(&mut page.session, edit);
        let Some(HomeResult::Card { card }) = again.result else {
            panic!("{}", again.status)
        };
        assert!(card.rows[0].title.as_deref().unwrap().contains("atlas"));
        assert!(!card.rows[0].tick.unwrap().on);
        assert_ne!(card.revision, first.revision);
        assert!(
            page.work
                .answer_card(
                    first.revision,
                    CardAct::Press {
                        button: CardRole::Main,
                        file: None
                    },
                    &[]
                )
                .is_err()
        );
        assert!(page.text().is_empty());
    }
}
