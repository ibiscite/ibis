//! Updates for the Windows and Linux apps. The Mac app keeps Sparkle.
//!
//! Each release run publishes a small feed per channel and package on the
//! repository's `updates` branch: the newest build, the release package's
//! address, size and SHA-256. Ibis reads it from GitHub over HTTPS a few
//! times a day while checks are on, and says when a newer build is out.
//! Nothing downloads or installs until the person presses the button.
//!
//! A download is kept only once its size and SHA-256 match the feed. On
//! Windows the new files then go into the app's own folder: each file in
//! use is renamed aside first, which Windows allows, and the old copies are
//! removed on the next start. On Linux the `.deb` goes to the system's
//! installer, which asks for the password and replaces the package.

use crate::events::Subscription;
use ibis_os::sync::MutexExt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::Duration;

use ibis_core::contract::settings::{UpdateChannel, UpdatesRequest, UpdatesResult, UpdatesState};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Where each channel's feeds live: the `updates` branch, read straight
/// from GitHub so the feed and the package come from the same place.
pub const FEEDS: &str = "https://raw.githubusercontent.com/ibiscite/ibis/updates";
const RELEASES: &str = "https://github.com/ibiscite/ibis/releases/download/";
const NOTES: &str = "https://github.com/ibiscite/ibis/releases/tag/";
/// The hosts a feed or package request may go to, redirects included.
const HOSTS: &[&str] = &[
    "raw.githubusercontent.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];
const MAX_FEED: u64 = 64 * 1024;
/// Larger than any Ibis package, small enough that a wrong feed cannot fill a disk.
pub const MAX_PACKAGE: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 4000;
/// How long an automatic check counts as fresh: "a few times a day".
pub const FRESH_SECONDS: u64 = 6 * 60 * 60;
/// The app's own files that a Windows package must hold.
const WINDOWS_FILES: &[&str] = &["IbisPicker.exe", "ibis.exe"];

/// The package this system updates from, or `None` where Sparkle updates
/// the app or there is no package.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    WindowsZip,
    LinuxDeb,
}

impl Package {
    pub const fn here() -> Option<Self> {
        if cfg!(target_os = "windows") {
            Some(Self::WindowsZip)
        } else if cfg!(target_os = "linux") {
            Some(Self::LinuxDeb)
        } else {
            None
        }
    }

    /// The feed's file name in each channel's folder.
    pub const fn feed(self) -> &'static str {
        match self {
            Self::WindowsZip => "windows-x64.json",
            Self::LinuxDeb => "linux-x64.json",
        }
    }

    /// The release asset the feed names.
    pub const fn asset(self) -> &'static str {
        match self {
            Self::WindowsZip => "Ibis-Windows-x64.zip",
            Self::LinuxDeb => "Ibis-Linux-x64.deb",
        }
    }
}

/// The channel this build came from: a Nightly version names itself.
pub fn built_channel() -> UpdateChannel {
    if ibis_core::VERSION.contains("-nightly") {
        UpdateChannel::Nightly
    } else {
        UpdateChannel::Stable
    }
}

const fn channel_id(channel: UpdateChannel) -> &'static str {
    match channel {
        UpdateChannel::Stable => "stable",
        UpdateChannel::Nightly => "nightly",
    }
}

pub fn feed_url(channel: UpdateChannel, package: Package) -> String {
    format!("{FEEDS}/{}/{}", channel_id(channel), package.feed())
}

/// One channel's newest build of one package, as its feed says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    /// The release run's build number; it rises across both channels.
    pub build: u64,
    pub url: String,
    pub sha256: String,
    pub size: u64,
    pub notes: String,
}

