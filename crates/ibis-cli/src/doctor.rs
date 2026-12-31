//! One-shot, read-only diagnostics. No source watches, discovery, API requests,
//! database copies, settings recovery writes, or raw errors belong here.
//!
//! Like `search` and `libraries`, doctor checks the libraries chosen in the
//! Ibis app when none is named, or when `--app-libraries` asks for them. It
//! reads the app's settings and checks chosen files; Zotero is reported, not
//! opened, because reading it can contact Zotero and copy its database.
use super::{Defaults, Failure, OutputMode, source_values};
use crate::app_libraries::{self, AppLibraries};
use crate::human::cli;
use clap::ArgMatches;
use ibis_core::contract::diagnostics::{AnsweringEngine, CheckName, CheckStatus, code_name};
use ibis_core::contract::*;
use ibis_engine::settings;
use ibis_engine::{Cancellation, DispatchResult, Engine, LibraryInfo, diagnostics, health};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(super) fn run(
    engine: &Engine,
    matches: &ArgMatches,
    mode: OutputMode,
    defaults: Defaults,
) -> Result<DispatchResult, Failure> {
    let args = matches
        .subcommand_matches("doctor")
        .ok_or(EngineError::new(ErrorCode::Usage))?;
    let files = source_values::<PathBuf>(matches, "file");
    let groups = source_values::<u64>(matches, "zotero-group");
    let personal = matches.get_flag("zotero");
    let named = !files.is_empty()
        || !groups.is_empty()
        || personal
        || !source_values::<String>(matches, "source").is_empty()
        || !source_values::<settings::WebLibrary>(matches, "zotero-web").is_empty()
        || super::named_shared_bib(matches).is_some();
    let asked = matches.get_flag("app-libraries");
    if asked && defaults == Defaults::None {
        return Err(Failure::new(
            ErrorCode::Usage,
            cli("cli-app-libraries-unavailable", &[]),
        ));
    }
    // Named libraries replace the app's, as in every other command.
    let app = (asked || (defaults == Defaults::App && !named)).then(|| {
        super::bounded(app_libraries::load).unwrap_or_else(|| {
            Err(Failure::new(
                ErrorCode::SourceUnavailable,
                cli("cli-app-settings-timeout", &[]),
            ))
        })
    });
    let cancel = Cancellation::default();
    let checks = Checks::run(engine, matches, &files, app.as_ref(), defaults, &cancel)?;
    let exit_code = if checks.findings() {
        ExitCode::Findings
    } else {
        ExitCode::Ok
    };
    if args.get_flag("report") {
        return report(&checks, exit_code);
    }
    let key_outputs: Vec<_> = ibis_core::syntax::CAPABILITIES
        .iter()
        .map(|capability| {
            json!({
                "id":capability.id, "syntax":capability.syntax, "command":capability.command,
                "forms":capability.forms, "single_item_forms":capability.single_item_forms,
            })
        })
        .collect();
    let styles = engine.styles(&ibis_engine::request::StylesRequest::default())?;
    let mut sources = checks.sources;
    for (index, source) in sources.iter_mut().enumerate() {
        // Stable within this report; no private location is needed to identify a check.
        source["index"] = json!(index + 1);
    }
    let mut data = json!({
        "contract_version": Version,
        "cli_version": ibis_core::VERSION,
        "stdout_tty": mode.stdout_terminal(),
        "capabilities": {"actions":super::public_actions().collect::<Vec<_>>(), "key_outputs":key_outputs, "csl_styles":{
            "count":styles.total, "locales":styles.locales.len(),
            "styles_release":styles.styles_release, "locales_release":styles.locales_release,
        }},
        "config":checks.config,
        "library_check":checks.libraries,
        "library_ids":checks.library_ids,
        "sources":sources,
        "source_adapters":checks.adapters,
    });
    if let Some(manager) = ibis_core::PACKAGER {
        // Nix or another package manager installed this copy and updates it.
        data["packager"] = json!(manager);
    }
    let text = report_text(&data, unix_ms());
    Ok(DispatchResult {
        data,
        text: Some(text),
        exit_code,
        // The report already includes warnings; do not emit a second generic diagnostic.
        source_findings: false,
    })
}

