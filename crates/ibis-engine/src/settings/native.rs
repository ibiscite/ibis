use super::declaration::{self, Binding, Native, Platform};
use super::{LibrarySetting, Owner, Portable, Settings, SettingsError, ZoteroLibrary, unless_default};
use crate::{Cancellation, discovery, health::InspectionPolicy, settings_backup::settings_code};
use crate::{catalogue, format, outputs};
use ibis_core::contract::OutputSpec;
use ibis_core::contract::picker::PickerFix;
use ibis_core::contract::settings::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use std::path::{Path, PathBuf};

const MACOS_PROFILE: &str = "com.ibiscite.ibis.native";

/// What the running picker found when it last opened a library. A library
/// row says this only for the library it describes.
pub enum Opened<'a> {
    Ready {
        library: &'a LibrarySetting,
        references: usize,
    },
    Failed {
        library: &'a LibrarySetting,
        reason: Option<ErrorReason>,
    },
}

impl Opened<'_> {
    fn library(&self) -> &LibrarySetting {
        match self {
            Self::Ready { library, .. } | Self::Failed { library, .. } => library,
        }
    }
}

/// Read the saved settings; discovery also looks for Zotero and a previous Nightly choice.
pub fn read_settings(
    request: SettingsReadRequest,
    owner: &Owner,
    opened: Option<&Opened>,
) -> Result<SettingsResult, EngineError> {
    let loaded = owner.read();
    let settings = loaded.cites().map_err(settings_code)?;
    let mut result = result(settings, owner.path(), opened);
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
    opened: Option<&Opened>,
    // Opens the replacement off to the side and counts its references.
    validate_library: impl FnOnce(&LibrarySetting) -> Result<usize, EngineError>,
) -> Result<SettingsResult, EngineError> {
    let restore_nightly = matches!(request, SettingsChangeRequest::RestoreNightly {});
    let library = match request {
        SettingsChangeRequest::Set { key, value } => {
            // A value the row does not offer is refused before anything is written.
            set_preference(&mut Portable::default(), key, &value).ok_or(ErrorCode::BadInput)?;
            return change(owner, opened, |portable| {
                let _ = set_preference(portable, key, &value);
                Ok(())
            });
        }
        SettingsChangeRequest::SetAiSearch { app, enabled } => {
            if !crate::agent_apps::ids().any(|id| id == app) {
                return Err(ErrorCode::BadInput.into());
            }
            let (saved, ()) = owner
                .change(|settings| {
                    if enabled {
                        settings.device.ai_search_denied.remove(&app);
                    } else {
                        settings.device.ai_search_denied.insert(app);
                    }
                    Ok::<_, SettingsError>(())
                })
                .map_err(|error| settings_code(&error))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::SetAttachmentText { library, grant } => {
            super::agent_access::change_attachment(owner, library, grant)?;
            return read_settings(SettingsReadRequest::Read {}, owner, opened);
        }
        SettingsChangeRequest::SetAiQueryLog { enabled } => {
            let (saved, ()) = owner
                .change(|settings| {
                    settings.device.ai_log_queries = enabled;
                    Ok::<_, SettingsError>(())
                })
                .map_err(|error| settings_code(&error))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::ClearAiActivity { app } => {
            super::agent_access::clear(owner.path(), &app)?;
            return read_settings(SettingsReadRequest::Read {}, owner, opened);
        }
        SettingsChangeRequest::PauseAi { paused } => {
            let (saved, ()) = owner
                .change(|settings| {
                    settings.device.pause_ai = paused;
                    Ok::<_, SettingsError>(())
                })
                .map_err(|error| settings_code(&error))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::ClearHistory {} => return read_settings(SettingsReadRequest::Read {}, owner, opened),
        SettingsChangeRequest::SetPinnedStyle { style, pinned } => {
            if !outputs::find(&style).is_some_and(|entry| matches!(entry.output, OutputSpec::Csl { .. })) {
                return Err(ErrorCode::BadInput.into());
            }
            return change(owner, opened, |portable| {
                portable.pinned_styles.retain(|pin| pin != &style);
                if pinned {
                    portable.pinned_styles.push(style);
                }
                Ok(())
            });
        }
        SettingsChangeRequest::ResetPage { page } => return reset_page(owner, opened, page),
        SettingsChangeRequest::ResetPickerKeys {} => {
            return change(owner, opened, |portable| {
                reset_picker_keys(portable);
                Ok(())
            });
        }
        SettingsChangeRequest::SetDefaultFormat { format } => {
            if let Some(id) = format.as_deref() {
                crate::outputs::find(id)
                    .filter(|entry| document_format(entry))
                    .ok_or(ErrorCode::BadInput)?;
            }
            return change(owner, opened, |portable| {
                portable.output = format;
                Ok(())
            });
        }
        SettingsChangeRequest::SetCitationLocale { locale } => {
            if let Some(locale) = locale.as_deref()
                && !ibis_csl::styles("", 1, 0).is_ok_and(|page| page.locales.iter().any(|entry| entry.tag == locale))
            {
                return Err(ErrorCode::BadInput.into());
            }
            return change(owner, opened, |portable| {
                portable.citation_locale = locale;
                Ok(())
            });
        }
        SettingsChangeRequest::SetAppFormat { app, format } => {
            let (saved, _) = owner
                .change(|settings| {
                    let known = settings
                        .app_output(&app)
                        .and_then(outputs::find)
                        .ok_or_else(bad_choice)?;
                    if let Some(format) = format {
                        outputs::find(&format)
                            .filter(|entry| {
                                !entry.exports_records
                                    && !entry.zotero_items
                                    && format::kind_of(&entry.output) == format::kind_of(&known.output)
                            })
                            .ok_or_else(bad_choice)?;
                        settings.remember_app_output(&app, format);
                    } else {
                        settings.forget_app_output(&app);
                    }
                    Ok::<_, SettingsError>(())
                })
                .map_err(|error| settings_code(&error))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::SetZoteroProfile { profile } => {
            if let Some(profile) = profile.as_ref()
                && !zotero_profiles()?.contains(profile)
            {
                return Err(ErrorCode::BadInput.into());
            }
            let (saved, _) = owner
                .change(|settings| {
                    settings.device.zotero_profile = profile;
                    Ok::<_, SettingsError>(())
                })
                .map_err(|error| settings_code(&error))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::SetKey { command, binding } => {
            if !crate::keys::rebindable(command) {
                return Err(ErrorCode::BadInput.into());
            }
            let (saved, refusal) = owner
                .change(|settings| {
                    let portable = &mut settings.portable;
                    let binding = if let Some(key) = binding {
                        match crate::keys::check(
                            crate::keys::Target::Command(command),
                            &key,
                            crate::SYSTEM,
                            portable.shortcut.here(),
                            &portable.keys_here(),
                        ) {
                            Ok(key) => Some(key),
                            Err(refusal) => return Ok::<_, SettingsError>(Some(refusal)),
                        }
                    } else {
                        None
                    };
                    let keys = portable.keys.entry(command).or_default();
                    keys.set_here(binding);
                    if keys.is_empty() {
                        portable.keys.remove(&command);
                    }
                    Ok(None)
                })
                .map_err(|error| settings_code(&error))?;
            let mut reply = result(&saved, owner.path(), opened);
            reply.key_refusal = refusal.map(key_refusal);
            return Ok(reply);
        }
        SettingsChangeRequest::SetEditorEndpoint { on } => {
            let (saved, ()) = owner
                .change(|settings| {
                    let endpoint = &mut settings.device.editor_endpoint;
                    if !on {
                        *endpoint = None;
                    } else if endpoint.is_none() {
                        *endpoint =
                            Some(super::EditorEndpoint::fresh().ok_or_else(|| {
                                std::io::Error::other("an editor endpoint token could not be created")
                            })?);
                    }
                    Ok::<_, SettingsError>(())
                })
                .map_err(|problem| settings_code(&problem))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::SetAppDelivery { app, choice } => {
            let loaded = owner.read();
            let saved = loaded.cites().map_err(settings_code)?;
            let app = ibis_core::destination::AppId {
                id: app,
                system: crate::SYSTEM,
            };
            crate::grants::Grants::beside(owner.path())
                .edit_delivery(&app, choice)
                .map_err(|error| match error.kind() {
                    std::io::ErrorKind::InvalidInput | std::io::ErrorKind::PermissionDenied => ErrorCode::BadInput,
                    std::io::ErrorKind::NotFound => ErrorCode::NotFound,
                    _ => ErrorCode::SourceUnavailable,
                })?;
            return Ok(result(saved, owner.path(), opened));
        }
        SettingsChangeRequest::ResetAll {} => {
            let (saved, token) = owner.reset_all().map_err(|problem| settings_code(&problem))?;
            let mut reply = result(&saved, owner.path(), opened);
            reply.reset_undo = token.map(|token| SettingsUndo {
                token,
                text: word("settings-reset-all-done"),
                label: word("picker-undo"),
                seconds: super::owner::RESET_UNDO_SECONDS,
            });
            return Ok(reply);
        }
        SettingsChangeRequest::UndoReset { token } => {
            let saved = owner.undo_reset(token).map_err(|problem| settings_code(&problem))?;
            return Ok(result(&saved, owner.path(), opened));
        }
        SettingsChangeRequest::SetShortcut { binding } => {
            return change(owner, opened, |portable| {
                portable.shortcut.set_here(binding);
                Ok(())
            });
        }
        SettingsChangeRequest::CreateFile { file } => {
            let path = PathBuf::from(file);
            if !path.is_absolute() || path.extension().and_then(|ext| ext.to_str()) != Some("bib") {
                return Err(ErrorCode::BadInput.into());
            }
            let _file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| match error.kind() {
                    std::io::ErrorKind::AlreadyExists => ErrorCode::BadInput,
                    _ => ErrorCode::SourceUnavailable,
                })?;
            LibrarySetting::Bibtex(path)
        }
        SettingsChangeRequest::ChooseFile { file } => {
            let path = PathBuf::from(file);
            if !path.is_absolute() {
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
    let references = validate_library(&library).map_err(|error| {
        if restore_nightly && error.code == ErrorCode::NotFound && error.reason.is_none() {
            EngineError::because(ErrorCode::NotFound, ErrorReason::SourceLibraryNotFound)
        } else {
            error
        }
    })?;
    // The reply describes the replacement as just read, not the picker's older opening.
    let opened = Opened::Ready {
        library: &library,
        references,
    };
    change(owner, Some(&opened), |portable| {
        if restore_nightly && portable.library.is_some() {
            return Err(SettingsError::Changed);
        }
        if portable.library.as_ref() != Some(&library) {
            portable.search_library = None;
        }
        portable.library = Some(library.clone());
        Ok(())
    })
}

fn change(
    owner: &Owner,
    opened: Option<&Opened>,
    change: impl FnOnce(&mut Portable) -> Result<(), SettingsError>,
) -> Result<SettingsResult, EngineError> {
    let (saved, ()) = owner
        .change(|settings| change(&mut settings.portable))
        .map_err(|problem| settings_code(&problem))?;
    Ok(result(&saved, owner.path(), opened))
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
saved_as_itself!(
    bool,
    Accent,
    Appearance,
    BibliographyFormat,
    Density,
    TextSize,
    PickerSize,
    SearchIcon
);

impl Saved for InterfaceLanguage {
    type As = String;
    fn saved(self) -> String {
        self.id().to_owned()
    }
}

macro_rules! saved_preferences {
    ($($variant:ident $field:ident: $type:ty,)*) => {
        /// Each preference as the saved settings resolve it.
        fn preferences(portable: &Portable) -> Preferences {
            Preferences { $($field: portable.$field(),)* }
        }

        fn reset_preference(portable: &mut Portable, key: Preference) {
            match key { $(Preference::$variant => portable.$field = None,)* }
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

fn bad_choice() -> SettingsError {
    SettingsError::Invalid("the Settings choice is no longer available".into())
}

fn document_format(entry: &outputs::OutputInfo) -> bool {
    matches!(entry.output, OutputSpec::Csl { .. }) && !entry.exports_records
}

fn zotero_profiles() -> Result<Vec<String>, EngineError> {
    discovery::zotero_profile_choices(false, &Cancellation::default()).map(|(profiles, _)| profiles)
}

fn format_option(entry: &outputs::OutputInfo) -> SettingsCatalogueOption {
    SettingsCatalogueOption {
        id: entry.id.clone(),
        label: crate::picker::output_name(entry, catalogue::language()),
    }
}

pub fn settings_catalogue(request: SettingsCatalogueRequest) -> Result<SettingsCatalogueResult, EngineError> {
    let options = match request {
        SettingsCatalogueRequest::Styles => outputs::outputs()
            .iter()
            .filter(|entry| matches!(entry.output, OutputSpec::Csl { .. }))
            .map(format_option)
            .collect(),
        SettingsCatalogueRequest::Formats => outputs::outputs()
            .iter()
            .filter(|entry| document_format(entry))
            .map(format_option)
            .collect(),
        SettingsCatalogueRequest::AppFormats => outputs::outputs()
            .iter()
            .filter(|entry| !entry.exports_records && !entry.zotero_items)
            .map(format_option)
            .collect(),
        SettingsCatalogueRequest::Locales => ibis_csl::styles("", 1, 0)
            .map_err(|_| ErrorCode::SourceUnavailable)?
            .locales
            .into_iter()
            .map(|locale| SettingsCatalogueOption {
                id: locale.tag,
                label: locale.native,
            })
            .collect(),
        SettingsCatalogueRequest::ZoteroProfiles => zotero_profiles()?
            .into_iter()
            .map(|name| SettingsCatalogueOption {
                id: name.clone(),
                label: name,
            })
            .collect(),
    };
    Ok(SettingsCatalogueResult { options })
}

fn reset_picker_keys(portable: &mut Portable) {
    portable.keys.retain(|_, keys| {
        keys.set_here(None);
        !keys.is_empty()
    });
}

fn page_rows(page: &declaration::Page) -> impl Iterator<Item = &declaration::Row> {
    page.groups.iter().flat_map(|group| &group.rows)
}

fn reset_page(owner: &Owner, opened: Option<&Opened>, page: SettingsPageId) -> Result<SettingsResult, EngineError> {
    use declaration::Action as A;
    let pages = declaration::platform_pages(Platform::HERE);
    let page = pages.iter().find(|pane| pane.id == page).ok_or(ErrorCode::BadInput)?;
    let (saved, _) = owner
        .change(|settings| {
            let portable = &mut settings.portable;
            let device = &mut settings.device;
            for row in page_rows(page) {
                match row.binding {
                    Binding::Preference { key } => reset_preference(portable, key),
                    Binding::Action {
                        key: A::ResetPickerKeys,
                    } => reset_picker_keys(portable),
                    Binding::Action {
                        key: A::ManagePinnedStyles,
                    } => portable.pinned_styles.clear(),
                    Binding::Action {
                        key: A::ChooseDefaultFormat,
                    } => portable.output = None,
                    Binding::Action { key: A::EditAppFormats } => device.app_outputs.retain(|entry| {
                        entry.app.system != crate::SYSTEM && entry.app.system != ibis_core::destination::System::Web
                    }),
                    Binding::Action {
                        key: A::ChooseCitationLocale,
                    } => portable.citation_locale = None,
                    Binding::Action {
                        key: A::ChooseZoteroProfile,
                    } => device.zotero_profile = None,
                    Binding::Action {
                        key: A::SetEditorEndpoint,
                    } => device.editor_endpoint = None,
                    // The shell owns registered shortcuts, login and updates. Permission grants
                    // belong to the destination, so a page reset cannot revoke them.
                    _ => {}
                }
            }
            Ok::<_, SettingsError>(())
        })
        .map_err(|error| settings_code(&error))?;
    Ok(result(&saved, owner.path(), opened))
}

fn changed_rows(
    settings: &Settings,
    preferences: &Preferences,
    keys: &[SettingsKey],
    has_formats: bool,
) -> Vec<SettingsRowId> {
    use declaration::Action as A;
    let defaults = self::preferences(&Portable::default());
    declaration::platform_pages(Platform::HERE)
        .iter()
        .flat_map(page_rows)
        .filter_map(|row| {
            let changed = match row.binding {
                Binding::Preference { key } => preferences.value(key) != defaults.value(key),
                Binding::Native {
                    key: Native::OpeningShortcut,
                } => settings.portable.shortcut.here().is_some(),
                Binding::PickerKey { command } => keys.iter().any(|key| key.command == command && key.custom),
                Binding::Action {
                    key: A::ManagePinnedStyles,
                } => !settings.portable.pinned_styles.is_empty(),
                Binding::Action {
                    key: A::ChooseDefaultFormat,
                } => settings.portable.output.is_some(),
                Binding::Action { key: A::EditAppFormats } => has_formats,
                Binding::Action {
                    key: A::ChooseCitationLocale,
                } => settings.portable.citation_locale.is_some(),
                Binding::Action {
                    key: A::ChooseZoteroProfile,
                } => settings.device.zotero_profile.is_some(),
                Binding::Action {
                    key: A::SetEditorEndpoint,
                } => settings.device.editor_endpoint.is_some(),
                _ => false,
            };
            changed.then_some(row.id)
        })
        .collect()
}

pub fn settings_backup(
    request: SettingsBackupRequest,
    owner: &Owner,
    import: bool,
) -> Result<SettingsBackupResult, EngineError> {
    let path = PathBuf::from(request.file);
    if !path.is_absolute() {
        return Err(ErrorCode::BadInput.into());
    }
    let run = || -> Result<(), crate::settings_backup::BackupError> {
        if import {
            let (_, plan) = crate::settings_backup::prepare(owner.path().to_owned(), path)?;
            if !plan.is_empty() {
                owner.restore(&plan)?;
            }
        } else {
            let text = crate::settings_backup::export_file(owner.path().to_owned(), ibis_core::VERSION)?;
            crate::settings_backup::save(&path, &text, true)?;
        }
        Ok(())
    };
    run().map_err(|error| crate::settings_backup::code(&error))?;
    Ok(SettingsBackupResult {
        message: word(if import {
            "settings-import-done"
        } else {
            "settings-export-done"
        }),
    })
}

fn result(settings: &Settings, file: &Path, opened: Option<&Opened>) -> SettingsResult {
    let portable = &settings.portable;
    let editor_on = settings.device.editor_endpoint.is_some();
    let custom = portable.keys_here();
    let mut effective = portable.effective_keys();
    let preferences = preferences(portable);
    let keys: Vec<_> = crate::keys::COMMANDS
        .into_iter()
        .map(|command| SettingsKey {
            command,
            keys: effective
                .remove(&crate::keys::Target::Command(command))
                .unwrap_or_default()
                .iter()
                .map(ToString::to_string)
                .collect(),
            custom: crate::keys::rebindable(command) && custom.contains_key(&command),
        })
        .collect();
    let app_formats: Vec<_> = settings
        .device
        .app_outputs
        .iter()
        .filter_map(|entry| {
            use ibis_core::destination::System;
            (entry.app.system == crate::SYSTEM || entry.app.system == System::Web).then_some(())?;
            Some(SettingsAppFormat {
                name: ibis_core::destination::lookup(&entry.app)
                    .map_or_else(|| entry.app.id.clone(), |app| app.name.to_owned()),
                app: entry.app.clone(),
                format: format_option(outputs::find(&entry.output)?),
            })
        })
        .collect();
    let changed_rows = changed_rows(settings, &preferences, &keys, !app_formats.is_empty());
    let about = crate::about::build();
    SettingsResult {
        preferences,
        changed_rows,
        default_format: portable.output.clone(),
        citation_locale: portable.citation_locale.clone(),
        zotero_profile: settings.device.zotero_profile.clone(),
        app_formats,
        pause_ai: settings.device.pause_ai,
        pinned_styles: portable
            .pinned_styles
            .iter()
            .filter_map(|id| outputs::find(id).map(format_option))
            .collect(),
        app_deliveries: crate::grants::Grants::beside(file)
            .delivery_apps(crate::SYSTEM)
            .unwrap_or_default(),
        shortcut: portable.shortcut.here().map(str::to_owned),
        keys,
        libraries: portable
            .library
            .iter()
            .map(|library| library_row(library, opened))
            .collect(),
        library_extensions: crate::library_file_extensions().map(str::to_owned).collect(),
        zotero_presence: None,
        previous_nightly_zotero: None,
        editor_endpoint: SettingsEditorEndpoint {
            on: editor_on,
            address: None,
            note: editor_on.then(|| word("citations-editor-unavailable")),
        },
        file: SettingsFile {
            path: file.to_string_lossy().into_owned(),
            note: unknown_note(settings),
        },
        version: ibis_core::VERSION.to_owned(),
        about_links: [
            ("about-website", crate::about::WEBSITE),
            ("about-source", crate::about::SOURCE),
            ("settings-about-changelog", crate::about::CHANGELOG),
            ("about-problem", crate::about::PROBLEMS),
            ("settings-about-privacy", crate::about::PRIVACY),
            ("settings-about-trademarks", crate::about::TRADEMARKS),
        ]
        .into_iter()
        .map(|(label, url)| AboutLink {
            label: word(label),
            url: url.to_owned(),
        })
        .collect(),
        build_commit: crate::about::BUILD_COMMIT.map(str::to_owned),
        version_label: about.label,
        build_channel: about.channel,
        build_number: about.number,
        licence: crate::about::LICENCE.to_owned(),
        key_refusal: None,
        reset_undo: None,
    }
}

/// A setting addressed by its saved key. Preferences resolve the same defaults
/// as Settings. Other declared keys report their value, or null when unset.
pub fn get_key(owner: &Owner, key: &str) -> Result<serde_json::Value, EngineError> {
    let loaded = owner.read();
    let saved = loaded.cites().map_err(settings_code)?;
    if let Some(preference) = Preference::ALL.iter().find(|preference| preference.file_key() == key) {
        return serde_json::to_value(preferences(&saved.portable).value(*preference))
            .map_err(|_| ErrorCode::Internal.into());
    }
    let pages = declaration::platform_pages(Platform::HERE);
    if !pages
        .iter()
        .flat_map(page_rows)
        .any(|row| row.settings_key.as_deref() == Some(key))
    {
        return Err(ErrorCode::BadInput.into());
    }
    match key {
        "editor_endpoint" => return Ok(serde_json::Value::Bool(saved.device.editor_endpoint.is_some())),
        "pause_ai" => return Ok(serde_json::Value::Bool(saved.device.pause_ai)),
        _ => {}
    }
    let saved = serde_json::to_value(saved).map_err(|_| ErrorCode::Internal)?;
    let pointer = format!("/{}", key.replace('.', "/"));
    Ok(saved.pointer(&pointer).cloned().unwrap_or_default())
}

/// Reuse the native validation and saved defaults for command-line changes.
pub fn set_key(owner: &Owner, key: &str, value: serde_json::Value) -> Result<(), EngineError> {
    let choice = || match &value {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::String(id) => Ok(Some(id.clone())),
        _ => Err(ErrorCode::BadInput),
    };
    let boolean = || value.as_bool().ok_or(ErrorCode::BadInput);
    let request = if let Some(preference) = Preference::ALL.iter().find(|preference| preference.file_key() == key) {
        let value = serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
        SettingsChangeRequest::Set {
            key: *preference,
            value,
        }
    } else {
        match key {
            "output" => SettingsChangeRequest::SetDefaultFormat { format: choice()? },
            "citation_locale" => SettingsChangeRequest::SetCitationLocale { locale: choice()? },
            "zotero_profile" => SettingsChangeRequest::SetZoteroProfile { profile: choice()? },
            "pause_ai" => SettingsChangeRequest::PauseAi { paused: boolean()? },
            "editor_endpoint" => SettingsChangeRequest::SetEditorEndpoint { on: boolean()? },
            _ => {
                let pages = declaration::platform_pages(Platform::HERE);
                let row = pages
                    .iter()
                    .flat_map(page_rows)
                    .find(|row| row.settings_key.as_deref() == Some(key))
                    .ok_or(ErrorCode::BadInput)?;
                match row.binding {
                    Binding::PickerKey { command } => SettingsChangeRequest::SetKey {
                        command,
                        binding: choice()?,
                    },
                    _ => return Err(ErrorCode::BadInput.into()),
                }
            }
        }
    };
    let saved = change_settings(request, owner, None, |_| Err(ErrorCode::BadInput.into()))?;
    if saved.key_refusal.is_some() {
        return Err(ErrorCode::BadInput.into());
    }
    if key == "recent_citations" {
        crate::recents::clear_disabled(owner.path()).map_err(|_| ErrorCode::SourceUnavailable)?;
    }
    Ok(())
}

/// The settings file for its editor, written first if it is not there yet.
/// A file Ibis cannot read is named too, with what is wrong, so it can be mended.
pub fn settings_file(owner: &Owner) -> Result<SettingsFile, EngineError> {
    owner.ensure_file().map_err(|problem| settings_code(&problem))?;
    let loaded = owner.read();
    let note = match loaded.cites() {
        Ok(settings) => unknown_note(settings),
        Err(problem) => crate::catalogue::text("settings-file-unreadable", None, &[("reason", &problem.to_string())]),
    };
    Ok(SettingsFile {
        path: owner.path().to_string_lossy().into_owned(),
        note,
    })
}

/// Names the settings this Ibis does not know; it keeps them in the file untouched.
fn unknown_note(settings: &Settings) -> Option<String> {
    let names: Vec<_> = settings.unknown.keys().map(String::as_str).collect();
    if names.is_empty() {
        return None;
    }
    crate::catalogue::text("settings-file-unknown", None, &[("names", &names.join(", "))])
}

/// One saved library as a Settings row: its name, its file, one status line
/// and the one fix that repairs it. Only a missing file is checked here; the
/// rest is what the picker found when it last opened the library.
fn library_row(library: &LibrarySetting, opened: Option<&Opened>) -> SettingsLibrary {
    let (name, file, missing) = match library {
        LibrarySetting::Bibtex(path) => {
            let probe = path.clone();
            (
                path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                Some(path.to_string_lossy().into_owned()),
                ibis_sources::inspect_io(move || probe.try_exists().ok()) == Some(Some(false)),
            )
        }
        LibrarySetting::Zotero(_) => (word("picker-native-zotero"), None, false),
    };
    let opened = opened.filter(|opened| opened.library() == library);
    let language = crate::catalogue::language();
    let (status, fix) = match opened {
        _ if missing => (word("settings-library-missing"), Some(PickerFix::LocateLibrary)),
        Some(Opened::Ready { references, .. }) => (
            crate::catalogue::count_in(language, "settings-library-ready", *references).unwrap_or_default(),
            None,
        ),
        Some(Opened::Failed {
            reason: Some(ErrorReason::ZoteroSharingOff),
            ..
        }) => (word("settings-library-sharing-off"), Some(PickerFix::ReloadLibrary)),
        // The file is back since the picker missed it; the next opening reads it.
        Some(Opened::Failed {
            reason: Some(ErrorReason::MissingFile),
            ..
        })
        | None => (word("settings-library-not-opened"), None),
        Some(Opened::Failed { .. }) => (word("settings-library-unreadable"), Some(PickerFix::ChooseLibrary)),
    };
    SettingsLibrary {
        name,
        file,
        missing,
        status,
        fix: fix.map(|id| SettingsFix {
            id,
            label: word(id.label_id()),
        }),
    }
}

/// A refused key says why, naming the command that already has it.
fn key_refusal(refusal: crate::keys::Refusal) -> String {
    use crate::keys::{Refusal, Target};
    match refusal {
        Refusal::Unreadable => word("settings-key-unreadable"),
        Refusal::NeedsModifier => {
            let platform = serde_json::to_value(crate::SYSTEM).ok();
            let platform = platform.as_ref().and_then(serde_json::Value::as_str).unwrap_or("other");
            crate::catalogue::text("settings-key-needs-modifier", None, &[("platform", platform)]).unwrap_or_default()
        }
        Refusal::System => word("settings-key-system"),
        Refusal::Taken(Target::Open) => word("settings-key-taken-open"),
        Refusal::Taken(Target::Command(command)) => crate::catalogue::text(
            "settings-key-taken",
            None,
            &[("command", &word(crate::keys::label_id(command)))],
        )
        .unwrap_or_default(),
    }
}

fn word(id: &str) -> String {
    crate::catalogue::text(id, None, &[]).unwrap_or_else(|| id.to_owned())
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
    fn resetting_picker_clears_its_marker_and_keeps_citing_choices() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let change = |request| change_settings(request, &owner, None, |_| unreachable!()).unwrap();

        let saved = change(SettingsChangeRequest::Set {
            key: Preference::RowYear,
            value: PreferenceValue::Switch(false),
        });
        assert!(saved.changed_rows.contains(&SettingsRowId::RowYear));
        change(SettingsChangeRequest::SetCitationLocale {
            locale: Some("fr-FR".into()),
        });

        let restored = change(SettingsChangeRequest::ResetPage {
            page: SettingsPageId::Picker,
        });
        assert!(restored.preferences.row_year);
        assert!(!restored.changed_rows.contains(&SettingsRowId::RowYear));
        assert_eq!(restored.citation_locale.as_deref(), Some("fr-FR"));
        assert_eq!(get_key(&owner, "pause_ai").unwrap(), serde_json::Value::Bool(false));
    }

    #[test]
    fn a_settings_file_that_cannot_be_made_is_refused_not_named() {
        let directory = tempfile::tempdir().unwrap();
        // The folder the file would go in is a file, so nothing can be written there.
        let blocked = directory.path().join("not-a-folder");
        std::fs::write(&blocked, "").unwrap();
        let owner = Owner::open(blocked.join("settings.json"));
        assert!(settings_file(&owner).is_err());
    }

    #[test]
    fn the_file_names_unknown_settings_and_reset_keeps_the_library_and_this_computers_data() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let owner = Owner::open(path.clone());
        let change = |request| change_settings(request, &owner, None, |_| Ok(0)).unwrap();

        // Nothing is written until an editor needs the file; then defaults are.
        let read = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        assert_eq!(read.file.path, path.to_string_lossy());
        assert!(!path.exists() && read.file.note.is_none());
        let file = settings_file(&owner).unwrap();
        assert_eq!(file.path, path.to_string_lossy());
        assert!(path.is_file() && file.note.is_none());

        // A file Ibis cannot read is still named, with what is wrong.
        std::fs::write(&path, "{ still editing").unwrap();
        let file = settings_file(&owner).unwrap();
        assert_eq!(file.path, path.to_string_lossy());
        assert!(file.note.is_some_and(|note| note.contains("can’t use this file")));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"{ still editing",
            "the editor gets the file as it is"
        );

        std::fs::write(
            &path,
            serde_json::json!({
                "schema_version": crate::settings::SCHEMA_VERSION,
                "library": {"bibtex": "/invented/library.bib"},
                "paste": false,
                "text_size": "larger",
                "keys": {"peek": {"macos": "F8", "windows": "F8", "linux": "F8"}},
                "picker_windows": {"invented-display": {"width": 700, "height": 500, "custom_size": true}},
                "writings": [],
                "invented_setting": true,
            })
            .to_string(),
        )
        .unwrap();
        let read = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        assert!(
            read.file
                .note
                .as_deref()
                .is_some_and(|note| note.contains("invented_setting"))
        );

        let reset = change(SettingsChangeRequest::ResetAll {});
        assert!(reset.file.note.is_none());
        assert_eq!(
            reset.preferences.paste,
            super::super::paste_default(cfg!(target_os = "linux"))
        );
        assert_eq!(reset.preferences.text_size, TextSize::DEFAULT);
        assert!(reset.keys.iter().all(|key| !key.custom));
        assert_eq!(reset.libraries.len(), 1);
        let saved = crate::settings::load(&path);
        let saved = saved.cites().unwrap();
        assert!(saved.device.picker_windows.is_empty() && saved.unknown.is_empty());
    }

    #[test]
    fn a_custom_key_is_saved_here_refused_when_taken_and_reset_to_the_default() {
        use ibis_core::contract::picker::PickerActionId::{Peek, Reload, Toggle};
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let set = |command, binding: Option<&str>| {
            change_settings(
                SettingsChangeRequest::SetKey {
                    command,
                    binding: binding.map(str::to_owned),
                },
                &owner,
                None,
                |_| Ok(0),
            )
            .unwrap()
        };
        let keys = |result: &SettingsResult, command| {
            let key = result.keys.iter().find(|key| key.command == command).unwrap();
            (key.keys.clone(), key.custom)
        };
        let reload = crate::keys::defaults(Reload, crate::SYSTEM)[0];
        // A custom key replaces the primary key; fixed aliases such as Linux's F9 stay.
        let custom: Vec<String> = std::iter::once("F8")
            .chain(crate::keys::defaults(Peek, crate::SYSTEM).iter().copied().skip(1))
            .map(str::to_owned)
            .collect();

        let saved = set(Peek, Some("f8"));
        assert_eq!(saved.key_refusal, None);
        assert_eq!(keys(&saved, Peek), (custom.clone(), true));

        let refused = set(Peek, Some(reload));
        assert!(
            refused
                .key_refusal
                .as_deref()
                .is_some_and(|text| text.contains("Reload"))
        );
        assert_eq!(keys(&refused, Peek), (custom, true));

        let reset = set(Peek, None);
        let defaults = crate::keys::defaults(Peek, crate::SYSTEM);
        assert_eq!(
            keys(&reset, Peek),
            (defaults.iter().map(|key| key.to_string()).collect(), false)
        );
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(directory.path().join("settings.json")).unwrap()).unwrap();
        assert!(written.get("keys").is_none(), "a reset key leaves no entry: {written}");

        // Keys that move the picker or deliver are not changed here.
        assert!(
            change_settings(
                SettingsChangeRequest::SetKey {
                    command: Toggle,
                    binding: Some("F8".into())
                },
                &owner,
                None,
                |_| Ok(0)
            )
            .is_err()
        );
    }

    #[test]
    fn each_library_row_says_its_state_and_offers_one_fix() {
        let directory = tempfile::tempdir().unwrap();
        let present = directory.path().join("invented.bib");
        std::fs::write(&present, "").unwrap();
        let file = LibrarySetting::Bibtex(present);
        let gone = LibrarySetting::Bibtex(directory.path().join("moved.bib"));
        let zotero = LibrarySetting::Zotero(ZoteroLibrary::User.into());
        let row = |library: &LibrarySetting, opened: Option<Opened>| {
            let row = library_row(library, opened.as_ref());
            (
                row.status,
                row.fix.map(|fix| (serde_json::to_value(fix.id).unwrap(), fix.label)),
            )
        };

        let ready = Opened::Ready {
            library: &file,
            references: 1204,
        };
        assert_eq!(row(&file, Some(ready)), ("Ready · 1204 references".into(), None));
        let one = Opened::Ready {
            library: &file,
            references: 1,
        };
        assert_eq!(row(&file, Some(one)).0, "Ready · 1 reference");
        // What the picker found about another library says nothing about this one.
        let other = Opened::Ready {
            library: &zotero,
            references: 3,
        };
        assert_eq!(row(&file, Some(other)), ("Opens with the picker".into(), None));
        assert_eq!(
            row(&gone, None),
            (
                "Can’t find this file".into(),
                Some(("locate-library".into(), "Find File…".into()))
            )
        );
        let sharing_off = Opened::Failed {
            library: &zotero,
            reason: Some(ErrorReason::ZoteroSharingOff),
        };
        assert_eq!(
            row(&zotero, Some(sharing_off)),
            (
                "Zotero isn’t sharing it".into(),
                Some(("reload-library".into(), "Reload Library".into()))
            )
        );
        let returned = Opened::Failed {
            library: &file,
            reason: Some(ErrorReason::MissingFile),
        };
        assert_eq!(row(&file, Some(returned)), ("Opens with the picker".into(), None));
        let unreadable = Opened::Failed {
            library: &file,
            reason: None,
        };
        assert_eq!(
            row(&file, Some(unreadable)),
            (
                "Can’t read this library".into(),
                Some(("choose-library".into(), "Choose Library…".into()))
            )
        );
    }

    #[test]
    fn lost_settings_read_replies_can_repeat_without_mutating() {
        for request in [SettingsReadRequest::Read {}, SettingsReadRequest::Discover {}] {
            let directory = tempfile::tempdir().unwrap();
            let owner = Owner::open(directory.path().join("settings.json"));
            let mutations = count_mutations(&owner);
            drop(read_settings(request, &owner, None).unwrap()); // First connection lost its reply.
            let retried = read_settings(request, &owner, None).unwrap();
            assert_eq!(
                retried.preferences.paste,
                super::super::paste_default(cfg!(target_os = "linux"))
            );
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
                value: PreferenceValue::Switch(cfg!(target_os = "linux")),
            },
            SettingsChangeRequest::SetEditorEndpoint { on: true },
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
                | SettingsChangeRequest::SetEditorEndpoint { .. }
                | SettingsChangeRequest::SetShortcut { .. }
                | SettingsChangeRequest::SetKey { .. }
                | SettingsChangeRequest::SetAppDelivery { .. }
                | SettingsChangeRequest::ResetPage { .. }
                | SettingsChangeRequest::ResetPickerKeys {}
                | SettingsChangeRequest::ClearHistory {}
                | SettingsChangeRequest::ClearAiActivity { .. }
                | SettingsChangeRequest::PauseAi { .. }
                | SettingsChangeRequest::SetAttachmentText { .. }
                | SettingsChangeRequest::SetAiSearch { .. }
                | SettingsChangeRequest::SetAiQueryLog { .. }
                | SettingsChangeRequest::SetPinnedStyle { .. }
                | SettingsChangeRequest::SetDefaultFormat { .. }
                | SettingsChangeRequest::SetAppFormat { .. }
                | SettingsChangeRequest::SetCitationLocale { .. }
                | SettingsChangeRequest::SetZoteroProfile { .. }
                | SettingsChangeRequest::ResetAll {}
                | SettingsChangeRequest::UndoReset { .. } => None,
                SettingsChangeRequest::ChooseFile { .. } | SettingsChangeRequest::CreateFile { .. } => {
                    Some(LibrarySetting::Bibtex(file.clone()))
                }
                SettingsChangeRequest::ChooseZotero {} => Some(LibrarySetting::Zotero(ZoteroLibrary::User.into())),
                SettingsChangeRequest::RestoreNightly {} => {
                    Some(LibrarySetting::Zotero(ZoteroLibrary::Group(42).into()))
                }
            };
            let editor_on = matches!(request, SettingsChangeRequest::SetEditorEndpoint { on: true });
            let expected_paste = match &request {
                SettingsChangeRequest::Set {
                    key: Preference::Paste,
                    value: PreferenceValue::Switch(on),
                } => *on,
                _ => super::super::paste_default(cfg!(target_os = "linux")),
            };
            let mutations = count_mutations(&owner);
            drop(
                change_settings(request, &owner, None, |candidate| {
                    assert_eq!(Some(candidate), expected_library.as_ref());
                    Ok(0)
                })
                .unwrap(),
            ); // The write committed before the connection lost its reply.

            let reopened = Owner::open(owner.path().to_owned());
            let saved = read_settings(SettingsReadRequest::Read {}, &reopened, None).unwrap();
            assert_eq!(saved.editor_endpoint.on, editor_on);
            assert_eq!(reopened.read().settings.portable.library, expected_library);
            assert_eq!(saved.preferences.paste, expected_paste);
            if expected_library.is_some() {
                assert_eq!(saved.libraries.len(), 1);
            }
            assert_eq!(mutations.load(Ordering::Relaxed), 1);
        }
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
    fn each_declared_choice_saves_and_an_unknown_id_or_key_leaves_the_library_usable() {
        use crate::settings::declaration::{Binding, Control, Platform, compile};
        use ibis_core::contract::Language;

        let declaration = compile(Platform::MacOS, Language::English).unwrap();
        let mut rows = declaration
            .pages
            .iter()
            .flat_map(|page| &page.groups)
            .flat_map(|group| &group.rows)
            .filter(|row| {
                matches!(
                    row.binding,
                    Binding::Preference {
                        key: Preference::Density
                    }
                )
            });
        let Control::Choice { options, default, .. } = rows.next().unwrap().control else {
            panic!("rows are a choice");
        };
        assert!(rows.next().is_none());

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let read = |owner: &Owner| read_settings(SettingsReadRequest::Read {}, owner, None).unwrap();
        let owner = Owner::open(path.clone());
        let set = |id: &str| SettingsChangeRequest::Set {
            key: Preference::Density,
            value: PreferenceValue::Choice(id.into()),
        };
        assert_eq!(read(&owner).preferences.density.id(), default);
        assert!(!path.exists());

        for option in options {
            let confirmed = change_settings(set(option.id), &owner, None, |_| panic!("rows only")).unwrap();
            assert_eq!(confirmed.preferences.density.id(), option.id);
            assert_eq!(read(&Owner::open(path.clone())).preferences.density.id(), option.id);
        }

        // A setting this Ibis no longer has stays in the file and changes nothing.
        let state = r#"{"schema_version":2,"search_glyph":"magnifier","library":{"zotero":"user"}}"#;
        std::fs::write(&path, state).unwrap();
        let confirmed = read(&owner);
        assert_eq!(confirmed.preferences.density, Density::default());
        assert_eq!(confirmed.libraries[0].name, "Zotero");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), state);
        let refused = change_settings(set("future-rows"), &owner, None, |_| panic!("rows only"));
        assert_eq!(refused.err().map(|error| error.code), Some(ErrorCode::BadInput));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), state);

        let other = directory.path().join("another.bib");
        std::fs::write(&other, "").unwrap();
        let saved = change_settings(
            SettingsChangeRequest::ChooseFile {
                file: other.to_str().unwrap().into(),
            },
            &owner,
            None,
            |_| Ok(7),
        )
        .unwrap();
        // The reply describes the replacement as the validator read it.
        assert_eq!(saved.libraries[0].status, "Ready · 7 references");
        let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(kept["search_glyph"], "magnifier");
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
            None,
            |_| Ok(0),
        )
        .unwrap();

        let selected = LibrarySetting::Zotero(ZoteroLibrary::User.into());
        let rejected = change_settings(SettingsChangeRequest::ChooseZotero {}, &owner, None, |candidate| {
            assert_eq!(candidate, &selected);
            Err(ErrorCode::SourceUnavailable.into())
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(existing))
        );

        let saved = change_settings(SettingsChangeRequest::ChooseZotero {}, &owner, None, |candidate| {
            assert_eq!(candidate, &selected);
            Ok(0)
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
        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, None, |candidate| {
            assert_eq!(serde_json::to_value(candidate).unwrap(), source);
            Err(ErrorCode::NotFound.into())
        });
        let rejected = rejected.err().unwrap();
        assert_eq!(rejected.code, ErrorCode::NotFound);
        assert_eq!(rejected.reason, Some(ErrorReason::SourceLibraryNotFound));
        assert!(!native.exists());

        let saved = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, None, |candidate| {
            assert_eq!(serde_json::to_value(candidate).unwrap(), source);
            Ok(0)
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
        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, None, |_| {
            owner
                .change(|settings| {
                    settings.portable.library = Some(LibrarySetting::Bibtex(file.clone()));
                    Ok::<_, SettingsError>(())
                })
                .unwrap();
            Ok(0)
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(file))
        );

        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, None, |_| {
            panic!("the native choice must win before validation")
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
    }
}
