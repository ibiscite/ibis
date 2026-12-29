//! The same from a checked document in the Ibis window.
use super::document::report;
use super::{Target, Work};
use crate::write::carry::{CarryRequest, carry};
use ibis_core::contract::home::*;
use ibis_core::contract::{Fingerprint, TextKind};
use std::path::{Path, PathBuf};

const FROM: &str = "from";

impl Work {
    /// The offer beside a checked text that names its own list.
    pub(super) fn offers_carry(&self, path: &str) -> Option<Target> {
        TextKind::of(Path::new(path))?;
        let (files, _) = crate::service::bibliography_files(Path::new(path), &self.cancel).ok()?;
        (files.len() == 1).then(|| Target::Carry {
            path: path.to_owned(),
            from: None,
            confirm: None,
        })
    }

    pub(super) fn carry(
        &self,
        path: String,
        from: Option<PathBuf>,
        confirm: Option<Fingerprint>,
    ) -> Result<HomeResult, String> {
        let _language = crate::catalogue::speak(self.words.0);
        let Some(from) = from else {
            return self.ask_carry(path, None);
        };
        let ask = |confirm| {
            let request = CarryRequest {
                document: PathBuf::from(&path),
                from: from.clone(),
                confirm,
            };
            carry(&self.engine, request, &self.cancel).map_err(|error| self.words.error(error))
        };
        if confirm.is_some() {
            let document = self.standing(&path)?;
            ask(confirm)?;
            return self.written(document);
        }
        let shown = ask(None)?;
        let lines = shown.lines.iter().map(|line| {
            let args = [("line", line.line.to_string()), ("after", line.after.clone())];
            self.words.with(
                "home-carry-line",
                &args.each_ref().map(|(name, value)| (*name, value.as_str())),
            )
        });
        let papers = shown
            .added
            .iter()
            .map(|paper| format!("{}: {}", paper.key, paper.title));
        let findings = (shown.notes().into_iter().chain(papers).chain(lines))
            .map(|text| HomeFinding {
                kind: HomeFindingKind::Citation,
                text,
                place: None,
                location: None,
                action: None,
            })
            .collect();
        let HomeResult::Report { mut report } = report(shown.summary(), findings, None) else {
            unreachable!()
        };
        if shown.confirm.is_some() {
            report.actions.push(self.action(Target::Carry {
                path: path.clone(),
                from: Some(from),
                confirm: shown.confirm,
            }));
        }
        report.actions.push(self.action(Target::BackToCheck { path }));
        Ok(HomeResult::Report { report })
    }

    /// The texts checked lately that share copied lines with this one, and a
    /// field for any other. `answered` is a place that can't be used, to correct.
    fn ask_carry(&self, path: String, answered: Option<String>) -> Result<HomeResult, String> {
        let findings = (self.recent.iter())
            .filter(|from| **from != path && TextKind::of(Path::new(from)).is_some())
            .filter_map(|from| {
                let request = CarryRequest {
                    document: PathBuf::from(&path),
                    from: PathBuf::from(from),
                    confirm: None,
                };
                let found = carry(&self.engine, request, &self.cancel).ok()?;
                let name = Path::new(from).file_name()?.to_string_lossy().into_owned();
                let text =
                    crate::catalogue::counted("home-carry-found", &[("document", &name)], &[("count", found.copied)]);
                (found.copied > 0).then(|| HomeFinding {
                    kind: HomeFindingKind::Citation,
                    text: text.unwrap_or_default(),
                    place: None,
                    location: None,
                    action: Some(self.action(Target::Carry {
                        path: path.clone(),
                        from: Some(PathBuf::from(from)),
                        confirm: None,
                    })),
                })
            })
            .collect();
        let HomeResult::Report { mut report } = report(self.words.get("home-carry-ask"), findings, None) else {
            unreachable!()
        };
        report.form = Some(Box::new(HomeForm {
            fields: vec![RecordField {
                id: FROM.to_owned(),
                label: self.words.get("home-carry-file"),
                problem: answered.is_some().then(|| self.words.get("home-carry-no-file")),
                value: answered.unwrap_or_default(),
                control: RecordControl::Line,
                visible: true,
            }],
            submit: self.words.get("home-carry-show"),
            help: self.words.get("home-carry-show-help"),
            offer: self.offer(Target::Carry {
                path: path.clone(),
                from: None,
                confirm: None,
            }),
        }));
        report.actions.push(self.action(Target::BackToCheck { path }));
        Ok(HomeResult::Report { report })
    }

    pub(super) fn carry_from(&self, path: String, values: &[RecordValue]) -> Result<HomeResult, String> {
        let _language = crate::catalogue::speak(self.words.0);
        let typed = (values.iter().find(|value| value.id == FROM)).map_or("", |value| value.value.trim());
        // Copied from a file manager, a path often comes in quotation marks.
        let from = PathBuf::from(typed.trim_matches(['"', '\'']));
        if !from.is_absolute() || TextKind::of(&from).is_none() || !from.is_file() {
            return self.ask_carry(path, Some(typed.to_owned()));
        }
        self.carry(path, Some(from), None)
    }
}