#[derive(Debug)]
pub enum Problem {
    /// No answer from GitHub: offline, a proxy, or a timeout.
    Unreachable,
    /// The feed or package is not what Ibis expects; nothing was used.
    Invalid(&'static str),
    /// The download's size or SHA-256 differs from the feed; it was removed.
    Mismatch,
    Io(io::Error),
}

impl From<io::Error> for Problem {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Problem {
    /// The words Settings shows; never an OS error or a path.
    pub fn text(&self) -> String {
        let id = match self {
            Self::Unreachable => "settings-updates-failed",
            Self::Invalid(_) | Self::Mismatch => "settings-updates-damaged",
            Self::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => "settings-updates-folder-locked",
            Self::Io(_) => "settings-updates-io",
        };
        say(id, "")
    }
}

/// Where Last checked puts its time; the shell fills it in.
pub const TIME: &str = "{IBIS_VALUE}";

const PLATFORM: &str = if cfg!(target_os = "windows") {
    "windows"
} else if cfg!(target_os = "linux") {
    "linux"
} else {
    "macos"
};

fn say(id: &str, value: &str) -> String {
    crate::catalogue::say(None, id, &[("value", value), ("platform", PLATFORM)])
}

/// Read a feed: anything unexpected is refused, so a feed can only ever
/// point at an Ibis release package on GitHub.
pub fn read_feed(bytes: &[u8], package: Package) -> Result<Release, Problem> {
    let release: Release = serde_json::from_slice(bytes).map_err(|_| Problem::Invalid("the feed is not JSON"))?;
    let word = |text: &str, extra: &str| {
        !text.is_empty() && text.len() <= 80 && text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    };
    if !word(&release.version, ".-+") {
        return Err(Problem::Invalid("the version is not a version"));
    }
    if release.build == 0 {
        return Err(Problem::Invalid("the build number is missing"));
    }
    let tag = release
        .url
        .strip_prefix(RELEASES)
        .and_then(|rest| rest.strip_suffix(package.asset()))
        .and_then(|rest| rest.strip_suffix('/'))
        .filter(|tag| word(tag, ".-"))
        .ok_or(Problem::Invalid("the package is not an Ibis release on GitHub"))?;
    if release.notes != format!("{NOTES}{tag}") {
        return Err(Problem::Invalid("the notes are not the release's page"));
    }
    if release.sha256.len() != 64
        || !release
            .sha256
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(Problem::Invalid("the SHA-256 is not 64 hex digits"));
    }
    if release.size == 0 || release.size > MAX_PACKAGE {
        return Err(Problem::Invalid("the size is out of range"));
    }
    Ok(release)
}

/// Whether `release` is newer than the build installed. A local build has
/// no build number and is never offered one.
pub fn newer(release: &Release, installed: Option<u64>) -> bool {
    installed.is_some_and(|installed| release.build > installed)
}

/// Write `body` as the package `release` names into `folder`, keeping it
/// only when its size and SHA-256 match. A copy already there and whole is
/// used as it is.
pub fn save(mut body: impl Read, release: &Release, package: Package, folder: &Path) -> Result<PathBuf, Problem> {
    let directory = folder.join(release.build.to_string());
    fs::create_dir_all(&directory)?;
    let target = directory.join(package.asset());
    if verify(&target, release).is_ok() {
        return Ok(target);
    }
    let partial = directory.join(format!("{}.part", package.asset()));
    let written = (|| {
        let mut file = fs::File::create(&partial)?;
        let mut hash = Sha256::new();
        let mut length = 0u64;
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = body.read(&mut buffer).map_err(|_| Problem::Unreachable)?;
            if read == 0 {
                break;
            }
            length += read as u64;
            if length > release.size {
                return Err(Problem::Mismatch);
            }
            hash.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
        }
        file.sync_all()?;
        if length != release.size || ibis_core::contract::hex(&hash.finalize()) != release.sha256 {
            return Err(Problem::Mismatch);
        }
        Ok(())
    })();
    if let Err(problem) = written {
        let _ = fs::remove_file(&partial);
        return Err(problem);
    }
    fs::rename(&partial, &target)?;
    Ok(target)
}

