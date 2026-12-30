use super::{Ability, Online, Reads, Run, Takes, window};
use crate::home::Work;
use crate::{
    ExportRequest, ExportResult,
    home::document::{export_output, export_summary, export_text, report},
    settings,
};
use ibis_core::contract::home::{HomeWork::*, *};
use ibis_core::contract::{CitationForm, ItemOutcome, ItemRef, OutputSpec};
use std::path::Path;

pub(super) static ABILITY: Ability = Ability {
    id: "export-references",
    mode: Some("cite --format"),
    docs: "Export references",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Window(window::Task {
        accepts: |input| matches!(input, ExportReferences { .. } | ExportDocument { .. }),
        writes: true,
        run: |work, input, saved, source| match input {
            ExportDocument {
                path,
                format,
                destination,
                style,
                replace,
            } => work.save(destination, replace, source, Some(Path::new(&path)), |to, there| {
                work.export_document(path.clone(), format, to, there, style, saved)
            }),
            ExportReferences {
                items,
                format,
                destination,
                style,
                replace,
                ..
            } => work.save(destination, replace, source, None, |to, there| {
                work.export_references(items, format, to, there, style, saved)
            }),
            _ => Err(work.words.get("home-report-changed")),
        },
    }),
};

impl Work {
    fn export_references(
        &self,
        items: Vec<ItemRef>,
        format: HomeExportFormat,
        destination: String,
        there: Option<crate::service::SeenFile>,
        selected: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        self.phase("export-references-running")?;
        let count = items.len();
        let output = export_output(format, selected, saved);
        let form = if matches!(output, OutputSpec::Csl { .. }) {
            CitationForm::BibliographyOnly
        } else {
            CitationForm::Normal
        };
        let references = self.cite(items, output, form, saved.portable.citation_locale.clone())?;
        if references.copy_content(count).is_none() {
            return Err(self.refused(&references, "home-export-empty"));
        }
        self.write_references(&destination, there, export_text(format, &references).as_bytes())?;
        let summary = export_summary(self.words, self.words.get("home-exported"), &references);
        Ok(report(summary, Vec::new(), Some(destination)))
    }

    fn export_document(
        &self,
        path: String,
        format: HomeExportFormat,
        destination: String,
        there: Option<crate::service::SeenFile>,
        selected: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        let document = self.standing(&path)?;
        self.phase("export-references-running")?;
        let output = export_output(format, selected, saved);
        let list = matches!(output, OutputSpec::Csl { .. });
        let own = self.named_bibliography(Path::new(&document.path))?;
        let engine = own.as_ref().unwrap_or(&self.engine);
        let result = engine
            .export_document(
                &ExportRequest {
                    output_locale: saved.portable.citation_locale.clone(),
                    document: document.path.clone().into(),
                    output,
                    destination: (!list && there.is_none())
                        .then(|| self.destination(&destination))
                        .transpose()?,
                },
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))?;
        match result.value {
            ExportResult::Refused { reason, .. } => Err(self.words.document_refusal(reason)),
            ExportResult::Exported {
                read,
                records,
                mut written,
            } => {
                if (list || there.is_some())
                    && let Some(records) = &records
                    && records
                        .outcomes
                        .iter()
                        .any(|outcome| matches!(outcome, ItemOutcome::Rendered { .. }))
                {
                    self.write_references(&destination, there, export_text(format, records).as_bytes())?;
                    written = true;
                }
                let full = read.settled()
                    && records.as_ref().is_some_and(|records| {
                        records
                            .outcomes
                            .iter()
                            .all(|outcome| matches!(outcome, ItemOutcome::Rendered { .. }))
                    });
                let summary = self.words.get(if !written {
                    "home-export-empty"
                } else if full {
                    "home-exported"
                } else {
                    "export-references-partial"
                });
                let summary = match records.filter(|_| written) {
                    Some(records) => export_summary(self.words, summary, &records),
                    None => summary,
                };
                Ok(report(
                    summary,
                    self.findings(
                        &document,
                        read.findings,
                        &Default::default(),
                        &Default::default(),
                        &Default::default(),
                    ),
                    written.then_some(destination),
                ))
            }
        }
    }
}
