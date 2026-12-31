use super::*;
use ibis_core::contract::Language;
use ibis_core::contract::system_actions::AiAdditionDecision;
use serde_json::json;
use std::fs;

const BIB: &str = "% Invented library\r\n@book{atlas, title={An Invented Atlas}}\r\n";

struct Fixture {
    _dir: tempfile::TempDir,
    bib: PathBuf,
    settings: PathBuf,
    engine: Engine,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bib = dir.path().join("lanterns.bib");
        let settings = dir.path().join("settings.json");
        fs::write(&bib, BIB).unwrap();
        // Tests stay offline: no lookup reaches a real server.
        fs::write(&settings, r#"{"online_actions":false}"#).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&bib, &Cancellation::default()).unwrap();
        Self {
            _dir: dir,
            bib,
            settings,
            engine,
        }
    }

    fn add(&self, app: &str, title: &str) -> Result<ReferenceRequest, WriteError> {
        let fields = json!({
            "type":"article-journal", "title":title, "author":[{"family":"Çelik","given":"Defne","suffix":"Jr."}],
            "issued":{"date-parts":[[2024,5]]},"keyword":"invented signals"
        })
        .as_object()
        .unwrap()
        .clone();
        self.engine.add_from_ai(
            &self.settings,
            Some(app),
            "Invented untrusted name",
            AddReference {
                library: None,
                identifier: None,
                fields,
            },
            &Cancellation::default(),
        )
    }

    fn decide(&self, choice: AiAdditionDecision) -> Result<(), WriteError> {
        self.engine
            .review_ai_addition(&self.settings, choice, &Cancellation::default())
    }

    fn state(&self) -> ibis_core::contract::system_actions::AiAdditionState {
        review_state(&self.settings, Language::default(), 0).unwrap()
    }
}

#[test]
#[cfg(target_os = "linux")]
fn nothing_is_written_through_a_link_off_this_computers_disks() {
    // `/proc` stands in for a network folder: it is no disk of this computer,
    // so a path there stays as typed, and `self` and `root` in it are links.
    let work = Fixture::new();
    let real = ibis_sources::real_path(&work.bib).unwrap();
    let through = Path::new("/proc/self/root").join(real.strip_prefix("/").unwrap());
    let typed = Chosen::file(&through).unwrap();
    assert_eq!(*typed, *through);
    assert_eq!(Target::standing(typed).unwrap_err(), WriteProblem::LinkMoved.into());
    assert!(Target::standing(Chosen::file(&real).unwrap()).is_ok());
}

#[test]
#[cfg(unix)]
fn a_library_reached_through_a_linked_folder_takes_additions() {
    use std::os::unix::fs::symlink;
    let work = Fixture::new();
    let root = ibis_sources::real_path(work.bib.parent().unwrap()).unwrap();
    let (link, real, moved) = (root.join("Dropbox"), root.join("real"), root.join("CloudStorage"));
    fs::create_dir(&real).unwrap();
    fs::write(real.join("papers.bib"), BIB).unwrap();
    // Saved as the person picked it, through the link.
    symlink(&real, &link).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .open_file(&link.join("papers.bib"), &Cancellation::default())
        .unwrap();
    let work = Fixture { engine, ..work };
    let add = |title: &str| {
        let id = work.add("codex", title)?.id;
        work.decide(AiAdditionDecision::Add { id })
    };
    add("Quiet signals").unwrap();
    assert!(
        fs::read_to_string(real.join("papers.bib"))
            .unwrap()
            .contains("Quiet signals")
    );
    assert!(link.symlink_metadata().unwrap().is_symlink());
    // The cloud app moves the real folder while Ibis has the library open.
    fs::rename(&real, &moved).unwrap();
    symlink(&moved, &real).unwrap();
    let refused = add("Loud signals").unwrap_err();
    assert_eq!(refused.kind, WriteProblem::LinkMoved);
    let said = crate::catalogue::problem(refused.problem(), crate::catalogue::Audience::App);
    assert!(said.contains("Choose the file again"), "{said}");
    // The next read, as each opening of the picker or the Library makes, finds it.
    work.engine.reload_libraries(None, &Cancellation::default()).unwrap();
    add("Loud signals").unwrap();
    assert!(
        fs::read_to_string(moved.join("papers.bib"))
            .unwrap()
            .contains("Loud signals")
    );
}

#[test]
#[cfg(unix)]
fn a_folder_swapped_after_the_last_look_gets_no_write() {
    let work = Fixture::new();
    let root = ibis_sources::real_path(work.settings.parent().unwrap()).unwrap();
    let (folder, away, other) = (root.join("thesis"), root.join("away"), root.join("other"));
    for place in [&folder, &other] {
        fs::create_dir(place).unwrap();
        fs::write(place.join("refs.bib"), BIB).unwrap();
    }
    let target = Target::standing(Chosen::file(&folder.join("refs.bib")).unwrap()).unwrap();
    let store = Proposals::beside(&work.settings);
    // The new text waits in the first folder, so it can't reach the second.
    let swapped = bib::save(
        &store.lock().unwrap(),
        &target,
        BIB,
        "@book{b,title={Invented}}",
        ("fix-entries", "home-review-changes"),
        &Cancellation::default(),
        || {
            fs::rename(&folder, &away).unwrap();
            std::os::unix::fs::symlink(&other, &folder).unwrap();
            Ok(())
        },
    );
    assert_eq!(swapped.unwrap_err().kind(), WriteProblem::LinkMoved);
    for place in [away, other] {
        assert_eq!(fs::read_to_string(place.join("refs.bib")).unwrap(), BIB);
    }
}

#[test]
fn the_question_shows_the_exact_entry_through_its_last_word() {
    let mut shown = Vec::new();
    for end in ["Lantern", "Reed"] {
        let f = Fixture::new();
        let title = format!("<i>{}</i> {end}", "River ".repeat(34));
        let asked = f.add("codex", &title).unwrap();
        let question = f.state().confirmations.remove(0).explanation;
        f.decide(AiAdditionDecision::Add { id: asked.id }).unwrap();
        let text = fs::read_to_string(&f.bib).unwrap();
        let entry = text.strip_prefix(BIB).unwrap().trim();
        assert!(entry.contains(end) && question.contains(entry), "{question}");
        assert!(entry.contains(asked.preferred_key.as_deref().unwrap()));
        shown.push(question);
    }
    assert_ne!(shown[0], shown[1]);
}

#[test]
fn unverified_ai_addition_confirms_once_and_undo_preserves_crlf_and_later_entries() {
    use AiAdditionDecision::*;
    let fixture = Fixture::new();
    let proposal = fixture.add("codex", "Quiet signals").unwrap();
    assert_eq!(fixture.add("codex", "Quiet signals").unwrap().id, proposal.id);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
    let state = fixture.state();
    let confirmation = state.confirmations.into_iter().next().unwrap();
    assert_eq!(confirmation.id, proposal.id);
    assert!(confirmation.title.contains("Codex"));
    for text in [
        "Quiet signals",
        "Çelik 2024",
        "couldn’t check",
        "lanterns.bib",
        "type: article-journal",
        "author: Defne Çelik Jr.",
        "issued: 2024-05",
        "keyword: invented signals, Added by AI",
    ] {
        assert!(confirmation.explanation.contains(text), "{}", confirmation.explanation);
    }
    assert_eq!(state.count, 1);
    fixture
        .decide(Add {
            id: proposal.id.clone(),
        })
        .unwrap();
    let written = fs::read_to_string(&fixture.bib).unwrap();
    assert!(written.starts_with(BIB));
    assert!(
        written.contains("keywords = {invented signals, Added by AI}"),
        "{written}"
    );
    let state = fixture.state();
    assert!(state.confirmations.is_empty());
    assert_eq!(state.count, 1);
    let receipt = state.receipt.unwrap();
    assert_eq!(receipt.id, proposal.id);
    assert!(
        receipt.text.contains("Codex added") && receipt.text.contains("Çelik 2024"),
        "{}",
        receipt.text
    );
    fixture
        .decide(Acknowledge {
            id: proposal.id.clone(),
        })
        .unwrap();
    assert!(fixture.state().receipt.is_none());
    let later = "@book{later, title={An Invented Later Entry}}\r\n";
    fs::write(&fixture.bib, format!("{written}{later}")).unwrap();
    fixture.decide(Remove { id: proposal.id }).unwrap();
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), format!("{BIB}{later}"));
    assert_eq!(fixture.state().count, 0);
}

#[test]
fn two_ai_requests_can_be_reviewed_together_and_decided_out_of_order() {
    use AiAdditionDecision::*;
    let fixture = Fixture::new();
    let first = fixture.add("codex", "Invented river charts").unwrap();
    let second = fixture.add("codex", "Invented mountain maps").unwrap();
    let store = Proposals::beside(&fixture.settings);
    let status = |id| store.get(id).unwrap().status;

    // Opening and reopening the list must neither accept nor dismiss anything.
    for _ in 0..2 {
        let state = fixture.state();
        assert_eq!(state.count, 2);
        assert_eq!(state.confirmations.len(), 2);
        assert!(state.unreviewed.is_empty() && state.keep_all.is_none());
        for proposal in [&first, &second] {
            let row = state.confirmations.iter().find(|r| r.id == proposal.id).unwrap();
            assert!(row.explanation.contains("lanterns.bib"));
            assert!(row.explanation.contains(proposal.title()));
            assert_eq!(status(&proposal.id), ReviewState::Pending);
        }
        assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
    }

    fixture.decide(DontAdd { id: second.id.clone() }).unwrap();
    let saved = fs::read_to_string(store.path(&second.id)).unwrap();
    assert!(!saved.contains(second.title()));
    let remaining = fixture.state();
    assert_eq!(remaining.confirmations.len(), 1);
    assert_eq!(remaining.confirmations[0].id, first.id);
    assert_eq!(status(&second.id), ReviewState::Rejected);
    assert_eq!(status(&first.id), ReviewState::Pending);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);

    fixture.decide(Add { id: first.id.clone() }).unwrap();
    let written = fs::read_to_string(&fixture.bib).unwrap();
    assert!(written.starts_with(BIB) && written.contains(first.title()) && !written.contains(second.title()));
    let state = fixture.state();
    assert!(state.confirmations.is_empty());
    assert_eq!(state.unreviewed.len(), 1);
    assert_eq!(state.unreviewed[0].id, first.id);
    fixture.decide(Remove { id: first.id.clone() }).unwrap();
    assert_eq!(status(&first.id), ReviewState::Undone);
    assert_eq!(status(&second.id), ReviewState::Rejected);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
}

