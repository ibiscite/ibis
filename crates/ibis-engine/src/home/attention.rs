//! What needs the person now, each line with one way on. Worked out each time
//! the overview is read, so a line goes when its problem does, or when the
//! person leaves it as it is.

use super::checked_library::CheckedLibrary;
use super::{Target, Work};
use crate::service::LibraryInfo;
use crate::service::preflight::{ImportRejection, ImportRejectionReason};
use crate::settings::Settings;
use ibis_core::contract::Fingerprint;
use ibis_core::contract::home::{HomeFinding, HomeFindingKind, HomeLibraryOverview, HomeResult};
use ibis_sources::{SourceWarning, WarningCause, WarningCode};
use std::path::Path;

/// Lines before the rest become a count. Each one mended lets the next in.
const LINES: usize = 50;

/// The lines the person left, beside the settings.
const LEFT: &str = "attention-left.json";

pub(super) struct Line {
    pub finding: HomeFinding,
    pub target: Option<Target>,
    /// Set by `leave_as_is` for a line that can stay unmended. It names the
    /// problem in no language, so the line stays left in any.
    problem: Option<Fingerprint>,
}

impl Line {
    pub(super) fn new(kind: HomeFindingKind, text: String) -> Self {
        Self {
            finding: HomeFinding {
                kind,
                text,
                place: None,
                location: None,
                action: None,
                leave: None,
            },
            target: None,
            problem: None,
        }
    }

    fn at(mut self, location: Option<String>) -> Self {
        self.finding.location = location;
        self
    }

    pub(super) fn offers(mut self, target: Target) -> Self {
        self.target = Some(target);
        self
    }

    /// The person may leave the problem `parts` tell from every other.
    pub(super) fn may_stay(mut self, parts: &[&str]) -> Self {
        self.problem = Some(Fingerprint::of_bytes(parts.join("\0").as_bytes()));
        self
    }

    pub(super) fn leave(&self) -> Option<Target> {
        let lines = vec![self.problem.clone()?];
        Some(Target::Leave { lines })
    }
}

impl Work {
    pub(super) fn attention(
        &self,
        overview: &HomeLibraryOverview,
        saved: &Settings,
        shared: Vec<(String, Vec<String>)>,
        checked: Option<&CheckedLibrary>,
    ) -> Vec<Line> {
        let mut lines = Vec::new();
        let waiting = crate::write::waiting_additions(&self.settings, saved);
        if waiting > 0 {
            let text = self.words.counted("home-attention-additions", &[("count", waiting)]);
            lines.push(Line::new(HomeFindingKind::Addition, text).offers(Target::ReviewAdditions));
        }
        for (key, titles) in shared {
            let text = self.words.with("home-attention-shared-key", &[("key", &key)]);
            // Side by side, one can get another key or join the other.
            let query = format!("key:\"{key}\"");
            lines.push(
                Line::new(HomeFindingKind::Key, text)
                    .at(Some(titles.join(" · ")))
                    .offers(Target::SearchLibrary { query })
                    .may_stay(&["shared-key", &key, &titles.join("\0")]),
            );
        }
        if let Some(path) = overview.path.as_ref().filter(|_| overview.problem.is_none()) {
            let libraries = self.engine.libraries().map(|health| health.libraries);
            for info in libraries.unwrap_or_default() {
                lines.extend(self.left_out(&info, path));
            }
        }
        if let Some(checked) = checked.filter(|_| overview.problem.is_none()) {
            lines.extend(self.checked_lines(checked, overview.bibliography.as_deref().map(Path::new)));
        }
        self.shown(lines)
    }

    /// The first lines the person has not left, and what becomes of the rest.
    fn shown(&self, lines: Vec<Line>) -> Vec<Line> {
        let (left, mut shown): (Vec<_>, Vec<_>) = lines.into_iter().partition(|line| self.is_left(line));
        let more = shown.len().saturating_sub(LINES);
        if more > 0 {
            shown.truncate(LINES);
            let text = self.words.counted("home-attention-more", &[("count", more)]);
            shown.push(Line::new(HomeFindingKind::Entry, text));
        }
        if !left.is_empty() {
            let text = self.words.counted("home-attention-left", &[("count", left.len())]);
            let lines = left.into_iter().filter_map(|line| line.problem).collect();
            shown.push(Line::new(HomeFindingKind::Left, text).offers(Target::ShowAgain { lines }));
        }
        shown
    }

