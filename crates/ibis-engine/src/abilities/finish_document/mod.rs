use super::{Ability, Online, Reads, Run, Takes, window};
use crate::home::Work;
use crate::{
    FormatIssueKind, FormatRefusal, FormatRequest, FormatResult,
    home::document::{finding_kind, report},
    outputs::document_style as style,
    settings,
};
use ibis_core::contract::ErrorCode;
use ibis_core::contract::home::{HomeWork::*, *};
use std::path::Path;

pub(super) static ABILITY: Ability = Ability {
    id: "finish-document",
    mode: Some("format"),
    docs: "Finish a document",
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
        accepts: |input| matches!(input, FinishDocument { .. }),
        writes: true,
        run: |work, input, saved, source| match input {
            FinishDocument {
                path,
                destination,
                style,
                replace,
            } => work.save(destination, replace, source, Some(Path::new(&path)), |to, there| {
                work.finish(path.clone(), to, there, style, saved)
            }),
            _ => Err(work.words.get("home-report-changed")),
        },
    }),
};

impl Work {
    fn finish(
        &self,
        path: String,
        destination: String,
        there: Option<crate::service::SeenFile>,
        selected_style: Option<String>,
        saved: &settings::Settings,
    ) -> Result<HomeResult, String> {
        let document = self.standing(&path)?;
        self.phase("finish-document-running")?;
        let result = self
            .engine
            .format_document_to(
                &FormatRequest {
                    document: document.path.clone().into(),
                    output: if there.is_some() {
                        destination.clone().into()
                    } else {
                        self.destination(&destination)?
                    },
                    style: selected_style.unwrap_or_else(|| style(saved)),
                    output_locale: saved.portable.citation_locale.clone(),
                },
                &self.cancel,
                there,
            )
            .map_err(|error| self.words.error(error))?;
        match result {
            FormatResult::Written(written) => {
                let summary = written.summary(self.words.0);
                let findings = written
                    .left
                    .into_iter()
                    .map(|place| {
                        self.finding(
                            &document,
                            self.words.get("home-finish-left"),
                            Some(crate::service::document::place(&place)),
                            HomeFindingKind::Document,
                        )
                    })
                    .collect();
                Ok(report(summary, findings, Some(destination)))
            }
            FormatResult::Refused(FormatRefusal::Markers(issues)) => {
                let findings = issues
                    .into_iter()
                    .map(|issue| {
                        let (text, kind) = match issue.issue {
                            FormatIssueKind::Document(_) => {
                                (self.words.get("home-check-marker"), HomeFindingKind::Document)
                            }
                            FormatIssueKind::Key { key, problem } => {
                                (self.words.finding(problem, &key, None, None), finding_kind(problem))
                            }
                            FormatIssueKind::Citation { key, .. } | FormatIssueKind::LocatorNotPrinted { key } => (
                                self.words.with("home-check-review", &[("key", &key)]),
                                HomeFindingKind::Citation,
                            ),
                        };
                        self.finding(
                            &document,
                            text,
                            Some(crate::service::document::place(&issue.place)),
                            kind,
                        )
                    })
                    .collect();
                Ok(report(self.words.get("home-finish-markers"), findings, None))
            }
            FormatResult::Refused(refusal) => Err(match refusal {
                FormatRefusal::Document(reason) => self.words.document_refusal(reason),
                FormatRefusal::LiveCitations => self.words.get("home-finish-live"),
                FormatRefusal::NoMarkers => self.words.get("home-finish-no-markers"),
                FormatRefusal::NoteStyle | FormatRefusal::StyleCannotWrite => self.words.get("home-finish-style"),
                FormatRefusal::OutputExists | FormatRefusal::SameFile => {
                    self.words.error(ibis_core::contract::EngineError::because(
                        ErrorCode::BadInput,
                        ibis_core::contract::ErrorReason::DestinationExists,
                    ))
                }
                _ => self.words.get("home-finish-destination"),
            }),
        }
    }
}
