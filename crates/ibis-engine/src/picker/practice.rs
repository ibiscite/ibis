use crate::{Cancellation, Engine};
use ibis_core::contract::picker::*;
use ibis_core::contract::*;
use std::sync::Arc;

use crate::demo::SAMPLES;

/// The bundled famous papers, apart from every library.
pub(super) fn samples() -> Result<Engine, EngineError> {
    let records: Vec<serde_json::Value> = serde_json::from_str(SAMPLES).map_err(|_| ErrorCode::Internal)?;
    let loaded = ibis_sources::request_records(&LibraryId::digest(b"ibis-native-practice"), &records)
        .map_err(|_| ErrorCode::Internal)?;
    let snapshot = Snapshot::new(loaded.records.into_iter().map(LibraryObject::Record).collect())
        .map_err(|_| ErrorCode::Internal)?;
    Ok(Engine::from_snapshot(Arc::new(snapshot)))
}

/// The sheet as a whole, so a numbered style numbers it as a document would.
pub(super) fn paper(engine: &Engine, request: PickerPracticePaperRequest) -> Result<PickerPracticePaper, EngineError> {
    let output = crate::outputs::find(&request.output).ok_or(ErrorCode::BadInput)?;
    let cancel = Cancellation::default();
    if let OutputSpec::Csl { style } = &output.output {
        return engine.sample_document(style, request.citations, &cancel);
    }
    let citations = request.citations.into_iter().map(|items| {
        let request = CitationRequest {
            strict: true,
            items,
            form: CitationForm::Normal,
            keep_order: false,
            output: output.output.clone(),
            input_language: None,
            output_locale: None,
        };
        Ok(engine.prepare_citation(&request, &cancel)?.into_result().text)
    });
    Ok(PickerPracticePaper {
        citations: citations.collect::<Result<_, EngineError>>()?,
        references: Vec::new(),
    })
}

