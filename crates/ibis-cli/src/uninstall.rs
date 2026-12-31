//! `ibis uninstall` and `ibis repair`: what Ibis added to other apps, taken out
//! or put right in one go, after showing the plan. Settings runs the same
//! commands, so the app and the terminal do the same thing.
//!
//! Uninstall never touches libraries, documents or Ibis's own settings: a
//! reinstall finds them, and Reset All in Settings clears the settings.
use crate::{Failure, word};
use clap::{Arg, ArgAction, ArgMatches, Command};
use ibis_core::contract::{ExitCode, system_actions::MaintenanceKind as Kind};
use ibis_engine::updates::{Installation, Problem};
use ibis_engine::{
    DispatchResult,
    agent_apps::{self, AgentAppState, Home, Outcome},
};
use ibis_engine::{libreoffice, obsidian};
use serde::Serialize;
use serde_json::json;
use std::{
    io::{BufRead, Write},
    path::PathBuf,
};

/// What stays, and how a person takes it out too. Shown in the help and at the end.
const KEPT: &str = "Ibis keeps your libraries, documents, settings, saved history and .bib backups. \
    Keys and tokens you saved stay in this computer's password store, under com.ibiscite.ibis: \
    delete them there, or run ibis accounts forget NAME and ibis zotero-web forget --key before you remove Ibis. \
    For system-managed copies, finish removal with the system installer: \
    Mac, drag Ibis to the Bin; Windows, Settings > Apps; Ubuntu, App Center or apt remove.";

pub(super) fn commands() -> [Command; 2] {
    let dry_run = Arg::new("dry-run")
        .long("dry-run")
        .action(ArgAction::SetTrue)
        .help("Show the plan and change nothing");
    let yes = Arg::new("yes")
        .long("yes")
        .short('y')
        .action(ArgAction::SetTrue)
        .help("Do it without asking; needed when no one can answer, such as in a script");
    let confirmed = Arg::new("plan")
        .long("plan")
        .value_name("FINGERPRINT")
        .requires("yes")
        .help("Go ahead only if the plan is still the one --dry-run showed with this fingerprint");
    [
        Command::new("uninstall")
            .about("Take out what Ibis added to Word, LibreOffice Writer, Obsidian and AI apps, and clear its caches")
            .after_help(KEPT)
            .arg(dry_run.clone())
            .arg(yes.clone())
            .arg(confirmed.clone()),
        Command::new("repair")
            .about("Put right what Ibis set up: the Word pane, the Obsidian plugin, AI app entries, and its caches")
            .arg(dry_run)
            .arg(yes)
            .arg(confirmed),
    ]
}

#[derive(Serialize)]
struct Step {
    kind: Kind,
    /// What it acts on: an app's name, a vault's folder, or the cache folder.
    target: String,
    /// What happens, in a few words.
    action: &'static str,
    outcome: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    detail: String,
    #[serde(skip)]
    path: Option<PathBuf>,
    #[serde(skip)]
    app: Option<&'static str>,
}

impl Step {
    fn folder(kind: Kind, path: PathBuf, action: &'static str) -> Self {
        let mut step = Self::new(kind, path.display().to_string(), action);
        step.path = Some(path);
        step
    }

    fn new(kind: Kind, target: String, action: &'static str) -> Self {
        Self {
            kind,
            target,
            action,
            outcome: "planned",
            detail: String::new(),
            path: None,
            app: None,
        }
    }
}

