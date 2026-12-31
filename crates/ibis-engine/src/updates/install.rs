//! One directory per user, independent of MSIX, dpkg and other package managers.
use super::{Package, Problem, folder, newer, remember, remembered, unpack};
use ibis_os::folder::rename;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{env, fs, io};

const OWNER: &str = ".ibis-user";

pub struct Installation {
    pub app: PathBuf,
    package: Package,
}

impl Installation {
    pub fn here() -> Option<Self> {
        let package = Package::here()?;
        let (key, relative) = match package {
            Package::WindowsZip => ("LOCALAPPDATA", r"Programs\Ibis"),
            Package::LinuxZip => ("HOME", ".local/lib/ibis"),
        };
        let base = PathBuf::from(env::var_os(key)?);
        base.is_absolute().then(|| Self {
            app: base.join(relative),
            package,
        })
    }

    pub fn running() -> Option<Self> {
        let install = Self::here()?;
        let exe = env::current_exe().ok()?;
        (ibis_core::PACKAGER.is_none() && install.owns(&exe)).then_some(install)
    }

    fn owns(&self, exe: &Path) -> bool {
        exe.parent() == Some(self.app.as_path())
            && self.app.symlink_metadata().is_ok_and(|m| m.file_type().is_dir())
            && fs::read(self.app.join(OWNER)).is_ok_and(|bytes| bytes == b"Ibis\n")
    }

    pub fn picker(&self) -> PathBuf {
        self.app.join(self.files()[0])
    }