/// Whether the file at `path` is the package `release` names.
pub fn verify(path: &Path, release: &Release) -> Result<(), Problem> {
    let mut file = fs::File::open(path)?;
    if file.metadata()?.len() != release.size {
        return Err(Problem::Mismatch);
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    if ibis_core::contract::hex(&hash.finalize()) == release.sha256 {
        Ok(())
    } else {
        Err(Problem::Mismatch)
    }
}

/// Remove downloads of every build but `keep`.
pub fn tidy_downloads(folder: &Path, keep: Option<u64>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(build) = name.to_str().and_then(|name| name.parse::<u64>().ok()) else {
            continue;
        };
        if Some(build) != keep {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Put the files of a verified Windows package into `app`, the folder the
/// running app was started from. Each file already there is renamed aside
/// as `NAME.old-BUILD` first; if anything fails, every change is put back.
pub fn install_zip(package: &Path, app: &Path, build: u64) -> Result<(), Problem> {
    let staging = app.join(".ibis-update");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    let result = unpack(package, &staging).and_then(|files| {
        if WINDOWS_FILES
            .iter()
            .any(|name| !files.iter().any(|file| file.as_os_str() == *name))
        {
            return Err(Problem::Invalid("the package does not hold the Ibis app"));
        }
        place(&staging, app, &files, build)
    });
    let _ = fs::remove_dir_all(&staging);
    result
}

/// Unpack `package` into `into`, refusing any name that leaves it.
fn unpack(package: &Path, into: &Path) -> Result<Vec<PathBuf>, Problem> {
    let mut archive =
        zip::ZipArchive::new(fs::File::open(package)?).map_err(|_| Problem::Invalid("the package is not a zip"))?;
    if archive.len() > MAX_FILES {
        return Err(Problem::Invalid("the package holds too many files"));
    }
    let mut files = Vec::new();
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| Problem::Invalid("the package is damaged"))?;
        let name = entry
            .enclosed_name()
            .filter(|name| name.components().all(|part| matches!(part, Component::Normal(_))))
            .ok_or(Problem::Invalid("the package names a file outside its folder"))?;
        if entry.is_dir() {
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > 4 * MAX_PACKAGE {
            return Err(Problem::Invalid("the package unpacks too large"));
        }
        let path = into.join(&name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&path)?;
        let size = entry.size();
        io::copy(&mut (&mut entry).take(size), &mut file)?;
        files.push(name);
    }
    Ok(files)
}

fn place(staging: &Path, app: &Path, files: &[PathBuf], build: u64) -> Result<(), Problem> {
    let mut placed: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let result = (|| {
        for name in files {
            let target = app.join(name);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let aside = if target.exists() {
                let aside = aside(&target, build);
                if aside.exists() {
                    fs::remove_file(&aside)?;
                }
                fs::rename(&target, &aside)?;
                Some(aside)
            } else {
                None
            };
            placed.push((target.clone(), aside));
            fs::rename(staging.join(name), &target)?;
        }
        Ok(())
    })();
    if result.is_err() {
        for (target, aside) in placed.into_iter().rev() {
            if let Some(aside) = aside {
                let _ = fs::remove_file(&target);
                let _ = fs::rename(&aside, &target);
            } else {
                let _ = fs::remove_file(&target);
            }
        }
    }
    result
}

fn aside(target: &Path, build: u64) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".old-{build}"));
    target.with_file_name(name)
}

/// Remove the copies an earlier update set aside. A file still in use stays
/// until the next start.
pub fn tidy_install(app: &Path) {
    let Ok(entries) = fs::read_dir(app) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if path.file_name().is_some_and(|name| name != ".ibis-update") {
                tidy_install(&path);
            }
            continue;
        }
        let set_aside = path
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.rsplit_once(".old-"))
            .is_some_and(|(_, build)| !build.is_empty() && build.bytes().all(|byte| byte.is_ascii_digit()));
        if set_aside {
            let _ = fs::remove_file(path);
        }
    }
}

/// What this computer last learned, kept between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub checked_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<UpdateChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Release>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<bool>,
}

/// The folder updates download into and remember in.
pub fn folder() -> Option<PathBuf> {
    crate::identity::cache_dir().map(|cache| cache.join("updates"))
}

