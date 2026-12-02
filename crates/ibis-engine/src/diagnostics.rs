//! The offline diagnostics report: one builder and one plain-text renderer for
//! every shell's Copy Diagnostics and `ibis doctor --report`. It is made only
//! from the typed facts in `ibis_core::contract::diagnostics`, which hold
//! codes, counts, flags and tokens, so it cannot carry library text or paths.
use crate::{Cancellation, LibraryInfo, health, settings};
use ibis_core::contract::diagnostics::*;
use ibis_core::contract::{CONTRACT_VERSION, Problem, utc_minute};
use ibis_os::sync::MutexExt;
use std::collections::{BTreeMap, VecDeque};
use std::fmt::Write as _;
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
pub struct Facts<'a> {
    pub engine: AnsweringEngine,
    pub libraries: &'a [LibraryInfo],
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
    let ids = match ids_last {
        Ok(true) => check(CheckName::LibraryIds, CheckStatus::Ok, "ids-last"),
        Ok(false) => check(CheckName::LibraryIds, CheckStatus::NotChecked, "ids-this-run"),
        Err(error) => check(CheckName::LibraryIds, CheckStatus::Failed, &code_name(error.code)),
    };
    vec![settings, ids]
}

fn check(name: CheckName, status: CheckStatus, code: &str) -> DiagnosticCheck {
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
        "config-missing" => CheckStatus::Findings,
        _ => CheckStatus::Failed,
    };
    check(CheckName::Settings, status, reason)
}

/// Why a settings file is or is not usable, as `ibis doctor` names it.
pub fn settings_reason(loaded: Option<&settings::Loaded>) -> &'static str {
    let Some(loaded) = loaded else {
        return "config-timeout";
    };
    match loaded.problem.as_ref() {
        Some(problem) => settings_problem(problem),
        None if loaded.primary_read == settings::PrimaryRead::Missing => "config-missing",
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

pub fn report(facts: Facts<'_>) -> DiagnosticsReport {
    let sources = facts.libraries.iter().map(source).collect();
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
        sources,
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

fn source(library: &LibraryInfo) -> SourceDiagnostic {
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
        updated_at_ms: library.updated_at_ms,
    }
}

/// A fixed code's wire name, such as `source-unavailable`.
fn code_name(code: impl serde::Serialize) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned())
}

fn problem(code: ibis_core::contract::ErrorCode, reason: Option<ibis_core::contract::ErrorReason>) -> String {
    match reason {
        Some(reason) => format!("{} ({})", code_name(code), code_name(reason)),
        None => code_name(code),
    }
}

fn yes_no(value: Option<bool>, yes: &str, no: &str) -> String {
    match value {
        Some(true) => yes.to_owned(),
        Some(false) => no.to_owned(),
        None => "unknown".to_owned(),
    }
}

/// One fact per line, in the words a maintainer reads in a bug report. Only
/// the report's typed fields reach the text.
pub fn render(report: &DiagnosticsReport) -> String {
    let mut text = String::from("Ibis diagnostics\n");
    let build = &report.build;
    let _ = writeln!(
        text,
        "engine: {} contract {} {}, answered by {}",
        build.version,
        build.contract,
        build.platform,
        code_name(report.engine)
    );
    if let Some(shell) = &report.shell {
        let _ = writeln!(
            text,
            "app: {} {} build {}, system {}",
            code_name(shell.system),
            shell.app_version,
            shell.app_build,
            shell.os_version
        );
    }
    for check in &report.checks {
        let _ = writeln!(
            text,
            "{}: {} {}",
            code_name(check.check),
            code_name(check.status),
            check.code
        );
    }
    if report.sources.is_empty() {
        text.push_str("libraries: none open\n");
    }
    for (index, source) in report.sources.iter().enumerate() {
        let _ = write!(text, "library {}: {}", index + 1, code_name(source.kind));
        if let Some(read) = source.zotero_read {
            let _ = write!(text, " ({} read)", code_name(read));
        }
        let _ = write!(
            text,
            ", {}, {} references, read {}",
            code_name(source.status),
            source.references,
            utc_minute(source.updated_at_ms)
        );
        if let Some(error) = &source.refresh_error {
            let _ = write!(text, ", refresh failed {}", problem(error.code, error.reason));
        }
        if !source.warnings.is_empty() {
            let counts: Vec<_> = source
                .warnings
                .iter()
                .map(|warning| format!("{} {}", warning.code, warning.count))
                .collect();
            let _ = write!(text, ", warnings {}", counts.join(", "));
        }
        text.push('\n');
    }
    if report.problems.is_empty() {
        text.push_str("recent problems: none\n");
    } else {
        text.push_str("recent problems (newest first):\n");
        for note in &report.problems {
            let _ = writeln!(text, "  {} {}", note.method, note.code);
        }
    }
    if let Some(shell) = &report.shell {
        shell_lines(&mut text, shell);
    }
    text
}

fn shell_lines(text: &mut String, shell: &ShellFacts) {
    let error = shell.last_connection_error.as_ref().map_or("none", Token::as_str);
    let _ = writeln!(text, "last connection error: {error}");
    let _ = writeln!(
        text,
        "paste permission: {}",
        yes_no(shell.paste_permission, "granted", "not granted")
    );
    let _ = writeln!(text, "secure input: {}", yes_no(shell.secure_input, "on", "off"));
    let _ = writeln!(
        text,
        "shortcut: {}",
        yes_no(shell.shortcut_registered, "registered", "not registered")
    );
    match &shell.updates {
        None => text.push_str("updates: not available in this build\n"),
        Some(updates) => {
            let staged = if updates.staged { "staged" } else { "none staged" };
            let _ = writeln!(text, "updates: {staged}");
            if let Some(failure) = &updates.last_failure {
                let _ = writeln!(
                    text,
                    "last update failure: {} {} at {}",
                    failure.domain,
                    failure.code,
                    utc_minute(failure.at_ms)
                );
            }
            if let Some(grant) = &updates.last_grant_check {
                let kept = match (grant.before, grant.after) {
                    (Some(true), true) => "kept",
                    (Some(true), false) => "lost",
                    (_, true) => "granted after",
                    (_, false) => "not granted after",
                };
                let _ = writeln!(
                    text,
                    "paste permission across the last update: {kept} ({} to {}, {})",
                    grant.from_build,
                    grant.to_build,
                    utc_minute(grant.at_ms)
                );
            }
        }
    }
    if shell.deliveries.is_empty() {
        text.push_str("deliveries: none yet\n");
    } else {
        text.push_str("deliveries (newest first):\n");
        for delivery in shell.deliveries.iter().take(MAX_DELIVERIES) {
            let version = delivery.app_version.as_ref().map_or("unknown", Token::as_str);
            let _ = writeln!(text, "  {} {version}: {}", delivery.app, code_name(delivery.outcome));
        }
    }
}

#[cfg(test)]
#[path = "diagnostics_tests.rs"]
mod tests;
