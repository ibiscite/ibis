use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair, date_time_ymd};

/// A new certificate lasts this long.
const DAYS: i64 = 730;
/// Setup makes a new certificate this long before the old one ends, so the
/// pane never stops on an expired one.
const RENEW_DAYS: i64 = 30;

pub(super) fn generate() -> Result<(String, String), Box<dyn std::error::Error>> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(vec!["localhost".to_owned(), "127.0.0.1".to_owned()])?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Ibis Word localhost");
    let today = jiff::ZonedDateTime::new(jiff::Timestamp::now(), jiff::tz::TimeZone::UTC).date();
    let before = today.checked_sub(jiff::Span::new().days(1))?;
    let after = today.checked_add(jiff::Span::new().days(DAYS))?;
    let utc = |date: jiff::civil::Date| date_time_ymd(date.year().into(), date.month() as u8, date.day() as u8);
    params.not_before = utc(before);
    params.not_after = utc(after);
    params.extended_key_usages.push(ExtendedKeyUsagePurpose::ServerAuth);
    Ok((params.self_signed(&key)?.pem(), key.serialize_pem()))
}

/// Whether the certificate at `path` has ended or ends within `RENEW_DAYS`.
/// One Ibis cannot read is not called ending: loading it decides.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub(super) fn ending(path: &std::path::Path) -> bool {
    let today = jiff::ZonedDateTime::new(jiff::Timestamp::now(), jiff::tz::TimeZone::UTC).date();
    ending_on(path, today)
}

fn ending_on(path: &std::path::Path, today: jiff::civil::Date) -> bool {
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let soon = today.checked_add(jiff::Span::new().days(RENEW_DAYS));
    CertificateDer::from_pem_file(path)
        .ok()
        .and_then(|der| not_after(&der))
        .zip(soon.ok())
        .is_some_and(|(end, soon)| end <= soon)
}

/// The last UTC day of a certificate's validity.
fn not_after(der: &[u8]) -> Option<jiff::civil::Date> {
    let ([], certificate) = x509_parser::parse_x509_certificate(der).ok()? else {
        return None;
    };
    let end = certificate.validity().not_after.to_datetime();
    jiff::civil::Date::new(end.year().try_into().ok()?, end.month() as i8, end.day() as i8).ok()
}

/// The add-in manifest this Ibis serves, for its port and with the key its
/// pane shows.
#[cfg(any(target_os = "macos", windows, test))]
pub(super) fn manifest(directory: &std::path::Path) -> Result<String, crate::Failure> {
    let key = super::pane_key(directory)?;
    Ok(versioned(
        &include_str!("../../../../plugins/word/manifest.xml")
            .replace("localhost:37477", &format!("localhost:{}", super::PORT))
            .replace("/taskpane.html\"", &format!("/taskpane.html?key={key}\"")),
    ))
}

/// Word for Mac keeps an add-in's buttons by its id and version, so a manifest
/// whose content changed under the same version loses them. The last part of
/// the version follows the content.
#[cfg(any(target_os = "macos", windows, test))]
pub(super) fn versioned(manifest: &str) -> String {
    let Some((head, rest)) = manifest.split_once("<Version>") else {
        return manifest.to_owned();
    };
    let Some((version, tail)) = rest.split_once("</Version>") else {
        return manifest.to_owned();
    };
    let Some((release, _)) = version.rsplit_once('.') else {
        return manifest.to_owned();
    };
    // FNV-1a over everything but the version, folded into a part Office accepts.
    let hash = head.bytes().chain(tail.bytes()).fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    let part = (hash ^ (hash >> 16)) & 0xffff;
    format!("{head}<Version>{release}.{part}</Version>{tail}")
}

/// Writes the manifest beside the certificate and returns its path.
#[cfg(any(target_os = "macos", windows))]
pub(super) fn write_manifest(directory: &std::path::Path) -> Result<std::path::PathBuf, crate::Failure> {
    use ibis_os::atomic_file::AtomicFile;
    let path = directory.join("manifest.xml");
    AtomicFile::new(&path, manifest(directory)?.as_bytes())
        .and_then(AtomicFile::replace)
        .map_err(|_| super::unavailable("Ibis could not save its Word add-in manifest."))?;
    Ok(path)
}

/// The common name setup gives the certificate, so removal finds every copy.
#[cfg(any(target_os = "macos", windows))]
pub(super) const NAME: &str = "Ibis Word localhost";

/// Makes the certificate, its private key and the manifest in `directory`
/// when they are missing, or the certificate is ending, and returns the
/// manifest's path. A repeat keeps a current certificate, so its trust stays.
#[cfg(any(target_os = "macos", windows))]
pub(super) fn ensure(directory: &std::path::Path) -> Result<std::path::PathBuf, crate::Failure> {
    use super::{CERT, KEY, tls, unavailable};
    use ibis_os::atomic_file::{FileLock, open_private};
    use std::{fs, time::Duration};

    let trouble = || unavailable("Ibis could not save its Word certificate, key and manifest.");
    let parent = directory.parent().ok_or_else(trouble)?;
    fs::create_dir_all(parent).map_err(|_| trouble())?;
    let lock = open_private(&parent.join("word-setup.lock")).map_err(|_| trouble())?;
    let lock = FileLock::acquire(lock, Duration::from_secs(3)).map_err(|_| trouble())?;
    if tls(directory).is_err() || ending(&directory.join(CERT)) {
        if directory.exists() {
            // An unreadable, half-made or ending set is replaced whole.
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
    let manifest = write_manifest(directory)?;
    drop(lock);
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, pem::PemObject};

    #[test]
    fn renews_word_certificates_through_the_thirtieth_utc_day() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("certificate.pem");
        let key = KeyPair::generate()?;
        // rcgen uses UTCTime through 2049 and GeneralizedTime from 2050.
        for year in [2049, 2050] {
            let today = jiff::civil::Date::new(year, 1, 1)?;
            for (month, day, expected) in [(1, 31, true), (2, 1, false)] {
                let mut params = CertificateParams::new(vec!["localhost".to_owned()])?;
                params.not_before = date_time_ymd(i32::from(year), 1, 1);
                params.not_after = date_time_ymd(i32::from(year), month, day).replace_hour(23)?;
                std::fs::write(&path, params.self_signed(&key)?.pem())?;
                assert_eq!(ending_on(&path, today), expected, "{year}-{month}-{day}");
            }
        }
        Ok(())
    }

    #[test]
    fn missing_or_malformed_word_certificate_is_not_ending() -> std::io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("certificate.pem");
        assert!(!ending(&path));
        std::fs::write(&path, "invalid certificate")?;
        assert!(!ending(&path));
        Ok(())
    }

    #[test]
    fn rejects_malformed_word_certificate_der() -> Result<(), Box<dyn std::error::Error>> {
        let (pem, _) = generate()?;
        let der = CertificateDer::from_pem_slice(pem.as_bytes())?;
        let mut malformed = der.to_vec();
        malformed[0] = 0x31; // A SET tag in place of the certificate's SEQUENCE.
        assert_eq!(not_after(&malformed), None);
        malformed[0] = der[0];
        malformed.push(0);
        assert_eq!(not_after(&malformed), None);
        assert_eq!(not_after(&der[..der.len() - 1]), None);
        Ok(())
    }
}
