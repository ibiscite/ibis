//! PDF extractor oracle: the parsing entry point of `ibis __extract-pdf`.
//!
//! Any bytes give a refusal or an answer within the parent's page and text
//! bounds, with one slot per page for any text or labels returned. When both
//! modes succeed, they agree on the page count and labels. A panic or a stall
//! here would be contained by the child process in Ibis, but it is still a finding.

use ibis_sources::pdf::{Refusal, checked, read::extract};
use std::time::{Duration, Instant};

pub const MAX_INPUT_BYTES: usize = 1024 * 1024;
const INPUT_TIMEOUT: Duration = Duration::from_secs(5);

pub fn check_damaged_pdf(data: &[u8]) {
    if data.len() > MAX_INPUT_BYTES {
        return;
    }
    let started = Instant::now();
    let full = extract(data, false);
    let labels = extract(data, true);
    match (&full, &labels) {
        (Ok(full), Ok(labels)) => {
            assert_eq!(full.pages, labels.pages, "page counts differ with and without text");
            assert!(full.labels == labels.labels, "labels differ with and without text");
        }
        (Err(full), Err(labels)) => assert_eq!(full, labels, "refusals differ with and without text"),
        // Counting pages can succeed without searchable text or when text exceeds its bound.
        (Err(Refusal::NoText | Refusal::TooLarge), Ok(_)) => (),
        (Err(refusal), Ok(_)) => panic!("only the full read refused the PDF: {refusal:?}"),
        (Ok(_), Err(refusal)) => panic!("only the labels read refused the PDF: {refusal:?}"),
    }
    for (answer, labels_only) in [(full, false), (labels, true)] {
        if let Ok(answer) = answer {
            checked(answer, labels_only)
                .unwrap_or_else(|refusal| panic!("the parent refuses the child's answer: {refusal:?}"));
        }
    }
    assert!(started.elapsed() < INPUT_TIMEOUT, "input exceeded five seconds");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The committed seeds run in the crate's `seed_corpus`; these are made here.
    #[test]
    fn invented_pdfs_and_their_cuts() {
        let invented = ibis_sources::pdf::read::invented_pdf(
            &["Invented first page.", "Invented second page."],
            Some(&[(0, Some("r"), "", 1), (1, Some("D"), "B-", 1)]),
        );
        check_damaged_pdf(&invented);
        for cut in [0, 5, 64, invented.len() / 2] {
            check_damaged_pdf(&invented[..cut]);
        }
        check_damaged_pdf(b"%PDF-");
    }
}
