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
    assert!(
        preview["changes"]["diff"].as_str().unwrap().contains("note"),
        "{preview}"
    );
    let differences = preview["review"]["lines"].as_array().unwrap();
    assert_eq!(differences.len(), 2, "{preview}");
    let pages = differences.iter().find(|d| d["field"] == "pages").unwrap();
    assert_eq!(pages["key"], "vale");
    assert_eq!(pages["ours"], "1--3");
    assert_eq!(pages["theirs"], "1-5");
    assert_eq!(pair.read("ours.bib"), OURS);
    let applied = pair.json(&["--take", "vale:pages", "--leave", "vale:note", "--yes"]);
    assert_eq!(applied["review"]["lines"].as_array().unwrap().len(), 2);
    assert_eq!(pair.read("ours.bib"), OURS.replace("1--3", "1-5"));
    let output = pair.merge(&["--take", "vale:note", "--yes"]);
    assert!(output.contains("note") && output.contains("new"), "{output}");
    assert!(pair.json(&[])["review"]["lines"].as_array().is_none_or(Vec::is_empty));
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
fn extra_details_and_each_copy_are_shown_even_when_nothing_is_selected() {
    let ours = "@book{b,title={Tides},author={Vale, Ada},year=2024}";
    let pair = Pair::new(
        ours,
        "@book{b,title={Tides},author={Vale, Ada and Fen, May},year=2024,volume=4,edition=2}\n@book{copy,title={Tides},author={Vale, Ada},year=2024,note={other note}}",
    );
    let output = pair.merge(&[
        "--leave",
        "b:edition",
        "--leave",
        "b:volume",
        "--leave",
        "b:note",
        "--yes",
    ]);
    for word in ["volume", "edition", "Fen", "other note", "--take"] {
        assert!(output.contains(word), "{output}");
    }
    assert_eq!(pair.read("ours.bib"), ours);
    assert_eq!(pair.json(&[])["review"]["lines"].as_array().unwrap().len(), 4);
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
        "Their text still says fen",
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
    assert!(
        result["review"]["lines"].as_array().is_none_or(Vec::is_empty),
        "{result}"
    );
    assert_eq!(pair.read("ours.bib"), ours);
}

#[test]
fn an_isbn_and_a_title_match_without_an_author_and_macros_keep_their_meaning() {
    let ours = "@string{press={Old House}}\r\n@book{b,title={Waves},isbn={978-0-000-00000-2},publisher=press}";
    let theirs = "@string{press={New House}}\n@book{b,title={Waves},isbn={9780000000002},publisher=press}";
    let pair = Pair::new(ours, theirs);
    let result = pair.json(&["--take", "b:publisher", "--yes"]);
    assert_eq!(result["review"]["lines"][0]["ours"], "Old House");
    assert_eq!(pair.read("ours.bib"), ours.replace("=press", "={New House}"));
}

#[test]
fn two_offers_for_one_field_never_pick_a_value_by_file_order() {
    let pair = Pair::new(
        OURS,
        "@article{first,doi={10.5555/tides},note={A}}\n@article{last,doi={10.5555/tides},note={B}}",
    );
    let result = pair.json(&[]);
    assert_eq!(result["review"]["lines"].as_array().unwrap().len(), 2);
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
    assert_eq!(pair.json(&[])["review"]["lines"][0]["theirs"], note);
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
    assert!(again["review"]["lines"].as_array().is_none_or(Vec::is_empty));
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
    assert_eq!(preview["review"]["lines"][0]["theirs"], "fena");
    pair.merge(&["--take", "a:related", "--yes"]);
    assert!(pair.read("ours.bib").contains("related={fena}"));
    let again = pair.json(&[]);
    assert!(again["review"]["lines"].as_array().is_none_or(Vec::is_empty));
    assert_eq!(again["changes"]["diff"], "");
}

#[test]
fn corrections_under_another_key_are_chosen_on_ours() {
    let pair = Pair::new(
        "@article{ours,title={Tides},doi={10.5555/tides},pages={1--3},volume=1,number=2}",
        "@article{copy,title={Tides},doi={10.5555/tides},pages={2--5},volume=3,number=4}",
    );
    let result = pair.json(&["--take", "ours:pages", "--yes"]);
    assert_eq!(result["review"]["lines"].as_array().unwrap().len(), 3);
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
    assert!(pair.merge(&[]).contains("Note new added"));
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
        assert!(result["review"]["lines"].as_array().unwrap().is_empty(), "{result}");
    }
}

#[test]
fn taking_a_date_replaces_the_first_date_field_and_removes_the_rest() {
    let ours = "@book{b, month=jan, title={Sea}, year={2020}, day=2, doi={10.5555/sea}}";
    let pair = Pair::new(ours, "@book{b,doi={10.5555/sea},date={2020-02-04}}");
    let result = pair.json(&["--take", "b:date", "--yes"]);
    let previous = result["review"]["lines"][0]["ours"].as_str().unwrap();
    assert_eq!(previous, "month=jan, year={2020}, day=2");
    let written = pair.read("ours.bib");
    assert_eq!(written, "@book{b, date={2020-02-04}, title={Sea}, doi={10.5555/sea}}");
    assert!(pair.json(&[])["review"]["lines"].as_array().unwrap().is_empty());
}