/// Every check doctor makes, made once, each with one outcome. Plain doctor
/// prints these; `--report` renders the same outcomes through the report's
/// types, so the two cannot disagree on a check, a code or the exit status.
struct Checks {
    config: Value,
    libraries: Value,
    library_ids: Value,
    /// `null` when this command does not read the app's adapter settings.
    adapters: Value,
    /// Each library and its outcome, in the same order.
    looked: Vec<Looked>,
    sources: Vec<Value>,
}

impl Checks {
    fn run(
        engine: &Engine,
        matches: &ArgMatches,
        files: &[PathBuf],
        app: Option<&Result<AppLibraries, Failure>>,
        defaults: Defaults,
        cancel: &Cancellation,
    ) -> Result<Self, Failure> {
        let args = matches
            .subcommand_matches("doctor")
            .ok_or(EngineError::new(ErrorCode::Usage))?;
        let ids_last = health::inspect_identity(cancel)?;
        let mut config = args.get_one::<PathBuf>("config").map_or_else(
            || check("not-checked", "config-not-requested"),
            |path| config_report(health::inspect_config(path.clone(), cancel)),
        );
        let looked = look(engine, files, matches, app, cancel)?;
        let sources: Vec<_> = looked.iter().map(seen_report).collect();
        if let Some(Ok(chosen)) = app
            && config["code"] == "config-not-requested"
        {
            config = check("ok", "app-settings-ok");
            config["message"] = json!(format!(
                "{}'s settings were read. Its chosen libraries follow.",
                chosen.app
            ));
        }
        if defaults == Defaults::App
            && !args.contains_id("config")
            && let Ok((_, path)) = crate::settings_backup::settings_file()
            && let Some(loaded) = health::inspect_config(path, cancel)
            && diagnostics::settings_reason(Some(&loaded)) == "backup-folder-missing"
        {
            config = config_report(Some(loaded));
        }
        let libraries = match app {
            // Why the app's libraries could not be read, in the words other commands use.
            Some(Err(failure)) if matches.get_flag("app-libraries") || failure.code() != ErrorCode::Usage => {
                let mut result = check("failed", "no-library");
                if failure.code() != ErrorCode::Usage {
                    result["code"] = json!(code_name(failure.code()));
                }
                result["message"] = json!(failure.sentence());
                result
            }
            // Nothing chosen anywhere is the usual first run, not a broken setting.
            _ if sources.is_empty() => {
                let unchosen = Failure::from(EngineError::new(ErrorCode::Usage));
                match super::bib_beside(unchosen) {
                    Ok((name, _)) => {
                        let mut result = check("not-checked", "no-library");
                        result["message"] = json!(cli("cli-doctor-beside", &[("name", &super::human::quoted(&name))]));
                        result
                    }
                    Err(_) => check("failed", "no-library"),
                }
            }
            _ => check("ok", "sources-reported"),
        };
        let library_ids = if ids_last {
            check("ok", "ids-last")
        } else {
            check("not-checked", "ids-this-run")
        };
        let adapters = if defaults == Defaults::App {
            crate::sources::configuration_report()
        } else {
            Value::Null
        };
        Ok(Self {
            config,
            libraries,
            library_ids,
            adapters,
            looked,
            sources,
        })
    }

    /// The one exit rule: a failed check or a library that needs attention.
    /// A check that was skipped on purpose is not a problem.
    fn findings(&self) -> bool {
        let adapters = Some(&self.adapters).filter(|adapters| !adapters.is_null());
        [&self.libraries, &self.config]
            .into_iter()
            .chain(adapters)
            .chain(&self.sources)
            .any(|check| status(check) == CheckStatus::Failed || status(check) == CheckStatus::Findings)
    }
}

fn unix_ms() -> u64 {
    let since_epoch = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since_epoch.map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
}

