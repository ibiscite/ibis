use super::*;
use std::error::Error;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::sync::mpsc;
use std::thread;

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// A one-request-per-answer stand-in for Zotero. Each answer is a status and a
/// JSON body; the requests it saw come back on the channel.
fn zotero(answers: Vec<(u16, String)>) -> Result<(u16, mpsc::Receiver<String>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let (sent, seen) = mpsc::channel();
    thread::spawn(move || {
        for (status, body) in answers {
            let Ok((stream, _)) = listener.accept() else { return };
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
                head.push_str(&line);
                if line == "\r\n" {
                    break;
                }
            }
            let mut request = vec![0; length];
            if reader.read_exact(&mut request).is_err() {
                return;
            }
            let _ = sent.send(head + &String::from_utf8_lossy(&request));
            let reply = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = reader.get_mut().write_all(reply.as_bytes());
        }
    });
    Ok((port, seen))
}

fn result(value: Value) -> (u16, String) {
    (200, json!({"jsonrpc": "2.0", "id": 1, "result": value}).to_string())
}

#[test]
fn live_keys_come_from_one_read_only_call_per_batch() -> Result {
    let (port, seen) = zotero(vec![
        result(json!({"ABCD2345": "Synthetic2026", "EFGH6789": null})),
        result(json!({"ABCD2345": "Synthetic2026"})),
    ])?;
    let until = Instant::now() + KEYS_DEADLINE;
    let keys = LiveBbt::on_port(port).key_batch(None, &["ABCD2345", "EFGH6789", "bad:key"], until)?;
    assert_eq!(
        keys,
        BTreeMap::from([("ABCD2345".to_owned(), "Synthetic2026".to_owned())])
    );

    let request = seen.recv()?;
    assert!(request.starts_with("POST /better-bibtex/json-rpc HTTP/1.1\r\n"));
    assert!(!request.to_ascii_lowercase().contains("origin:"));
    let body: Value = serde_json::from_str(request.split("\r\n\r\n").nth(1).ok_or("body")?)?;
    assert_eq!(body["method"], "item.citationkey");
    // The malformed item key is never sent.
    assert_eq!(body["params"], json!([["ABCD2345", "EFGH6789"]]));

    // An answer that leaves out a key it was asked about is not "no key".
    assert_eq!(
        LiveBbt::on_port(port).key_batch(None, &["ABCD2345", "EFGH6789"], until),
        Err(BbtError::Malformed)
    );
    Ok(())
}

#[test]
fn zotero_without_better_bibtex_is_unavailable_not_an_error() -> Result {
    let (port, _) = zotero(vec![
        (404, "No endpoint found".to_owned()),
        (
            200,
            json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32601, "message": "x"}}).to_string(),
        ),
        (
            200,
            json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32603, "message": "x"}}).to_string(),
        ),
        (302, "{}".to_owned()),
    ])?;
    let live = LiveBbt::on_port(port);
    let until = Instant::now() + KEYS_DEADLINE;
    assert_eq!(live.key_batch(None, &["ABCD2345"], until), Err(BbtError::Unavailable));
    assert_eq!(live.key_batch(None, &["ABCD2345"], until), Err(BbtError::Malformed));
    assert_eq!(live.key_batch(None, &["ABCD2345"], until), Err(BbtError::Malformed));
    assert_eq!(live.libraries(), Err(BbtError::Malformed));
    Ok(())
}

