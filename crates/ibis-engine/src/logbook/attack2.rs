//! What Astra's second attack found, and what held. The first round's fixture is private to attack.rs.
//! Keep its isolated HOME here too, including for Better BibTeX discovery.
use super::*;
use crate::test_support::TestHome;
use crate::write::{project, undo};
use ibis_core::contract::{Language, Record as Work};
use std::fs;
use std::process::Command;

fn test_command(cmd: &mut Command, name: &str) {
    cmd.args(["--exact", &format!("logbook::attack2::{name}"), "--nocapture"]);
}

fn run(cmd: &mut Command) {
    let output = cmd.output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

macro_rules! probe {
    ($name:ident, $p:ident, $body:block) => {
        #[test]
        fn $name() {
            let name = stringify!($name);
            if std::env::var("IBIS_ATTACK2").as_deref() != Ok(name) {
                let home = TestHome::new().unwrap();
                let mut cmd = home.command(std::env::current_exe().unwrap());
                test_command(&mut cmd, name);
                run(cmd.env("IBIS_ATTACK2", name));
                return;
            }
            let $p = Paper::new();
            $body
        }
    };
}

struct Paper {
    _dir: tempfile::TempDir,
    path: PathBuf,
    store: Proposals,
    book: Logbook,
}

impl Paper {
    fn new() -> Self {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("refs.bib");
        fs::write(&path, "").unwrap();
        let store = Proposals::beside(&dir.path().join("settings.json"));
        Self {
            _dir: dir,
            path,
            book: store.logbook(),
            store,
        }
    }

    fn save(&self, text: &str) {
        fs::write(&self.path, text).unwrap()
    }

    fn read(&self) -> String {
        fs::read_to_string(&self.path).unwrap()
    }

    fn works(&self, keys: &[&str]) -> Vec<Work> {
        let source = self.path.with_file_name("library.bib");
        let text: String = keys
            .iter()
            .map(|k| {
                format!("@book{{{k},title={{Invented {k}}},author={{Vale, Ada}},year=2026,doi={{10.5555/{k}}}}}\n")
            })
            .collect();
        fs::write(&source, text).unwrap();
        let read = project::keys(&source, None);
        keys.iter().map(|k| read.record(k).unwrap().clone()).collect()
    }

    fn attempt(&self, keys: &[&str]) -> Result<Option<project::Appended>, WriteError> {
        let works = self.works(keys);
        let file = project::fresh(&self.path, None)?;
        project::append(
            &self.store,
            &file,
            &works.iter().collect::<Vec<_>>(),
            &|| true,
            &Cancellation::default(),
        )
    }

    fn add(&self, keys: &[&str]) -> Fingerprint {
        self.attempt(keys).unwrap().unwrap().undo
    }

    fn undo(&self, id: &Fingerprint) -> Result<undo::Undone, WriteError> {
        undo::undo(&self.store, &self.path, id, &Cancellation::default())
    }

    fn news(&self) -> Option<String> {
        self.store.interrupted(Language::English)
    }

    fn engine(&self) -> crate::Engine {
        crate::Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(self.path.with_file_name("settings.json"))
            .with_documents_in_process()
    }
}

const TREE: &str = "@book{cedar,title={Invented Cedar}}\n";
const LEAF: &str = "@inbook{leaf,crossref={cedar}}\n";
const OAK: &str = "@book{oak,title={Invented Oak}}\n";

fn plan(steps: Vec<Step>) -> Change {
    Change {
        action: "invent".into(),
        title: "Invent".into(),
        proposed_by: None,
        answers: None,
        yes: Fingerprint::of_bytes(b"shown"),
        renamed: vec![],
        undo: Undo::Here,
        steps,
    }
}

impl Paper {
    fn list(&self, name: &str, text: &str) -> Step {
        let path = self.path.with_file_name(name);
        fs::write(&path, "").unwrap();
        bib::step(&path.canonicalize().unwrap(), Some(""), text).unwrap()
    }

    fn draft(&self, name: &str, text: impl AsRef<[u8]>) {
        fs::write(self.path.with_file_name(name), text).unwrap();
    }

    fn keep_cedar(&self, id: &Fingerprint) {
        let result = self.undo(id);
        assert!(self.read().contains("@book{cedar,"), "Undo returned {result:?}");
    }

    // A stop after the durable Undo line, before the first write.
    fn start_undo(&self, _files: &Locked, id: &Fingerprint) -> Record {
        let _turn = self.book.turn().unwrap();
        let open = self.book.dir.join(format!("{OPEN}{}", id.as_str()));
        disk::rename(&self.book.place(id), &open).unwrap();
        let undo = Line::Undo {
            originals: vec![],
            states: vec![vec![State::TakingBack]],
            marks: vec![Some(Fingerprint::of_bytes(b""))],
            at: now(),
        };
        self.book.add(id, &undo, true).unwrap();
        self.book.record(id).unwrap()
    }
}

probe!(typst_cite_in_a_printed_binding, p, {
    let id = p.add(&["cedar"]);
    p.draft(
        "book.typ",
        "#let source = cite(<cedar>)\n#source\n#bibliography(\"refs.bib\")",
    );
    p.keep_cedar(&id);
});

probe!(natbib_alias_is_a_citation, p, {
    let id = p.add(&["cedar"]);
    p.draft(
        "book.tex",
        r"\defcitealias{cedar}{Study I}\citepalias{cedar}\bibliography{refs}",
    );
    p.keep_cedar(&id);
});

probe!(utf16_is_not_a_clean_negative, p, {
    let id = p.add(&["cedar"]);
    let text: Vec<_> = "\u{feff}See [@cedar]."
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    p.draft("book.Rmd", text);
    p.keep_cedar(&id);
});

#[cfg(unix)]
probe!(a_text_of_a_kind_ibis_cannot_scan_keeps_what_it_names, p, {
    let id = p.add(&["cedar"]);
    for (name, text) in [
        ("thesis.lyx", "LatexCommand cite\nkey \"cedar\"\n"),
        ("thesis.Rnw", "See \\cite{cedar}."),
        ("notes.org", "See [cite:@cedar]."),
        ("notes.ipynb", "{\"source\": [\"See [@cedar].\"]}"),
    ] {
        p.draft(name, text);
        p.keep_cedar(&id);
        fs::remove_file(p.path.with_file_name(name)).unwrap();
    }
    // Neither what LaTeX makes, a copy of the list, a picture nor another key.
    p.draft("thesis.aux", "\\citation{cedar}");
    p.draft("refs.bib.ibis-backup-1", TREE);
    p.draft("scan.raw", b"\0\0 cedar ");
    p.draft("other.lyx", "key \"cedar-east\"");
    p.undo(&id).unwrap();
    assert!(!p.read().contains("cedar"));
});

probe!(absolute_tex_include_has_a_relative_namesake, p, {
    let id = p.add(&["cedar"]);
    let dir = p.path.parent().unwrap();
    let real = dir.join("parts/one.tex");
    fs::create_dir(dir.join("parts")).unwrap();
    fs::write(&real, r"\cite{cedar}").unwrap();
    // A relative file is no evidence about the absolute input.
    let root = real.ancestors().last().unwrap();
    let shadow = dir.join(real.strip_prefix(root).unwrap());
    fs::create_dir_all(shadow.parent().unwrap()).unwrap();
    fs::write(shadow, "% no citations").unwrap();
    p.draft("book.tex", format!("\\input{{{}}}", real.display()));
    p.keep_cedar(&id);
});

probe!(recovery_rewinds_a_save_made_after_a_good_swap, p, {
    let before = Fingerprint::of_bytes(b"");
    let after = Fingerprint::of_bytes(TREE.as_bytes());
    // The file that came out was exactly the expected one. The editor saw
    // the new entry and saved a further change before recovery.
    let aside = file::aside(&p.path, &before, &after).unwrap();
    fs::write(aside, "").unwrap();
    let latest = format!("{TREE}% Correction after the swap\n");
    p.save(&latest);
    file::settle_beside(&p.store.lock().unwrap(), &p.path).unwrap();
    assert_eq!(p.read(), latest, "report: {:?}", p.news());
});

probe!(open_links_reserve_keys_during_a_rename, p, {
    use crate::request::BibRequest;
    use crate::write::{KeyStyle, bibtools::BibResult};
    let engine = p.engine();
    let fix = |apply| {
        engine
            .bib(
                &BibRequest::Fix {
                    path: p.path.clone(),
                    keys: Some(KeyStyle::AuthorYear),
                    documents: vec![],
                    journals: false,
                    capitals: false,
                    sort: false,
                    files: false,
                    pdfs: false,
                    missing_keys: false,
                    set: vec![],
                    apply,
                },
                &Cancellation::default(),
            )
            .unwrap()
    };
    for link in ["crossref", "xref", "xdata", "related", "entryset"] {
        let leaf = format!("@inbook{{leaf,{link}={{Vale2024}}}}\n");
        p.save(&(leaf.clone() + "@book{other,author={Vale, Ada},year=2024,title={Rocks}}\n"));
        let BibResult::Preview(plan) = fix(None) else {
            panic!("{link}")
        };
        assert!(matches!(fix(Some(plan.changes.confirm)), BibResult::Applied(_)));
        let saved = p.read();
        assert!(
            saved.starts_with(&leaf) && saved.contains("@book{vale2024a,"),
            "{saved}"
        );
    }
});

probe!(open_links_follow_the_string_in_force_at_the_entry, p, {
    let text = "@string{s={o}}\n@inbook{leaf,title={Leaves},crossref=s # {ak}}\n@string{s={x}}\n";
    p.save(text);
    assert!(p.attempt(&["oak"]).is_err());
    assert_eq!(p.read(), text);
    p.add(&["xak"]);
    let unread = "@inbook{leaf,title={Leaves},crossref=unknown # {ak}}\n";
    p.save(unread);
    let Err(error) = p.attempt(&["oak"]) else {
        panic!("unread link")
    };
    assert_eq!(error.kind(), WriteProblem::Damaged);
    assert_eq!(p.read(), unread);
});

probe!(open_links_in_another_list_keep_a_parent_on_undo, p, {
    let id = p.add(&["cedar"]);
    p.draft("parts.bib", LEAF);
    p.draft("paper.tex", "\\cite{leaf}\n\\bibliography{parts,refs}\n");
    let before = p.read();
    let undo = p.undo(&id).unwrap();
    assert_eq!(p.read(), before);
    assert_eq!(undo.claims[0].is, Became::Used);
    assert!(undo.claims[0].by.as_ref().unwrap().contains("parts.bib"));
    p.draft("paper.tex", "\\bibliography{refs}\n");
    p.undo(&id).unwrap();
    assert_eq!(p.read(), "");
});

probe!(undo_rechecks_a_new_crossref_before_removing_its_parent, p, {
    let id = p.add(&["cedar"]);
    let record = p.book.record(&id).unwrap();
    let step = &record.change.steps[0];
    let carrier = step.document.carrier().unwrap();
    let moves = [Move {
        edit: &step.edits[0],
        back: true,
    }];
    let review = carrier.review(&p.store, &moves, &[]).unwrap();
    assert!(review.needed.is_empty());
    let files = p.store.lock().unwrap();
    let record = p.start_undo(&files, &id);
    let step = record.asked(0);
    let permit = permit(&id, &record, 0, true).unwrap();
    let mut order = step.order(&permit, &record.states[0]);
    order.input = review.input;
    p.save(&(p.read() + "@inbook{leaf,crossref={cedar}}\n"));
    let _ = carrier.carry_out(&order, &|_| permit.check());
    assert!(p.read().contains("@book{cedar,"));
});

probe!(an_older_success_does_not_turn_a_cancelled_retry_into_a_write, p, {
    let id = p.add(&["cedar", "elm"]);
    p.draft("draft.md", "See [@cedar].");
    p.undo(&id).unwrap();
    assert!(p.read().contains("cedar") && !p.read().contains("elm"));
    p.draft("draft.md", "");
    let cancel = Cancellation::default();
    cancel.cancel();
    if let Ok(result) = undo::undo(&p.store, &p.path, &id, &cancel) {
        let words = crate::catalogue::left(Some(Language::English), &[], &result.claims);
        assert!(
            !result
                .claims
                .iter()
                .any(|c| matches!(c.is, Became::Done | Became::TakenBack)),
            "{words:?}"
        );
    }
});

// An earlier change names a draft on a drive that is off, or in a folder that
// hasn't synced. Nobody can tell what it cites.
probe!(a_known_draft_that_is_away_is_not_a_clean_negative, p, {
    let id = p.add(&["cedar"]);
    let list = p.path.canonicalize().unwrap();
    let elsewhere = crate::test_support::scratch().unwrap();
    let draft = elsewhere.path().canonicalize().unwrap().join("second.bib");
    fs::write(&draft, "").unwrap();
    let text = p.read();
    let steps = vec![
        bib::step(&list, Some(&text), &format!("{text}\n@book{{elm,title={{Elm}}}}\n")).unwrap(),
        bib::step(&draft, Some(""), TREE).unwrap(),
    ];
    let files = p.store.lock().unwrap();
    let mut change = plan(steps);
    // Any other document stands in for a manuscript here: only its path counts.
    let away = draft.with_file_name("draft.md");
    change.steps[1].document = Document::Bib { path: away.clone() };
    let other = p.book.begin(change).unwrap();
    let known = p.book.documents_with(&Document::Bib { path: list });
    assert_eq!(known, [away]);
    drop((files, other));
    let cited = needed::Cited::around(&p.store, &p.path.canonicalize().unwrap(), ["cedar".into()], &[]);
    assert!(
        cited.need("cedar").is_some(),
        "a draft that is away counts as one that doesn't cite"
    );
    let _ = id;
});

probe!(a_merge_forgets_a_draft_it_read_outside_the_folder, p, {
    use crate::{request::BibRequest, write::bibtools::BibResult};
    let id = p.add(&["cedar"]);
    let other = p.path.with_file_name("more.bib");
    let elsewhere = crate::test_support::scratch().unwrap();
    let draft = elsewhere.path().join("draft.md");
    fs::write(&other, "@book{elm,title={New trees}}\n").unwrap();
    fs::write(&draft, "See [@cedar].").unwrap();
    let engine = p.engine();
    let cancel = Cancellation::default();
    assert!(
        engine
            .manuscript_citations(&draft, &cancel)
            .unwrap()
            .places
            .iter()
            .any(|(key, _)| key == "cedar")
    );
    let merge = |apply| {
        engine
            .bib(
                &BibRequest::Merge {
                    path: p.path.clone(),
                    other: other.clone(),
                    documents: vec![draft.clone()],
                    change_text: false,
                    take: vec![],
                    leave: vec![],
                    revision: None,
                    apply,
                },
                &cancel,
            )
            .unwrap()
    };
    let BibResult::Preview(preview) = merge(None) else {
        panic!("no review")
    };
    assert!(matches!(merge(Some(preview.changes.confirm)), BibResult::Applied(_)));
    p.keep_cedar(&id);
});

probe!(ordinary_citations_and_cyclic_inputs_keep_only_the_keys_they_use, p, {
    let id = p.add(&["cedar", "pine", "oak", "birch", "elm", "ash", "fir", "yew"]);
    fs::create_dir(p.path.with_file_name("parts")).unwrap();
    p.draft("book.tex", r"\input{parts/one}");
    p.draft(
        "parts/one.tex",
        r"\input{book}\citep[see][p. 5]{cedar,pine} % \cite{yew}",
    );
    p.draft("paper.typ", "@oak and #cite(<birch>) // @yew");
    p.draft("chapter.Rmd", "See [-@elm] and @{ash}.");
    p.draft("more.qmd", "See [@fir].");
    let answer = p.undo(&id).unwrap();
    for claim in &answer.claims {
        let expected = if claim.spot == "yew" {
            Became::TakenBack
        } else {
            Became::Used
        };
        assert_eq!(claim.is, expected, "{claim:?}");
    }
    assert_eq!(answer.claims.len(), 8);
});

probe!(a_huge_include_leaves_the_entry_until_it_can_be_read, p, {
    let id = p.add(&["cedar"]);
    fs::create_dir(p.path.with_file_name("parts")).unwrap();
    p.draft("paper.tex", r"\input{parts/one}");
    let part = p.path.with_file_name("parts/one.tex");
    fs::File::create(&part)
        .unwrap()
        .set_len(ibis_core::contract::MAX_TEXT_BYTES as u64 + 1)
        .unwrap();
    assert_eq!(p.undo(&id).unwrap().claims[0].is, Became::CantTell);
    fs::write(part, "% clear").unwrap();
    assert_eq!(p.undo(&id).unwrap().claims[0].is, Became::TakenBack);
});

#[cfg(unix)]
probe!(a_linked_include_is_not_a_clean_negative, p, {
    let id = p.add(&["cedar"]);
    fs::create_dir(p.path.with_file_name("parts")).unwrap();
    p.draft("paper.tex", r"\input{parts/one}");
    p.draft("parts/real.tex", r"\cite{cedar}");
    std::os::unix::fs::symlink("real.tex", p.path.with_file_name("parts/one.tex")).unwrap();
    p.keep_cedar(&id);
});

#[path = "../../../ibis-sources/tests/support/office.rs"]
mod office;

probe!(a_neighbouring_office_draft_that_ibis_can_read, p, {
    for (file, bytes) in [
        ("draft.docx", office::docx("<w:p><w:r><w:t>[@cedar]</w:t></w:r></w:p>")),
        ("draft.odt", office::odt("<text:p>[@cedar]</text:p>")),
    ] {
        let paper = Paper::new();
        let id = paper.add(&["cedar"]);
        paper.draft(file, bytes);
        let found = p
            .engine()
            .manuscript_citations(&paper.path.with_file_name(file), &Cancellation::default())
            .unwrap();
        assert!(found.places.iter().any(|(key, _)| key == "cedar"));
        paper.keep_cedar(&id);
    }
});

probe!(a_draft_outside_the_search_needs_a_scope_notice, p, {
    let id = p.add(&["cedar"]);
    let elsewhere = crate::test_support::scratch().unwrap();
    fs::write(elsewhere.path().join("draft.md"), "See [@cedar].").unwrap();
    let result = p.undo(&id).unwrap();
    let words = crate::catalogue::left(Some(Language::English), &[], &result.claims).unwrap();
    if !p.read().contains("cedar") {
        let plain = words.replace(['\u{2068}', '\u{2069}'], "");
        assert_ne!(plain, "Took back cedar.", "no indication of which drafts were checked");
    }
});

probe!(a_duplicate_after_append_spares_the_other_independent_undo, p, {
    for key in ["cedar", "Cedar"] {
        let id = p.add(&["cedar", "elm"]);
        let second = format!("@book{{{key},title={{Other work}}}}\n");
        p.save(&(p.read() + &second));
        p.undo(&id).unwrap();
        let now = p.read();
        assert!(
            now.contains(&second) && now.matches("@book{").count() == 2 && !now.contains("elm"),
            "{now}"
        );
        p.save("");
    }
});

probe!(a_second_definition_of_a_string_does_not_block_an_independent_edit, p, {
    let first = "@string{press={Cove}}\n";
    let after = format!("{first}\n{TREE}");
    let step = bib::step(&p.path.canonicalize().unwrap(), Some(""), &after).unwrap();
    let id = p
        .book
        .make(&p.store.lock().unwrap(), plan(vec![step]), &|| Ok(()))
        .unwrap()
        .change;
    let second = "@string{PRESS={Valley}}\n";
    p.save(&(p.read() + second));
    p.undo(&id).unwrap();
    let now = p.read();
    assert!(
        now.contains(first.trim()) && now.contains(second.trim()) && !now.contains("cedar"),
        "{now}"
    );
});

#[cfg(target_os = "linux")]
probe!(replacement_preserves_the_posix_access_list, p, {
    // The ACL mask is the group mode bits. The owning group itself has no access.
    let Ok(set) = Command::new("setfacl")
        .args(["-m", "g::---,m::r--"])
        .arg(&p.path)
        .output()
    else {
        return;
    };
    if !set.status.success() {
        return;
    }
    let acl = || Command::new("getfacl").arg("-c").arg(&p.path).output().unwrap().stdout;
    let original = acl();
    p.add(&["cedar"]);
    assert_eq!(acl(), original);
});

probe!(two_temporary_refusals_do_not_hide_an_undo_forever, p, {
    let id = p.add(&["cedar"]);
    let engine = p.engine();
    let settings = p.path.with_file_name("settings.json");
    p.draft("draft.tex", r"\input{missing}");
    for _ in 0..2 {
        let result = engine
            .undo_named(&settings, Some(&id), &Cancellation::default())
            .unwrap();
        assert_eq!(result.claims[0].is, Became::CantTell);
    }
    p.draft("missing.tex", "% Located again");
    let offered = undo::offer(&p.store, &id).is_some();
    p.undo(&id).unwrap();
    assert!(offered && p.read().is_empty());
});

probe!(a_child_added_while_undo_reads_the_drafts, p, {
    let id = p.add(&["cedar"]);
    fn child(path: &Path) {
        let text = fs::read_to_string(path).unwrap();
        fs::write(path, text + "@inbook{leaf,crossref={cedar}}\n").unwrap();
    }
    laws::when(&p.path.canonicalize().unwrap(), "asked", child);
    p.keep_cedar(&id);
    assert!(p.read().contains("@inbook{leaf"));
});

probe!(a_draft_named_like_a_mac_file_counts, p, {
    let id = p.add(&["cedar"]);
    p.draft("._draft.md", "[@cedar]");
    p.keep_cedar(&id);
});

impl Paper {
    fn revise(&self, before: &str, after: &str) -> Fingerprint {
        self.save(before);
        let step = bib::step(&self.path.canonicalize().unwrap(), Some(before), after).unwrap();
        self.book
            .make(&self.store.lock().unwrap(), plan(vec![step]), &|| Ok(()))
            .unwrap()
            .change
    }
}

probe!(returning_a_key_that_was_reused_would_make_two_owners, p, {
    for other in [
        "@book{cedar,title={Other}}",
        "@book{CEDAR,title={Other}}",
        "@book{o,ids={Cedar}}",
    ] {
        let after = TREE.replace("cedar", "pine");
        let id = p.revise(TREE, &after);
        let theirs = after + other;
        p.save(&theirs);
        let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
        assert_eq!(claims[0].is, Became::Changed);
        assert_eq!(p.read(), theirs);
    }
});

probe!(undo_of_a_whole_file_keeps_later_whitespace, p, {
    let other = "@book{ash,title={Ash}}\n";
    let sorted = other.to_owned() + TREE;
    let id = p.revise(&(TREE.to_owned() + other), &sorted);
    let theirs = format!("\n{sorted}\n");
    p.save(&theirs);
    let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::Changed);
    assert_eq!(p.read(), theirs);
});

