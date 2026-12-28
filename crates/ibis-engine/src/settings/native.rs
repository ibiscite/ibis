use super::declaration::{self, Binding, Native, Platform};
use super::{Device, LibrarySetting, Owner, Portable, Settings, SettingsError, ZoteroLibrary, unless_default};
use crate::Cancellation;
use crate::keys::KeyCommand;
use crate::{catalogue, format, integrations, outputs};
use ibis_core::contract::OutputSpec;
use ibis_core::contract::integration::{SourceControl, SourceInfo};
use ibis_core::contract::picker::PickerFix;
use ibis_core::contract::settings::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::sync::MutexExt;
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
    let settings = loaded.cites().map_err(crate::settings::SettingsError::code)?;
    let mut result = result(settings, owner.path(), opened)?;
    result.reset_undo = owner
        .pending_edit_undo(settings)
        .map(|(token, seconds, message)| undo(token, seconds, message));
    if let SettingsReadRequest::Discover {} = request {
        if result.libraries.is_empty() {
            result.previous_nightly_zotero = match previous_nightly_zotero(owner.path()) {
                Ok(Some(_)) => Some(PreviousNightlyZotero::Available),
                Ok(None) => None,
                Err(_) => Some(PreviousNightlyZotero::Unreadable),
            };
        }
        let found = found_libraries(&result.libraries, integrations::discover());
        result.found_libraries = (!found.is_empty()).then_some(found);
        match integrations::find_zotero(true, &Cancellation::default()) {
            Ok(presence) => result.zotero_presence = Some(presence),
            // A slow local API does not remove an independent saved choice.
            Err(error) if error.code == ErrorCode::SourceUnavailable => (),
            Err(error) => return Err(error),
        }
        result.library_sources = Some(library_sources(&result));
    }
    Ok(result)
}

/// The ways to a library every system shows: the previous Nightly's Zotero once,
/// the Zotero app while it may be here, a file, a new file, then zotero.org.
fn library_sources(result: &SettingsResult) -> SettingsLibrarySources {
    use SettingsLibrarySourceId as Id;
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let previous = result.previous_nightly_zotero.as_ref();
    let zotero = result.zotero_presence.as_ref();
    let found = zotero.is_some_and(|presence| !matches!(presence, ZoteroPresence::Absent));
    let hint = match (previous, zotero) {
        (Some(PreviousNightlyZotero::Unreadable), _) => "picker-native-previous-zotero-unreadable",
        (_, None) => "app-failure-find-zotero",
        // Each way says for itself what it does.
        _ => "",
    };
    let mut sources = Vec::new();
    if matches!(previous, Some(PreviousNightlyZotero::Available)) {
        sources.push((Id::PreviousZotero, "picker-native-use-previous-zotero"));
    }
    let mut web = None;
    for source in integrations::controls() {
        match source.control {
            SourceControl::Zotero { web_label } => {
                if !matches!(zotero, Some(ZoteroPresence::Absent)) {
                    sources.push((Id::Zotero, source.label));
                }
                web = Some((Id::ZoteroWeb, web_label));
            }
            SourceControl::ChooseFile => {
                sources.extend([(Id::File, source.label), (Id::NewFile, "home-start-references")]);
            }
            SourceControl::OpenExport => (), // Each file has its own FoundLibrary row.
        }
    }
    sources.extend(web);
    // The ids are declared in the order they are shown.
    sources.sort_by_key(|(id, _)| *id as u8);
    SettingsLibrarySources {
        title: say("picker-native-choose-title"),
        hint: if hint.is_empty() { String::new() } else { say(hint) },
        sources: sources
            .into_iter()
            .map(|(id, label)| SettingsLibrarySource {
                id,
                label: say(label),
                first: id == Id::Zotero && found && result.libraries.is_empty(),
                line: say(match id {
                    Id::PreviousZotero => "choice-previous-zotero-line",
                    Id::Zotero if found => "choice-zotero-found-line",
                    Id::Zotero => "choice-zotero-line",
                    Id::ZoteroWeb => "choice-zotero-web-line",
                    Id::File => "choice-file-line",
                    Id::NewFile => "choice-new-file-line",
                }),
            })
            .collect(),
        manager: SettingsManagerLine {
            line: say("choice-manager-line"),
            link: say("choice-manager-link"),
            url: "https://www.zotero.org/".into(),
        },
        new_file: format!("{}.bib", say("home-references-filename")),
        cancel: say("writing-cancel"),
    }
}

/// Recent libraries and exported files that have not been chosen yet.
fn found_libraries(
    chosen: &[SettingsLibrary],
    files: Vec<(SourceInfo, ibis_sources::managers::FoundFile)>,
) -> Vec<FoundLibrary> {
    files
        .into_iter()
        .filter_map(|(source, found)| {
            let file = found.path.to_str()?.to_owned();
            if chosen
                .iter()
                .any(|library| library.file.as_deref() == Some(file.as_str()))
            {
                return None;
            }
            let app = catalogue::say(None, source.label, &[]);
            Some(FoundLibrary {
                name: ibis_sources::managers::display_name(&found.path),
                found_in: if found.from_preferences {
                    catalogue::say(None, "settings-found-in", &[("app", &app)])
                } else {
                    app
                },
                file,
            })
        })
        .collect()
}

