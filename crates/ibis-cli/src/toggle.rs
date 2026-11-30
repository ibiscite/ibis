//! Explicit desktop launch utility; tested with constructed commands/fake binaries.
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::toggle::{RECEIPT_ARG, Receipt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
/// How long a starting app may take to confirm the toggle.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

pub fn run(app: Option<&Path>) -> Result<(), EngineError> {
    let executable = std::env::current_exe().ok();
    let bundled = executable
        .as_deref()
        .and_then(|exe| bundled_app(exe, std::env::consts::OS, Path::is_file));
    let managed = std::env::var_os("HOME").map(PathBuf::from).and_then(|home| {
        let install = ibis_os::command_install::CommandInstall::new(home, vec![], PathBuf::new(), None, String::new());
        executable
            .as_ref()
            .filter(|exe| exe.canonicalize().ok() == install.destination().canonicalize().ok())
            .and_then(|_| install.installed_app().ok().flatten())
    });
    let sibling = bundled.or(managed);
    // The AppImage launcher's mount exists only for this invocation.
    let image = executable
        .as_deref()
        .filter(|_| cfg!(target_os = "linux"))
        .and_then(|exe| {
            ibis_os::command_install::appimage_for(
                exe,
                std::env::var_os("APPIMAGE").map(PathBuf::from),
                std::env::var_os("APPDIR").map(PathBuf::from),
            )
        });
    let selected = app.or({
        if cfg!(target_os = "macos") {
            // Launch Services opens app bundles; adjacent executables run directly.
            sibling
                .as_deref()
                .filter(|path| path.extension().is_some_and(|extension| extension == "app"))
        } else {
            image.as_deref()
        }
    });
    #[cfg(target_os = "macos")]
    if let Some(bundle) = selected.filter(|path| path.join("Contents/MacOS/IbisNative").is_file()) {
        return launch_native(bundle);
    } else if selected.is_none()
        && sibling.is_none()
        && let Some(bundle) = installed_native_bundle()
    {
        return launch_native(&bundle);
    }
    // Per-user first, then machine-wide.
    let install_roots: Vec<PathBuf> = ["LOCALAPPDATA", "ProgramFiles"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    let receipt = Receipt::create().map_err(|_| EngineError::new(ErrorCode::Internal))?;
    let mut command = desktop_command(
        std::env::consts::OS,
        sibling.as_deref(),
        selected,
        &install_roots,
        Path::is_file,
    );
    command.args([RECEIPT_ARG.as_ref(), receipt.path().as_os_str()]);
    launch(command, &receipt)
}

#[cfg(target_os = "macos")]
fn installed_native_bundle() -> Option<PathBuf> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;

    // Select the installation before attempting delivery. A launch failure
    // or missing receipt must never toggle a different build.
    objc2::rc::autoreleasepool(|_| {
        let identifier = NSString::from_str("com.ibiscite.ibis.native");
        let bundle = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&identifier)?;
        Some(PathBuf::from(bundle.path()?.to_string()))
    })
}

#[cfg(target_os = "macos")]
fn launch_native(bundle: &Path) -> Result<(), EngineError> {
    let receipt = Receipt::create_native().map_err(|_| EngineError::new(ErrorCode::Internal))?;
    let mut command = std::process::Command::new("open");
    // A file-open event reaches the existing process and leaves the current
    // app in front until Ibis opens the picker and captures its paste target.
    command.args(["-g", "-a"]).arg(bundle).arg(receipt.path());
    launch(command, &receipt)
}

fn launch(mut command: std::process::Command, receipt: &Receipt) -> Result<(), EngineError> {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing)
        } else {
            EngineError::because(ErrorCode::BadInput, ErrorReason::NotIbis)
        }
    })?;
    // macOS starts the app through `open`, which returns once Launch Services has it.
    let launcher = cfg!(target_os = "macos") && command.get_program() == "open";
    wait_for_answer(&mut child, launcher, receipt, ANSWER_TIMEOUT)
}

/// Resolve only known package layouts. Never search or execute arbitrary files.
fn bundled_app(exe: &Path, platform: &str, mut exists: impl FnMut(&Path) -> bool) -> Option<PathBuf> {
    if platform == "macos" {
        let app = exe.ancestors().nth(3)?;
        if app.extension().is_some_and(|extension| extension == "app") {
            return Some(app.to_owned());
        }
    }
    if platform == "linux" && exe.parent()?.file_name().is_some_and(|name| name == "binaries") {
        let product = exe.parent()?.parent()?;
        let binary = if product.file_name()?.to_str()? == "Ibis Nightly" {
            "ibis-nightly"
        } else {
            "ibis-desktop"
        };
        let prefix = product.parent()?.parent()?;
        let app = prefix.join("bin").join(binary);
        return exists(&app).then_some(app);
    }
    let sibling = exe.with_file_name(format!(
        "ibis-desktop{}",
        if platform == "windows" { ".exe" } else { "" }
    ));
    exists(&sibling).then_some(sibling)
}

