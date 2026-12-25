//! The offline diagnostics report behind the Mac app's Copy Diagnostics and
//! `ibis doctor --report`. It is made only from the typed facts in
//! `ibis_core::contract::diagnostics`, which hold codes, counts, flags and
//! tokens, so it cannot carry library text or paths; that module renders it.
use crate::{Cancellation, LibraryInfo, health, settings};
use ibis_core::contract::diagnostics::*;
use ibis_core::contract::{CONTRACT_VERSION, LibraryKind, Problem};
use ibis_os::sync::MutexExt;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Mutex;

/// Refusals a report keeps.
pub const MAX_PROBLEMS: usize = 20;

/// The latest refusals one engine process answered, newest first: the method
/// and the problem's code, never its detail or arguments.
#[derive(Debug, Default)]
pub struct Problems(Mutex<VecDeque<ProblemNote>>);

impl Problems {
    pub fn note(&self, method: &'static str, problem: impl Into<Problem>) {
        let code = Token::new(&problem.into().code);
        let mut problems = self.0.recover_lock();
        problems.push_front(ProblemNote {
            method: MethodName::of(method),
            code,
        });
        problems.truncate(MAX_PROBLEMS);
    }

    pub fn latest(&self) -> Vec<ProblemNote> {
        self.0.recover_lock().iter().cloned().collect()
    }
}

/// What a report is made from.
pub struct Facts {
    pub engine: AnsweringEngine,
    /// Each library, from [`source`] or [`unread_source`].
    pub sources: Vec<SourceDiagnostic>,
    pub checks: Vec<DiagnosticCheck>,
    pub problems: Vec<ProblemNote>,
    pub shell: Option<ShellFacts>,
}

/// The report's checks: a settings file, read without repairing it, and
/// whether library ids last. A long-running engine passes
/// `identity::ids_last()`; a one-shot command that must not create a key
/// passes `health::inspect_identity`, which fixes this process's key.
pub fn checks(
    settings: Option<PathBuf>,
    ids_last: Result<bool, ibis_core::contract::EngineError>,
    cancel: &Cancellation,
) -> Vec<DiagnosticCheck> {
    let settings = settings.map_or_else(
        || check(CheckName::Settings, CheckStatus::NotChecked, "config-not-requested"),
        |path| settings_check(health::inspect_config(path, cancel).as_ref()),
    );
    vec![settings, ids_check(ids_last)]
}

/// Whether library ids last across runs, or why that is not known.
pub fn ids_check(ids_last: Result<bool, ibis_core::contract::EngineError>) -> DiagnosticCheck {
    match ids_last {
        Ok(true) => check(CheckName::LibraryIds, CheckStatus::Ok, "ids-last"),
        Ok(false) => check(CheckName::LibraryIds, CheckStatus::NotChecked, "ids-this-run"),
        Err(error) => check(CheckName::LibraryIds, CheckStatus::Failed, &code_name(error.code)),
    }
}

pub fn check(name: CheckName, status: CheckStatus, code: &str) -> DiagnosticCheck {
    DiagnosticCheck {
        check: name,
        status,
        code: Token::new(code),
    }
}

/// A settings file's verdict; `None` means it could not be read in time.
pub fn settings_check(loaded: Option<&settings::Loaded>) -> DiagnosticCheck {
    let reason = settings_reason(loaded);
    let status = match reason {
        "config-ok" => CheckStatus::Ok,
        "config-missing" | "backup-folder-missing" => CheckStatus::Findings,
        _ => CheckStatus::Failed,
    };
    check(CheckName::Settings, status, settings_code(reason))
}

/// The code a settings verdict is reported under, the same in every report.
pub fn settings_code(reason: &str) -> &str {
    match reason {
        "config-timeout" => "config-unreadable",
        "config-not-found" => "config-missing",
        _ => reason,
    }
}

/// Why a settings file is or is not usable, as `ibis doctor` names it.
pub fn settings_reason(loaded: Option<&settings::Loaded>) -> &'static str {
    let Some(loaded) = loaded else {
        return "config-timeout";
    };
    match loaded.problem.as_ref() {
        Some(problem) => settings_problem(problem),
        None if loaded.primary_read == settings::PrimaryRead::Missing => "config-missing",
        None if settings::folder::folder(&loaded.settings)
            .is_some_and(|folder| crate::settings_backup::within(move || !folder.is_dir()) == Some(true)) =>
        {
            "backup-folder-missing"
        }
        None => "config-ok",
    }
}

fn settings_problem(problem: &settings::SettingsError) -> &'static str {
    use settings::SettingsError as E;
    match problem {
        E::Changed => "config-changed",
        E::Busy => "config-busy",
        E::Invalid(_) | E::InvalidZoteroLibraryEntry { .. } => "config-invalid",
        E::NewerVersion(_) => "config-newer-format",
        E::Backup(problem) => settings_problem(problem),
        E::Unreadable(error) if error.kind() == std::io::ErrorKind::NotFound => "config-not-found",
        E::Unreadable(_) => "config-unreadable",
    }
}

pub fn report(facts: Facts) -> DiagnosticsReport {
    let mut shell = facts.shell;
    if let Some(shell) = &mut shell {
        shell.deliveries.truncate(MAX_DELIVERIES);
    }
    let mut report = DiagnosticsReport {
        build: BuildIdentity {
            version: Token::new(ibis_core::VERSION),
            contract: CONTRACT_VERSION.into(),
            platform: Token::new(&platform()),
        },
        engine: facts.engine,
        checks: facts.checks,
        sources: facts.sources,
        problems: facts.problems.into_iter().take(MAX_PROBLEMS).collect(),
        shell,
        text: String::new(),
    };
    report.text = render(&report);
    report
}

/// The system and processor this engine was built for, such as `macos-aarch64`.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// A library that was read, by kind and counts.
pub fn source(library: &LibraryInfo) -> SourceDiagnostic {
    let mut warnings = BTreeMap::<String, u64>::new();
    for warning in &library.warnings {
        *warnings.entry(code_name(warning.code)).or_default() += 1;
    }
    // Only the first warnings keep their details; the rest are still counted.
    let unnamed = library.warnings_total.saturating_sub(library.warnings.len());
    if unnamed > 0 {
        warnings.insert("more".to_owned(), unnamed as u64);
    }
    let (status, _) = health::classify(library);
    SourceDiagnostic {
        kind: library.kind,
        status: if status == "ok" {
            CheckStatus::Ok
        } else {
            CheckStatus::Findings
        },
        references: library.objects as u64,
        zotero_read: library.zotero_read,
        warnings: warnings
            .into_iter()
            .map(|(code, count)| WarningCount {
                code: Token::new(&code),
                count,
            })
            .collect(),
        refresh_error: library.refresh_error.map(|code| ProblemCode {
            code,
            reason: library.refresh_reason,
        }),
        updated_at_ms: Some(library.updated_at_ms),
        unread: None,
    }
}

/// A library that was not read, by kind and why, such as `library-missing`.
pub fn unread_source(kind: LibraryKind, status: CheckStatus, code: &str) -> SourceDiagnostic {
    SourceDiagnostic {
        kind,
        status,
        references: 0,
        zotero_read: None,
        warnings: Vec::new(),
        refresh_error: None,
        updated_at_ms: None,
        unread: Some(Token::new(code)),
    }
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