#[test]
fn taking_date_parts_replaces_a_single_date_in_place() {
    let pair = Pair::new(
        "@book{b, date={2020-01}, title={Sea}, doi={10.5555/sea}}",
        "@book{b,doi={10.5555/sea},year=2020,month={2},day=4}",
    );
    let result = pair.json(&["--take", "b:month", "--take", "b:day", "--yes"]);
    assert_eq!(result["review"]["lines"][0]["ours"], "2020-01");
    let written = pair.read("ours.bib");
    assert!(!written.contains("date="), "{written}");
    assert!(
        written.starts_with("@book{b, year={2020}, month={2}, day={4}, title={Sea}"),
        "{written}"
    );
    assert!(pair.json(&[])["review"]["lines"].as_array().unwrap().is_empty());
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
    assert_eq!(pair.json(&[])["review"]["lines"][0]["field"], "day");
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
        assert_eq!(result["changes"]["diff"] == "", more.is_empty());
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
    pair.merge(&["--document", "draft.tex", "--change-text", "--yes"]);
    assert_eq!(pair.read("draft.tex"), "\\cite{lake}");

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
    assert_eq!(pair.json(&["--leave", "lake:ids"])["review"]["suggest_documents"], true);
    let result = pair.json(&["--document", "draft.md", "--leave", "lake:ids"]);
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
    let result = pair.json(&["--document", "draft.md", "--change-text", "--yes"]);
    assert_eq!(pair.read("draft.md"), "[@b]");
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
    assert_eq!(pair.json(&[])["review"]["lines"][0]["field"], "pages");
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
        assert!(pair.json(&[])["review"]["lines"].as_array().unwrap().is_empty());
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
    assert!(pair.json(&[])["review"]["lines"].as_array().unwrap().is_empty());
}

