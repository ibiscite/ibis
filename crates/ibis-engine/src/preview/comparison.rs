//! What several sources say about one question, as one Markdown list: each
//! passage picked in a PDF window with its own citation and page. The list is
//! kept in memory only, and every passage added copies all of it again.
use crate::catalogue;
use ibis_core::contract::OutputSpec;
use ibis_core::contract::preview::PreviewAction;
use std::sync::Mutex;

/// More than anyone compares, so that a forgotten list can't grow for ever.
const MOST: usize = 100;

/// The windows of one Ibis share it: two PDFs are two windows.
static PASSAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(super) fn takes(action: PreviewAction) -> bool {
    matches!(action, PreviewAction::StartComparison | PreviewAction::AddToComparison)
}

/// A note names its sources by key, whatever a person usually cites with: from
/// the key and the page the Obsidian plugin opens the PDF there.
pub(super) fn output() -> OutputSpec {
    OutputSpec::Key {
        syntax: "pandoc".to_owned(),
        command: None,
    }
}

/// The list with this passage, and what to say about it.
pub(super) fn with(action: PreviewAction, quote: &str, citation: &str) -> (String, String) {
    let line = format!("- {} {citation}", markdown(quote));
    let mut passages = PASSAGES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if action == PreviewAction::StartComparison {
        passages.clear();
    }
    if !passages.contains(&line) {
        if passages.len() == MOST {
            passages.remove(0);
        }
        passages.push(line);
    }
    let said = catalogue::counted("preview-comparison-copied", &[], &[("count", passages.len())]);
    (passages.join("\n") + "\n", said.unwrap_or_default())
}

/// The words on one line, with the signs that mean something in Markdown kept as they are.
fn markdown(quote: &str) -> String {
    let mut out = String::with_capacity(quote.len());
    for word in quote.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        for sign in word.chars() {
            if r"\`*_[]<>$@|~^=#".contains(sign) {
                out.push('\\');
            }
            out.push(sign);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passages_of_two_sources_stand_in_one_list_until_a_new_one_starts() {
        let _language = catalogue::speak(ibis_core::contract::Language::English);
        let (one, _) = with(PreviewAction::AddToComparison, "“East\n wind”", "[@vale2024, p. 12]");
        assert_eq!(one, "- “East wind” [@vale2024, p. 12]\n");
        let (two, said) = with(PreviewAction::AddToComparison, "“West [sic] wind”", "[@fen2023, p. 4]");
        assert_eq!(
            two,
            "- “East wind” [@vale2024, p. 12]\n- “West \\[sic\\] wind” [@fen2023, p. 4]\n"
        );
        assert!(said.contains("2 passages"), "{said}");
        let (again, _) = with(PreviewAction::AddToComparison, "“East wind”", "[@vale2024, p. 12]");
        assert_eq!(again, two);
        let (new, _) = with(PreviewAction::StartComparison, "“Calm”", "[@moss2020, p. 1]");
        assert_eq!(new, "- “Calm” [@moss2020, p. 1]\n");
    }
}