#[test]
fn disabled_apps_cannot_submit_or_commit_and_declining_never_writes() {
    use AiAdditionDecision::*;
    let fixture = Fixture::new();
    let pending = fixture.add("codex", "Quiet signals").unwrap();
    fs::write(&fixture.settings, r#"{"ai_grants":{"codex":{"adding_denied":true}}}"#).unwrap();
    assert_eq!(
        fixture.add("codex", "Loud signals").unwrap_err().kind,
        WriteProblem::AddingDisabled
    );
    assert_eq!(
        fixture.decide(Add { id: pending.id.clone() }).unwrap_err().kind,
        WriteProblem::AddingDisabled
    );
    let other = fixture.add("cursor", "Other signals").unwrap();
    // What the app asked before stays in the list, to say no to.
    let waiting = fixture.state().confirmations;
    assert_eq!(waiting.len(), Proposals::beside(&fixture.settings).to_confirm());
    let choices = |id: &str| waiting.iter().find(|row| row.id == id).unwrap().choices.len();
    assert_eq!((choices(&other.id), choices(&pending.id)), (2, 1));
    fixture.decide(DontAdd { id: other.id }).unwrap();
    fixture.decide(DontAdd { id: pending.id }).unwrap();
    assert!(fixture.state().confirmations.is_empty());
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
}

#[test]
fn a_yes_cannot_add_different_fields_under_the_same_request() {
    let fixture = Fixture::new();
    let request = fixture.add("codex", "Quiet signals").unwrap();
    let store = Proposals::beside(&fixture.settings);
    let path = store.path(&request.id);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    saved["change"]["fields"]["title"] = json!("Another study");
    fs::write(path, serde_json::to_vec(&saved).unwrap()).unwrap();
    assert_eq!(
        fixture
            .decide(AiAdditionDecision::Add { id: request.id })
            .unwrap_err()
            .kind(),
        WriteProblem::ProposalUnreadable
    );
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
}

#[test]
fn a_duplicate_written_while_confirmation_waits_is_refused() {
    let fixture = Fixture::new();
    let pending = fixture.add("codex", "Quiet signals").unwrap();
    let external =
        format!("{BIB}@article{{external, title={{Quiet signals}}, author={{Çelik, Defne}}, year={{2024}}}}\r\n");
    fs::write(&fixture.bib, &external).unwrap();
    assert_eq!(
        fixture
            .decide(AiAdditionDecision::Add { id: pending.id })
            .unwrap_err()
            .kind,
        WriteProblem::AlreadyInLibrary
    );
    assert!(fixture.state().confirmations.is_empty());
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), external);
}

#[test]
fn an_addition_that_could_not_be_written_still_waits() {
    use AiAdditionDecision::*;
    let fixture = Fixture::new();
    let id = fixture.add("codex", "Quiet signals").unwrap().id;
    let add = || fixture.decide(Add { id: id.clone() });
    // The drive with the library is away for a moment.
    let away = fixture.bib.with_extension("away");
    fs::rename(&fixture.bib, &away).unwrap();
    assert_eq!(add().unwrap_err().kind, WriteProblem::Unreadable);
    fs::rename(&away, &fixture.bib).unwrap();
    // Then no backup can be made, which only shows while writing.
    let backups = fixture.settings.with_file_name("library-backups");
    fs::write(&backups, "in the way").unwrap();
    assert_eq!(add().unwrap_err().kind, WriteProblem::BackupFailed);
    fs::remove_file(&backups).unwrap();
    assert_eq!(fixture.state().confirmations.into_iter().next().unwrap().id, id);
    add().unwrap();
    assert!(fs::read_to_string(&fixture.bib).unwrap().contains("Quiet signals"));
}

#[test]
fn no_copy_of_a_list_stays_while_citation_history_is_off() {
    let fixture = Fixture::new();
    let folder = fixture.settings.with_file_name("library-backups");
    let add = |title| {
        let id = fixture.add("codex", title).unwrap().id;
        fixture.decide(AiAdditionDecision::Add { id }).unwrap();
    };
    let copies = || {
        let folders = fs::read_dir(&folder).into_iter().flatten().flatten();
        let ours = folders.filter(|entry| entry.path().is_dir() && entry.file_name() != "Mine");
        ours.flat_map(|entry| fs::read_dir(entry.path()).unwrap()).count()
    };
    add("Quiet signals");
    assert_eq!(copies(), 1);
    // A stop can leave a copy under the name it had while it was written.
    let first = fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
    let cut_short = first.join("refs.bib.ibis-backup-9.tmp-1");
    fs::write(&cut_short, "Invented").unwrap();
    add("Still signals");
    assert_eq!(copies(), 2);
    fs::write(&cut_short, "Invented").unwrap();
    let record = fixture.settings.with_file_name("logbook").join("0.tmp-1");
    fs::write(&record, "Invented").unwrap();
    // What a person put there is not Ibis's to remove.
    let mine = folder.join("Mine/notes.ibis-backup-1");
    fs::create_dir(mine.parent().unwrap()).unwrap();
    fs::write(&mine, "Invented").unwrap();
    fs::write(folder.join("refs.bib.ibis-backup-2"), "Invented").unwrap();
    fs::write(&fixture.settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
    crate::recents::clear_disabled(&fixture.settings).unwrap();
    assert_eq!(copies(), 0);
    assert!(!record.exists());
    add("Loud signals");
    assert_eq!(copies(), 0);
    assert!(mine.exists() && folder.join("refs.bib.ibis-backup-2").exists());
    assert!(fs::read_to_string(&fixture.bib).unwrap().contains("Loud signals"));
}

/// The words of an added reference are kept for its Undo, and nowhere longer.
#[test]
fn the_words_of_an_addition_go_away_with_its_undo() {
    let fixture = Fixture::new();
    let store = Proposals::beside(&fixture.settings);
    let kept = |words: &str| {
        let files = fs::read_dir(store.logbook().dir()).unwrap().flatten();
        files
            .filter(|file| fs::read_to_string(file.path()).is_ok_and(|text| text.contains(words)))
            .count()
    };
    let add = |title: &str| {
        let added = fixture.add_by_person(json!({"type":"book", "title":title}));
        let AddOutcome::Added { proposal, .. } = added.unwrap() else {
            panic!("added")
        };
        proposal
    };
    // Taken back at once.
    let person = add("Hollow lanterns");
    assert!(kept("Hollow lanterns") > 0);
    let asked = fs::read(store.path(&person.id)).unwrap();
    let undo = |change: &Fingerprint| super::undo::undo(&store, &fixture.bib, change, &Cancellation::default());
    undo(person.change().unwrap()).unwrap();
    assert_eq!(kept("Hollow lanterns"), 0);
    // Stopped between the two, the next start finishes it.
    fs::write(store.path(&person.id), asked).unwrap();
    store.watch_replaced();
    assert_eq!(kept("Hollow lanterns"), 0);
    let removed = fixture.add("codex", "Quiet signals").unwrap();
    fixture
        .decide(AiAdditionDecision::Add { id: removed.id.clone() })
        .unwrap();
    fixture
        .decide(AiAdditionDecision::Remove { id: removed.id.clone() })
        .unwrap();
    assert_eq!(kept("Quiet signals"), 0);
    assert_eq!(store.get(&removed.id).unwrap().status, ReviewState::Undone);

    // Kept in the library, until 20 later changes end the Undo. A request that
    // still waits for a yes keeps its words.
    let waits = fixture.add("codex", "Patient signals").unwrap();
    let app = fixture.add("codex", "Loud signals").unwrap();
    fixture.decide(AiAdditionDecision::Add { id: app.id.clone() }).unwrap();
    add("Marsh lanterns");
    assert!(kept("Loud signals") > 0 && kept("Marsh lanterns") > 0);
    for at in 0..20 {
        add(&format!("Invented volume {at}"));
    }
    assert_eq!((kept("Loud signals"), kept("Marsh lanterns")), (0, 0));
    assert_eq!(store.get(&app.id).unwrap().status, ReviewState::Kept);
    assert_eq!(store.get(&waits.id).unwrap().status, ReviewState::Pending);
    fixture.decide(AiAdditionDecision::Add { id: waits.id }).unwrap();
    let list = fs::read_to_string(&fixture.bib).unwrap();
    assert!(
        ["Loud signals", "Marsh lanterns", "Patient signals"]
            .iter()
            .all(|title| list.contains(title))
    );
}

/// With Citation history off, an addition to a `.bib` that is stopped before
/// it is written leaves nothing on disk, nor does one from before.
#[test]
fn without_history_an_addition_never_waits_on_disk() {
    let fixture = Fixture::new();
    let store = Proposals::beside(&fixture.settings);
    let begin = || {
        let target = fixture.engine.add_destination(&fixture.settings, None).unwrap();
        let fields = json!({"type":"book", "title":"Hollow lanterns"});
        let request = ReferenceRequest::by_person(target, fields.as_object().unwrap().clone());
        store.lock().unwrap().create(request, vec![]).unwrap()
    };
    let before = begin();
    assert!(store.path(&before.id).exists());
    fs::write(&fixture.settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
    store.forget_history().unwrap();
    assert!(!store.path(&before.id).exists());
    let after = begin();
    assert!(!store.path(&after.id).exists());
    let added = fixture.add_by_person(json!({"type":"book", "title":"Hollow lanterns"}));
    let AddOutcome::Added { proposal, .. } = added.unwrap() else {
        panic!("added")
    };
    assert!(!store.path(&proposal.id).exists());
    super::undo::undo(
        &store,
        &fixture.bib,
        proposal.change().unwrap(),
        &Cancellation::default(),
    )
    .unwrap();
    assert!(!fs::read_to_string(&fixture.bib).unwrap().contains("Hollow"));
}

#[test]
fn an_addition_stopped_before_it_was_written_still_waits() {
    let fixture = Fixture::new();
    let mut proposal = fixture.add("codex", "Quiet signals").unwrap();
    // What a crash leaves after the journal is told and before the library is.
    proposal.status = ReviewState::Writing;
    proposal.receipt = Some(AddedTo::Bibtex {
        key: "celik2024".into(),
        pdf: None,
        change: Some(Fingerprint::of_bytes(b"invented")),
    });
    Proposals::beside(&fixture.settings).save(&proposal).unwrap();
    assert_eq!(
        fixture.state().confirmations.into_iter().next().unwrap().id,
        proposal.id
    );
    fixture.decide(AiAdditionDecision::Add { id: proposal.id }).unwrap();
    assert!(fs::read_to_string(&fixture.bib).unwrap().contains("Quiet signals"));
}

#[test]
fn a_changed_addition_cannot_be_removed_and_keep_all_skips_unverified_entries() {
    use AiAdditionDecision::*;
    let fixture = Fixture::new();
    let first = fixture.add("codex", "Quiet signals").unwrap();
    fixture.decide(Add { id: first.id.clone() }).unwrap();
    let second = fixture.add("codex", "Loud signals").unwrap();
    fixture.decide(Add { id: second.id.clone() }).unwrap();
    assert_eq!(fixture.state().count, 2);
    let external = fs::read_to_string(&fixture.bib)
        .unwrap()
        .replace("Quiet signals", "Revised quiet signals");
    fs::write(&fixture.bib, &external).unwrap();
    assert_eq!(
        fixture.decide(Remove { id: first.id }).unwrap_err().kind,
        WriteProblem::Changed
    );
    assert!(fixture.state().keep_all.is_none());
    assert_eq!(
        fixture.decide(KeepAll { ids: vec![second.id] }).unwrap_err().kind,
        WriteProblem::Decided
    );
    assert_eq!(fixture.state().count, 2);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), external);
}