#[test]
fn the_review_chooses_only_additions_and_leaving_them_out_keeps_the_original_bytes() {
    let ours = "@article{fen,author={Fen, Ada},year=2023,title={Sea},pages={401-420},volume={}}\n@book{wren,title={Hill},author={Wren, Eva},year=2016}";
    let theirs = "@article{fen,author={Fen, Ada},year=2023,title={Sea},pages={401-422},volume=12}\n@string{road={Salt roads of the north}}\n@book{ok,author={Okafor, May},year=2019,title=road}";
    let pair = Pair::new(ours, theirs);
    let preview = pair.json(&[]);
    let review = &preview["review"];
    let lines = review["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 3, "{preview}");
    let output = pair.merge(&[]);
    for (choice, kind, taken, label) in [
        ("ok", "new", true, "Okafor 2019 / New: Salt roads of the north"),
        ("fen:volume", "added", true, "Fen 2023 / Volume 12 added"),
        (
            "fen:pages",
            "different",
            false,
            "Fen 2023 / Pages 401-420, theirs 401-422",
        ),
    ] {
        let line = lines.iter().find(|line| line["choice"] == choice).unwrap();
        assert_eq!(line["kind"], kind);
        assert_eq!(line["default_taken"], taken);
        assert_eq!(line["taken"], taken);
        assert_eq!(line["label"], label);
        assert!(output.contains(label) && output.contains(choice), "{output}");
    }
    assert_eq!(
        review["only_yours"][0]["label"],
        "Wren 2016 is only in yours. It stays."
    );
    let token = review["revision"].as_str().unwrap();
    pair.merge(&["--leave", "ok", "--leave", "fen:volume", "--revision", token, "--yes"]);
    assert_eq!(pair.read("ours.bib"), ours);
    pair.merge(&["--leave", "ok", "--take", "fen:pages", "--revision", token, "--yes"]);
    assert_eq!(
        pair.read("ours.bib"),
        ours.replace("420", "422").replace("volume={}", "volume={12}")
    );
    assert_eq!(pair.read("theirs.bib"), theirs);
}

#[test]
fn spacing_alone_counts_once_and_missing_fields_stay() {
    let ours = "@article{a,doi={10.5555/sea},pages={1--3},note={Cold sea}}\n@book{b,doi={10.5555/tree},note={mine}}";
    let pair = Pair::new(
        ours,
        "@article{a,doi={10.5555/sea},pages={1–3},note={Cold  sea}}\n@book{b,doi={10.5555/tree}}",
    );
    let preview = pair.json(&["--yes"]);
    assert_eq!(preview["review"]["formatting_only"], 1, "{preview}");
    assert_eq!(preview["review"]["lines"], serde_json::json!([]));
    assert_eq!(pair.read("ours.bib"), ours);
}

#[test]
fn a_whole_date_cannot_overwrite_our_parts_by_default() {
    let ours = "@book{b,doi={10.5555/sea},year=2020,month=jan,day=12}";
    let pair = Pair::new(ours, "@book{b,doi={10.5555/sea},date={2020-02-03}}");
    let result = pair.json(&["--yes"]);
    assert_eq!(result["review"]["lines"][0]["taken"], false);
    assert_eq!(pair.read("ours.bib"), ours);
}

const CLOUDS: &str = "@book{fen,title={Clouds},author={Fen, May},year=2023}";
const MIST: &str = "@book{fen,title={Mist},author={Lee, Eva},year=2025}";

#[test]
fn a_clash_changes_only_exact_citations_and_returns_one_undo_per_file() {
    let pair = Pair::new(CLOUDS, MIST);
    let documents = [
        (
            "draft.md",
            "[@fen; @Fen; @fen2; @fen]\r\n`@fen`\r\n<!-- @fen -->\r\n",
            "[@fena; @Fen; @fen2; @fena]\r\n`@fen`\r\n<!-- @fen -->\r\n",
        ),
        (
            "paper.tex",
            "\\cite{other,fen,Fen,fen2} % \\cite{fen}\n\\begin{verbatim}\n\\cite{fen}\n\\end{verbatim}\n",
            "\\cite{other,fena,Fen,fen2} % \\cite{fen}\n\\begin{verbatim}\n\\cite{fen}\n\\end{verbatim}\n",
        ),
        (
            "notes.typ",
            "@fen @Fen @fen2 // @fen\n#cite(<fen>) `@fen`",
            "@fena @Fen @fen2 // @fen\n#cite(<fena>) `@fen`",
        ),
    ];
    let mut args = Vec::new();
    for (name, before, _) in documents {
        pair.write(name, before);
        args.extend(["--document", name]);
    }
    let preview = pair.json(&args);
    let rename = &preview["renamed"][0];
    assert_eq!(rename["clash"]["ours_at"], "ours.bib:1");
    assert_eq!(rename["clash"]["theirs_at"], "theirs.bib:1");
    assert_eq!(rename["citations"], 5, "{preview}");
    let text = &preview["review"]["text"];
    assert_eq!(text["taken"], false);
    assert_eq!(text["count"], 5);
    assert_eq!(text["lines"].as_array().unwrap().len(), 4);
    assert_eq!(text["lines"][0]["after"], "[@fena; @Fen; @fen2; @fena]");
    let blocked = pair.refused(&[args.as_slice(), &["--leave", "fena", "--change-text"]].concat());
    assert_eq!(blocked["key"], "fen");
    assert!(blocked["message"].as_str().unwrap().contains("draft.md:1"));
    let omitted = pair.json(&[args.as_slice(), &["--leave", "fena", "--yes"]].concat());
    assert!(omitted["review"]["text"].is_null());
    assert!(omitted["review"]["notes"].to_string().contains("draft.md:1"));
    assert_eq!(pair.read("ours.bib"), CLOUDS);
    args.push("--change-text");
    let pending = pair.json(&args);
    assert_eq!(pending["review"]["text"]["taken"], true);
    assert_ne!(preview["changes"]["confirm"], pending["changes"]["confirm"]);
    for (name, before, _) in documents {
        assert_eq!(pair.read(name), before);
    }
    args.extend(["--revision", preview["review"]["revision"].as_str().unwrap(), "--yes"]);
    let applied = pair.json(&args);
    let written = pair.read("ours.bib");
    assert!(
        written.starts_with(CLOUDS) && written.contains("@book{fena,"),
        "{written}"
    );
    assert_eq!(pair.read("theirs.bib"), MIST);
    for (name, _, after) in documents {
        assert_eq!(pair.read(name), after);
    }
    let undos = applied["undos"].as_array().unwrap();
    assert_eq!(undos.len(), 4);
    assert!(applied["review"]["notes"].to_string().contains("ibis check"));
    let undo = |i: usize| {
        pair.run(&[
            "undo",
            undos[i]["file"].as_str().unwrap(),
            undos[i]["token"].as_str().unwrap(),
        ])
    };
    pair.write("draft.md", "Edited later");
    assert!(!undo(2).status.success());
    pair.write("draft.md", documents[0].2);
    for (i, name) in ["notes.typ", "paper.tex", "draft.md", "ours.bib"].iter().enumerate() {
        assert!(undos[i]["file"].as_str().unwrap().ends_with(*name));
        assert_eq!(pair.read("ours.bib"), written);
        assert!(undo(i).status.success());
    }
    assert_eq!(pair.read("ours.bib"), CLOUDS);
    for (name, before, _) in documents {
        assert_eq!(pair.read(name), before);
    }
}

#[test]
fn a_choice_from_an_old_preview_is_refused_and_shown_again() {
    for changed in ["ours.bib", "theirs.bib", "draft.md"] {
        let pair = Pair::new(OURS, THEIRS);
        pair.write("draft.md", "[@vale]");
        let preview = pair.json(&["--document", "draft.md"]);
        let revision = preview["review"]["revision"].as_str().unwrap();
        pair.write(changed, &format!("{}\n", pair.read(changed)));
        let before = pair.read("ours.bib");
        let out = pair.run(&[
            "merge",
            "ours.bib",
            "theirs.bib",
            "--document",
            "draft.md",
            "--revision",
            revision,
            "--take",
            "vale:pages",
            "--yes",
            "--json",
        ]);
        assert!(!out.status.success(), "{out:?}");
        let response: Value = serde_json::from_slice(&out.stdout).unwrap();
        let result = &response["data"];
        assert_eq!(result["outcome"], "refused");
        let fresh = &result["refreshed"]["review"];
        assert_ne!(fresh["revision"].as_str().unwrap(), revision);
        assert_eq!(fresh["lines"].as_array().unwrap().len(), 2);
        assert_eq!(pair.read("ours.bib"), before);
    }
}

#[test]
#[ignore = "Measure the release CLI on an idle machine"]
fn review_five_thousand_entries_in_under_a_second() {
    let list = |extra: &str| {
        (0..3999)
            .map(|n| format!("@article{{k{n},title={{Road {n}}},author={{Vale, Ada}},year=2024{extra}}}\n"))
            .collect::<String>()
    };
    let children = (0..1000)
        .map(|i| format!("@inbook{{c{i},xdata={{k{i}}},crossref={{p}}}}\n"))
        .collect::<String>();
    let pair = Pair::new(
        &format!("{}@book{{p,volume=10}}\n{children}", list("")),
        &list(",volume=12"),
    );
    let start = std::time::Instant::now();
    let result = pair.json(&[]);
    let elapsed = start.elapsed();
    let lines = result["review"]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 3999);
    assert_eq!(lines.iter().filter(|l| l["default_taken"] == false).count(), 1000);
    assert!(elapsed < std::time::Duration::from_secs(1), "{elapsed:?}");
}

