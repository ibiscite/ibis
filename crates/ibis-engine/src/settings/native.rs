use super::{
    Appearance, DEFAULTS, Density, LibrarySetting, Owner, Portable, SearchGlyph, SettingsError, ZoteroLibrary,
    unless_default,
};
use crate::{
    Cancellation,
    discovery::{self, ZoteroPresence},
    health::InspectionPolicy,
    settings_backup::settings_code,
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MACOS_PROFILE: &str = "com.ibiscite.ibis.native";

#[derive(Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsRequest {
    pub appearance: Option<Appearance>,
    pub density: Option<Density>,
    pub larger_text: Option<bool>,
    pub paste: Option<bool>,
    pub search_glyph: Option<SearchGlyph>,
    pub shortcut: Option<ShortcutSetting>,
    pub library_file: Option<String>,
    pub zotero: Option<ZoteroSetup>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ZoteroSetup {
    Discover,
    Choose,
    RestoreNightly,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PreviousNightlyZotero {
    Available,
    Unreadable,
}

/// An omitted patch leaves the shortcut alone. An empty patch uses the default.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShortcutSetting {
    pub binding: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct SettingsResult {
    pub appearance: Appearance,
    pub density: Density,
    pub larger_text: bool,
    pub paste: bool,
    pub search_glyph: String,
    pub picker_search_glyph: SearchGlyph,
    pub shortcut: Option<String>,
    pub library: Option<SettingsLibrary>,
    pub library_extensions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zotero_presence: Option<ZoteroPresence>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_nightly_zotero: Option<PreviousNightlyZotero>,
    pub version: &'static str,
}

#[derive(Serialize, JsonSchema)]
pub struct SettingsLibrary {
    pub name: String,
    pub file: Option<String>,
    /// A missing file is distinct from an unreadable source. This read does not open it.
    pub missing: bool,
}

impl SettingsRequest {
    pub fn answer(
        self,
        owner: &Owner,
        validate_library: impl FnOnce(&LibrarySetting) -> Result<(), EngineError>,
    ) -> Result<SettingsResult, EngineError> {
        let read_only = self.appearance.is_none()
            && self.density.is_none()
            && self.larger_text.is_none()
            && self.paste.is_none()
            && self.search_glyph.is_none()
            && self.shortcut.is_none()
            && self.library_file.is_none();
        if self.zotero.is_some() && !read_only {
            return Err(ErrorCode::BadInput.into());
        }
        if read_only && matches!(self.zotero, None | Some(ZoteroSetup::Discover)) {
            let loaded = owner.read();
            if let Some(problem) = loaded.problem {
                return Err(settings_code(&problem).into());
            }
            let mut result = SettingsResult::from(&loaded.settings.portable);
            if self.zotero == Some(ZoteroSetup::Discover) {
                if result.library.is_none() {
                    result.previous_nightly_zotero = match previous_nightly_zotero(owner.path()) {
                        Ok(Some(_)) => Some(PreviousNightlyZotero::Available),
                        Ok(None) => None,
                        Err(_) => Some(PreviousNightlyZotero::Unreadable),
                    };
                }
                match discovery::find_zotero(InspectionPolicy::Setup, true, &Cancellation::default()) {
                    Ok(presence) => result.zotero_presence = Some(presence),
                    // A slow local API does not remove an independent saved choice.
                    Err(error) if error.code == ErrorCode::SourceUnavailable => (),
                    Err(error) => return Err(error),
                }
            }
            return Ok(result);
        }

        let restore_nightly = self.zotero == Some(ZoteroSetup::RestoreNightly);
        let library = match (self.library_file, self.zotero) {
            (Some(file), None) => {
                let path = PathBuf::from(file);
                if !path.is_absolute() {
                    return Err(ErrorCode::BadInput.into());
                }
                // The source engine can open a folder of PDFs too. This chooser accepts files.
                let candidate = path.clone();
                let metadata =
                    ibis_sources::inspect_io(move || candidate.metadata()).ok_or(ErrorCode::SourceUnavailable)?;
                if metadata.is_ok_and(|metadata| !metadata.is_file()) {
                    return Err(ErrorCode::BadInput.into());
                }
                Some(LibrarySetting::Bibtex(path))
            }
            (None, Some(ZoteroSetup::Choose)) => Some(LibrarySetting::Zotero(ZoteroLibrary::User.into())),
            (None, Some(ZoteroSetup::RestoreNightly)) => {
                let current = owner.read();
                let settings = current.cites().map_err(settings_code)?;
                if settings.portable.library.is_some() {
                    return Err(settings_code(&SettingsError::Changed).into());
                }
                Some(previous_nightly_zotero(owner.path())?.ok_or_else(|| settings_code(&SettingsError::Changed))?)
            }
            (None, None) => None,
            _ => return Err(ErrorCode::BadInput.into()),
        };
        if let Some(library) = &library {
            validate_library(library).map_err(|error| {
                if restore_nightly && error.code == ErrorCode::NotFound && error.reason.is_none() {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::SourceLibraryNotFound)
                } else {
                    error
                }
            })?;
        }

        let (saved, ()) = owner
            .change(|settings| {
                let portable = &mut settings.portable;
                if restore_nightly && portable.library.is_some() {
                    return Err(SettingsError::Changed);
                }
                if let Some(appearance) = self.appearance {
                    portable.appearance = unless_default(appearance, Appearance::default());
                }
                if let Some(density) = self.density {
                    portable.density = unless_default(density, Density::default());
                }
                if let Some(larger_text) = self.larger_text {
                    portable.larger_text = unless_default(larger_text, DEFAULTS.larger_text);
                }
                if let Some(paste) = self.paste {
                    portable.paste = unless_default(paste, DEFAULTS.paste);
                }
                if let Some(glyph) = self.search_glyph {
                    portable.search_glyph =
                        unless_default(glyph, SearchGlyph::default()).map(|glyph| glyph.id().into());
                }
                if let Some(shortcut) = self.shortcut {
                    portable.shortcut.set_here(shortcut.binding);
                }
                if let Some(library) = library {
                    portable.library = Some(library);
                }
                Ok::<(), SettingsError>(())
            })
            .map_err(|problem| settings_code(&problem))?;
        Ok(SettingsResult::from(&saved.portable))
    }
}

/// Only the portable library choice from the previous native profile's sibling
/// is eligible. Reading it never opens Zotero or touches either profile.
fn previous_nightly_zotero(native: &Path) -> Result<Option<LibrarySetting>, ErrorCode> {
    let Some(profile) = native
        .parent()
        .filter(|path| cfg!(target_os = "macos") && path.ends_with(MACOS_PROFILE))
    else {
        return Ok(None);
    };
    let Some(config) = profile.parent() else {
        return Ok(None);
    };
    let previous = super::load(&config.join("com.ibiscite.ibis.nightly/settings.json"));
    match &previous.cites().map_err(settings_code)?.portable.library {
        Some(library @ LibrarySetting::Zotero(_)) => Ok(Some(library.clone())),
        _ => Ok(None),
    }
}

impl From<&Portable> for SettingsResult {
    fn from(portable: &Portable) -> Self {
        Self {
            appearance: portable.appearance(),
            density: portable.density(),
            larger_text: portable.larger_text(),
            paste: portable.paste(),
            search_glyph: portable
                .search_glyph
                .clone()
                .unwrap_or_else(|| SearchGlyph::default().id().into()),
            picker_search_glyph: portable.search_glyph(),
            shortcut: portable.shortcut.here().map(str::to_owned),
            library: portable.library.as_ref().map(SettingsLibrary::from),
            library_extensions: crate::library_file_extensions().map(str::to_owned).collect(),
            zotero_presence: None,
            previous_nightly_zotero: None,
            version: ibis_core::VERSION,
        }
    }
}

impl From<&LibrarySetting> for SettingsLibrary {
    fn from(library: &LibrarySetting) -> Self {
        match library {
            LibrarySetting::Bibtex(path) => {
                let probe = path.clone();
                Self {
                    name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    file: Some(path.to_string_lossy().into_owned()),
                    missing: ibis_sources::inspect_io(move || probe.try_exists().ok()) == Some(Some(false)),
                }
            }
            LibrarySetting::Zotero(_) => Self {
                name: "Zotero".into(),
                file: None,
                missing: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_declared_search_symbol_saves_and_an_unknown_id_leaves_the_library_usable() {
        use crate::catalogue::Language;
        use crate::settings::declaration::{Binding, Control, Platform, Preference, for_platform};

        let declaration = for_platform(Platform::MacOS, Language::English).unwrap();
        let mut rows = declaration
            .pages
            .iter()
            .flat_map(|page| &page.groups)
            .flat_map(|group| &group.rows)
            .filter(|row| {
                matches!(
                    row.binding,
                    Binding::Preference {
                        key: Preference::SearchGlyph
                    }
                )
            });
        let Control::Choice { options, default, .. } = rows.next().unwrap().control else {
            panic!("the symbol is a choice");
        };
        assert!(rows.next().is_none());

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let read = |owner: &Owner| SettingsRequest::default().answer(owner, |_| panic!("read")).unwrap();
        let owner = Owner::open(path.clone());
        assert_eq!(read(&owner).search_glyph, default);
        assert!(!path.exists());

        for option in options {
            let json = serde_json::json!({ "search_glyph": option.id });
            let patch: SettingsRequest = serde_json::from_value(json).unwrap();
            let confirmed = patch.answer(&owner, |_| panic!("symbol only")).unwrap();
            assert_eq!(confirmed.search_glyph, option.id);
            assert_eq!(read(&Owner::open(path.clone())).search_glyph, option.id);
        }

        let state = r#"{"schema_version":2,"search_glyph":"future-symbol","library":{"zotero":"user"}}"#;
        std::fs::write(&path, state).unwrap();
        let confirmed = read(&owner);
        assert_eq!(confirmed.search_glyph, "future-symbol");
        assert_eq!(confirmed.picker_search_glyph, SearchGlyph::default());
        assert_eq!(confirmed.library.unwrap().name, "Zotero");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), state);
        assert!(
            serde_json::from_value::<SettingsRequest>(serde_json::json!({ "search_glyph": "future-symbol" })).is_err()
        );

        let other = directory.path().join("another.bib");
        let saved = SettingsRequest {
            library_file: Some(other.to_str().unwrap().into()),
            ..SettingsRequest::default()
        }
        .answer(&owner, |_| Ok(()))
        .unwrap();
        assert_eq!(saved.search_glyph, "future-symbol");
        assert_eq!(saved.library.unwrap().name, "another.bib");
    }

    #[test]
    fn zotero_must_validate_before_replacing_a_saved_library() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let existing = directory.path().join("invented.bib");
        SettingsRequest {
            library_file: Some(existing.to_string_lossy().into_owned()),
            ..SettingsRequest::default()
        }
        .answer(&owner, |_| Ok(()))
        .unwrap();

        let choose = || SettingsRequest {
            zotero: Some(ZoteroSetup::Choose),
            ..SettingsRequest::default()
        };
        let selected = LibrarySetting::Zotero(ZoteroLibrary::User.into());
        let rejected = choose().answer(&owner, |candidate| {
            assert_eq!(candidate, &selected);
            Err(ErrorCode::SourceUnavailable.into())
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(existing))
        );

        let saved = choose()
            .answer(&owner, |candidate| {
                assert_eq!(candidate, &selected);
                Ok(())
            })
            .unwrap();
        assert_eq!(saved.library.unwrap().name, "Zotero");
        assert_eq!(owner.read().settings.portable.library, Some(selected));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn restoring_previous_nightly_validates_its_ordered_choice_and_leaves_its_profile_in_place() {
        let directory = tempfile::tempdir().unwrap();
        let previous = directory.path().join("com.ibiscite.ibis.nightly/settings.json");
        let native = directory.path().join(MACOS_PROFILE).join("settings.json");
        std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
        let source = serde_json::json!({"zotero": [{"group": 42}, "user", {"group": 77}]});
        let old = serde_json::json!({"schema_version": 2, "library": source, "paste": false}).to_string();
        std::fs::write(&previous, &old).unwrap();
        let owner = Owner::open(native.clone());
        let restore = || SettingsRequest {
            zotero: Some(ZoteroSetup::RestoreNightly),
            ..SettingsRequest::default()
        };
        let rejected = restore().answer(&owner, |candidate| {
            assert_eq!(serde_json::to_value(candidate).unwrap(), source);
            Err(ErrorCode::NotFound.into())
        });
        let rejected = rejected.err().unwrap();
        assert_eq!(rejected.code, ErrorCode::NotFound);
        assert_eq!(rejected.reason, Some(ErrorReason::SourceLibraryNotFound));
        assert!(!native.exists());

        let saved = restore()
            .answer(&owner, |candidate| {
                assert_eq!(serde_json::to_value(candidate).unwrap(), source);
                Ok(())
            })
            .unwrap();
        assert_eq!(saved.library.unwrap().name, "Zotero");
        assert!(saved.paste);
        assert_eq!(std::fs::read_to_string(previous).unwrap(), old);
        assert_eq!(
            serde_json::to_value(owner.read().settings.portable.library).unwrap(),
            source
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_existing_or_concurrent_native_choice_wins_over_previous_nightly() {
        let directory = tempfile::tempdir().unwrap();
        let previous = directory.path().join("com.ibiscite.ibis.nightly/settings.json");
        let native = directory.path().join(MACOS_PROFILE).join("settings.json");
        std::fs::create_dir_all(previous.parent().unwrap()).unwrap();
        std::fs::write(&previous, r#"{"schema_version":2,"library":{"zotero":"user"}}"#).unwrap();
        let owner = Owner::open(native);
        let restore = || SettingsRequest {
            zotero: Some(ZoteroSetup::RestoreNightly),
            ..SettingsRequest::default()
        };
        let file = directory.path().join("references.bib");
        let rejected = restore().answer(&owner, |_| {
            owner
                .change(|settings| {
                    settings.portable.library = Some(LibrarySetting::Bibtex(file.clone()));
                    Ok::<_, SettingsError>(())
                })
                .unwrap();
            Ok(())
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(file))
        );

        let rejected = restore().answer(&owner, |_| panic!("the native choice must win before validation"));
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
    }

    #[test]
    fn discovery_cannot_be_combined_with_a_settings_change() {
        let directory = tempfile::tempdir().unwrap();
        let settings = directory.path().join("settings.json");
        let owner = Owner::open(settings.clone());
        let request = SettingsRequest {
            paste: Some(false),
            zotero: Some(ZoteroSetup::Discover),
            ..SettingsRequest::default()
        };
        let rejected = request.answer(&owner, |_| panic!("discovery must not validate a library"));
        assert_eq!(rejected.err().unwrap().code, ErrorCode::BadInput);
        assert!(!settings.exists());
    }
}
