//! Trusting the pane's certificate and installing the add-in in Word, for this
//! account only, and undoing both. The system asks the person to confirm the
//! trust in its own dialog; nothing needs an administrator.
use super::{CERT, Status, certificate, serving, unavailable};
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
    Status {
        word: word_installed(),
        certificate,
        trusted: certificate && trusted(&directory.join(CERT)),
        add_in: add_in_installed(),
        serving: serving(),
    }
}

/// Makes what is missing, trusts the certificate when this account does not
/// yet, and installs the add-in. A repeat changes nothing that already works.
pub(super) fn setup(directory: &Path) -> Result<Status, Failure> {
    let manifest = certificate::ensure(directory)?;
    let cert = directory.join(CERT);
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

/// Removes the add-in, the certificate's trust and the files setup made.
pub(super) fn remove(directory: &Path) -> Result<Status, Failure> {
    remove_add_in()?;
    untrust(directory);
    // The person can refuse the system's question. The files stay then, so
    // status still shows the trust and a second remove can find it.
    if trusted(&directory.join(CERT)) {
        return Err(unavailable(
            "The certificate is still trusted. Run remove again and confirm the system's question.",
        ));
    }
    if directory.exists() {
        fs::remove_dir_all(directory).map_err(|_| unavailable("Ibis could not remove its Word certificate files."))?;
    }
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
    home().map(|home| home.join("Library/Containers/com.microsoft.Word/Data/Documents"))
}

/// Word for Mac lists every manifest in this folder as a developer add-in.
#[cfg(target_os = "macos")]
fn sideloaded() -> Option<PathBuf> {
    word_documents().map(|documents| documents.join("wef").join("ibis-word.xml"))
}

#[cfg(target_os = "macos")]
fn word_installed() -> bool {
    let app = "Applications/Microsoft Word.app";
    Path::new("/").join(app).is_dir()
        || home().is_some_and(|home| home.join(app).is_dir())
        || word_documents().is_some_and(|documents| documents.is_dir())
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

#[cfg(target_os = "macos")]
fn install_add_in(manifest: &Path) -> Result<(), Failure> {
    let documents = word_documents()
        .filter(|documents| documents.is_dir())
        .ok_or_else(|| unavailable("Open Word once so it makes its folders, then set up again."))?;
    let folder = documents.join("wef");
    let target = folder.join("ibis-word.xml");
    let trouble = || unavailable("Ibis could not add itself to Word's add-ins folder.");
    fs::create_dir_all(&folder).map_err(|_| trouble())?;
    let xml = fs::read(manifest).map_err(|_| trouble())?;
    ibis_os::atomic_file::AtomicFile::new(&target, &xml)
        .and_then(ibis_os::atomic_file::AtomicFile::replace)
        .map_err(|_| trouble())
}

#[cfg(target_os = "macos")]
fn remove_add_in() -> Result<(), Failure> {
    match sideloaded() {
        Some(path) if path.is_file() => {
            fs::remove_file(path).map_err(|_| unavailable("Ibis could not remove itself from Word's add-ins folder."))
        }
        _ => Ok(()),
    }
}

#[cfg(windows)]
fn system(tool: &str) -> Command {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    Command::new(root.join("System32").join(tool))
}

/// Word for Windows loads each manifest named here as a developer add-in.
#[cfg(windows)]
const DEVELOPER: &str = r"HKCU\Software\Microsoft\Office\16.0\WEF\Developer";

#[cfg(windows)]
fn word_installed() -> bool {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\Winword.exe";
    ["/reg:64", "/reg:32"]
        .iter()
        .any(|view| succeeds(system("reg.exe").args(["query", key, view])))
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
    succeeds(system("reg.exe").args(["query", DEVELOPER, "/v", ADD_IN_ID]))
}

#[cfg(windows)]
fn install_add_in(manifest: &Path) -> Result<(), Failure> {
    let added = succeeds(
        system("reg.exe")
            .args(["add", DEVELOPER, "/v", ADD_IN_ID, "/t", "REG_SZ", "/f", "/d"])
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
    if !add_in_installed() || succeeds(system("reg.exe").args(["delete", DEVELOPER, "/v", ADD_IN_ID, "/f"])) {
        Ok(())
    } else {
        Err(unavailable("Ibis could not remove itself from Word's add-ins."))
    }
}