pub fn remembered(folder: &Path) -> Memory {
    fs::read(folder.join("state.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn remember(folder: &Path, memory: &Memory) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let text = serde_json::to_vec_pretty(memory).map_err(io::Error::other)?;
    let partial = folder.join("state.json.part");
    fs::write(&partial, text)?;
    fs::rename(partial, folder.join("state.json"))
}

/// The state Settings shows for `memory`, with the version it names.
pub fn state(memory: &Memory, installed: Option<u64>, downloaded: bool) -> (UpdatesState, Option<String>) {
    let offered = memory.release.as_ref().filter(|release| newer(release, installed));
    match (offered, memory.failed == Some(true), memory.checked_at) {
        (_, true, _) => (UpdatesState::Failed, None),
        (Some(release), _, _) if downloaded => (UpdatesState::Ready, Some(release.version.clone())),
        (Some(release), _, _) => (UpdatesState::Available, Some(release.version.clone())),
        (None, false, Some(_)) => (UpdatesState::Checked, None),
        (None, false, None) => (UpdatesState::Never, None),
    }
}

/// Read one URL from GitHub, following redirects only to GitHub's own hosts.
fn get(url: &str, limit_time: Duration) -> Result<ureq::http::Response<ureq::Body>, Problem> {
    let agent = crate::online::http::updates_agent();
    let mut url = url::Url::parse(url).map_err(|_| Problem::Invalid("the address is not a URL"))?;
    for _ in 0..=crate::online::http::REDIRECTS {
        if url.scheme() != "https" || !url.host_str().is_some_and(|host| HOSTS.contains(&host)) {
            return Err(Problem::Invalid("the address is not on GitHub"));
        }
        crate::online::http::offline_in_tests(&url).map_err(|_| Problem::Unreachable)?;
        let response = agent
            .get(url.as_str())
            .config()
            .timeout_global(Some(limit_time))
            .build()
            .call()
            .map_err(|_| Problem::Unreachable)?;
        let status = response.status();
        if status.is_redirection() {
            url = response
                .headers()
                .get("Location")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| url.join(value).ok())
                .ok_or(Problem::Unreachable)?;
            continue;
        }
        if !status.is_success() {
            return Err(Problem::Unreachable);
        }
        return Ok(response);
    }
    Err(Problem::Unreachable)
}

/// The newest release in `channel`, read from GitHub.
pub fn fetch(channel: UpdateChannel, package: Package) -> Result<Release, Problem> {
    let mut response = get(&feed_url(channel, package), Duration::from_secs(10))?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(MAX_FEED)
        .read_to_vec()
        .map_err(|_| Problem::Unreachable)?;
    read_feed(&bytes, package)
}

/// Download `release` into `folder` and check it.
pub fn download(release: &Release, package: Package, folder: &Path) -> Result<PathBuf, Problem> {
    let ready = folder.join(release.build.to_string()).join(package.asset());
    if verify(&ready, release).is_ok() {
        return Ok(ready);
    }
    let mut response = get(&release.url, Duration::from_secs(30 * 60))?;
    let body = response.body_mut().with_config().limit(release.size + 1).reader();
    save(body, release, package, folder)
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// One worker per settings owner, independent of the number of windows.
/// Weak handles never keep an app, editor endpoint or settings owner alive.
#[derive(Default)]
pub(crate) struct Scheduler {
    listeners: Mutex<Vec<Weak<Subscription>>>,
    running: std::sync::OnceLock<mpsc::Sender<()>>,
}

fn manager() -> Option<&'static str> {
    // The MSIX packs the same executables at its root. The manifest
    // travels with them even for a CLI launched outside the app.
    if cfg!(windows)
        && std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("AppxManifest.xml")))
            .is_none_or(|path| path.try_exists().unwrap_or(true))
    {
        return Some("MSIX");
    }
    ibis_core::PACKAGER
}

