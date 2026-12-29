//! A native picker can remember a format only for its captured destination.
use crate::format::{self, FormatFrom};
use crate::outputs;
use crate::settings::{Owner, Settings, SettingsError};
use ibis_core::contract::picker::{
    PickerChangeFormatRequest, PickerFormatGroup, PickerFormatMenu, PickerFormatMenuRequest, PickerFormatOption,
    PickerFormatScope,
};
use ibis_core::contract::{EngineError, ErrorCode, Language};
use ibis_core::destination::{AppId, FormatKind};
use std::collections::BTreeSet;

/// Whether a scope still describes the saved settings for its destination.
pub fn scope_is_current(
    scope: &PickerFormatScope,
    saved: Option<&Settings>,
    app: Option<&AppId>,
    site: Option<&AppId>,
) -> bool {
    if matches!(scope.from, FormatFrom::Editor | FormatFrom::GoogleDocs) {
        return false;
    }
    let defaults = Settings::default();
    *scope == for_destination(saved.unwrap_or(&defaults), app, site)
}

pub(super) fn for_editor(request: &super::editors::Request) -> PickerFormatScope {
    PickerFormatScope {
        format: Some(request.format.id.clone()),
        from: if request.docs {
            FormatFrom::GoogleDocs
        } else {
            FormatFrom::Editor
        },
        kind: format::kind_of(&request.format.output),
        usual_format: Some(request.format.id.clone()),
        usual_suggested: false,
        remembers_for: None,
        remembered_for: None,
        project: None,
        requires_bibliography: false,
    }
}

pub(super) fn for_destination(saved: &Settings, app: Option<&AppId>, site: Option<&AppId>) -> PickerFormatScope {
    let choice = format::choose_at(saved, app, site);
    let usual = format::usual_at(saved, app, site);
    let project = choice.writing.map(|writing| writing.name);
    let requires_bibliography = project.as_ref().is_some_and(|name| {
        saved
            .device
            .writings
            .iter()
            .any(|writing| &writing.name == name && writing.bibliography.is_some())
    });
    PickerFormatScope {
        format: choice.id,
        from: choice.from,
        kind: usual.kind,
        usual_format: usual.id,
        usual_suggested: usual.from == FormatFrom::Suggestion,
        remembers_for: format::remembers_for(app, site).map(|owner| owner.id),
        remembered_for: (choice.from == FormatFrom::App)
            .then(|| format::remembered_for(saved, app, site).map(|owner| owner.id.clone()))
            .flatten(),
        project,
        requires_bibliography,
    }
}

pub(super) fn can_remember(entry: &outputs::OutputInfo) -> bool {
    !entry.exports_records && !entry.zotero_items
}

pub(crate) fn is_picker_format(entry: &outputs::OutputInfo) -> bool {
    !entry.zotero_items
}

pub(crate) fn set_format_pin(owner: &Owner, format: String, pinned: bool) -> Result<Settings, EngineError> {
    if !outputs::find(&format).as_deref().is_some_and(is_picker_format) {
        return Err(ErrorCode::BadInput.into());
    }
    let (saved, ()) = owner
        .change(|saved| {
            let pins = &mut saved.portable.pinned_styles;
            if pinned {
                if !pins.contains(&format) {
                    pins.push(format);
                }
            } else {
                pins.retain(|id| id != &format);
            }
            Ok::<_, SettingsError>(())
        })
        .map_err(|error| error.code())?;
    Ok(saved)
}

#[test]
fn browsing_a_pin_keeps_the_current_style_first_and_unique() {
    let mut saved = Settings::default();
    saved.portable.pinned_styles = vec!["ieee".into(), "apa".into()];
    let lang = Language::English;
    let choices = menu_choices(lang, None, None, &[], &saved);
    let menu = menu(
        lang,
        &PickerFormatMenuRequest {
            query: String::new(),
            revision: 1,
            selection: Some("ieee".into()),
        },
        choices,
        &for_destination(&saved, None, None),
        Some("apa"),
        &saved,
        false,
    );
    let ids: Vec<_> = menu
        .groups
        .iter()
        .flat_map(|group| &group.formats)
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(ids.first(), Some(&"apa"));
    assert_eq!(ids.len(), ids.iter().collect::<BTreeSet<_>>().len());
    assert_eq!(menu.preferred_selection.as_deref(), Some("ieee"));
}

