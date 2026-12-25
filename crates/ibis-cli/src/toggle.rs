//! Show the desktop picker: a file-open request to the Mac app, or the
//! Windows and Linux app started again.
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use std::path::Path;

/// Opens the picker on Windows and Linux: the app installed beside this
/// command, started again, shows the picker of the copy already running.
#[cfg(not(target_os = "macos"))]
pub fn run(app: Option<&Path>) -> Result<(), EngineError> {
    launch_with(app, &[])
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn launch_with(app: Option<&Path>, arguments: &[&str]) -> Result<(), EngineError> {
    let name = if cfg!(windows) { "IbisPicker.exe" } else { "ibis-gtk" };
    let beside = || {
        let command = std::env::current_exe().ok()?.canonicalize().ok()?;
        Some(command.with_file_name(name))
    };
    let app = app
        .map(Path::to_path_buf)
        .or_else(beside)
        .filter(|path| path.is_file())
        .or_else(|| {
            // The installed Ibis is the person's own.
            if !ibis_os::own::may_touch() {
                return None;
            }
            let installed = ibis_engine::updates::Installation::here()?;
            (app.is_none() && installed.picker().is_file()).then(|| installed.picker())
        })
        .ok_or_else(|| EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing))?;
    std::process::Command::new(app)
        .args(arguments)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|_| EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing))
}

#[cfg(target_os = "macos")]
pub(crate) use macos::preview;
#[cfg(target_os = "macos")]
pub use macos::run;

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use ibis_os::toggle::Receipt;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);

    pub fn run(app: Option<&Path>) -> Result<(), EngineError> {
        launch_native(&bundle(app)?)
    }

    fn bundle(app: Option<&Path>) -> Result<PathBuf, EngineError> {
        app.map(Path::to_path_buf)
            .or_else(bundled_app)
            .or_else(installed_native_bundle)
            .filter(|path| path.join("Contents/MacOS/IbisNative").is_file())
            .ok_or_else(|| EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing))
    }

    pub(crate) fn preview(app: Option<&Path>, request: &serde_json::Value) -> Result<(), EngineError> {
        use std::io::Write;
        use std::time::{SystemTime, UNIX_EPOCH};
        struct RequestFile(PathBuf);
        impl Drop for RequestFile {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }

        let failed = |_| EngineError::new(ErrorCode::Internal);
        let bundle = bundle(app)?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| EngineError::new(ErrorCode::Internal))?
            .as_nanos();
        let path = PathBuf::from(format!(
            "/private/tmp/ibis-preview-{}-{nonce}.ibis-preview-request",
            std::process::id()
        ));
        let mut file = ibis_os::atomic_file::create_private(&path).map_err(failed)?;
        let request_file = RequestFile(path);
        serde_json::to_writer(&mut file, request).map_err(|_| EngineError::new(ErrorCode::Internal))?;
        file.flush().map_err(failed)?;
        drop(file);
        let mut child = std::process::Command::new("/usr/bin/open")
            .arg("-a")
            .arg(bundle)
            .arg(&request_file.0)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|_| EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing))?;
        let deadline = Instant::now() + ANSWER_TIMEOUT;
        loop {
            if std::fs::read(&request_file.0).is_ok_and(|answer| answer == b"ibis preview\n") {
                return Ok(());
            }
            if child
                .try_wait()
                .is_ok_and(|status| status.is_some_and(|status| !status.success()))
            {
                return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing));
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

    fn bundled_app() -> Option<PathBuf> {
        let executable = std::env::current_exe().ok()?.canonicalize().ok()?;
        let bundle = executable.ancestors().nth(3)?;
        (bundle.extension().is_some_and(|extension| extension == "app")).then(|| bundle.to_owned())
    }

    fn installed_native_bundle() -> Option<PathBuf> {
        use objc2_app_kit::NSWorkspace;
        use objc2_foundation::NSString;

        // The installed Ibis is the person's own.
        if !ibis_os::own::may_touch() {
            return None;
        }
        // Select the installation before attempting delivery. A launch failure
        // or missing receipt must never toggle a different build.
        objc2::rc::autoreleasepool(|_| {
            let identifier = NSString::from_str("com.ibiscite.ibis.native");
            let bundle = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&identifier)?;
            Some(PathBuf::from(bundle.path()?.to_string()))
        })
    }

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
        wait_for_answer(&mut child, receipt, ANSWER_TIMEOUT)
    }

    /// Succeed only on Ibis's receipt. A program that exits without one is not
    /// Ibis; one that neither answers nor exits in time did not answer.
    fn wait_for_answer(
        child: &mut std::process::Child,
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
            if exited.is_some_and(|status| !status.success()) {
                return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing));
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

    #[cfg(test)]
    mod toggle_tests {
        use super::*;

        #[cfg(unix)]
        #[test]
        fn a_program_that_neither_answers_nor_exits_did_not_answer() {
            let receipt = Receipt::create_native().unwrap_or_else(|error| panic!("{error:?}"));
            let mut child = std::process::Command::new("sleep")
                .arg("600")
                .spawn()
                .unwrap_or_else(|error| panic!("{error}"));
            let outcome = wait_for_answer(&mut child, &receipt, Duration::from_millis(200));
            assert_eq!(
                outcome,
                Err(EngineError::because(
                    ErrorCode::SourceUnavailable,
                    ErrorReason::NoAnswer
                ))
            );
            let _ = (child.kill(), child.wait());
            let path = receipt.path().to_owned();
            drop(receipt);
            assert!(!path.exists(), "the receipt file is removed");
        }

        #[cfg(unix)]
        #[test]
        fn a_launcher_that_fails_means_the_app_is_missing() {
            let receipt = Receipt::create_native().unwrap_or_else(|error| panic!("{error:?}"));
            let mut child = std::process::Command::new("false")
                .spawn()
                .unwrap_or_else(|error| panic!("{error}"));
            let outcome = wait_for_answer(&mut child, &receipt, Duration::from_secs(5));
            assert_eq!(
                outcome,
                Err(EngineError::because(ErrorCode::NotFound, ErrorReason::AppMissing))
            );
        }

        #[cfg(unix)]
        #[test]
        fn a_launcher_that_succeeds_without_a_receipt_did_not_answer() {
            let receipt = Receipt::create_native().unwrap_or_else(|error| panic!("{error:?}"));
            let mut child = std::process::Command::new("true")
                .spawn()
                .unwrap_or_else(|error| panic!("{error}"));
            let outcome = wait_for_answer(&mut child, &receipt, Duration::from_millis(100));
            assert_eq!(
                outcome,
                Err(EngineError::because(
                    ErrorCode::SourceUnavailable,
                    ErrorReason::NoAnswer
                ))
            );
        }
    }
}
