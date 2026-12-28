//! A saved evidence row, reopened after the assistant that found it has gone.
//! The row is only a claim: opening it reads the library and the PDF again.
use ibis_core::contract::{EngineError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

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

    /// The row as the desktop apps carry it, in place of a citation key.
    pub fn target(&self) -> Result<String, EngineError> {
        serde_json::to_string(self).map_err(|_| ErrorCode::Internal.into())
    }

    /// The row a preview target holds. No citation key or DOI starts with a brace.
    pub(crate) fn from_target(target: &str) -> Option<Result<Self, EngineError>> {
        target.starts_with('{').then(|| {
            serde_json::from_str(target)
                .map_err(|_| ErrorCode::BadInput.into())
                .and_then(Self::checked)
        })
    }

    fn checked(entry: Value) -> Result<Self, EngineError> {
        let row: Self = serde_json::from_value(entry).map_err(|_| ErrorCode::BadInput)?;
        // The same bounds as the `quote` that verified the words.
        let quoted = !row.quote.trim().is_empty() && row.quote.chars().count() <= 1024;
        if !quoted || row.pdf_page == 0 || !row.attachment.starts_with("att:") {
            return Err(ErrorCode::BadInput.into());
        }
        Ok(row)
    }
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
        // Only what finds the passage travels to the app.
        let target = second.target().unwrap();
        assert!(!target.contains("417") && !target.contains("Invented tides"));
        assert_eq!(EvidenceRow::from_target(&target).unwrap().unwrap(), second);
        assert!(EvidenceRow::from_target("vale2024").is_none());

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
            let target = saved.to_string();
            assert!(EvidenceRow::from_target(&target).unwrap().is_err(), "{field}");
        }
    }
}