probe!(a_keyless_entry_returning_twice_must_not_hold_an_independent_edit, p, {
    let blank = "@book{,title={Maple}}\n";
    let keyed = blank.replace("{,", "{maple,");
    let id = p.revise(blank, &(keyed.clone() + "\n" + TREE));
    let theirs = format!("{keyed}{blank}{blank}");
    p.save(&(theirs.clone() + "\n" + TREE));
    let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(
        claims.iter().map(|c| c.is).collect::<Vec<_>>(),
        [Became::Changed, Became::TakenBack]
    );
    assert_eq!(p.read(), theirs);
});

probe!(crossref_to_a_longer_key_does_not_use_its_prefix, p, {
    let id = p.add(&["cedar"]);
    let child = "@inbook{child,crossref={cedar-east}}\n";
    p.save(&(p.read() + child));
    p.undo(&id).unwrap();
    assert_eq!(p.read(), child);
});

probe!(a_macro_alias_can_take_over_the_citation, p, {
    let id = p.add(&["cedar"]);
    let other = "@string{stem={ce}}\n@book{other,ids=stem # {dar}}\n";
    let both = p.read() + other;
    p.save(&both);
    let claims = p.book.undo(&p.store.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::Changed);
    assert_eq!(p.read(), both);
});

probe!(
    a_later_step_must_not_cite_a_parent_lost_during_an_independent_step,
    p,
    {
        let parent = p.list("refs.bib", TREE);
        let other = p.list("other.bib", OAK);
        let mut child = p.list("child.bib", LEAF);
        child.edits[0].needs.push((0, 0));
        laws::when(other.document.file().unwrap(), "carried", |path| {
            fs::write(path.with_file_name("refs.bib"), "% Removed by a co-author\n").unwrap();
        });
        let change = plan(vec![parent, other, child]);
        let made = p.book.make(&p.store.lock().unwrap(), change, &|| Ok(())).unwrap();
        assert_eq!(made.claims[2].is, Became::NotDone);
        assert_eq!(p.read(), "% Removed by a co-author\n");
        assert_eq!(fs::read_to_string(p.path.with_file_name("other.bib")).unwrap(), OAK);
        assert_eq!(fs::read_to_string(p.path.with_file_name("child.bib")).unwrap(), "");

        // A newly created parent counts until someone replaces that file,
        // even if the replacement has the very same bytes.
        let parent_path = p.path.canonicalize().unwrap().with_file_name("new.bib");
        for replace in [false, true] {
            let parent = bib::step(&parent_path, None, TREE).unwrap();
            let mut child = p.list("child.bib", LEAF);
            child.edits[0].needs.push((0, 0));
            if replace {
                laws::when(child.document.file().unwrap(), "carry", |path| {
                    let parent = path.with_file_name("new.bib");
                    fs::rename(&parent, path.with_file_name("original.bib")).unwrap();
                    fs::write(parent, TREE).unwrap();
                });
            }
            let change = plan(vec![parent, child]);
            let made = p.book.make(&p.store.lock().unwrap(), change, &|| Ok(())).unwrap();
            assert_eq!(made.claims[1].is, if replace { Became::NotDone } else { Became::Done });
            assert_eq!(
                fs::read_to_string(p.path.with_file_name("child.bib")).unwrap(),
                if replace { "" } else { LEAF }
            );
            fs::remove_file(&parent_path).unwrap();
        }
    }
);