#[test]
fn verified_agent_retries_share_one_review_and_commit_only_once() {
    let fixture = Fixture::new();
    // Start with an already resolved catalogue record, without a network lookup.
    let mut proposal = ReferenceRequest::by_person(
        fixture.engine.add_destination(&fixture.settings, None).unwrap(),
        json!({"type":"book","title":"Verified signals","DOI":"10.5555/signals"})
            .as_object()
            .unwrap()
            .clone(),
    );
    proposal.source = Some(Source {
        app: "codex".into(),
        name: "Codex".into(),
    });
    let submit = || {
        fixture
            .engine
            .submit_add(&fixture.settings, proposal.clone(), &Cancellation::default())
            .unwrap()
    };
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(submit);
        let b = submit();
        (a.join().unwrap(), b)
    });
    assert_eq!(a.id, b.id);
    assert_eq!(a.status, ReviewState::Pending);
    assert_eq!(fixture.state().confirmations.into_iter().next().unwrap().id, a.id);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
    let confirm = || fixture.decide(AiAdditionDecision::Add { id: a.id.clone() });
    confirm().unwrap();
    assert_eq!(confirm().unwrap_err().kind, WriteProblem::Decided);
    assert_eq!(
        fs::read_to_string(&fixture.bib)
            .unwrap()
            .matches("Verified signals")
            .count(),
        1
    );
}

#[test]
fn an_identifier_alone_is_refused_for_what_its_lookup_found() {
    let fixture = Fixture::new();
    let add = |identifier: &str| {
        fixture
            .engine
            .add_from_ai(
                &fixture.settings,
                Some("codex"),
                "Invented app",
                AddReference {
                    library: None,
                    identifier: Some(identifier.into()),
                    fields: Map::new(),
                },
                &Cancellation::default(),
            )
            .unwrap_err()
    };
    // With Online actions off, the DOI cannot be looked up.
    let off = add("10.5555/invented-lanterns");
    assert_eq!(off.kind, WriteProblem::LookupOff);
    let words = crate::catalogue::problem(off.problem(), crate::catalogue::Audience::Agent);
    assert!(words.contains("Online actions are off"), "{words}");
    // Free text is not an identifier at all.
    let text = add("lanterns at dusk");
    assert_eq!(text.problem().info.message.id, "refusal-invalid-field");
    assert!(crate::catalogue::problem(text.problem(), crate::catalogue::Audience::Agent).contains("`identifier`"));
}

#[test]
fn a_read_only_zotero_group_says_so_instead_of_asking_for_authorization() {
    let refusal = zotero::refused(403, "groups/7/items").unwrap();
    assert_eq!(refusal, WriteProblem::ZoteroReadOnly);
    assert!(zotero::refused(403, "users/0/items").is_none());
    assert!(zotero::refused(412, "groups/7/items").is_none());
}

#[test]
fn a_person_and_an_ai_app_add_with_one_key_rule_dialect_duplicate_rule_and_undo() {
    let dir = tempfile::tempdir().unwrap();
    let bib = dir.path().join("classic.bib");
    let settings = dir.path().join("settings.json");
    let original = "@article{fen2024Atlas,\n  title = {An Atlas of Lights},\n  author = {Fen, Rui},\n  journal = {Invented Studies},\n  year = {2024},\n}\n";
    fs::write(&bib, original).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file(&bib, &Cancellation::default()).unwrap();
    let fields = json!({
        "type":"article-journal", "title":"Quiet signals", "author":[{"family":"Çelik","given":"Defne"}],
        "issued":{"date-parts":[[2024]]}, "container-title":"Invented Letters"
    })
    .as_object()
    .unwrap()
    .clone();
    let target = Destination::Bibtex {
        file: bib::target(Chosen::saved(&ibis_sources::real_path(&bib).unwrap())).unwrap(),
    };
    let add = |review| {
        engine.add(
            &settings,
            ReferenceRequest::by_person(target.clone(), fields.clone()),
            review,
            None,
            &Cancellation::default(),
        )
    };
    let Ok(AddOutcome::Preview(preview)) = add(Review::Confirm {
        shown: None,
        create: false,
        also: None,
    }) else {
        panic!("a person's addition is shown first")
    };
    assert_eq!(fs::read_to_string(&bib).unwrap(), original);
    // The file's own key style and its classic field names.
    assert!(
        preview.contents.contains("@article{celik2024Quiet,"),
        "{}",
        preview.contents
    );
    assert!(
        preview.contents.contains("journal = {Invented Letters}"),
        "{}",
        preview.contents
    );
    assert!(!preview.contents.contains("journaltitle"), "{}", preview.contents);
    assert_eq!(preview.changes.entries.len(), 1);
    assert_eq!(
        preview.changes.entries[0].change,
        ibis_core::contract::change::EntryChangeKind::Added
    );
    let Ok(AddOutcome::Added { proposal, record, .. }) = add(Review::Confirm {
        shown: Some(preview.changes.confirm.clone()),
        create: false,
        also: None,
    }) else {
        panic!("the confirmed addition is made")
    };
    assert_eq!(record.unwrap().citation_key().unwrap(), Some("celik2024Quiet"));
    assert_eq!(
        fs::read_to_string(&bib).unwrap(),
        format!("{original}{}", preview.contents)
    );
    // The same work from an AI app meets the same duplicate rule.
    let refused = engine
        .add_from_ai(
            &settings,
            Some("codex"),
            "Invented app",
            AddReference {
                library: None,
                identifier: None,
                fields: fields.clone(),
            },
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(refused.kind(), WriteProblem::AlreadyInLibrary);
    assert!(matches!(
        add(Review::Confirm {
            shown: None,
            create: false,
            also: None
        }),
        Ok(AddOutcome::Existing(_))
    ));
    // The person's addition is undone through the journal, as AI review removes one.
    engine
        .undo_addition(&settings, &proposal.id, &Cancellation::default())
        .unwrap();
    assert_eq!(fs::read_to_string(&bib).unwrap(), original);
}

#[test]
fn every_write_refusal_reaches_front_ends_as_itself() {
    let schema = serde_json::to_value(schemars::schema_for!(WriteProblem)).unwrap();
    let names: Vec<&str> = schema["enum"]
        .as_array()
        .or_else(|| schema["oneOf"].as_array())
        .unwrap()
        .iter()
        .flat_map(|value| {
            value
                .as_str()
                .into_iter()
                .chain(value["enum"].as_array().into_iter().flatten().filter_map(Value::as_str))
                .chain(value["const"].as_str())
        })
        .collect();
    assert!(names.len() >= 32, "{names:?}");
    for name in names {
        let kind: WriteProblem = serde_json::from_value(json!(name)).unwrap();
        let error = EngineError::from(WriteError::from(kind));
        assert_eq!(error.refusal, Some(kind));
        let problem = Problem::from(error);
        assert_eq!(problem.info.message.id, format!("refusal-{name}"));
        assert_eq!(problem.code, name);
        for audience in [crate::catalogue::Audience::App, crate::catalogue::Audience::Cli] {
            let words = crate::catalogue::message_in(Language::English, &problem.info.message, audience);
            assert!(!words.is_empty() && !words.starts_with("refusal-"), "{name}: {words}");
        }
    }
}

#[test]
fn a_relocated_copy_is_not_the_append_named_by_undo() {
    use AiAdditionDecision::*;
    let fixture = Fixture::new();
    let id = fixture.add("codex", "Quiet signals").unwrap().id;
    fixture.decide(Add { id: id.clone() }).unwrap();
    let written = fs::read_to_string(&fixture.bib).unwrap();
    let replacement = format!("% replacement\n{written}");
    fs::write(&fixture.bib, &replacement).unwrap();
    assert_eq!(fixture.decide(Remove { id }).unwrap_err().kind, WriteProblem::Changed);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), replacement);
}

