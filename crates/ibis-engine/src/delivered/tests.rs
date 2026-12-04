use super::*;
use DeliveryAction::{Copy, Paste};

fn id(seed: char) -> DeliveryId {
    DeliveryId::try_from(seed.to_string().repeat(32)).unwrap_or_else(|error| panic!("{error}"))
}

fn deliveries_in(directory: &tempfile::TempDir) -> Deliveries {
    Deliveries::beside(&directory.path().join("settings.json"))
}

#[test]
fn only_the_first_claim_of_a_delivery_may_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    assert_eq!(deliveries_in(&directory).claim(&id('a'), Some(Paste))?, Claim::Granted);
    // The reply was lost: the shell asks again, maybe of a restarted daemon.
    let restarted = deliveries_in(&directory);
    assert_eq!(restarted.claim(&id('a'), Some(Paste))?, Claim::AlreadyGranted);
    assert_eq!(restarted.claim(&id('a'), Some(Copy))?, Claim::AlreadyGranted);
    // The next Return is its own delivery.
    assert_eq!(restarted.claim(&id('b'), Some(Paste))?, Claim::Granted);
    Ok(())
}

#[test]
fn an_id_used_for_copy_cannot_grant_a_paste_in_another_process() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let copied = id('a');
    assert_eq!(deliveries_in(&directory).claim(&copied, Some(Copy))?, Claim::NotGranted);
    assert_eq!(
        deliveries_in(&directory).claim(&copied, Some(Paste))?,
        Claim::NotGranted
    );
    assert_eq!(deliveries_in(&directory).claim(&copied, None)?, Claim::NotGranted);
    Ok(())
}

#[test]
fn only_one_of_many_racing_claims_may_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let claims: Vec<_> = (0..8)
        .map(|_| {
            let deliveries = deliveries_in(&directory);
            std::thread::spawn(move || deliveries.claim(&id('c'), Some(Paste)))
        })
        .collect();
    let mut first = 0;
    for claim in claims {
        if claim.join().map_err(|_| io::Error::other("a claim panicked"))?? == Claim::Granted {
            first += 1;
        }
    }
    assert_eq!(first, 1);
    Ok(())
}

#[test]
fn an_unreadable_or_missing_ledger_cannot_grant_a_replay() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    assert_eq!(deliveries.claim(&id('a'), Some(Paste))?, Claim::Granted);
    let path = directory.path().join("deliveries.json");
    fs::write(&path, "not json")?;
    assert!(deliveries.claim(&id('a'), Some(Paste)).is_err());
    fs::remove_file(path)?;
    assert!(deliveries.claim(&id('a'), Some(Paste)).is_err());
    Ok(())
}

#[test]
fn a_grant_survives_later_claims() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let deliveries = deliveries_in(&directory);
    for n in 0..80 {
        let id = DeliveryId::try_from(format!("{n:032x}")).map_err(io::Error::other)?;
        assert_eq!(deliveries.claim(&id, Some(Paste))?, Claim::Granted);
    }
    assert_eq!(deliveries.claim(&id('0'), Some(Paste))?, Claim::AlreadyGranted);
    Ok(())
}

#[test]
fn only_well_formed_ids_are_accepted() {
    for bad in ["", "ABCDEF0123456789ABCDEF0123456789", "../x", &"a".repeat(33)] {
        assert!(DeliveryId::try_from(bad.to_owned()).is_err(), "{bad}");
        assert!(serde_json::from_str::<DeliveryId>(&format!("{bad:?}")).is_err());
    }
}
