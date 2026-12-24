//! What needs the person now, each line with one way on. Worked out each time
//! the overview is read, so a line goes when its problem does.

use super::{Target, Work};
use crate::service::LibraryInfo;
use crate::service::preflight::{ImportRejection, ImportRejectionReason};
use crate::settings::Settings;
use ibis_core::contract::home::{HomeFinding, HomeFindingKind, HomeLibraryOverview};
use ibis_sources::{SourceWarning, WarningCause, WarningCode};

/// Lines before the rest become a count. Each one mended lets the next in.
const LINES: usize = 20;

pub(super) type Line = (HomeFinding, Option<Target>);

impl Work {
    pub(super) fn attention(
        &self,
        overview: &HomeLibraryOverview,
        saved: &Settings,
        shared: Vec<(String, Vec<String>)>,
    ) -> Vec<Line> {
        let mut lines = Vec::new();
        let waiting = crate::write::waiting_additions(&self.settings, saved);
        if waiting > 0 {
            let text = self.words.counted("home-attention-additions", &[("count", waiting)]);
            lines.push(line(
                HomeFindingKind::Addition,
                text,
                None,
                Some(Target::ReviewAdditions),
            ));
        }
        for (key, titles) in shared {
            let text = self.words.with("home-attention-shared-key", &[("key", &key)]);
            // Side by side, one can get another key or join the other.
            let query = format!("key:\"{key}\"");
            let show = Some(Target::SearchLibrary { query });
            lines.push(line(HomeFindingKind::Key, text, Some(titles.join(" · ")), show));
        }
        if let Some(path) = overview.path.as_ref().filter(|_| overview.problem.is_none()) {
            let libraries = self.engine.libraries().map(|health| health.libraries);
            for info in libraries.unwrap_or_default() {
                lines.extend(self.left_out(&info, path));
            }
        }
        let more = lines.len().saturating_sub(LINES);
        if more > 0 {
            lines.truncate(LINES);
            let text = self.words.counted("home-attention-more", &[("count", more)]);
            lines.push(line(HomeFindingKind::Entry, text, None, None));
        }
        lines
    }

    /// The entries of a file that no search finds and no citation names, in
    /// the order they stand there.
    fn left_out(&self, info: &LibraryInfo, path: &str) -> Vec<Line> {
        let mut found: Vec<(Option<usize>, HomeFindingKind, String, Option<String>)> = Vec::new();
        for (key, places) in &info.duplicate_keys {
            let lines: Vec<usize> = places.iter().filter_map(|place| place.line).collect();
            let shown: Vec<String> = lines.iter().map(|line| self.line_number(*line)).collect();
            found.push((
                lines.first().copied(),
                HomeFindingKind::Key,
                self.words.with("home-attention-key", &[("key", key)]),
                (!shown.is_empty()).then(|| shown.join(" · ")),
            ));
        }
        // The warnings are capped, so what has a key comes from the full list.
        let unnamed = info.warnings.iter().filter(|warning| {
            warning.code == WarningCode::Syntax
                && warning.cause != Some(WarningCause::StringDefinition)
                && !info.damaged_keys.values().any(|named| named == *warning)
        });
        let named = info.damaged_keys.iter().map(|(key, warning)| (Some(key), warning));
        for (key, warning) in named.chain(unnamed.map(|warning| (None, warning))) {
            found.push((
                warning.line,
                HomeFindingKind::Entry,
                self.unread(key, warning),
                warning.line.map(|line| self.line_number(line)),
            ));
        }
        found.sort_by_key(|(at, ..)| at.unwrap_or(usize::MAX));
        found
            .into_iter()
            .map(|(_, kind, text, location)| {
                let open = Target::OpenFile { path: path.to_owned() };
                line(kind, text, location, Some(open))
            })
            .collect()
    }

    fn unread(&self, key: Option<&String>, warning: &SourceWarning) -> String {
        let entry = ImportRejection {
            entry: key.or(warning.entry.as_ref()).cloned(),
            line: None,
            reason: ImportRejectionReason::Invalid {
                cause: warning.cause.unwrap_or(WarningCause::Unreadable),
            },
            field: warning.field.clone(),
        };
        let (name, reason) = (entry.label(self.words.0), entry.explanation(self.words.0));
        self.words
            .with("home-attention-unread", &[("entry", &name), ("reason", &reason)])
    }

    fn line_number(&self, line: usize) -> String {
        self.words.with("import-preflight-line", &[("line", &line.to_string())])
    }
}

fn line(kind: HomeFindingKind, text: String, location: Option<String>, target: Option<Target>) -> Line {
    let finding = HomeFinding {
        kind,
        text,
        place: None,
        location,
        action: None,
    };
    (finding, target)
}
