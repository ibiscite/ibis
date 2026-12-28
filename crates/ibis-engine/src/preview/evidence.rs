//! A saved evidence row, reopened after the assistant that found it has gone.
//! The row is only a claim: opening it reads the library and the PDF again.
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_os::{atomic_file::create_private, paths};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What finds a row's passage again. An entry's value, unit, conditions and
/// printed page are for the person and never choose the place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceRow {
    pub(crate) attachment: String,
    /// The file's own page, from 1. Never the printed one.
    pub(crate) pdf_page: u32,
    pub(crate) quote: String,
}

impl EvidenceRow {
    /// One entry of a saved evidence table: the only one, or the one whose
    /// `row` is this number. Two entries with that number choose neither.
    pub fn choose(saved: &Value, row: Option<u32>) -> Result<Self, EngineError> {
        let entries = saved.as_array().map_or(std::slice::from_ref(saved), Vec::as_slice);
        let mut chosen = entries
            .iter()
            .filter(|entry| row.is_none_or(|row| entry["row"].as_u64() == Some(row.into())));
        match (chosen.next(), chosen.next()) {
            (Some(entry), None) => Self::checked(entry.clone()),
            _ => Err(ErrorCode::NotFound.into()),
        }
    }

    fn checked(entry: Value) -> Result<Self, EngineError> {
        let row: Self = serde_json::from_value(entry).map_err(|_| ErrorCode::BadInput)?;
        // The same bounds as the `quote` that verified the words.
        let quoted = !row.quote.trim().is_empty() && row.quote.chars().count() <= 1024;
        if !quoted || row.pdf_page == 0 || !row.attachment.starts_with("att:") || row.attachment.len() > 256 {
            return Err(ErrorCode::BadInput.into());
        }
        Ok(row)
    }
}

/// Tells a ticket from the name of a live quotation offer.
const TICKET: &str = "evidence-";
/// How long a ticket opens anything, and how long one left behind is kept.
const LIFE: Duration = Duration::from_secs(60);
const MAX_BYTES: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
struct Request {
    row: EvidenceRow,
    library_file: Option<String>,
}

/// One row on its way from the command to the desktop app. The app is given only
/// the random name, so the words never reach a command line or a list of recent
/// PDFs. Dropping an unclaimed ticket removes it.
pub struct EvidenceTicket {
    offer: String,
    path: PathBuf,
}

impl EvidenceTicket {
    /// Leaves the row in a private file beside `settings`, which the app shares.
    pub fn issue(settings: &Path, row: EvidenceRow, library_file: Option<String>) -> Result<Self, EngineError> {
        sweep(settings);
        let offer = format!("{TICKET}{}", crate::library::identity::random_id()?);
        let path = place(settings, &offer).ok_or(ErrorCode::Internal)?;
        let bytes = serde_json::to_vec(&Request { row, library_file }).map_err(|_| ErrorCode::Internal)?;
        // Made first, so a write that fails halfway is removed too.
        let ticket = Self { offer, path };
        paths::private_folder(&folder(settings))
            .and_then(|()| create_private(&ticket.path)?.write_all(&bytes))
            .map_err(|_| ErrorCode::Internal)?;
        Ok(ticket)
    }

    /// What the app opens, as it opens a quotation offer: never kept or retried.
    pub fn offer(&self) -> &str {
        &self.offer
    }

