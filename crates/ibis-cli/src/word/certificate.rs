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

/// The common name setup gives the certificate, so removal finds every copy.
#[cfg(any(target_os = "macos", windows))]
pub(super) const NAME: &str = "Ibis Word localhost";

/// Makes the certificate, its private key and the manifest in `directory`
/// when they are missing, and returns the manifest's path. A repeat keeps
/// the certificate, so its trust stays.
#[cfg(any(target_os = "macos", windows))]
pub(super) fn ensure(directory: &std::path::Path) -> Result<std::path::PathBuf, crate::Failure> {
    use super::{CERT, KEY, PORT, tls, unavailable};
    use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
    use std::{fs, time::Duration};

    let trouble = || unavailable("Ibis could not save its Word certificate, key and manifest.");
    let parent = directory.parent().ok_or_else(trouble)?;
    fs::create_dir_all(parent).map_err(|_| trouble())?;
    let lock = open_private(&parent.join("word-setup.lock")).map_err(|_| trouble())?;
    lock_within(&lock, Duration::from_secs(3)).map_err(|_| trouble())?;
    if tls(directory).is_err() {
        if directory.exists() {
            // An unreadable or half-made set is replaced whole.
            let aside = parent.join(format!("word-unusable-{}", std::process::id()));
            fs::rename(directory, &aside).map_err(|_| trouble())?;
            let _ = fs::remove_dir_all(&aside);
        }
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
        fs::rename(stage.keep(), directory).map_err(|_| trouble())?;
    }
    tls(directory).map_err(|_| trouble())?;
    let manifest = directory.join("manifest.xml");
    let xml =
        include_str!("../../../../plugins/word/manifest.xml").replace("localhost:37477", &format!("localhost:{PORT}"));
    AtomicFile::new(&manifest, xml.as_bytes())
        .and_then(AtomicFile::replace)
        .map_err(|_| trouble())?;
    drop(lock);
    Ok(manifest)
}
