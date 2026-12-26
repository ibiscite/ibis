//! The two writers share a file. Only the chosen fields cross over.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::Value;
use std::fs;
use std::process::{Output, Stdio};

struct Pair(TestHome);

impl Pair {
    fn new(ours: &str, theirs: &str) -> Self {
        let pair = Self(TestHome::new().unwrap());
        pair.write("ours.bib", ours);
        pair.write("theirs.bib", theirs);
        pair
    }

    fn write(&self, name: &str, text: &str) {
        fs::write(self.0.path().join(name), text).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.path().join(name)).unwrap()
    }

    fn run(&self, args: &[&str]) -> Output {
        self.0
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(self.0.path())
            .arg("bib")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn merge(&self, args: &[&str]) -> String {
        let output = self.run(&[&["merge", "ours.bib", "theirs.bib"], args].concat());
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn json(&self, args: &[&str]) -> Value {
        let text = self.merge(&[args, &["--json"]].concat());
        serde_json::from_str::<Value>(&text).unwrap()["data"].take()
    }
}

const OURS: &str = "% keep\r\n@article{vale,\r\n  title = {{Café} Tides}, author={Vale, Ada}, year=2024,\r\n  doi={10.5555/tides}, Pages = {1--3}, journal={High Tide}, url={ours}\r\n}";
const THEIRS: &str = "@string{endpage = \"5\"}\n@article{vale, JOURNALTITLE={High  Tide}, pages=\"1-\" # endpage, title={Caf{\\'e} Tides}, author={Vale, Ada}, year={2024}, doi={10.5555/tides}, note={new}, file={private}, timestamp={old}, owner={someone}, groups={many}, date-added={today}}";

#[test]
fn corrected_pages_are_a_choice_and_undo_restores_every_byte() {
    let pair = Pair::new(OURS, THEIRS);
    let preview = pair.json(&[]);
    assert_eq!(preview["changes"]["diff"], "", "{preview}");
    let differences = preview["differences"].as_array().unwrap();
    assert_eq!(differences.len(), 2, "{preview}");
    let pages = differences.iter().find(|d| d["field"] == "pages").unwrap();
    assert_eq!(pages["key"], "vale");
    assert_eq!(pages["ours"], "1--3");
    assert_eq!(pages["theirs"], "1-5");
    assert_eq!(pair.read("ours.bib"), OURS);
    let applied = pair.json(&["--take", "vale:pages", "--yes"]);
    assert_eq!(applied["differences"].as_array().unwrap().len(), 2);
    assert_eq!(pair.read("ours.bib"), OURS.replace("1--3", "1-5"));
    let output = pair.merge(&["--take", "vale:note", "--yes"]);
    assert!(output.contains("note") && output.contains("new"), "{output}");
    assert!(pair.json(&[])["differences"].as_array().is_none_or(Vec::is_empty));
    let pair = Pair::new(OURS, THEIRS);
    let applied = pair.json(&["--take", "vale:pages", "--take", "vale:note", "--yes"]);
    assert!(!pair.read("ours.bib").replace("\r\n", "").contains('\n'));
    assert!(
        pair.run(&["undo", "ours.bib", applied["undo"].as_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(pair.read("ours.bib"), OURS);
}

#[test]
fn extra_details_and_each_copy_are_shown_even_when_nothing_would_be_written() {
    let ours = "@book{b,title={Tides},author={Vale, Ada},year=2024}";
    let pair = Pair::new(
        ours,
        "@book{b,title={Tides},author={Vale, Ada and Fen, May},year=2024,volume=4,edition=2}\n@book{copy,title={Tides},author={Vale, Ada},year=2024,note={other note}}",
    );
    let output = pair.merge(&["--yes"]);
    for word in ["volume", "edition", "Fen", "other note", "--take"] {
        assert!(output.contains(word), "{output}");
    }
    assert_eq!(pair.read("ours.bib"), ours);
    assert_eq!(pair.json(&[])["differences"].as_array().unwrap().len(), 4);
}

#[test]
fn bad_choices_refuse_the_whole_merge() {
    for (ours, choice) in [
        (OURS.to_owned(), "vale:year"),
        (OURS.into(), "vale:unknown"),
        (OURS.into(), "bad:note"),
        (format!("{OURS}\r\n{OURS}"), "vale:note"),
    ] {
        let pair = Pair::new(&ours, &format!("{THEIRS}\n@misc{{new,title={{Lights}}}}"));
        let out = pair.run(&[
            "merge",
            "ours.bib",
            "theirs.bib",
            "--take",
            choice,
            "--take",
            "vale:pages",
            "--yes",
        ]);
        assert!(!out.status.success() && format!("{out:?}").contains(choice), "{out:?}");
        assert_eq!(pair.read("ours.bib"), ours);
    }
}

#[test]
fn a_clash_names_both_works_and_points_to_the_texts_without_changing_them() {
    let ours = "@book{fen,title={Clouds},author={Fen, May},year=2023}";
    let pair = Pair::new(ours, "@book{fen,title={Mist},author={Lee, Eva},year=2025}");
    let output = pair.merge(&[]);
    for word in [
        "Fen",
        "2023",
        "Clouds",
        "Lee",
        "2025",
        "Mist",
        "fena",
        "--document",
        "cite",
    ] {
        assert!(output.contains(word), "{output}");
    }
    let texts = [
        ("draft.md", "Title\n[@fen]\n\nAgain [@fen]."),
        ("paper.tex", "% \\cite{fen}\n\n\\cite{fen}"),
    ];
    for (name, text) in texts {
        pair.write(name, text);
    }
    let applied = pair.json(&["--document", "draft.md", "--document", "paper.tex", "--yes"]);
    assert_eq!(
        applied["renamed"][0]["cited_in"],
        serde_json::json!(["draft.md:2", "draft.md:4", "paper.tex:3"])
    );
    assert!(pair.read("ours.bib").starts_with(ours));
    assert!(pair.read("ours.bib").contains("@book{fena,"));
    let again = pair.json(&["--document", "paper.tex"]);
    assert_eq!(again["changes"]["diff"], "");
    assert_eq!(again["renamed"][0]["new_key"], "fena");
    assert_eq!(again["renamed"][0]["cited_in"], serde_json::json!(["paper.tex:3"]));
    for (name, text) in texts {
        assert_eq!(pair.read(name), text);
    }
    assert!(
        pair.run(&["undo", "ours.bib", applied["undo"].as_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(pair.read("ours.bib"), ours);
}

#[test]
fn different_works_stay_apart_even_with_one_key_and_doi() {
    let work = |kind: &str, title: &str, extra: &str| {
        format!("@{kind}{{same,title={{{title}}},author={{Vale, Ada}},year=2024,doi={{10.5555/tides}}{extra}}}")
    };
    for (one, two) in [
        (work("article", "Tides", ""), work("article", "Tides at Night", "")),
        (work("book", "Tides", ""), work("inbook", "Tides", "")),
        (work("unpublished", "Tides", ""), work("article", "Tides", "")),
        (
            work("book", "Tides", ",langid={english}"),
            work("book", "Tides", ",langid={french}"),
        ),
        (work("book", "Tides", ",edition=1"), work("book", "Tides", ",edition=2")),
        (work("book", "Tides", ",part=1"), work("book", "Tides", ",part=2")),
        (
            work("article", "Tides", ",entrysubtype={preprint}"),
            work("article", "Tides", ",journal={Water}"),
        ),
        (
            work("book", "Tides", ",translator={Lee, Ana}"),
            work("book", "Tides", ""),
        ),
        (work("custom", "Tides", ""), work("other", "Tides", "")),
        (
            "@book{same,title={Tides}}".into(),
            "@book{same,title={Tides},note={new}}".into(),
        ),
    ] {
        let pair = Pair::new(&one, &two);
        let result = pair.json(&[]);
        assert_eq!(result["renamed"][0]["new_key"], "samea", "{one} {two} {result}");
    }
}

#[test]
fn spelling_order_and_local_fields_need_no_choice() {
    let ours = "@book{b,title={Waves},author={Vale, Éva},year=2020,publisher={Green House},pages={1--3},file={ours}}\n@article{a,doi={10.5555/sea},journal={Sea},note={Café}}";
    let theirs = r#"@string{press = "Green " # "House"}
@article{a, DOI={10.5555/sea}, JournalTitle="Sea",note={Caf{\'e}}}
@book{b,year="2020",publisher=press,author={Vale, {\'E}va},title={{Waves}},pages={1-3},file={theirs},date-modified={now}}"#;
    let pair = Pair::new(ours, theirs);
    let result = pair.json(&["--yes"]);
    assert!(result["differences"].as_array().is_none_or(Vec::is_empty), "{result}");
    assert_eq!(pair.read("ours.bib"), ours);
}

#[test]
fn an_isbn_and_a_title_match_without_an_author_and_macros_keep_their_meaning() {
    let ours = "@string{press={Old House}}\r\n@book{b,title={Waves},isbn={978-0-000-00000-2},publisher=press}";
    let theirs = "@string{press={New House}}\n@book{b,title={Waves},isbn={9780000000002},publisher=press}";
    let pair = Pair::new(ours, theirs);
    let result = pair.json(&["--take", "b:publisher", "--yes"]);
    assert_eq!(result["differences"][0]["ours"], "Old House");
    assert_eq!(pair.read("ours.bib"), ours.replace("=press", "={New House}"));
}

#[test]
fn two_offers_for_one_field_never_pick_a_value_by_file_order() {
    let pair = Pair::new(
        OURS,
        "@article{first,doi={10.5555/tides},note={A}}\n@article{last,doi={10.5555/tides},note={B}}",
    );
    let result = pair.json(&[]);
    assert_eq!(result["differences"].as_array().unwrap().len(), 2);
    let out = pair.run(&[
        "merge",
        "ours.bib",
        "theirs.bib",
        "--take",
        "vale:note",
        "--yes",
        "--json",
    ]);
    assert!(!out.status.success());
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["data"]["take"], "vale:note");
    assert_eq!(pair.read("ours.bib"), OURS);
}

#[test]
fn a_long_value_marks_the_cut_only_in_the_display() {
    let note = "long ".repeat(60) + "end";
    let pair = Pair::new(OURS, &format!("@article{{vale,doi={{10.5555/tides}},note={{{note}}}}}"));
    let human = pair.merge(&[]);
    assert!(human.contains('…') && !human.contains("No changes."), "{human}");
    assert_eq!(pair.json(&[])["differences"][0]["theirs"], note);
}

#[test]
fn a_field_added_to_one_line_uses_the_files_line_endings() {
    let ours = "% Keep\r\n@book{b,title={Tides},author={Vale, Ada},year=2024}";
    let pair = Pair::new(ours, "@book{b,title={Tides},author={Vale, Ada},year=2024,edition=2}");
    pair.merge(&["--take", "b:edition", "--yes"]);
    let written = pair.read("ours.bib");
    assert!(
        written.contains(",\r\n") && written.ends_with("edition = {2}}"),
        "{written:?}"
    );
    let again = pair.json(&[]);
    assert_eq!(again["changes"]["diff"], "");
    assert!(again["differences"].as_array().is_none_or(Vec::is_empty));
}

#[test]
fn only_new_entries_need_their_strings() {
    let ours = "@string{press={Old House}}\n@book{b,doi={10.5555/dune},publisher=press}";
    let theirs = "@string{press={New House}}\n@string{sea={Sea}}\n@string{journal=sea # { View}}\n@book{b,doi={10.5555/dune},publisher=press}\n@article{c,title={Bay},journal=journal}";
    let pair = Pair::new(ours, theirs);
    pair.merge(&["--take", "b:publisher", "--yes"]);
    let written = pair.read("ours.bib");
    assert!(written.starts_with(&ours.replace("=press", "={New House}")));
    assert!(written.contains("@string{sea={Sea}}") && written.contains("@string{journal=sea # { View}}"));
    assert!(!written.contains("@string{press={New House}}"));
}

#[test]
fn a_chosen_link_uses_the_new_key_and_matches_on_the_next_merge() {
    let shared = "@article{a,doi={10.5555/dune},related={fen}}\n";
    let ours = format!("{shared}@book{{fen,title={{Clouds}},author={{Fen, May}},year=2023}}");
    let theirs = format!("{shared}@book{{fen,title={{Mist}},author={{Lee, Eva}},year=2025}}");
    let pair = Pair::new(&ours, &theirs);
    let preview = pair.json(&[]);
    assert_eq!(preview["differences"][0]["theirs"], "fena");
    pair.merge(&["--take", "a:related", "--yes"]);
    assert!(pair.read("ours.bib").contains("related={fena}"));
    let again = pair.json(&[]);
    assert!(again["differences"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(again["changes"]["diff"], "");
}

#[test]
fn corrections_under_another_key_are_chosen_on_ours() {
    let pair = Pair::new(
        "@article{ours,title={Tides},doi={10.5555/tides},pages={1--3},volume=1,number=2}",
        "@article{copy,title={Tides},doi={10.5555/tides},pages={2--5},volume=3,number=4}",
    );
    let result = pair.json(&["--take", "ours:pages", "--yes"]);
    assert_eq!(result["differences"].as_array().unwrap().len(), 3);
    assert_eq!(
        pair.read("ours.bib"),
        "@article{ours,title={Tides},doi={10.5555/tides},pages={2--5},volume=1,number=2}"
    );
}

#[test]
fn a_difference_names_only_a_different_key() {
    let pair = Pair::new(OURS, THEIRS);
    assert!(!pair.merge(&[]).contains("(vale)"));
    let pair = Pair::new(OURS, &THEIRS.replace("{vale,", "{copy,"));
    assert!(pair.merge(&["--take", "vale:pages"]).contains("their copy"));
}

#[test]
fn a_missing_value_is_not_a_quotation() {
    let pair = Pair::new(OURS, THEIRS);
    assert!(pair.merge(&[]).contains("ours has none"));
}

#[test]
fn grouped_math_and_command_arguments_can_be_taken() {
    for (ours, theirs) in [(r"$x^12$", r"$x^{12}$"), (r"\emph{A}B", r"\emph{AB}")] {
        let book = |note: &str| format!("@book{{b,doi={{10.5555/sea}},note={{{note}}}}}");
        let pair = Pair::new(&book(ours), &book(theirs));
        pair.merge(&["--take", "b:note", "--yes"]);
        assert_eq!(pair.read("ours.bib"), book(theirs));
    }
}

#[test]
fn identical_clash_labels_show_the_publication_details_or_another_difference() {
    let paper = |fields: &str| format!("@article{{v,title={{Editorial}},author={{Ada Vale}},year=2024,{fields}}}");
    let pair = Pair::new(
        &paper("volume=3,number=1,pages={1--2}"),
        &paper("volume=4,number=6,pages={201--202}"),
    );
    let result = pair.json(&[]);
    let clash = &result["renamed"][0]["clash"];
    for (side, facts) in [
        ("ours", ["vol. 3", "no. 1", "1--2"]),
        ("theirs", ["vol. 4", "no. 6", "201--202"]),
    ] {
        let label = clash[side].as_str().unwrap();
        assert!(facts.iter().all(|fact| label.contains(fact)), "{label}");
    }
    let pair = Pair::new(&paper("doi={10.5555/one}"), &paper("doi={10.5555/two}"));
    let result = pair.json(&[]);
    let clash = &result["renamed"][0]["clash"];
    assert!(clash["ours"].as_str().unwrap().contains("10.5555/one"));
    assert!(clash["theirs"].as_str().unwrap().contains("10.5555/two"));
}

#[test]
fn a_missing_parent_is_not_a_second_work() {
    let pair = Pair::new(
        "@inbook{chap,title={Chapter},crossref={pa}}",
        "@book{pa,title={Coastal Studies}}",
    );
    pair.write("b.md", "Title\n[@pa].");
    let args = ["--document", "b.md"];
    let result = pair.json(&args);
    let rename = &result["renamed"][0];
    assert!(rename.get("clash").is_none(), "{result}");
    assert_eq!(rename["referenced_by"], "chap");
    assert_eq!(rename["new_key"], "paa");
    assert_eq!(rename["cited_in"], serde_json::json!(["b.md:2"]));
    let output = pair.merge(&args);
    assert!(
        !output.contains("two works") && !output.contains("cite ours"),
        "{output}"
    );
    for word in ["chap", "points to pa", "missing", "paa", "b.md:2"] {
        assert!(output.contains(word), "{output}");
    }
}

#[test]
fn less_precise_dates_do_not_offer_to_discard_information() {
    for (ours, theirs) in [
        ("month=jan, year={2020}", "date={2020},month={1}"),
        ("date={2020-01}", "date={2020}"),
        ("date={2020-01-20}", "date={2020-01}"),
    ] {
        let book = |fields: &str| format!("@book{{b,doi={{10.5555/sea}},{fields}}}");
        let result = Pair::new(&book(ours), &book(theirs)).json(&[]);
        assert!(result.get("differences").is_none(), "{result}");
    }
}

#[test]
fn taking_a_date_replaces_the_first_date_field_and_removes_the_rest() {
    let ours = "@book{b, month=jan, title={Sea}, year={2020}, day=2, doi={10.5555/sea}}";
    let pair = Pair::new(ours, "@book{b,doi={10.5555/sea},date={2020-02-04}}");
    let result = pair.json(&["--take", "b:date", "--yes"]);
    let previous = result["differences"][0]["ours"].as_str().unwrap();
    assert_eq!(previous, "month=jan, year={2020}, day=2");
    let written = pair.read("ours.bib");
    assert_eq!(written, "@book{b, date={2020-02-04}, title={Sea}, doi={10.5555/sea}}");
    assert!(pair.json(&[]).get("differences").is_none());
}

#[test]
fn taking_date_parts_replaces_a_single_date_in_place() {
    let pair = Pair::new(
        "@book{b, date={2020-01}, title={Sea}, doi={10.5555/sea}}",
        "@book{b,doi={10.5555/sea},year=2020,month={2},day=4}",
    );
    let result = pair.json(&["--take", "b:month", "--take", "b:day", "--yes"]);
    assert_eq!(result["differences"][0]["ours"], "2020-01");
    let written = pair.read("ours.bib");
    assert!(!written.contains("date="), "{written}");
    assert!(
        written.starts_with("@book{b, year={2020}, month={2}, day={4}, title={Sea}"),
        "{written}"
    );
    assert!(pair.json(&[]).get("differences").is_none());
}

#[test]
fn a_month_taken_by_name_stays_a_word_styles_know() {
    let pair = Pair::new(
        "@book{b,title={Sea},doi={10.5555/sea},year=2020}",
        "@book{b,title={Sea},doi={10.5555/sea},year=2020,month=mar}",
    );
    pair.merge(&["--take", "b:month", "--yes"]);
    let written = pair.read("ours.bib");
    let file = ibis_sources::bibtex_edit::BibFile::read(&written).unwrap();
    assert!(
        file.entry("b").unwrap().fields().any(|field| field == ("month", "mar")),
        "{written}"
    );
}

#[test]
fn taking_only_a_month_keeps_the_original_day_and_line_endings() {
    let ours = "@book{b,\r\n  date = {2020-01-05},\r\n  doi = {10.5555/sea}\r\n}";
    let pair = Pair::new(ours, "@book{b,doi={10.5555/sea},year=2020,month={2},day=4}");
    pair.merge(&["--take", "b:month", "--yes"]);
    assert_eq!(
        pair.read("ours.bib"),
        ours.replace(
            "date = {2020-01-05}",
            "year = {2020},\r\n  month = {2},\r\n  day = {05}"
        )
    );
    assert_eq!(pair.json(&[])["differences"][0]["field"], "day");
}

#[test]
fn another_key_for_the_same_work_is_reported_even_without_a_write() {
    for more in ["", ",note={New}"] {
        let pair = Pair::new(
            "@article{ours,title={Sea},doi={10.5555/sea}}",
            &format!("@article{{theirs,title={{Sea}},doi={{10.5555/sea}}{more}}}"),
        );
        pair.write("b.md", "[@theirs].\n\nAgain [@theirs].");
        let args = ["--document", "b.md"];
        let result = pair.json(&args);
        assert_eq!(result["changes"]["diff"], "");
        let duplicate = &result["duplicates"][0];
        assert_eq!(duplicate["existing"], "ours");
        assert_eq!(duplicate["cited_in"], serde_json::json!(["b.md:1", "b.md:3"]));
        let output = pair.merge(&args);
        assert!(
            output.contains("theirs is left out") && output.contains("as ours"),
            "{output}"
        );
        assert!(output.contains("to ours in b.md:1, b.md:3"), "{output}");
    }
}

#[test]
fn incompatible_volumes_are_kept_and_named_even_with_an_incomplete_match() {
    let base = "@article{o,title={Editorial},author={Ada Vale},year=2024}";
    let volumes = "@article{x,title={Editorial},author={Ada Vale},year=2024,volume=1}\n@article{y,title={Editorial},author={Ada Vale},year=2024,volume=2}";
    for (ours, theirs) in [
        (base, volumes.to_owned()),
        ("", format!("{base}\n{volumes}")),
        ("", format!("{volumes}\n{base}")),
        (volumes, base.to_owned()),
    ] {
        let pair = Pair::new(ours, &theirs);
        pair.write("draft.md", "[@x; @y]");
        let result = pair.json(&[]);
        let group = result["separate"][0].as_array().unwrap();
        let output = pair.merge(&["--document", "draft.md", "--yes"]);
        let written = pair.read("ours.bib");
        for key in ["o", "x", "y"] {
            assert!(group.iter().any(|name| name == key), "{result}");
            assert!(written.contains(&format!("@article{{{key},")), "{written}");
        }
        assert!(
            output.contains("kept separate") && output.contains("x") && output.contains("y"),
            "{output}"
        );
        assert!(!output.contains("to o in draft.md"), "{output}");
    }
    let pair = Pair::new(base, volumes.lines().next().unwrap());
    assert_eq!(pair.json(&[])["duplicates"][0]["existing"], "o");
}

#[test]
fn aliases_have_owners_in_both_files_and_in_citations() {
    let ours = "@book{old,title={Mountains}}\n@book{lake,title={Lakes},doi={10.5555/lakes}}";
    let pair = Pair::new(
        ours,
        "@book{lake,title={Lakes},doi={10.5555/lakes},ids={old}}\n@book{new,title={Forests}}",
    );
    pair.write("draft.tex", "\\cite{old}");
    let result = pair.json(&["--document", "draft.tex"]);
    let change = &result["renamed"][0];
    assert_eq!(change["key"], "old", "{result}");
    assert_eq!(change["new_key"], "lake");
    assert_eq!(change["cited_in"], serde_json::json!(["draft.tex:1"]));
    assert!(change["clash"]["ours"].as_str().unwrap().contains("Mountains"));
    let out = pair.run(&["merge", "ours.bib", "theirs.bib", "--take", "lake:ids", "--yes"]);
    assert!(!out.status.success() && format!("{out:?}").contains("old"), "{out:?}");
    assert_eq!(pair.read("ours.bib"), ours);

    let pair = Pair::new("@book{a,title={Sea},ids={old}}", "@book{old,title={Sky}}");
    pair.write("draft.md", "[@old]");
    let result = pair.json(&["--document", "draft.md"]);
    assert_eq!(result["renamed"][0]["clash"]["ours"], "Sea", "{result}");
    assert_eq!(result["renamed"][0]["cited_in"][0], "draft.md:1");
}

#[test]
fn citations_need_no_change_when_the_alias_is_kept() {
    let book = "@book{lake,title={Lakes},doi={10.5555/lakes}}";
    let with_alias = "@book{lake,title={Lakes},doi={10.5555/lakes},ids={old}}";
    let pair = Pair::new(book, with_alias);
    pair.write("draft.md", "[@old]");
    let result = pair.json(&["--document", "draft.md"]);
    assert_eq!(result["renamed"][0]["cited_in"][0], "draft.md:1", "{result}");
    let result = pair.json(&["--document", "draft.md", "--take", "lake:ids", "--yes"]);
    assert!(!result.to_string().contains("draft.md:1"), "{result}");
    let pair = Pair::new(with_alias, "@book{old,title={Lakes},doi={10.5555/lakes}}");
    pair.write("draft.md", "[@old]");
    let result = pair.json(&["--document", "draft.md"]);
    assert!(!result.to_string().contains("draft.md:1"), "{result}");
}

#[test]
fn an_added_book_cannot_claim_an_existing_alias() {
    let pair = Pair::new(
        "@book{a,title={Sea},ids={old}}",
        "@book{b,title={Sky},ids={old,free}}\n@inbook{c,crossref={old}}",
    );
    pair.write("draft.md", "[@old]");
    let result = pair.json(&["--document", "draft.md", "--yes"]);
    assert_eq!(result["renamed"][0]["cited_in"][0], "draft.md:1", "{result}");
    assert_eq!(result["renamed"][0]["new_key"], "b");
    let written = pair.read("ours.bib");
    assert_eq!(written.matches("old").count(), 1, "{written}");
    assert!(
        written.contains("free") && written.contains("crossref={b}"),
        "{written}"
    );
}

#[test]
fn repeated_keys_block_only_merges_that_need_them() {
    let ours = "@book{parent,title={Sea}}\n@book{parent,title={Sky},doi={10.5555/sky}}";
    for theirs in [
        "@inbook{c,title={Clouds},crossref={parent}}",
        "@book{x,title={Sky},doi={10.5555/sky}}",
        "@inbook{c,crossref={parent}}\n@book{parent,title={Sky},doi={10.5555/sky}}",
    ] {
        let pair = Pair::new(ours, theirs);
        let out = pair.run(&["merge", "ours.bib", "theirs.bib", "--yes"]);
        assert!(
            !out.status.success() && format!("{out:?}").contains("parent"),
            "{out:?}"
        );
        assert_eq!(pair.read("ours.bib"), ours);
    }
    let pair = Pair::new(ours, "@book{new,title={Lakes}}");
    let out = pair.run(&[
        "merge",
        "ours.bib",
        "theirs.bib",
        "--take",
        "parent:title",
        "--yes",
        "--json",
    ]);
    assert!(!out.status.success(), "{out:?}");
    let result: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["data"]["key"], "parent", "{result}");
    pair.merge(&["--yes"]);
    assert!(pair.read("ours.bib").contains("@book{new,"));
}

#[test]
fn a_supplement_page_includes_its_number() {
    let paper =
        |pages: &str| format!("@article{{e,title={{Editorial}},author={{Ada Vale}},year=2024,pages={{{pages}}}}}");
    let ours = paper("S 12--S 14");
    let pair = Pair::new(&ours, &paper("S 30--S 32"));
    assert_eq!(pair.json(&[])["renamed"][0]["new_key"], "ea");
    let pair = Pair::new(&ours, &paper("S 12--S 16"));
    assert_eq!(pair.json(&[])["differences"][0]["field"], "pages");
}

#[test]
fn date_choices_must_fit_the_day_kept() {
    for (old, new, choice) in [
        ("date={2024-01-31}", "year=2024,month=2,day=29", "b:month"),
        ("year=2024,month=jan,day=31", "year=2024,month=feb,day=29", "b:month"),
        ("date={2024-02-29}", "year=2023,month=2,day=28", "b:year"),
    ] {
        let book = |date: &str| format!("@book{{b,title={{Sea}},doi={{10.5555/sea}},{date}}}");
        let pair = Pair::new(&book(old), &book(new));
        let out = pair.run(&["merge", "ours.bib", "theirs.bib", "--take", choice, "--yes"]);
        assert!(
            !out.status.success() && format!("{out:?}").contains("--take b:day"),
            "{out:?}"
        );
        assert_eq!(pair.read("ours.bib"), book(old));
        pair.merge(&["--take", choice, "--take", "b:day", "--yes"]);
        assert!(pair.json(&[]).get("differences").is_none());
    }
}

#[test]
fn a_month_shadowed_at_its_destination_is_written_as_a_number() {
    let pair = Pair::new(
        "@book{a,doi={10.5555/a},year=2024}\n@string{mar={05}}\n@book{b,doi={10.5555/b},year=2024}",
        "@book{a,doi={10.5555/a},year=2024,month=mar}\n@book{b,doi={10.5555/b},year=2024,month=mar}",
    );
    pair.merge(&["--take", "a:month", "--take", "b:month", "--yes"]);
    let written = pair.read("ours.bib");
    let file = ibis_sources::bibtex_edit::BibFile::read(&written).unwrap();
    for (key, month) in [("a", "mar"), ("b", "{3}")] {
        assert!(
            file.entry(key).unwrap().fields().any(|field| field == ("month", month)),
            "{written}"
        );
    }
    assert!(pair.json(&[]).get("differences").is_none());
}