/// The groups that rank before the bundled catalogue in the format menu.
pub(super) struct PickerFormatChoices {
    suggested: &'static str,
    pinned: Vec<String>,
    pinned_label: String,
    recent: Vec<String>,
    suggested_label: String,
    recent_label: String,
    more_label: String,
}

pub(super) fn menu_choices(
    language: Language,
    app: Option<&AppId>,
    site: Option<&AppId>,
    recent: &[String],
    saved: &Settings,
) -> PickerFormatChoices {
    let pinned = &saved.portable.pinned_styles;
    let suggested = format::suggestion_at(saved, app, site);
    let recent = recent
        .iter()
        .filter(|id| id.as_str() != suggested && !pinned.contains(id))
        .take(3)
        .cloned()
        .collect();
    PickerFormatChoices {
        suggested,
        pinned: pinned.to_vec(),
        pinned_label: crate::catalogue::say(language, "settings-pinned-styles", &[]),
        recent,
        suggested_label: crate::catalogue::say(language, "picker-why-suggested-label", &[]),
        recent_label: crate::catalogue::say(language, "palette-recent", &[]),
        more_label: crate::catalogue::say(language, "picker-formats-more", &[]),
    }
}

pub(super) fn menu(
    language: Language,
    request: &PickerFormatMenuRequest,
    choices: PickerFormatChoices,
    scope: &PickerFormatScope,
    current_format: Option<&str>,
    saved: &Settings,
    can_select_project: bool,
) -> PickerFormatMenu {
    use ibis_core::search::normalize;
    let query = &request.query;
    let mut groups: Vec<PickerFormatGroup> = Vec::new();
    let mut formats = super::picker_formats(language);
    for id in choices
        .pinned
        .iter()
        .chain(&choices.recent)
        .chain(&scope.format)
        .map(String::as_str)
        .chain(current_format)
    {
        if !formats.iter().any(|format| format.id == id)
            && let Some(entry) = outputs::find(id).filter(|entry| is_picker_format(entry))
        {
            formats.push(ibis_core::contract::picker::PickerFormat {
                id: id.to_owned(),
                name: super::output_name(&entry, language),
                forms: entry.forms.clone(),
                group: crate::catalogue::say(language, "picker-formatted-styles", &[]),
                once_only: entry.exports_records,
            });
        }
    }
    let rank = |id: &str| {
        if current_format == Some(id) {
            (0, 0)
        } else if let Some(index) = choices.pinned.iter().position(|pinned| pinned == id) {
            (1, index)
        } else if let Some(index) = choices.recent.iter().position(|recent| recent == id) {
            (2, index)
        } else if choices.suggested == id {
            (3, 0)
        } else {
            (4, 0)
        }
    };
    formats.sort_by_key(|format| rank(&format.id));
    let can_remember_for_app = scope.remembers_for.is_some() && scope.project.is_none();
    let terms = normalize(query);
    let bundled: Vec<_> = outputs::search_styles(query).collect();
    let mut seen = BTreeSet::new();
    let mut push = |label, option| {
        if groups.last().is_none_or(|group| group.label != label) {
            groups.push(PickerFormatGroup {
                label,
                formats: Vec::new(),
            });
        }
        if let Some(group) = groups.last_mut() {
            group.formats.push(option);
        }
    };
    for format in formats {
        let text = normalize(&format!("{} {}", format.name, format.id));
        if !terms.split_whitespace().all(|term| text.contains(term))
            && !bundled.iter().any(|style| style.id == format.id)
        {
            continue;
        }
        let label = match rank(&format.id).0 {
            0 if scope.project.is_some() && scope.format.as_deref() == current_format => crate::catalogue::say(
                language,
                "picker-format-active-project",
                &[("name", scope.project.as_deref().unwrap_or_default())],
            ),
            0 => crate::catalogue::say(language, "picker-format-current", &[]),
            1 => choices.pinned_label.clone(),
            2 => choices.recent_label.clone(),
            3 => choices.suggested_label.clone(),
            _ => format.group,
        };
        push(
            label,
            PickerFormatOption {
                pinned: choices.pinned.contains(&format.id),
                can_remember: can_remember_for_app && !format.once_only,
                id: format.id.clone(),
                name: format.name,
            },
        );
        seen.insert(format.id);
    }
    for style in bundled {
        // A common style can match its full CSL title instead of its short name.
        if seen.insert(style.id.clone()) {
            push(
                choices.more_label.clone(),
                PickerFormatOption {
                    pinned: choices.pinned.contains(&style.id),
                    can_remember: can_remember_for_app,
                    id: style.id,
                    name: style.title,
                },
            );
        }
    }
    let options = || groups.iter().flat_map(|group| &group.formats);
    let preferred_selection = [request.selection.as_deref(), current_format]
        .into_iter()
        .flatten()
        .find(|id| options().any(|option| option.id == *id))
        .or_else(|| options().next().map(|option| option.id.as_str()))
        .map(str::to_owned);
    PickerFormatMenu {
        groups,
        preferred_selection,
        projects: if can_select_project {
            saved
                .device
                .writings
                .iter()
                .map(|project| project.name.clone())
                .collect()
        } else {
            Vec::new()
        },
        project_label: crate::catalogue::say(language, "settings-project", &[]),
        no_project_label: crate::catalogue::say(language, "settings-project-none", &[]),
        locales: crate::settings::native::settings_catalogue(
            ibis_core::contract::settings::SettingsCatalogueRequest::Locales {
                query: Some(query.into()),
            },
        )
        .map_or_else(|_| Vec::new(), |catalogue| catalogue.options),
        locale_label: crate::catalogue::say(language, "settings-citation-locale", &[]),
        default_locale_label: crate::catalogue::say(language, "settings-citation-style-default", &[]),
        remembered_format: scope
            .remembered_for
            .as_ref()
            .and(scope.format.as_ref())
            .and_then(|id| outputs::find(id).map(|format| super::output_name(&format, language))),
        remember_label: scope
            .remembers_for
            .as_deref()
            .filter(|_| can_remember_for_app)
            .map(|id| {
                match ibis_core::destination::lookup(&ibis_core::destination::AppId::named(id, crate::SYSTEM))
                    .map(|app| app.name.to_owned())
                {
                    Some(name) => crate::catalogue::say(language, "picker-why-make-default-for", &[("app", &name)]),
                    None => crate::catalogue::say(language, "picker-format-remember-app", &[]),
                }
            }),
    }
}

