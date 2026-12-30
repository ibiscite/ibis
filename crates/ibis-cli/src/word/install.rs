//! Trusting the pane's certificate and installing the add-in in Word (and in
//! PowerPoint and Excel on Mac; Windows lists it for every Office app), for this
//! account only, and undoing both. The system asks the person to confirm the
//! trust in its own dialog; nothing needs an administrator.
use super::{CERT, Status, certificate, ibis_serves, serving, unavailable};
use crate::Failure;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// The add-in's id in `plugins/word/manifest.xml`.
#[cfg(windows)]
const ADD_IN_ID: &str = "c34400e2-53c9-4fdf-9fca-b33df84f7e78";

pub(super) fn status(directory: &Path) -> Status {
    let certificate = super::tls(directory).is_ok();
    let add_in = add_in_installed();
    let current = add_in.then(|| add_in_current(directory)).flatten();
    let serving = serving();
    Status {
        word: word_installed(),
        certificate,
        trusted: certificate && trusted(&directory.join(CERT)),
        add_in,
        serving,
        port_busy: serving && !ibis_serves(directory),
        renew: certificate && certificate::ending(&directory.join(CERT)),
        outdated: current == Some(false),
        unreadable: add_in && current.is_none(),
    }
}

/// Word has one Ibis add-in and one certificate for each person, whichever
/// profile Ibis runs with, so a test build leaves them alone.
fn may_change_word() -> Result<(), Failure> {
    if ibis_os::own::may_touch() {
        return Ok(());
    }
    Err(unavailable(
        "This is a test build of Ibis, so it leaves your Word setup alone. Set IBIS_OWN_LIBRARY=1 to change it.",
    ))
}

/// Makes what is missing, trusts the certificate when this account does not
/// yet, and installs the add-in. A repeat changes nothing that already works;
/// an ending certificate is replaced, and its trust with it.
pub(super) fn setup(directory: &Path) -> Result<Status, Failure> {
    may_change_word()?;
    // A missing certificate file means any "Ibis Word" certificate left in the
    // keychain belongs to an earlier setup; clear it before trusting a new one.
    let cert = directory.join(CERT);
    if !cert.is_file() || certificate::ending(&cert) {
        untrust(directory);
    }
    let manifest = certificate::ensure(directory)?;
    if !trusted(&cert) {
        trust(&cert)?;
        if !trusted(&cert) {
            return Err(unavailable(
                "The certificate is not trusted yet. Run setup again and confirm the system's question.",
            ));
        }
    }
    install_add_in(&manifest)?;
    Ok(status(directory))
}

/// The Mac app can compare the Word container copy even when privacy
/// protection denies this helper access. Prepare only our Finder source.
#[cfg(target_os = "macos")]
pub(super) fn add_in_copies(directory: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    if !directory.join(CERT).is_file() {
        return None;
    }
    let manifest = certificate::write_manifest(directory).ok()?;
    Some((manifest, vec![sideloaded()?]))
}

/// Removes the add-in, the certificate's trust and the files setup made.
pub(super) fn remove(directory: &Path) -> Result<Status, Failure> {
    may_change_word()?;
    // Trust and files come first: macOS may keep Ibis out of Word's folder,
    // and that must not leave a trusted certificate behind.
    untrust(directory);
    // The person can refuse the system's question. The files stay then, so
    // status still shows the trust and a second remove can find it.
    if trusted(&directory.join(CERT)) {
        return Err(unavailable(
            "The certificate is still trusted. Run remove again and confirm the system's question.",
        ));
    }
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(unavailable("Ibis could not remove its Word certificate files."));
        }
        _ => {}
    }
    remove_add_in()?;
    Ok(status(directory))
}

/// Runs a system tool quietly: no window of its own, no output kept.
fn succeeds(command: &mut Command) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(target_os = "macos")]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
}

/// Word's own documents folder in its sandbox, which exists once Word has run.
#[cfg(target_os = "macos")]
fn word_documents() -> Option<PathBuf> {
    container_documents("com.microsoft.Word")
}