#[test]
fn undo_after_an_old_copy_was_put_back_says_that_nothing_is_left() {
    let fixture = Fixture::new();
    let AddOutcome::Added { proposal, .. } = fixture
        .add_by_person(json!({"type":"book", "title":"Invented Headlands"}))
        .unwrap()
    else {
        panic!("added")
    };
    let with = fs::read_to_string(&fixture.bib).unwrap();
    let undo = || {
        let store = Proposals::beside(&fixture.settings);
        super::undo::undo(
            &store,
            &fixture.bib,
            proposal.change().unwrap(),
            &Cancellation::default(),
        )
    };
    // An entry moved by hand is still there, and stays.
    let moved = format!("% by hand\n{with}");
    fs::write(&fixture.bib, &moved).unwrap();
    assert_eq!(
        undo().unwrap().claims[0].is,
        ibis_core::contract::write::Became::Changed
    );
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), moved);
    fs::write(&fixture.bib, BIB).unwrap();
    assert_eq!(undo().unwrap().claims[0].is, ibis_core::contract::write::Became::Gone);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
}

/// Its Undo, stopped before the file was replaced.
fn begun_undo(store: &Proposals, proposal: &ReferenceRequest) -> crate::logbook::laws::Begun {
    crate::logbook::laws::begun_undo(&store.lock().unwrap(), proposal.change().unwrap())
}

#[test]
fn a_stopped_undo_waits_for_the_library_and_reports_the_result() {
    let fixture = Fixture::new();
    let store = Proposals::beside(&fixture.settings);
    let new = json!({"type":"book", "title":"An Invented Crossing"});
    let Ok(AddOutcome::Added { proposal, .. }) = fixture.add_by_person(new) else {
        panic!("added")
    };
    let bib = &fixture.bib;
    let with = fs::read_to_string(bib).unwrap();
    let recover = || {
        fixture.state();
        store.get(&proposal.id).unwrap()
    };
    begun_undo(&store, &proposal);
    assert_eq!(recover(), *proposal);
    assert_eq!(fs::read_to_string(bib).unwrap(), with);
    assert!(store.interrupted(Language::English).unwrap().contains("Undo"));
    begun_undo(&store, &proposal);
    fs::rename(bib, bib.with_extension("away")).unwrap();
    assert_eq!(recover(), *proposal);
    fs::write(bib, BIB).unwrap();
    assert!(store.interrupted(Language::English).unwrap().contains("Undo"));
    let done = recover();
    assert_eq!(done.status, ReviewState::Undone);
    assert!(done.change().is_none());
}

#[test]
fn an_undo_that_broke_off_never_takes_out_an_equal_entry_added_since() {
    let fixture = messy(MESSY);
    let store = Proposals::beside(&fixture.settings);
    let new = json!({"type":"book", "title":"Quiet Signals of the Coast"});
    let add = || match fixture.add_by_person(new.clone()) {
        Ok(AddOutcome::Added { proposal, .. }) => proposal,
        _ => panic!("added"),
    };
    let undo = |id: &str| (fixture.engine).undo_addition(&fixture.settings, id, &Cancellation::default());
    let text = || fs::read_to_string(&fixture.bib).unwrap();
    let first = add();
    let with = text();
    // Stopped just before the file is replaced: the same file takes the next try.
    let begun = begun_undo(&store, &first);
    assert_eq!(undo(&first.id).unwrap().0.status, ReviewState::Undone);
    assert_eq!(text(), MESSY);
    // Stopped just after it, and the person pastes the entry back.
    begun.leave(&store);
    store.save(&first).unwrap();
    let pasted = fixture.bib.with_file_name("pasted.bib");
    fs::write(&pasted, &with).unwrap();
    fs::rename(&pasted, &fixture.bib).unwrap();
    assert_eq!(undo(&first.id).unwrap_err().kind(), WriteProblem::Decided);
    assert_eq!(text(), with);
    // Or adds it again: the next addition finds the first one gone.
    fs::write(&fixture.bib, MESSY).unwrap();
    let second = add();
    assert_eq!(text(), with);
    assert_eq!(undo(&first.id).unwrap_err().kind(), WriteProblem::Decided);
    assert_eq!(text(), with);
    assert_eq!(undo(&second.id).unwrap().0.status, ReviewState::Undone);
    assert_eq!(text(), MESSY);
}

#[test]
fn a_stopped_undo_of_an_absent_entry_spares_the_next_addition() {
    let fixture = Fixture::new();
    let store = Proposals::beside(&fixture.settings);
    let add = || match fixture.add_by_person(json!({"type":"book", "title":"Invented Headlands"})) {
        Ok(AddOutcome::Added { proposal, .. }) => proposal,
        _ => panic!("added"),
    };
    let cancel = Cancellation::default();
    let undo = |id: &str| fixture.engine.undo_addition(&fixture.settings, id, &cancel);
    let first = add();
    let with = fs::read_to_string(&fixture.bib).unwrap();
    fs::write(&fixture.bib, BIB).unwrap();
    // Stop after checking the library, before the final decision reaches the journal.
    begun_undo(&store, &first);
    let second = add();
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), with);
    let retried = undo(&first.id);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), with);
    assert_eq!(retried.unwrap_err().kind(), WriteProblem::Decided);
    assert_eq!(undo(&second.id).unwrap().0.status, ReviewState::Undone);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
}

/// A batch that adds the same key again, stopped before it replaced the library.
fn stopped_batch(store: &Proposals, proposal: &ReferenceRequest, with: &str) {
    let Destination::Bibtex { file, .. } = &proposal.target else {
        panic!("a library")
    };
    let step = crate::logbook::bib::step(&file.resolved, Some(BIB), with).unwrap();
    crate::logbook::laws::before_write(&store.lock().unwrap(), step);
}

#[test]
fn a_stopped_batch_cannot_revive_an_undo_that_found_the_entry_gone() {
    let fixture = Fixture::new();
    let store = Proposals::beside(&fixture.settings);
    let Ok(AddOutcome::Added { proposal, .. }) = fixture.add_by_person(json!({"type":"book","title":"Invented Inlet"}))
    else {
        panic!("added")
    };
    let with = fs::read_to_string(&fixture.bib).unwrap();
    fs::write(&fixture.bib, BIB).unwrap();
    // Undo found the entry gone and stopped before its final decision.
    begun_undo(&store, &proposal);
    stopped_batch(&store, &proposal, &with);
    fixture.state();
    // After recovery the person pastes the identical entry at its old offset.
    fs::write(&fixture.bib, &with).unwrap();
    let retry = fixture
        .engine
        .undo_addition(&fixture.settings, &proposal.id, &Cancellation::default());
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), with);
    assert_eq!(retry.unwrap_err().kind(), WriteProblem::Decided);
}

#[test]
fn reusing_a_key_retires_the_old_addition_even_if_the_write_stops() {
    let fixture = Fixture::new();
    let store = Proposals::beside(&fixture.settings);
    let Ok(AddOutcome::Added { proposal, .. }) = fixture.add_by_person(json!({"type":"book","title":"Invented Cove"}))
    else {
        panic!("added")
    };
    let with = fs::read_to_string(&fixture.bib).unwrap();
    fs::write(&fixture.bib, BIB).unwrap();
    let get = || {
        fixture.state();
        store.get(&proposal.id).unwrap()
    };
    // A stop on either side of the replacement.
    stopped_batch(&store, &proposal, &with);
    assert_eq!(get().status, ReviewState::Undone);
    assert!(get().change().is_none());
    stopped_batch(&store, &proposal, &with);
    fs::write(&fixture.bib, &with).unwrap();
    assert!(get().change().is_none());
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), with);
}

#[test]
fn a_batch_retires_only_the_reused_key_in_the_same_library() {
    let fixture = Fixture::new();
    let mut other = Fixture::new();
    other.settings = fixture.settings.clone();
    let add = |library: &Fixture, title: &str| {
        let Ok(AddOutcome::Added { proposal, .. }) = library.add_by_person(json!({"type":"book","title":title})) else {
            panic!("added")
        };
        proposal
    };
    let title = "Invented Lighthouse";
    let elsewhere = add(&other, title);
    let kept = add(&fixture, "Distant Bay");
    let before = fs::read_to_string(&fixture.bib).unwrap();
    let old = add(&fixture, title);
    let key = old.receipt.as_ref().unwrap().bibtex_key().unwrap();
    assert_eq!(elsewhere.receipt.as_ref().unwrap().bibtex_key(), Some(key));
    fs::write(&fixture.bib, before).unwrap();
    let work = NewWork {
        fields: old.fields.clone(),
        key: Some(key.into()),
        apart: false,
        pdfs: vec![],
    };
    fixture
        .engine
        .add_works(
            &fixture.settings,
            &old.target,
            |_| Ok(vec![work]),
            &Cancellation::default(),
        )
        .unwrap();
    let store = Proposals::beside(&fixture.settings);
    fixture.state();
    assert!(store.get(&old.id).unwrap().change().is_none());
    assert_eq!(store.get(&kept.id).unwrap(), *kept);
    assert_eq!(store.get(&elsewhere.id).unwrap(), *elsewhere);
}