/// The format scope the captured destination has now.
pub fn read_format(owner: &Owner, app: Option<&AppId>, site: Option<&AppId>) -> Result<PickerFormatScope, EngineError> {
    let saved = owner.read();
    Ok(for_destination(
        saved.cites().map_err(crate::settings::SettingsError::code)?,
        app,
        site,
    ))
}

/// Remember or forget the format for the captured destination, if the scope
/// the shell saw is still current.
pub fn change_format(
    request: PickerChangeFormatRequest,
    owner: &Owner,
    app: Option<&AppId>,
    site: Option<&AppId>,
) -> Result<PickerFormatScope, EngineError> {
    let scope = |saved: &Settings| for_destination(saved, app, site);
    use PickerChangeFormatRequest::*;
    let target = format::remembers_for(app, site);
    let eligible = |id| outputs::find(id).filter(|entry| can_remember(entry));
    if let Pin { format, pinned } = request {
        return set_format_pin(owner, format, pinned).map(|settings| scope(&settings));
    }
    let expected = match &request {
        Remember { expected, format } if target.is_some() && eligible(format).is_some() => expected,
        Forget { expected } if target.is_some() && expected.remembered_for.is_some() => expected,
        MakeUsual { expected, format }
            if target.is_none()
                && eligible(format).is_some_and(|entry| format::kind_of(&entry.output) == expected.kind) =>
        {
            expected
        }
        SelectProject { expected, .. } if app.is_some_and(|app| app.system != ibis_core::destination::System::Web) => {
            expected
        }
        _ => return Err(ErrorCode::BadInput.into()),
    };
    let (_, next) = owner
        .change(|saved| {
            let current = scope(saved);
            if &current != expected || (current.project.is_some() && !matches!(request, SelectProject { .. })) {
                return Ok::<_, SettingsError>(None);
            }
            match (&target, &request) {
                (Some(target), Remember { format, .. }) => saved.remember_app_output(target, format.clone()),
                (_, Forget { .. }) => format::forget_at(saved, app, site),
                (_, MakeUsual { format, .. }) => {
                    let usual = match current.kind {
                        FormatKind::Documents => &mut saved.portable.output,
                        FormatKind::Keys => &mut saved.portable.key_output,
                    };
                    *usual = Some(format.clone());
                }
                (_, SelectProject { project, .. }) => {
                    let Some(app) = app else { return Ok(None) };
                    let binding = crate::app_context::app_key(app);
                    if let Some(project) = project {
                        if crate::settings::writings::find(saved, project).is_err() {
                            return Ok(None);
                        }
                        saved.device.writing_apps.insert(binding, project.clone());
                    } else {
                        saved.device.writing_apps.remove(&binding);
                    }
                }
                _ => return Ok(None),
            }
            Ok(Some(scope(saved)))
        })
        .map_err(|error| error.code())?;
    next.ok_or_else(|| ErrorCode::BadInput.into())
}