#[test]
fn a_later_text_only_merge_changes_two_keys_on_one_line_and_undo_leaves_the_bibliography() {
    let pair = Pair::new(
        &format!("{CLOUDS}\n@book{{oak,title={{Hill}},author={{Oak, Una}},year=2010}}"),
        &format!("{MIST}\n@book{{oak,title={{Park}},author={{Elm, Ren}},year=2011}}"),
    );
    let source = "See [@fen; @oak].\n";
    pair.write("later.md", source);
    pair.merge(&["--yes"]);
    let library = pair.read("ours.bib");
    let result = pair.json(&["--document", "later.md", "--change-text", "--yes"]);
    assert_eq!(result["changes"]["diff"], "");
    assert_eq!(result["review"]["text"]["lines"].as_array().unwrap().len(), 1);
    assert_eq!(pair.read("later.md"), "See [@fena; @oaka].\n");
    assert!(
        pair.run(&["undo", "later.md", result["undos"][0]["token"].as_str().unwrap()])
            .status
            .success()
    );
    assert_eq!(pair.read("later.md"), source);
    assert_eq!(pair.read("ours.bib"), library);
}

#[test]
fn leaving_one_new_reference_does_not_renumber_another_or_copy_unused_strings() {
    let pair = Pair::new(
        CLOUDS,
        &format!("@string{{press={{Shore}}}}\n@book{{fena,title={{Wind}},publisher=press}}\n{MIST}"),
    );
    let result = pair.json(&["--leave", "fena", "--yes"]);
    assert_eq!(result["renamed"][0]["new_key"], "fenb");
    let written = pair.read("ours.bib");
    assert!(
        written.contains("@book{fenb,") && !written.contains("Wind") && !written.contains("press"),
        "{written}"
    );
}

#[test]
fn taking_a_field_cannot_drop_a_key_in_our_text() {
    let ours = "@book{lake,title={Lakes},doi={10.5555/lakes},ids={old}}";
    let pair = Pair::new(ours, "@book{lake,title={Lakes},doi={10.5555/lakes},ids={other}}");
    let result = pair.json(&[]);
    assert_eq!(result["review"]["lines"][0]["available"], false);
    let out = pair.run(&["merge", "ours.bib", "theirs.bib", "--take", "lake:ids", "--yes"]);
    assert!(!out.status.success(), "{out:?}");
    assert_eq!(pair.read("ours.bib"), ours);
}

impl Pair {
    fn refused(&self, args: &[&str]) -> Value {
        let output = self.run(&[&["merge", "ours.bib", "theirs.bib", "--yes", "--json"], args].concat());
        assert!(!output.status.success(), "{output:?}");
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["data"]["outcome"], "refused", "{result}");
        result["data"].clone()
    }
}

#[test]
fn repeated_fields_show_all_the_values_and_never_overwrite_an_alias() {
    let ours = "@book{b,title={Reeds},doi={10.5555/reeds},ids={legacy},ids={},note={Mine},note={}}";
    let pair = Pair::new(
        ours,
        "@book{b,title={Reeds},doi={10.5555/reeds},ids={spare},note={New}}",
    );
    pair.write("mine.md", "See [@legacy].");
    let result = pair.json(&["--yes"]);
    let lines = result["review"]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    for line in lines {
        assert_eq!(line["available"], false);
        assert_eq!(line["taken"], false);
        assert!(line["label"].as_str().unwrap().contains("more than once"));
        assert_eq!(line["occurrences"].as_array().unwrap().len(), 2);
        pair.refused(&["--take", line["choice"].as_str().unwrap()]);
    }
    assert_eq!(pair.read("ours.bib"), ours);
    assert_eq!(pair.read("mine.md"), "See [@legacy].");
}