    /// Waits until the app has claimed the ticket, and says whether it did.
    pub fn claimed_within(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while self.path.exists() {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        true
    }
}

impl Drop for EvidenceTicket {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub(crate) fn is_ticket(offer: &str) -> bool {
    offer.starts_with(TICKET)
}

/// The row behind a ticket and its library file, once. Used, expired and unknown
/// tickets are all the same refusal.
pub(crate) fn claim(settings: &Path, offer: &str) -> Result<(EvidenceRow, Option<String>), EngineError> {
    let path = place(settings, offer).ok_or(ErrorCode::NotFound)?;
    let taken = path.with_extension("taken");
    // Of two that try, only one can move the file.
    std::fs::rename(&path, &taken).map_err(|_| ErrorCode::NotFound)?;
    let request = read(&taken);
    let _ = std::fs::remove_file(&taken);
    let request = request.map_err(|_| ErrorCode::NotFound)?;
    Ok((request.row, request.library_file))
}

fn read(path: &Path) -> io::Result<Request> {
    let file = paths::open_private_file(path)?;
    if expired(&file.metadata()?) {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(io::Error::from)
}

/// Removes what a stopped command or app left behind, and nothing else.
pub(crate) fn sweep(settings: &Path) {
    for entry in std::fs::read_dir(folder(settings)).into_iter().flatten().flatten() {
        let path = entry.path();
        let ours = path
            .file_stem()
            .and_then(|name| place(settings, name.to_str()?))
            .is_some_and(|ticket| path == ticket || path == ticket.with_extension("taken"));
        if ours && entry.metadata().is_ok_and(|file| expired(&file)) {
            let _ = std::fs::remove_file(path);
        }
    }
}

// A clock set back must not keep a ticket alive either.
fn expired(file: &std::fs::Metadata) -> bool {
    file.modified()
        .is_ok_and(|at| at.elapsed().unwrap_or_else(|ahead| ahead.duration()) > LIFE)
}

fn folder(settings: &Path) -> PathBuf {
    settings.with_file_name("evidence-tickets")
}

/// A ticket names a file, so only what Ibis makes counts: 32 hexadecimal digits.
fn place(settings: &Path, offer: &str) -> Option<PathBuf> {
    let token = offer.strip_prefix(TICKET)?;
    let made = token.len() == 32 && token.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    made.then(|| folder(settings).join(format!("{offer}.json")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn entry(row: u32, page: u32, unit: &str) -> Value {
        json!({
            "row": row, "source": "Invented tides", "value": "30", "unit": unit, "conditions": "at dawn",
            "attachment": "att:invented.0.0", "pdf_page": page, "cite_page": "417",
            "quote": format!("The tank held 30 {unit} at dawn."),
        })
    }

    #[test]
    fn a_row_is_chosen_by_its_number_and_never_by_its_value_or_printed_page() {
        let table = json!([entry(1, 2, "litres"), entry(2, 3, "percent")]);
        let second = EvidenceRow::choose(&table, Some(2)).unwrap();
        assert_eq!(
            (second.pdf_page, second.quote.as_str()),
            (3, "The tank held 30 percent at dawn.")
        );

        let code = |saved: &Value, row| EvidenceRow::choose(saved, row).unwrap_err().code;
        assert_eq!(code(&table, None), ErrorCode::NotFound);
        assert_eq!(code(&table, Some(30)), ErrorCode::NotFound);
        let twice = json!([entry(1, 2, "litres"), entry(1, 3, "percent")]);
        assert_eq!(code(&twice, Some(1)), ErrorCode::NotFound);
        assert_eq!(EvidenceRow::choose(&table[0], None).unwrap().pdf_page, 2);
    }

    #[test]
    fn a_row_without_an_exact_place_is_refused() {
        for (field, value) in [
            ("pdf_page", json!(0)),
            ("pdf_page", json!("2")),
            ("pdf_page", Value::Null),
            ("quote", json!(" ")),
            ("quote", json!("a".repeat(1025))),
            ("attachment", json!("vale2024")),
        ] {
            let mut saved = entry(1, 2, "litres");
            saved[field] = value;
            assert_eq!(
                EvidenceRow::choose(&saved, None).unwrap_err().code,
                ErrorCode::BadInput,
                "{field}"
            );
        }
    }

    fn row() -> EvidenceRow {
        EvidenceRow::choose(&entry(1, 2, "litres"), None).unwrap()
    }

    fn left(settings: &Path) -> usize {
        std::fs::read_dir(folder(settings)).map_or(0, |files| files.flatten().count())
    }

    #[test]
    fn an_evidence_ticket_is_private_opens_once_and_leaves_nothing() {
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("settings.json");
        let ticket = EvidenceTicket::issue(&settings, row(), Some("tides.bib".into())).unwrap();
        assert!(is_ticket(ticket.offer()) && !ticket.offer().contains("tank"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&folder(&settings)), mode(&ticket.path)), (0o700, 0o600));
        }
        assert!(!ticket.claimed_within(Duration::ZERO));
        assert_eq!(
            claim(&settings, ticket.offer()).unwrap(),
            (row(), Some("tides.bib".into()))
        );
        assert!(ticket.claimed_within(Duration::ZERO));
        assert_eq!(left(&settings), 0);
        assert_eq!(claim(&settings, ticket.offer()).unwrap_err().code, ErrorCode::NotFound);

        // The app never came for it.
        let unclaimed = EvidenceTicket::issue(&settings, row(), None).unwrap();
        let offer = unclaimed.offer().to_owned();
        drop(unclaimed);
        assert_eq!(left(&settings), 0);
        assert!(claim(&settings, &offer).is_err());
    }

    #[test]
    fn an_evidence_ticket_left_behind_expires_and_never_names_another_file() {
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("settings.json");
        let old = std::time::SystemTime::now() - LIFE * 2;
        // A command that was killed runs no cleanup of its own.
        let leave = |extension: &str| {
            let ticket = std::mem::ManuallyDrop::new(EvidenceTicket::issue(&settings, row(), None).unwrap());
            let file = std::fs::File::options().write(true).open(&ticket.path).unwrap();
            file.set_modified(old).unwrap();
            drop(file);
            std::fs::rename(&ticket.path, ticket.path.with_extension(extension)).unwrap();
            ticket.offer().to_owned()
        };
        let expired = leave("json");
        assert!(claim(&settings, &expired).is_err());
        assert_eq!(left(&settings), 0);

        for extension in ["json", "taken"] {
            leave(extension);
            sweep(&settings);
            assert_eq!(left(&settings), 0, "{extension}");
        }
        let current = EvidenceTicket::issue(&settings, row(), None).unwrap();
        let other = folder(&settings).join("notes.json");
        std::fs::write(&other, "{}").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&other)
            .unwrap()
            .set_modified(old)
            .unwrap();
        sweep(&settings);
        assert!(other.exists() && current.path.exists());

        for name in ["evidence-../../notes", "evidence-", "evidence-/tmp/notes", "../notes"] {
            assert!(place(&settings, name).is_none(), "{name}");
            assert!(claim(&settings, name).is_err(), "{name}");
        }
    }
}
