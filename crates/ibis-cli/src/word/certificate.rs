use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair, date_time_ymd};

pub(super) fn generate() -> Result<(String, String), Box<dyn std::error::Error>> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(vec!["localhost".to_owned(), "127.0.0.1".to_owned()])?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Ibis Word localhost");
    let today = jiff::ZonedDateTime::new(jiff::Timestamp::now(), jiff::tz::TimeZone::UTC).date();
    let before = today.checked_sub(jiff::Span::new().days(1))?;
    let after = today.checked_add(jiff::Span::new().days(730))?;
    let utc = |date: jiff::civil::Date| date_time_ymd(date.year().into(), date.month() as u8, date.day() as u8);
    params.not_before = utc(before);
    params.not_after = utc(after);
    params.extended_key_usages.push(ExtendedKeyUsagePurpose::ServerAuth);
    Ok((params.self_signed(&key)?.pem(), key.serialize_pem()))
}

#[cfg(any(target_os = "macos", windows))]
pub(super) fn setup(
    directory: &std::path::Path,
    trust: bool,
    output: &mut impl std::io::Write,
) -> Result<(), crate::Failure> {
    use super::{CERT, KEY, PORT, tls, unavailable};
    use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
    use std::{fs, process::Command, time::Duration};

    let trouble = || unavailable("Ibis could not save its Word certificate, key and manifest.");
    let parent = directory.parent().ok_or_else(trouble)?;
    fs::create_dir_all(parent).map_err(|_| trouble())?;
    let lock = open_private(&parent.join("word-setup.lock")).map_err(|_| trouble())?;
    lock_within(&lock, Duration::from_secs(3)).map_err(|_| trouble())?;
    let cert = directory.join(CERT);
    if !cert.exists() {
        let stage = tempfile::tempdir_in(parent).map_err(|_| trouble())?;
        let (cert_pem, key_pem) = generate().map_err(|_| trouble())?;
        let key_path = stage.path().join(KEY);
        #[cfg(unix)]
        let mut key = ibis_os::atomic_file::create_private(&key_path).map_err(|_| trouble())?;
        #[cfg(windows)]
        let mut key = crate::daemon::create_user_file(&key_path).map_err(|_| trouble())?;
        use std::io::Write as _;
        key.write_all(key_pem.as_bytes())
            .and_then(|()| key.sync_all())
            .map_err(|_| trouble())?;
        drop(key);
        fs::write(stage.path().join(CERT), cert_pem).map_err(|_| trouble())?;
        fs::rename(stage.path(), directory).map_err(|_| trouble())?;
    }
    tls(directory).map_err(|_| trouble())?;
    let manifest = directory.join("manifest.xml");
    let xml =
        include_str!("../../../../plugins/word/manifest.xml").replace("localhost:37477", &format!("localhost:{PORT}"));
    AtomicFile::new(&manifest, xml.as_bytes())
        .and_then(AtomicFile::replace)
        .map_err(|_| trouble())?;
    writeln!(output, "Sideload this manifest in Word: {}", manifest.display()).map_err(|_| trouble())?;

    #[cfg(target_os = "macos")]
    let (mut command, printed) = {
        let login = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| unavailable("Ibis could not find your login keychain."))?
            .join("Library/Keychains/login.keychain-db");
        let mut command = Command::new("/usr/bin/security");
        command
            .args(["add-trusted-cert", "-r", "trustRoot", "-k"])
            .arg(login)
            .arg(&cert);
        let printed = format!(
            "security add-trusted-cert -r trustRoot -k ~/Library/Keychains/login.keychain-db {}",
            crate::human::quoted(&cert.to_string_lossy())
        );
        (command, printed)
    };
    #[cfg(windows)]
    let (mut command, printed) = {
        let system = std::env::var_os("SystemRoot")
            .map(std::path::PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| unavailable("Ibis could not find the Windows system folder."))?;
        let mut command = Command::new(system.join("System32/certutil.exe"));
        command.args(["-user", "-addstore", "Root"]).arg(&cert);
        let printed = format!("certutil -user -addstore Root \"{}\"", cert.display());
        (command, printed)
    };
    writeln!(output, "{printed}")
        .and_then(|()| output.flush())
        .map_err(|_| trouble())?;
    drop(lock);
    if trust && !command.status().is_ok_and(|status| status.success()) {
        return Err(unavailable("The system did not trust the Ibis Word certificate."));
    }
    Ok(())
}