#[test]
fn a_chosen_key_cannot_supply_a_missing_parent() {
    let fixture = Fixture::new();
    let text = "@inbook{leaf,title={Leaves},crossref={oak}}\n";
    fs::write(&fixture.bib, text).unwrap();
    let target = fixture.engine.add_destination(&fixture.settings, None).unwrap();
    let fields = json!({"type":"book", "title":"Rocks"}).as_object().unwrap().clone();
    let mut proposal = ReferenceRequest::by_person(target, fields);
    proposal.preferred_key = Some("Oak".into());
    let result = fixture.engine.add(
        &fixture.settings,
        proposal,
        Review::None,
        None,
        &Cancellation::default(),
    );
    assert!(matches!(result, Err(error) if error.kind() == WriteProblem::KeyTaken));
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), text);
}

#[test]
fn appending_a_cited_entry_also_retires_the_old_addition() {
    use crate::request::{BibRequest, CitedAs, ItemSelector};
    use bibtools::BibResult;
    let cancel = Cancellation::default();
    let key = "ValeInlet";
    for via_project in [true, false] {
        let fixture = Fixture::new();
        let path = ibis_sources::real_path(&fixture.bib).unwrap();
        let source = path.with_file_name("source.bib");
        fs::write(&source, "@book{ValeInlet,title={An Invented Inlet}}\n").unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(fixture.settings.clone());
        engine.open_file(&source, &cancel).unwrap();
        let item = ItemSelector::Key(key.into());
        let record = engine.library_record(&item).unwrap();
        let target = fixture.engine.add_destination(&fixture.settings, None).unwrap();
        let mut first = ReferenceRequest::by_person(target, record.csl.to_map());
        first.preferred_key = Some(key.into());
        let Ok(AddOutcome::Added { proposal, .. }) =
            fixture
                .engine
                .add(&fixture.settings, first, Review::None, None, &cancel)
        else {
            panic!("added")
        };
        let with = fs::read_to_string(&path).unwrap();
        // The entry is gone and no Undo could be recorded.
        fs::write(&path, BIB).unwrap();
        if via_project {
            let store = engine.project_store().unwrap();
            let fresh = project::fresh(&path, None).unwrap();
            project::append(&store, &fresh, &[&record], &|| true, &cancel)
                .unwrap()
                .unwrap();
        } else {
            let add = |apply| BibRequest::Add {
                path: path.clone(),
                entries: vec![CitedAs {
                    key: key.into(),
                    item: item.clone(),
                }],
                apply,
            };
            let BibResult::Preview(change) = engine.bib(&add(None), &cancel).unwrap() else {
                panic!("preview")
            };
            assert!(matches!(
                engine.bib(&add(Some(change.changes.confirm)), &cancel),
                Ok(BibResult::Applied(_))
            ));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), with);
        let retry = engine.undo_addition(&fixture.settings, &proposal.id, &cancel);
        assert_eq!(fs::read_to_string(&path).unwrap(), with);
        assert_eq!(retry.unwrap_err().kind(), WriteProblem::Decided);
    }
}

#[test]
fn undo_leaves_the_added_text_where_it_became_part_of_another_entry() {
    let fixture = messy(MESSY);
    let new = json!({"type":"book", "title":"Quiet Signals of the Coast"});
    let Ok(AddOutcome::Added { proposal, .. }) = fixture.add_by_person(new) else {
        panic!("added")
    };
    let after = fs::read_to_string(&fixture.bib).unwrap();
    let added = &after[MESSY.len()..];
    // The text before it is as long as it was, and now opens a value around it.
    let opening = "@misc{other, note={";
    let filler = "%".repeat(MESSY.len() - opening.len() - 1);
    let edited = format!("{filler}\n{opening}{added}}}}}\n{}", added.trim());
    fs::write(&fixture.bib, &edited).unwrap();
    let undone = (fixture.engine).undo_addition(&fixture.settings, &proposal.id, &Cancellation::default());
    assert_eq!(undone.unwrap_err().kind(), WriteProblem::Changed);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), edited);
}

#[test]
fn an_unconfirmed_zotero_addition_has_no_undo_or_replay() {
    let fixture = Fixture::new();
    let mut proposal = fixture.add("codex", "Invented study").unwrap();
    proposal.target = Destination::Zotero {
        library: LibraryId::digest(b"invented"),
        zotero: ZoteroLibrary::User,
        route: Route::Local {
            server: "invented".into(),
            profile: LibraryId::digest(b"test profile"),
        },
        name: "Invented".into(),
    };
    assert!(proposal.outcome().is_none());
    proposal.status = ReviewState::Writing;
    let uncertain = proposal.outcome().unwrap();
    assert_eq!(uncertain.target, WriteTarget::Zotero);
    assert_eq!(uncertain.status, WriteStatus::Unknown);
    assert_eq!(uncertain.undo, None);
    proposal.status = ReviewState::Kept;
    assert_eq!(proposal.outcome().unwrap().undo, Some(proposal.id));
}

#[test]
fn an_article_doi_still_matches_when_only_one_copy_has_a_versioned_arxiv_link() {
    let of = |version: Option<&str>| {
        let mut fields = json!({"type":"article-journal","title":"Invented tides","DOI":"10.5555/tides"});
        if let Some(version) = version {
            fields["URL"] = json!(format!("https://arxiv.org/abs/2601.00003{version}"));
        }
        Identity::new(fields.as_object().unwrap())
    };
    let (article, first, second) = (of(None), of(Some("v1")), of(Some("v2")));
    assert!(article.matches(&first) && first.matches(&article));
    assert!(!first.matches(&second));
}

#[test]
fn an_article_and_its_preprint_are_two_works() {
    let of = |doi: Option<&str>| {
        let mut fields = json!({"type": "article-journal", "title": "Invented Lanterns",
            "author": [{"family": "Reed", "given": "Ana"}], "issued": {"date-parts": [[2026]]}});
        if let Some(doi) = doi {
            fields["DOI"] = json!(doi);
        }
        Identity::new(fields.as_object().unwrap())
    };
    let (article, preprint) = (of(Some("10.5555/lanterns")), of(Some("10.5555/preprint.7")));
    assert!(!article.matches(&preprint) && !preprint.matches(&article));
    // The title still answers where a DOI is missing.
    assert!(article.matches(&of(None)) && article.matches(&of(Some("https://doi.org/10.5555/LANTERNS"))));
}

#[test]
fn a_new_reference_goes_to_no_group_unless_it_is_the_only_library() {
    use ibis_core::zotero::WebLibrary;
    let id = |name: &str| LibraryId::new(name).unwrap();
    let here = |name: &str, library| (id(name), Some(library), None);
    let (one, two) = (
        here("one", ZoteroLibrary::Group(7)),
        here("two", ZoteroLibrary::Group(8)),
    );
    let mine = here("mine", ZoteroLibrary::User);
    let online = (id("online"), None, Some(WebLibrary::User(5)));
    let file = (id("file"), None, None);
    let goes_to = |open: &[_]| super::own_or_only(open.iter().cloned());
    assert_eq!(goes_to(&[file.clone(), one.clone()]), Some(id("one")));
    assert_eq!(goes_to(&[one.clone(), two.clone()]), None);
    assert_eq!(goes_to(&[one.clone(), online.clone()]), Some(id("online")));
    assert_eq!(goes_to(&[online, one, mine, two]), Some(id("mine")));
    assert_eq!(goes_to(&[file]), None);
}

/// A shared library as it comes: a key used twice and two entries that can't
/// be read, all closed.
const MESSY: &str = "@book{twin, title={One Harbor Twin}}\n@book{twin, title={Another Lighthouse Twin}}\n\
@article{lost, title={Lost {Comma} at Sea}\n  doi={10.0000/lost.comma}\n}\n\
@article{watson, title={A Folded Ladder of Lamps}, doi={10.0000/ladder}, year={1953}}\n\
@my-type{odd, title={Odd kind}}\n";

fn messy(text: &str) -> Fixture {
    let fixture = Fixture::new();
    fs::write(&fixture.bib, text).unwrap();
    let _ = fixture.engine.reload_libraries(None, &Cancellation::default());
    fixture
}

impl Fixture {
    fn add_by_person(&self, fields: Value) -> Result<AddOutcome, WriteError> {
        let target = self.engine.add_destination(&self.settings, None)?;
        let proposal = ReferenceRequest::by_person(target, fields.as_object().unwrap().clone());
        self.engine
            .add(&self.settings, proposal, Review::None, None, &Cancellation::default())
    }

    fn takes_entries(&self) -> bool {
        let library = &self.engine.libraries().unwrap().libraries[0].id;
        self.engine.takes_entries(library)
    }
}

#[test]
fn a_messy_library_takes_additions_and_undo_leaves_every_byte() {
    let fixture = messy(MESSY);
    assert!(fixture.takes_entries());
    let new = json!({"type":"book", "title":"Quiet Signals of the Coast"});
    let Ok(AddOutcome::Added { proposal, .. }) = fixture.add_by_person(new) else {
        panic!("a closed damaged entry doesn't stop an addition")
    };
    let after = fs::read_to_string(&fixture.bib).unwrap();
    assert!(after.starts_with(MESSY) && after.len() > MESSY.len(), "{after}");
    fixture
        .engine
        .undo_addition(&fixture.settings, &proposal.id, &Cancellation::default())
        .unwrap();
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), MESSY);
}

#[test]
fn a_paper_already_in_a_messy_library_is_found_or_its_line_is_named() {
    let fixture = messy(MESSY);
    let there = json!({"type":"article-journal", "title":"Folded ladder", "DOI":"10.0000/LADDER"});
    assert!(matches!(fixture.add_by_person(there), Ok(AddOutcome::Existing(_))));
    for (fields, line) in [
        (
            json!({"type":"article-journal", "title":"Other words", "DOI":"10.0000/lost.comma"}),
            3,
        ),
        (json!({"type":"article-journal", "title":"Lost comma at sea"}), 3),
        (json!({"type":"book", "title":"Another lighthouse twin"}), 2),
    ] {
        let refused = fixture.add_by_person(fields.clone()).err().unwrap();
        assert_eq!(refused.kind(), WriteProblem::SameUnread, "{fields}");
        let problem = Problem::from(EngineError::from(refused));
        let words = crate::catalogue::message(&problem.info.message, crate::catalogue::Audience::Cli);
        assert!(
            crate::catalogue::unmarked(&words).contains(&format!("line {line} ")),
            "{words}"
        );
    }
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), MESSY);
}