    pub(super) fn is_left(&self, line: &Line) -> bool {
        line.problem
            .as_ref()
            .is_some_and(|problem| self.left().contains(problem))
    }

    fn left(&self) -> &[Fingerprint] {
        self.left.get_or_init(|| {
            std::fs::read(self.settings.with_file_name(LEFT))
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        })
    }

    /// Stop showing `lines`, or show them again.
    pub(super) fn leave(&self, lines: Vec<Fingerprint>, stay: bool) -> Result<HomeResult, String> {
        let mut left = self.left().to_vec();
        left.retain(|line| !lines.contains(line));
        if stay {
            left.extend(lines);
        }
        serde_json::to_vec_pretty(&left)
            .map_err(std::io::Error::from)
            .and_then(|bytes| ibis_os::atomic_file::AtomicFile::new(&self.settings.with_file_name(LEFT), &bytes))
            .and_then(ibis_os::atomic_file::AtomicFile::replace)
            .map_err(|_| self.words.get("home-attention-not-saved"))?;
        Ok(HomeResult::Attention {
            message: self.words.get(if stay {
                "home-attention-leave-done"
            } else {
                "home-attention-show-done"
            }),
        })
    }

    /// The entries of a file that no search finds and no citation names, in
    /// the order they stand there.
    fn left_out(&self, info: &LibraryInfo, path: &str) -> Vec<Line> {
        let mut found: Vec<(Option<usize>, Line)> = Vec::new();
        for (key, places) in &info.duplicate_keys {
            let lines: Vec<usize> = places.iter().filter_map(|place| place.line).collect();
            let shown: Vec<String> = lines.iter().map(|line| self.line_number(*line)).collect();
            let text = self.words.with("home-attention-key", &[("key", key)]);
            let line = Line::new(HomeFindingKind::Key, text)
                .at((!shown.is_empty()).then(|| shown.join(" · ")))
                .may_stay(&["repeated-key", path, key, &places.len().to_string()]);
            found.push((lines.first().copied(), line));
        }
        // The warnings are capped, so what has a key comes from the full list.
        let unnamed = info.warnings.iter().filter(|warning| {
            warning.code == WarningCode::Syntax
                && warning.cause != Some(WarningCause::StringDefinition)
                && !info.damaged_keys.values().any(|named| named == *warning)
        });
        let named = info.damaged_keys.iter().map(|(key, warning)| (Some(key), warning));
        for (key, warning) in named.chain(unnamed.map(|warning| (None, warning))) {
            let entry = unread(key, warning);
            let (name, reason) = (entry.label(self.words.0), entry.explanation(self.words.0));
            let text = self
                .words
                .with("home-attention-unread", &[("entry", &name), ("reason", &reason)]);
            // Without a name, only its line tells it from the others.
            let at = warning.line.map(|line| line.to_string()).unwrap_or_default();
            let which = entry.entry.as_deref().unwrap_or(&at);
            let why = format!("{:?} {:?}", warning.cause, warning.field);
            let line = Line::new(HomeFindingKind::Entry, text)
                .at(warning.line.map(|line| self.line_number(line)))
                .may_stay(&["unread", path, which, &why]);
            found.push((warning.line, line));
        }
        found.sort_by_key(|(at, _)| at.unwrap_or(usize::MAX));
        let open = |(_, line): (_, Line)| line.offers(Target::OpenFile { path: path.to_owned() });
        found.into_iter().map(open).collect()
    }

    fn line_number(&self, line: usize) -> String {
        self.words.with("import-preflight-line", &[("line", &line.to_string())])
    }
}

fn unread(key: Option<&String>, warning: &SourceWarning) -> ImportRejection {
    ImportRejection {
        entry: key.or(warning.entry.as_ref()).cloned(),
        line: None,
        reason: ImportRejectionReason::Invalid {
            cause: warning.cause.unwrap_or(WarningCause::Unreadable),
        },
        field: warning.field.clone(),
    }
}