impl Scheduler {
    pub(crate) fn listen(&self, owner: &Arc<crate::settings::Owner>, changes: &Arc<Subscription>) {
        if Package::here().is_none()
            || manager().is_some()
            || ibis_core::BUILD_STAMP.is_none()
            || crate::settings::test_profile()
        {
            return;
        }
        let mut listeners = self.listeners.recover_lock();
        listeners.retain(|s| s.strong_count() > 0);
        listeners.push(Arc::downgrade(changes));
        self.running.get_or_init(|| {
            let (stop, stopped) = mpsc::channel();
            let owner = Arc::downgrade(owner);
            std::thread::spawn(crate::catalogue::carried(move || {
                let mut delay = Duration::from_secs(120);
                while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(delay) {
                    let Some(owner) = owner.upgrade() else { break };
                    delay = Duration::from_secs(FRESH_SECONDS);
                    if !owner
                        .updates
                        .listeners
                        .recover_lock()
                        .iter()
                        .any(|s| s.strong_count() > 0)
                    {
                        continue;
                    }
                    let result = match answer(UpdatesRequest::Check { now: false }, &owner) {
                        Ok(result) => result,
                        Err(_) => {
                            // Reread policy on this worker after a transient failure.
                            delay = Duration::from_secs(120);
                            result(
                                &Memory::default(),
                                None,
                                true,
                                false,
                                false,
                                built_channel(),
                                Some(Problem::Unreachable),
                            )
                        }
                    };
                    let result = Arc::new(result);
                    for changes in owner.updates.listeners.recover_lock().iter().filter_map(Weak::upgrade) {
                        changes.view(ibis_core::contract::events::Event::Update { result: result.clone() });
                    }
                }
            }));
            stop
        });
    }
}

/// Answer the app's updater request. Settings stores whether checks are on
/// and the channel; the cache folder remembers what the last check found.
pub fn answer(
    request: UpdatesRequest,
    owner: &crate::settings::Owner,
) -> Result<UpdatesResult, ibis_core::contract::EngineError> {
    use ibis_core::contract::ErrorCode;
    let saved = |owner: &crate::settings::Owner| {
        owner
            .read()
            .cites()
            .map(|settings| settings.device.clone())
            .map_err(crate::settings::SettingsError::code)
    };
    let change = |edit: &dyn Fn(&mut crate::settings::Settings)| {
        owner
            .change(|settings| {
                edit(settings);
                Ok::<_, crate::settings::SettingsError>(())
            })
            .map(drop)
            .map_err(|error| error.code())
    };
    match &request {
        UpdatesRequest::SetChecks { on } => change(&|settings| settings.device.update_checks = Some(*on))?,
        UpdatesRequest::SetChannel { channel } => change(&|settings| {
            settings.device.update_channel = (*channel != built_channel()).then_some(*channel);
        })?,
        _ => {}
    }
    let device = saved(owner)?;
    // A test profile checks only when a test asks.
    let checks = device.update_checks.unwrap_or(!crate::settings::test_profile());
    let channel = device.update_channel.unwrap_or_else(built_channel);
    if let Some(manager) = manager() {
        return Ok(managed(manager, checks, channel));
    }
    // Review captures exercise the real check offline, including on an unstamped
    // development build. Installing still requires a build stamp.
    let installed = ibis_core::BUILD_STAMP.or_else(|| {
        (matches!(request, UpdatesRequest::Read {} | UpdatesRequest::Check { .. })
            && std::env::var_os("IBIS_TEST_PROFILE").is_some_and(|profile| profile == "shots"))
        .then_some(0)
    });
    let (Some(package), Some(folder), Some(installed)) = (Package::here(), folder(), installed) else {
        return Ok(result(&Memory::default(), None, false, false, checks, channel, None));
    };
    let mut memory = remembered(&folder);
    if memory.channel.is_some_and(|seen| seen != channel) {
        // What the other channel offered is not this one's.
        memory = Memory::default();
    }
    let fresh = memory
        .checked_at
        .is_some_and(|at| now().saturating_sub(at) < FRESH_SECONDS);
    let check = match request {
        UpdatesRequest::Check { now } => now || checks && !fresh,
        UpdatesRequest::SetChannel { .. } => checks,
        UpdatesRequest::Install {} => memory.release.is_none(),
        _ => false,
    };
    let mut problem = None;
    if check {
        match fetch(channel, package) {
            Ok(release) => {
                memory.release = Some(release);
                memory.failed = None;
            }
            Err(error) => {
                memory.failed = Some(true);
                problem = Some(error);
            }
        }
        memory.checked_at = Some(now());
        memory.channel = Some(channel);
        if let Err(error) = remember(&folder, &memory) {
            problem = Some(Problem::Io(error));
        }
    }
    let offered = memory.release.clone().filter(|release| newer(release, Some(installed)));
    tidy_downloads(&folder, offered.as_ref().map(|release| release.build));
    if package == Package::WindowsZip && !matches!(request, UpdatesRequest::Install {}) {
        // The copies the last update set aside, once nothing runs them.
        if let Some(app) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
            tidy_install(app);
        }
    }
    let ready = offered.as_ref().and_then(|release| {
        let file = folder.join(release.build.to_string()).join(package.asset());
        verify(&file, release).is_ok().then_some(file)
    });
    if !matches!(request, UpdatesRequest::Install {}) {
        return Ok(result(&memory, Some(installed), true, false, checks, channel, problem).with_file(ready));
    }
    if problem.is_some() {
        return Ok(result(&memory, Some(installed), true, false, checks, channel, problem));
    }
    let release = offered.ok_or(ErrorCode::NotFound)?;
    let outcome = download(&release, package, &folder).and_then(|file| match package {
        Package::LinuxDeb => Ok((file, false)),
        Package::WindowsZip => {
            let app = std::env::current_exe()?
                .parent()
                .map(Path::to_path_buf)
                .filter(|app| app.join(WINDOWS_FILES[0]).is_file())
                .ok_or(Problem::Invalid("Ibis is not running from its own folder"))?;
            install_zip(&file, &app, installed).map(|()| (file, true))
        }
    });
    Ok(match outcome {
        Ok((file, restart)) => {
            result(&memory, Some(installed), true, restart, checks, channel, None).with_file(Some(file))
        }
        Err(error) => result(&memory, Some(installed), true, false, checks, channel, Some(error)).with_file(ready),
    })
}

