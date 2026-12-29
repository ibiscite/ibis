use super::*;
use std::fs;

fn id(seed: char) -> DeliveryId {
    DeliveryId::try_from(seed.to_string().repeat(32)).unwrap_or_else(|error| panic!("{error}"))
}

fn deliveries_in(directory: &tempfile::TempDir) -> Logbook {
    Logbook::beside(&directory.path().join("settings.json"))
}

#[test]
fn only_one_of_many_racing_claims_may_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let claims: Vec<_> = (0..8)
        .map(|_| {
            let deliveries = deliveries_in(&directory);
            std::thread::spawn(move || deliveries.claim(&id('c'), WriteTarget::Clipboard))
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
    assert!(deliveries.claim(&id('a'), WriteTarget::Clipboard)?);
    fs::write(directory.path().join("logbook/deliveries"), "not json\n")?;
    assert!(deliveries.claim(&id('a'), WriteTarget::Clipboard).is_err());
    assert!(deliveries.claim(&id('d'), WriteTarget::Clipboard).is_err());
    // A file that cannot be written refuses the claim, so nothing pastes.
    let blocked = tempfile::tempdir()?;
    fs::create_dir_all(blocked.path().join("logbook/deliveries"))?;
    assert!(deliveries_in(&blocked).claim(&id('e'), WriteTarget::Clipboard).is_err());
    Ok(())
}

#[test]
fn a_cut_record_holds_back_an_old_draft_but_allows_a_new_delivery() -> io::Result<()> {
    for cut in ["", "\0\0\0\0", "{\"version\":2,\"entries\":[{\"own"] {
        let directory = tempfile::tempdir()?;
        let deliveries = deliveries_in(&directory);
        fs::create_dir(directory.path().join("logbook"))?;
        fs::write(directory.path().join("logbook/deliveries"), cut)?;
        assert!(!deliveries.contains(&id('a')));
        // What it said is unknown, also once a new file has begun. What is collected later is not.
        let mark = Fingerprint::of_bytes(b"collected");
        let before = SystemTime::now() - Duration::from_secs(1);
        assert_eq!(deliveries.whereabouts(&mark, before), Whereabouts::Unknown);
        assert!(deliveries.claim(&id('a'), WriteTarget::Clipboard)?);
        assert!(!deliveries.claim(&id('a'), WriteTarget::Clipboard)?);
        assert_eq!(deliveries.whereabouts(&mark, before), Whereabouts::Unknown);
        let later = SystemTime::now() + Duration::from_secs(1);
        assert_eq!(deliveries.whereabouts(&mark, later), Whereabouts::NotSent);
    }
    Ok(())
}

#[test]
fn the_file_keeps_only_recent_ids() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    for n in 0..=MAX_KEPT {
        let id = DeliveryId::try_from(format!("{n:032x}")).map_err(io::Error::other)?;
        assert!(deliveries.claim(&id, WriteTarget::Clipboard)?);
    }
    let text = fs::read_to_string(directory.path().join("logbook/deliveries"))?;
    let file: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(file["entries"].as_array().map(Vec::len), Some(MAX_KEPT));
    assert_eq!(file["entries"][0]["outcome"]["operation"], format!("{:032x}", 1));
    // An hour-old claim is forgotten.
    let mut old = file;
    old["entries"][0]["at_ms"] = 1.into();
    fs::write(directory.path().join("logbook/deliveries"), format!("{old}\n"))?;
    assert!(deliveries.claim(&id('b'), WriteTarget::Clipboard)?);
    assert!(deliveries.claim(&format!("{:032x}", 1).try_into().unwrap(), WriteTarget::Clipboard)?);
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
    assert!(store.claim(&id, WriteTarget::Document)?);
    store.finish(&id, DeliveryEffect::WordInserted {})?;
    assert!(
        deliveries_in(&directory)
            .finish(&id, DeliveryEffect::WriteFailed {})
            .is_err()
    );
    Ok(())
}

#[test]
fn an_uncertain_paste_stays_spent_and_answers_only_who_knows_it() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let store = deliveries_in(&directory);
    let delivery = id('c');
    let lookup = WriteLookup {
        operation: delivery.clone().into(),
    };
    assert!(store.claim(&delivery, WriteTarget::Document)?);
    let outcome = store.finish(&delivery, DeliveryEffect::PasteSent {})?;
    assert_eq!(outcome.status, WriteStatus::Unknown);
    let restart = deliveries_in(&directory);
    assert_eq!(restart.lookup(&lookup)?, Some(outcome));
    assert!(!restart.claim(&delivery, WriteTarget::Document)?);
    Ok(())
}

#[test]
fn only_a_citation_that_may_be_in_a_document_is_held_back() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    let before = SystemTime::now() - Duration::from_secs(1);
    let mark = |seed: char| Fingerprint::of_bytes(&[seed as u8]);
    let held = |seed| deliveries.whereabouts(&mark(seed), before) == Whereabouts::Sent;
    assert!(deliveries.claim(&id('d'), WriteTarget::Document)?);
    assert!(!held('d'));
    deliveries.sending(&id('d'), Some(mark('d')))?;
    assert!(held('d'));
    // What was collected and saved after it is another citation, even with the same papers.
    let later = SystemTime::now() + Duration::from_secs(1);
    assert_eq!(deliveries.whereabouts(&mark('d'), later), Whereabouts::NotSent);
    // Another citation was not delivered by it, such as one kept while an editor asked.
    assert!(!held('c'));
    // Ibis took it back from Writer.
    deliveries.not_sent(&id('d'))?;
    assert!(!held('d'));
    // The shell or Word gets it instead, or the time was over.
    deliveries.hand_over(&id('d'), Some(mark('d')))?;
    assert!(held('d'));
    deliveries.hand_over(&id('d'), None)?;
    assert!(!held('d'));
    // Known by now, but the engine can end before it clears what was collected.
    for (seed, effect, expected) in [
        ('e', DeliveryEffect::WriteFailed {}, false),
        ('f', DeliveryEffect::Copied { reason: None }, false),
        ('a', DeliveryEffect::PasteSent {}, true),
    ] {
        assert!(deliveries.claim(&id(seed), WriteTarget::Document)?);
        deliveries.hand_over(&id(seed), Some(mark(seed)))?;
        deliveries.finish(&id(seed), effect)?;
        assert_eq!(held(seed), expected, "{effect:?}");
    }
    Ok(())
}
