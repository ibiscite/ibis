use ibis_core::contract::settings::{SettingsLicence, SettingsLicencesRequest, SettingsLicencesResult};
use ibis_core::contract::{EngineError, ErrorCode};
use serde::Deserialize;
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
    if let SettingsLicencesRequest::View { component } = request {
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
            components: Vec::new(),
            text: Some(
                std::iter::once(entry.info.expression.as_str())
                    .chain(texts)
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        });
    }
    Ok(SettingsLicencesResult {
        components: inventory.components.iter().map(|entry| entry.info.clone()).collect(),
        text: None,
    })
}