fn result(
    memory: &Memory,
    installed: Option<u64>,
    available: bool,
    restart: bool,
    checks: bool,
    channel: UpdateChannel,
    problem: Option<Problem>,
) -> UpdatesResult {
    let (state, version) = if problem.is_some() {
        (UpdatesState::Failed, None)
    } else {
        state(memory, installed, restart)
    };
    // The shell puts the time of the last check where Checked says.
    let value = version.clone().unwrap_or_else(|| TIME.to_owned());
    let id = match state {
        UpdatesState::Never => "settings-updates-never",
        UpdatesState::Checked => "settings-updates-checked",
        UpdatesState::Available => "settings-updates-available",
        UpdatesState::Failed => "settings-updates-failed",
        UpdatesState::Ready => "settings-updates-ready",
    };
    let text = problem.map_or_else(|| say(id, &value), |problem| problem.text());
    let menu_label = version
        .as_deref()
        .filter(|_| matches!(state, UpdatesState::Available | UpdatesState::Ready))
        .map(|version| say("app-tray-update-ready", version));
    UpdatesResult {
        available,
        state,
        version,
        text,
        checked_at: memory.checked_at,
        notes: memory
            .release
            .as_ref()
            .filter(|release| newer(release, installed))
            .map(|release| release.notes.clone()),
        file: None,
        restart,
        checks,
        channel,
        managed_by: None,
        menu_label,
    }
}

/// A copy a package manager installed: it never checks GitHub or offers a
/// download, and says what updates it instead.
fn managed(manager: &str, checks: bool, channel: UpdateChannel) -> UpdatesResult {
    UpdatesResult {
        text: say("settings-updates-managed", manager),
        managed_by: Some(manager.to_owned()),
        ..result(&Memory::default(), None, false, false, checks, channel, None)
    }
}

trait WithFile {
    fn with_file(self, file: Option<PathBuf>) -> Self;
}