#[test]
fn live_keys_resume_after_the_work_cap_and_retry_an_interrupted_batch() {
    let keys: Vec<_> = (0..=MAX_LIVE_KEYS).map(|number| format!("SYN{number:05}")).collect();
    let mut scan = KeyScan::default();
    let mut requests = 0;
    let complete = scan
        .advance(
            keys.iter().map(String::as_str),
            &mut KeyBudget::default(),
            &|| false,
            |batch, _| {
                assert_eq!(batch.len(), BATCH);
                assert_eq!(batch[0], keys[requests * BATCH]);
                requests += 1;
                Ok(BTreeMap::from([(batch[0].to_owned(), format!("Invented{requests}"))]))
            },
        )
        .unwrap();
    assert!(!complete);
    assert_eq!(requests, MAX_LIVE_KEYS / BATCH);
    assert_eq!(scan.values.len(), requests);

    let mut budget = KeyBudget::default();
    let wanted = keys[MAX_LIVE_KEYS].as_str();
    assert_eq!(
        scan.advance(keys.iter().map(String::as_str), &mut budget, &|| false, |batch, _| {
            assert_eq!(batch, [wanted]);
            Err(BbtError::Malformed)
        }),
        Err(BbtError::Malformed)
    );
    assert_eq!(scan.values.len(), requests);
    assert!(
        scan.advance(keys.iter().map(String::as_str), &mut budget, &|| false, |batch, _| {
            assert_eq!(batch, [wanted]);
            Ok(BTreeMap::from([(wanted.to_owned(), "InventedLast".to_owned())]))
        })
        .unwrap()
    );
    assert_eq!(scan.values.get(wanted).map(String::as_str), Some("InventedLast"));
}

#[test]
fn an_export_names_the_translator_and_library() -> Result {
    let entry = "@book{Synthetic2026,\n  title = {Invented},\n}\n";
    let (port, seen) = zotero(vec![
        result(json!(entry)),
        result(json!(entry)),
        (
            200,
            json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32603, "message": "unknown key"}}).to_string(),
        ),
    ])?;
    let live = LiveBbt::on_port(port);
    assert_eq!(live.export(None, &["Synthetic2026"], true)?, entry);
    let body: Value = serde_json::from_str(seen.recv()?.split("\r\n\r\n").nth(1).ok_or("body")?)?;
    assert_eq!(body["method"], "item.export");
    assert_eq!(body["params"], json!([["Synthetic2026"], "Better BibLaTeX"]));
    assert_eq!(live.export(Some(3), &["Synthetic2026"], false)?, entry);
    let body: Value = serde_json::from_str(seen.recv()?.split("\r\n\r\n").nth(1).ok_or("body")?)?;
    assert_eq!(body["params"], json!([["Synthetic2026"], "Better BibTeX", 3]));
    assert_eq!(live.export(None, &["Missing2026"], false), Err(BbtError::Malformed));
    // A key that could not be a citation key is never sent.
    assert_eq!(live.export(None, &["bad\nkey"], false), Err(BbtError::Malformed));
    Ok(())
}

#[test]
fn the_zotero_selection_comes_from_one_cayw_read() -> Result {
    let picks = json!([
        {"id": 1, "citationKey": "vale2024", "uri": "http://zotero.org/users/local/AbCd1234/items/ABCD2345", "itemType": "journalArticle"},
        {"id": 2, "citationKey": "", "uri": "http://zotero.org/groups/42/items/EFGH6789", "itemType": "book"},
        {"id": 3, "citationKey": "", "uri": "http://zotero.org/users/local/AbCd1234/items/NOTE2345", "itemType": "note", "note": "<p>x</p>"},
        {"id": 4, "citationKey": "", "uri": "http://example.org/items/ABCD2345"},
        {"id": 5, "citationKey": "", "uri": "http://zotero.org/users/7/items/bad"}
    ]);
    let (port, seen) = zotero(vec![
        (200, picks.to_string()),
        (200, String::new()),
        (404, String::new()),
    ])?;
    let bbt = LiveBbt::on_port(port);
    let selected = bbt.selected(Duration::from_secs(2))?;
    assert_eq!(
        selected,
        [
            SelectedItem {
                group: None,
                key: "ABCD2345".into()
            },
            SelectedItem {
                group: Some(42),
                key: "EFGH6789".into()
            },
        ]
    );
    let request = seen.recv()?;
    assert!(
        request.starts_with("GET /better-bibtex/cayw?selected=1&format=json HTTP/1.1\r\n"),
        "{request}"
    );
    assert_eq!(bbt.selected(Duration::from_secs(2))?, []);
    assert_eq!(bbt.selected(Duration::from_secs(2)), Err(BbtError::Unavailable));
    Ok(())
}