/// Apply one change and answer with the settings as saved.
pub fn change_settings(
    request: SettingsChangeRequest,
    owner: &Owner,
    opened: Option<&Opened>,
    // Opens the replacement off to the side and counts its references.
    validate_library: impl FnOnce(&LibrarySetting, &Settings) -> Result<usize, EngineError>,
) -> Result<SettingsResult, EngineError> {
    let restore_nightly = matches!(request, SettingsChangeRequest::RestoreNightly {});
    // Opening can take time. Every replacement must still be based on the
    // selection we saw before opening, including the first Web selection.
    let edit_local_membership = matches!(request, SettingsChangeRequest::SetZoteroLibrary { .. });
    let before = matches!(
        request,
        SettingsChangeRequest::SetZoteroLibrary { .. }
            | SettingsChangeRequest::SetZoteroWebLibrary { .. }
            | SettingsChangeRequest::ChooseFile { .. }
            | SettingsChangeRequest::StartFile { .. }
            | SettingsChangeRequest::ChooseZotero {}
            | SettingsChangeRequest::RestoreNightly {}
            | SettingsChangeRequest::Enter {
                purpose: SettingsEntryPurpose::SharedBib,
                ..
            }
    )
    .then(|| owner.read());
    let library =
        match request {
            SettingsChangeRequest::NameProject { existing, name } => {
                use super::writings;
                let name = name.trim().to_owned();
                let (saved, _) = owner
                    .change(|settings| match existing {
                        Some(existing) => writings::rename(settings, &existing, name),
                        None => {
                            let format = outputs::or_default(settings.portable.output.as_deref()).output.clone();
                            writings::create(settings, name, format, None)
                        }
                    })
                    .map_err(project_error)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetProjectFormat { name, format } => {
                let output = outputs::find(&format)
                    .filter(|format| !format.exports_records && !format.zotero_items)
                    .ok_or(ErrorCode::BadInput)?
                    .output
                    .clone();
                let (saved, _) = owner
                    .change(|settings| {
                        let keep = super::writings::Bibliography::Keep;
                        super::writings::update(settings, &name, output, keep, None)
                    })
                    .map_err(project_error)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetProjectFile { name, file } => {
                use super::writings;
                let (saved, _) = owner
                    .change(|settings| {
                        let format = writings::find(settings, &name)?.format.clone();
                        let clear = file.is_none();
                        let file = writings::Bibliography::given(file.map(PathBuf::from), clear);
                        writings::update(settings, &name, format, file, None)
                    })
                    .map_err(project_error)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::RemoveProject { name } => {
                let (saved, _) = owner
                    .change(|settings| super::writings::remove(settings, &name))
                    .map_err(project_error)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::Set { key, value } => {
                // A value the row does not offer is refused before anything is written.
                if key == Preference::OnlineActions {
                    let on = bool::read(&value).ok_or(ErrorCode::BadInput)?;
                    return change(owner, opened, |portable| portable.set_online_actions(on));
                }
                set_preference(&mut Portable::default(), key, &value).ok_or(ErrorCode::BadInput)?;
                return change(owner, opened, |portable| {
                    let _ = set_preference(portable, key, &value);
                });
            }
            SettingsChangeRequest::SetAiSearch { app, enabled } => {
                if !crate::agent_apps::ids().any(|id| id == app) {
                    return Err(ErrorCode::BadInput.into());
                }
                let saved = save(owner, |settings| {
                    settings.device.edit_ai_access();
                    if enabled {
                        settings.device.ai_search_denied.remove(&app);
                        settings.device.ai_grants.entry(app).or_default().search =
                            Some(super::agent_access::attribution(SettingsGrantActor::Settings));
                    } else {
                        if let Some(grants) = settings.device.ai_grants.get_mut(&app) {
                            grants.search = None;
                        }
                        settings.device.ai_search_denied.insert(app);
                    }
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetAiEdits { app, library, enabled } => {
                if !crate::agent_apps::ids().any(|id| id == app) {
                    return Err(ErrorCode::BadInput.into());
                }
                let saved = save(owner, |settings| {
                    if super::agent_access::edit_library(settings).as_ref() == Some(&library) {
                        settings.device.ai_grants.entry(app).or_default().edits =
                            enabled.then(|| (library, super::agent_access::attribution(SettingsGrantActor::Settings)));
                    }
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetAiOutputs { app, enabled } => {
                if !crate::agent_apps::ids().any(|id| id == app) {
                    return Err(ErrorCode::BadInput.into());
                }
                let saved = save(owner, |settings| {
                    let grants = settings.device.ai_grants.entry(app).or_default();
                    grants.outputs_denied = !enabled;
                    grants.outputs = enabled.then(|| super::agent_access::attribution(SettingsGrantActor::Settings));
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetAiHighlights { app, enabled } => {
                if !super::agent_access::adding_app(&app) {
                    return Err(ErrorCode::BadInput.into());
                }
                let saved = save(owner, |settings| {
                    settings.device.ai_grants.entry(app).or_default().highlights =
                        enabled.then(|| super::agent_access::attribution(SettingsGrantActor::Settings));
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetProjectAppend { name, enabled } => {
                let (saved, ()) = owner
                    .change(|settings| super::writings::set_append(settings, &name, enabled))
                    .map_err(project_error)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetAiAdding { app, enabled } => {
                if !super::agent_access::adding_app(&app) {
                    return Err(ErrorCode::BadInput.into());
                }
                let saved = save(owner, |settings| {
                    settings.device.ai_grants.entry(app).or_default().adding_denied = !enabled;
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetAttachmentText { app, library, grant } => {
                super::agent_access::change_attachment(owner, app, library, grant, SettingsGrantActor::Settings)?;
                return read_settings(SettingsReadRequest::Read {}, owner, opened);
            }
            SettingsChangeRequest::SetOnlineService { service, on } => {
                return change_services(owner, opened, |services| {
                    if on {
                        services.insert(service);
                    } else {
                        services.remove(&service);
                    }
                });
            }
            SettingsChangeRequest::SetUniversityDomain { domain } => {
                let domain = domain
                    .map(|value| crate::online::university::domain(&value).ok_or(ErrorCode::BadInput))
                    .transpose()?;
                let saved = save(owner, |settings| {
                    if settings.device.university_domain != domain {
                        settings.device.university_domain = domain;
                        settings.device.university_library = None;
                    }
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetUniversityLibrary { decision } => {
                let (saved, ()) = owner.change(|settings| {
                    if let Some(token) = &decision
                        && token != "off"
                        && !crate::online::university::Library::offered(&settings.device)
                            .is_some_and(|library| library.token == *token)
                    {
                        return Err(EngineError::new(ErrorCode::BadInput));
                    }
                    settings.device.university_library = decision;
                    Ok(())
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetUnpaywallEmail { email } => {
                let email = match email.as_deref().map(str::trim) {
                    None | Some("") => None,
                    Some(email) => Some(unpaywall_email(email).ok_or(ErrorCode::BadInput)?),
                };
                return change(owner, opened, |portable| portable.unpaywall_email = email);
            }
            SettingsChangeRequest::SetAiQueryLog { enabled } => {
                let saved = save(owner, |settings| {
                    settings.device.ai_log_queries = enabled;
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ClearAiActivity { app } => {
                super::agent_access::clear(owner.path(), &app)?;
                return read_settings(SettingsReadRequest::Read {}, owner, opened);
            }
            SettingsChangeRequest::PauseAi { paused } => {
                let saved = save(owner, |settings| {
                    settings.device.edit_ai_access();
                    settings.device.pause_ai = paused;
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ClearHistory {} => {
                let saved = save(owner, |settings| settings.device.document_libraries.clear())?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ClearSearchHistory {} => {
                crate::recents::learning::clear(owner.path()).map_err(|_| ErrorCode::SourceUnavailable)?;
                return read_settings(SettingsReadRequest::Read {}, owner, opened);
            }
            SettingsChangeRequest::SetPinnedStyle { style, pinned } => {
                let saved = crate::picker::set_format_pin(owner, style, pinned)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ImportStyle { file } => {
                super::custom_styles::import(Path::new(&file))?;
                return read_settings(SettingsReadRequest::Read {}, owner, opened);
            }
            SettingsChangeRequest::KeepBib { file } => {
                let file = file.map(|file| crate::kept::accepts(Path::new(&file))).transpose()?;
                let saved = save(owner, |settings| {
                    settings.device.kept_bib = file;
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ReplaceKeptBib { confirm } => {
                let saved = owner.read();
                let file = saved.settings.device.kept_bib.clone().ok_or(ErrorCode::BadInput)?;
                crate::kept::replace(owner.path(), &file, &confirm)?;
                return read_settings(SettingsReadRequest::Read {}, owner, opened);
            }
            SettingsChangeRequest::InstallCli { directory } => {
                let mut saved = read_settings(SettingsReadRequest::Read {}, owner, opened)?;
                super::detail::install_cli(directory.as_deref())?;
                saved.notice = Some(crate::catalogue::say(None, "settings-tool-installed", &[]));
                return Ok(saved);
            }
            SettingsChangeRequest::ResetPage { page } => return reset_page(owner, opened, page),
            SettingsChangeRequest::ResetRow { row } => return reset_one(owner, opened, row),
            SettingsChangeRequest::ResetPickerKeys {} => {
                return change(owner, opened, reset_picker_keys);
            }
            SettingsChangeRequest::SetDefaultFormat { format } => {
                if let Some(id) = format.as_deref() {
                    crate::outputs::find(id)
                        .filter(|entry| document_format(entry))
                        .ok_or(ErrorCode::BadInput)?;
                }
                return change(owner, opened, |portable| portable.output = format);
            }
            SettingsChangeRequest::SetDefaultKeyFormat { format } => {
                if let Some(id) = format.as_deref() {
                    crate::outputs::find(id)
                        .filter(|entry| key_format(entry))
                        .ok_or(ErrorCode::BadInput)?;
                }
                return change(owner, opened, |portable| portable.key_output = format);
            }
            SettingsChangeRequest::FinishWelcome { place, practiced } => {
                let saved = save(owner, |settings| {
                    let memory = &mut settings.device.picker_notices;
                    if memory.welcome_practiced.is_some() {
                        return;
                    }
                    memory.welcome_practiced = Some(practiced);
                    if let Some(format) = declaration::key_format(place) {
                        settings.portable.key_output = Some(format.into());
                        // Show the key unless the person chose otherwise.
                        settings.portable.row_citekey.get_or_insert(true);
                    }
                    settings.device.documents_for_unlisted_apps = place == WritingPlace::Anywhere;
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::UseRecommended { on, login } => return use_recommended(owner, opened, on, login),
            SettingsChangeRequest::SetCitationLocale { locale } => {
                if let Some(locale) = locale.as_deref()
                    && !ibis_csl::locales().is_ok_and(|locales| locales.iter().any(|entry| entry.tag == locale))
                {
                    return Err(ErrorCode::BadInput.into());
                }
                return change(owner, opened, |portable| portable.citation_locale = locale);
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
                    .map_err(EngineError::from)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ForgetApp { app } => {
                use ibis_core::destination::System;
                if app.system != crate::SYSTEM && app.system != System::Web || app.normalized().is_empty() {
                    return Err(ErrorCode::BadInput.into());
                }
                owner.read().cites().map_err(crate::settings::SettingsError::code)?;
                if app.system != System::Web {
                    crate::grants::Grants::beside(owner.path())
                        .edit_delivery(&app, None)
                        .map_err(|_| ErrorCode::SourceUnavailable)?;
                }
                let saved = save(owner, |settings| {
                    settings.forget_app_output(&app);
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetZoteroProfile { profile } => {
                if let Some(profile) = profile.as_ref()
                    && !zotero_profiles()?.contains(profile)
                {
                    return Err(ErrorCode::BadInput.into());
                }
                let saved = save(owner, |settings| settings.device.zotero_profile = profile)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetZoteroBetterBibtex { enabled } => {
                let saved = save(owner, |settings| {
                    settings.device.zotero_better_bibtex = (!enabled).then_some(enabled);
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetOutsideFiles { enabled } => {
                let saved = save(owner, |settings| {
                    settings.device.edit_ai_access();
                    settings.device.attachment_text_outside_library = enabled;
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetZoteroLibrary { group, include } => {
                let loaded = before.as_ref().ok_or(ErrorCode::BadInput)?;
                let settings = loaded.cites().map_err(crate::settings::SettingsError::code)?;
                let Some(LibrarySetting::Zotero(current)) = &settings.portable.library else {
                    return Err(ErrorCode::BadInput.into());
                };
                if group.is_some_and(|id| id == 0 || i64::try_from(id).is_err()) {
                    return Err(ErrorCode::BadInput.into());
                }
                let member = group.map_or(ZoteroLibrary::User, ZoteroLibrary::Group);
                let mut libraries = current.libraries().to_vec();
                if include {
                    if !libraries.contains(&member) {
                        libraries.push(member);
                    }
                } else {
                    libraries.retain(|library| library != &member);
                }
                let choice = super::ZoteroLibraries::new(libraries).ok_or(ErrorCode::BadInput)?;
                LibrarySetting::Zotero(choice)
            }
            SettingsChangeRequest::SetZoteroWebLibrary { library, include } => {
                let library: super::WebLibrary = library.parse().map_err(|_| ErrorCode::BadInput)?;
                let loaded = before.as_ref().ok_or(ErrorCode::BadInput)?;
                let settings = loaded.cites().map_err(crate::settings::SettingsError::code)?;
                let mut libraries = match &settings.portable.library {
                    Some(LibrarySetting::ZoteroWeb(current)) => current.libraries().to_vec(),
                    _ => Vec::new(),
                };
                if include {
                    if !libraries.contains(&library) {
                        libraries.push(library);
                    }
                } else {
                    libraries.retain(|chosen| chosen != &library);
                }
                LibrarySetting::ZoteroWeb(super::WebLibraries::new(libraries).ok_or(ErrorCode::BadInput)?)
            }
            SettingsChangeRequest::Enter {
                purpose: SettingsEntryPurpose::SharedBib,
                text,
            } => LibrarySetting::SharedBib(
                text.parse()
                    .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::SharedBibAddress))?,
            ),
            // The password store is the engine's: the connection handles these.
            SettingsChangeRequest::ForgetAccount { .. }
            | SettingsChangeRequest::SyncZoteroWeb {}
            | SettingsChangeRequest::AskZotero {}
            | SettingsChangeRequest::Enter { .. } => {
                return Err(ErrorCode::BadInput.into());
            }
            SettingsChangeRequest::SetKey { row, binding } => {
                let command = KeyCommand::of_row(row)
                    .filter(|command| command.rebindable(crate::SYSTEM))
                    .ok_or(ErrorCode::BadInput)?;
                let (saved, refusal) = owner
                    .change(|settings| {
                        let portable = &mut settings.portable;
                        let binding = if let Some(key) = binding {
                            match crate::keys::check(
                                command,
                                &key,
                                crate::SYSTEM,
                                portable.shortcut.here(),
                                &portable.keys_here(),
                            ) {
                                // Nothing to take away from a command that has no key.
                                Ok(key) => Some(key)
                                    .filter(|key| !key.is_empty() || !command.defaults(crate::SYSTEM).is_empty()),
                                Err(refusal) => return Ok::<_, SettingsError>(Some(refusal)),
                            }
                        } else {
                            None
                        };
                        save_key(portable, command, binding);
                        Ok(None)
                    })
                    .map_err(EngineError::from)?;
                let mut reply = result(&saved, owner.path(), opened)?;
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
                            *endpoint = Some(super::EditorEndpoint::fresh().ok_or_else(|| {
                                std::io::Error::other("an editor endpoint token could not be created")
                            })?);
                        }
                        Ok::<_, SettingsError>(())
                    })
                    .map_err(EngineError::from)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetAppDelivery { app, choice } => {
                let loaded = owner.read();
                let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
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
                return result(saved, owner.path(), opened);
            }
            SettingsChangeRequest::ResetAll {} => {
                let (saved, token) = owner.reset_all().map_err(EngineError::from)?;
                return Ok(with_undo(
                    result(&saved, owner.path(), opened)?,
                    token,
                    "settings-reset-all-done",
                ));
            }
            SettingsChangeRequest::UndoReset { token } => {
                let saved = owner.undo_reset(token).map_err(EngineError::from)?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::SetBackupFolder { folder } => {
                let folder = folder.map(PathBuf::from);
                if folder.as_ref().is_some_and(|folder| !folder.is_absolute()) {
                    return Err(ErrorCode::BadInput.into());
                }
                // Saving names the folder; the save itself then writes the copy there,
                // unless another computer's copy waits for review.
                let saved = save(owner, |settings| {
                    settings.device.backup_folder = folder.as_deref().map(super::folder::written);
                    settings.device.backup_seen = None;
                    if folder.is_some() && settings.device.computer.is_none() {
                        settings.device.computer = Some(super::folder::new_computer());
                    }
                })?;
                return result(&saved, owner.path(), opened);
            }
            SettingsChangeRequest::ApplyFolderBackup { ref identity }
            | SettingsChangeRequest::KeepMySettings { ref identity } => {
                let apply = matches!(request, SettingsChangeRequest::ApplyFolderBackup { .. });
                let loaded = owner.read();
                let current = loaded.cites().map_err(SettingsError::code)?.clone();
                let folder = super::folder::folder(&current).ok_or(ErrorCode::BadInput)?;
                let offered = crate::settings_backup::within({
                    let current = current.clone();
                    move || match super::folder::state(&folder, &current) {
                        super::folder::State::Offer { backup, plan, identity } => {
                            Some((backup.fingerprint, plan, identity))
                        }
                        _ => None,
                    }
                })
                .ok_or(ErrorCode::SourceUnavailable)?;
                let (copy, plan, _) = offered
                    .filter(|(_, _, reviewed)| reviewed == identity)
                    .ok_or(SettingsError::Changed.code())?;
                let saved = if apply {
                    owner
                        .restore_offer(*plan, copy)
                        .map_err(|error| crate::settings_backup::code(&error))?
                } else {
                    owner
                        .change(|settings| {
                            if *settings != plan.current {
                                return Err(SettingsError::Changed);
                            }
                            settings.device.backup_seen = Some(copy);
                            Ok(())
                        })
                        .map_err(EngineError::from)?
                        .0
                };
                let mut reply = result(&saved, owner.path(), opened)?;
                reply.reset_undo = owner
                    .pending_edit_undo(&saved)
                    .filter(|_| apply)
                    .map(|(token, seconds, message)| undo(token, seconds, message));
                return Ok(reply);
            }
            SettingsChangeRequest::SetShortcut { binding } => {
                return change(owner, opened, |portable| portable.shortcut.set_here(binding));
            }
            SettingsChangeRequest::ChooseFile { file } => {
                let path = PathBuf::from(file);
                if !path.is_absolute() {
                    return Err(ErrorCode::BadInput.into());
                }
                let candidate = path.clone();
                let metadata =
                    ibis_sources::inspect_io(move || candidate.metadata()).ok_or(ErrorCode::SourceUnavailable)?;
                if metadata.is_ok_and(|metadata| !metadata.is_file() && !metadata.is_dir()) {
                    return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat));
                }
                LibrarySetting::Bibtex(path)
            }
            SettingsChangeRequest::StartFile { file } => {
                LibrarySetting::Bibtex(crate::write::start_file(Path::new(&file))?)
            }
            SettingsChangeRequest::ChooseZotero {} => LibrarySetting::Zotero(ZoteroLibrary::User.into()),
            SettingsChangeRequest::RestoreNightly {} => {
                let current = before.as_ref().ok_or(ErrorCode::BadInput)?;
                let settings = current.cites().map_err(crate::settings::SettingsError::code)?;
                if settings.portable.library.is_some() {
                    return Err(SettingsError::Changed.code().into());
                }
                previous_nightly_zotero(owner.path())?.ok_or_else(|| SettingsError::Changed.code())?
            }
        };
    let before = before.as_ref().ok_or(ErrorCode::BadInput)?;
    let before = before.cites().map_err(SettingsError::code)?;
    let references = validate_library(&library, before).map_err(|error| {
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
    let message = super::owner::LIBRARY_SWITCHED;
    let (saved, token) = owner
        .change_library_with_undo(|settings| {
            let portable = &mut settings.portable;
            if portable.library != before.portable.library || portable.search_library != before.portable.search_library
            {
                return Err(SettingsError::Changed);
            }
            if matches!(library, LibrarySetting::Zotero(_))
                && (settings.device.zotero_profile != before.device.zotero_profile
                    || settings.device.zotero_better_bibtex.unwrap_or(true)
                        != before.device.zotero_better_bibtex.unwrap_or(true))
            {
                return Err(SettingsError::Changed);
            }
            if !edit_local_membership && portable.library.as_ref() != Some(&library) {
                portable.search_library = None;
            }
            portable.library = Some(library.clone());
            Ok(())
        })
        .map_err(EngineError::from)?;
    Ok(with_undo(result(&saved, owner.path(), Some(&opened))?, token, message))
}

fn undo(token: u64, seconds: u32, message: &str) -> SettingsUndo {
    SettingsUndo {
        token,
        text: crate::catalogue::say(None, message, &[]),
        label: crate::catalogue::say(None, "picker-undo", &[]),
        seconds,
    }
}

fn with_undo(mut reply: SettingsResult, token: Option<u64>, message: &'static str) -> SettingsResult {
    reply.reset_undo = token.map(|token| undo(token, super::owner::RESET_UNDO_SECONDS, message));
    reply
}

/// On, turn on what Welcome recommends and remember which were off. Off, put
/// those back. With nothing remembered, the rest are as Ibis starts and only
/// Open at Login goes.
fn use_recommended(
    owner: &Owner,
    opened: Option<&Opened>,
    on: bool,
    login: bool,
) -> Result<SettingsResult, EngineError> {
    let mut remembered = owner.recommended.recover_lock();
    let switch = |portable: &mut Portable, key, on| {
        if key == Preference::OnlineActions {
            portable.set_online_actions(on);
        } else {
            let _ = set_preference(portable, key, &PreferenceValue::Switch(on));
        }
    };
    let mut turned_on = Vec::new();
    let mut reply = change(owner, opened, |portable| {
        if on {
            let now = preferences(portable);
            turned_on.extend(
                declaration::RECOMMENDED
                    .into_iter()
                    .filter(|key| now.value(*key) == PreferenceValue::Switch(false)),
            );
            for key in &turned_on {
                switch(portable, *key, true);
            }
        } else if let Some(before) = remembered.as_ref() {
            for key in &before.turned_on {
                switch(portable, *key, false);
            }
        }
    })?;
    if on {
        *remembered = Some(super::owner::Recommended { turned_on, login });
        reply.recommended_login = Some(true);
    } else {
        reply.recommended_login = Some(remembered.take().is_some_and(|before| before.login));
    }
    Ok(reply)
}

fn change(
    owner: &Owner,
    opened: Option<&Opened>,
    change: impl FnOnce(&mut Portable),
) -> Result<SettingsResult, EngineError> {
    let saved = save(owner, |settings| {
        change(&mut settings.portable);
    })?;
    changed(&saved, owner, opened)
}

fn change_services(
    owner: &Owner,
    opened: Option<&Opened>,
    edit: impl FnOnce(&mut std::collections::BTreeSet<OnlineService>),
) -> Result<SettingsResult, EngineError> {
    // Validate in the same transaction as the grant, even for a stale Settings page.
    let (saved, ()) = owner.change(|settings| {
        let services = settings.portable.edit_online_services();
        let lab = crate::online::catalogue_search::LAB.configured(&settings.device);
        // A stale, manually edited grant must not prevent revoking other grants.
        if lab.is_err() {
            services.remove(&OnlineService::Lab);
        }
        edit(services);
        if services.contains(&OnlineService::Lab) {
            lab?;
        }
        Ok::<_, EngineError>(())
    })?;
    changed(&saved, owner, opened)
}

fn changed(saved: &Settings, owner: &Owner, opened: Option<&Opened>) -> Result<SettingsResult, EngineError> {
    if !saved.portable.recent_citations() || !saved.portable.learn_search() {
        crate::recents::clear_disabled(owner.path()).map_err(|_| ErrorCode::SourceUnavailable)?;
    }
    result(saved, owner.path(), opened)
}

/// How a preference is kept in the saved file.
pub trait Saved {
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
    SearchIcon,
    OpeningPlacement
);

impl Saved for InterfaceLanguage {
    type As = String;
    fn saved(self) -> String {
        self.id().to_owned()
    }
}

macro_rules! saved_preferences {
    ($($variant:ident $field:ident: $type:ident $control:tt $row:tt,)*) => {
        /// Each preference as the saved settings resolve it.
        pub(crate) fn preferences(portable: &Portable) -> Preferences {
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
    match &previous
        .cites()
        .map_err(crate::settings::SettingsError::code)?
        .portable
        .library
    {
        Some(library @ LibrarySetting::Zotero(_)) => Ok(Some(library.clone())),
        _ => Ok(None),
    }
}

fn bad_choice() -> SettingsError {
    SettingsError::Invalid("the Settings choice is no longer available".into())
}

fn project_error(error: super::writings::WritingError) -> EngineError {
    use super::writings::WritingError;
    match error {
        WritingError::Settings(error) => error.code(),
        WritingError::NotFound => ErrorCode::NotFound,
        WritingError::InvalidName | WritingError::DuplicateName => {
            return EngineError::because(ErrorCode::BadInput, ErrorReason::ProjectName);
        }
        _ => ErrorCode::BadInput,
    }
    .into()
}

fn document_format(entry: &outputs::OutputInfo) -> bool {
    matches!(entry.output, OutputSpec::Csl { .. }) && !entry.exports_records
}

pub(super) fn key_format(entry: &outputs::OutputInfo) -> bool {
    matches!(entry.output, OutputSpec::Key { .. }) && !entry.exports_records && !entry.zotero_items
}

fn zotero_profiles() -> Result<Vec<String>, EngineError> {
    integrations::zotero_profile_choices(&Cancellation::default())
}

pub(super) fn format_option(entry: &outputs::OutputInfo) -> SettingsCatalogueOption {
    SettingsCatalogueOption {
        id: entry.id.clone(),
        label: crate::picker::output_name(entry, catalogue::language()),
    }
}

pub fn settings_catalogue(request: SettingsCatalogueRequest) -> Result<SettingsCatalogueResult, EngineError> {
    settings_catalogue_with(request, [])
}

pub(super) fn settings_catalogue_with<'a>(
    request: SettingsCatalogueRequest,
    priority: impl IntoIterator<Item = &'a str>,
) -> Result<SettingsCatalogueResult, EngineError> {
    let options = match request {
        SettingsCatalogueRequest::Styles { query } => {
            format_options_with_styles(query.as_deref(), priority, crate::picker::is_picker_format)
        }
        SettingsCatalogueRequest::Formats { query } => {
            format_options_with_styles(query.as_deref(), priority, document_format)
        }
        SettingsCatalogueRequest::AppFormats { query } => {
            format_options_with_styles(query.as_deref(), priority, |entry| {
                !entry.exports_records && !entry.zotero_items
            })
        }
        SettingsCatalogueRequest::Locales { query } => ibis_csl::locales()
            .map_err(|_| ErrorCode::SourceUnavailable)?
            .into_iter()
            .filter(|locale| {
                matches_choice(
                    query.as_deref().unwrap_or_default(),
                    &[&locale.tag, &locale.native, &locale.english],
                )
            })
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

fn format_options_with_styles<'a>(
    query: Option<&str>,
    priority: impl IntoIterator<Item = &'a str>,
    eligible: impl Fn(&outputs::OutputInfo) -> bool,
) -> Vec<SettingsCatalogueOption> {
    let mut options = format_options(query, priority, eligible);
    let mut seen = options
        .iter()
        .map(|option| option.id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    options.extend(outputs::search_styles(query.unwrap_or_default()).filter_map(|style| {
        seen.insert(style.id.clone()).then_some(SettingsCatalogueOption {
            id: style.id,
            label: style.title,
        })
    }));
    options
}

pub(super) fn format_options<'a>(
    query: Option<&str>,
    priority: impl IntoIterator<Item = &'a str>,
    eligible: impl Fn(&outputs::OutputInfo) -> bool,
) -> Vec<SettingsCatalogueOption> {
    let query = query.unwrap_or_default();
    let mut seen = std::collections::BTreeSet::new();
    priority
        .into_iter()
        .filter_map(outputs::find)
        .chain(outputs::offered())
        .filter(|entry| eligible(entry))
        .filter_map(|entry| {
            let option = format_option(&entry);
            (matches_choice(
                query,
                &[
                    &option.id,
                    &option.label,
                    entry.description.as_deref().unwrap_or_default(),
                ],
            ) && seen.insert(option.id.clone()))
            .then_some(option)
        })
        .collect()
}

fn matches_choice(query: &str, fields: &[&str]) -> bool {
    query
        .to_lowercase()
        .split_whitespace()
        .all(|term| fields.iter().any(|field| field.to_lowercase().contains(term)))
}

fn save_key(portable: &mut Portable, command: KeyCommand, binding: Option<String>) {
    let keys = portable.keys.entry(command).or_default();
    keys.set_here(binding);
    if keys.is_empty() {
        portable.keys.remove(&command);
    }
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
    let pages = declaration::platform_pages(Platform::HERE);
    let page = pages.iter().find(|pane| pane.id == page).ok_or(ErrorCode::BadInput)?;
    let message = "settings-page-reset-done";
    let (saved, token) = owner
        .change_with_undo(message, |settings| {
            let portable = &mut settings.portable;
            let device = &mut settings.device;
            for row in page_rows(page) {
                reset_row(portable, device, row);
            }
            Ok::<_, SettingsError>(())
        })
        .map_err(EngineError::from)?;
    Ok(with_undo(result(&saved, owner.path(), opened)?, token, message))
}

/// Puts one row back as it came. The shell owns login and updates, and
/// permission grants belong to the destination, so a reset cannot revoke them.
fn reset_row(portable: &mut Portable, device: &mut Device, row: &declaration::Row) {
    use SettingsRowId as R;
    match (&row.binding, row.id) {
        (Binding::Preference { key }, _) => {
            if *key == Preference::OnlineActions && portable.online_actions.is_some() {
                portable.edit_online_services();
            }
            reset_preference(portable, *key);
        }
        (Binding::Command, id) => {
            if let Some(command) = KeyCommand::of_row(id) {
                save_key(portable, command, None);
            }
        }
        (_, R::ResetPickerKeys) => reset_picker_keys(portable),
        (_, R::PinnedStyles) => portable.pinned_styles.clear(),
        (_, R::DefaultFormat) => portable.output = None,
        (_, R::DefaultKeyFormat) => portable.key_output = None,
        (_, R::AppFormats) => device.app_outputs.retain(|entry| {
            entry.app.system != crate::SYSTEM && entry.app.system != ibis_core::destination::System::Web
        }),
        (_, R::CitationLocale) => portable.citation_locale = None,
        (_, R::ZoteroProfile) => device.zotero_profile = None,
        (_, R::EditorEndpoint) => device.editor_endpoint = None,
        (
            Binding::Native {
                key: Native::OpeningShortcut,
            },
            _,
        ) if matches!(Platform::HERE, Platform::MacOS) => portable.shortcut.set_here(None),
        _ => {}
    }
}

fn reset_one(owner: &Owner, opened: Option<&Opened>, id: SettingsRowId) -> Result<SettingsResult, EngineError> {
    let pages = declaration::platform_pages(Platform::HERE);
    let row = pages
        .iter()
        .flat_map(page_rows)
        .find(|row| row.id == id)
        .ok_or(ErrorCode::BadInput)?;
    // Like any one change, it needs no undo: the row's own control changes it back.
    let saved = save(owner, |settings| {
        reset_row(&mut settings.portable, &mut settings.device, row);
    })?;
    result(&saved, owner.path(), opened)
}

fn changed_rows(
    settings: &Settings,
    preferences: &Preferences,
    keys: &[SettingsKey],
    has_formats: bool,
) -> Vec<SettingsRowId> {
    use SettingsRowId as R;
    let defaults = self::preferences(&Portable::default());
    declaration::platform_pages(Platform::HERE)
        .iter()
        .flat_map(page_rows)
        .filter_map(|row| {
            let changed = match (&row.binding, row.id) {
                (Binding::Preference { key }, _) => preferences.value(*key) != defaults.value(*key),
                (
                    Binding::Native {
                        key: Native::OpeningShortcut,
                    },
                    _,
                ) => settings.portable.shortcut.here().is_some(),
                (Binding::Command, id) => keys.iter().any(|key| key.row == Some(id) && key.custom),
                (_, R::PinnedStyles) => !settings.portable.pinned_styles.is_empty(),
                (_, R::DefaultFormat) => settings.portable.output.is_some(),
                (_, R::DefaultKeyFormat) => settings.portable.key_output.is_some(),
                (_, R::AppFormats) => has_formats,
                (_, R::CitationLocale) => settings.portable.citation_locale.is_some(),
                (_, R::ZoteroProfile) => settings.device.zotero_profile.is_some(),
                (_, R::EditorEndpoint) => settings.device.editor_endpoint.is_some(),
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
        message: crate::catalogue::say(
            None,
            if import {
                "settings-import-done"
            } else {
                "settings-export-done"
            },
            &[],
        ),
    })
}

/// The state words of the rows that open a page of their own.
fn row_states(settings: &Settings, folder: Option<&SettingsBackupFolder>) -> Vec<SettingsRowState> {
    declaration::LINK_ROWS
        .into_iter()
        .map(|row| {
            let id = match row {
                // A copy waiting in the backup folder shows where people look first.
                SettingsRowId::BackupFolder => {
                    let text = match folder {
                        Some(SettingsBackupFolder { offer: Some(_), .. }) => {
                            crate::catalogue::say(None, "settings-backup-folder-waiting", &[])
                        }
                        Some(folder) => folder
                            .problem
                            .as_ref()
                            .map_or_else(|| folder.name.clone(), |problem| format!("{} · {problem}", folder.name)),
                        None => crate::catalogue::say(None, "settings-backup-folder-none", &[]),
                    };
                    return SettingsRowState { row, text };
                }
                SettingsRowId::DefaultFormat | SettingsRowId::DefaultKeyFormat => {
                    let chosen = if row == SettingsRowId::DefaultFormat {
                        &settings.portable.output
                    } else {
                        &settings.portable.key_output
                    };
                    if let Some(id) = chosen {
                        let text = outputs::find(id).map_or_else(|| id.clone(), |entry| format_option(&entry).label);
                        return SettingsRowState { row, text };
                    }
                    "settings-format-default"
                }
                _ if settings.device.pause_ai => "settings-state-paused",
                _ => "settings-state-on",
            };
            SettingsRowState {
                row,
                text: crate::catalogue::say(None, id, &[]),
            }
        })
        .collect()
}

fn appearance_sample(portable: &Portable) -> Option<ibis_core::contract::picker::PickerRow> {
    use ibis_core::contract::{LibraryObject, SnapshotObject};
    static SAMPLE: std::sync::LazyLock<Option<SnapshotObject>> = std::sync::LazyLock::new(|| {
        let record = serde_json::from_value(serde_json::json!({
            "id": {"library":"sample", "key":"shore"},
            "citation_keys": [{"value":"okafor2019", "source":"bibtex"}],
            "csl": {
                "type":"article-journal", "title":"Shorelines in Motion",
                "author":[{"family":"Okafor"}, {"family":"Lin"}],
                "issued":{"date-parts":[[2019]]}, "container-title":"Coastal Studies",
                "DOI":"10.0000/shore", "keyword":"Tides"
            }
        }))
        .ok()?;
        SnapshotObject::new(LibraryObject::Record(record)).ok()
    });
    crate::picker::row(
        SAMPLE.as_ref()?,
        catalogue::language(),
        portable.picker_choices().details,
    )
}

fn result(settings: &Settings, file: &Path, opened: Option<&Opened>) -> Result<SettingsResult, EngineError> {
    let portable = &settings.portable;
    let backup_folder = folder_state(settings);
    let editor_on = settings.device.editor_endpoint.is_some();
    let custom = portable.keys_here();
    let mut effective = portable.effective_keys();
    let preferences = preferences(portable);
    let keys: Vec<_> = KeyCommand::all()
        .map(|command| {
            let row = command.row().filter(|_| command.rebindable(crate::SYSTEM));
            SettingsKey {
                row,
                keys: effective
                    .remove(&crate::keys::Target::Command(command))
                    .unwrap_or_default()
                    .iter()
                    .map(crate::keys::Binding::chord)
                    .collect(),
                custom: row.is_some() && custom.contains_key(&command),
            }
        })
        .collect();
    let app_formats: Vec<_> = settings
        .device
        .app_outputs
        .iter()
        .filter_map(|entry| {
            use ibis_core::destination::System;
            (entry.app.system == crate::SYSTEM || entry.app.system == System::Web).then_some(())?;
            let output = outputs::find(&entry.output)?;
            Some(SettingsAppFormat {
                name: ibis_core::destination::lookup(&entry.app)
                    .map_or_else(|| entry.app.id.clone(), |app| app.name.to_owned()),
                app: entry.app.clone(),
                format: format_option(&output),
            })
        })
        .collect();
    let changed_rows = changed_rows(settings, &preferences, &keys, !app_formats.is_empty());
    let about = crate::about::build();
    let feedback = |kind| crate::about::feedback(kind, None).url;
    let problem = feedback(ibis_core::contract::diagnostics::FeedbackKind::Problem);
    let idea = feedback(ibis_core::contract::diagnostics::FeedbackKind::Idea);
    let libraries: Vec<_> = portable
        .library
        .iter()
        .map(|library| library_row(library, opened))
        .collect();
    let source = libraries.first();
    let language = catalogue::language();
    Ok(SettingsResult {
        can_suggest_manuscript: portable.recent_citations() && !settings.device.document_libraries.is_empty(),
        copy_confirmation: crate::picker::delivery::copy_confirmation(language, portable.show_copy_receipt()),
        appearance_sample: appearance_sample(portable).ok_or(ErrorCode::Internal)?,
        tray_library: declaration::tray_library(
            language,
            source.map(|library| library.name.as_str()),
            source.and_then(|library| library.file.as_deref()),
            None,
            source.and_then(|library| library.fix.as_ref()).map(|fix| fix.id),
        ),
        tray_paste: declaration::tray_paste(language, preferences.paste),
        recent_copies: Vec::new(),
        preferences,
        changed_rows,
        default_format: portable.output.clone(),
        default_key_format: portable.key_output.clone(),
        projects: settings
            .device
            .writings
            .iter()
            .map(|project| SettingsProject {
                name: project.name.clone(),
                format: outputs::named(&project.format).as_deref().map(format_option),
                bibliography: project.bibliography.as_deref().map(crate::project_name),
                append_to_bibliography: project.appends(),
            })
            .collect(),
        citation_locale: portable.citation_locale.clone(),
        zotero_profile: settings.device.zotero_profile.clone(),
        zotero_web: match &portable.library {
            Some(LibrarySetting::ZoteroWeb(libraries)) => {
                libraries.libraries().iter().map(ToString::to_string).collect()
            }
            _ => Vec::new(),
        },
        zotero_selection: match &portable.library {
            Some(LibrarySetting::Zotero(libraries)) => Some(SettingsZoteroSelection {
                personal: libraries.libraries().contains(&ZoteroLibrary::User),
                groups: libraries
                    .libraries()
                    .iter()
                    .filter_map(|library| match library {
                        ZoteroLibrary::Group(id) => Some(*id),
                        ZoteroLibrary::User => None,
                    })
                    .collect(),
            }),
            _ => None,
        },
        zotero_better_bibtex: settings.device.zotero_better_bibtex.unwrap_or(true),
        outside_files: settings.device.attachment_text_outside_library,
        app_formats,
        pause_ai: settings.device.pause_ai,
        pinned_styles: portable
            .pinned_styles
            .iter()
            .filter_map(|id| outputs::find(id).as_deref().map(format_option))
            .collect(),
        app_deliveries: crate::grants::Grants::beside(file)
            .delivery_apps(crate::SYSTEM)
            .unwrap_or_default(),
        shortcut: portable.shortcut.here().map(str::to_owned),
        keys,
        home_shortcuts: crate::keys::home_shortcuts(&custom, crate::SYSTEM),
        libraries,
        library_extensions: crate::library_file_extensions().map(str::to_owned).collect(),
        zotero_presence: None,
        previous_nightly_zotero: None,
        found_libraries: None,
        library_sources: None,
        recommended_login: None,
        online_services: portable.online_services().into_iter().collect(),
        row_states: row_states(settings, backup_folder.as_ref()),
        first_run: settings.first_run(),
        unpaywall_email: portable.unpaywall_email.clone(),
        kept_bib: settings.device.kept_bib.as_ref().map(|file| file.display().to_string()),
        editor_endpoint: SettingsEditorEndpoint {
            on: editor_on,
            address: None,
            note: editor_on.then(|| crate::catalogue::say(None, "citations-editor-unavailable", &[])),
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
            ("about-problem", problem.as_str()),
            ("about-idea", idea.as_str()),
            ("settings-about-privacy", crate::about::PRIVACY),
            ("settings-about-trademarks", crate::about::TRADEMARKS),
        ]
        .into_iter()
        .map(|(label, url)| AboutLink {
            label: crate::catalogue::say(None, label, &[]),
            url: url.to_owned(),
        })
        .collect(),
        build_commit: crate::about::BUILD_COMMIT.map(str::to_owned),
        version_label: about.label,
        build_channel: about.channel,
        build_number: about.number,
        licence: crate::about::LICENCE.to_owned(),
        notice: None,
        key_refusal: None,
        reset_undo: None,
        backup_folder,
    })
}

/// A message that starts in lower case, as the terminal prints it after
/// "error: ", written as a sentence. Scripts without case are unchanged.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    letters
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// The backup folder as Settings shows it, read within the file deadline.
fn folder_state(settings: &Settings) -> Option<SettingsBackupFolder> {
    use super::folder::State;
    let folder = super::folder::folder(settings)?;
    let name = folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let state = crate::settings_backup::within({
        let settings = settings.clone();
        move || super::folder::state(&folder, &settings)
    });
    let say = |id: &str| crate::catalogue::say(None, id, &[]);
    let (offer, problem) = match state {
        None => (None, Some(say("settings-backup-folder-slow"))),
        Some(State::Missing) => (None, Some(say("settings-backup-folder-missing"))),
        Some(State::Empty | State::Current { .. }) => (None, None),
        // The terminal's message continues "error: "; Settings shows it as a sentence.
        Some(State::Unusable(error)) => (None, Some(sentence(&crate::settings_backup::message(&error)))),
        Some(State::Offer { backup, plan, identity }) => {
            let from = match backup.made_on {
                ibis_core::destination::System::Macos => "settings-backup-from-macos",
                ibis_core::destination::System::Windows => "settings-backup-from-windows",
                ibis_core::destination::System::Linux => "settings-backup-from-linux",
                ibis_core::destination::System::Web => "settings-backup-from-other",
            };
            let offer = SettingsFolderOffer {
                copy_fingerprint: backup.fingerprint,
                identity,
                text: say(from),
                saved_at: backup.origin.map_or(0, |origin| origin.saved_at),
                changes: plan.changes.iter().map(super::backup::described).collect(),
            };
            (Some(offer), None)
        }
    };
    Some(SettingsBackupFolder { name, offer, problem })
}

/// A setting addressed by its saved key. Preferences resolve the same defaults
/// as Settings. Other declared keys report their value, or null when unset.
pub fn get_key(owner: &Owner, key: &str) -> Result<serde_json::Value, EngineError> {
    let loaded = owner.read();
    let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
    if let Some(preference) = Preference::ALL.iter().find(|preference| preference.file_key() == key) {
        return serde_json::to_value(preferences(&saved.portable).value(*preference))
            .map_err(|_| ErrorCode::Internal.into());
    }
    let pages = declaration::platform_pages(Platform::HERE);
    if !structured_key(key)
        && !pages
            .iter()
            .flat_map(page_rows)
            .any(|row| row.settings_key.as_deref() == Some(key))
    {
        return Err(ErrorCode::BadInput.into());
    }
    match key {
        "university_library" => {
            let library = crate::online::university::Library::offered(&saved.device);
            let off = saved.device.university_library.as_deref() == Some("off");
            return Ok(serde_json::json!({
                "off": off,
                "suggestion": library.as_ref().map(|library| library.label()),
                "confirmed": library.as_ref().is_some_and(|library| library.confirmed(&saved.device)),
                "confirm": library.map(|library| library.token),
            }));
        }
        "editor_endpoint" => return Ok(serde_json::Value::Bool(saved.device.editor_endpoint.is_some())),
        "pause_ai" => return Ok(serde_json::Value::Bool(saved.device.pause_ai)),
        "zotero_better_bibtex" => {
            return Ok(serde_json::Value::Bool(
                saved.device.zotero_better_bibtex.unwrap_or(true),
            ));
        }
        "ai_log_queries" => return Ok(serde_json::Value::Bool(saved.device.ai_log_queries)),
        "attachment_text_outside_library" => {
            return Ok(serde_json::Value::Bool(saved.device.attachment_text_outside_library));
        }
        _ => {}
    }
    let saved = serde_json::to_value(saved).map_err(|_| ErrorCode::Internal)?;
    let pointer = format!("/{}", key.replace('.', "/"));
    Ok(saved.pointer(&pointer).cloned().unwrap_or_default())
}

/// Reuse the native validation and saved defaults for command-line changes.
pub fn set_key(owner: &Owner, key: &str, value: serde_json::Value) -> Result<(), EngineError> {
    if let Some((app, library)) = attachment_key(key) {
        let library = ibis_core::contract::LibraryId::new(library).map_err(|_| ErrorCode::BadInput)?;
        let grant = serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
        return super::agent_access::change_attachment(
            owner,
            Some(app.to_owned()),
            library,
            grant,
            SettingsGrantActor::CommandLine,
        );
    }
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
            "key_output" => SettingsChangeRequest::SetDefaultKeyFormat { format: choice()? },
            "citation_locale" => SettingsChangeRequest::SetCitationLocale { locale: choice()? },
            "zotero_profile" => SettingsChangeRequest::SetZoteroProfile { profile: choice()? },
            "zotero_better_bibtex" => SettingsChangeRequest::SetZoteroBetterBibtex { enabled: boolean()? },
            "attachment_text_outside_library" => SettingsChangeRequest::SetOutsideFiles { enabled: boolean()? },
            "pause_ai" => SettingsChangeRequest::PauseAi { paused: boolean()? },
            "ai_log_queries" => SettingsChangeRequest::SetAiQueryLog { enabled: boolean()? },
            "editor_endpoint" => SettingsChangeRequest::SetEditorEndpoint { on: boolean()? },
            "university_domain" => SettingsChangeRequest::SetUniversityDomain { domain: choice()? },
            "university_library" => SettingsChangeRequest::SetUniversityLibrary { decision: choice()? },
            "unpaywall_email" => SettingsChangeRequest::SetUnpaywallEmail { email: choice()? },
            "backup_folder" => SettingsChangeRequest::SetBackupFolder { folder: choice()? },
            "lab_catalogue" => {
                let lab: Option<crate::online::catalogue_search::LabCatalogue> =
                    serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
                if let Some(catalogue) = &lab {
                    catalogue.validate()?;
                }
                return change_device(owner, |settings| {
                    if settings.device.lab_catalogue != lab {
                        settings.portable.edit_online_services().remove(&OnlineService::Lab);
                        settings.device.lab_catalogue = lab;
                    }
                });
            }
            "bnf_endpoint" => {
                let address = choice()?;
                if let Some(url) = &address {
                    crate::online::catalogue_search::validate_endpoint(url, OnlineService::Bnf)?;
                }
                return change_device(owner, |settings| {
                    if settings.device.bnf_endpoint != address {
                        settings.portable.edit_online_services().remove(&OnlineService::Bnf);
                        settings.device.bnf_endpoint = address;
                    }
                });
            }
            "online_services" => {
                let services: std::collections::BTreeSet<OnlineService> =
                    serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
                return change_services(owner, None, |selected| *selected = services).map(drop);
            }
            "pinned_styles" => {
                let pins: Vec<String> = serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
                let unique = pins.iter().collect::<std::collections::HashSet<_>>();
                if unique.len() != pins.len()
                    || !pins
                        .iter()
                        .all(|id| outputs::find(id).is_some_and(|style| matches!(style.output, OutputSpec::Csl { .. })))
                {
                    return Err(ErrorCode::BadInput.into());
                }
                return change(owner, None, |portable| portable.pinned_styles = pins).map(drop);
            }
            "app_outputs" => {
                let apps: Vec<super::AppOutput> = serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
                let mut unique = std::collections::HashSet::new();
                if apps.len() > super::MAX_APP_OUTPUTS
                    || !apps.iter().all(|entry| {
                        let id = entry.app.normalized();
                        !id.is_empty()
                            && unique.insert((entry.app.system, id))
                            && outputs::find(&entry.output)
                                .is_some_and(|output| !output.exports_records && !output.zotero_items)
                    })
                {
                    return Err(ErrorCode::BadInput.into());
                }
                return change_device(owner, |settings| {
                    settings.device.app_outputs.clear();
                    for entry in apps {
                        settings.remember_app_output(&entry.app, entry.output);
                    }
                });
            }
            "library.zotero" => {
                let selection: super::ZoteroLibraries =
                    serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
                if selection.libraries().len() > ibis_sources::zotero_source::MAX_LIBRARIES
                    || selection.libraries().iter().any(|library| {
                        matches!(library, ZoteroLibrary::Group(id)
                        if *id == 0 || i64::try_from(*id).is_err())
                    })
                {
                    return Err(ErrorCode::BadInput.into());
                }
                return change(owner, None, |portable| {
                    portable.library = Some(LibrarySetting::Zotero(selection))
                })
                .map(drop);
            }
            "attachment_text" | "attachment_text_once" => {
                let ids: Vec<ibis_core::contract::LibraryId> =
                    serde_json::from_value(value).map_err(|_| ErrorCode::BadInput)?;
                let unique = ids.iter().collect::<std::collections::HashSet<_>>();
                if ids.len() > super::MAX_ATTACHMENT_TEXT || unique.len() != ids.len() {
                    return Err(ErrorCode::BadInput.into());
                }
                return change_device(owner, |settings| {
                    let device = &mut settings.device;
                    device.edit_ai_access();
                    let (selected, other) = if key == "attachment_text" {
                        (&mut device.attachment_text, &mut device.attachment_text_once)
                    } else {
                        (&mut device.attachment_text_once, &mut device.attachment_text)
                    };
                    other.retain(|id| !ids.contains(id));
                    *selected = ids;
                    device.attachment_text_grants.retain(|id, _| other.contains(id));
                    for id in selected {
                        device.attachment_text_grants.insert(
                            id.clone(),
                            super::agent_access::attribution(SettingsGrantActor::CommandLine),
                        );
                    }
                });
            }
            _ => {
                let pages = declaration::platform_pages(Platform::HERE);
                let row = pages
                    .iter()
                    .flat_map(page_rows)
                    .find(|row| row.settings_key.as_deref() == Some(key))
                    .ok_or(ErrorCode::BadInput)?;
                match row.binding {
                    Binding::Native {
                        key: Native::OpeningShortcut,
                    } => SettingsChangeRequest::SetShortcut { binding: choice()? },
                    Binding::Command => SettingsChangeRequest::SetKey {
                        row: row.id,
                        binding: choice()?,
                    },
                    _ => return Err(ErrorCode::BadInput.into()),
                }
            }
        }
    };
    let saved = change_settings(request, owner, None, |_, _| Err(ErrorCode::BadInput.into()))?;
    if saved.key_refusal.is_some() {
        return Err(ErrorCode::BadInput.into());
    }
    Ok(())
}

fn change_device(owner: &Owner, edit: impl FnOnce(&mut Settings)) -> Result<(), EngineError> {
    save(owner, edit).map(drop)
}

fn save(owner: &Owner, edit: impl FnOnce(&mut Settings)) -> Result<Settings, EngineError> {
    let (saved, ()) = owner.change(|settings| {
        edit(settings);
        Ok::<_, SettingsError>(())
    })?;
    Ok(saved)
}

/// An email address as Unpaywall takes it: one `@`, no spaces or controls.
fn unpaywall_email(email: &str) -> Option<String> {
    let (local, domain) = email.split_once('@')?;
    (email.len() <= 254
        && !local.is_empty()
        && domain.contains('.')
        && !domain.contains('@')
        && !email.chars().any(|c| c.is_whitespace() || c.is_control()))
    .then(|| email.to_owned())
}

fn structured_key(key: &str) -> bool {
    matches!(
        key,
        "pinned_styles"
            | "app_outputs"
            | "library.zotero"
            | "zotero_better_bibtex"
            | "attachment_text_outside_library"
            | "ai_log_queries"
            | "attachment_text"
            | "attachment_text_once"
            | "lab_catalogue"
            | "bnf_endpoint"
            | "online_services"
            | "university_library"
            | "university_domain"
            | "unpaywall_email"
    ) || attachment_key(key).is_some()
}

fn attachment_key(key: &str) -> Option<(&str, &str)> {
    let mut parts = key.split('.');
    if parts.next()? != "ai_grants" {
        return None;
    }
    let app = parts.next()?;
    if parts.next()? != "attachment_text" {
        return None;
    }
    let library = parts.next()?;
    (parts.next()? == "grant" && parts.next().is_none()).then_some((app, library))
}

/// The settings file for its editor, written first if it is not there yet.
/// A file Ibis cannot read is named too, with what is wrong, so it can be mended.
pub fn settings_file(owner: &Owner) -> Result<SettingsFile, EngineError> {
    owner.ensure_file().map_err(EngineError::from)?;
    let loaded = owner.read();
    let note = match loaded.cites() {
        Ok(settings) => sync_copies_note(owner.path()).or_else(|| unknown_note(settings)),
        Err(problem) => crate::catalogue::text("settings-file-unreadable", None, &[("reason", &problem.to_string())]),
    };
    Ok(SettingsFile {
        path: owner.path().to_string_lossy().into_owned(),
        note,
    })
}

/// Names the copies a sync service made beside the file, such as
/// `settings 2.json`. Ibis reads only settings.json and never merges them
/// (#1561). A stalled synced folder skips the warning after the file deadline.
fn sync_copies_note(path: &Path) -> Option<String> {
    let path = path.to_path_buf();
    let copies = crate::settings_backup::within(move || crate::settings::sync_conflicts(&path))?;
    if copies.is_empty() {
        return None;
    }
    crate::catalogue::text("settings-file-sync-copies", None, &[("names", &copies.join(", "))])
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
                crate::picker::library_display_name(
                    ibis_core::contract::LibraryKind::File,
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                ),
                Some(path.to_string_lossy().into_owned()),
                ibis_sources::inspect_io(move || probe.try_exists().ok()) == Some(Some(false)),
            )
        }
        LibrarySetting::Zotero(_) => (crate::catalogue::say(None, "picker-native-zotero", &[]), None, false),
        LibrarySetting::ZoteroWeb(_) => (
            crate::catalogue::say(None, "picker-native-zotero-web", &[]),
            None,
            false,
        ),
        LibrarySetting::SharedBib(bib) => (bib.name(), None, false),
    };
    let opened = opened.filter(|opened| opened.library() == library);
    let language = crate::catalogue::language();
    let (status, fix) = match opened {
        _ if missing => (
            crate::catalogue::say(None, "settings-library-missing", &[]),
            Some(PickerFix::LocateLibrary),
        ),
        Some(Opened::Ready { references, .. }) => (
            crate::catalogue::count_in(language, "settings-library-ready", *references).unwrap_or_default(),
            None,
        ),
        Some(Opened::Failed {
            reason: Some(ErrorReason::ZoteroSharingOff),
            ..
        }) => (
            crate::catalogue::say(None, "settings-library-sharing-off", &[]),
            Some(PickerFix::ReloadLibrary),
        ),
        // The file is back since the picker missed it; the next opening reads it.
        Some(Opened::Failed {
            reason: Some(ErrorReason::MissingFile),
            ..
        })
        | None => (crate::catalogue::say(None, "settings-library-not-opened", &[]), None),
        Some(Opened::Failed { .. }) => (
            crate::catalogue::say(None, "settings-library-unreadable", &[]),
            Some(match library {
                LibrarySetting::SharedBib(_) => PickerFix::ReloadLibrary,
                _ => PickerFix::ChooseLibrary,
            }),
        ),
    };
    SettingsLibrary {
        reload_after_settings: !matches!(library, LibrarySetting::SharedBib(_)),
        name,
        file,
        missing,
        status,
        fix: fix.map(|id| SettingsFix {
            id,
            label: crate::catalogue::say(None, id.label_id(), &[]),
        }),
    }
}

/// A refused key says why, naming the command that already has it.
fn key_refusal(refusal: crate::keys::Refusal) -> String {
    use crate::keys::{Refusal, Target};
    match refusal {
        Refusal::Unreadable => crate::catalogue::say(None, "settings-key-unreadable", &[]),
        Refusal::NeedsModifier => {
            let platform = crate::app_context::system_name(crate::SYSTEM);
            crate::catalogue::text("settings-key-needs-modifier", None, &[("platform", platform)]).unwrap_or_default()
        }
        Refusal::System => crate::catalogue::say(None, "settings-key-system", &[]),
        Refusal::Taken(Target::Open) => crate::catalogue::say(None, "settings-key-taken-open", &[]),
        Refusal::Taken(Target::Command(command)) => crate::catalogue::text(
            "settings-key-taken",
            None,
            &[("command", &crate::catalogue::say(None, command.label_id(), &[]))],
        )
        .unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::picker::PickerActionId;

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
    fn settings_offers_discovered_exports_and_hides_chosen_paths() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("My Collection.bib");
        std::fs::write(&path, include_str!("../../../../fixtures/bibtex/mendeley.bib")).unwrap();
        std::fs::write(folder.path().join("JabRef.bib"), "@book{new,title={Invented}}").unwrap();
        let chosen = library_row(&LibrarySetting::Bibtex(path), None);
        let files = integrations::discover_in(folder.path());
        let all = found_libraries(&[], files.clone());
        assert!(all.iter().any(|row| row.found_in == "Mendeley"));
        let offered = found_libraries(&[chosen], files);
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].name, "JabRef.bib");
        assert_eq!(
            offered[0].found_in,
            catalogue::say(None, "settings-manager-jabref", &[])
        );
    }

    #[test]
    fn turning_history_off_retries_failed_removal_before_it_can_be_enabled_again() {
        for enable in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let owner = Owner::open(directory.path().join("settings.json"));
            let path = directory.path().join("recents.json");
            std::fs::create_dir(&path).unwrap();
            assert!(set_key(&owner, "recent_citations", false.into()).is_err());
            assert!(!crate::settings::load(owner.path()).settings.portable.recent_citations());
            std::fs::remove_dir(&path).unwrap();
            let old = r#"{"groups":[{"app":"writer","document":null,"items":[]}],"search":[]}"#;
            std::fs::write(&path, old).unwrap();
            set_key(&owner, "recent_citations", enable.into()).unwrap();
            assert!(!crate::recents::List::open(path, true).has_history());
        }
    }

    #[test]
    fn resetting_picker_clears_its_marker_and_keeps_citing_choices() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let change = |request| change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();

        let saved = change(SettingsChangeRequest::Set {
            key: Preference::RowYear,
            value: PreferenceValue::Switch(false),
        });
        assert!(saved.changed_rows.contains(&SettingsRowId::RowYear));
        change(SettingsChangeRequest::SetCitationLocale {
            locale: Some("fr-FR".into()),
        });

        // Every system keeps the picker's rows on Citing, beside the citation language.
        let restored = change(SettingsChangeRequest::ResetPage {
            page: SettingsPageId::Citing,
        });
        assert!(restored.preferences.row_year);
        assert!(!restored.changed_rows.contains(&SettingsRowId::RowYear));
        assert_eq!(restored.citation_locale.as_deref(), None);
        assert_eq!(get_key(&owner, "pause_ai").unwrap(), serde_json::Value::Bool(false));
    }

    #[test]
    fn resetting_one_switch_restores_its_own_default() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let change = |request| change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();

        for key in [
            Preference::ShowTips,
            Preference::ShowCopyReceipt,
            Preference::ShowCopiedText,
        ] {
            change(SettingsChangeRequest::Set {
                key,
                value: PreferenceValue::Switch(false),
            });
        }
        let child = change(SettingsChangeRequest::ResetRow {
            row: SettingsRowId::ShowCopiedText,
        });
        assert!(child.preferences.show_copied_text);
        assert!(!child.preferences.show_copy_receipt);
        assert!(!child.preferences.show_tips);

        let parent = change(SettingsChangeRequest::ResetRow {
            row: SettingsRowId::ShowCopyReceipt,
        });
        assert!(parent.preferences.show_copy_receipt);
        assert!(parent.preferences.show_copied_text);
        assert!(!parent.preferences.show_tips);

        let independent = change(SettingsChangeRequest::ResetRow {
            row: SettingsRowId::ShowTips,
        });
        assert!(independent.preferences.show_tips);
    }

    #[test]
    fn resetting_one_shortcut_restores_its_default() {
        use SettingsRowId::{KeyPeek as Peek, KeyReload as Reload};
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let change = |request| change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();

        for (row, binding) in [(Peek, "F8"), (Reload, "F7")] {
            let saved = change(SettingsChangeRequest::SetKey {
                row,
                binding: Some(binding.into()),
            });
            assert!(saved.key_refusal.is_none());
            assert!(saved.keys.iter().any(|key| key.row == Some(row) && key.custom));
        }
        let restored = change(SettingsChangeRequest::ResetRow { row: Peek });
        let peek = restored.keys.iter().find(|key| key.row == Some(Peek)).unwrap();
        assert!(!peek.custom);
        assert_eq!(
            crate::keys::written(&peek.keys),
            crate::keys::defaults(PickerActionId::Peek, crate::SYSTEM)
        );
        assert!(restored.keys.iter().any(|key| key.row == Some(Reload) && key.custom));
        assert!(
            !owner
                .read()
                .settings
                .portable
                .keys
                .contains_key(&PickerActionId::Peek.into())
        );

        if matches!(Platform::HERE, Platform::MacOS) {
            let saved = change(SettingsChangeRequest::SetShortcut {
                binding: Some("Control+Command+R".into()),
            });
            assert!(saved.shortcut.is_some());
            let restored = change(SettingsChangeRequest::ResetRow {
                row: SettingsRowId::GeneralShortcut,
            });
            assert!(restored.shortcut.is_none());
            assert!(restored.keys.iter().any(|key| key.row == Some(Reload) && key.custom));
        }
    }

    #[test]
    fn welcome_saves_the_place_and_practice_once_even_without_a_library() {
        for (place, output, practiced) in [
            (WritingPlace::Word, None, true),
            (WritingPlace::Anywhere, None, false),
            (WritingPlace::Latex, Some("cite"), false),
            (WritingPlace::Markdown, Some("pandoc"), true),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let owner = Owner::open(directory.path().join("settings.json"));
            let finish = |place, practiced| {
                change_settings(
                    SettingsChangeRequest::FinishWelcome { place, practiced },
                    &owner,
                    None,
                    |_, _| unreachable!(),
                )
                .unwrap()
            };
            assert!(!finish(place, practiced).first_run);
            let saved = owner.read().settings;
            assert_eq!(saved.device.picker_notices.welcome_practiced, Some(practiced));
            assert_eq!(
                saved.device.documents_for_unlisted_apps,
                place == WritingPlace::Anywhere
            );
            assert_eq!(saved.portable.key_output.as_deref(), output);
            assert_eq!(saved.portable.output, None);
            assert_eq!(saved.portable.row_citekey(), output.is_some());
            assert_eq!(
                appearance_sample(&saved.portable)
                    .unwrap()
                    .full_byline
                    .contains("okafor2019"),
                output.is_some()
            );
            finish(WritingPlace::Latex, !practiced);
            finish(WritingPlace::Anywhere, !practiced);
            assert_eq!(owner.read().settings, saved);
        }
    }

    #[test]
    fn citing_rows_show_the_current_document_and_key_formats_even_when_ai_is_paused() {
        let mut settings = Settings::default();
        let shown = |settings: &Settings, id| {
            row_states(settings, None)
                .into_iter()
                .find(|state| state.row == id)
                .unwrap()
                .text
        };
        assert_eq!(
            shown(&settings, SettingsRowId::DefaultFormat),
            catalogue::say(None, "settings-format-default", &[])
        );
        settings.device.pause_ai = true;
        settings.portable.output = Some("ieee".into());
        settings.portable.key_output = Some("pandoc".into());
        assert_eq!(shown(&settings, SettingsRowId::DefaultFormat), "IEEE");
        assert_eq!(
            shown(&settings, SettingsRowId::DefaultKeyFormat),
            format_option(&outputs::find("pandoc").unwrap()).label
        );
        assert_eq!(
            shown(&settings, SettingsRowId::AiPermission),
            catalogue::say(None, "settings-state-paused", &[])
        );
    }

    #[test]
    fn anywhere_uses_the_document_style_in_gnome_text_editor() {
        use ibis_core::destination::{AppId, FormatKind, System};
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let editor = AppId {
            system: System::Linux,
            id: "gnome-text-editor".into(),
        };
        let scope = || crate::picker::read_format(&owner, Some(&editor), None).unwrap();
        assert_eq!(scope().format.as_deref(), Some("pandoc"));
        let change = |request| change_settings(request, &owner, None, |_, _| unreachable!()).unwrap();
        change(SettingsChangeRequest::FinishWelcome {
            place: WritingPlace::Anywhere,
            practiced: true,
        });
        assert_eq!(scope().format.as_deref(), Some("apa"));
        change(SettingsChangeRequest::SetDefaultFormat {
            format: Some("ieee".into()),
        });
        let chosen = scope();
        assert_eq!(chosen.kind, FormatKind::Documents);
        assert_eq!(chosen.format.as_deref(), Some("ieee"));
        assert_eq!(chosen.usual_format, chosen.format);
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
        let change = |request| change_settings(request, &owner, None, |_, _| Ok(0)).unwrap();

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
        assert!(saved.unknown.is_empty());
    }

    #[test]
    fn a_custom_key_is_saved_here_refused_when_taken_and_reset_to_the_default() {
        use SettingsRowId::KeyPeek as Peek;
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let set = |row, binding: Option<&str>| {
            change_settings(
                SettingsChangeRequest::SetKey {
                    row,
                    binding: binding.map(str::to_owned),
                },
                &owner,
                None,
                |_, _| Ok(0),
            )
            .unwrap()
        };
        let keys = |result: &SettingsResult, row| {
            let key = result.keys.iter().find(|key| key.row == Some(row)).unwrap();
            (crate::keys::written(&key.keys), key.custom)
        };
        let reload = crate::keys::defaults(PickerActionId::Reload, crate::SYSTEM)[0];
        // A custom key replaces the primary key; fixed aliases such as Linux's F9 stay.
        let custom: Vec<String> = std::iter::once("F8")
            .chain(
                crate::keys::defaults(PickerActionId::Peek, crate::SYSTEM)
                    .iter()
                    .copied()
                    .skip(1),
            )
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
        let defaults = crate::keys::defaults(PickerActionId::Peek, crate::SYSTEM);
        assert_eq!(
            keys(&reset, Peek),
            (defaults.iter().map(|key| key.to_string()).collect(), false)
        );
        let written: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(directory.path().join("settings.json")).unwrap()).unwrap();
        assert!(written.get("keys").is_none(), "a reset key leaves no entry: {written}");

        // Backspace takes the key away, and a Reader key saves the same way.
        assert_eq!(keys(&set(Peek, Some("Backspace")), Peek), (Vec::new(), true));
        let sidebar = SettingsRowId::KeyReaderSidebar;
        assert_eq!(keys(&set(sidebar, Some("F8")), sidebar), (vec!["F8".into()], true));
        let written = std::fs::read_to_string(directory.path().join("settings.json")).unwrap();
        assert_eq!(owner.read().settings.portable.keys.len(), 2, "{written}");
        // A command that never had a key has none to take away.
        let practice = SettingsRowId::KeyPractice;
        assert_eq!(keys(&set(practice, Some("Delete")), practice), (Vec::new(), false));

        // Only a row with a key takes one.
        assert!(
            change_settings(
                SettingsChangeRequest::SetKey {
                    row: SettingsRowId::Library,
                    binding: Some("F8".into())
                },
                &owner,
                None,
                |_, _| Ok(0)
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
    fn choose_library_offers_zotero_while_it_may_be_here_then_files_and_zotero_org() {
        use SettingsLibrarySourceId::*;
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let mut result = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        assert!(result.library_sources.is_none());
        let ids = |result: &SettingsResult| -> Vec<SettingsLibrarySourceId> {
            library_sources(result).sources.iter().map(|source| source.id).collect()
        };
        result.zotero_presence = Some(ZoteroPresence::Absent);
        assert_eq!(ids(&result), [File, NewFile, ZoteroWeb]);
        assert_eq!(library_sources(&result).hint, "");
        // Zotero that could not be checked may still be here.
        result.zotero_presence = None;
        assert_eq!(ids(&result), [Zotero, File, NewFile, ZoteroWeb]);
        assert!(library_sources(&result).sources.iter().all(|source| !source.first));
        // Found here, open or closed, it goes before files of other managers and says so.
        for presence in [
            ZoteroPresence::Available,
            ZoteroPresence::AccessOff,
            ZoteroPresence::Closed,
        ] {
            result.zotero_presence = Some(presence);
            let sources = library_sources(&result).sources;
            assert_eq!(sources[0].id, Zotero);
            assert!(sources[0].line.starts_with("Found on this computer."));
            let first: Vec<bool> = sources.iter().map(|source| source.first).collect();
            assert_eq!(first, [true, false, false, false]);
        }
        result.previous_nightly_zotero = Some(PreviousNightlyZotero::Available);
        assert_eq!(ids(&result), [PreviousZotero, Zotero, File, NewFile, ZoteroWeb]);
        let discovered = read_settings(SettingsReadRequest::Discover {}, &owner, None).unwrap();
        let sheet = discovered.library_sources.expect("a discovery read offers the choices");
        assert_eq!(sheet.sources.last().map(|source| source.id), Some(ZoteroWeb));
    }

    #[test]
    fn a_references_file_is_started_chosen_and_never_put_over_another() {
        let directory = crate::test_support::scratch().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let start = |file: &Path| {
            let file = file.to_string_lossy().into_owned();
            change_settings(SettingsChangeRequest::StartFile { file }, &owner, None, |library, _| {
                let LibrarySetting::Bibtex(path) = library else {
                    panic!("a file")
                };
                assert_eq!(std::fs::read(path).unwrap(), b"");
                Ok(0)
            })
        };
        let file = directory.path().join("References.bib");
        let chosen = start(&file).unwrap();
        assert_eq!(chosen.libraries[0].file.as_deref(), file.to_str());
        std::fs::write(&file, "@book{kept,title={Invented Tides}}\n").unwrap();
        let taken = start(&file).err().unwrap();
        assert_eq!(taken.reason, Some(ErrorReason::DestinationExists));
        assert!(std::fs::read_to_string(&file).unwrap().contains("Invented Tides"));
        assert!(start(Path::new("References.bib")).is_err());
        let ris = directory.path().join("References.ris");
        assert!(start(&ris).is_err() && !ris.exists());
    }

    #[test]
    fn the_recommended_switch_puts_back_what_it_changed() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let send = |request| {
            change_settings(request, &owner, None, |_, _| -> Result<usize, EngineError> {
                panic!("Not a library")
            })
            .unwrap()
        };
        let recommend = |on, login| {
            let reply = send(SettingsChangeRequest::UseRecommended { on, login });
            let values =
                declaration::RECOMMENDED.map(|key| reply.preferences.value(key) == PreferenceValue::Switch(true));
            (values, reply.recommended_login)
        };
        // Ibis starts with all of them on, so off only takes Open at Login away.
        assert_eq!(recommend(false, true), ([true; 3], Some(false)));
        send(SettingsChangeRequest::Set {
            key: Preference::RecentCitations,
            value: PreferenceValue::Switch(false),
        });
        assert_eq!(recommend(true, false), ([true; 3], Some(true)));
        assert_eq!(recommend(false, true), ([true, false, true], Some(false)));
        // Someone who already opened Ibis at login keeps it.
        assert_eq!(recommend(true, true), ([true; 3], Some(true)));
        assert_eq!(recommend(false, true), ([true, false, true], Some(true)));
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
    fn online_services_and_the_unpaywall_email_save_and_stay_out_of_backups() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let change = |request| change_settings(request, &owner, None, |_, _| Ok(0));
        assert!(
            change(SettingsChangeRequest::SetUnpaywallEmail {
                email: Some("not an email".into())
            })
            .is_err()
        );
        change(SettingsChangeRequest::SetUnpaywallEmail {
            email: Some(" reader@example.org ".into()),
        })
        .unwrap();
        let saved = change(SettingsChangeRequest::SetOnlineService {
            service: OnlineService::Unpaywall,
            on: true,
        })
        .unwrap();
        // The basic lookups a new profile has stay on beside it.
        let mut expected: Vec<_> = OnlineService::LOOKUP.into();
        expected.push(OnlineService::Unpaywall);
        assert_eq!(saved.online_services, expected);
        assert_eq!(saved.unpaywall_email.as_deref(), Some("reader@example.org"));
        let settings = owner.read().cites().unwrap().clone();
        assert!(settings.portable.online_service(OnlineService::Unpaywall));
        let backup = super::super::backup::export(&settings, "0.0.0").unwrap();
        assert!(
            !backup.contains("reader@example.org") && !backup.contains("unpaywall"),
            "{backup}"
        );
    }

    #[test]
    fn the_outside_files_switch_saves_on_this_computer_and_stays_out_of_backups() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let change = |request| change_settings(request, &owner, None, |_, _| Ok(0));
        let on = change(SettingsChangeRequest::SetOutsideFiles { enabled: true }).unwrap();
        assert!(on.outside_files);
        let settings = owner.read().cites().unwrap().clone();
        assert!(settings.device.attachment_text_outside_library);
        let backup = super::super::backup::export(&settings, "0.0.0").unwrap();
        assert!(!backup.contains("attachment_text_outside_library"), "{backup}");
        let off = change(SettingsChangeRequest::SetOutsideFiles { enabled: false }).unwrap();
        assert!(!off.outside_files);
    }

    #[test]
    fn choosing_a_library_also_ends_the_first_run() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("settings.json");
        let mut settings = Settings::default();
        assert!(result(&settings, &file, None).unwrap().first_run);
        settings.portable.library = Some(LibrarySetting::Bibtex(directory.path().join("invented.bib")));
        assert!(!result(&settings, &file, None).unwrap().first_run);
    }

    #[test]
    fn older_empty_service_selections_stay_empty_when_toggling_online_actions() {
        let directory = tempfile::tempdir().unwrap();
        for (file, initial) in [
            ("on.json", r#"{"schema_version":2,"online_actions":true}"#),
            ("off.json", r#"{"schema_version":2,"online_actions":false}"#),
        ] {
            let path = directory.path().join(file);
            std::fs::write(&path, initial).unwrap();
            let owner = Owner::open(path);
            let saved = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
            assert!(saved.online_services.is_empty());
            for on in [false, true] {
                let saved = change_settings(
                    SettingsChangeRequest::Set {
                        key: Preference::OnlineActions,
                        value: PreferenceValue::Switch(on),
                    },
                    &owner,
                    None,
                    |_, _| unreachable!(),
                )
                .unwrap();
                assert!(saved.online_services.is_empty());
            }
        }
    }

    #[test]
    fn disabling_the_last_service_survives_restart_and_restore() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let owner = Owner::open(path.clone());
        for service in OnlineService::LOOKUP {
            change_settings(
                SettingsChangeRequest::SetOnlineService { service, on: false },
                &owner,
                None,
                |_, _| Ok(0),
            )
            .unwrap();
        }
        drop(owner);
        let owner = Owner::open(path);
        for on in [false, true] {
            let saved = change_settings(
                SettingsChangeRequest::Set {
                    key: Preference::OnlineActions,
                    value: PreferenceValue::Switch(on),
                },
                &owner,
                None,
                |_, _| Ok(0),
            )
            .unwrap();
            assert!(saved.online_services.is_empty());
        }
        let mut other = Settings::default();
        other.portable.show_tips = Some(false);
        let copy = directory.path().join("copy.json");
        use super::super::backup;
        backup::save(&copy, &backup::export(&other, "0.0.0").unwrap(), false).unwrap();
        let plan = backup::plan(&owner.read().settings, &backup::read(&copy, false).unwrap(), |_| false);
        owner.restore(&plan).unwrap();
        assert!(owner.read().settings.portable.online_services().is_empty());
    }

    #[test]
    fn online_actions_bring_the_basic_lookups_the_first_time() {
        // A new profile looks up references online; the extras wait for their switch.
        let fresh = crate::settings::Portable::default();
        assert!(
            OnlineService::LOOKUP
                .iter()
                .all(|service| fresh.online_service(*service))
        );
        assert!(!fresh.online_service(OnlineService::Wayback) && !fresh.online_service(OnlineService::Orcid));
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let set = |on| {
            change_settings(
                SettingsChangeRequest::Set {
                    key: Preference::OnlineActions,
                    value: PreferenceValue::Switch(on),
                },
                &owner,
                None,
                |_, _| Ok(0),
            )
            .unwrap()
        };
        let saved = set(true);
        assert_eq!(saved.online_services, OnlineService::LOOKUP);
        change_settings(
            SettingsChangeRequest::SetOnlineService {
                service: OnlineService::Crossref,
                on: false,
            },
            &owner,
            None,
            |_, _| Ok(0),
        )
        .unwrap();
        set(false);
        let saved = set(true);
        assert!(
            !saved.online_services.contains(&OnlineService::Crossref),
            "a switch turned off stays off"
        );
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
            SettingsChangeRequest::SetZoteroWebLibrary {
                library: "user/475".into(),
                include: true,
            },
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
                | SettingsChangeRequest::ResetRow { .. }
                | SettingsChangeRequest::ResetPickerKeys {}
                | SettingsChangeRequest::ClearHistory {}
                | SettingsChangeRequest::ClearSearchHistory {}
                | SettingsChangeRequest::ClearAiActivity { .. }
                | SettingsChangeRequest::PauseAi { .. }
                | SettingsChangeRequest::SetAttachmentText { .. }
                | SettingsChangeRequest::SetAiSearch { .. }
                | SettingsChangeRequest::SetAiEdits { .. }
                | SettingsChangeRequest::SetAiOutputs { .. }
                | SettingsChangeRequest::SetAiAdding { .. }
                | SettingsChangeRequest::SetAiHighlights { .. }
                | SettingsChangeRequest::SetProjectAppend { .. }
                | SettingsChangeRequest::SetAiQueryLog { .. }
                | SettingsChangeRequest::SetOnlineService { .. }
                | SettingsChangeRequest::SetUniversityDomain { .. }
                | SettingsChangeRequest::SetUniversityLibrary { .. }
                | SettingsChangeRequest::SetUnpaywallEmail { .. }
                | SettingsChangeRequest::SetPinnedStyle { .. }
                | SettingsChangeRequest::ImportStyle { .. }
                | SettingsChangeRequest::InstallCli { .. }
                | SettingsChangeRequest::NameProject { .. }
                | SettingsChangeRequest::SetProjectFormat { .. }
                | SettingsChangeRequest::SetProjectFile { .. }
                | SettingsChangeRequest::RemoveProject { .. }
                | SettingsChangeRequest::SetDefaultFormat { .. }
                | SettingsChangeRequest::SetDefaultKeyFormat { .. }
                | SettingsChangeRequest::FinishWelcome { .. }
                | SettingsChangeRequest::UseRecommended { .. }
                | SettingsChangeRequest::SetAppFormat { .. }
                | SettingsChangeRequest::ForgetApp { .. }
                | SettingsChangeRequest::SetCitationLocale { .. }
                | SettingsChangeRequest::SetZoteroProfile { .. }
                | SettingsChangeRequest::SetZoteroBetterBibtex { .. }
                | SettingsChangeRequest::SetOutsideFiles { .. }
                | SettingsChangeRequest::KeepBib { .. }
                | SettingsChangeRequest::ReplaceKeptBib { .. }
                | SettingsChangeRequest::ResetAll {}
                | SettingsChangeRequest::StartFile { .. }
                | SettingsChangeRequest::SetBackupFolder { .. }
                | SettingsChangeRequest::ApplyFolderBackup { .. }
                | SettingsChangeRequest::KeepMySettings { .. }
                | SettingsChangeRequest::ForgetAccount { .. }
                | SettingsChangeRequest::SyncZoteroWeb {}
                | SettingsChangeRequest::AskZotero {}
                | SettingsChangeRequest::Enter { .. }
                | SettingsChangeRequest::UndoReset { .. } => None,
                SettingsChangeRequest::SetZoteroWebLibrary { .. } => Some(LibrarySetting::ZoteroWeb(
                    crate::settings::WebLibraries::new(vec![crate::settings::WebLibrary::User(475)]).unwrap(),
                )),
                SettingsChangeRequest::ChooseFile { .. } => Some(LibrarySetting::Bibtex(file.clone())),
                SettingsChangeRequest::ChooseZotero {} | SettingsChangeRequest::SetZoteroLibrary { .. } => {
                    Some(LibrarySetting::Zotero(ZoteroLibrary::User.into()))
                }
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
                change_settings(request, &owner, None, |candidate, _| {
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
    fn an_unknown_choice_or_setting_leaves_the_library_usable() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let read = |owner: &Owner| read_settings(SettingsReadRequest::Read {}, owner, None).unwrap();
        let owner = Owner::open(path.clone());
        let set = |id: &str| SettingsChangeRequest::Set {
            key: Preference::Density,
            value: PreferenceValue::Choice(id.into()),
        };

        // A setting this Ibis no longer has stays in the file and changes nothing.
        let state = r#"{"schema_version":2,"search_glyph":"magnifier","library":{"zotero":"user"}}"#;
        std::fs::write(&path, state).unwrap();
        let confirmed = read(&owner);
        assert_eq!(confirmed.preferences.density, Density::default());
        assert_eq!(confirmed.libraries[0].name, "Zotero");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), state);
        let refused = change_settings(set("future-rows"), &owner, None, |_, _| panic!("rows only"));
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
            |_, _| Ok(7),
        )
        .unwrap();
        // The reply describes the replacement as the validator read it.
        assert_eq!(saved.libraries[0].status, "Ready · 7 references");
        let kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(kept["search_glyph"], "magnifier");
        assert_eq!(saved.libraries[0].name, "another");
    }

    #[test]
    fn where_ibis_opens_is_a_mac_choice_and_its_default_stays_unwritten() {
        use crate::settings::declaration::{Binding, Control, PageId, Platform, compile};
        use ibis_core::contract::Language;
        use ibis_core::contract::settings::OpeningPlacement;

        let offered = |platform| {
            compile(platform, Language::English)
                .unwrap()
                .pages
                .into_iter()
                .flat_map(|page| page.groups.into_iter().map(move |group| (page.id, group)))
                .flat_map(|(page, group)| group.rows.into_iter().map(move |row| (page, row)))
                .find(|(_, row)| {
                    matches!(
                        row.binding,
                        Binding::Preference {
                            key: Preference::PickerPlacement
                        }
                    )
                })
        };
        let (page, row) = offered(Platform::MacOS).expect("the Mac offers Where Ibis opens");
        assert_eq!(page, PageId::General);
        let Control::Choice { options, default, .. } = row.control else {
            panic!("Where Ibis opens is a choice");
        };
        assert_eq!(default, "sentence");
        assert_eq!(
            options.iter().map(|option| option.id).collect::<Vec<_>>(),
            [
                "sentence",
                "centre",
                "side",
                "top-left",
                "top-right",
                "bottom-left",
                "bottom-right"
            ]
        );
        // Only the Mac picker places itself by this choice so far.
        assert!(offered(Platform::Windows).is_none());
        assert!(offered(Platform::Linux).is_none());

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        let read = || {
            read_settings(SettingsReadRequest::Read {}, &Owner::open(path.clone()), None)
                .unwrap()
                .preferences
                .picker_placement
        };
        let owner = Owner::open(path.clone());
        let set = |id: &str| {
            change_settings(
                SettingsChangeRequest::Set {
                    key: Preference::PickerPlacement,
                    value: PreferenceValue::Choice(id.into()),
                },
                &owner,
                None,
                |_, _| panic!("rows only"),
            )
        };
        let saved = || -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap() };
        assert_eq!(read(), OpeningPlacement::Sentence);
        assert!(!path.exists());

        set("top-left").unwrap();
        assert_eq!(saved()["picker_placement"], "top-left");

        // Choosing the default again leaves the file without the key.
        assert_eq!(
            set("sentence").unwrap().preferences.picker_placement,
            OpeningPlacement::Sentence
        );
        assert!(saved().get("picker_placement").is_none());
        assert_eq!(read(), OpeningPlacement::Sentence);
        assert_eq!(set("middle").err().map(|error| error.code), Some(ErrorCode::BadInput));
        assert!(saved().get("picker_placement").is_none());
    }

    #[test]
    fn zotero_must_validate_before_replacing_a_saved_library() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let cloud = directory.path().join("Cloud");
        std::fs::create_dir(&cloud).unwrap();
        change_settings(
            SettingsChangeRequest::SetBackupFolder {
                folder: Some(cloud.to_string_lossy().into_owned()),
            },
            &owner,
            None,
            |_, _| unreachable!(),
        )
        .unwrap();
        let backup = super::super::folder::file(&cloud);
        let existing = directory.path().join("invented.bib");
        change_settings(
            SettingsChangeRequest::ChooseFile {
                file: existing.to_string_lossy().into_owned(),
            },
            &owner,
            None,
            |_, _| Ok(0),
        )
        .unwrap();
        owner
            .change(|settings| {
                settings.portable.search_library = Some(false);
                Ok::<_, SettingsError>(())
            })
            .unwrap();

        let selected = LibrarySetting::Zotero(ZoteroLibrary::User.into());
        let mutations = count_mutations(&owner);
        let before = std::fs::read(&backup).unwrap();
        let rejected = change_settings(SettingsChangeRequest::ChooseZotero {}, &owner, None, |candidate, _| {
            assert_eq!(candidate, &selected);
            Err(ErrorCode::SourceUnavailable.into())
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
        assert_eq!(
            owner.read().settings.portable.library,
            Some(LibrarySetting::Bibtex(existing.clone()))
        );
        assert_eq!(mutations.load(Ordering::Relaxed), 0);
        assert_eq!(std::fs::read(&backup).unwrap(), before);

        let saved = change_settings(SettingsChangeRequest::ChooseZotero {}, &owner, None, |candidate, _| {
            assert_eq!(candidate, &selected);
            Ok(0)
        })
        .unwrap();
        assert_eq!(saved.libraries[0].name, "Zotero");
        assert_eq!(owner.read().settings.portable.library, Some(selected.clone()));
        assert_eq!(mutations.load(Ordering::Relaxed), 1);
        assert_eq!(
            super::super::backup::read(&backup, false).unwrap().settings.library,
            Some(selected)
        );

        let receipt = saved.reset_undo.unwrap();
        owner
            .change(|settings| {
                settings.portable.paste = Some(false);
                Ok::<_, SettingsError>(())
            })
            .unwrap();
        let read = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        assert_eq!(read.reset_undo.unwrap().token, receipt.token);
        let undone = change_settings(
            SettingsChangeRequest::UndoReset { token: receipt.token },
            &owner,
            None,
            |_, _| unreachable!(),
        )
        .unwrap();
        assert!(!undone.preferences.paste);
        let saved = owner.read().settings;
        assert_eq!(saved.portable.library, Some(LibrarySetting::Bibtex(existing)));
        assert_eq!(saved.portable.search_library, Some(false));
    }

    #[test]
    fn a_stale_web_replacement_cannot_overwrite_a_newer_selection() {
        use super::super::{WebLibraries, WebLibrary};
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let include = |library: &str| SettingsChangeRequest::SetZoteroWebLibrary {
            library: library.into(),
            include: true,
        };
        let selection = |libraries| LibrarySetting::ZoteroWeb(WebLibraries::new(libraries).unwrap());
        for personal in [None, Some(WebLibrary::User(475))] {
            let before = personal.map(|user| selection(vec![user]));
            let with_group = |group| selection(personal.into_iter().chain([WebLibrary::Group(group)]).collect());
            owner
                .change(|settings| {
                    settings.portable.library.clone_from(&before);
                    Ok::<_, SettingsError>(())
                })
                .unwrap();
            let rejected = change_settings(include("group/42"), &owner, None, |candidate, _| {
                assert_eq!(candidate, &with_group(42));
                change_settings(include("group/77"), &owner, None, |_, _| Ok(7)).unwrap();
                Ok(4)
            });
            assert_eq!(rejected.err().unwrap().code, SettingsError::Changed.code());
            assert_eq!(owner.read().settings.portable.library, Some(with_group(77)));
        }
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
        let rejected = change_settings(
            SettingsChangeRequest::RestoreNightly {},
            &owner,
            None,
            |candidate, _| {
                assert_eq!(serde_json::to_value(candidate).unwrap(), source);
                Err(ErrorCode::NotFound.into())
            },
        );
        let rejected = rejected.err().unwrap();
        assert_eq!(rejected.code, ErrorCode::NotFound);
        assert_eq!(rejected.reason, Some(ErrorReason::SourceLibraryNotFound));
        assert!(!native.exists());

        let saved = change_settings(
            SettingsChangeRequest::RestoreNightly {},
            &owner,
            None,
            |candidate, _| {
                assert_eq!(serde_json::to_value(candidate).unwrap(), source);
                Ok(0)
            },
        )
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
        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, None, |_, _| {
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

        let rejected = change_settings(SettingsChangeRequest::RestoreNightly {}, &owner, None, |_, _| {
            panic!("the native choice must win before validation")
        });
        assert_eq!(rejected.err().unwrap().code, ErrorCode::SourceUnavailable);
    }

    /// Two computers share one backup folder: each change lands there, the
    /// other computer is offered it with its changes listed, and Apply,
    /// Undo and Keep Mine work through the same requests Settings sends.
    #[test]
    fn a_backup_folder_offers_another_computers_settings_for_review() {
        let directory = tempfile::tempdir().unwrap();
        let cloud = directory.path().join("Cloud").join("Ibis");
        std::fs::create_dir_all(&cloud).unwrap();
        let folder = || SettingsChangeRequest::SetBackupFolder {
            folder: Some(cloud.to_string_lossy().into_owned()),
        };
        let open = |name: &str| Owner::open(directory.path().join(name).join("settings.json"));
        let (first, second) = (open("first"), open("second"));
        let ask = |owner: &Owner, request| change_settings(request, owner, None, |_, _| Ok(0)).unwrap();
        let shown = ask(&first, folder());
        assert!(
            shown
                .backup_folder
                .as_ref()
                .is_some_and(|folder| folder.name == "Ibis" && folder.offer.is_none())
        );
        assert!(
            super::super::folder::file(&cloud).exists(),
            "choosing the folder keeps a copy there"
        );
        ask(
            &first,
            SettingsChangeRequest::Set {
                key: Preference::ShowTips,
                value: PreferenceValue::Switch(false),
            },
        );
        // The second computer joins the folder and is offered the first one's change.
        let joined = ask(&second, folder());
        let offer = joined
            .backup_folder
            .unwrap()
            .offer
            .expect("the other computer's copy was not offered");
        assert_eq!(offer.changes.len(), 1);
        // An unset preference reads as its default, in the words its row uses.
        assert_eq!(
            (offer.changes[0].from.as_str(), offer.changes[0].to.as_str()),
            ("On", "Off")
        );
        assert!(
            read_settings(SettingsReadRequest::Read {}, &second, None)
                .unwrap()
                .preferences
                .show_tips,
            "nothing applies on its own"
        );
        // Apply changes this computer, with an Undo; the offer is gone.
        let applied = ask(
            &second,
            SettingsChangeRequest::ApplyFolderBackup {
                identity: offer.identity,
            },
        );
        assert!(!applied.preferences.show_tips);
        assert!(applied.backup_folder.unwrap().offer.is_none());
        assert!(second.read().settings.device.backup_seen.is_some());
        let predecessor = super::super::load(&second.path().with_extension("json.bak"));
        assert!(predecessor.settings.device.backup_seen.is_none());
        assert!(preferences(&predecessor.settings.portable).show_tips);
        let undo = applied.reset_undo.expect("Apply had no Undo");
        let undone = ask(&second, SettingsChangeRequest::UndoReset { token: undo.token });
        assert!(undone.preferences.show_tips);
        assert!(second.read().settings.device.backup_seen.is_none());
        // Undo offers the copy again, and Settings says one waits.
        let again = undone
            .backup_folder
            .unwrap()
            .offer
            .expect("Undo did not offer the copy again");
        assert_eq!(again.changes.len(), 1);
        assert!(
            undone
                .row_states
                .iter()
                .any(|state| state.row == SettingsRowId::BackupFolder && state.text == "Newer settings waiting")
        );
        // Keep Mine writes this computer's settings as the copy, so the first computer is offered them;
        // Keep Mine there leaves it as it is and is not asked again.
        ask(
            &second,
            SettingsChangeRequest::KeepMySettings {
                identity: again.identity,
            },
        );
        let offered = read_settings(SettingsReadRequest::Read {}, &first, None).unwrap();
        let identity = offered.backup_folder.unwrap().offer.unwrap().identity;
        let keep = SettingsChangeRequest::KeepMySettings { identity };
        let kept = ask(&first, keep.clone());
        assert!(!kept.preferences.show_tips);
        assert!(kept.backup_folder.unwrap().offer.is_none());
        // A second Keep Mine finds nothing left to decide.
        assert!(change_settings(keep, &first, None, |_, _| Ok(0)).is_err());
        // Stopping forgets the folder and leaves the copy for the other computers.
        let stopped = ask(&first, SettingsChangeRequest::SetBackupFolder { folder: None });
        assert!(stopped.backup_folder.is_none());
        assert!(super::super::folder::file(&cloud).exists());
        assert!(
            change_settings(
                SettingsChangeRequest::SetBackupFolder {
                    folder: Some("relative/folder".into())
                },
                &first,
                None,
                |_, _| Ok(0)
            )
            .is_err()
        );
        // The command line names the folder by its settings-file key.
        let path = cloud.to_string_lossy().into_owned();
        set_key(&first, "backup_folder", serde_json::Value::String(path)).unwrap();
        let stored = get_key(&first, "backup_folder").unwrap();
        assert_eq!(stored, serde_json::json!(super::super::folder::written(&cloud)));
        assert_eq!(
            super::super::resolve_path(stored.as_str().unwrap(), std::env::home_dir().as_deref()),
            cloud
        );
        assert_eq!(
            super::super::folder::folder(&first.read().settings).as_ref(),
            Some(&cloud)
        );
        set_key(&first, "backup_folder", serde_json::Value::Null).unwrap();
        assert_eq!(get_key(&first, "backup_folder").unwrap(), serde_json::Value::Null);
    }

    #[test]
    fn missing_backup_folder_warns_and_recovers() {
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let cloud = directory.path().join("cloud");
        std::fs::create_dir(&cloud).unwrap();
        set_key(&owner, "backup_folder", serde_json::json!(cloud)).unwrap();
        std::fs::remove_dir_all(&cloud).unwrap();
        set_key(&owner, "show_tips", serde_json::json!(false)).unwrap();
        let problem = || folder_state(&owner.read().settings).unwrap().problem;
        assert!(problem().is_some());
        let saved = read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap();
        assert!(
            saved
                .row_states
                .iter()
                .any(|row| row.row == SettingsRowId::BackupFolder && row.text.contains("missing"))
        );
        assert_eq!(
            crate::diagnostics::settings_reason(Some(&owner.read())),
            "backup-folder-missing"
        );
        assert!(!cloud.exists());
        std::fs::create_dir(&cloud).unwrap();
        assert!(problem().is_none());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !super::super::folder::file(&cloud).exists() {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    #[test]
    fn a_folder_decision_requires_the_reviewed_copy_and_local_settings() {
        use super::super::{backup, folder};
        let directory = tempfile::tempdir().unwrap();
        let owner = Owner::open(directory.path().join("settings.json"));
        let copy = folder::file(directory.path());
        let change = |request| change_settings(request, &owner, None, |_, _| Ok(0));
        let review = || {
            read_settings(SettingsReadRequest::Read {}, &owner, None)
                .unwrap()
                .backup_folder
                .unwrap()
                .offer
                .unwrap()
                .identity
        };
        let mut remote = Settings::default();
        remote.portable.show_tips = Some(false);
        let replace = |computer: &str, version: &str| {
            let origin = backup::Origin {
                computer: computer.into(),
                saved_at: 100,
            };
            let text = backup::export_from(&remote, version, Some(&origin)).unwrap();
            backup::save(&copy, &text, true).unwrap();
        };
        replace("first", "0.0.0");
        change(SettingsChangeRequest::SetBackupFolder {
            folder: Some(directory.path().to_string_lossy().into_owned()),
        })
        .unwrap();
        let reject_both = |identity: ibis_core::contract::Fingerprint| {
            let settings_before = std::fs::read(owner.path()).unwrap();
            let folder_before = std::fs::read(&copy).unwrap();
            for request in [
                SettingsChangeRequest::ApplyFolderBackup {
                    identity: identity.clone(),
                },
                SettingsChangeRequest::KeepMySettings { identity },
            ] {
                assert_eq!(change(request).err().unwrap().code, ErrorCode::SourceUnavailable);
            }
            assert_eq!(std::fs::read(owner.path()).unwrap(), settings_before);
            assert_eq!(std::fs::read(&copy).unwrap(), folder_before);
        };
        let original = review();
        replace("second", "0.0.0");
        reject_both(original);
        let same_second = review();
        // The computer, timestamp and displayed diff all match the old review.
        replace("second", "0.0.1");
        reject_both(same_second);
        let before_edit = review();
        change(SettingsChangeRequest::SetOutsideFiles { enabled: true }).unwrap();
        reject_both(before_edit);

        let predecessor = owner.path().with_extension("json.bak");
        std::fs::remove_file(&predecessor).unwrap();
        std::fs::create_dir(&predecessor).unwrap();
        let reviewed = review();
        reject_both(reviewed.clone());
        assert!(owner.read().settings.device.backup_seen.is_none());
        std::fs::remove_dir(predecessor).unwrap();

        let kept_copy = backup::read(&copy, false).unwrap().fingerprint;
        let kept = change(SettingsChangeRequest::KeepMySettings { identity: reviewed }).unwrap();
        assert!(kept.preferences.show_tips);
        assert!(kept.backup_folder.unwrap().offer.is_none());
        assert!(kept.reset_undo.is_none());
        assert_eq!(owner.read().settings.device.backup_seen, Some(kept_copy));
        replace("second", "0.0.2");
        let _new_review = review();
    }
}