#[test]
fn a_paper_that_only_bibtex_reads_is_not_added_twice() {
    for (text, line) in [
        (
            "@book{old, title={The Clockwork Atlas}, doi={10.0000/atlas}, note={Bought for $5}}\n",
            1,
        ),
        ("@book{one, title={One}}\n@book{one, doi={10.0000/atlas}}\n", 2),
        (
            "@string{pub = {Press}\n\n@book{old, title={The Clockwork Atlas}}\n}\n",
            1,
        ),
        ("Notes\n\n@my-type{old, title={The Clockwork Atlas}}\n", 3),
    ] {
        let fixture = messy(text);
        let same = json!({"type":"book", "title":"The Clockwork Atlas", "DOI":"10.0000/atlas"});
        let refused = fixture.add_by_person(same).err().expect(text);
        assert_eq!(refused.kind(), WriteProblem::SameUnread, "{text}");
        let detail = EngineError::from(refused).detail.unwrap();
        assert_eq!(detail.line, std::num::NonZeroU32::new(line), "{text}");
        assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), text);
    }
}

#[test]
fn an_added_entry_that_changed_since_is_not_said_to_be_removed() {
    for change in ["comma", "case"] {
        let fixture = messy("");
        let new = json!({"type":"book", "title":"Quiet Signals of the Coast"});
        let Ok(AddOutcome::Added { proposal, .. }) = fixture.add_by_person(new) else {
            panic!("added")
        };
        let added = fs::read_to_string(&fixture.bib).unwrap();
        let key = added.split(['{', ',']).nth(1).unwrap();
        let changed = match change {
            "comma" => added.replacen(&format!("{key},"), key, 1),
            _ => added.replacen(key, &key.to_uppercase(), 1),
        };
        assert_ne!(changed, added);
        fs::write(&fixture.bib, &changed).unwrap();
        let undone = (fixture.engine).undo_addition(&fixture.settings, &proposal.id, &Cancellation::default());
        assert_eq!(undone.unwrap_err().kind(), WriteProblem::Changed, "{changed}");
        assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), changed);
    }
}

#[test]
fn an_addition_beside_repeated_keys_is_the_only_change_shown() {
    let after = format!("{MESSY}\n@book{{new, title={{New}}}}\n");
    let shown = super::bibtools::change_set("library.bib", MESSY, &after, &[], Fingerprint::of_bytes(b""));
    let entries: Vec<_> = shown.entries.iter().map(|entry| entry.key.as_str()).collect();
    assert_eq!(entries, ["new"]);
}

#[test]
fn an_ai_app_hears_that_a_paper_is_there_without_a_lookup() {
    let fixture = messy(MESSY);
    let ask = |identifier: &str| {
        let request = AddReference {
            library: None,
            identifier: Some(identifier.into()),
            fields: Map::new(),
        };
        let settings = &fixture.settings;
        let answer = (fixture.engine).add_from_ai(settings, Some("codex"), "App", request, &Cancellation::default());
        answer.unwrap_err().kind()
    };
    assert_eq!(ask("https://doi.org/10.0000/LADDER"), WriteProblem::AlreadyInLibrary);
    assert_eq!(ask("10.0000/elsewhere"), WriteProblem::LookupOff);
}

#[test]
fn an_entry_that_is_never_closed_stops_an_addition_and_is_named() {
    let text = format!("{MESSY}@article{{open, title={{Never closed\n");
    let fixture = messy(&text);
    assert!(!fixture.takes_entries());
    let refused = fixture
        .add_by_person(json!({"type":"book", "title":"Quiet Signals of the Coast"}))
        .err()
        .unwrap();
    assert_eq!(refused.kind(), WriteProblem::NotClosed);
    let detail = EngineError::from(refused).detail.unwrap();
    assert_eq!(detail.line, std::num::NonZeroU32::new(8));
    // What is there is still found.
    let there = json!({"type":"article-journal", "title":"Folded ladder", "DOI":"10.0000/ladder"});
    assert!(matches!(fixture.add_by_person(there), Ok(AddOutcome::Existing(_))));
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), text);
}

#[test]
fn review_online_ai_resolution_keeps_a_named_version() {
    let mut fixture = Fixture::new();
    let server = crate::online::tests::Server::new();
    fs::write(
        &fixture.settings,
        r#"{"online_actions":true,"online_services":["arxiv","crossref"]}"#,
    )
    .unwrap();
    fixture.engine.online_test_http = Some(std::sync::Arc::new(server.http()));
    let engine = fixture.engine.with_online_settings(fixture.settings);
    let fields = json!({"type":"article","title":"Invented tides","number":"arXiv:2601.00003v3"});
    let (resolved, _) = resolve(
        &engine,
        fields.as_object().unwrap().clone(),
        None,
        &Cancellation::default(),
    )
    .unwrap();
    assert_eq!(resolved["number"], "arXiv:2601.00003v3");
    let fields = json!({"type":"article-journal","title":"Invented beacon study","DOI":"10.5555/beacon","URL":"https://arxiv.org/abs/2601.00003v1"});
    for explicit in [None, Some("10.5555/beacon")] {
        let (resolved, reason) = resolve(
            &engine,
            fields.as_object().unwrap().clone(),
            explicit,
            &Cancellation::default(),
        )
        .unwrap();
        assert!(reason.is_none());
        assert_eq!(resolved["DOI"], "10.5555/beacon");
        assert_eq!(resolved["page"], "1-9");
    }
}

#[test]
fn a_swapped_pdf_stops_the_addition_that_would_reuse_it() {
    let fixture = Fixture::new();
    let engine = &fixture.engine;
    let settings = &fixture.settings;
    let store = Proposals::beside(settings);
    let store = store.lock().unwrap();
    let cancel = &Cancellation::default();
    let target = engine.add_destination(settings, None).unwrap();
    let fields = json!({"type":"book", "title":"Invented Crossing"});
    let proposal = ReferenceRequest::by_person(target, fields.as_object().unwrap().clone());
    let mut proposal = store.create(proposal, vec![]).unwrap();
    let original = b"%PDF-1.7 invented";
    let pdf = || Pdf {
        title: "Crossing".into(),
        bytes: original.to_vec(),
    };
    let plan = |proposal: &ReferenceRequest| {
        let Planned::New(plan) = engine
            .plan_add(settings, proposal, None, Some(pdf()), false, cancel)
            .unwrap()
        else {
            panic!("new")
        };
        *plan
    };
    let Plan::Bibtex { pdfs, .. } = plan(&proposal) else {
        panic!("file")
    };
    let name = pdfs.first().unwrap();
    let path = fixture.bib.parent().unwrap().join(&name);
    let folder = path.parent().unwrap();
    fs::create_dir_all(folder).unwrap();
    fs::write(&path, original).unwrap();
    let reuse = plan(&proposal);
    fs::write(&path, b"%PDF-1.7 switched").unwrap();
    let refused = engine
        .commit_add(settings, &store, &mut proposal, reuse, None, cancel)
        .unwrap_err();
    assert_eq!(refused.files(), &[name.as_str()]);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
    assert_eq!(fs::read(&path).unwrap(), b"%PDF-1.7 switched");
    fs::write(&path, original).unwrap();
    let reuse = plan(&proposal);
    engine
        .commit_add(settings, &store, &mut proposal, reuse, None, cancel)
        .unwrap();
    assert!(fs::read_to_string(&fixture.bib).unwrap().contains(&name));
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
}

#[test]
fn a_batch_reuses_its_numbered_pdfs_after_a_stop() {
    let fixture = Fixture::new();
    let engine = &fixture.engine;
    let target = engine.add_destination(&fixture.settings, None).unwrap();
    let folder = fixture.bib.parent().unwrap().join("PDFs");
    fs::create_dir(&folder).unwrap();
    let fields = json!({"type":"book","title":"An Invented Strait"})
        .as_object()
        .unwrap()
        .clone();
    let taken = folder.join(crate::service::fields_file_name(&fields, Path::new("new.pdf")));
    fs::write(&taken, "someone else").unwrap();
    let add = || {
        let pdf = |n| Pdf {
            title: "Strait".into(),
            bytes: format!("%PDF {n}").into_bytes(),
        };
        let work = NewWork {
            fields: fields.clone(),
            key: Some("strait".into()),
            apart: false,
            pdfs: vec![pdf(1), pdf(2), pdf(1)],
        };
        engine
            .add_works(&fixture.settings, &target, |_| Ok(vec![work]), &Cancellation::default())
            .unwrap()
    };
    add();
    let text = fs::read_to_string(&fixture.bib).unwrap();
    assert_eq!(text.matches(".pdf").count(), 2);
    fs::write(&fixture.bib, BIB).unwrap();
    add();
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), text);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 3);
    assert_eq!(fs::read_to_string(&taken).unwrap(), "someone else");
}