#[test]
fn anywhere_suggests_a_style_in_the_format_menu() {
    let mut saved = Settings::default();
    saved.device.documents_for_unlisted_apps = true;
    let editor = AppId {
        system: ibis_core::destination::System::Linux,
        id: "gnome-text-editor".into(),
    };
    let choices = menu_choices(Language::English, Some(&editor), None, &[], &saved);
    assert_eq!(choices.suggested, "apa");
}

#[test]
fn chooser_names_the_app_default_and_one_time_choice() {
    let saved = Settings::default();
    let lang = Language::English;
    let label = |app: &str| {
        let mut scope = for_destination(&saved, None, None);
        scope.remembers_for = Some(app.into());
        menu(
            lang,
            &PickerFormatMenuRequest {
                query: String::new(),
                revision: 1,
                selection: None,
            },
            menu_choices(lang, None, None, &[], &saved),
            &scope,
            Some("apa"),
            &saved,
            false,
        )
        .remember_label
    };
    assert_eq!(label("invented.editor").as_deref(), Some("Make Default for This App"));
    let (app, name) = if cfg!(target_os = "macos") {
        ("com.anthropic.claudefordesktop", "Claude")
    } else if cfg!(windows) {
        ("obsidian.exe", "Obsidian")
    } else {
        ("obsidian", "Obsidian")
    };
    assert_eq!(
        label(app),
        Some(crate::catalogue::say(
            lang,
            "picker-why-make-default-for",
            &[("app", name)]
        ))
    );
    assert_eq!(crate::catalogue::say(lang, "picker-why-use-once", &[]), "Use Once");
}

#[test]
fn chooser_opens_on_the_current_style_before_key_formats() {
    let saved = Settings::default();
    let lang = Language::English;
    let menu = menu(
        lang,
        &PickerFormatMenuRequest {
            query: String::new(),
            revision: 1,
            selection: None,
        },
        menu_choices(lang, None, None, &[], &saved),
        &for_destination(&saved, None, None),
        Some("apa"),
        &saved,
        false,
    );
    assert_eq!(menu.preferred_selection.as_deref(), Some("apa"));
    let position = |label: &str| {
        menu.groups
            .iter()
            .position(|group| group.label == crate::catalogue::say(lang, label, &[]))
    };
    assert!(
        matches!((position("picker-formatted-styles"), position("picker-key-formats")),
        (Some(styles), Some(keys)) if styles < keys)
    );
}
