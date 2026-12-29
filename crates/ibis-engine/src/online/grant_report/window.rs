//! The same comparison from a checked document in the Ibis window.
use super::document::report;
use super::{Target, Work};
use crate::online::grant_report::{accepts, compare};
use ibis_core::contract::home::*;
use ibis_core::contract::settings::OnlineService;
use std::path::Path;

const GRANT: &str = "grant";

impl Work {
    /// The offer beside a checked document, while Crossref may be asked.
    pub(super) fn offers_grant(&self, path: &str) -> Option<Target> {
        self.engine
            .check_online_service(OnlineService::Crossref, &self.cancel)
            .ok()
            .map(|()| Target::GrantReport {
                path: path.to_owned(),
                shown: false,
            })
    }

    /// Ask for the number, and say what goes where before anything is sent.
    /// `answered` is one that can't be used, to correct.
    pub(super) fn ask_grant(&self, path: String, answered: Option<String>) -> Result<HomeResult, String> {
        let HomeResult::Report { mut report } = report(self.words.get("home-grant-ask"), Vec::new(), None) else {
            unreachable!()
        };
        report.form = Some(Box::new(HomeForm {
            fields: vec![RecordField {
                id: GRANT.to_owned(),
                label: self.words.get("home-grant-number"),
                problem: answered.is_some().then(|| self.words.get("home-grant-bad-number")),
                value: answered.unwrap_or_default(),
                control: RecordControl::Line,
                visible: true,
            }],
            submit: self.words.get("home-grant-compare"),
            help: self.words.get("home-grant-compare-help"),
            offer: self.offer(Target::GrantReport {
                path: path.clone(),
                shown: true,
            }),
        }));
        report.actions.push(self.action(Target::BackToCheck { path }));
        Ok(HomeResult::Report { report })
    }

    pub(super) fn compare_grant(&self, path: String, values: &[RecordValue]) -> Result<HomeResult, String> {
        let _language = crate::catalogue::speak(self.words.0);
        let grant = (values.iter().find(|value| value.id == GRANT)).map_or("", |value| value.value.trim());
        if !accepts(grant) {
            return self.ask_grant(path, Some(grant.to_owned()));
        }
        self.phase("home-grant-comparing")?;
        let found =
            compare(&self.engine, Path::new(&path), grant, &self.cancel).map_err(|error| self.words.error(error))?;
        let findings = found
            .missing
            .iter()
            .map(|paper| HomeFinding {
                kind: HomeFindingKind::NewWork,
                text: paper.line(),
                place: None,
                location: None,
                action: paper.link().map(|url| self.action(Target::OpenLink { url })),
            })
            .collect();
        let message: Vec<_> = std::iter::once(found.summary()).chain(found.notes()).collect();
        let HomeResult::Report { mut report } = report(message.join(" "), findings, None) else {
            unreachable!()
        };
        report.actions.push(self.action(Target::GrantReport {
            path: path.clone(),
            shown: false,
        }));
        report.actions.push(self.action(Target::BackToCheck { path }));
        Ok(HomeResult::Report { report })
    }
}
