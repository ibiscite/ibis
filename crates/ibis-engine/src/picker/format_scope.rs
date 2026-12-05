//! A native picker can remember a format only for its captured destination.
use crate::format::{self, FormatFrom};
use crate::settings::{Owner, Settings, SettingsError};
use ibis_core::contract::picker::{PickerChangeFormatRequest, PickerFormatScope};
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_core::destination::AppId;

/// Whether a scope still describes the saved settings for its destination.
pub fn scope_is_current(
    scope: &PickerFormatScope,
    saved: Option<&Settings>,
    app: Option<&AppId>,
    site: Option<&AppId>,
) -> bool {
    if scope.requires_bibliography || scope.editor.is_some() {
        return false;
    }
    let defaults = Settings::default();
    *scope == for_destination(saved.unwrap_or(&defaults), app, site)
}

pub(super) fn for_destination(saved: &Settings, app: Option<&AppId>, site: Option<&AppId>) -> PickerFormatScope {
    let choice = format::choose_at(saved, app, site);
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
        usual_format: format::usual_at(saved, app, site).id,
        remembers_for: format::remembers_for(app, site).map(|owner| owner.id),
        remembered_for: (choice.from == FormatFrom::App)
            .then(|| format::remembered_for(saved, app, site).map(|owner| owner.id.clone()))
            .flatten(),
        project,
        requires_bibliography,
        editor: None,
    }
}

/// The format an editor's request names, which the picker cannot change.
pub(super) fn for_editor(request: &crate::editors::EditorRequest) -> PickerFormatScope {
    PickerFormatScope {
        format: Some(request.format.clone()),
        from: FormatFrom::Writing,
        usual_format: Some(request.format.clone()),
        remembers_for: None,
        remembered_for: None,
        project: None,
        requires_bibliography: false,
        editor: Some(request.form),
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
    let target = format::remembers_for(app, site).ok_or(ErrorCode::BadInput)?;
    let (expected, remember) = match request {
        PickerChangeFormatRequest::Remember { expected, format } => {
            crate::outputs::find(&format)
                .filter(|entry| !entry.exports_records && !entry.zotero_items)
                .ok_or(ErrorCode::BadInput)?;
            (expected, Some(format))
        }
        PickerChangeFormatRequest::Forget { expected } => (expected, None),
    };
    let (_, next) = owner
        .change(|saved| {
            let current = scope(saved);
            if current != expected || current.project.is_some() {
                return Ok::<_, SettingsError>(None);
            }
            if let Some(id) = remember {
                saved.remember_app_output(&target, id);
            } else if current.remembered_for.is_some() {
                format::forget_at(saved, app, site);
            } else {
                return Ok(None);
            }
            Ok(Some(scope(saved)))
        })
        .map_err(|error| crate::settings_backup::settings_code(&error))?;
    next.ok_or_else(|| ErrorCode::BadInput.into())
}
