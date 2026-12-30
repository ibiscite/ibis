//! Image data stays with the shell. Only a requested screen search
//! returns text to the engine. A page photo is edited and copied locally.
use super::{Out, Session};
use crate::picker::details::QUERY_LIMIT;
use ibis_core::contract::picker::PickerFix;
use ibis_core::contract::picking::{PickerCapture, PickerOutcome, PickerPermission, PickerTask};
use ibis_core::destination::System;
use ibis_core::identifier::public_doi;
use unicode_normalization::char::is_combining_mark;

#[derive(Clone, Copy)]
pub(super) enum Prompt {
    Reading,
    Blocked(u64),
    Restart(u64),
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::picker) enum Fix {
    Allow(u64),
    Screenshot(u64),
    Restart(u64),
}

impl Prompt {
    pub(super) fn message(self) -> (&'static str, Vec<Fix>) {
        match self {
            Self::Reading => ("picker-native-reading-screen-text", vec![]),
            Self::Blocked(id) if crate::SYSTEM == System::Macos => (
                "picker-native-screen-recording-required",
                vec![Fix::Allow(id), Fix::Screenshot(id)],
            ),
            Self::Blocked(id) if crate::SYSTEM == System::Linux => {
                ("picker-native-screen-capture-unavailable", vec![Fix::Screenshot(id)])
            }
            Self::Blocked(id) => ("picker-native-snip-unavailable", vec![Fix::Screenshot(id)]),
            Self::Restart(id) => ("picker-native-screen-recording-restart", vec![Fix::Restart(id)]),
        }
    }
}

impl Fix {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Allow(_) => PickerFix::AllowScreenRecording.label_id(),
            Self::Screenshot(_) => PickerFix::UseCopiedScreenshot.label_id(),
            Self::Restart(_) => "picker-native-restart-ibis",
        }
    }
}

impl Session {
    pub(super) fn read_image(&mut self, source: PickerCapture, out: &mut Vec<Out>) {
        self.image = Some(Prompt::Reading);
        out.push(Out::Task(PickerTask::Capture { source }));
    }

    pub(super) fn screen_fix(&mut self, fix: Fix, out: &mut Vec<Out>) {
        match fix {
            Fix::Allow(_) => {
                self.image = Some(Prompt::Restart(crate::picker::next_offer()));
                out.push(Out::Task(PickerTask::Permission {
                    permission: PickerPermission::ScreenRecording,
                }));
            }
            Fix::Screenshot(_) => self.read_image(PickerCapture::Screenshot, out),
            Fix::Restart(_) if self.person.field.is_empty() && self.person.draft.is_empty() && !self.unsaved => {
                out.push(Out::Task(PickerTask::Restart {}));
            }
            Fix::Restart(_) => {
                self.notice = Some(crate::catalogue::say(
                    self.language,
                    "picker-native-screen-recording-restart",
                    &[],
                ))
            }
        }
    }

    pub(in crate::picker) fn captured_image(&mut self, source: PickerCapture, outcome: PickerOutcome) -> Vec<Out> {
        let mut out = Vec::new();
        if !matches!(self.image, Some(Prompt::Reading)) {
            return out;
        }
        self.image = None;
        let say = |key| crate::catalogue::say(self.language, key, &[]);
        let message = match outcome {
            PickerOutcome::Done {} => return out,
            PickerOutcome::NoReader {} => match (crate::SYSTEM, source) {
                (System::Windows, PickerCapture::Photo) => "picker-native-photo-language",
                (System::Windows, _) => "picker-native-ocr-language",
                (System::Linux, PickerCapture::Photo) => "picker-native-photo-reader",
                (System::Linux, _) => "picker-native-screen-reader-missing",
                _ => "picker-native-request-failed",
            },
            _ if source == PickerCapture::Photo => "picker-native-photo-unreadable",
            PickerOutcome::Text { text } if text.len() <= crate::MAX_VERIFY_BYTES => {
                if let Some(text) = query(&text) {
                    self.fact = None;
                    if self.person.field.is_empty() {
                        let replaces = self.person.field.number();
                        self.person.field.retype(&text, replaces, self.language);
                        self.selection = None;
                        out.push(Out::SetField { text, replaces });
                    } else {
                        // Offer the search beside the person's words until explicitly chosen.
                        self.selection = Some(text);
                    }
                    if source == PickerCapture::Screenshot {
                        self.notice = Some(say("picker-native-copied-screenshot"));
                    }
                    self.ask(&mut out);
                    return out;
                }
                "picker-native-snip-no-text"
            }
            PickerOutcome::Failed {} if source == PickerCapture::Screen => {
                self.image = Some(Prompt::Blocked(crate::picker::next_offer()));
                return out;
            }
            _ if crate::SYSTEM == System::Linux => "picker-native-screen-capture-unavailable",
            _ => "picker-native-request-failed",
        };
        self.notice = Some(say(message));
        out
    }
}

