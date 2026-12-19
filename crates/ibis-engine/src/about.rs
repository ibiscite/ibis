use ibis_core::contract::settings::{SettingsLicence, SettingsLicencesRequest, SettingsLicencesResult};
use ibis_core::contract::{EngineError, ErrorCode};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const BUILD_COMMIT: Option<&str> = {
    let commit = env!("IBIS_BUILD_COMMIT");
    if commit.is_empty() { None } else { Some(commit) }
};
pub const WEBSITE: &str = "https://ibiscite.org";
pub const SOURCE: &str = env!("CARGO_PKG_REPOSITORY");
pub const PROBLEM_FORM: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new?template=bug_report.yml");
pub const IDEA_FORM: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues/new?template=feature_request.yml");
pub const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
pub const CHANGELOG: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
pub const PRIVACY: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/PRIVACY.md");
pub const TRADEMARKS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/TRADEMARKS.md");
pub const LICENCE: &str = env!("CARGO_PKG_LICENSE");

/// The new-issue page for a problem or an idea, filled with this build's
/// version and the system it runs on, and nothing else.
pub fn feedback(
    kind: ibis_core::contract::diagnostics::FeedbackKind,
    os_version: Option<&str>,
) -> ibis_core::contract::diagnostics::FeedbackLink {
    let system = system_line(os_version);
    ibis_core::contract::diagnostics::FeedbackLink {
        url: ibis_core::contract::diagnostics::feedback_url(SOURCE, kind, ibis_core::VERSION, &system),
    }
}

/// The system as a bug report names it, such as `macOS 26.1` or
/// `Ubuntu 26.04 LTS (GNOME, wayland)`. Read here when the engine can;
/// `shell` is the version a shell read, used when it cannot (Windows).
pub fn system_line(shell: Option<&str>) -> String {
    let named = |name: &str, version: Option<&str>| match version.map(str::trim).filter(|version| !version.is_empty()) {
        Some(version) => format!("{name} {version}"),
        None => name.to_owned(),
    };
    match crate::SYSTEM {
        ibis_core::destination::System::Macos => {
            let version = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist")
                .ok()
                .and_then(|plist| plist_string(&plist, "ProductVersion"));
            named("macOS", version.as_deref().or(shell))
        }
        ibis_core::destination::System::Windows => named("Windows", shell),
        _ => {
            let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
            let mut line = os_release(&release, "PRETTY_NAME").unwrap_or_else(|| named("Linux", shell));
            let desktop = std::env::var("XDG_CURRENT_DESKTOP")
                .ok()
                .filter(|value| !value.is_empty());
            let session = std::env::var("XDG_SESSION_TYPE").ok().filter(|value| !value.is_empty());
            let session: Vec<String> = desktop.into_iter().chain(session).collect();
            if !session.is_empty() {
                line = format!("{line} ({})", session.join(", "));
            }
            line
        }
    }
}

/// A value from `/etc/os-release`, unquoted.
fn os_release(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim() == key)
        .map(|(_, value)| value.trim().trim_matches('"').trim_matches('\'').to_owned())
        .filter(|value| !value.is_empty())
}

