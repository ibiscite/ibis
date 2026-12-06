//! A native picker can remember a format only for its captured destination.
use crate::format::{self, FormatFrom};
use crate::outputs;
use crate::settings::{Owner, Settings, SettingsError};
use ibis_core::contract::picker::{PickerChangeFormatRequest, PickerFormatChoices, PickerFormatScope};
use ibis_core::contract::{EngineError, ErrorCode, Language};
use ibis_core::destination::{AppId, FormatKind};

/// Whether a scope still describes the saved settings for its destination.
pub fn scope_is_current(
    scope: &PickerFormatScope,
    saved: Option<&Settings>,
    app: Option<&AppId>,
    site: Option<&AppId>,
) -> bool {
    if scope.requires_bibliography || scope.from == FormatFrom::Editor {
        return false;
    }
    let defaults = Settings::default();
    *scope == for_destination(saved.unwrap_or(&defaults), app, site)
}

pub(super) fn for_editor(request: &super::editors::Request) -> PickerFormatScope {
    PickerFormatScope {
        format: Some(request.format.id.clone()),
        from: FormatFrom::Editor,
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

pub(super) fn menu_choices(
    language: Language,
    app: Option<&AppId>,
    site: Option<&AppId>,
    recent: &[String],
    pinned: &[String],
) -> PickerFormatChoices {
    let suggested = format::usual_at(&Settings::default(), app, site).id;
    let pinned: Vec<_> = pinned
        .iter()
        .filter(|id| Some(*id) != suggested.as_ref())
        .cloned()
        .collect();
    let recent = recent
        .iter()
        .filter(|id| Some(*id) != suggested.as_ref() && !pinned.contains(id))
        .take(3)
        .cloned()
        .collect();
    PickerFormatChoices {
        suggested,
        pinned,
        pinned_label: super::word(language, "settings-pinned-styles", &[]),
        recent,
        suggested_label: super::word(language, "picker-why-suggested-label", &[]),
        recent_label: super::word(language, "palette-recent", &[]),
        more_label: super::word(language, "picker-formats-more", &[]),
    }
}

/// The format scope the captured destination has now.
pub fn read_format(owner: &Owner, app: Option<&AppId>, site: Option<&AppId>) -> Result<PickerFormatScope, EngineError> {
    let saved = owner.read();
    Ok(for_destination(
        saved.cites().map_err(crate::settings_backup::settings_code)?,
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
    let expected = match &request {
        Remember { expected, format } if target.is_some() && eligible(format).is_some() => expected,
        Forget { expected } if target.is_some() && expected.remembered_for.is_some() => expected,
        MakeUsual { expected, format }
            if target.is_none()
                && eligible(format).is_some_and(|entry| format::kind_of(&entry.output) == expected.kind) =>
        {
            expected
        }
        _ => return Err(ErrorCode::BadInput.into()),
    };
    let (_, next) = owner
        .change(|saved| {
            let current = scope(saved);
            if &current != expected || current.project.is_some() {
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
                _ => return Ok(None),
            }
            Ok(Some(scope(saved)))
        })
        .map_err(|error| crate::settings_backup::settings_code(&error))?;
    next.ok_or_else(|| ErrorCode::BadInput.into())
}