fn query(text: &str) -> Option<String> {
    // Keep resolver and `doi:` prefixes intact so the same parser as search
    // decides what belongs to the identifier, including balanced parentheses.
    if let Some(doi) = text
        .lines()
        .flat_map(|line| line.split_whitespace())
        .find_map(|word| public_doi(word.trim_start_matches(['(', '[', '<', '{', '"', '“', '\'', '‘'])))
    {
        return Some(doi);
    }

    // Lines that continue one another (a hyphen at the end, or a lowercase
    // start) form one run; the area's likeliest title is the best run.
    let mut runs: Vec<String> = Vec::new();
    for line in text.lines() {
        let cleaned: String = line
            .chars()
            .filter(|&c| {
                c.is_alphanumeric()
                    || is_combining_mark(c)
                    || c.is_whitespace()
                    || "-‐‑–—.,:;!?…'‘’\"“”()[]/&".contains(c)
            })
            .collect();
        let line = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() || !line.contains(char::is_alphanumeric) {
            continue;
        }
        let continues = line.starts_with(char::is_lowercase);
        match runs.last_mut() {
            Some(run) if continues || run.ends_with(['-', '‐', '‑']) => {
                if let Some(stem) = run.strip_suffix(['-', '‐', '‑'])
                    && stem.trim_end_matches(is_combining_mark).ends_with(char::is_alphabetic)
                    && continues
                {
                    let stem = stem.len();
                    run.truncate(stem);
                } else {
                    run.push(' ');
                }
                run.push_str(&line);
            }
            _ => runs.push(line),
        }
    }
    let best = runs
        .iter()
        .enumerate()
        .max_by_key(|(at, run)| (title_score(run), std::cmp::Reverse(*at)))?
        .1;
    // A colon on screen is prose, never search syntax ("Notes: compare").
    let title = best.replace([':', ';'], " ");
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = if title.len() <= QUERY_LIMIT {
        title.len()
    } else {
        title
            .match_indices(' ')
            .take_while(|(at, _)| *at <= QUERY_LIMIT)
            .last()?
            .0
    };
    let title = &title[..end];
    title.contains(char::is_alphanumeric).then(|| title.to_owned())
}

/// How much a run of text looks like a title: a few to twenty words, most
/// of them capitalised, not a "Label:" line and not a sentence ending in a
/// full stop. Higher is likelier.
fn title_score(run: &str) -> i32 {
    let words: Vec<&str> = run.split_whitespace().collect();
    let count = i32::try_from(words.len().min(20)).unwrap_or(20);
    let capitals = words
        .iter()
        .filter(|word| word.chars().find(|c| c.is_alphabetic()).is_some_and(char::is_uppercase))
        .count();
    let capitalised = i32::try_from(capitals * 10 / words.len().max(1)).unwrap_or(0);
    let label = words
        .first()
        .is_some_and(|first| first.len() > 1 && first.ends_with(':'));
    let sentence = run.ends_with(['.', '…']) && !run.ends_with("et al.");
    let mut score = count.min(12) * 2 + capitalised;
    if count < 2 {
        score -= 10;
    }
    if label {
        score -= 15;
    }
    if sentence {
        score -= 6;
    }
    score
}
