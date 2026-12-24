use super::*;

fn id(seed: char) -> DeliveryId {
    DeliveryId::try_from(seed.to_string().repeat(32)).unwrap_or_else(|error| panic!("{error}"))
}

fn deliveries_in(directory: &tempfile::TempDir) -> Deliveries {
    Deliveries::beside(&directory.path().join("settings.json"))
}

#[test]
fn only_the_first_claim_of_a_delivery_may_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    assert!(deliveries_in(&directory).claim(&id('a'), WriteTarget::Clipboard, None)?);
    // The reply was lost: the shell asks again, maybe of a restarted daemon.
    let restarted = deliveries_in(&directory);
    assert!(!restarted.claim(&id('a'), WriteTarget::Clipboard, None)?);
    assert!(!restarted.claim(&id('a'), WriteTarget::Clipboard, None)?);
    // The next Return is its own delivery.
    assert!(restarted.claim(&id('b'), WriteTarget::Clipboard, None)?);
    Ok(())
}

#[test]
fn only_one_of_many_racing_claims_may_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let claims: Vec<_> = (0..8)
        .map(|_| {
            let deliveries = deliveries_in(&directory);
            std::thread::spawn(move || deliveries.claim(&id('c'), WriteTarget::Clipboard, None))
        })
        .collect();
    let mut first = 0;
    for claim in claims {
        if claim.join().map_err(|_| io::Error::other("a claim panicked"))?? {
            first += 1;
        }
    }
    assert_eq!(first, 1);
    Ok(())
}

#[test]
fn an_unreadable_file_lets_nothing_paste_until_it_is_replaced() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    assert!(deliveries.claim(&id('a'), WriteTarget::Clipboard, None)?);
    fs::write(directory.path().join("deliveries.json"), "not json\n")?;
    assert!(deliveries.claim(&id('a'), WriteTarget::Clipboard, None).is_err());
    assert!(deliveries.claim(&id('d'), WriteTarget::Clipboard, None).is_err());
    // A file that cannot be written refuses the claim, so nothing pastes.
    let blocked = Deliveries::open(directory.path().join("blocked.json"));
    fs::create_dir(directory.path().join("blocked.json"))?;
    assert!(blocked.claim(&id('e'), WriteTarget::Clipboard, None).is_err());
    Ok(())
}

#[test]
fn a_file_a_power_cut_damaged_does_not_stop_later_deliveries() -> io::Result<()> {
    for cut in ["", "\0\0\0\0", "{\"version\":2,\"entries\":[{\"own"] {
        let directory = tempfile::tempdir()?;
        let deliveries = deliveries_in(&directory);
        fs::write(directory.path().join("deliveries.json"), cut)?;
        assert!(!deliveries.contains(&id('a')));
        assert!(deliveries.claim(&id('a'), WriteTarget::Clipboard, None)?);
        assert!(!deliveries.claim(&id('a'), WriteTarget::Clipboard, None)?);
    }
    Ok(())
}

#[test]
fn the_file_keeps_only_recent_ids() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    for n in 0..=MAX_KEPT {
        let id = DeliveryId::try_from(format!("{n:032x}")).map_err(io::Error::other)?;
        assert!(deliveries.claim(&id, WriteTarget::Clipboard, None)?);
    }
    let text = fs::read_to_string(directory.path().join("deliveries.json"))?;
    let file: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(file["entries"].as_array().map(Vec::len), Some(MAX_KEPT));
    assert_eq!(file["entries"][0]["outcome"]["operation"], format!("{:032x}", 1));
    // An hour-old claim is forgotten.
    let mut old = file;
    old["entries"][0]["at_ms"] = 1.into();
    fs::write(directory.path().join("deliveries.json"), format!("{old}\n"))?;
    assert!(deliveries.claim(&id('b'), WriteTarget::Clipboard, None)?);
    assert!(deliveries.claim(&format!("{:032x}", 1).try_into().unwrap(), WriteTarget::Clipboard, None)?);
    Ok(())
}

#[test]
fn only_well_formed_ids_are_accepted() {
    for bad in ["", "ABCDEF0123456789ABCDEF0123456789", "../x", &"a".repeat(33)] {
        assert!(DeliveryId::try_from(bad.to_owned()).is_err(), "{bad}");
        assert!(serde_json::from_str::<DeliveryId>(&format!("{bad:?}")).is_err());
    }
}

#[test]
fn a_second_completion_cannot_rewrite_the_first_receipt() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let store = deliveries_in(&directory);
    let id = id('a');
    assert!(store.claim(&id, WriteTarget::Document, None)?);
    store.finish(&id, DeliveryEffect::WordInserted {})?;
    assert!(
        deliveries_in(&directory)
            .finish(&id, DeliveryEffect::WriteFailed {})
            .is_err()
    );
    Ok(())
}

#[test]
fn uncertain_paste_preserves_only_the_owners_independent_project_undo() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let store = deliveries_in(&directory);
    let delivery = id('c');
    let mut lookup = WriteLookup {
        operation: delivery.clone().into(),
        session: Some("invented-session".into()),
    };
    assert!(store.claim(&delivery, WriteTarget::Document, lookup.session.as_deref())?);
    store.project(&delivery, Some("invented-undo".into()))?;
    let outcome = store.finish(&delivery, DeliveryEffect::PasteSent {})?;
    assert_eq!(outcome.status, WriteStatus::Unknown);
    assert_eq!(outcome.undo.as_deref(), Some("invented-undo"));
    let restart = deliveries_in(&directory);
    assert_eq!(restart.lookup(&lookup)?, Some(outcome));
    lookup.session = None;
    assert_eq!(restart.lookup(&lookup)?, None);
    assert!(!restart.claim(&delivery, WriteTarget::Document, None)?);
    Ok(())
}

#[test]
fn only_a_citation_that_may_be_in_a_document_is_held_back() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    let before = SystemTime::now() - Duration::from_secs(1);
    let mark = |seed: char| Fingerprint::of_bytes(&[seed as u8]);
    let claim = |seed| deliveries.claim_collected(&id(seed), WriteTarget::Document, None, Some(mark(seed)));
    // A copy that was never confirmed is in no document.
    assert!(deliveries.claim_collected(&id('b'), WriteTarget::Clipboard, None, Some(mark('b')))?);
    assert!(!deliveries.may_be_in_a_document(&mark('b'), before));
    // Word may be inserting it when the engine ends.
    assert!(claim('d')?);
    assert!(deliveries.may_be_in_a_document(&mark('d'), before));
    deliveries.sending(&id('d'), true)?;
    assert!(deliveries.may_be_in_a_document(&mark('d'), before));
    // What was collected and saved after it is another citation, even with the same papers.
    assert!(!deliveries.may_be_in_a_document(&mark('d'), SystemTime::now() + Duration::from_secs(1)));
    // Another citation was not delivered by it, such as one kept while an editor asked.
    assert!(!deliveries.may_be_in_a_document(&mark('c'), before));
    // Known by now, but the engine can end before it clears what was collected.
    for (seed, effect, held) in [
        ('e', DeliveryEffect::WriteFailed {}, false),
        ('f', DeliveryEffect::Copied { reason: None }, false),
        ('a', DeliveryEffect::PasteSent {}, true),
    ] {
        assert!(claim(seed)?);
        deliveries.finish(&id(seed), effect)?;
        assert_eq!(deliveries.may_be_in_a_document(&mark(seed), before), held, "{effect:?}");
    }
    Ok(())
}