/// A `<string>` that follows `<key>name</key>` in a property list.
fn plist_string(plist: &str, key: &str) -> Option<String> {
    let after = plist.split_once(&format!("<key>{key}</key>"))?.1;
    let value = after.split_once("<string>")?.1.split_once("</string>")?.0.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

pub(crate) struct Build {
    pub label: String,
    pub channel: String,
    pub number: Option<String>,
}

pub(crate) fn build() -> Build {
    let word = |id: &str, args: &[(&str, &str)]| crate::catalogue::text(id, None, args).unwrap_or_default();
    let version = ibis_core::VERSION;
    let nightly = version.split_once("-nightly.");
    let channel = word(
        if nightly.is_some() {
            "settings-about-nightly"
        } else if option_env!("IBIS_VERSION").is_some() {
            "settings-about-stable"
        } else {
            "settings-about-development"
        },
        &[],
    );
    let number = nightly.map(|(_, build)| build.split('+').next().unwrap_or(build).to_owned());
    let mut lines = vec![word(
        "settings-about-version-line",
        &[("version", version), ("channel", channel.as_str())],
    )];
    if let Some(number) = &number {
        lines.push(word("settings-about-build", &[("build", number.as_str())]));
    }
    if let Some(commit) = BUILD_COMMIT {
        lines.push(word("settings-about-commit", &[("commit", commit)]));
    }
    Build {
        label: lines.join("\n"),
        channel,
        number,
    }
}

#[derive(Deserialize)]
struct Inventory {
    components: Vec<Component>,
    texts: Vec<String>,
}

#[derive(Deserialize)]
struct Component {
    #[serde(flatten)]
    info: SettingsLicence,
    texts: Vec<usize>,
}

#[derive(Deserialize)]
struct NativeComponent {
    #[serde(flatten)]
    info: SettingsLicence,
    files: Vec<PathBuf>,
}

fn native_notices() -> Option<PathBuf> {
    let binary = std::env::current_exe().ok()?;
    let directory = binary.parent()?;
    if cfg!(target_os = "macos") && directory.ends_with("Contents/MacOS") {
        Some(directory.parent()?.join("Resources/notices"))
    } else {
        Some(directory.join("notices"))
    }
}

fn native_licences() -> Option<(PathBuf, Vec<NativeComponent>)> {
    let directory = native_notices()?.canonicalize().ok()?;
    let bytes = crate::settings::read_regular_bytes(&directory.join("native-licences.json")).ok()?;
    let mut components: Vec<NativeComponent> = serde_json::from_slice(&bytes).ok()?;
    for component in &mut components {
        component.info.id.insert_str(0, "native/");
        if component.info.expression.is_empty() {
            component.info.expression =
                crate::catalogue::text("settings-licence-see-notices", None, &[]).unwrap_or_default();
        }
    }
    Some((directory, components))
}

fn notice_text(directory: &Path, file: &Path) -> Option<String> {
    if !file
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let path = directory.join(file).canonicalize().ok()?;
    if !path.starts_with(directory) {
        return None;
    }
    let bytes = crate::settings::read_regular_bytes(&path).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn licences(request: SettingsLicencesRequest) -> Result<SettingsLicencesResult, EngineError> {
    static INVENTORY: OnceLock<Option<Inventory>> = OnceLock::new();
    if matches!(request, SettingsLicencesRequest::Project {}) {
        return Ok(SettingsLicencesResult {
            components: Vec::new(),
            text: Some(include_str!("../../../LICENSE").to_owned()),
        });
    }
    let inventory = INVENTORY
        .get_or_init(|| serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/open-source-licences.json"))).ok())
        .as_ref()
        .ok_or(ErrorCode::Internal)?;
    let native = native_licences();
    if let SettingsLicencesRequest::View { component } = request {
        if let Some((directory, components)) = &native
            && let Some(entry) = components.iter().find(|entry| entry.info.id == component)
        {
            let mut text = entry.info.expression.clone();
            for contents in entry
                .files
                .iter()
                .take(8)
                .filter_map(|file| notice_text(directory, file))
            {
                text.push_str("\n\n");
                text.push_str(&contents);
            }
            return Ok(SettingsLicencesResult {
                components: vec![entry.info.clone()],
                text: Some(text),
            });
        }
        let entry = inventory
            .components
            .iter()
            .find(|entry| entry.info.id == component)
            .ok_or(ErrorCode::NotFound)?;
        let texts = entry
            .texts
            .iter()
            .filter_map(|&id| inventory.texts.get(id).map(String::as_str))
            .collect::<Vec<_>>();
        return Ok(SettingsLicencesResult {
            components: vec![entry.info.clone()],
            text: Some(
                std::iter::once(entry.info.expression.as_str())
                    .chain(texts)
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        });
    }
    Ok(SettingsLicencesResult {
        components: inventory
            .components
            .iter()
            .map(|entry| entry.info.clone())
            .chain(
                native
                    .into_iter()
                    .flat_map(|(_, entries)| entries.into_iter().map(|entry| entry.info)),
            )
            .collect(),
        text: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_line_reads_os_release_and_plist_values() {
        let release = "NAME=\"Ubuntu\"\nPRETTY_NAME=\"Ubuntu 26.04 LTS\"\nID=ubuntu\n";
        assert_eq!(os_release(release, "PRETTY_NAME").as_deref(), Some("Ubuntu 26.04 LTS"));
        assert_eq!(os_release(release, "ID").as_deref(), Some("ubuntu"));
        assert_eq!(os_release(release, "VERSION_ID"), None);
        let plist = "<dict>\n\t<key>ProductName</key>\n\t<string>macOS</string>\n\t<key>ProductVersion</key>\n\t<string>26.1</string>\n</dict>";
        assert_eq!(plist_string(plist, "ProductVersion").as_deref(), Some("26.1"));
        assert_eq!(plist_string(plist, "BuildVersion"), None);
    }
}
