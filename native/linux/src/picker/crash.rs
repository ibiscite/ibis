//! Only the local daemon report described in ibis-cli/src/crash.rs.
//! Never read a journal, a core dump or a panic message.
use std::fs::{self, Metadata};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

pub(super) struct Report {
    path: PathBuf,
    offered: Metadata,
}

impl Report {
    pub fn latest() -> Option<Self> {
        if ibis_os::paths::test_profile() || !ibis_os::own::may_touch() {
            return None;
        }
        let dir = ibis_os::paths::config_dir()?.join("com.ibiscite.ibis/crash");
        if !dir.symlink_metadata().ok()?.is_dir() {
            return None;
        }
        fs::read_dir(dir)
            .ok()?
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_str()?;
                let (stamp, pid) = name.strip_prefix("panic-")?.strip_suffix(".txt")?.split_once('-')?;
                stamp.parse::<u64>().ok()?;
                pid.parse::<u32>().ok()?;
                let offered = path.symlink_metadata().ok()?;
                (offered.is_file() && offered.nlink() == 1 && (1..=65536).contains(&offered.len()))
                    .then_some(Self { path, offered })
            })
            .max_by_key(|r| (r.offered.mtime(), r.offered.mtime_nsec()))
    }

    pub fn written(&self) -> u64 {
        self.offered.mtime().try_into().unwrap_or_default()
    }

    pub fn read(&self, written: u64) -> Option<String> {
        if self.written() != written {
            return None;
        }
        let file = ibis_os::paths::open_private_file(&self.path).ok()?;
        let identity = |m: &Metadata| (m.dev(), m.ino(), m.ctime(), m.ctime_nsec(), m.len());
        if identity(&file.metadata().ok()?) != identity(&self.offered) {
            return None;
        }
        let mut text = String::new();
        (&file).take(65537).read_to_string(&mut text).ok()?;
        (identity(&file.metadata().ok()?) == identity(&self.offered) && diagnostic(&text)).then_some(text)
    }
}

fn diagnostic(text: &str) -> bool {
    let mut lines = text.lines();
    if lines.next() != Some("Ibis daemon panic") {
        return false;
    }
    for (key, punctuation) in [
        ("version: ", ".-+"),
        ("system: ", "-_"),
        ("time: ", "-:+."),
        ("thread: ", "-_"),
    ] {
        let Some(value) = lines.next().and_then(|line| line.strip_prefix(key)) else {
            return false;
        };
        if value.is_empty()
            || !value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || punctuation.contains(c))
        {
            return false;
        }
    }
    let Some(place) = lines.next().and_then(|line| line.strip_prefix("location: ")) else {
        return false;
    };
    lines.next().is_none()
        && (place == "unknown"
            || place.rsplit_once(':').is_some_and(|(file, line)| {
                line.parse::<u32>().is_ok()
                    && file.ends_with(".rs")
                    && (!file.contains('/') || file.starts_with("crates/"))
                    && !file.contains("..")
                    && file.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
            }))
}

#[test]
fn only_the_daemon_fields_and_source_location_can_be_copied() {
    let report = "Ibis daemon panic\nversion: 1.0\nsystem: linux-x86_64\ntime: 2026-01-02T00:00:00Z\nthread: ibis-connection\nlocation: crates/ibis-cli/src/daemon.rs:82\n";
    assert!(diagnostic(report));
    assert!(!diagnostic(&format!("{report}Draft on tide clocks")));
    assert!(!diagnostic(&report.replace("crates/", "/home/invented/")));
    assert!(!diagnostic(&report.replace("ibis-connection", "Lanterns.bib")));
}