#[test]
fn taking_a_date_cannot_replace_repeated_parts() {
    let ours = "@book{b,title={Reeds},doi={10.5555/reeds},year={2021},year={2022}}";
    let pair = Pair::new(ours, "@book{b,title={Reeds},doi={10.5555/reeds},date={2023-02}}");
    let review = pair.json(&[]);
    let line = &review["review"]["lines"][0];
    assert_eq!(line["available"], false);
    assert_eq!(line["occurrences"].as_array().unwrap().len(), 2);
    pair.refused(&["--take", "b:date"]);
    assert_eq!(pair.read("ours.bib"), ours);
}

#[test]
fn swapped_keys_cannot_change_a_paper_on_the_first_run_or_a_retry() {
    let ours = "@book{x,title={Sea},doi={10.5555/sea}}\n@book{y,title={Sky},doi={10.5555/sky}}";
    let theirs = "@book{y,title={Sea},doi={10.5555/sea}}\n@book{x,title={Sky},doi={10.5555/sky}}";
    let pair = Pair::new(ours, theirs);
    let docs = ["--document", "first.md", "--document", "second.md"];
    pair.write("second.md", "Sky\n[@x]");
    // Only x is cited at first. An interrupted older merge has already changed the first x to y.
    for first in ["[@x]", "[@y]"] {
        pair.write("first.md", first);
        let preview = pair.json(&docs);
        assert!(preview["review"]["text"].is_null());
        let refusal = pair.refused(&[docs.as_slice(), &["--change-text"]].concat());
        for place in ["first.md:1", "second.md:2"] {
            assert!(preview["review"]["notes"].to_string().contains(place));
            assert!(refusal["message"].as_str().unwrap().contains(place));
        }
        assert_eq!(pair.read("first.md"), first);
        assert_eq!(pair.read("second.md"), "Sky\n[@x]");
        assert_eq!(pair.read("ours.bib"), ours);
    }
}

#[test]
fn a_chain_blocks_both_ends_of_the_ambiguous_step_but_not_an_independent_change() {
    let ours = "@book{x,doi={10.5555/sea}}\n@book{y,doi={10.5555/sky}}\n@book{z,doi={10.5555/ice}}";
    let theirs = "@book{a,doi={10.5555/sea}}\n@book{x,doi={10.5555/sky}}\n@book{b,doi={10.5555/ice}}";
    let pair = Pair::new(ours, theirs);
    let args = ["--document", "paper.md", "--change-text"];
    for text in ["[@a]", "[@x]", "[@b; @a]"] {
        pair.write("paper.md", text);
        let refusal = pair.refused(&args);
        assert!(refusal["message"].as_str().unwrap().contains("paper.md:1"));
        assert_eq!(pair.read("paper.md"), text);
    }
    pair.write("paper.md", "[@b]");
    pair.merge(&[args.as_slice(), &["--yes"]].concat());
    assert_eq!(pair.read("paper.md"), "[@z]");
}

#[test]
fn an_omitted_clash_suppresses_the_preview_of_an_independent_rewrite() {
    let pair = Pair::new(
        "@book{y,title={Sea}}\n@book{z,doi={10.5555/ice}}",
        "@book{y,title={Sky}}\n@book{b,doi={10.5555/ice}}",
    );
    pair.write("draft.md", "[@y; @b]");
    let preview = pair.json(&["--document", "draft.md", "--leave", "ya"]);
    assert!(preview["review"]["text"].is_null());
    assert!(preview["review"]["notes"].to_string().contains("draft.md:1"));
    pair.write("draft.md", "[@b]");
    let independent = pair.json(&["--document", "draft.md", "--leave", "ya"]);
    assert_eq!(independent["review"]["text"]["lines"][0]["after"], "[@z]");
}

#[test]
fn leaving_out_one_paper_cannot_collapse_two_citations_into_one_key() {
    let ours = "@book{y,title={Sea},doi={10.5555/sea}}";
    let pair = Pair::new(ours, "@book{x,title={Sea},doi={10.5555/sea}}\n@book{y,title={Sky}}");
    pair.write("draft.md", "[@x]\n[@y]");
    let refusal = pair.refused(&["--document", "draft.md", "--leave", "ya", "--change-text"]);
    let message = refusal["message"].as_str().unwrap();
    assert!(
        message.contains("draft.md:1") && message.contains("draft.md:2"),
        "{message}"
    );
    assert_eq!(pair.read("ours.bib"), ours);
    assert_eq!(pair.read("draft.md"), "[@x]\n[@y]");
}

