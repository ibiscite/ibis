//! Everything goes to a stand-in for the services, never to a real account.
use super::*;
use crate::abilities::sending::{SendPlan, SendState};
use crate::home::Words;
use crate::online::tests::{Server, dispatch};
use crate::service::share::PackReview;
use crate::{Cancellation, Engine, Method};
use ibis_core::contract::{ErrorReason, Language};
use serde_json::{Value, json};

/// The receipt GitHub gives: each file it was sent, by name and size.
fn gist_of(body: &[u8]) -> Value {
    let sent: Value = serde_json::from_slice(body).unwrap();
    let files = sent["files"].as_object().unwrap().iter().map(|(name, file)| {
        let size = file["content"].as_str().unwrap().len();
        (name.clone(), json!({"filename": name, "size": size}))
    });
    json!({
        "html_url": "https://gist.github.com/invented/abc",
        "public": false,
        "files": files.collect::<serde_json::Map<_, _>>(),
    })
}

fn answers(path: &str, headers: &str, body: &[u8]) -> Option<Option<(&'static str, String)>> {
    let path = path.split('?').next().unwrap();
    let by = |token: &str| headers.contains(&format!("authorization: bearer {token}"));
    let created = |answer: Value| ("201 Created", answer.to_string());
    let bucket = |host: &str, id: u32| format!("https://{host}/api/files/bucket-{id}");
    Some(Some(match path {
        "/api/deposit/depositions" if by("partial-token") => {
            created(json!({"id": 78, "links": {"bucket": bucket("sandbox.zenodo.org", 78)}}))
        }
        "/api/deposit/depositions" if by("quiet-token") => {
            created(json!({"id": 79, "links": {"bucket": bucket("zenodo.org", 79)}}))
        }
        "/api/deposit/depositions" if by("lost-draft") => return Some(None),
        "/api/deposit/depositions" if by("lost-file") => {
            created(json!({"id": 80, "links": {"bucket": bucket("zenodo.org", 80)}}))
        }
        "/api/files/bucket-80/References.bib" => return Some(None),
        "/api/deposit/depositions" if by("invented-token") => {
            created(json!({"id": 77, "links": {"bucket": bucket("zenodo.org", 77)}}))
        }
        "/api/deposit/depositions" => ("403 Forbidden", r#"{"status":403}"#.into()),
        _ if path.starts_with("/api/files/bucket-78/") => ("403 Forbidden", "{}".into()),
        // Taken in, but not a word on what arrived.
        "/api/files/bucket-79/References.bib" => ("202 Accepted", String::new()),
        _ if path.starts_with("/api/files/") => {
            let name = path.rsplit('/').next().unwrap().replace("%20", " ");
            created(json!({"key": name, "size": body.len()}))
        }
        "/gists" if by("lost-gist") => return Some(None),
        "/gists" => {
            let mut gist = if by("invented-gist-token")
                || by("wrong-audience")
                || by("wrong-page")
                || by("leaked")
                || by("short-gist")
            {
                gist_of(body)
            } else {
                return Some(Some(("401 Unauthorized", r#"{"message":"Bad credentials"}"#.into())));
            };
            if by("wrong-audience") || by("wrong-page") {
                gist["public"] = json!(true);
            }
            if by("leaked") || by("wrong-page") {
                gist["html_url"] = json!("https://leaked@gist.github.com/invented/abc?token=leaked");
            }
            if by("short-gist") {
                gist["files"]["References.bib"]["size"] = json!(1);
            }
            created(gist)
        }
        _ => return None,
    }))
}

#[test]
fn upload_reviews_bind_text_and_attachments_to_one_native_account_and_never_retry() {
    let server = Server::answering(answers);
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("fen.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    let library = folder.path().join("refs.bib");
    std::fs::write(
        &library,
        "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, year={2026}, file={fen.pdf}}",
    )
    .unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let request = serde_json::from_value(json!({
        "items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true,
    }))
    .unwrap();
    let words = Words(Language::English);
    let cancel = Cancellation::default();
    let prepare = |slot: usize, token: &str| {
        let mut pack = PackReview::default();
        engine.share_with_review(&request, &cancel, Some(&mut pack)).unwrap();
        let read = |account: ibis_os::secrets::Account<'_>| {
            Ok((SENDS.to[slot].account.store == account).then(|| token.to_owned()))
        };
        let rows = pack.sending.review(&[&SENDS], true, words, &cancel, read).unwrap();
        assert!(!serde_json::to_string(&rows).unwrap().contains(token));
        // Accounts nobody added are not offered.
        assert_eq!(rows.len(), 1);
        // A program reads the names the service gets, with no folder in them.
        let files = pack.sending.files_for(&SENDS.to[slot]);
        assert!(files.iter().all(|file| !file.path.contains('/')));
        assert_eq!(files.iter().any(|file| file.path.ends_with(".pdf")), slot != 2);
        let row = &rows[0];
        assert!(row.review.contains("Reading list.html") && row.review.contains("Key ID"));
        let account = SENDS.to[slot].account;
        assert_eq!(row.destination, words.get(account.label));
        assert!(row.review.contains(&crate::service::accounts::key_id(token)));
        assert_eq!(row.review.contains(".pdf"), slot != 2);
        assert!(row.review.lines().any(|line| line == "Reading list"), "{}", row.review);
        if slot == 2 {
            assert!(row.review.contains("PDF"));
        }
        (pack.sending, row.confirmation.clone().unwrap())
    };
    let send = |slot, token: &str| {
        let (plan, id) = prepare(slot, token);
        plan.send(&engine, &id, Words(Language::Spanish), &cancel, |_| {
            Ok(Some(token.to_owned()))
        })
    };

    let mut blocked = SendPlan::default();
    let offline = blocked
        .review(&[&SENDS], false, words, &cancel, |_| {
            panic!("offline review read a key")
        })
        .unwrap();
    assert!(offline.iter().all(|offer| offer.confirmation.is_none()));
    for (error, reason) in [
        (ibis_os::secrets::SecretError::Locked, "reason-store-locked"),
        (ibis_os::secrets::SecretError::Denied, "reason-store-denied"),
    ] {
        let rows = blocked
            .review(&[&SENDS], true, words, &cancel, |_| {
                Err(crate::service::accounts::store_error(error))
            })
            .unwrap();
        // One password store is locked once, not once for each account.
        assert_eq!(rows.len(), 1);
        assert!(rows[0].confirmation.is_none() && rows[0].review == words.get(reason));
    }
    let nobody = blocked.review(&[&SENDS], true, words, &cancel, |_| Ok(None)).unwrap();
    assert_eq!(nobody.len(), 1);
    assert_eq!(nobody[0].review, words.get("upload-setup"));
    let (plan, id) = prepare(0, "invented-token");
    assert!(
        plan.send(&engine, &id, words, &cancel, |_| Ok(Some("changed".into())))
            .is_err()
    );
    let (plan, id) = prepare(1, "sandbox-token");
    let off = server.engine(folder.path(), false);
    assert_eq!(
        plan.send(&off, &id, words, &cancel, |_| panic!("offline read"))
            .err()
            .unwrap()
            .reason,
        Some(ErrorReason::OnlineActionsOff)
    );
    server.engine(folder.path(), true);
    assert!(server.requests.lock().unwrap().is_empty());
    for slot in [0, 2] {
        assert_eq!(
            send(slot, "stale-token").err().unwrap().reason,
            Some(ErrorReason::TokenRefused)
        );
    }
    let draft = send(0, "invented-token").unwrap();
    assert_eq!(draft.link, "https://zenodo.org/uploads/77");
    let partial = send(1, "partial-token").unwrap();
    assert_eq!(partial.link, "https://sandbox.zenodo.org/uploads/78");
    // Nothing was confirmed, so nothing counts as sent.
    assert!(partial.files.is_empty() && partial.message.contains("References.bib"));
    let unknown = send(2, "lost-gist").unwrap();
    assert_eq!(unknown.link, "https://gist.github.com/");
    assert_eq!(unknown.message, Words(Language::Spanish).get("upload-unknown"));
    let gist = send(2, "invented-gist-token").unwrap();
    assert_eq!(gist.link, "https://gist.github.com/invented/abc");

    let (plan, id) = prepare(0, "invented-token");
    std::fs::write(&pdf, b"%PDF-1.7\nreplaced after review\n").unwrap();
    assert!(
        plan.send(&engine, &id, words, &cancel, |_| Ok(Some("invented-token".into())))
            .is_err()
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.iter().filter(|r| r.line.starts_with("POST ")).count(), 6);
    assert!(!requests.iter().any(|r| r.line.contains("publish")));
    let created = requests
        .iter()
        .find(|r| r.line.starts_with("POST /api/deposit") && r.headers.contains("invented-token"))
        .unwrap();
    let metadata: Value = serde_json::from_slice(&created.body).unwrap();
    assert_eq!(metadata["metadata"]["title"], "Reading list");
    assert!(
        metadata["metadata"]["description"]
            .as_str()
            .unwrap()
            .starts_with("<ol>")
    );
    let uploads: Vec<_> = requests
        .iter()
        .filter(|r| r.line.starts_with("PUT /api/files/bucket-77/"))
        .collect();
    assert_eq!(uploads.len(), draft.files.len());
    assert!(
        uploads
            .iter()
            .all(|r| r.headers.contains("authorization: bearer invented-token"))
    );
    assert_eq!(
        uploads
            .iter()
            .find(|r| r.line.contains("Fen%202026%20-%20Invented%20lanterns.pdf"))
            .unwrap()
            .body,
        b"%PDF-1.7\ninvented\n"
    );
    assert_eq!(
        requests
            .iter()
            .filter(|r| r.line.starts_with("PUT /api/files/bucket-78/"))
            .count(),
        1
    );
    let sent: Value = serde_json::from_slice(&requests.last().unwrap().body).unwrap();
    assert_eq!(sent["public"], false);
    assert_eq!(sent["description"], "Reading list");
    let files = sent["files"].as_object().unwrap();
    assert!(
        files
            .values()
            .all(|file| !file["content"].as_str().unwrap().contains("Attachments")),
        "A text-only Gist must not promise an Attachments folder"
    );
    assert!(
        files["References.bib"]["content"]
            .as_str()
            .unwrap()
            .contains("fen2026lanterns")
    );
    assert_eq!(files.len(), gist.files.len());
    assert!(files.keys().all(|n| !n.ends_with(".pdf")));
}

/// Turning Online actions off stops a file on its way, and says what is already there.
#[test]
fn an_upload_stops_with_online_actions_and_says_what_left() {
    let server = Server::answering(answers);
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("fen.pdf"),
        [b"%PDF-1.7\n".as_slice(), &[b'x'; 1 << 20]].concat(),
    )
    .unwrap();
    let library = folder.path().join("refs.bib");
    let keys: Vec<_> = (0..200).map(|n| format!("fen2026{n:03}")).collect();
    let entries = keys.iter().map(|key| {
        let file = if key == "fen2026000" { ", file={fen.pdf}" } else { "" };
        format!("@book{{{key}, author={{Fen, Rui}}, title={{Invented lanterns {key}}}, year={{2026}}{file}}}\n")
    });
    let entries: String = entries.collect();
    std::fs::write(&library, &entries).unwrap();
    let items: Vec<_> = keys.iter().map(|key| json!({"by": "key", "value": key})).collect();
    let cancel = Cancellation::default();
    for (to, token, after, last) in [
        ("zenodo", "invented-token", 200_000, ".pdf"),
        ("gist", "invented-gist-token", 20_000, "/gists"),
    ] {
        let engine = server.engine(folder.path(), true);
        dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
        let request = json!({"id": "upload", "send": {"pack": {"items": items, "pdfs": true}, "to": to}});
        let request = serde_json::from_value(request).unwrap();
        let read = |_: ibis_os::secrets::Account<'_>| Ok(Some(token.to_owned()));
        let review = engine.review_send_with(&request, &cancel, read).unwrap();
        *server.turns_off.lock().unwrap() = Some((folder.path().join("settings.json"), after, 0));
        let done = review.send_with(&engine, &cancel, read).unwrap();
        let (_, _, left) = server.turns_off.lock().unwrap().take().unwrap();
        assert!(left > after && left < after + 100_000, "{to}: {left}");
        // What was on its way never arrived whole.
        let requests = server.requests.lock().unwrap();
        assert!(requests.iter().all(|request| !request.line.contains(last)));
        assert_eq!(done.state, SendState::Partial);
        assert!(done.message.contains("Stopped"), "{}", done.message);
        if to == "zenodo" {
            let (there, not) = done.message.split_once("Not uploaded:").unwrap();
            assert!(
                there.contains("References.bib") && !there.contains(".pdf"),
                "{}",
                done.message
            );
            assert!(not.contains(".pdf"), "{}", done.message);
            assert!(!done.files.is_empty());
        } else {
            assert!(done.files.is_empty());
        }
    }
}

/// A request only shows the pack. The yes belongs to what a person was shown,
/// covers those files and that account, and is spent once.
#[test]
fn an_upload_from_a_command_needs_the_review_a_person_answered() {
    let server = Server::answering(answers);
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("fen MY PRIVATE NOTES.pdf");
    std::fs::write(&pdf, b"%PDF-1.7\ninvented\n").unwrap();
    let library = folder.path().join("refs.bib");
    std::fs::write(
        &library,
        "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, year={2026}, \
         url={https://files.example.org/draft.pdf?token=invented}, file={fen MY PRIVATE NOTES.pdf}}",
    )
    .unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let cancel = Cancellation::default();
    let params = |to: &str| json!({"id": "upload", "send": {"pack": {"items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true}, "to": to}});
    let review = |to: &str, token: Option<&str>| {
        let request = serde_json::from_value(params(to)).unwrap();
        engine
            .review_send_with(&request, &cancel, |_| Ok(token.map(str::to_owned)))
            .unwrap()
    };
    let with = |token: &'static str| move |_: ibis_os::secrets::Account<'_>| Ok(Some(token.to_owned()));
    let sent = || server.requests.lock().unwrap().len();

    let mut confirmed = params("zenodo");
    confirmed["yes"] = json!("0123456789abcdef");
    assert!(engine.dispatch(Method::Ability, &confirmed, &cancel).is_err());

    let none = review("gist", None);
    assert!(!none.preview.ready && !none.preview.message.is_empty());
    assert!(none.send_with(&engine, &cancel, with("invented-token")).is_err());

    let shown = review("zenodo", Some("invented-token")).preview;
    assert!(shown.ready);
    // The person sees which of their files goes, and the link that opens one.
    assert!(shown.message.contains("fen MY PRIVATE NOTES.pdf"), "{}", shown.message);
    assert!(!shown.message.contains(&*folder.path().to_string_lossy()));
    assert!(shown.message.contains("draft.pdf?token=invented"), "{}", shown.message);
    assert!(shown.message.contains("the draft’s description"), "{}", shown.message);
    let gist = review("gist", Some("invented-token")).preview;
    assert!(!gist.message.contains("PRIVATE NOTES") && gist.files.iter().all(|file| !file.path.ends_with(".pdf")));

    // Whatever way a link is written, the list that goes out opens it, so the look names it.
    let entry = std::fs::read_to_string(&library).unwrap();
    for link in ["HTTPS://files.example.org/a?key=vale", "files.example.org/a?key=vale"] {
        std::fs::write(
            &library,
            entry.replace("https://files.example.org/draft.pdf?token=invented", link),
        )
        .unwrap();
        dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
        for to in ["zenodo", "gist"] {
            let shown = review(to, Some("invented-token")).preview;
            assert!(
                shown.message.contains("https://files.example.org/a?key=vale"),
                "{}",
                shown.message
            );
        }
    }
    std::fs::write(&library, entry).unwrap();
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));

    // Another account or another file is another question.
    let other = review("zenodo", Some("invented-token"));
    assert!(other.send_with(&engine, &cancel, with("other-token")).is_err());
    let replaced = review("zenodo", Some("invented-token"));
    std::fs::write(&pdf, b"%PDF-1.7\nreplaced after the look\n").unwrap();
    assert!(replaced.send_with(&engine, &cancel, with("invented-token")).is_err());
    assert_eq!(sent(), 0);

    let asked = review("zenodo", Some("invented-token"));
    let list = asked
        .preview
        .files
        .iter()
        .find(|file| file.path.ends_with("Reading list.html"));
    let shown_size = list.unwrap().bytes;
    let done = asked.send_with(&engine, &cancel, with("invented-token")).unwrap();
    let requests = server.requests.lock().unwrap();
    let list = requests
        .iter()
        .find(|request| request.line.contains("Reading%20list.html"));
    assert_eq!(list.unwrap().body.len() as u64, shown_size);
    drop(requests);
    assert_eq!(done.state, SendState::Complete);
    assert_eq!(done.link, "https://zenodo.org/uploads/77");
    let partial = review("zenodo-sandbox", Some("partial-token"))
        .send_with(&engine, &cancel, with("partial-token"))
        .unwrap();
    assert_eq!(partial.state, SendState::Partial);
    assert_eq!(partial.link, "https://sandbox.zenodo.org/uploads/78");
    let unknown = review("gist", Some("lost-gist"))
        .send_with(&engine, &cancel, with("lost-gist"))
        .unwrap();
    assert_eq!(unknown.state, SendState::Unknown);
    // The files and sizes shown for a Gist are those it receives, no attachment among them.
    let gist = review("gist", Some("invented-gist-token"));
    let shown: std::collections::BTreeMap<_, _> =
        gist.preview.files.iter().map(|f| (f.path.clone(), f.bytes)).collect();
    gist.send_with(&engine, &cancel, with("invented-gist-token")).unwrap();
    let body: Value = serde_json::from_slice(&server.requests.lock().unwrap().last().unwrap().body).unwrap();
    let received: std::collections::BTreeMap<_, _> = body["files"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, file)| (name.clone(), file["content"].as_str().unwrap().len() as u64))
        .collect();
    assert_eq!(shown, received);
}

/// Whatever happens to an upload, nothing Ibis says holds the token, and a
/// file changed after the yes stays here.
#[test]
fn no_answer_about_an_upload_holds_its_token() {
    let server = Server::answering(answers);
    let folder = tempfile::tempdir().unwrap();
    let pdf = folder.path().join("fen.pdf");
    let shown = b"%PDF-1.7\ninvented one\n";
    std::fs::write(&pdf, shown).unwrap();
    let library = folder.path().join("refs.bib");
    let entry = "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, file={fen.pdf}}";
    std::fs::write(&library, entry).unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    let cancel = Cancellation::default();
    let attempt = |engine: &Engine, to: &str, token: &str, change: bool| {
        let params = json!({"id": "upload", "send": {"pack": {"items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true}, "to": to}});
        let request = serde_json::from_value(params).unwrap();
        let review = engine
            .review_send_with(&request, &cancel, |_| Ok(Some(token.to_owned())))
            .unwrap();
        let mut said = format!("{:?} {}", review.preview, json!(review.preview));
        if change {
            // The same file, length and time: only what it holds gives it away.
            let modified = std::fs::metadata(&pdf).unwrap().modified().unwrap();
            std::fs::write(&pdf, b"%PDF-1.7\ninvented two\n").unwrap();
            let file = std::fs::File::options().write(true).open(&pdf).unwrap();
            file.set_modified(modified).unwrap();
        }
        match review.send_with(engine, &cancel, |_| Ok(Some(token.to_owned()))) {
            Ok(sent) => said.push_str(&format!("{sent:?}")),
            Err(error) => said.push_str(&format!("{error:?} {}", json!(error))),
        }
        assert!(!said.contains(token), "{said}");
    };
    for (to, token) in [
        ("zenodo", "invented-token"),
        ("zenodo", "stale-token"),
        ("zenodo-sandbox", "partial-token"),
        ("gist", "lost-gist"),
        ("gist", "stale-token"),
        ("gist", "invented-gist-token"),
    ] {
        attempt(&engine, to, token, false);
        attempt(&engine.for_ai_app(), to, token, false);
    }
    let sent = server.requests.lock().unwrap().len();
    assert!(sent > 0);
    attempt(&engine, "zenodo", "invented-token", true);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), sent);
    assert!(
        !requests
            .iter()
            .any(|request| request.body.windows(12).any(|part| part == b"invented two"))
    );
}

/// What a person says yes to holds every word of theirs that goes out: the whole
/// reading list, which becomes a draft's description, and what a note adds.
#[test]
fn an_upload_shows_the_description_and_what_notes_add() {
    let (_server, engine, _folder) = noted_library();
    for to in ["zenodo", "gist"] {
        let shown = review(&engine, to, "invented-token").preview.message;
        assert!(shown.contains("keyword: Project Willow (Invented lanterns)"), "{shown}");
        assert!(shown.contains("Fen, R. (2026). Invented lanterns"), "{shown}");
    }
}

/// Only a file the service names, with its size, counts as sent.
#[test]
fn a_file_without_a_receipt_is_not_counted_as_sent() {
    let (_server, engine, _folder) = noted_library();
    for (to, token, link) in [
        ("zenodo", "quiet-token", "https://zenodo.org/uploads/79"),
        ("gist", "short-gist", "https://gist.github.com/invented/abc"),
    ] {
        let asked = review(&engine, to, token);
        let all = asked.preview.files.len();
        let done = send(&engine, asked, token);
        assert_eq!(done.state, SendState::Partial);
        assert_eq!(done.link, link);
        assert_eq!(done.files.len(), all - 1);
        assert!(!done.files.contains(&"References.bib".to_owned()));
        assert!(done.message.contains("References.bib"), "{}", done.message);
    }
}

/// A Gist that turns out public is said at once, with a way to delete it, and
/// a page that isn't GitHub's own is never handed on.
#[test]
fn a_public_gist_is_a_warning_of_its_own() {
    let (_server, engine, _folder) = noted_library();
    for (token, link) in [
        ("wrong-audience", "https://gist.github.com/invented/abc"),
        ("wrong-page", "https://gist.github.com/"),
    ] {
        let done = send(&engine, review(&engine, "gist", token), token);
        assert_ne!(done.state, SendState::Complete);
        assert_eq!(done.link, link);
        assert_eq!(done.message, Words(Language::English).get("upload-gist-public"));
    }
    let leaked = send(&engine, review(&engine, "gist", "leaked"), "leaked");
    assert_eq!(leaked.state, SendState::Unknown);
    assert_eq!(leaked.link, "https://gist.github.com/");
    assert!(leaked.files.is_empty());
}

fn noted_library() -> (Server, Engine, tempfile::TempDir) {
    let server = Server::answering(answers);
    let (engine, folder) = noted(&server);
    (server, engine, folder)
}

fn noted(server: &Server) -> (Engine, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("refs.bib");
    std::fs::write(
        &library,
        "@article{fen2026lanterns, author={Fen, Rui}, title={Invented lanterns}, year={2026}, \
         note={keyword: Project Willow}}",
    )
    .unwrap();
    let engine = server.engine(folder.path(), true);
    dispatch(&engine, Method::Libraries, json!({"action":"open-file","path":library}));
    (engine, folder)
}

fn review(engine: &Engine, to: &str, token: &str) -> crate::abilities::sending::SendReview {
    let request = serde_json::from_value(json!({
        "id": "upload",
        "send": {"pack": {"items": [{"by": "key", "value": "fen2026lanterns"}], "pdfs": true}, "to": to},
    }))
    .unwrap();
    engine
        .review_send_with(&request, &Cancellation::default(), |_| Ok(Some(token.to_owned())))
        .unwrap()
}

fn send(
    engine: &Engine,
    review: crate::abilities::sending::SendReview,
    token: &str,
) -> crate::abilities::sending::SendDone {
    review
        .send_with(engine, &Cancellation::default(), |_| Ok(Some(token.to_owned())))
        .unwrap()
}

/// The service can have what its lost answer was about, so Ibis says so and
/// sends nothing a second time.
#[test]
fn a_lost_answer_never_sends_anything_again() {
    for (to, token, state) in [
        ("zenodo", "lost-draft", SendState::Unknown),
        ("zenodo", "lost-file", SendState::Partial),
        ("gist", "lost-gist", SendState::Unknown),
    ] {
        let (server, engine, _folder) = noted_library();
        let done = send(&engine, review(&engine, to, token), token);
        assert_eq!(done.state, state, "{token}");
        assert!(!done.files.iter().any(|name| name == "References.bib"), "{token}");
        let mut arrived: Vec<_> = server.requests.lock().unwrap().iter().map(|r| r.line.clone()).collect();
        assert!(!arrived.is_empty());
        let all = arrived.len();
        arrived.sort();
        arrived.dedup();
        assert_eq!(arrived.len(), all, "{token}: {arrived:?}");
    }
}

/// Slow files, and someone who saves meanwhile.
#[test]
fn a_slow_upload_is_recorded_and_holds_up_no_other_change() {
    use crate::logbook::{Document, LATER, State};
    use std::sync::atomic::Ordering::Relaxed;
    static SETTINGS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    static SAVED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    fn upload() -> Vec<State> {
        let book = crate::logbook::Logbook::beside(SETTINGS.get().unwrap());
        let mut uploads = book.all();
        uploads.retain(|record| matches!(record.change.steps[0].document, Document::Upload { .. }));
        uploads.pop().unwrap().states.remove(0)
    }
    fn slow(path: &str, headers: &str, body: &[u8]) -> Option<Option<(&'static str, String)>> {
        if path.starts_with("/api/files/") {
            LATER.fetch_add(9 * 60, Relaxed);
            // The lock of every save, which also puts right what stopped.
            if crate::write::Proposals::beside(SETTINGS.get().unwrap()).lock().is_ok() && upload() == [State::Started] {
                SAVED.fetch_add(1, Relaxed);
            }
        }
        answers(path, headers, body)
    }
    let server = Server::answering(slow);
    let (engine, folder) = noted(&server);
    SETTINGS.set(folder.path().join("settings.json")).unwrap();
    let asked = review(&engine, "zenodo", "invented-token");
    let files = asked.preview.files.len();
    assert!(files > 1);
    let done = send(&engine, asked, "invented-token");
    assert_eq!((done.state, done.files.len()), (SendState::Complete, files));
    assert_eq!(SAVED.load(Relaxed), files);
    assert_eq!(upload(), [State::Done]);
    let left = std::fs::read_dir(folder.path().join("logbook")).unwrap();
    assert!(
        !left
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .any(|name| name.starts_with("uploading-"))
    );
}

/// One yes in the window is one upload. Pressed again, or after the file
/// changed, nothing more arrives.
#[test]
fn a_yes_in_the_window_uploads_once_and_only_what_was_shown() {
    use crate::home::tests::{Fixture, LIBRARY};
    use ibis_core::contract::home::*;
    use std::fs;
    crate::service::accounts::IN_TEST
        .set(("Zenodo", "invented-token"))
        .unwrap();
    for changes in [false, true] {
        let server = Server::answering(answers);
        let mut fixture = Fixture::new();
        fixture.http = Some(std::sync::Arc::new(server.http()));
        fs::write(&fixture.settings, r#"{"online_actions":true}"#).unwrap();
        fs::write(
            &fixture.library,
            LIBRARY.replace("doi={not-a-doi}", "file={:local.pdf:PDF}"),
        )
        .unwrap();
        let pdf = fixture.path("local.pdf");
        fs::write(&pdf, b"%PDF-1.7\ninvented").unwrap();
        let path = fixture.path("notes.md");
        fs::write(&path, "Read [@lantern2026].\n").unwrap();
        fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
        let choice = HomeShareChoice {
            pdfs: true,
            way: Some(HomeShareAs::Pack),
            ..Default::default()
        };
        let source = HomePackSource::CheckedDocument { path };
        let mut job = fixture.run(HomeWork::PrepareShare { source, choice });
        let share = loop {
            let Some(HomeResult::Share { share }) = job.result else {
                panic!("{}", job.status)
            };
            let Some(revision) = share.acknowledge else { break share };
            job = fixture.run(HomeWork::AcknowledgeShare { revision });
        };
        let sends = &share.handoff.as_ref().unwrap().sends;
        let yes = sends.iter().find_map(|offer| offer.confirmation.clone()).unwrap();
        let arrived = || server.requests.lock().unwrap().len();
        assert_eq!(arrived(), 0);
        if changes {
            fs::write(&pdf, b"%PDF-1.7\nsomething private").unwrap();
        }
        let first = fixture.run(HomeWork::Send {
            confirmation: yes.clone(),
        });
        assert_eq!(first.result.is_some(), !changes, "{}", first.status);
        let once = arrived();
        assert_eq!(once > 0, !changes);
        let again = fixture.run(HomeWork::Send { confirmation: yes });
        assert!(again.result.is_none());
        assert_eq!(again.status, Words(Language::default()).get("send-changed"));
        assert_eq!(arrived(), once);
    }
}
