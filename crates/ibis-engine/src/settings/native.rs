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

#[derive(Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsReadRequest {
    Read {},
    Discover {},
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "operation", rename_all = "kebab-case", deny_unknown_fields)]
pub enum SettingsChangeRequest {
    Apply { patch: SettingsPatch },
    ChooseFile { file: String },
    ChooseZotero {},
    RestoreNightly {},
}

#[derive(Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SettingsPatch {
    pub appearance: Option<Appearance>,
    pub density: Option<Density>,
    pub larger_text: Option<bool>,
    pub paste: Option<bool>,
    pub search_glyph: Option<SearchGlyph>,
    pub shortcut: Option<ShortcutSetting>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum PreviousNightlyZotero {
    Available,
    Unreadable,
}

/// An omitted patch leaves the shortcut alone. An empty patch uses the default.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShortcutSetting {
    pub binding: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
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
    pub version: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct SettingsLibrary {
    pub name: String,
    pub file: Option<String>,
    /// A missing file is distinct from an unreadable source. This read does not open it.
    pub missing: bool,
}

impl SettingsReadRequest {
    pub fn answer(self, owner: &Owner) -> Result<SettingsResult, EngineError> {
        let loaded = owner.read();
        let settings = loaded.cites().map_err(settings_code)?;
        let mut result = SettingsResult::from(&settings.portable);
        if let Self::Discover {} = self {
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
        Ok(result)
    }
}

impl SettingsChangeRequest {
    pub fn answer(
        self,
        owner: &Owner,
        validate_library: impl FnOnce(&LibrarySetting) -> Result<(), EngineError>,
    ) -> Result<SettingsResult, EngineError> {
        let restore_nightly = matches!(self, Self::RestoreNightly {});
        let library = match self {
            Self::Apply { patch } => {
                return change(owner, |portable| {
                    patch.apply(portable);
                    Ok(())
                });
            }
            Self::ChooseFile { file } => {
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
                LibrarySetting::Bibtex(path)
            }
            Self::ChooseZotero {} => LibrarySetting::Zotero(ZoteroLibrary::User.into()),
            Self::RestoreNightly {} => {
                let current = owner.read();
                let settings = current.cites().map_err(settings_code)?;
                if settings.portable.library.is_some() {
                    return Err(settings_code(&SettingsError::Changed).into());
                }
                previous_nightly_zotero(owner.path())?.ok_or_else(|| settings_code(&SettingsError::Changed))?
            }
        };
        validate_library(&library).map_err(|error| {
            if restore_nightly && error.code == ErrorCode::NotFound && error.reason.is_none() {
                EngineError::because(ErrorCode::NotFound, ErrorReason::SourceLibraryNotFound)
            } else {
                error
            }
        })?;
        change(owner, |portable| {
            if restore_nightly && portable.library.is_some() {
                return Err(SettingsError::Changed);
            }
            portable.library = Some(library);
            Ok(())
        })
    }
}

fn change(
    owner: &Owner,
    change: impl FnOnce(&mut Portable) -> Result<(), SettingsError>,
) -> Result<SettingsResult, EngineError> {
    let (saved, ()) = owner
        .change(|settings| change(&mut settings.portable))
        .map_err(|problem| settings_code(&problem))?;
    Ok(SettingsResult::from(&saved.portable))
}

impl SettingsPatch {
    fn apply(self, portable: &mut Portable) {
        let Self {
            appearance,
            density,
            larger_text,
            paste,
            search_glyph,
            shortcut,
        } = self;
        if let Some(appearance) = appearance {
            portable.appearance = unless_default(appearance, Appearance::default());
        }
        if let Some(density) = density {
            portable.density = unless_default(density, Density::default());
        }
        if let Some(larger_text) = larger_text {
            portable.larger_text = unless_default(larger_text, DEFAULTS.larger_text);
        }
        if let Some(paste) = paste {
            portable.paste = unless_default(paste, DEFAULTS.paste);
        }
        if let Some(glyph) = search_glyph {
            portable.search_glyph = unless_default(glyph, SearchGlyph::default()).map(|glyph| glyph.id().into());
        }
        if let Some(shortcut) = shortcut {
            portable.shortcut.set_here(shortcut.binding);
        }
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
            version: ibis_core::VERSION.to_owned(),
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

    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    fn count_mutations(owner: &Owner) -> Arc<AtomicUsize> {
        let mutations = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&mutations);
        owner.on_publish(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        mutations
    }

    #[test]
    fn lost_settings_read_replies_can_repeat_without_mutating() {
        for request in [SettingsReadRequest::Read {}, SettingsReadRequest::Discover {}] {
            let directory = tempfile::tempdir().unwrap();
            let owner = Owner::open(directory.path().join("settings.json"));
            let mutations = count_mutations(&owner);
            drop(request.answer(&owner).unwrap()); // First connection lost its reply.
            let retried = request.answer(&owner).unwrap();
            assert_eq!(retried.paste, DEFAULTS.paste);
            assert!(retried.library.is_none());
            assert!(!owner.path().exists());
            assert_eq!(mutations.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn lost_settings_change_replies_can_be_read_back_after_one_mutation() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("invented.bib");
        for request in [
            SettingsChangeRequest::Apply {
                patch: SettingsPatch {
                    appearance: Some(Appearance::Dark),
                    paste: Some(false),
                    ..SettingsPatch::default()
                },
            },
            SettingsChangeRequest::ChooseFile {
                file: file.to_string_lossy().into_owned(),
            },
            SettingsChangeRequest::ChooseZotero {},
            #[cfg(target_os = "macos")]
            SettingsChangeRequest::RestoreNightly {},
        ] {
            let profile = tempfile::tempdir_in(directory.path()).unwrap();
            let owner = Owner::open(profile.path().join(MACOS_PROFILE).join("settings.json"));
            let previous = profile.path().join("com.ibiscite.ibis.nightly");
            std::fs::create_dir(&previous).unwrap();
            std::fs::write(
                previous.join("settings.json"),
                r#"{"schema_version":2,"library":{"zotero":{"group":42}}}"#,
            )
            .unwrap();
            let expected_library = match &request {
                SettingsChangeRequest::Apply { .. } => None,
                SettingsChangeRequest::ChooseFile { .. } => Some(LibrarySetting::Bibtex(file.clone())),
                SettingsChangeRequest::ChooseZotero {} => Some(LibrarySetting::Zotero(ZoteroLibrary::User.into())),
                SettingsChangeRequest::RestoreNightly {} => {
                    Some(LibrarySetting::Zotero(ZoteroLibrary::Group(42).into()))
                }
            };
            let mutations = count_mutations(&owner);
            drop(
                request
                    .answer(&owner, |candidate| {
                        assert_eq!(Some(candidate), expected_library.as_ref());
                        Ok(())
                    })
                    .unwrap(),
            ); // The write committed before the connection lost its reply.

            let reopened = Owner::open(owner.path().to_owned());
            let saved = SettingsReadRequest::Read {}.answer(&reopened).unwrap();
            assert_eq!(reopened.read().settings.portable.library, expected_library);
            if expected_library.is_none() {
                assert_eq!(saved.appearance, Appearance::Dark);
                assert!(!saved.paste);
            } else {
                assert!(saved.library.is_some());
            }
            assert_eq!(mutations.load(Ordering::Relaxed), 1);
        }
    }

    #[test]
    fn settings_operations_reject_the_other_methods_payloads() {
        use serde_json::{from_value, json};

        for invalid in [
            json!({}),
            json!({"operation":"apply","patch":{"paste":false}}),
            json!({"operation":"discover","patch":{"paste":false}}),
        ] {
            assert!(from_value::<SettingsReadRequest>(invalid).is_err());
        }
        for invalid in [
            json!({"operation":"read"}),
            json!({"operation":"discover"}),
            json!({"operation":"apply","patch":{"library_file":"invented.bib"}}),
            json!({"operation":"choose-zotero","patch":{"paste":false}}),
        ] {
            assert!(from_value::<SettingsChangeRequest>(invalid).is_err());
        }
    }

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
        let read = |owner: &Owner| SettingsReadRequest::Read {}.answer(owner).unwrap();
        let owner = Owner::open(path.clone());
        assert_eq!(read(&owner).search_glyph, default);
        assert!(!path.exists());

        for option in options {
            let json = serde_json::json!({ "search_glyph": option.id });
            let patch = serde_json::from_value(json).unwrap();
            let confirmed = SettingsChangeRequest::Apply { patch }
                .answer(&owner, |_| panic!("symbol only"))
                .unwrap();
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
            serde_json::from_value::<SettingsPatch>(serde_json::json!({ "search_glyph": "future-symbol" })).is_err()
        );

        let other = directory.path().join("another.bib");
        let saved = SettingsChangeRequest::ChooseFile {
            file: other.to_str().unwrap().into(),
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
        SettingsChangeRequest::ChooseFile {
            file: existing.to_string_lossy().into_owned(),
        }
        .answer(&owner, |_| Ok(()))
        .unwrap();

        let selected = LibrarySetting::Zotero(ZoteroLibrary::User.into());
        let rejected = SettingsChangeRequest::ChooseZotero {}.answer(&owner, |candidate| {
            assert_eq!(candidate, &selected);
            Err(ErrorCode::SourceUnavailable.into())
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(existing))
        );

        let saved = SettingsChangeRequest::ChooseZotero {}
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
        let rejected = SettingsChangeRequest::RestoreNightly {}.answer(&owner, |candidate| {
            assert_eq!(serde_json::to_value(candidate).unwrap(), source);
            Err(ErrorCode::NotFound.into())
        });
        let rejected = rejected.err().unwrap();
        assert_eq!(rejected.code, ErrorCode::NotFound);
        assert_eq!(rejected.reason, Some(ErrorReason::SourceLibraryNotFound));
        assert!(!native.exists());

        let saved = SettingsChangeRequest::RestoreNightly {}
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
        let file = directory.path().join("references.bib");
        let rejected = SettingsChangeRequest::RestoreNightly {}.answer(&owner, |_| {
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

        let rejected = SettingsChangeRequest::RestoreNightly {}
            .answer(&owner, |_| panic!("the native choice must win before validation"));
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
    }
}