#[test]
fn a_batch_refused_a_write_keeps_the_library_and_reuses_its_copies() {
    let fixture = Fixture::new();
    let engine = &fixture.engine;
    let target = engine.add_destination(&fixture.settings, None).unwrap();
    let add = || {
        let work = NewWork {
            fields: json!({"type":"book","title":"An Invented Cove"})
                .as_object()
                .unwrap()
                .clone(),
            key: None,
            apart: false,
            pdfs: vec![Pdf {
                title: "Cove".into(),
                bytes: b"%PDF cove".to_vec(),
            }],
        };
        engine.add_works(&fixture.settings, &target, |_| Ok(vec![work]), &Cancellation::default())
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let folder = fixture.bib.parent().unwrap().join("PDFs");
        fs::create_dir(&folder).unwrap();
        let original = fs::metadata(&folder).unwrap().permissions();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        if fs::File::create(folder.join("probe")).is_err() {
            assert!(add().is_err());
            assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        } else {
            fs::remove_file(folder.join("probe")).unwrap();
        }
        fs::set_permissions(&folder, original).unwrap();
    }
    let original = fs::metadata(&fixture.bib).unwrap().permissions();
    let mut read_only = original.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&fixture.bib, read_only).unwrap();
    let Err(refusal) = add() else { panic!("read-only file") };
    fs::set_permissions(&fixture.bib, original).unwrap();
    assert_eq!(refusal.kind(), WriteProblem::NotWritten);
    // Known before the first PDF was put beside the list.
    assert!(refusal.pdfs().is_empty());
    let folder = fixture.bib.parent().unwrap().join("PDFs");
    assert_eq!(fs::read_dir(&folder).map_or(0, Iterator::count), 0);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
    let store = Proposals::beside(&fixture.settings);
    assert!(store.interrupted(Language::English).is_none());
    add().unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
}

#[test]
#[cfg(debug_assertions)]
fn a_second_process_waits_for_the_writer_and_finds_nothing_half_done() {
    const CHILD: &str = "IBIS_TEST_BATCH_FOLDER";
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = &Cancellation::default();
        engine.open_file(&root.join("lanterns.bib"), cancel).unwrap();
        let settings = root.join("settings.json");
        let target = engine.add_destination(&settings, None).unwrap();
        let works = ["Fjord", "Shore"].map(|name| NewWork {
            fields: json!({"type":"book","title":name}).as_object().unwrap().clone(),
            key: None,
            apart: false,
            pdfs: vec![Pdf {
                title: name.into(),
                bytes: format!("%PDF {name}").into_bytes(),
            }],
        });
        let first = crate::service::fields_file_name(&works[0].fields, Path::new("new.pdf"));
        let pdf = ibis_sources::real_path(&root).unwrap().join("PDFs").join(first);
        crate::logbook::laws::when(&pdf, "check", |path| {
            fs::write(path.parent().unwrap().parent().unwrap().join("started"), "").unwrap();
            std::thread::sleep(std::time::Duration::from_secs(30));
        });
        engine
            .add_works(&settings, &target, |_| Ok(works.into()), cancel)
            .unwrap();
        return;
    }
    let fixture = Fixture::new();
    let root = fixture.bib.parent().unwrap();
    let store = Proposals::beside(&fixture.settings);
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "write::tests::a_second_process_waits_for_the_writer_and_finds_nothing_half_done",
        ])
        .env(CHILD, root)
        .spawn()
        .unwrap();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !root.join("started").exists() && std::time::Instant::now() < until {
        assert!(child.try_wait().unwrap().is_none());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let busy = fs::File::open(store.dir().join(".lock")).unwrap().try_lock();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(matches!(busy, Err(fs::TryLockError::WouldBlock)));
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), BIB);
    // The record is durable before even the first copy appears.
    assert_eq!(fs::read_dir(root.join("PDFs")).map_or(0, Iterator::count), 0);
    assert!(store.logbook().is_open());
    assert!(store.interrupted(Language::English).is_none());
}

#[test]
fn stopped_undo_after_an_edit_retires_the_receipt_and_tells_the_desktop_once() {
    use AiAdditionDecision::*;
    for paste in [true, false] {
        let fixture = Fixture::new();
        let store = Proposals::beside(&fixture.settings);
        let id = fixture.add("codex", "Invented hills").unwrap().id;
        fixture.decide(Add { id: id.clone() }).unwrap();
        let begun = store.get(&id).unwrap();
        let bib = &fixture.bib;
        let with = fs::read_to_string(bib).unwrap();
        let undo = begun_undo(&store, &begun);
        fixture.decide(Remove { id: id.clone() }).unwrap();
        undo.leave(&store);
        store.save(&begun).unwrap();
        let edited = if paste { with } else { BIB.replace("Atlas", "Map") };
        fs::write(bib, &edited).unwrap();
        fixture.state();
        let old = store.get(&id).unwrap();
        assert!(old.change().is_none());
        assert!(old.outcome().unwrap().undo.is_none());
        assert!(store.to_review(Language::English).is_empty());
        assert_eq!(old.status, if paste { ReviewState::Kept } else { ReviewState::Undone });
        let refused = fixture
            .engine
            .undo_addition(&fixture.settings, &id, &Cancellation::default());
        assert_eq!(refused.unwrap_err().kind(), WriteProblem::Decided);
        assert_eq!(fs::read_to_string(bib).unwrap(), edited);
        let message = store.interrupted(Language::English).unwrap();
        assert!(
            message.contains("Undo") && message.contains("lanterns.bib"),
            "{message}"
        );
        assert!(store.interrupted(Language::English).is_none());

        let _lock = store.lock().unwrap();
        let mut newer = old.clone();
        newer.decided_ms = Some(u64::MAX);
        let mut history = vec![newer; 200];
        history.push(old.clone());
        store
            .create(ReferenceRequest::by_person(old.target, old.fields), history)
            .unwrap();
        assert_eq!(store.get(&id).unwrap_err().kind(), WriteProblem::UnknownProposal);
    }
}

#[test]
fn a_helper_holding_the_journal_descriptor_cannot_block_the_next_write() {
    let dir = tempfile::tempdir().unwrap();
    let store = Proposals::new(dir.path().join("proposals"));
    let writer = store.lock().unwrap();
    // A forked helper keeps the open file description alive until exec.
    let inherited = writer.file().try_clone().unwrap();
    drop(writer);
    let next = store.lock().unwrap();
    store
        .put_note("invented-", "0123456789abcdef", &"second write")
        .unwrap();
    drop(next);
    drop(inherited);
}

#[test]
fn a_batch_plans_before_taking_the_writer_lock() {
    let fixture = Fixture::new();
    let engine = &fixture.engine;
    let target = engine.add_destination(&fixture.settings, None).unwrap();
    let store = Proposals::beside(&fixture.settings);
    let choose = |_: &[_]| {
        let lock = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(store.dir().join(".lock"))
            .unwrap();
        lock.try_lock().unwrap();
        fs::write(&fixture.bib, "a later edit").unwrap();
        Ok(vec![NewWork {
            fields: json!({"type":"book","title":"Invented Hill"})
                .as_object()
                .unwrap()
                .clone(),
            key: None,
            apart: false,
            pdfs: vec![Pdf {
                title: "Hill".into(),
                bytes: b"%PDF hill".to_vec(),
            }],
        }])
    };
    drop(store.lock().unwrap());
    let result = engine.add_works(&fixture.settings, &target, choose, &Cancellation::default());
    assert_eq!(result.err().unwrap().kind(), WriteProblem::Changed);
    assert_eq!(fs::read_to_string(&fixture.bib).unwrap(), "a later edit");
    assert!(!fixture.bib.parent().unwrap().join("PDFs").exists());
}

#[test]
fn a_pdf_refusal_explains_what_to_check_even_when_the_file_is_unreadable() {
    let problem = WriteError::naming(WriteProblem::FilesReplaced, ["bay.pdf"].into_iter());
    let words = crate::catalogue::message_in(
        Language::English,
        &problem.problem().info.message,
        crate::catalogue::Audience::App,
    );
    assert!(
        words.contains("check") && words.contains("bay.pdf") && !words.contains("were replaced"),
        "{words}"
    );
}

const EDIT_LIBRARY: &str = "% Two invented records\r\n@book{atlas, TITLE = \"Cloud Atlas\", note={Private note}, file={:maps.pdf:PDF}}\r\n@article{fen, title={Marsh}, year=1997, custom={keep}}\r\n";

impl Fixture {
    fn edits() -> Self {
        let work = Self::new();
        fs::write(&work.bib, EDIT_LIBRARY).unwrap();
        work.engine.reload_libraries(None, &Cancellation::default()).unwrap();
        work.allow_edits();
        work
    }

    fn allow_edits(&self) {
        let library = ibis_sources::named_library_id(&self.bib);
        let saved = json!({"schema_version":2, "library":{"bibtex":self.bib}, "online_actions":false,
            "ai_grants":{"codex":{"adding_denied":true,"edits":[library,{"by":"settings","time":1}]}}});
        fs::write(&self.settings, saved.to_string()).unwrap();
    }

    fn edit(&self, key: &str, field: &str, value: &str) -> Result<String, WriteError> {
        let snapshot = self.engine.snapshot().unwrap();
        let item = snapshot.get(snapshot.unique_key_owner(key).unwrap()).unwrap();
        self.engine
            .propose_edit(&self.settings, "codex", item, field, value, &Cancellation::default())
    }

    fn approve_edit(&self, id: &str) -> AiAdditionDecision {
        self.state()
            .confirmations
            .into_iter()
            .find(|row| row.id == id)
            .unwrap()
            .choices
            .into_iter()
            .find(|c| matches!(c.decision, AiAdditionDecision::ApplyEdit { .. }))
            .unwrap()
            .decision
    }
}