/// The report for a person: a plain verdict line per check, then one conclusion.
/// `--json` keeps every field; only these words are free to change.
fn report_text(data: &Value, now_ms: u64) -> String {
    let count = |list: &str| data["capabilities"][list].as_array().map_or(0, Vec::len).to_string();
    let mut text = ibis_engine::catalogue::text(
        "cli-doctor-summary",
        None,
        &[
            ("version", ibis_core::VERSION),
            ("contract", &data["contract_version"].to_string()),
            ("methods", &count("actions")),
            ("outputs", &count("key_outputs")),
            ("styles", &data["capabilities"]["csl_styles"]["count"].to_string()),
        ],
    )
    .unwrap_or_default();
    if let Some(manager) = data["packager"].as_str()
        && let Some(line) = ibis_engine::catalogue::text("settings-updates-managed", None, &[("value", manager)])
    {
        text.push('\n');
        text.push_str(&line);
    }
    text.push_str("\n\n");
    let mut checks = vec![("Settings".to_owned(), &data["config"])];
    // Selected libraries can be healthy while the requested app settings fail.
    if data["library_check"]["status"] != "ok" {
        checks.push(("Libraries".to_owned(), &data["library_check"]));
    }
    for source in data["sources"].as_array().into_iter().flatten() {
        let kind = source["kind"].as_str().unwrap_or("source");
        checks.push((format!("Library {} ({kind})", source["index"]), source));
    }
    let adapters = &data["source_adapters"];
    if !adapters.is_null() {
        if adapters["status"] == "failed" {
            text.push_str("Source adapter configuration needs attention. Check source-adapters.json.\n");
        }
        for adapter in adapters["adapters"].as_array().into_iter().flatten() {
            let name = adapter["name"].as_str().unwrap_or_default();
            let status = if adapter["approved"] == true {
                "approved"
            } else {
                "invalid entry"
            };
            text.push_str(&format!("Source adapter {name:?}: {status}\n"));
        }
    }
    checks.push(("Library ids".to_owned(), &data["library_ids"]));
    for (label, result) in &checks {
        text.push_str(&summary(label, result));
        for warning in result["warnings"].as_array().into_iter().flatten() {
            if let Ok(warning) = serde_json::from_value(warning.clone()) {
                text.push_str(&super::human::warning_line(&warning));
            }
            text.push('\n');
        }
        if let (Some("stale"), Some(time)) = (
            result["freshness"]["state"].as_str(),
            result["freshness"]["updated_at_ms"].as_u64(),
        ) {
            text.push_str(&format!(
                "      {}\n",
                cli("cli-doctor-last-read", &[("age", &age(now_ms.saturating_sub(time)))])
            ));
        }
    }
    let mut outcomes: Vec<_> = checks
        .iter()
        .map(|(label, result)| (label.as_str(), status(result)))
        .collect();
    if !adapters.is_null() {
        outcomes.push(("Source adapters", status(adapters)));
    }
    let labels = |wanted: &[CheckStatus]| {
        let found = outcomes.iter().filter(|(_, outcome)| wanted.contains(outcome));
        found.map(|(label, _)| *label).collect::<Vec<_>>()
    };
    let skipped = labels(&[CheckStatus::NotChecked]);
    text.push('\n');
    text.push_str(&match labels(&[CheckStatus::Findings, CheckStatus::Failed]).len() {
        0 if skipped.is_empty() => cli("cli-doctor-all-good", &[]),
        0 => cli("cli-doctor-rest-good", &[("checks", &skipped.join(", "))]),
        1 => cli("cli-doctor-one-finding", &[]),
        count => cli("cli-doctor-findings", &[("count", &count.to_string())]),
    });
    text
}

fn summary(label: &str, result: &Value) -> String {
    let fallback = cli("cli-doctor-check-failed", &[]);
    let message = result["message"].as_str().unwrap_or(&fallback);
    let code = result["code"].as_str().unwrap_or("internal");
    match status(result) {
        CheckStatus::Ok => format!("ok    {label}: {message}\n"),
        CheckStatus::Findings => format!("warn  {label}: {message} [{code}]\n"),
        CheckStatus::NotChecked => format!("skip  {label}: {message}\n"),
        CheckStatus::Failed => format!("fail  {label}: {message} [{code}]\n"),
    }
}