impl WithFile for UpdatesResult {
    /// A checked download is Ready; Linux opens it in the system installer.
    fn with_file(mut self, file: Option<PathBuf>) -> Self {
        if let Some(file) = file
            && matches!(self.state, UpdatesState::Available | UpdatesState::Ready)
        {
            self.state = UpdatesState::Ready;
            if let Some(version) = &self.version {
                self.text = say("settings-updates-ready", version);
            }
            self.file = Some(file.display().to_string());
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packaged_copy_names_its_package_manager_and_offers_nothing() {
        let result = managed("Nix", true, UpdateChannel::Stable);
        assert!(!result.available);
        assert_eq!(result.managed_by.as_deref(), Some("Nix"));
        assert!(result.text.contains("Nix"), "{}", result.text);
        assert!(result.version.is_none() && result.file.is_none() && result.notes.is_none());
    }

    fn release(body: &[u8], package: Package) -> Release {
        Release {
            version: "0.4.1".into(),
            build: 20_270_101_120_000,
            url: format!("{RELEASES}v0.4.1/{}", package.asset()),
            sha256: ibis_core::contract::hex(&Sha256::digest(body)),
            size: body.len() as u64,
            notes: format!("{NOTES}v0.4.1"),
        }
    }

    #[test]
    fn a_feed_can_only_name_an_ibis_package_on_github() {
        let good = release(b"package", Package::LinuxDeb);
        let text = |release: &Release| serde_json::to_vec(release).unwrap();
        assert_eq!(read_feed(&text(&good), Package::LinuxDeb).unwrap(), good);
        // The Windows feed must name the Windows package.
        assert!(read_feed(&text(&good), Package::WindowsZip).is_err());
        for broken in [
            Release {
                url: "https://example.org/v0.4.1/Ibis-Linux-x64.deb".into(),
                ..good.clone()
            },
            Release {
                url: format!("{RELEASES}../../evil/Ibis-Linux-x64.deb"),
                ..good.clone()
            },
            Release {
                notes: "https://example.org".into(),
                ..good.clone()
            },
            Release {
                sha256: "ABC".into(),
                ..good.clone()
            },
            Release {
                size: MAX_PACKAGE + 1,
                ..good.clone()
            },
            Release {
                version: "0.4.1; rm".into(),
                ..good.clone()
            },
            Release {
                build: 0,
                ..good.clone()
            },
        ] {
            assert!(read_feed(&text(&broken), Package::LinuxDeb).is_err(), "{broken:?}");
        }
        assert!(read_feed(b"<html>", Package::LinuxDeb).is_err());
    }

    #[test]
    fn only_a_newer_release_build_is_offered() {
        let offered = release(b"x", Package::LinuxDeb);
        assert!(newer(&offered, Some(offered.build - 1)));
        assert!(!newer(&offered, Some(offered.build)));
        assert!(!newer(&offered, None), "a local build is never offered an update");
    }

    #[test]
    fn a_download_is_kept_only_when_its_size_and_hash_match() {
        let folder = tempfile::tempdir().unwrap();
        let body = b"the new package";
        let good = release(body, Package::LinuxDeb);
        let saved = save(&body[..], &good, Package::LinuxDeb, folder.path()).unwrap();
        assert_eq!(fs::read(&saved).unwrap(), body);
        // Once whole, it is used again without reading anything.
        assert_eq!(
            save(io::empty(), &good, Package::LinuxDeb, folder.path()).unwrap(),
            saved
        );
        let other = Release {
            build: good.build + 1,
            ..good.clone()
        };
        for wrong in [&b"the new packagX"[..], b"short", b"the new package and more"] {
            assert!(matches!(
                save(wrong, &other, Package::LinuxDeb, folder.path()),
                Err(Problem::Mismatch)
            ));
        }
        let directory = folder.path().join(other.build.to_string());
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 0, "nothing partial is left");
        tidy_downloads(folder.path(), Some(other.build));
        assert!(!saved.exists());
    }

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = io::Cursor::new(Vec::new());
        let mut writer = zip::ZipWriter::new(&mut bytes);
        for (name, body) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            writer.write_all(body).unwrap();
        }
        writer.finish().unwrap();
        bytes.into_inner()
    }

    #[test]
    fn a_windows_update_swaps_files_in_and_sets_the_old_ones_aside() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("Ibis");
        fs::create_dir_all(app.join("Assets")).unwrap();
        for (name, body) in [
            ("IbisPicker.exe", "old picker"),
            ("ibis.exe", "old engine"),
            ("Assets/logo.png", "old"),
        ] {
            fs::write(app.join(name), body).unwrap();
        }
        let package = root.path().join("Ibis-Windows-x64.zip");
        fs::write(
            &package,
            zip(&[
                ("IbisPicker.exe", b"new picker"),
                ("ibis.exe", b"new engine"),
                ("Assets/logo.png", b"new"),
                ("NOTICE.md", b"notice"),
            ]),
        )
        .unwrap();
        install_zip(&package, &app, 7).unwrap();
        assert_eq!(fs::read_to_string(app.join("IbisPicker.exe")).unwrap(), "new picker");
        assert_eq!(fs::read_to_string(app.join("Assets/logo.png")).unwrap(), "new");
        assert_eq!(fs::read_to_string(app.join("ibis.exe.old-7")).unwrap(), "old engine");
        assert!(!app.join(".ibis-update").exists());
        tidy_install(&app);
        assert!(!app.join("ibis.exe.old-7").exists());
        assert!(!app.join("Assets/logo.png.old-7").exists());
        assert!(app.join("NOTICE.md").exists());
    }

    #[test]
    fn a_package_without_the_app_or_with_escaping_names_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("Ibis");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("IbisPicker.exe"), "old").unwrap();
        let package = root.path().join("update.zip");
        for files in [
            &[("IbisPicker.exe", &b"new"[..])][..],
            &[
                ("IbisPicker.exe", &b"new"[..]),
                ("ibis.exe", b"new"),
                ("../escape.txt", b"x"),
            ][..],
        ] {
            fs::write(&package, zip(files)).unwrap();
            assert!(install_zip(&package, &app, 1).is_err());
            assert_eq!(fs::read_to_string(app.join("IbisPicker.exe")).unwrap(), "old");
            assert!(!root.path().join("escape.txt").exists());
            assert_eq!(fs::read_dir(&app).unwrap().count(), 1);
        }
    }

    #[test]
    fn settings_shows_what_the_last_check_found() {
        let found = release(b"x", Package::WindowsZip);
        let memory = |release: Option<Release>, failed| Memory {
            checked_at: Some(1),
            channel: None,
            release,
            failed,
        };
        assert_eq!(state(&Memory::default(), Some(1), false).0, UpdatesState::Never);
        assert_eq!(state(&memory(None, None), Some(1), false).0, UpdatesState::Checked);
        assert_eq!(state(&memory(None, Some(true)), Some(1), false).0, UpdatesState::Failed);
        assert_eq!(
            state(&memory(Some(found.clone()), None), Some(1), false),
            (UpdatesState::Available, Some("0.4.1".into()))
        );
        assert_eq!(
            state(&memory(Some(found.clone()), None), Some(1), true).0,
            UpdatesState::Ready
        );
        // A failed install must never hand the cached package back for launch.
        let failed = result(
            &memory(Some(found.clone()), None),
            Some(1),
            true,
            false,
            true,
            UpdateChannel::Stable,
            Some(Problem::Mismatch),
        )
        .with_file(Some("invented.deb".into()));
        assert_eq!(failed.state, UpdatesState::Failed);
        assert!(failed.file.is_none() && failed.menu_label.is_none());
        // Once installed, the same release is no longer offered.
        assert_eq!(
            state(&memory(Some(found.clone()), None), Some(found.build), false).0,
            UpdatesState::Checked
        );
        // The tray offers the newer version only while one waits.
        let offered =
            |memory: &Memory| result(memory, Some(1), true, false, true, UpdateChannel::Stable, None).menu_label;
        assert_eq!(
            offered(&memory(Some(found.clone()), None)).as_deref(),
            Some("Update to Ibis 0.4.1…")
        );
        assert_eq!(offered(&memory(None, None)), None);
        let folder = tempfile::tempdir().unwrap();
        remember(folder.path(), &memory(Some(found), None)).unwrap();
        assert_eq!(remembered(folder.path()).release.unwrap().version, "0.4.1");
    }
}