/// Succeed only on Ibis's receipt. A program that exits without one is not
/// Ibis; one that neither answers nor exits in time did not answer.
fn wait_for_answer(
    child: &mut std::process::Child,
    launcher: bool,
    receipt: &Receipt,
    timeout: Duration,
) -> Result<(), EngineError> {
    let deadline = Instant::now() + timeout;
    let mut exited = None;
    loop {
        if receipt.answered() {
            return Ok(());
        }
        if exited.is_none() {
            exited = child.try_wait().ok().flatten();
        }
        match exited {
            Some(status) if launcher && !status.success() => {
                return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing));
            }
            // Ibis signs before it exits, so a direct child that exited without
            // signing is some other program.
            Some(_) if !launcher => {
                return if receipt.answered() {
                    Ok(())
                } else {
                    Err(EngineError::because(ErrorCode::BadInput, ErrorReason::NotIbis))
                };
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            return Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::NoAnswer,
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Launch the same desktop binary again; its single-instance plugin forwards
/// `toggle` to the running copy. Overrides win over sibling, Windows install
/// folders (in the order given) and PATH; macOS app selection uses Launch Services.
fn desktop_command(
    platform: &str,
    sibling: Option<&Path>,
    app: Option<&Path>,
    install_roots: &[PathBuf],
    mut is_file: impl FnMut(&Path) -> bool,
) -> std::process::Command {
    // Tauri installers: <root>\<productName>\<binary>, productName Ibis, binary ibis-desktop.
    let installed = install_roots
        .iter()
        .filter(|_| platform == "windows" && app.is_none() && sibling.is_none())
        .filter(|root| !root.as_os_str().is_empty())
        .map(|root| root.join("Ibis").join("ibis-desktop.exe"))
        .find(|path| is_file(path));
    let mut command = if platform == "macos" && (app.is_some() || sibling.is_none()) {
        let mut open = std::process::Command::new("open");
        // A new process is required for single-instance arguments to arrive.
        open.args(["-n", "-a"])
            .arg(app.unwrap_or(Path::new("Ibis")))
            .arg("--args");
        open
    } else {
        let binary = format!("ibis-desktop{}", if platform == "windows" { ".exe" } else { "" });
        std::process::Command::new(app.or(sibling).or(installed.as_deref()).unwrap_or(Path::new(&binary)))
    };
    command.arg("toggle");
    command
}

#[cfg(test)]
mod toggle_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_program_that_neither_answers_nor_exits_did_not_answer() {
        let receipt = Receipt::create().unwrap_or_else(|error| panic!("{error:?}"));
        let mut child = std::process::Command::new("sleep")
            .arg("5")
            .spawn()
            .unwrap_or_else(|error| panic!("{error}"));
        let waited = Instant::now();
        let outcome = wait_for_answer(&mut child, false, &receipt, Duration::from_millis(200));
        assert_eq!(
            outcome,
            Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::NoAnswer
            ))
        );
        assert!(waited.elapsed() < Duration::from_secs(2));
        let _ = (child.kill(), child.wait());
        let path = receipt.path().to_owned();
        drop(receipt);
        assert!(!path.exists(), "the receipt file is removed");
    }

    #[cfg(unix)]
    #[test]
    fn a_launcher_that_fails_means_the_app_is_missing() {
        let receipt = Receipt::create().unwrap_or_else(|error| panic!("{error:?}"));
        let mut child = std::process::Command::new("false")
            .spawn()
            .unwrap_or_else(|error| panic!("{error}"));
        let outcome = wait_for_answer(&mut child, true, &receipt, Duration::from_secs(5));
        assert_eq!(
            outcome,
            Err(EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_launcher_that_succeeds_without_a_receipt_did_not_answer() {
        let receipt = Receipt::create().unwrap_or_else(|error| panic!("{error:?}"));
        let mut child = std::process::Command::new("true")
            .spawn()
            .unwrap_or_else(|error| panic!("{error}"));
        let outcome = wait_for_answer(&mut child, true, &receipt, Duration::from_millis(100));
        assert_eq!(
            outcome,
            Err(EngineError::because(
                ErrorCode::SourceUnavailable,
                ErrorReason::NoAnswer
            ))
        );
    }

    #[test]
    fn toggle_launches_the_desktop_with_one_literal_argument() {
        let path = Path::new("/synthetic/Ibis app/ibis-desktop");
        let command = desktop_command("linux", Some(path), None, &[], |_| false);
        assert_eq!(command.get_program(), path);
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["toggle"]);
        let command = desktop_command("macos", None, None, &[], |_| false);
        let expected = ["-n", "-a", "Ibis", "--args", "toggle"];
        assert_eq!(command.get_args().collect::<Vec<_>>(), expected);
    }
}

#[cfg(all(test, unix))]
mod bundled_tests {
    use super::*;

    // AppImages exist only on Linux; the Unix paths mean nothing on Windows.
    #[test]
    fn inherited_appimage_variables_cannot_replace_the_bundled_or_managed_app() {
        use ibis_os::command_install::appimage_for;
        let image = PathBuf::from("/invented/Other.AppImage");
        let mount = PathBuf::from("/tmp/.mount-other");
        for exe in [
            Path::new("/usr/lib/Ibis/binaries/ibis"),
            Path::new("/invented/.local/bin/ibis"),
        ] {
            assert_eq!(appimage_for(exe, Some(image.clone()), Some(mount.clone())), None);
        }
        let own_cli = mount.join("usr/lib/Ibis/binaries/ibis");
        assert_eq!(appimage_for(&own_cli, Some(image.clone()), Some(mount)), Some(image));
    }
}