probe!(an_unknown_dependent_can_still_need_its_parent, p, {
    let parent = p.list("refs.bib", TREE);
    let mut child = p.list("child.bib", LEAF);
    child.edits[0].needs.push((0, 0));
    let change = plan(vec![parent, child]);
    let files = p.store.lock().unwrap();
    let id = p.book.begin(change.clone()).unwrap();
    for (at, step) in change.steps.iter().enumerate() {
        let permit = p.book.start(&id, at).unwrap();
        let order = step.order(&permit, &[State::Started]);
        step.document
            .carrier()
            .unwrap()
            .carry_out(&order, &|_| permit.check())
            .unwrap();
        // The second document took the write but its answer was lost.
        p.book
            .ended(&permit, if at == 0 { State::Done } else { State::Unknown })
            .unwrap();
    }
    let claims = p.book.undo(&files, &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::CantTell);
    assert_eq!(p.read(), TREE);
    assert_eq!(fs::read_to_string(p.path.with_file_name("child.bib")).unwrap(), LEAF);
});

probe!(undo_waits_for_an_open_change_on_the_same_document, p, {
    let id = p.revise("", TREE);
    let files = p.store.lock().unwrap();
    let step = bib::step(&p.path.canonicalize().unwrap(), Some(TREE), &format!("{TREE}{OAK}")).unwrap();
    let open = p.book.begin(plan(vec![step])).unwrap();
    let permit = p.book.start(&open, 0).unwrap();
    let undo = || p.book.undo(&files, &id, &Default::default());
    assert_eq!(undo().unwrap_err().kind(), WriteProblem::Busy);
    assert_eq!(p.read(), TREE);
    p.book.ended(&permit, State::NotDone).unwrap();
    assert_eq!(undo().unwrap()[0].is, Became::TakenBack);
    assert_eq!(p.read(), "");
});