    fn files(&self) -> &'static [&'static str] {
        match self.package {
            Package::WindowsZip => &[
                "IbisPicker.exe",
                "ibis.exe",
                "IbisPicker.dll",
                "ibis_native_ffi.dll",
                "IbisPicker.pri",
                "IbisOCR.exe",
                "pdfium.dll",
            ],
            Package::LinuxZip => &["ibis-gtk", "ibis", "IbisOCR", "libpdfium.so"],
        }
    }

    /// Keep the old directory until the new shell confirms startup. No old
    /// DLLs leak into a new release, even if the package inventory shrinks.
    fn replace(&self, archive: &Path, start: impl FnOnce() -> Result<(), Problem>) -> Result<(), Problem> {
        self.replace_if(archive, |_| Ok(true), start, |_| {}).map(|_| ())
    }

    /// As `replace`, but `may` first sees the new copy's folder and can leave
    /// everything as it is. The answer is whether the new copy is in. After a
    /// failure `failed` sees that folder, with the old copy back in its place.
    fn replace_if(
        &self,
        archive: &Path,
        may: impl FnOnce(&Path) -> Result<bool, Problem>,
        start: impl FnOnce() -> Result<(), Problem>,
        failed: impl FnOnce(&Path),
    ) -> Result<bool, Problem> {
        let parent = self.app.parent().ok_or(Problem::Invalid("no install root"))?;
        fs::create_dir_all(parent)?;
        let _alone = alone(parent)?;
        let work = tempfile::Builder::new().prefix(".ibis-").tempdir_in(parent)?;
        let next = work.path().join("next");
        let old = work.path().join("old");
        let files = unpack(archive, &next)?;
        for required in self.files() {
            if !files.iter().any(|file| file.as_os_str() == *required) || fs::metadata(next.join(required))?.len() == 0
            {
                return Err(Problem::Invalid("incomplete desktop package"));
            }
        }
        #[cfg(unix)]
        for program in &self.files()[..3] {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(next.join(program), fs::Permissions::from_mode(0o755))?;
        }
        fs::write(next.join(OWNER), b"Ibis\n")?;
        let installed = self.app.try_exists()?;
        let may = if installed && !self.owns(&self.picker()) {
            Err(Problem::Invalid("installation belongs to another owner"))
        } else {
            may(&next)
        };
        match may {
            Ok(true) => {}
            Ok(false) => {
                discard(work)?;
                return Ok(false);
            }
            Err(error) => {
                failed(&next);
                return Err(error);
            }
        }
        let result = if installed { rename(&self.app, &old) } else { Ok(()) };
        let result = result
            .and_then(|()| rename(&next, &self.app))
            .map_err(Problem::from)
            .and_then(|()| start());
        if result.is_err() {
            // Preserve recovery files if Windows won't let us put them back.
            let restore = || -> Result<(), Problem> {
                if !next.exists() {
                    rename(&self.app, &next)?;
                }
                if old.exists()
                    && let Err(refused) = rename(&old, &self.app)
                {
                    // A program that only reads a file stops a move, not a copy.
                    copy_back(&old, &self.app).map_err(|_| refused)?;
                }
                Ok(())
            };
            if let Err(error) = restore() {
                let _ = work.keep();
                return Err(error);
            }
            failed(&next);
        }
        discard(work)?;
        result.map(|()| true)
    }

    /// An open Ibis would answer in the new copy's place, and on Windows it
    /// holds the files. Ask whether to quit it: on Linux in the new copy's window.
    fn may_start(&self, next: &Path) -> Result<bool, Problem> {
        let asked = match self.package {
            Package::WindowsZip => quit(&self.app, true)?,
            Package::LinuxZip => Command::new(next.join(self.files()[0]))
                .arg(super::SETUP_QUESTION)
                .status()?,
        };
        match asked.code() {
            Some(0) => Ok(true),
            Some(code) if code == i32::from(super::SETUP_NOT_NOW) => Ok(false),
            // It could not ask, or stopped before an answer: no yes.
            _ => Err(Problem::Invalid("the installer could not ask")),
        }
    }

    /// The Linux installer has no window of its own, so the new copy says it.
    fn say_failed(&self, next: &Path) {
        if self.package == Package::LinuxZip {
            let _ = Command::new(next.join(self.files()[0]))
                .arg(super::SETUP_FAILED)
                .status();
        }
    }

    fn launch(&self, after: Option<u32>) -> Result<(), Problem> {
        let mut command = Command::new(self.picker());
        // A current directory in the installation prevents Windows renaming it.
        command.current_dir(env::temp_dir());
        if let Some(pid) = after {
            #[cfg(windows)]
            command.args(["--after", &pid.to_string()]);
            #[cfg(target_os = "linux")]
            {
                let deadline = Instant::now() + Duration::from_secs(15);
                while Path::new("/proc").join(pid.to_string()).exists() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            #[cfg(target_os = "macos")]
            let _ = pid;
        }
        let ready = self.app.join(".ibis-started");
        match fs::remove_file(&ready) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        let mut child = command.env("IBIS_CONFIRM_START", "1").spawn()?;
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if ready.is_file() {
                let _ = fs::remove_file(&ready);
                return Ok(());
            }
            if child.try_wait()?.is_some() {
                return Err(Problem::Invalid("Ibis exited before startup"));
            }
            if Instant::now() >= deadline {
                child.kill()?;
                child.wait()?;
                return Err(Problem::Invalid("Ibis did not start"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn remove(&self, quit: bool) -> Result<(), Problem> {
        self.remove_with(|on| {
            if quit && self.package == Package::WindowsZip && !self::quit(&self.app, false)?.success() {
                return Err(io::Error::other("Ibis is still open").into());
            }
            self.register(on)
        })
    }

    fn remove_with(&self, registration: impl Fn(bool) -> Result<(), Problem>) -> Result<(), Problem> {
        if !self.owns(&self.picker()) {
            return Err(Problem::Invalid("not a per-user installation"));
        }
        let parent = self.app.parent().ok_or(Problem::Invalid("no parent"))?;
        let _alone = alone(parent)?;
        let work = tempfile::Builder::new().prefix(".ibis-").tempdir_in(parent)?;
        registration(false)?;
        if let Err(error) = rename(&self.app, &work.path().join("removed")) {
            registration(true)?;
            return Err(error.into());
        }
        discard(work)
    }

    pub fn registered(&self) -> bool {
        register(&self.app, Registration::Check).is_ok()
    }

    pub fn register(&self, install: bool) -> Result<(), Problem> {
        let mode = if install {
            Registration::Install
        } else {
            Registration::Remove
        };
        register(&self.app, mode)?;
        #[cfg(target_os = "linux")]
        if install {
            register(&self.app, Registration::Check)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Registration {
    Check,
    Install,
    Remove,
}

/// Only one installer, update or removal at a time: two would each take the
/// other's folder for the old copy. The lock ends with the process.
#[cfg(unix)]
fn alone(parent: &Path) -> Result<Alone, Problem> {
    let folder = fs::File::open(parent)?;
    match folder.try_lock() {
        Err(fs::TryLockError::WouldBlock) => Err(Problem::Invalid("another installer is at work")),
        // Some network home folders can't lock. That must not stop every install.
        Ok(()) | Err(fs::TryLockError::Error(_)) => Ok(Alone(folder)),
    }
}

struct Alone(#[cfg(unix)] fs::File);

#[cfg(unix)]
impl Drop for Alone {
    // Closing is not enough while a program just started still has our files.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Windows does not open a folder as a file, nor rename one that is in use.
#[cfg(not(unix))]
fn alone(_: &Path) -> Result<Alone, Problem> {
    Ok(Alone())
}

/// Copy a whole installation to `app`, or leave nothing there.
fn copy_back(old: &Path, app: &Path) -> io::Result<()> {
    fn copy(from: &Path, to: &Path) -> io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                copy(&entry.path(), &target)?;
            } else {
                fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }
    // The owner's mark goes first, so Setup can repair a copy that a power cut left half done.
    fs::create_dir_all(app)?;
    let copied = fs::copy(old.join(OWNER), app.join(OWNER)).and_then(|_| copy(old, app));
    if copied.is_err() {
        let _ = fs::remove_dir_all(app);
    }
    copied
}

fn discard(work: tempfile::TempDir) -> Result<(), Problem> {
    #[cfg(windows)]
    {
        // An old daemon or this uninstaller may still have its image mapped.
        let path = work.keep();
        if fs::remove_dir_all(&path).is_err() {
            powershell().env("IBIS_RETIRED", path)
                .current_dir(env::temp_dir())
                .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
                .arg("for ($i=0; $i -lt 120; $i++) { Start-Sleep 1; Remove-Item -LiteralPath $env:IBIS_RETIRED -Recurse -Force -ErrorAction SilentlyContinue; if (!(Test-Path -LiteralPath $env:IBIS_RETIRED)) { break } }")
                .spawn()?;
        }
    }
    #[cfg(not(windows))]
    work.close()?;
    Ok(())
}

#[cfg(windows)]
fn powershell() -> Command {
    let mut command = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    command.env_remove("PSModulePath"); // PowerShell 7's modules are not for this one.
    command.args(["-NoProfile", "-NonInteractive", "-Command"]);
    // No console window.
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
    command
}

/// Quit the open Ibis in `app`, and first `ask` the person.
#[cfg(windows)]
fn quit(app: &Path, ask: bool) -> io::Result<std::process::ExitStatus> {
    let mut script = powershell();
    script.env("IBIS_APP", app).env_remove("IBIS_QUESTION");
    if ask {
        let words = [
            ("IBIS_TITLE", "setup-open-title"),
            ("IBIS_QUESTION", "setup-open-line"),
            ("IBIS_STUCK_TITLE", "setup-open-stuck"),
            ("IBIS_STUCK", "setup-open-stuck-line"),
        ];
        script.envs(words.map(|(name, id)| (name, crate::catalogue::say(None, id, &[]))));
    }
    script
        .arg(include_str!("../../../../native/windows/package/quit.ps1"))
        .status()
}

#[cfg(not(windows))]
fn quit(_: &Path, _: bool) -> io::Result<std::process::ExitStatus> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
fn register(app: &Path, mode: Registration) -> io::Result<()> {
    let action = match mode {
        Registration::Check => "check",
        Registration::Install => "1",
        Registration::Remove => "0",
    };
    let status = powershell()
        .env("IBIS_APP", app)
        .env("IBIS_REGISTER", action)
        .arg(include_str!("../../../../native/windows/package/register.ps1"))
        .status()?;
    if !status.success() {
        return Err(io::Error::other("Windows registration failed"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn register(app: &Path, mode: Registration) -> io::Result<()> {
    use std::os::unix::fs::symlink;
    let home = PathBuf::from(env::var_os("HOME").ok_or(io::ErrorKind::NotFound)?);
    let bin = home.join(".local/bin");
    let data = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let desktop = data.join("applications/org.ibiscite.Ibis.desktop");
    let link = bin.join("ibis");
    let cli = app.join("ibis");
    let owned = fs::read_link(&link).is_ok_and(|target| target == cli);
    if mode != Registration::Remove {
        let path = app.to_string_lossy();
        if path.contains(['\n', '\r', '"', '\x60', '$', '\\', '%']) {
            return Err(io::Error::other("unsupported desktop entry path"));
        }
        // Offer the same handlers as the package. Never change mimeapps.list.
        let types = include_str!("../../../../native/linux/deb/org.ibiscite.Ibis.Development.desktop")
            .lines()
            .find(|line| line.starts_with("MimeType="))
            .ok_or(io::ErrorKind::InvalidData)?;
        let entry = |types| {
            format!(
                "[Desktop Entry]\nType=Application\nName=Ibis\nExec=\"{path}/ibis-gtk\" %u\n{types}\nIcon={path}/ibis.png\nCategories=Office;\n"
            )
        };
        let current = entry(types);
        if mode == Registration::Check {
            if !owned || !registration_matches(&desktop, &current) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            #[cfg(target_os = "linux")]
            register_search(&data, app, mode)?;
            return Ok(());
        }
        if !owned {
            fs::create_dir_all(&bin)?;
            symlink(cli, &link).map_err(|error| registration_error(&link, error))?;
        }
        #[cfg(target_os = "linux")]
        register_search(&data, app, mode)?;
        // Older releases generated the same launcher with only the scheme handler.
        install_desktop_registration(&desktop, &current, &entry("MimeType=x-scheme-handler/ibis;"))?;
    } else {
        if owned {
            fs::remove_file(link)?;
        }
        let config = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        #[cfg(target_os = "linux")]
        register_search(&data, app, mode)?;
        remove_launchers(&desktop, &config, app)?;
    }
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("update-desktop-database")
        .arg(data.join("applications"))
        .status();
    Ok(())
}

#[cfg(not(windows))]
fn registration_matches(path: &Path, expected: &str) -> bool {
    path.symlink_metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() == expected.len() as u64)
        && fs::read_to_string(path).is_ok_and(|text| text == expected)
}

#[cfg(not(windows))]
fn registration_error(path: &Path, error: io::Error) -> io::Error {
    if error.kind() != io::ErrorKind::AlreadyExists {
        return error;
    }
    let reason = crate::catalogue::say(None, "reason-destination-changed", &[]);
    io::Error::new(error.kind(), format!("{}: {reason}", path.display()))
}

#[cfg(not(windows))]
fn install_registration(path: &Path, contents: &str) -> io::Result<()> {
    // A partial write would look like a foreign registration on the next repair.
    if path.symlink_metadata().is_ok() {
        if registration_matches(path, contents) {
            return Ok(());
        }
        return Err(registration_error(path, io::ErrorKind::AlreadyExists.into()));
    }
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::NotFound)?)?;
    ibis_os::atomic_file::AtomicFile::new(path, contents.as_bytes())?
        .create()
        .map_err(|error| registration_error(path, error))
}

#[cfg(not(windows))]
fn install_desktop_registration(path: &Path, contents: &str, previous: &str) -> io::Result<()> {
    if contents == previous || !registration_matches(path, previous) {
        return install_registration(path, contents);
    }
    let before = ibis_core::contract::Fingerprint::of_bytes(previous.as_bytes());
    let staged = ibis_os::atomic_file::AtomicFile::new(path, contents.as_bytes())?.stored()?;
    crate::logbook::file::settings(staged, Some(&before), contents).map_err(|error| registration_error(path, error))
}

#[cfg(target_os = "linux")]
fn register_search(data: &Path, app: &Path, mode: Registration) -> io::Result<()> {
    const ID: &str = "org.ibiscite.Ibis";
    let render = |template: &str| {
        template
            .replace("@ID@", ID)
            .replace("@PATH@", "/org/ibiscite/Ibis/search")
            .replace("@NAME@", &crate::catalogue::say(None, "picker-native-app", &[]))
    };
    for (relative, contents) in [
        (
            format!("gnome-shell/search-providers/{ID}-search-provider.ini"),
            render(include_str!("../../../../native/linux/search/gnome.ini.in")),
        ),
        (
            format!("krunner/dbusplugins/{ID}.desktop"),
            render(include_str!("../../../../native/linux/search/krunner.desktop.in")),
        ),
        (
            format!("dbus-1/services/{ID}.service"),
            format!(
                "[D-BUS Service]\nName={ID}\nExec=\"{}/ibis-gtk\" --gapplication-service\n",
                app.display()
            ),
        ),
    ] {
        let path = data.join(relative);
        match mode {
            Registration::Install => install_registration(&path, &contents)?,
            Registration::Check if !registration_matches(&path, &contents) => {
                return Err(io::ErrorKind::InvalidData.into());
            }
            Registration::Remove if registration_matches(&path, &contents) => fs::remove_file(path)?,
            _ => {}
        }
    }
    Ok(())
}

#[cfg(any(unix, test))]
fn remove_launchers(desktop: &Path, config: &Path, app: &Path) -> io::Result<()> {
    let login = config.join("autostart/org.ibiscite.Ibis.desktop");
    let picker = format!("{}/ibis-gtk", app.display());
    for path in [desktop, &login] {
        let text = match fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            result => result?,
        };
        if text
            .lines()
            .filter_map(|line| line.strip_prefix("Exec="))
            .any(|exec| exec.strip_suffix(" %u").unwrap_or(exec).trim_matches('"') == picker)
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Self-extracting setup: the executable carries the same files as the release ZIP.
pub fn setup() -> Result<(), Problem> {
    // It would put a test build where the person's own Ibis is.
    if !ibis_os::paths::may_change_home() {
        return Err(Problem::Invalid("test build"));
    }
    let install = Installation::here().ok_or(Problem::Invalid("missing profile"))?;
    let fresh = !install.app.exists();
    let may = |next: &Path| install.may_start(next);
    let start = || {
        let started = install.register(true).and_then(|()| {
            install.launch(None).or_else(|error| {
                // Someone opened Ibis in between: ask once more.
                if install.may_start(&install.app)? {
                    install.launch(None)
                } else {
                    Err(error)
                }
            })
        });
        if fresh && started.is_err() {
            let _ = install.register(false);
        }
        started
    };
    let failed = |next: &Path| install.say_failed(next);
    let installed = install.replace_if(&env::current_exe()?, may, start, failed)?;
    if installed && !crate::settings::test_profile() {
        let _ = Command::new(install.app.join(install.files()[1]))
            .arg("__register_addons")
            .status();
    }
    Ok(())
}

/// Run in a short-lived child so the old UI can quit before its replacement
/// takes the single-instance lock. Recheck the download at the point of use.
pub fn apply_update(after: u32) -> Result<(), Problem> {
    let install = Installation::running().ok_or(Problem::Invalid("not installed"))?;
    let result = (|| {
        let cache = folder().ok_or(Problem::Invalid("no update cache"))?;
        let mut memory = remembered(&cache);
        let release = memory
            .release
            .clone()
            .filter(|r| newer(r, ibis_core::BUILD_STAMP))
            .ok_or(Problem::Invalid("no newer build"))?;
        let archive = cache.join(release.build.to_string()).join(install.package.asset());
        super::verify(&archive, &release)?;
        let replaced = install.replace(&archive, || install.launch(Some(after)));
        let _ = fs::remove_file(archive);
        if let Err(Problem::Held(app)) = &replaced {
            memory.held_by = Some(app.clone());
            let _ = remember(&cache, &memory);
        }
        replaced
    })();
    if result.is_err() {
        let _ = install.launch(Some(after));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn package(root: &Path, install: &Installation, version: &str) -> PathBuf {
        let path = root.join("archive.zip");
        let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for name in install.files() {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(version.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
        path
    }

    fn installed(root: &Path, kind: Package) -> Installation {
        let install = Installation {
            app: root.join("Ibis"),
            package: kind,
        };
        install.replace(&package(root, &install, "old"), || Ok(())).unwrap();
        install
    }

    #[test]
    fn only_the_installed_copy_owns_the_folder() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::WindowsZip);
        assert!(install.owns(&install.picker()));
        assert!(!install.owns(&root.path().join("WindowsApps/Ibis/ibis.exe")));
        fs::remove_file(install.app.join(OWNER)).unwrap();
        assert!(
            install
                .replace(&package(root.path(), &install, "new"), || Ok(()))
                .is_err()
        );
        assert_eq!(fs::read(install.picker()).unwrap(), b"old");
    }

    #[test]
    fn a_no_to_the_question_leaves_the_open_copy_whole() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::LinuxZip);
        let archive = package(root.path(), &install, "new");
        let started = install.replace_if(
            &archive,
            |next| {
                assert_eq!(fs::read(next.join(install.files()[0])).unwrap(), b"new");
                Ok(false)
            },
            || panic!("started after a no"),
            |_| panic!("a no is no failure"),
        );
        assert!(matches!(started, Ok(false)));
        assert_eq!(fs::read(install.picker()).unwrap(), b"old");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2, "the app and the archive");
    }

    #[cfg(unix)]
    #[test]
    fn only_a_clear_yes_and_no_other_installer_may_replace_the_copy() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::LinuxZip);
        let archive = package(root.path(), &install, "new");
        let next = root.path().join("next");
        fs::create_dir(&next).unwrap();
        let program = next.join(install.files()[0]);
        for (script, yes) in [
            ("exit 0", Some(true)),
            ("exit 3", Some(false)),
            ("exit 1", None),
            ("exit 127", None),
            ("kill -9 $$", None),
        ] {
            // Written by another process: a test beside this one can hold a file of ours open.
            let made = Command::new("sh")
                .args(["-c", "printf '#!/bin/sh\\n%s\\n' \"$1\" > \"$0\""])
                .args([program.as_os_str(), script.as_ref()])
                .status();
            assert!(made.unwrap().success());
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(install.may_start(&next).ok(), yes, "{script}");
        }
        let mut told = false;
        let refused = |_: &Path| Err(Problem::Invalid("the installer could not ask"));
        assert!(
            install
                .replace_if(&archive, refused, || Ok(()), |next| told = next.is_dir())
                .is_err()
        );
        assert!(told);
        let mut told = false;
        let stopped = || Err(Problem::Invalid("stopped"));
        let result = install.replace_if(
            &archive,
            |_| Ok(true),
            stopped,
            |next| {
                told = next.is_dir() && fs::read(install.picker()).unwrap() == b"old";
            },
        );
        assert!(result.is_err() && told);
        let other = alone(root.path()).unwrap();
        assert!(install.replace(&archive, || Ok(())).is_err());
        assert!(install.remove_with(|_| Ok(())).is_err());
        drop(other);
        assert_eq!(fs::read(install.picker()).unwrap(), b"old");
        install.replace(&archive, || Ok(())).unwrap();
        assert_eq!(fs::read(install.picker()).unwrap(), b"new");
    }

    #[test]
    fn removal_unregisters_the_app_and_preserves_siblings() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::WindowsZip);
        let sibling = root.path().join("library.bib");
        fs::write(&sibling, b"fixture").unwrap();
        install
            .remove_with(|enabled| {
                assert!(!enabled);
                Ok(())
            })
            .unwrap();
        assert!(!install.app.exists());
        assert_eq!(fs::read(sibling).unwrap(), b"fixture");
        assert!(install.remove_with(|_| Ok(())).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn search_registration_preserves_another_service_on_repair_and_removal() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path();
        let app = data.join("My Apps");
        let service = data.join("dbus-1/services/org.ibiscite.Ibis.service");
        let runner = data.join("krunner/dbusplugins/org.ibiscite.Ibis.desktop");
        register_search(data, &app, Registration::Install).unwrap();
        assert!(
            fs::read_to_string(&service)
                .unwrap()
                .contains("My Apps/ibis-gtk\" --gapplication-service")
        );
        register_search(data, &app, Registration::Install).unwrap();
        register_search(data, &app, Registration::Check).unwrap();
        fs::write(&service, "other").unwrap();
        assert!(register_search(data, &app, Registration::Check).is_err());
        let error = register_search(data, &app, Registration::Install).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(error.to_string().contains("org.ibiscite.Ibis.service"));
        assert!(runner.exists());
        register_search(data, &app, Registration::Remove).unwrap();
        assert!(!runner.exists());
        assert_eq!(fs::read_to_string(service).unwrap(), "other");
    }

    #[cfg(unix)]
    #[test]
    fn desktop_repair_updates_only_the_previous_generated_launcher() {
        let root = tempfile::tempdir().unwrap();
        let desktop = root.path().join("org.ibiscite.Ibis.desktop");
        let previous = "[Desktop Entry]\nExec=\"/own/ibis-gtk\" %u\nMimeType=x-scheme-handler/ibis;\n";
        let contents = previous.replace("x-scheme-handler/ibis;", "x-scheme-handler/ibis;text/markdown;");

        fs::write(&desktop, previous).unwrap();
        install_desktop_registration(&desktop, &contents, previous).unwrap();
        assert_eq!(fs::read_to_string(&desktop).unwrap(), contents);
        install_desktop_registration(&desktop, &contents, previous).unwrap();

        for changed in [
            previous.replace("/own/", "/other/"),
            format!("{previous}Comment=Custom launcher\n"),
        ] {
            fs::write(&desktop, &changed).unwrap();
            let error = install_desktop_registration(&desktop, &contents, previous).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read_to_string(&desktop).unwrap(), changed);
        }

        fs::remove_file(&desktop).unwrap();
        let other = root.path().join("linked.desktop");
        fs::write(&other, previous).unwrap();
        std::os::unix::fs::symlink(&other, &desktop).unwrap();
        let error = install_desktop_registration(&desktop, &contents, previous).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_link(&desktop).unwrap(), other);
        assert_eq!(fs::read_to_string(&other).unwrap(), previous);
    }

    #[test]
    fn cleanup_removes_the_gnome_login_entry_only_for_our_picker() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("Ibis");
        let desktop = root.path().join("org.ibiscite.Ibis.desktop");
        let login = root.path().join("autostart/org.ibiscite.Ibis.desktop");
        fs::create_dir(login.parent().unwrap()).unwrap();
        let entry = format!("Exec=\"{}/ibis-gtk\"\n", app.display());
        fs::write(&desktop, format!("{} %u\n", entry.trim_end())).unwrap();
        fs::write(&login, entry).unwrap();
        remove_launchers(&desktop, root.path(), &app).unwrap();
        assert!(!login.exists() && !desktop.exists());
        fs::write(&login, "Exec=/other/ibis-gtk").unwrap();
        remove_launchers(&desktop, root.path(), &app).unwrap();
        assert!(login.exists());
    }

    #[test]
    fn replacement_retires_old_files_only_after_startup() {
        for kind in [Package::WindowsZip, Package::LinuxZip] {
            let root = tempfile::tempdir().unwrap();
            let install = installed(root.path(), kind);
            fs::write(install.app.join("retired.dll"), "obsolete").unwrap();
            install
                .replace(&package(root.path(), &install, "new"), || {
                    assert_eq!(fs::read(install.picker()).unwrap(), b"new");
                    Ok(())
                })
                .unwrap();
            assert!(!install.app.join("retired.dll").exists());
            assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn failed_start_restores_the_entire_previous_build() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::WindowsZip);
        let result = install.replace(&package(root.path(), &install, "new"), || {
            assert_eq!(fs::read(install.picker()).unwrap(), b"new");
            Err(Problem::Invalid("failed launch"))
        });
        assert!(result.is_err());
        for name in install.files() {
            assert_eq!(fs::read(install.app.join(name)).unwrap(), b"old");
        }
    }

    /// Holds a file open the way a virus scanner does: in the installed copy, which stops the first move, or in
    /// the new one as it is unpacked, which stops the second. `held_for` nothing holds it until the update has ended.
    #[cfg(windows)]
    fn replace_while_held(
        new_copy: bool,
        held_for: Option<Duration>,
    ) -> (tempfile::TempDir, Installation, Result<(), Problem>) {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::WindowsZip);
        let archive = package(root.path(), &install, "new");
        // Enough files that the scanner finds the first before the last is unpacked.
        let mut writer =
            zip::ZipWriter::new_append(fs::OpenOptions::new().read(true).write(true).open(&archive).unwrap()).unwrap();
        for index in 0..400 {
            writer
                .start_file(format!("filler/{index}"), zip::write::SimpleFileOptions::default())
                .unwrap();
        }
        writer.finish().unwrap();
        let (done, finished) = std::sync::mpsc::channel::<()>();
        let (ready, holding) = std::sync::mpsc::channel::<()>();
        let (folder, app) = (root.path().to_owned(), install.picker());
        let scanner = std::thread::spawn(move || {
            let _file = if new_copy {
                ready.send(()).unwrap();
                loop {
                    let unpacked = fs::read_dir(&folder)
                        .unwrap()
                        .flatten()
                        .map(|entry| entry.path().join("next/IbisPicker.exe"));
                    if let Some(file) = unpacked.filter_map(|path| fs::File::open(path).ok()).next() {
                        break file;
                    }
                }
            } else {
                let file = fs::File::open(app).unwrap();
                ready.send(()).unwrap();
                file
            };
            match held_for {
                Some(time) => std::thread::sleep(time),
                None => drop(finished.recv()),
            }
        });
        holding.recv().unwrap();
        let result = install.replace(&archive, || Ok(()));
        drop(done);
        scanner.join().unwrap();
        (root, install, result)
    }

    #[cfg(windows)]
    #[test]
    fn a_previous_build_that_cannot_move_back_is_copied_back() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::WindowsZip);
        fs::create_dir(install.app.join("Assets")).unwrap();
        fs::write(install.app.join("Assets/mark.png"), b"old").unwrap();
        let folder = root.path().to_owned();
        // Take hold of the previous build once it has moved aside.
        let start = || {
            let moved = fs::read_dir(&folder).unwrap().flatten();
            let held = moved
                .filter_map(|entry| fs::File::open(entry.path().join("old/IbisPicker.exe")).ok())
                .next();
            assert!(held.is_some());
            std::mem::forget(held);
            Err(Problem::Invalid("failed launch"))
        };
        let result = install.replace(&package(root.path(), &install, "new"), start);
        assert!(matches!(result, Err(Problem::Invalid("failed launch"))), "{result:?}");
        assert!(install.owns(&install.picker()));
        for name in install.files().iter().chain(&["Assets/mark.png"]) {
            assert_eq!(fs::read(install.app.join(name)).unwrap(), b"old", "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_only_delays_the_update() {
        for new_copy in [false, true] {
            let (_root, install, result) = replace_while_held(new_copy, Some(Duration::from_secs(2)));
            assert!(result.is_ok(), "new copy held: {new_copy}, {result:?}");
            for name in install.files() {
                assert_eq!(fs::read(install.app.join(name)).unwrap(), b"new");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_file_held_for_good_leaves_the_previous_build_whole() {
        for new_copy in [false, true] {
            let (_root, install, result) = replace_while_held(new_copy, None);
            // The test program is the one that holds the file.
            assert!(
                matches!(&result, Err(Problem::Held(app)) if app.contains("ibis_engine")),
                "new copy held: {new_copy}, {result:?}"
            );
            assert!(install.owns(&install.picker()));
            for name in install.files() {
                assert_eq!(fs::read(install.app.join(name)).unwrap(), b"old");
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_stale_startup_marker_cannot_confirm_a_failed_launch() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::LinuxZip);
        fs::write(install.picker(), "#!/bin/sh\nexit 0\n").unwrap();
        let marker = install.app.join(".ibis-started");
        fs::write(&marker, []).unwrap();

        assert!(matches!(
            install.launch(None),
            Err(Problem::Invalid("Ibis exited before startup"))
        ));
        assert!(!marker.exists());
    }

    #[test]
    fn incomplete_and_escaping_packages_cannot_replace_the_app() {
        let root = tempfile::tempdir().unwrap();
        let install = installed(root.path(), Package::WindowsZip);
        for names in [vec!["IbisPicker.exe", "ibis.exe"], vec!["../outside"]] {
            let path = root.path().join("bad.zip");
            let mut writer = zip::ZipWriter::new(fs::File::create(&path).unwrap());
            for name in names {
                writer
                    .start_file(name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                writer.write_all(b"bad").unwrap();
            }
            writer.finish().unwrap();
            assert!(install.replace(&path, || Ok(())).is_err());
            assert_eq!(fs::read(install.picker()).unwrap(), b"old");
        }
    }
}