#[cfg(target_os = "macos")]
fn container_documents(app: &str) -> Option<PathBuf> {
    home().map(|home| home.join("Library/Containers").join(app).join("Data/Documents"))
}

/// PowerPoint and Excel take the same add-in, to cite as plain text. Word
/// decides whether setup works; these get it as well when they have run once.
#[cfg(target_os = "macos")]
const ALSO: [&str; 2] = ["com.microsoft.Powerpoint", "com.microsoft.Excel"];

/// Word for Mac lists every manifest in this folder as a developer add-in.
#[cfg(target_os = "macos")]
fn sideloaded() -> Option<PathBuf> {
    word_documents().map(|documents| documents.join("wef").join("ibis-word.xml"))
}

#[cfg(target_os = "macos")]
fn word_installed() -> bool {
    let app = "Applications/Microsoft Word.app";
    Path::new("/").join(app).is_dir() || home().is_some_and(|home| home.join(app).is_dir())
}

#[cfg(target_os = "macos")]
fn login_keychain() -> Result<PathBuf, Failure> {
    home()
        .map(|home| home.join("Library/Keychains/login.keychain-db"))
        .ok_or_else(|| unavailable("Ibis could not find your login keychain."))
}

#[cfg(target_os = "macos")]
fn security() -> Command {
    Command::new("/usr/bin/security")
}

#[cfg(target_os = "macos")]
fn trusted(cert: &Path) -> bool {
    cert.is_file()
        && succeeds(
            security()
                .args(["verify-cert", "-q", "-L", "-p", "ssl", "-s", "localhost", "-c"])
                .arg(cert),
        )
}

/// macOS asks for the account's password or Touch ID before it changes trust.
#[cfg(target_os = "macos")]
fn trust(cert: &Path) -> Result<(), Failure> {
    let added = succeeds(
        security()
            .args(["add-trusted-cert", "-r", "trustRoot", "-p", "ssl", "-k"])
            .arg(login_keychain()?)
            .arg(cert),
    );
    if added {
        Ok(())
    } else {
        Err(unavailable("macOS did not trust the Ibis Word certificate."))
    }
}

/// Every copy setup ever added, found by its name in the login keychain.
#[cfg(target_os = "macos")]
fn untrust(directory: &Path) {
    let cert = directory.join(CERT);
    if cert.is_file() {
        let _ = succeeds(security().arg("remove-trusted-cert").arg(&cert));
    }
    let Ok(keychain) = login_keychain() else {
        return;
    };
    let Ok(found) = security()
        .args(["find-certificate", "-a", "-Z", "-c", certificate::NAME])
        .arg(&keychain)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    for line in String::from_utf8_lossy(&found.stdout).lines() {
        if let Some(hash) = line.trim().strip_prefix("SHA-1 hash: ") {
            let _ = succeeds(
                security()
                    .args(["delete-certificate", "-Z", hash.trim()])
                    .arg(&keychain),
            );
        }
    }
}

#[cfg(target_os = "macos")]
fn add_in_installed() -> bool {
    sideloaded().is_some_and(|path| path.is_file())
}

/// Whether Word's copy of the manifest is this Ibis's; `None` when it cannot
/// be read, which is not taken as old.
#[cfg(target_os = "macos")]
fn add_in_current(directory: &Path) -> Option<bool> {
    fs::read(sideloaded()?)
        .ok()
        .map(|bytes| certificate::manifest(directory).is_ok_and(|manifest| bytes == manifest.as_bytes()))
}

