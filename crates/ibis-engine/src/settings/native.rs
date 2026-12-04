use super::{LibrarySetting, Owner, Portable, Settings, SettingsError, ZoteroLibrary, unless_default};
use crate::{Cancellation, discovery, health::InspectionPolicy, settings_backup::settings_code};
use ibis_core::contract::settings::{
    Appearance, Density, Preference, PreferenceType, PreferenceValue, Preferences, PreviousNightlyZotero, SearchGlyph,
    SettingsChangeRequest, SettingsEditorEndpoint, SettingsLibrary, SettingsReadRequest, SettingsResult,
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use std::path::{Path, PathBuf};

const MACOS_PROFILE: &str = "com.ibiscite.ibis.native";

/// Read the saved settings; discovery also looks for Zotero and a previous Nightly choice.
pub fn read_settings(request: SettingsReadRequest, owner: &Owner) -> Result<SettingsResult, EngineError> {
    let loaded = owner.read();
    let settings = loaded.cites().map_err(settings_code)?;
    let mut result = SettingsResult::from(settings);
    if let SettingsReadRequest::Discover {} = request {
        if result.libraries.is_empty() {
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

/// Apply one change and answer with the settings as saved.
pub fn change_settings(
    request: SettingsChangeRequest,
    owner: &Owner,
    validate_library: impl FnOnce(&LibrarySetting) -> Result<(), EngineError>,
) -> Result<SettingsResult, EngineError> {
    let restore_nightly = matches!(request, SettingsChangeRequest::RestoreNightly {});
    let library = match request {
        SettingsChangeRequest::Set { key, value } => {
            // A value the row does not offer is refused before anything is written.
            set_preference(&mut Portable::default(), key, &value).ok_or(ErrorCode::BadInput)?;
            return change(owner, |portable| {
                let _ = set_preference(portable, key, &value);
                Ok(())
            });
        }
        SettingsChangeRequest::SetEditorEndpoint { on } => {
            let endpoint = if on {
                Some(crate::editors::new_endpoint().ok_or(ErrorCode::Internal)?)
            } else {
                None
            };
            let (saved, ()) = owner
                .change(|settings| {
                    settings.device.editor_endpoint = endpoint;
                    Ok::<_, SettingsError>(())
                })
                .map_err(|problem| settings_code(&problem))?;
            return Ok(SettingsResult::from(&saved));
        }
        SettingsChangeRequest::SetShortcut { binding } => {
            return change(owner, |portable| {
                portable.shortcut.set_here(binding);
                Ok(())
            });
        }
        SettingsChangeRequest::ChooseFile { file } => {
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
        SettingsChangeRequest::ChooseZotero {} => LibrarySetting::Zotero(ZoteroLibrary::User.into()),
        SettingsChangeRequest::RestoreNightly {} => {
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

fn change(
    owner: &Owner,
    change: impl FnOnce(&mut Portable) -> Result<(), SettingsError>,
) -> Result<SettingsResult, EngineError> {
    let (saved, ()) = owner
        .change(|settings| change(&mut settings.portable))
        .map_err(|problem| settings_code(&problem))?;
    Ok(SettingsResult::from(&saved))
}

/// How a preference is kept in the saved file.
trait Saved {
    type As;
    fn saved(self) -> Self::As;
}

macro_rules! saved_as_itself {
    ($($type:ty),*) => {$(
        impl Saved for $type {
            type As = Self;
            fn saved(self) -> Self {
                self
            }
        }
    )*};
}
saved_as_itself!(bool, Appearance, Density);

/// The file keeps a symbol by its id, so one a newer Ibis wrote survives.
impl Saved for SearchGlyph {
    type As = String;
    fn saved(self) -> String {
        self.id().into()
    }
}

macro_rules! saved_preferences {
    ($($variant:ident $field:ident: $type:ty,)*) => {
        /// Each preference as the saved settings resolve it.
        fn preferences(portable: &Portable) -> Preferences {
            Preferences { $($field: portable.$field(),)* }
        }

        /// Save one preference. The file names only values that differ from
        /// the default; a value the row does not offer changes nothing.
        fn set_preference(portable: &mut Portable, key: Preference, value: &PreferenceValue) -> Option<()> {
            let defaults = Portable::default();
            match key {
                $(Preference::$variant => {
                    let value = <$type as PreferenceType>::read(value)?;
                    portable.$field = unless_default(value, defaults.$field()).map(Saved::saved);
                })*
            }
            Some(())
        }
    };
}
ibis_core::preference_table!(saved_preferences);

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

impl From<&Settings> for SettingsResult {
    fn from(settings: &Settings) -> Self {
        let portable = &settings.portable;
        Self {
            preferences: preferences(portable),
            shortcut: portable.shortcut.here().map(str::to_owned),
            libraries: portable.library.iter().map(SettingsLibrary::from).collect(),
            library_extensions: crate::library_file_extensions().map(str::to_owned).collect(),
            zotero_presence: None,
            previous_nightly_zotero: None,
            // Only the program that listens knows the address works; it says so.
            editor_endpoint: SettingsEditorEndpoint {
                on: settings.device.editor_endpoint.is_some(),
                address: None,
                problem: None,
            },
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
    use crate::settings::DEFAULTS;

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
            drop(read_settings(request, &owner).unwrap()); // First connection lost its reply.
            let retried = read_settings(request, &owner).unwrap();
            assert_eq!(retried.preferences.paste, DEFAULTS.paste);
            assert!(retried.libraries.is_empty());
            assert!(!owner.path().exists());
            assert_eq!(mutations.load(Ordering::Relaxed), 0);
        }
    }

    #[test]
    fn lost_settings_change_replies_can_be_read_back_after_one_mutation() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("invented.bib");
        for request in [
            SettingsChangeRequest::Set {
                key: Preference::Paste,
                value: PreferenceValue::Switch(false),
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
                SettingsChangeRequest::Set { .. }
                | SettingsChangeRequest::SetShortcut { .. }
                | SettingsChangeRequest::SetEditorEndpoint { .. } => None,
                SettingsChangeRequest::ChooseFile { .. } => Some(LibrarySetting::Bibtex(file.clone())),
                SettingsChangeRequest::ChooseZotero {} => Some(LibrarySetting::Zotero(ZoteroLibrary::User.into())),
                SettingsChangeRequest::RestoreNightly {} => {
                    Some(LibrarySetting::Zotero(ZoteroLibrary::Group(42).into()))
                }
            };
            let mutations = count_mutations(&owner);
            drop(
                change_settings(request, &owner, |candidate| {
                    assert_eq!(Some(candidate), expected_library.as_ref());
                    Ok(())
                })
                .unwrap(),
            ); // The write committed before the connection lost its reply.

            let reopened = Owner::open(owner.path().to_owned());
            let saved = read_settings(SettingsReadRequest::Read {}, &reopened).unwrap();
            assert_eq!(reopened.read().settings.portable.library, expected_library);
            if expected_library.is_none() {
                assert!(!saved.preferences.paste);
            } else {
                assert_eq!(saved.libraries.len(), 1);
            }
            assert_eq!(mutations.load(Ordering::Relaxed), 1);
        }
    }

    #[test]
    fn each_switch_on_makes_a_new_editor_address_and_off_forgets_it() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let switch = |on| change_settings(SettingsChangeRequest::SetEditorEndpoint { on }, &owner, |_| Ok(())).unwrap();
        let token = || {
            owner
                .read()
                .settings
                .device
                .editor_endpoint
                .map(|endpoint| endpoint.token)
        };
        let on = switch(true);
        let first = token();
        assert!(on.editor_endpoint.on && first.is_some());
        // Only the listener says the address works; the engine never shows the token.
        assert_eq!(on.editor_endpoint.address, None);
        switch(true);
        assert_ne!(token(), first);
        assert!(!switch(false).editor_endpoint.on);
        assert_eq!(token(), None);
    }

    #[test]
    fn settings_operations_reject_the_other_methods_payloads() {
        use serde_json::{from_value, json};

        for invalid in [
            json!({}),
            json!({"operation":"set","key":"paste","value":false}),
            json!({"operation":"discover","key":"paste","value":false}),
        ] {
            assert!(from_value::<SettingsReadRequest>(invalid).is_err());
        }
        for invalid in [
            json!({"operation":"read"}),
            json!({"operation":"discover"}),
            json!({"operation":"set","key":"library_file","value":"invented.bib"}),
            json!({"operation":"set","key":"paste"}),
            json!({"operation":"choose-zotero","key":"paste","value":false}),
        ] {
            assert!(from_value::<SettingsChangeRequest>(invalid).is_err());
        }
    }

    #[test]
    fn the_declared_search_symbol_saves_and_an_unknown_id_leaves_the_library_usable() {
        use crate::settings::declaration::{Binding, Control, macos};
        use ibis_core::contract::Language;

        let declaration = macos(Language::English).unwrap();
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
        let read = |owner: &Owner| read_settings(SettingsReadRequest::Read {}, owner).unwrap();
        let owner = Owner::open(path.clone());
        let set = |id: &str| SettingsChangeRequest::Set {
            key: Preference::SearchGlyph,
            value: PreferenceValue::Choice(id.into()),
        };
        assert_eq!(read(&owner).preferences.search_glyph.id(), default);
        assert!(!path.exists());

        for option in options {
            let confirmed = change_settings(set(option.id), &owner, |_| panic!("symbol only")).unwrap();
            assert_eq!(confirmed.preferences.search_glyph.id(), option.id);
            assert_eq!(
                read(&Owner::open(path.clone())).preferences.search_glyph.id(),
                option.id
            );
        }

        // A symbol a newer Ibis saved draws as the default here, and the file keeps it.
        let state = r#"{"schema_version":2,"search_glyph":"future-symbol","library":{"zotero":"user"}}"#;
        std::fs::write(&path, state).unwrap();
        let confirmed = read(&owner);
        assert_eq!(confirmed.preferences.search_glyph, SearchGlyph::default());
        assert_eq!(confirmed.libraries[0].name, "Zotero");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), state);
        let refused = change_settings(set("future-symbol"), &owner, |_| panic!("symbol only"));
        assert_eq!(refused.err().map(|error| error.code), Some(ErrorCode::BadInput));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), state);

        let other = directory.path().join("another.bib");
        let saved = change_settings(
            SettingsChangeRequest::ChooseFile {
                file: other.to_str().unwrap().into(),
            },
            &owner,
            |_| Ok(()),
        )
        .unwrap();
        let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(kept["search_glyph"], "future-symbol");
        assert_eq!(saved.libraries[0].name, "another.bib");
    }

    #[test]
    fn zotero_must_validate_before_replacing_a_saved_library() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let existing = directory.path().join("invented.bib");
        change_settings(
            SettingsChangeRequest::ChooseFile {
                file: existing.to_string_lossy().into_owned(),
            },
            &owner,
            |_| Ok(()),
        )
        .unwrap();

        let selected = LibrarySetting::Zotero(ZoteroLibrary::User.into());
        let rejected = change_settings(SettingsChangeRequest::ChooseZotero {}, &owner, |candidate| {
            assert_eq!(candidate, &selected);
            Err(ErrorCode::SourceUnavailable.into())
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(existing))
        );

        let saved = change_settings(SettingsChangeRequest::ChooseZotero {}, &owner, |candidate| {
            assert_eq!(candidate, &selected);
            Ok(())
        })
        .unwrap();
        assert_eq!(saved.libraries[0].name, "Zotero");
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
        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, |candidate| {
            assert_eq!(serde_json::to_value(candidate).unwrap(), source);
            Err(ErrorCode::NotFound.into())
        });
        let rejected = rejected.err().unwrap();
        assert_eq!(rejected.code, ErrorCode::NotFound);
        assert_eq!(rejected.reason, Some(ErrorReason::SourceLibraryNotFound));
        assert!(!native.exists());

        let saved = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, |candidate| {
            assert_eq!(serde_json::to_value(candidate).unwrap(), source);
            Ok(())
        })
        .unwrap();
        assert_eq!(saved.libraries[0].name, "Zotero");
        assert!(saved.preferences.paste);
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
        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, |_| {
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

        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, |_| {
            panic!("the native choice must win before validation")
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
    }
}