probe!(a_partial_undo_reports_the_file_it_already_changed, p, {
    let first = p.list("refs.bib", TREE);
    let last = p.list("other.bib", OAK);
    let files = p.store.lock().unwrap();
    let id = p.book.make(&files, plan(vec![first, last]), &|| Ok(())).unwrap().change;
    laws::when(&p.path.canonicalize().unwrap(), "carry", |path| {
        fs::rename(path, path.with_file_name("away.bib")).unwrap();
    });
    let claims = p.book.undo(&files, &id, &Default::default()).unwrap();
    let said: Vec<_> = claims.iter().map(|claim| (claim.spot.as_str(), claim.is)).collect();
    assert_eq!(said, [("cedar", Became::Unknown), ("oak", Became::TakenBack)]);
    assert_eq!(fs::read_to_string(p.path.with_file_name("away.bib")).unwrap(), TREE);
    assert_eq!(fs::read_to_string(p.path.with_file_name("other.bib")).unwrap(), "");
});

probe!(a_permit_for_one_step_cannot_write_another_in_the_same_file, p, {
    let first = p.list("refs.bib", TREE);
    let other = p.list("refs.bib", OAK);
    let files = p.store.lock().unwrap();
    assert!(project::make(&files, plan(vec![first.clone(), other.clone()]), &|| Ok(())).is_err());
    assert_eq!(p.read(), "");
    let id = p.book.begin(plan(vec![first])).unwrap();
    let permit = p.book.start(&id, 0).unwrap();
    let order = other.order(&permit, &[State::Started]);
    assert!(
        other
            .document
            .carrier()
            .unwrap()
            .carry_out(&order, &|_| permit.check())
            .is_err()
    );
    assert_eq!(p.read(), "");
});