/// Kill the merge while its second text waits for the disk.
fn stopped_after_the_first_text(pair: &Pair, command: &[&str], docs: [&str; 2]) {
    let mut child = pair
        .0
        .command(env!("CARGO_BIN_EXE_ibis"))
        .current_dir(pair.0.path())
        .arg("bib")
        .args(command)
        .env("IBIS_TEST_SLOW_DISK", docs[1])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    while pair.read(docs[0]) == "[@fen]" && child.try_wait().unwrap().is_none() {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
}

#[test]
#[cfg(debug_assertions)]
fn texts_changed_for_a_list_that_was_merged_before_are_put_back_too() {
    let docs = ["first.md", "second.md"];
    let args = ["--document", docs[0], "--document", docs[1], "--change-text", "--yes"];
    let command = [&["merge", "ours.bib", "theirs.bib", "--json"], args.as_slice()].concat();
    let before = Pair::new(CLOUDS, MIST);
    before.merge(&["--yes"]);
    let list = before.read("ours.bib");
    assert!(list.contains("@book{fena,"));
    // A home of its own, where no running Ibis does the work without the slow disk.
    let pair = Pair::new(&list, MIST);
    for name in docs {
        pair.write(name, "[@fen]");
    }
    stopped_after_the_first_text(&pair, &command, docs);
    assert_eq!(pair.read(docs[0]), "[@fena]");
    pair.run(&["check", "theirs.bib"]);
    assert_eq!(docs.map(|name| pair.read(name)), ["[@fen]", "[@fen]"]);
    assert_eq!(pair.read("ours.bib"), list);
    pair.json(&args);
    assert_eq!(docs.map(|name| pair.read(name)), ["[@fena]", "[@fena]"]);
}

#[test]
fn a_merge_that_fails_or_stops_between_its_files_is_put_back() {
    let docs = ["first.md", "second.md"];
    let args = ["--document", docs[0], "--document", docs[1], "--change-text", "--yes"];
    let command = [&["merge", "ours.bib", "theirs.bib", "--json"], args.as_slice()].concat();
    for stops in [false, cfg!(debug_assertions)] {
        let pair = Pair::new(CLOUDS, MIST);
        for name in docs {
            pair.write(name, "[@fen]");
        }
        let untouched = |edited: Option<&str>| {
            assert_eq!(pair.read("ours.bib").contains("@book{fena,"), edited.is_some());
            assert_eq!(pair.read(docs[0]), if edited.is_some() { "[@fena]" } else { "[@fen]" });
            assert_eq!(pair.read(docs[1]), edited.unwrap_or("[@fen]"));
        };
        if stops {
            for edited in [Some("[@fen] and more"), None] {
                stopped_after_the_first_text(&pair, &command, docs);
                if let Some(edited) = edited {
                    pair.write(docs[1], edited);
                }
                // Whatever Ibis does next with a bibliography puts the files
                // back, unless someone has changed one of them since.
                pair.run(&["check", "theirs.bib"]);
                untouched(edited);
                pair.write("ours.bib", CLOUDS);
                for name in docs {
                    pair.write(name, "[@fen]");
                }
                if edited.is_some() {
                    pair.run(&["check", "theirs.bib"]);
                }
            }
        } else {
            // The first text's backup fails after all destinations passed preflight.
            let backups = pair
                .0
                .config_dir()
                .join(ibis_engine::settings::PROFILE)
                .join("library-backups");
            fs::create_dir_all(&backups).unwrap();
            let path = pair.0.path().join(docs[0]).canonicalize().unwrap();
            let id = ibis_core::contract::Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
            let blocked = backups.join(id.as_str());
            fs::write(&blocked, "occupied").unwrap();
            pair.refused(&args[..args.len() - 1]);
            fs::remove_file(blocked).unwrap();
            untouched(None);
        }
        let again = pair.json(&args);
        assert_eq!(again["undos"].as_array().unwrap().len(), 3);
        for path in docs {
            assert_eq!(pair.read(path), "[@fena]");
        }
        assert!(pair.json(&args).get("undos").is_none());
    }
}

#[test]
fn a_read_only_last_text_stops_every_write() {
    let pair = Pair::new(CLOUDS, MIST);
    pair.write("first.md", "[@fen]");
    pair.write("last.md", "[@fen]");
    let path = pair.0.path().join("last.md");
    let old = fs::metadata(&path).unwrap().permissions();
    let mut locked = old.clone();
    locked.set_readonly(true);
    fs::set_permissions(&path, locked).unwrap();
    let args = ["--document", "first.md", "--document", "last.md", "--change-text"];
    pair.refused(&args);
    fs::set_permissions(&path, old).unwrap();
    assert_eq!(pair.read("ours.bib"), CLOUDS);
    assert_eq!(pair.read("first.md"), "[@fen]");
    let report = pair.merge(&[args.as_slice(), &["--yes"]].concat());
    assert_eq!(report.matches("ibis bib undo ").count(), 3);
}

#[test]
fn indented_code_counts_from_the_list_or_quote_and_never_interrupts_prose() {
    let pair = Pair::new(CLOUDS, MIST);
    let text = "- First observation.\n\n    This follows [@fen].\n\n>     [@fen]\n\n\
                12. Another\n\n    Cites [@fen]\n\n        [@fen]\n\n\
                - Outer\n  - Inner\n\n\tCites [@fen]\n\n\t\t[@fen]\n\n  >     [@fen]\n\n  > Cites [@fen]\n\n\
                # Heading\n    [@fen]\nProse\n    Cites [@fen]\n";
    pair.write("draft.md", text);
    let result = pair.json(&["--document", "draft.md", "--change-text", "--yes"]);
    assert_eq!(result["review"]["text"]["count"], 5);
    assert_eq!(
        pair.read("draft.md"),
        text.replace(" [@fen].", " [@fena].")
            .replace("Cites [@fen]", "Cites [@fena]")
    );
}

#[test]
fn indented_examples_and_spaced_verbatim_are_not_citations() {
    let pair = Pair::new(CLOUDS, MIST);
    let md = "See [@fen].\n\n    [@fen]\n\t[@fen]\n";
    let tex = "\\begin {verbatim}\n\\cite{fen}\n\\end {verbatim}\n\\cite{fen}\n\\begin% Example\n{verbatim}\n\\cite{fen}\n\\end{verbatim}\n";
    pair.write("examples.md", md);
    pair.write("examples.tex", tex);
    let result = pair.json(&[
        "--document",
        "examples.md",
        "--document",
        "examples.tex",
        "--change-text",
        "--yes",
    ]);
    assert_eq!(result["renamed"][0]["citations"], 2);
    assert_eq!(result["review"]["text"]["count"], 2);
    assert_eq!(pair.read("examples.md"), md.replacen("@fen", "@fena", 1));
    assert_eq!(
        pair.read("examples.tex"),
        tex.replace("\\end {verbatim}\n\\cite{fen}", "\\end {verbatim}\n\\cite{fena}")
    );
    let pair = Pair::new(CLOUDS, MIST);
    pair.write("paragraph.md", "Still in prose\n    [@fen]\n");
    pair.merge(&["--document", "paragraph.md", "--change-text", "--yes"]);
    assert_eq!(pair.read("paragraph.md"), "Still in prose\n    [@fena]\n");
}

#[test]
fn a_link_that_replaces_an_inherited_publisher_needs_a_choice() {
    let ours =
        "@book{p,title={Coasts},publisher={North Press}}\n@inbook{c,title={Reeds},doi={10.5555/reeds},crossref={p}}";
    let theirs = "@xdata{x,publisher={South Press}}\n@inbook{c,title={Reeds},doi={10.5555/reeds},xdata={x}}";
    let pair = Pair::new(ours, theirs);
    let result = pair.json(&["--yes"]);
    let line = &result["review"]["lines"][0];
    assert_eq!(line["choice"], "c:xdata");
    assert_eq!(line["default_taken"], false);
    let label = line["label"].as_str().unwrap();
    for word in ["North Press", "South Press", "Publisher"] {
        assert!(label.contains(word), "{label}");
    }
    assert!(pair.read("ours.bib").starts_with(ours));
    let pair = Pair::new(ours, theirs);
    pair.merge(&["--take", "c:xdata", "--yes"]);
    assert!(pair.read("ours.bib").contains("xdata = {x}"));
}

#[test]
fn both_a_plain_field_and_a_link_on_a_parent_can_replace_a_chapters_publisher() {
    let ours = "@book{p,title={Coasts},publisher={North Press}}\n@book{b,title={Reeds},doi={10.5555/reeds}}\n@inbook{c,title={Rain},xdata={b},crossref={p}}";
    for (field, addition) in [("publisher", "publisher={South Press}"), ("xdata", "xdata={x}")] {
        let pair = Pair::new(
            ours,
            &format!(
                "@book{{b,title={{Reeds}},doi={{10.5555/reeds}},{addition}}}\n@xdata{{x,publisher={{South Press}}}}"
            ),
        );
        let result = pair.json(&["--yes"]);
        let line = &result["review"]["lines"][0];
        assert_eq!(line["choice"], format!("b:{field}"));
        assert_eq!(line["default_taken"], false);
        assert!(
            line["effects"][0]
                .as_str()
                .unwrap()
                .contains("c / Publisher changes from North Press to South Press")
        );
        assert!(pair.read("ours.bib").starts_with(ours));
    }
}

#[test]
fn omitting_a_parent_names_the_needed_choice_even_for_expanded_links() {
    let pair = Pair::new(
        CLOUDS,
        "@book{owner,title={Mist},ids={alias}}\n@inbook{c,crossref={alias}}",
    );
    assert_eq!(pair.refused(&["--leave", "owner"])["also_take"], "owner");
    assert_eq!(pair.read("ours.bib"), CLOUDS);
    for field in ["crossref", "xdata"] {
        let pair = Pair::new(
            CLOUDS,
            &format!("@string{{parent={{fen}}}}\n@inbook{{chapter,title={{Rain}},{field}=parent}}\n{MIST}"),
        );
        let refusal = pair.refused(&["--leave", "fena"]);
        assert_eq!(refusal["also_take"], "fena");
        assert_eq!(pair.read("ours.bib"), CLOUDS);
        pair.merge(&["--leave", "fena", "--leave", "chapter", "--yes"]);
        assert_eq!(pair.read("ours.bib"), CLOUDS);
    }
}

#[test]
fn exact_incoming_spelling_wins_for_both_links_and_citations() {
    let books = "@book{fen,title={Mist}}\n@book{Fen,title={Rivers}}";
    let pair = Pair::new(
        CLOUDS,
        &format!("{books}\n@inbook{{c,title={{Water}},crossref={{Fen}}}}"),
    );
    pair.write("draft.md", "[@fen; @Fen]");
    pair.merge(&["--document", "draft.md", "--change-text", "--yes"]);
    assert!(pair.read("ours.bib").contains("crossref={Fenb}"));
    assert_eq!(pair.read("draft.md"), "[@fena; @Fenb]");
    let pair = Pair::new(CLOUDS, &format!("{books}\n@inbook{{c,crossref={{FEN}}}}"));
    pair.refused(&[]);
    assert_eq!(pair.read("ours.bib"), CLOUDS);
}

#[test]
fn one_escaped_citation_blocks_the_entire_write_and_names_its_line() {
    let pair = Pair::new(CLOUDS, MIST);
    let paper = "@fen\n#cite(label(\"\\u{66}en\"))";
    pair.write("paper.typ", paper);
    let preview = pair.json(&["--document", "paper.typ"]);
    assert_eq!(preview["renamed"][0]["citations"], 2);
    assert!(preview["review"]["notes"].to_string().contains("paper.typ:2"));
    let refusal = pair.refused(&["--document", "paper.typ", "--change-text"]);
    assert!(refusal["message"].as_str().unwrap().contains("paper.typ:2"));
    assert_eq!(pair.read("ours.bib"), CLOUDS);
    assert_eq!(pair.read("paper.typ"), paper);
}

#[test]
fn a_field_choice_is_never_reused_as_a_key() {
    let ours = "@article{x,doi={10.5555/x}}\n@book{x:note,title={Mist},doi={10.5555/mist}}\n@book{fen,title={Clouds}}";
    let pair = Pair::new(
        ours,
        "@article{x,doi={10.5555/x},note={Suggested}}\n@book{fen,title={Mist},doi={10.5555/mist}}",
    );
    pair.write("draft.md", "[@fen]");
    let result = pair.json(&["--document", "draft.md", "--leave", "x:note", "--change-text", "--yes"]);
    assert!(result["review"]["lines"][0]["id"].is_number());
    assert_eq!(pair.read("draft.md"), "[@x:note]");
    assert_eq!(pair.read("ours.bib"), ours);
}

#[test]
fn only_real_aliases_preserve_a_different_spelling() {
    let pair = Pair::new(
        "@article{shore,title={Sea},doi={10.5555/sea}}",
        "@article{Shore,title={Sea},doi={10.5555/sea}}",
    );
    pair.write("draft.md", "[@Shore]");
    let preview = pair.merge(&["--document", "draft.md"]);
    assert!(preview.contains("[@shore]"), "{preview}");
}

#[test]
fn a_relative_pdf_that_would_point_elsewhere_is_named_and_omitted() {
    let pair = Pair::new("", "");
    fs::create_dir(pair.0.path().join("other")).unwrap();
    pair.write("other/list.bib", "@book{waves,title={Waves},file={paper.pdf}}");
    pair.write("paper.pdf", "unrelated");
    let output = pair.run(&["merge", "ours.bib", "other/list.bib"]);
    let preview = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success() && preview.contains("paper.pdf") && !preview.contains("file={paper.pdf}"),
        "{preview}"
    );
    assert!(
        pair.run(&["merge", "ours.bib", "other/list.bib", "--yes"])
            .status
            .success()
    );
    let saved = pair.read("ours.bib");
    assert!(saved.contains("Waves") && !saved.contains("paper.pdf"));
}