fn age(elapsed_ms: u64) -> String {
    let minutes = elapsed_ms / 60_000;
    let (count, unit) = match minutes {
        0 => return "less than a minute ago".to_owned(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{count} {unit}{} ago", if count == 1 { "" } else { "s" })
}

/// The code a reason is reported under, the same in both forms of the report.
fn code(reason: &str) -> &str {
    match reason {
        "path-not-utf8" => "library-invalid",
        "library-permission" => "library-unavailable",
        _ => diagnostics::settings_code(reason),
    }
}

fn check(status: &str, reason: &str) -> Value {
    let code = code(reason);
    if reason == "not-checked" {
        return json!({"status":status,"code":code,"message":cli("verify-not-checked",&[])});
    }
    let message = match reason {
        "no-library" => {
            "No library selected. Choose one in the Ibis app, or give --file <library.bib> (repeat for several libraries)."
        }
        "sources-reported" => "Each selected source has its own result below.",
        "ids-last" => "Library ids last across runs on this computer.",
        "ids-this-run" => {
            "Library ids hold for this run: there is no usable saved key, and doctor writes none. Any other command saves one where it can."
        }
        "zotero-not-checked" => {
            "Zotero was not checked: its loader contacts the local API and may copy the database. Doctor sends nothing and writes nothing. Export a file and use --file to check it offline."
        }
        "config-not-requested" => {
            "Use --config <settings.json> to check a chosen settings file. CLI library choices come from flags."
        }
        "config-timeout" => "The chosen config could not be read in time. It was left unchanged.",
        "config-missing" => "The chosen config does not exist.",
        "config-not-found" => "The chosen config does not exist. It was left unchanged.",
        "config-ok" => "The chosen config is valid.",
        "config-invalid" => "The chosen config is invalid. It was left unchanged.",
        "config-newer-format" => "The chosen config needs a newer Ibis. It was left unchanged.",
        "config-unreadable" => "The chosen config could not be read. Check its permissions and file type.",
        "path-not-utf8" => "The selected path is not UTF-8. Choose a file with a UTF-8 path.",
        "library-missing" => "The selected file does not exist. Check the --file argument.",
        "library-permission" => "The selected file could not be read. Check its permissions.",
        "library-not-regular" => "The selected library must be a regular file.",
        "library-invalid" => "The selected file is not a supported, readable library.",
        "resource-limit" => "The selected library exceeds an Ibis resource limit.",
        "newer-format" => "The selected library needs a newer Ibis.",
        "internal" => "The selected library check failed internally.",
        "refresh-failed" => "The last refresh failed; this is the last successful snapshot.",
        "source-warnings" => {
            "The library loaded with warnings. See them with ibis libraries and the same library options."
        }
        "source-ok" => "The library was read successfully.",
        _ => "The selected file could not be read. Check its permissions or try again when it stops changing.",
    };
    json!({"status":status, "code":code, "message":message})
}

fn config_report(loaded: Option<settings::Loaded>) -> Value {
    let reason = diagnostics::settings_reason(loaded.as_ref());
    if reason == "backup-folder-missing" {
        return json!({"status":"findings","code":reason,"message":cli("settings-backup-folder-missing", &[]),"from_backup":false});
    }
    let mut result = check(if reason == "config-ok" { "ok" } else { "failed" }, reason);
    result["from_backup"] = json!(loaded.is_some_and(|loaded| loaded.from_backup));
    result
}

/// One library doctor looked at: read offline, or why it was not.
struct Looked {
    library: Result<LibraryInfo, (LibraryKind, &'static str, &'static str)>,
    /// The app whose settings chose it.
    chosen_in: Option<&'static str>,
}

fn unchecked(kind: LibraryKind, chosen_in: Option<&'static str>) -> Looked {
    Looked {
        library: Err((kind, "not-checked", "not-checked")),
        chosen_in,
    }
}

/// Every library doctor reports, in order: those this engine already holds,
/// the named files, named Zotero libraries, then the app's chosen ones. Files
/// are checked offline; Zotero is named, never opened.
fn look(
    engine: &Engine,
    files: &[PathBuf],
    matches: &ArgMatches,
    app: Option<&Result<AppLibraries, Failure>>,
    cancel: &Cancellation,
) -> Result<Vec<Looked>, Failure> {
    let file = |path: &PathBuf, chosen_in| Looked {
        library: health::inspect_file(path, cancel).map_err(|reason| (LibraryKind::File, "failed", reason)),
        chosen_in,
    };
    let zotero = |chosen_in| Looked {
        library: Err((LibraryKind::Zotero, "not-checked", "zotero-not-checked")),
        chosen_in,
    };
    // Capture existing state once. A later check cannot relabel this observation.
    let (_, held) = engine.health()?;
    let mut looked: Vec<_> = held
        .into_iter()
        .map(|library| Looked {
            library: Ok(library),
            chosen_in: None,
        })
        .collect();
    // Each selected file owns its result; late native I/O cannot revise the report.
    looked.extend(files.iter().map(|path| file(path, None)));
    let zotero_named = usize::from(matches.get_flag("zotero")) + source_values::<u64>(matches, "zotero-group").len();
    looked.extend((0..zotero_named).map(|_| zotero(None)));
    looked.extend(
        source_values::<String>(matches, "source")
            .iter()
            .map(|_| unchecked(LibraryKind::Adapter, None)),
    );
    looked.extend(
        source_values::<settings::WebLibrary>(matches, "zotero-web")
            .iter()
            .map(|_| unchecked(LibraryKind::ZoteroWeb, None)),
    );
    looked.extend(super::named_shared_bib(matches).map(|_| unchecked(LibraryKind::SharedBib, None)));
    if let Some(Ok(chosen)) = app {
        use ibis_engine::settings::LibrarySetting::*;
        match &chosen.choice {
            Bibtex(path) => looked.push(file(path, Some(chosen.app))),
            Zotero(groups) => looked.extend(groups.libraries().iter().map(|_| zotero(Some(chosen.app)))),
            ZoteroWeb(web) => looked.extend(
                web.libraries()
                    .iter()
                    .map(|_| unchecked(LibraryKind::ZoteroWeb, Some(chosen.app))),
            ),
            SharedBib(_) => looked.push(unchecked(LibraryKind::SharedBib, Some(chosen.app))),
        }
    }
    Ok(looked)
}

/// The one reading of a check's outcome: its line, the conclusion, the exit status
/// and the copied report all go by it.
fn status(check: &Value) -> CheckStatus {
    match check["status"].as_str() {
        Some("ok") => CheckStatus::Ok,
        Some("findings") => CheckStatus::Findings,
        Some("not-checked") => CheckStatus::NotChecked,
        _ => CheckStatus::Failed,
    }
}

/// The offline report Copy Diagnostics copies, made from doctor's own checks
/// and their outcomes: only their kinds, statuses, codes and counts, so no
/// titles, keys, paths or document text reach it.
fn report(checks: &Checks, exit_code: ExitCode) -> Result<DispatchResult, Failure> {
    let outcome =
        |name, check: &Value| diagnostics::check(name, status(check), check["code"].as_str().unwrap_or("internal"));
    let mut list = vec![
        outcome(CheckName::Settings, &checks.config),
        outcome(CheckName::Libraries, &checks.libraries),
        outcome(CheckName::LibraryIds, &checks.library_ids),
    ];
    if !checks.adapters.is_null() {
        list.push(outcome(CheckName::SourceAdapters, &checks.adapters));
    }
    let sources = checks
        .looked
        .iter()
        .zip(&checks.sources)
        .map(|(looked, checked)| match &looked.library {
            Ok(library) => diagnostics::source(library),
            Err((kind, _, _)) => {
                diagnostics::unread_source(*kind, status(checked), checked["code"].as_str().unwrap_or("internal"))
            }
        })
        .collect();
    let report = diagnostics::report(diagnostics::Facts {
        engine: AnsweringEngine::InProcess,
        sources,
        checks: list,
        problems: Vec::new(),
        shell: None,
    });
    Ok(DispatchResult {
        data: serde_json::to_value(&report).map_err(|_| EngineError::new(ErrorCode::Internal))?,
        text: Some(report.text.trim_end().to_owned()),
        exit_code,
        source_findings: false,
    })
}

/// One library in plain doctor's report. No chosen path is shown; agents read
/// this report too.
fn seen_report(looked: &Looked) -> Value {
    let mut report = match &looked.library {
        Ok(library) => library_report(library),
        Err((kind, checked, reason)) => unavailable(&code_name(kind), checked, reason),
    };
    if let Some(app) = looked.chosen_in {
        if report["code"] == "zotero-not-checked" {
            report["message"] = json!(format!(
                "Chosen in {app}. Doctor does not open Zotero: reading it can contact Zotero and copy its database, and doctor sends and writes nothing. `ibis libraries` reads it."
            ));
        }
        report["chosen_in"] = json!(app);
    }
    report
}

fn unavailable(kind: &str, status: &str, code: &str) -> Value {
    let mut result = check(status, code);
    result["kind"] = json!(kind);
    result["freshness"] = json!({"state":"unknown", "updated_at_ms":null});
    result
}

fn library_report(library: &LibraryInfo) -> Value {
    let (status, code) = health::classify(library);
    let mut result = check(status, code);
    result["kind"] = json!(library.kind);
    result["id"] = json!(library.id);
    result["warning_count"] = json!(library.warnings_total);
    result["warnings"] = json!(library.warnings);
    result["refresh_error"] = json!(library.refresh_error);
    result["freshness"] = json!({"state":if code == "refresh-failed" { "stale" } else { "current" }, "updated_at_ms":library.updated_at_ms});
    result
}

#[cfg(test)]
mod tests {

    use super::*;

    fn report(sources: Vec<Value>) -> Value {
        json!({
            "contract_version": 1,
            "capabilities": {"actions": ["search", "cite"], "key_outputs": [{}], "csl_styles": {"count": 3}},
            "config": {"status":"not-checked", "code":"config-not-requested", "message":"Add --config to check settings."},
            "library_check": {"status":"ok", "code":"sources-reported", "message":"Each selected source has its own result below."},
            "library_ids": {"status":"ok", "code":"ids-last", "message":"The fixed message."},
            "sources": sources,
        })
    }

    fn source(status: &str, code: &str, freshness: Value) -> Value {
        let mut source = json!({"status":status, "code":code, "message":"The fixed message."});
        source["kind"] = json!("file");
        source["index"] = json!(1);
        source["freshness"] = freshness;
        source
    }

    #[test]
    fn only_a_report_that_checked_everything_ends_in_all_good() {
        let current = json!({"state":"current", "updated_at_ms":5});
        let text = report_text(&report(vec![source("ok", "source-ok", current)]), 10);
        assert!(
            text.contains("2 engine methods, 1 key outputs, 3 citation styles"),
            "{text}"
        );
        assert!(text.contains("ok    Library 1 (file): The fixed message.\n"), "{text}");
        assert!(
            text.contains("skip  Settings: Add --config to check settings.\n"),
            "{text}"
        );
        assert!(!text.contains("Libraries:"), "{text}");
        assert!(text.ends_with("No problems found. Not checked: Settings."), "{text}");
        // A current source was read just now, so no raw time reaches a person.
        assert!(!text.contains("Last good read"), "{text}");
        assert!(!text.contains("epoch"), "{text}");
        let mut all = report(vec![source("ok", "source-ok", json!({}))]);
        all["config"]["status"] = json!("ok");
        assert!(report_text(&all, 10).ends_with("\nAll good."));
        let skipped = source("not-checked", "zotero-not-checked", json!({}));
        all["sources"].as_array_mut().unwrap().push(skipped);
        assert!(report_text(&all, 10).ends_with("Not checked: Library 1 (file)."));
    }

    #[test]
    fn problems_are_counted_named_by_code_and_old_copies_say_their_age() {
        let stale = json!({"state":"stale", "updated_at_ms":0});
        let unknown = json!({"state":"unknown", "updated_at_ms":null});
        let text = report_text(
            &report(vec![
                source("findings", "refresh-failed", stale),
                source("failed", "library-missing", unknown),
            ]),
            3 * 3_600_000,
        );
        assert!(
            text.contains("warn  Library 1 (file): The fixed message. [refresh-failed]\n"),
            "{text}"
        );
        assert!(text.contains("      Last good read: 3 hours ago.\n"), "{text}");
        assert!(
            text.contains("fail  Library 1 (file): The fixed message. [library-missing]\n"),
            "{text}"
        );
        assert!(text.ends_with("2 things to look at."), "{text}");
    }
}