#[test]
fn proposed_edits_are_reviewed_individually_and_undo_restores_exact_bytes() {
    use AiAdditionDecision::*;
    let work = Fixture::edits();
    let title = work.edit("atlas", "title", "Quiet Atlas").unwrap();
    assert_eq!(work.edit("atlas", "title", "Quiet Atlas").unwrap(), title);
    let year = work.edit("fen", "year", "1998").unwrap();
    let state = work.state();
    assert_eq!(state.count, 2);
    assert_eq!(state.confirmations.len(), 2);
    for (id, old, new) in [(&title, "\"Cloud Atlas\"", "{Quiet Atlas}"), (&year, "1997", "{1998}")] {
        let row = state.confirmations.iter().find(|row| &row.id == id).unwrap();
        assert!(
            row.explanation.contains(old) && row.explanation.contains(new),
            "{}",
            row.explanation
        );
        assert!(!row.explanation.contains("Private") && !row.explanation.contains("maps.pdf"));
        assert!(work.decide(Add { id: id.clone() }).is_err());
    }
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
    let first = work.approve_edit(&title);
    let second = work.approve_edit(&year);
    crate::system_actions::change_reference(
        ibis_core::contract::system_actions::SystemReferenceChange::ReviewAiAddition {
            decision: first.clone(),
        },
        &work.settings,
        Engine::new,
    )
    .unwrap();
    assert!(work.decide(first).is_err());
    assert!(work.decide(Remove { id: title.clone() }).is_err());
    assert!(
        work.decide(KeepAll {
            ids: vec![title.clone()]
        })
        .is_err()
    );
    assert!(work.state().unreviewed.is_empty());
    let changed = EDIT_LIBRARY.replace("\"Cloud Atlas\"", "{Quiet Atlas}");
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), changed);
    work.decide(second).unwrap();
    assert_eq!(
        fs::read_to_string(&work.bib).unwrap(),
        changed.replace("1997", "{1998}")
    );
    assert!(work.decide(UndoEdit { id: title.clone() }).is_err());
    work.decide(UndoEdit { id: year }).unwrap();
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), changed);
    work.decide(UndoEdit { id: title }).unwrap();
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
    assert_eq!(work.state().count, 0);
}

#[test]
fn proposed_edits_require_live_consent_a_matching_review_and_an_unchanged_entry() {
    use AiAdditionDecision::*;
    let work = Fixture::edits();
    for (field, value) in [
        ("file", "changed.pdf"),
        ("note", "new"),
        ("key", "new"),
        ("title", "x}, note={y"),
        ("title", "a\u{202e}b"),
        ("year", "x"),
    ] {
        assert!(work.edit("atlas", field, value).is_err());
    }
    let id = work.edit("atlas", "title", "Quiet Atlas").unwrap();
    let approval = work.approve_edit(&id);
    assert!(
        work.decide(ApplyEdit {
            id: id.clone(),
            confirm: Fingerprint::of_bytes(b"other")
        })
        .is_err()
    );
    fs::write(&work.settings, json!({"library":{"bibtex":work.bib}}).to_string()).unwrap();
    assert!(work.edit("fen", "year", "2000").is_err());
    assert_eq!(
        work.decide(approval.clone()).unwrap_err().kind(),
        WriteProblem::EditsDisabled
    );
    assert_eq!(work.state().confirmations[0].choices.len(), 1);
    work.allow_edits();
    let changed = EDIT_LIBRARY.replace("Private note", "A later note");
    fs::write(&work.bib, &changed).unwrap();
    assert_eq!(work.decide(approval.clone()).unwrap_err().kind(), WriteProblem::Changed);
    work.decide(DontAdd { id }).unwrap();
    assert!(work.decide(approval).is_err());
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), changed);
}

#[test]
fn proposed_edits_stay_with_their_library_and_recovery_never_replays_them() {
    let work = Fixture::edits();
    let id = work.edit("fen", "year", "1998").unwrap();
    let approval = work.approve_edit(&id);
    let other = work.bib.with_file_name("other.bib");
    fs::write(&other, EDIT_LIBRARY).unwrap();
    let mut saved: Value = serde_json::from_str(&fs::read_to_string(&work.settings).unwrap()).unwrap();
    saved["library"]["bibtex"] = json!(other);
    fs::write(&work.settings, saved.to_string()).unwrap();
    assert_eq!(work.state().confirmations[0].choices.len(), 1);
    assert_eq!(work.decide(approval.clone()).unwrap_err().kind(), WriteProblem::NotOpen);
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
    assert_eq!(fs::read_to_string(other).unwrap(), EDIT_LIBRARY);
    work.allow_edits();
    work.decide(approval).unwrap();
    let store = Proposals::beside(&work.settings);
    let mut interrupted = store.get(&id).unwrap();
    interrupted.status = ReviewState::Writing;
    store.save(&interrupted).unwrap();
    let state = work.state();
    assert!(
        state.confirmations[0]
            .choices
            .iter()
            .any(|c| matches!(c.decision, AiAdditionDecision::UndoEdit { .. }))
    );
    assert_eq!(store.get(&id).unwrap().status, ReviewState::Applied);
    work.decide(AiAdditionDecision::UndoEdit { id: id.clone() }).unwrap();
    // A stale question cannot put an edit back on offer after Undo.
    store.save(&interrupted).unwrap();
    let _ = work.state();
    assert_eq!(store.get(&id).unwrap().status, ReviewState::Undone);
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
}

/// Someone saved right before the files traded places, and Ibis stopped before
/// it looked at what came out.
#[test]
fn a_save_that_came_out_in_a_stop_is_kept_and_named() {
    let fixture = Fixture::new();
    let path = ibis_sources::real_path(&fixture.bib).unwrap();
    let store = Proposals::beside(&fixture.settings);
    let before = fs::read_to_string(&path).unwrap();
    let after = format!("{before}\n@book{{ours,title={{Invented}}}}\n");
    let theirs = format!("{before}\n@book{{theirs,title={{A Quiet Save}}}}\n");
    let aside = {
        let print = |text: &str| Fingerprint::of_bytes(text.as_bytes());
        crate::logbook::file::aside(&path, &print(&before), &print(&after)).unwrap()
    };
    let newer = format!("{theirs}% Saved again\n");
    for (came_out, now, ends, kept) in [
        (&before, &after, &after, false),
        (&theirs, &after, &theirs, false),
        (&theirs, &newer, &newer, true),
    ] {
        fs::write(&path, &before).unwrap();
        let step = crate::logbook::bib::step(&path, Some(&before), &after).unwrap();
        crate::logbook::laws::before_write(&store.lock().unwrap(), step);
        // As it stood when Ibis stopped.
        fs::write(&aside, came_out).unwrap();
        fs::write(&path, now).unwrap();
        let told = store.interrupted(Language::default()).unwrap_or_default();
        let other = path.with_file_name("lanterns (other save 1).bib");
        assert_eq!(told.contains("other save 1"), kept, "{told}");
        assert_eq!(fs::read_to_string(other).ok(), kept.then(|| theirs.clone()));
        assert_eq!(fs::read_to_string(&path).unwrap(), *ends);
        assert!(!aside.exists());
    }
}

#[test]
fn interrupted_edit_undo_recovers_on_either_side_of_publication() {
    let work = Fixture::edits();
    let id = work.edit("fen", "year", "1998").unwrap();
    work.decide(work.approve_edit(&id)).unwrap();
    let store = Proposals::beside(&work.settings);
    let begun = store.get(&id).unwrap();
    let changed = fs::read_to_string(&work.bib).unwrap();

    // The process stopped with the original change still in the file.
    let undo = begun_undo(&store, &begun);
    assert_eq!(work.state().count, 1);
    let ready = store.get(&id).unwrap();
    assert_eq!(ready.status, ReviewState::Applied);
    assert_eq!(ready, begun);
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), changed);
    work.decide(AiAdditionDecision::UndoEdit { id: id.clone() }).unwrap();

    // This time Undo published and only the final journal update was lost.
    undo.leave(&store);
    store.save(&begun).unwrap();
    assert_eq!(work.state().count, 0);
    let done = store.get(&id).unwrap();
    assert_eq!(done.status, ReviewState::Undone);
    assert!(done.change().is_none());
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
}

#[test]
fn an_interrupted_edit_can_only_be_undone_when_the_reviewed_file_is_back() {
    let work = Fixture::edits();
    let id = work.edit("fen", "year", "1998").unwrap();
    work.decide(work.approve_edit(&id)).unwrap();
    let store = Proposals::beside(&work.settings);
    let mut writing = store.get(&id).unwrap();
    writing.status = ReviewState::Writing;
    store.save(&writing).unwrap();
    let later = fs::read_to_string(&work.bib)
        .unwrap()
        .replace("Private note", "Later note");
    fs::write(&work.bib, &later).unwrap();
    let state = work.state();
    let undo = state.confirmations[0]
        .choices
        .iter()
        .find(|c| matches!(&c.decision, AiAdditionDecision::UndoEdit {id: key} if key==&id))
        .unwrap();
    assert_eq!(
        work.decide(undo.decision.clone()).unwrap_err().kind(),
        WriteProblem::Changed
    );
    assert_eq!(store.get(&id).unwrap().status, ReviewState::Applied);
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), later);
    fs::write(&work.bib, later.replace("Later note", "Private note")).unwrap();
    work.decide(undo.decision.clone()).unwrap();
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
    assert_eq!(work.state().count, 0);
}

#[test]
fn cancelled_edit_and_undo_leave_the_review_ready_without_a_refresh() {
    let work = Fixture::edits();
    let id = work.edit("fen", "year", "1998").unwrap();
    let store = Proposals::beside(&work.settings);
    let cancel = Cancellation::default();
    cancel.cancel();
    let refuse = |confirm| {
        let store = store.lock().unwrap();
        let previous = store.get(&id).unwrap();
        let failure = work
            .engine
            .decide_edit(&store, &work.settings, &id, confirm, &cancel)
            .unwrap_err();
        assert_eq!(failure.kind(), WriteProblem::Cancelled);
        assert_eq!(store.get(&id).unwrap(), previous);
    };
    refuse(store.get(&id).unwrap().edit_confirm());
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
    work.decide(work.approve_edit(&id)).unwrap();
    refuse(None);
    work.decide(AiAdditionDecision::UndoEdit { id }).unwrap();
    assert_eq!(fs::read_to_string(&work.bib).unwrap(), EDIT_LIBRARY);
}