#[test]
fn a_key_is_written_as_each_manuscript_needs_it_and_undo_restores_every_byte() {
    let ours = "@book{o'brien,title={Mist},doi={10.5555/mist}}\n@book{fen,title={Clouds}}";
    let pair = Pair::new(ours, "@book{fen,title={Mist},doi={10.5555/mist}}");
    let drafts = [
        (
            "draft.md",
            "\u{feff}Café [@fen, p. 2; @oak].\r\n\r\n[@fen]\r\n",
            "\u{feff}Café [@{o'brien}, p. 2; @oak].\r\n\r\n[@{o'brien}]\r\n",
        ),
        (
            "paper.typ",
            "@fen[p. 2] #cite(<fen>) @oak\n",
            "#cite(label(\"o'brien\"), supplement: [p. 2]) #cite(label(\"o'brien\")) @oak\n",
        ),
    ];
    for (name, before, after) in drafts {
        pair.write(name, before);
        let result = pair.json(&["--document", name, "--change-text", "--yes"]);
        assert_eq!(result["review"]["text"]["count"], 2, "{name}");
        assert_eq!(pair.read(name), after);
        let token = result["undos"][0]["token"].as_str().unwrap();
        assert!(pair.run(&["undo", name, token]).status.success(), "{name}");
        assert_eq!(pair.read(name), before);
    }
    // A supplement with code cannot move into another call.
    let paper = "@fen[#here()]\n";
    pair.write("paper.typ", paper);
    let refusal = pair.refused(&["--document", "paper.typ", "--change-text"]);
    assert!(refusal["message"].as_str().unwrap().contains("paper.typ:1"));
    assert_eq!(pair.read("paper.typ"), paper);
}