#[cfg(target_os = "macos")]
fn install_add_in(manifest: &Path) -> Result<(), Failure> {
    let open_word = || unavailable("Open Word once so it makes its folders, then set up again.");
    let documents = word_documents().ok_or_else(open_word)?;
    let folder = documents.join("wef");
    let target = folder.join("ibis-word.xml");
    // macOS can keep other apps out of Word's container. The manifest is
    // already made, so the person can place it by hand.
    let trouble = |error: std::io::Error| {
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            // macOS lets Finder do what it refuses Ibis: a copy already named for Word, to drag in.
            let ready = manifest.with_file_name("For Word").join("ibis-word.xml");
            let named = fs::create_dir_all(ready.parent().unwrap_or(manifest))
                .and_then(|()| fs::copy(manifest, &ready))
                .is_ok();
            let (file, rename) = if named {
                (ready.as_path(), "")
            } else {
                (manifest, ", rename it ibis-word.xml")
            };
            unavailable(&format!(
                "macOS keeps Ibis out of Word's add-ins folder. In Finder, drag {} into {}{rename} and choose Replace, then restart Word.",
                file.display(),
                folder.display()
            ))
        } else {
            unavailable("Ibis could not add itself to Word's add-ins folder.")
        }
    };
    // A folder macOS keeps Ibis out of is not a missing one.
    match fs::metadata(&documents) {
        Ok(metadata) if metadata.is_dir() => {}
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => return Err(trouble(error)),
        _ => return Err(open_word()),
    }
    fs::create_dir_all(&folder).map_err(trouble)?;
    let xml = fs::read(manifest).map_err(|_| unavailable("Ibis could not read its Word add-in manifest."))?;
    let place = |target: &Path| {
        ibis_os::atomic_file::AtomicFile::new(target, &xml).and_then(ibis_os::atomic_file::AtomicFile::replace)
    };
    place(&target).map_err(trouble)?;
    for documents in ALSO
        .iter()
        .filter_map(|app| container_documents(app))
        .filter(|documents| documents.is_dir())
    {
        let folder = documents.join("wef");
        let _ = fs::create_dir_all(&folder).and_then(|()| place(&folder.join("ibis-word.xml")));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn remove_add_in() -> Result<(), Failure> {
    for documents in ALSO.iter().filter_map(|app| container_documents(app)) {
        let _ = fs::remove_file(documents.join("wef").join("ibis-word.xml"));
    }
    sideloaded().map_or(Ok(()), |path| remove_manifest(&path))
}

/// Removes Word's copy of the manifest at `path`. Only a missing file is
/// already done: when macOS keeps Ibis out of Word's folder, it cannot even
/// tell whether the file is there, so the person checks in Finder.
#[cfg(target_os = "macos")]
fn remove_manifest(path: &Path) -> Result<(), Failure> {
    use std::io::ErrorKind;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(()),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => Err(unavailable(&format!(
            "Ibis removed its certificate, but macOS kept it out of Word's add-ins folder. In Finder, delete {} if it is there, then restart Word.",
            path.display()
        ))),
        Err(_) => Err(unavailable("Ibis could not remove itself from Word's add-ins folder.")),
    }
}

#[cfg(windows)]
fn system(tool: &str) -> Command {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let mut command = Command::new(root.join("System32").join(tool));
    // PowerShell 7 hands on its own modules, and Windows PowerShell then cannot
    // read certificates: a trusted one looks untrusted, and remove leaves it.
    command.env_remove("PSModulePath");
    command
}

/// Word for Windows loads each manifest named here as a developer add-in.
#[cfg(windows)]
const DEVELOPER: &str = r"Software\Microsoft\Office\16.0\WEF\Developer";

#[cfg(windows)]
fn word_installed() -> bool {
    Status::windows_host()
}

/// Windows PowerShell compares the certificate's thumbprint with the
/// account's trusted roots. The path reaches it in the environment, never in
/// its source.
#[cfg(windows)]
fn trusted(cert: &Path) -> bool {
    const CHECK: &str = "$c = [System.Security.Cryptography.X509Certificates.X509Certificate2]::new($env:IBIS_WORD_CERT); \
        if (Test-Path -LiteralPath ('Cert:\\CurrentUser\\Root\\' + $c.Thumbprint)) { exit 0 } else { exit 1 }";
    cert.is_file()
        && succeeds(
            system(r"WindowsPowerShell\v1.0\powershell.exe")
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    CHECK,
                ])
                .env("IBIS_WORD_CERT", cert),
        )
}

