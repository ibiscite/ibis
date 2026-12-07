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
pub const PROBLEMS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");
pub const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
pub const CHANGELOG: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/CHANGELOG.md");
pub const PRIVACY: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/PRIVACY.md");
pub const TRADEMARKS: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/TRADEMARKS.md");
pub const LICENCE: &str = env!("CARGO_PKG_LICENSE");
pub const LICENCE_URL: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");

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
    if cfg!(target_os = "macos") {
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