fn plan(home: Option<&Home>, repair: bool) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(status) = word::setup_state() {
        let set_up = status.certificate || status.trusted || status.add_in;
        if set_up && !repair {
            steps.push(Step::new(
                Kind::Word,
                "Word".into(),
                "take out the Ibis pane and its certificate",
            ));
        } else if set_up && repair && status.word && !status.configured() {
            // An add-in copy Ibis cannot read may be old: setting up again
            // replaces it, or says what keeps Ibis out.
            steps.push(Step::new(Kind::Word, "Word".into(), "set up the Ibis pane again"));
        }
    }
    if !repair && libreoffice::installed().is_some() {
        steps.push(Step::new(
            Kind::LibreOffice,
            "LibreOffice Writer".into(),
            "take out the Ibis add-on",
        ));
    }
    for (vault, current) in obsidian::set_up_vaults() {
        if !repair || !current {
            let action = if repair {
                "bring the Ibis plugin up to date"
            } else {
                "take out the Ibis plugin"
            };
            steps.push(Step::folder(Kind::Obsidian, vault, action));
        }
    }
    if let Some(home) = home {
        for app in agent_apps::plan(home, &[]) {
            let wanted = if repair {
                app.state == AgentAppState::Stale
            } else {
                app.would_change(false)
            };
            if wanted {
                let action = if repair {
                    "update Ibis's entry"
                } else {
                    "take out Ibis's entry"
                };
                let mut step = Step::new(Kind::AiApp, app.name.into(), action);
                step.app = Some(app.id);
                steps.push(step);
            }
        }
    }
    if let Some(cache) = ibis_sources::identity::cache_dir().filter(|cache| cache.is_dir())
        && (!repair || !cache.read_dir().is_ok_and(|mut files| files.next().is_none()))
    {
        let action = if repair {
            "clear it; Ibis reads libraries again"
        } else {
            "delete it"
        };
        steps.push(Step::folder(Kind::Cache, cache, action));
    }
    if let Some(install) = Installation::running()
        && (!repair || !install.registered())
    {
        steps.push(Step::folder(
            Kind::Installation,
            install.app,
            if repair {
                "restore the per-user launcher and command"
            } else {
                "remove the per-user app, launcher and command"
            },
        ));
    }
    steps
}

fn apply(step: &mut Step, home: Option<&Home>, repair: bool, quit: bool) {
    let done = match step.kind {
        Kind::Installation => Installation::running()
            .filter(|install| step.path.as_ref() == Some(&install.app))
            .ok_or(Problem::Invalid("installation changed"))
            .and_then(|install| {
                if repair {
                    install.register(true)
                } else {
                    install.remove(quit)
                }
            })
            .map_err(|problem| {
                let detail = match problem {
                    Problem::Io(error) if repair && error.kind() == std::io::ErrorKind::AlreadyExists => {
                        error.to_string()
                    }
                    _ => "Ibis could not change its installation. Quit Ibis and try again.".to_owned(),
                };
                Failure::new(ibis_core::contract::ErrorCode::SourceUnavailable, detail)
            }),
        Kind::Word if repair => word::set_up_again(),
        Kind::Word => word::take_out(),
        Kind::LibreOffice => libreoffice::take_out().map_err(|(code, message)| Failure::new(code, message)),
        Kind::Obsidian => match &step.path {
            Some(vault) if repair => obsidian::bring_up_to_date(vault).map_err(Failure::from),
            Some(vault) => obsidian::take_out(vault).map_err(Failure::from),
            None => Ok(()),
        },
        Kind::AiApp => {
            let app = home.and_then(|home| {
                let id = step.app?;
                agent_apps::plan(home, &[id]).into_iter().next().map(|app| (home, app))
            });
            if let Some((home, app)) = app {
                let change = if repair {
                    app.connect(home, true, false, false)
                } else {
                    app.disconnect(home, true, false)
                };
                if matches!(change.outcome, Outcome::Failed | Outcome::Blocked | Outcome::Kept) {
                    step.outcome = "failed";
                    step.detail = change.detail;
                    return;
                }
            }
            Ok(())
        }
        Kind::Cache => step
            .path
            .as_ref()
            .ok_or(std::io::ErrorKind::InvalidInput)
            .and_then(|path| match std::fs::remove_dir_all(path) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.kind()),
            })
            .map_err(|_| {
                Failure::new(
                    ibis_core::contract::ErrorCode::SourceUnavailable,
                    "Ibis could not delete its cache. Quit Ibis and try again.",
                )
            }),
    };
    match done {
        Ok(()) => step.outcome = "done",
        Err(failure) => {
            step.outcome = "failed";
            step.detail = failure.sentence();
        }
    }
}

