//! The one plain-text form of a diagnostics report: one fact per line, in the
//! words a maintainer reads in a bug report. Only typed fields reach the text.
use super::*;
use crate::contract::utc_minute;
use std::fmt::Write as _;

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
        app_line(&mut text, shell);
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
        source_line(&mut text, index + 1, source);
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

/// The report an app copies when no engine answered: its own facts, in the
/// same lines.
pub fn render_unreachable(shell: &ShellFacts) -> String {
    let mut text = String::from("Ibis diagnostics\nengine: unreachable\n");
    app_line(&mut text, shell);
    shell_lines(&mut text, shell);
    text
}

/// [`render_unreachable`] for facts a shell sent as JSON; `None` when they do
/// not read as its facts.
pub fn render_unreachable_json(facts: &str) -> Option<String> {
    serde_json::from_str(facts).ok().map(|facts| render_unreachable(&facts))
}

fn app_line(text: &mut String, shell: &ShellFacts) {
    let _ = writeln!(
        text,
        "app: {} {} build {}, system {}",
        code_name(shell.system),
        shell.app_version,
        shell.app_build,
        shell.os_version
    );
}

fn source_line(text: &mut String, number: usize, source: &SourceDiagnostic) {
    let _ = write!(text, "library {number}: {}", code_name(source.kind));
    if let Some(read) = source.zotero_read {
        let _ = write!(text, " ({} read)", code_name(read));
    }
    if let Some(unread) = &source.unread {
        let _ = writeln!(text, ", {} {unread}", code_name(source.status));
        return;
    }
    let _ = write!(text, ", {}, {} references", code_name(source.status), source.references);
    if let Some(at) = source.updated_at_ms {
        let _ = write!(text, ", read {}", utc_minute(at));
    }
    if let Some(error) = &source.refresh_error {
        let _ = write!(text, ", refresh failed {}", problem(error));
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
            let _ = writeln!(text, "  {} {version}: {}", delivery.app, ending(delivery.effect));
        }
    }
}

/// How a delivery ended and why, such as `copied (secure-input)`.
fn ending(effect: DeliveryEffect) -> String {
    use DeliveryEffect::*;
    match effect {
        Copied { reason: Some(reason) } => format!("copied ({})", code_name(reason)),
        Copied { reason: None } => "copied".into(),
        PasteSent {} => "pasted".into(),
        WordInserted {} => "word-inserted".into(),
        DestinationSent { send, .. } => format!("sent ({})", code_name(send)),
        Unknown { uncertainty } => format!("unknown ({})", code_name(uncertainty)),
        Stopped {} => "stopped".into(),
        WriteFailed {} => "write-failed".into(),
    }
}

/// A fixed code's wire name, such as `source-unavailable`.
pub fn code_name(code: impl Serialize) -> String {
    serde_json::to_value(code)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_else(|| "unknown".to_owned())
}

fn problem(error: &ProblemCode) -> String {
    match error.reason {
        Some(reason) => format!("{} ({})", code_name(error.code), code_name(reason)),
        None => code_name(error.code),
    }
}

fn yes_no(value: Option<bool>, yes: &str, no: &str) -> String {
    match value {
        Some(true) => yes.to_owned(),
        Some(false) => no.to_owned(),
        None => "unknown".to_owned(),
    }
}