/// Windows shows its own security warning before it adds a trusted root.
#[cfg(windows)]
fn trust(cert: &Path) -> Result<(), Failure> {
    if succeeds(system("certutil.exe").args(["-user", "-addstore", "Root"]).arg(cert)) {
        Ok(())
    } else {
        Err(unavailable("Windows did not trust the Ibis Word certificate."))
    }
}

#[cfg(windows)]
fn untrust(_directory: &Path) {
    let _ = succeeds(system("certutil.exe").args(["-user", "-delstore", "Root", certificate::NAME]));
}

#[cfg(windows)]
fn add_in_installed() -> bool {
    Status::windows_manifest(DEVELOPER, ADD_IN_ID).is_some()
}

/// Word for Windows reads the manifest where setup put it, in `directory`.
#[cfg(windows)]
fn add_in_current(directory: &Path) -> Option<bool> {
    let path = directory.join("manifest.xml");
    if Status::windows_manifest(DEVELOPER, ADD_IN_ID)? != path {
        return Some(false);
    }
    fs::read(path)
        .ok()
        .map(|bytes| certificate::manifest(directory).is_ok_and(|manifest| bytes == manifest.as_bytes()))
}

#[cfg(windows)]
fn install_add_in(manifest: &Path) -> Result<(), Failure> {
    let added = succeeds(
        system("reg.exe")
            .args([
                "add",
                &format!(r"HKCU\{DEVELOPER}"),
                "/v",
                ADD_IN_ID,
                "/t",
                "REG_SZ",
                "/f",
                "/d",
            ])
            .arg(manifest),
    );
    if added {
        Ok(())
    } else {
        Err(unavailable("Ibis could not add itself to Word's add-ins."))
    }
}

#[cfg(windows)]
fn remove_add_in() -> Result<(), Failure> {
    if !add_in_installed()
        || succeeds(system("reg.exe").args(["delete", &format!(r"HKCU\{DEVELOPER}"), "/v", ADD_IN_ID, "/f"]))
    {
        Ok(())
    } else {
        Err(unavailable("Ibis could not remove itself from Word's add-ins."))
    }
}

#[cfg(test)]
mod own_word {
    #[cfg(windows)]
    #[test]
    fn windows_powershell_reads_certificates_when_ibis_runs_from_powershell_7() {
        let modules = std::ffi::OsStr::new("PSModulePath");
        assert!(
            super::system("certutil.exe")
                .get_envs()
                .any(|set| set == (modules, None))
        );
    }

    // Asked without setting anything up: a broken guard must not reach this computer's Word.
    #[test]
    fn a_test_build_leaves_word_alone() {
        assert!(super::may_change_word().is_err());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::remove_manifest;
    use std::{fs, os::unix::fs::PermissionsExt as _};

    #[test]
    fn removing_the_manifest_reports_a_folder_macos_keeps_ibis_out_of() {
        let folder = tempfile::tempdir().unwrap();
        let wef = folder.path().join("wef");
        fs::create_dir(&wef).unwrap();
        let manifest = wef.join("ibis-word.xml");

        // Gone already, or never there: nothing left to do.
        assert!(remove_manifest(&manifest).is_ok());
        assert!(remove_manifest(&folder.path().join("missing/ibis-word.xml")).is_ok());

        fs::write(&manifest, "<invented/>").unwrap();
        assert!(remove_manifest(&manifest).is_ok());
        assert!(!manifest.exists());

        // A folder Ibis may not enter hides whether the file is there.
        fs::write(&manifest, "<invented/>").unwrap();
        fs::set_permissions(&wef, fs::Permissions::from_mode(0o000)).unwrap();
        let refused = remove_manifest(&manifest);
        fs::set_permissions(&wef, fs::Permissions::from_mode(0o755)).unwrap();
        let message = refused.err().and_then(|failure| failure.message).unwrap_or_default();
        assert!(message.contains("In Finder, delete"), "{message}");
        assert!(message.contains("ibis-word.xml"), "{message}");
        assert!(manifest.exists(), "the add-in is still there for the person to delete");
    }
}
