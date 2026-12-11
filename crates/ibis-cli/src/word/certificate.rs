use rcgen::{CertificateParams, ExtendedKeyUsagePurpose, KeyPair, date_time_ymd};

/// A new certificate lasts this long.
const DAYS: i64 = 730;
/// Setup makes a new certificate this long before the old one ends, so the
/// pane never stops on an expired one.
const RENEW_DAYS: i64 = 30;

pub(super) fn generate() -> Result<(String, String), Box<dyn std::error::Error>> {
    generate_for(DAYS)
}

pub(super) fn generate_for(days: i64) -> Result<(String, String), Box<dyn std::error::Error>> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(vec!["localhost".to_owned(), "127.0.0.1".to_owned()])?;
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "Ibis Word localhost");
    let today = jiff::ZonedDateTime::new(jiff::Timestamp::now(), jiff::tz::TimeZone::UTC).date();
    let before = today.checked_sub(jiff::Span::new().days(1))?;
    let after = today.checked_add(jiff::Span::new().days(days))?;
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
    use rustls::pki_types::{CertificateDer, pem::PemObject};
    let today = jiff::ZonedDateTime::new(jiff::Timestamp::now(), jiff::tz::TimeZone::UTC).date();
    let soon = today.checked_add(jiff::Span::new().days(RENEW_DAYS));
    CertificateDer::from_pem_file(path)
        .ok()
        .and_then(|der| not_after(&der))
        .zip(soon.ok())
        .is_some_and(|(end, soon)| end <= soon)
}

/// The last day of a certificate's validity, from its DER: tbsCertificate
/// holds an optional version, the serial, the signature, the issuer, then
/// the validity's notBefore and notAfter.
fn not_after(der: &[u8]) -> Option<jiff::civil::Date> {
    let (_, certificate, _) = element(der)?;
    let (_, tbs, _) = element(certificate)?;
    let (tag, _, after_version) = element(tbs)?;
    let mut fields = if tag == 0xa0 { after_version } else { tbs };
    for _ in 0..3 {
        fields = element(fields)?.2;
    }
    let (_, validity, _) = element(fields)?;
    let (tag, time, _) = element(element(validity)?.2)?;
    let text = std::str::from_utf8(time).ok()?;
    let (year, rest) = match tag {
        // UTCTime: a two-digit year, 50 to 99 in the 1900s.
        0x17 => {
            let year: i16 = text.get(..2)?.parse().ok()?;
            (if year < 50 { 2000 + year } else { 1900 + year }, text.get(2..)?)
        }
        // GeneralizedTime: the whole year.
        0x18 => (text.get(..4)?.parse().ok()?, text.get(4..)?),
        _ => return None,
    };
    jiff::civil::Date::new(year, rest.get(..2)?.parse().ok()?, rest.get(2..4)?.parse().ok()?).ok()
}

/// One DER element: its tag, its contents and what follows it.
fn element(der: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = der.split_first()?;
    let (&first, mut rest) = rest.split_first()?;
    let length = if first < 0x80 {
        usize::from(first)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let (bytes, after) = rest.split_at(count);
        rest = after;
        bytes.iter().fold(0, |length, &byte| length << 8 | usize::from(byte))
    };
    (rest.len() >= length).then(|| (tag, &rest[..length], &rest[length..]))
}

/// The add-in manifest this Ibis serves, for its port.
#[cfg(any(target_os = "macos", windows))]
pub(super) fn manifest() -> String {
    versioned(
        &include_str!("../../../../plugins/word/manifest.xml")
            .replace("localhost:37477", &format!("localhost:{}", super::PORT)),
    )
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
    AtomicFile::new(&path, manifest().as_bytes())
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
    use ibis_os::atomic_file::{lock_within, open_private};
    use std::{fs, time::Duration};

    let trouble = || unavailable("Ibis could not save its Word certificate, key and manifest.");
    let parent = directory.parent().ok_or_else(trouble)?;
    fs::create_dir_all(parent).map_err(|_| trouble())?;
    let lock = open_private(&parent.join("word-setup.lock")).map_err(|_| trouble())?;
    lock_within(&lock, Duration::from_secs(3)).map_err(|_| trouble())?;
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