pub(super) fn run<R: BufRead, E: Write>(
    name: &str,
    args: &ArgMatches,
    input: &mut R,
    errors: &mut E,
    interactive: bool,
) -> Result<DispatchResult, Failure> {
    let repair = name == "repair";
    let (dry_run, yes) = (args.get_flag("dry-run"), args.get_flag("yes"));
    let home = Home::here();
    let mut steps = plan(home.as_ref(), repair);
    let fingerprint = fingerprint(name, &steps);
    // The plan carried out is the one computed here, and it must be the plan the person saw.
    if let Some(confirmed) = args.get_one::<String>("plan")
        && confirmed != fingerprint.as_str()
    {
        return Err(Failure::new(
            ibis_core::contract::ErrorCode::BadInput,
            "the plan changed since it was shown, so nothing was changed. Look at the plan again.",
        ));
    }
    let go = !dry_run && !steps.is_empty() && (yes || (interactive && ask(input, errors, &steps, repair)));
    if !dry_run && !steps.is_empty() && !go && !interactive {
        return Err(Failure::new(
            ibis_core::contract::ErrorCode::Usage,
            "nothing was changed. Add --yes to go ahead without being asked, or --dry-run to see the plan.",
        ));
    }
    if go {
        let mut failed = false;
        for step in &mut steps {
            if failed && step.kind == Kind::Installation && !repair {
                // Keep the uninstaller available for a retry.
                break;
            }
            apply(step, home.as_ref(), repair, !args.contains_id("plan"));
            failed |= step.outcome == "failed";
        }
    }
    Ok(report(name, &steps, dry_run || !go, &fingerprint))
}

/// What a plan is, for confirming it: the command, and each step's kind, target and action.
fn fingerprint(name: &str, steps: &[Step]) -> ibis_core::contract::Fingerprint {
    let shape: Vec<_> = steps
        .iter()
        .map(|step| {
            // Two different native paths can have the same display text.
            let path = step.path.as_ref().map(|p| p.as_os_str().as_encoded_bytes());
            json!({ "kind": step.kind, "target": step.target, "path": path, "action": step.action })
        })
        .collect();
    ibis_core::contract::Fingerprint::of_bytes(json!({ "command": name, "steps": shape }).to_string().as_bytes())
}

fn ask<R: BufRead, E: Write>(input: &mut R, errors: &mut E, steps: &[Step], repair: bool) -> bool {
    for step in steps {
        let _ = writeln!(errors, "{}: {}", step.target, step.action);
    }
    if !repair {
        let _ = writeln!(errors, "{KEPT}");
    }
    let _ = write!(
        errors,
        "{} [y/N] ",
        if repair { "Repair these?" } else { "Remove these?" }
    );
    let _ = errors.flush();
    let mut answer = String::new();
    input.read_line(&mut answer).is_ok() && matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn report(name: &str, steps: &[Step], unchanged: bool, plan: &ibis_core::contract::Fingerprint) -> DispatchResult {
    let mut text = String::new();
    if steps.is_empty() {
        text.push_str(if name == "repair" {
            "Nothing needs repair.\n"
        } else {
            "Ibis added nothing to other apps here.\n"
        });
    }
    for step in steps {
        let detail = if step.detail.is_empty() {
            String::new()
        } else {
            format!(": {}", step.detail)
        };
        text.push_str(&format!(
            "{}: {} ({}){detail}\n",
            step.target, step.action, step.outcome
        ));
    }
    if unchanged && !steps.is_empty() {
        text.push_str("\nNothing was changed.\n");
    }
    let mut data = json!({ "action": name, "dry_run": unchanged, "plan": plan, "steps": steps });
    if name == "uninstall" {
        data["kept"] = KEPT.into();
        text.push_str(&format!("\n{KEPT}\n"));
    }
    let failed = steps.iter().any(|step| step.outcome == "failed");
    DispatchResult {
        data,
        text: Some(text.trim_end().to_owned()),
        source_findings: false,
        exit_code: if failed { ExitCode::Findings } else { ExitCode::Ok },
    }
}
